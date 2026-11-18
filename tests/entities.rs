//! The entity tracker on synthetic packets: creation from baselines, deltas, leaving, deleting,
//! creating again, the vectors and pointers an update changes, and the exact errors of malformed
//! messages. The class table is a made-up one, and every bit stream is written here from the
//! specification of the format.

mod common;

use common::*;
use dotadem::message::demo::ClassInfo;
use dotadem::message::net::{CreateStringTable, PacketEntities, Tick, UpdateStringTable};
use dotadem::{
    Classes, Entities, EventKind, FieldOp, FieldPath, Handle, Limits, Message, Serializers,
    StringTables,
};

// --- the layout ---

const THING: u32 = 0;
const STATS: u32 = 1;
const ID_BITS: u32 = 2;
const SERIAL_BITS: u32 = 17;

const HEALTH: &[u16] = &[0];
const MANA: &[u16] = &[1];
const NAME: &[u16] = &[2];
const VALUES: &[u16] = &[3];
const POINTER: &[u16] = &[4];
const KILLS: &[u16] = &[4, 0];
const DEATHS: &[u16] = &[4, 1];
const ARRAY: &[u16] = &[5];
const OWNER: &[u16] = &[6];

#[derive(Default)]
struct Layout {
    symbols: Vec<&'static str>,
    fields: Vec<Vec<u8>>,
    serializers: Vec<Vec<u8>>,
}

impl Layout {
    fn symbol(&mut self, text: &'static str) -> u64 {
        let index = self.symbols.iter().position(|&known| known == text);
        index.unwrap_or_else(|| {
            self.symbols.push(text);
            self.symbols.len() - 1
        }) as u64
    }

    fn field(
        &mut self,
        var_type: &'static str,
        name: &'static str,
        serializer: Option<&'static str>,
    ) -> usize {
        let mut parts = vec![
            field_varint(1, self.symbol(var_type)),
            field_varint(2, self.symbol(name)),
        ];
        if let Some(serializer) = serializer {
            parts.push(field_varint(7, self.symbol(serializer)));
            parts.push(field_varint(8, 0));
        }
        self.fields.push(message(&parts));
        self.fields.len() - 1
    }

    fn serializer(&mut self, name: &'static str, fields: &[usize]) {
        let mut parts = vec![field_varint(1, self.symbol(name)), field_varint(2, 0)];
        parts.extend(fields.iter().map(|&index| field_varint(3, index as u64)));
        self.serializers.push(message(&parts));
    }

    fn bytes(&self) -> Vec<u8> {
        let mut parts = Vec::new();
        parts.extend(self.serializers.iter().map(|bytes| field_bytes(1, bytes)));
        parts.extend(
            self.symbols
                .iter()
                .map(|text| field_bytes(2, text.as_bytes())),
        );
        parts.extend(self.fields.iter().map(|bytes| field_bytes(3, bytes)));
        message(&parts)
    }
}

/// `CStats` (kills, deaths) and `CThing`: health, mana, name, a vector of numbers, a pointer to
/// `CStats`, an array of three bytes and a handle.
fn layout() -> (Serializers, Classes) {
    let mut layout = Layout::default();
    let kills = layout.field("int32", "m_iKills", None);
    let deaths = layout.field("int32", "m_iDeaths", None);
    layout.serializer("CStats", &[kills, deaths]);
    let fields = [
        layout.field("int32", "m_iHealth", None),
        layout.field("float32", "m_flMana", None),
        layout.field("CUtlString", "m_szName", None),
        layout.field("CUtlVector< uint32 >", "m_vecValues", None),
        layout.field("CStats*", "m_pStats", Some("CStats")),
        layout.field("uint8[3]", "m_arr", None),
        layout.field("CHandle< CThing >", "m_hOwner", None),
    ];
    layout.serializer("CThing", &fields);
    let serializers = Serializers::from_bytes(&layout.bytes()).expect("the layout is valid");
    let info = message(&[
        field_bytes(
            1,
            &message(&[field_varint(1, 0), field_bytes(2, b"CThing")]),
        ),
        field_bytes(
            1,
            &message(&[field_varint(1, 1), field_bytes(2, b"CStats")]),
        ),
    ]);
    let classes = Classes::new(&serializers, &ClassInfo::decode(&info).unwrap(), 2).unwrap();
    assert_eq!(classes.id_bits(), ID_BITS);
    (serializers, classes)
}

// --- bit streams ---

/// What a path holds in a stream.
#[derive(Clone, Copy)]
enum Val {
    Signed(i32),
    Unsigned(u32),
    Float(f32),
    Text(&'static str),
    Flag(bool),
    /// A polymorphic pointer: the alternative it points to.
    Alt(Option<u32>),
}

use Val::*;

fn count(writer: &mut BitWriter, value: u32) {
    let widths = [2, 4, 10, 17, 31];
    let class = widths
        .iter()
        .position(|&width| u64::from(value) < 1 << width)
        .expect("a count fits 31 bits");
    for _ in 0..class {
        writer.bits(0, 1);
    }
    if class < 4 {
        writer.bits(1, 1);
    }
    writer.bits(value, widths[class]);
}

fn op(writer: &mut BitWriter, op: FieldOp) {
    let (code, length) = op.code();
    for bit in 0..length {
        writer.bits(((code >> bit) & 1) as u32, 1);
    }
}

/// The list of ascending paths, as the game encodes it: each path comes from the one before it
/// by one op, which keeps, drops or adds levels and moves them (so a path below another needs
/// the other in the list too, as the game lists the vectors and pointers).
fn write_paths(writer: &mut BitWriter, paths: &[&[u16]]) {
    let mut previous: Vec<i64> = vec![-1];
    for path in paths {
        let path: Vec<i64> = path.iter().map(|&component| i64::from(component)).collect();
        let zigzag = |delta: i64| ((delta << 1) ^ (delta >> 63)) as u32;
        if path.len() <= previous.len() {
            op(writer, FieldOp::PopNAndNonTopographical);
            count(writer, (previous.len() - path.len()) as u32);
            for level in 0..path.len() {
                let delta = path[level] - previous[level];
                if delta == 0 {
                    writer.bits(0, 1);
                } else {
                    writer.bits(1, 1).varint32(zigzag(delta));
                }
            }
        } else {
            op(writer, FieldOp::PushNAndNonTopographical);
            for level in 0..previous.len() {
                // The op adds one to every delta it reads.
                let delta = path[level] - previous[level];
                if delta == 0 {
                    writer.bits(0, 1);
                } else {
                    writer.bits(1, 1).varint32(zigzag(delta - 1));
                }
            }
            writer.ubitvar((path.len() - previous.len()) as u32);
            for &component in &path[previous.len()..] {
                count(writer, component as u32);
            }
        }
        previous = path;
    }
    op(writer, FieldOp::FieldPathEncodeFinish);
}

fn write_value(writer: &mut BitWriter, value: Val) {
    match value {
        Signed(number) => {
            writer.varint32(((number << 1) ^ (number >> 31)) as u32);
        }
        Unsigned(number) => {
            writer.varint32(number);
        }
        Float(number) => {
            writer.bits(number.to_bits(), 32);
        }
        Text(text) => {
            writer.bytes(text.as_bytes()).bits(0, 8);
        }
        Flag(set) => {
            writer.bits(u32::from(set), 1);
        }
        Alt(None) => {
            writer.bits(0, 1);
        }
        Alt(Some(alternative)) => {
            writer.bits(1, 1).ubitvar(alternative);
        }
    }
}

/// An update: its paths, then the value of each.
fn write_update(writer: &mut BitWriter, entries: &[(&[u16], Val)]) {
    let paths: Vec<&[u16]> = entries.iter().map(|&(path, _)| path).collect();
    write_paths(writer, &paths);
    for &(_, value) in entries {
        write_value(writer, value);
    }
}

fn update_bytes(entries: &[(&[u16], Val)]) -> Vec<u8> {
    let mut writer = BitWriter::default();
    write_update(&mut writer, entries);
    writer.finish()
}

/// What a packet does with the entity at an index.
#[derive(Clone, Copy)]
enum Entry<'a> {
    Create {
        class: u32,
        serial: u32,
        values: &'a [(&'a [u16], Val)],
    },
    /// An update; the visibility bits come first when the packet has them.
    Update {
        visibility: u32,
        values: &'a [(&'a [u16], Val)],
    },
    Leave,
    Delete,
}

fn update<'a>(values: &'a [(&'a [u16], Val)]) -> Entry<'a> {
    Entry::Update {
        visibility: 0b10,
        values,
    }
}

/// The packet's entity data. `deletions` are the indices of the list that follows a delta.
fn entity_data(entries: &[(u32, Entry<'_>)], deletions: &[u32], pvs_bits: bool) -> Vec<u8> {
    let mut writer = BitWriter::default();
    let mut previous: i64 = -1;
    for &(index, entry) in entries {
        writer.ubitvar((i64::from(index) - previous - 1) as u32);
        previous = i64::from(index);
        match entry {
            Entry::Create {
                class,
                serial,
                values,
            } => {
                writer
                    .bits(2, 2)
                    .bits(class, ID_BITS)
                    .bits(serial, SERIAL_BITS)
                    .varint32(7);
                write_update(&mut writer, values);
            }
            Entry::Update { visibility, values } => {
                writer.bits(0, 2);
                if pvs_bits {
                    writer.bits(visibility, 2);
                }
                if !pvs_bits || visibility & 1 == 0 {
                    write_update(&mut writer, values);
                }
            }
            Entry::Leave => {
                writer.bits(1, 2);
            }
            Entry::Delete => {
                writer.bits(3, 2);
            }
        }
    }
    if !deletions.is_empty() {
        writer.ubitvar(deletions.len() as u32);
        let mut previous: i64 = -1;
        for &index in deletions {
            writer.ubitvar((i64::from(index) - previous) as u32);
            previous = i64::from(index);
        }
    }
    writer.finish()
}

/// How a packet entities message is varied.
#[derive(Clone, Default)]
struct Packet {
    delta_from: Option<i32>,
    update_baseline: bool,
    baseline: i32,
    pvs_bits: bool,
    updated_entries: Option<i32>,
    alternate_baselines: Vec<(i32, i32)>,
}

impl Packet {
    fn delta() -> Self {
        Self {
            delta_from: Some(1),
            ..Self::default()
        }
    }

    fn bytes(&self, entries: &[(u32, Entry<'_>)], deletions: &[u32]) -> Vec<u8> {
        self.bytes_of(
            entries.len() as i32,
            entity_data(entries, deletions, self.pvs_bits),
        )
    }

    fn bytes_of(&self, updated: i32, data: Vec<u8>) -> Vec<u8> {
        let mut fields = vec![
            field_varint(2, self.updated_entries.unwrap_or(updated) as i64 as u64),
            field_varint(3, u64::from(self.delta_from.is_some())),
            field_varint(4, u64::from(self.update_baseline)),
            field_varint(5, self.baseline as i64 as u64),
        ];
        if let Some(from) = self.delta_from {
            fields.push(field_varint(6, from as i64 as u64));
        }
        fields.push(field_bytes(7, &data));
        if self.pvs_bits {
            fields.push(field_varint(16, 1));
        }
        for &(entity, baseline) in &self.alternate_baselines {
            fields.push(field_bytes(
                15,
                &message(&[
                    field_varint(1, entity as i64 as u64),
                    field_varint(2, baseline as i64 as u64),
                ]),
            ));
        }
        message(&fields)
    }
}

// --- the world ---

struct World {
    tables: StringTables,
    entities: Entities,
}

/// A world at tick 1, which the first packet of a test is read in.
fn world() -> World {
    let (serializers, classes) = layout();
    let mut world = World {
        tables: StringTables::default(),
        entities: Entities::new(serializers, classes),
    };
    tick(&mut world, 1);
    world
}

fn baseline_table(world: &mut World, entries: &[(u32, Vec<u8>)]) {
    let mut writer = BitWriter::default();
    for (class, value) in entries {
        writer.bits(1, 1).bits(1, 1).bits(0, 1);
        writer.bytes(class.to_string().as_bytes()).bits(0, 8);
        writer.bits(1, 1).bits(value.len() as u32, 17).bytes(value);
    }
    let bytes = message(&[
        field_bytes(1, b"instancebaseline"),
        field_varint(2, entries.len() as u64),
        field_bytes(7, &writer.finish()),
    ]);
    world
        .tables
        .create(&CreateStringTable::decode(&bytes).unwrap(), |_, _| {})
        .unwrap();
}

/// Replaces the baseline of the entry at `index` (the table's only one has a key of one digit).
fn replace_baseline(world: &mut World, index: u32, key: u32, value: &[u8]) {
    let mut writer = BitWriter::default();
    if index == 0 {
        writer.bits(1, 1);
    } else {
        writer.bits(0, 1).varint32(index - 1);
    }
    writer
        .bits(1, 1)
        .bits(0, 1)
        .bytes(key.to_string().as_bytes())
        .bits(0, 8);
    writer.bits(1, 1).bits(value.len() as u32, 17).bytes(value);
    let bytes = message(&[
        field_varint(1, 0),
        field_varint(2, 1),
        field_bytes(3, &writer.finish()),
    ]);
    world
        .tables
        .update(&UpdateStringTable::decode(&bytes).unwrap(), |_, _| {})
        .unwrap();
}

fn tick(world: &mut World, tick: u64) {
    let bytes = field_varint(1, tick);
    let message = Message::Tick(Tick::decode(&bytes).unwrap());
    assert!(
        world
            .entities
            .apply_message(&message, &world.tables)
            .unwrap()
    );
}

fn apply(world: &mut World, packet: &[u8]) -> Result<(), String> {
    let message = Message::PacketEntities(PacketEntities::decode(packet).unwrap());
    world
        .entities
        .apply_message(&message, &world.tables)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn path(world: &World, name: &str) -> FieldPath {
    world.entities.path(THING, name).unwrap()
}

fn fp(components: &[u16]) -> FieldPath {
    FieldPath::new(components).unwrap()
}

/// The events of the last message as (kind, index, serial).
fn events(world: &World) -> Vec<(EventKind, u32, u32)> {
    world
        .entities
        .events()
        .iter()
        .map(|event| (event.kind, event.index, event.serial))
        .collect()
}

fn changed(world: &World) -> Vec<Vec<FieldPath>> {
    world
        .entities
        .events()
        .iter()
        .filter(|event| event.kind == EventKind::Updated)
        .map(|event| world.entities.changed_paths(event).to_vec())
        .collect()
}

fn thing<'a>(serial: u32, values: &'a [(&'a [u16], Val)]) -> Entry<'a> {
    Entry::Create {
        class: THING,
        serial,
        values,
    }
}

// --- creation ---

#[test]
fn a_new_entity_starts_from_the_baseline_of_its_class_and_takes_the_values_of_the_message() {
    let mut world = world();
    baseline_table(
        &mut world,
        &[(
            THING,
            update_bytes(&[(HEALTH, Signed(100)), (MANA, Float(50.0))]),
        )],
    );
    let packet = Packet::default().bytes(
        &[(5, thing(9, &[(MANA, Float(60.0)), (NAME, Text("fiend"))]))],
        &[],
    );
    apply(&mut world, &packet).unwrap();
    let entity = world.entities.get(5).expect("the entity exists");
    assert_eq!(entity.i32(&fp(HEALTH)), Some(100));
    assert_eq!(entity.f32(&fp(MANA)), Some(60.0));
    assert_eq!(entity.str(&fp(NAME)), Some("fiend"));
    assert_eq!(entity.class_id(), THING);
    assert_eq!(entity.serial(), 9);
    assert_eq!(entity.handle(), Handle::new(5, 9));
    assert_eq!(entity.spawn_group_handle(), 7);
    assert!(entity.is_active());
    assert_eq!(
        events(&world),
        [(EventKind::Created, 5, 9), (EventKind::Entered, 5, 9)]
    );
}

#[test]
fn a_new_entity_without_a_baseline_starts_empty() {
    let mut world = world();
    let packet = Packet::default().bytes(&[(0, thing(1, &[(HEALTH, Signed(-3))]))], &[]);
    apply(&mut world, &packet).unwrap();
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.len(), 1);
    assert_eq!(entity.i32(&fp(HEALTH)), Some(-3));
}

#[test]
fn an_alternate_baseline_replaces_the_one_of_the_class() {
    let mut world = world();
    baseline_table(
        &mut world,
        &[
            (THING, update_bytes(&[(HEALTH, Signed(1))])),
            (STATS, update_bytes(&[(HEALTH, Signed(2))])),
        ],
    );
    let packet = Packet {
        alternate_baselines: vec![(3, 1)],
        ..Packet::default()
    };
    apply(
        &mut world,
        &packet.bytes(&[(3, thing(1, &[])), (4, thing(1, &[]))], &[]),
    )
    .unwrap();
    assert_eq!(world.entities.get(3).unwrap().i32(&fp(HEALTH)), Some(2));
    assert_eq!(world.entities.get(4).unwrap().i32(&fp(HEALTH)), Some(1));
}

#[test]
fn a_baseline_that_changes_in_its_table_is_read_again() {
    let mut world = world();
    baseline_table(&mut world, &[(THING, update_bytes(&[(HEALTH, Signed(1))]))]);
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, &[]))], &[]),
    )
    .unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(1));
    replace_baseline(&mut world, 0, THING, &update_bytes(&[(HEALTH, Signed(8))]));
    apply(
        &mut world,
        &Packet::default().bytes(&[(1, thing(1, &[]))], &[]),
    )
    .unwrap();
    assert_eq!(world.entities.get(1).unwrap().i32(&fp(HEALTH)), Some(8));
}

#[test]
fn baselines_kept_by_the_server_are_used_by_deltas_until_the_entity_goes() {
    let mut world = world();
    baseline_table(&mut world, &[(THING, update_bytes(&[(HEALTH, Signed(1))]))]);
    let keep = Packet {
        update_baseline: true,
        ..Packet::default()
    };
    apply(
        &mut world,
        &keep.bytes(&[(0, thing(1, &[(HEALTH, Signed(30))]))], &[]),
    )
    .unwrap();
    // The state the entity was created in is kept in the set the next packets name.
    let mut from_kept = Packet::delta();
    from_kept.baseline = 1;
    tick(&mut world, 2);
    apply(&mut world, &from_kept.bytes(&[(0, thing(2, &[]))], &[])).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(30));
    // Replacing the entity dropped what was kept for it: the class's baseline is used again.
    tick(&mut world, 3);
    apply(&mut world, &from_kept.bytes(&[(0, thing(3, &[]))], &[])).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(1));
}

// --- updates ---

#[test]
fn an_update_changes_the_listed_values_and_says_which() {
    let mut world = world();
    apply(
        &mut world,
        &Packet::default().bytes(
            &[(2, thing(1, &[(HEALTH, Signed(10)), (MANA, Float(5.0))]))],
            &[],
        ),
    )
    .unwrap();
    tick(&mut world, 2);
    apply(
        &mut world,
        &Packet::delta().bytes(
            &[(2, update(&[(HEALTH, Signed(9)), (OWNER, Unsigned(77))]))],
            &[],
        ),
    )
    .unwrap();
    let entity = world.entities.get(2).unwrap();
    assert_eq!(entity.i32(&fp(HEALTH)), Some(9));
    assert_eq!(entity.f32(&fp(MANA)), Some(5.0));
    assert_eq!(entity.handle_at(&fp(OWNER)), Some(Handle::from_raw(77)));
    assert_eq!(events(&world), [(EventKind::Updated, 2, 1)]);
    assert_eq!(changed(&world), [vec![fp(HEALTH), fp(OWNER)]]);
}

#[test]
fn an_entity_leaves_and_enters_with_the_visibility_bits() {
    let mut world = world();
    let pvs = Packet {
        pvs_bits: true,
        ..Packet::default()
    };
    apply(
        &mut world,
        &pvs.bytes(&[(0, thing(1, &[(HEALTH, Signed(1))]))], &[]),
    )
    .unwrap();
    tick(&mut world, 2);
    let mut delta = Packet::delta();
    delta.pvs_bits = true;
    // Active, no data, nothing to enter: nothing happens.
    let none = Entry::Update {
        visibility: 0b11,
        values: &[],
    };
    apply(&mut world, &delta.bytes(&[(0, none)], &[])).unwrap();
    assert_eq!(events(&world), []);
    // Inactive with data: the update is raised, then the entity leaves.
    let leaving = Entry::Update {
        visibility: 0b00,
        values: &[(HEALTH, Signed(2))],
    };
    tick(&mut world, 3);
    apply(&mut world, &delta.bytes(&[(0, leaving)], &[])).unwrap();
    assert_eq!(
        events(&world),
        [(EventKind::Updated, 0, 1), (EventKind::Left, 0, 1)]
    );
    assert!(!world.entities.get(0).unwrap().is_active());
    // Inactive with data again: the values change, silently.
    let silent = Entry::Update {
        visibility: 0b00,
        values: &[(HEALTH, Signed(3))],
    };
    tick(&mut world, 4);
    apply(&mut world, &delta.bytes(&[(0, silent)], &[])).unwrap();
    assert_eq!(events(&world), []);
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(3));
    // Active with data: it enters, then the update is raised.
    let entering = Entry::Update {
        visibility: 0b10,
        values: &[(HEALTH, Signed(4))],
    };
    tick(&mut world, 5);
    apply(&mut world, &delta.bytes(&[(0, entering)], &[])).unwrap();
    assert_eq!(
        events(&world),
        [(EventKind::Entered, 0, 1), (EventKind::Updated, 0, 1)]
    );
}

#[test]
fn leave_keeps_the_entity_and_delete_removes_it() {
    let mut world = world();
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, &[])), (1, thing(1, &[]))], &[]),
    )
    .unwrap();
    tick(&mut world, 2);
    apply(
        &mut world,
        &Packet::delta().bytes(&[(0, Entry::Leave), (1, Entry::Delete)], &[]),
    )
    .unwrap();
    assert_eq!(
        events(&world),
        [
            (EventKind::Left, 0, 1),
            (EventKind::Left, 1, 1),
            (EventKind::Deleted, 1, 1)
        ]
    );
    assert!(world.entities.get(0).is_some());
    assert!(world.entities.get(1).is_none());
}

#[test]
fn a_delta_deletes_the_entities_of_its_list() {
    let mut world = world();
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, &[])), (6, thing(2, &[]))], &[]),
    )
    .unwrap();
    tick(&mut world, 2);
    apply(&mut world, &Packet::delta().bytes(&[], &[6])).unwrap();
    assert_eq!(
        events(&world),
        [(EventKind::Left, 6, 2), (EventKind::Deleted, 6, 2)]
    );
    assert!(world.entities.get(6).is_none());
    assert_eq!(world.entities.iter().count(), 1);
}

#[test]
fn creating_an_entity_again_with_the_same_serial_raises_the_changes() {
    let mut world = world();
    baseline_table(&mut world, &[(THING, update_bytes(&[(HEALTH, Signed(1))]))]);
    apply(
        &mut world,
        &Packet::default().bytes(
            &[(0, thing(1, &[(MANA, Float(1.0)), (NAME, Text("a"))]))],
            &[],
        ),
    )
    .unwrap();
    tick(&mut world, 2);
    // Mana the same, the name changes, the health is back at the baseline.
    apply(
        &mut world,
        &Packet::delta().bytes(
            &[(0, thing(1, &[(MANA, Float(1.0)), (NAME, Text("b"))]))],
            &[],
        ),
    )
    .unwrap();
    assert_eq!(events(&world), [(EventKind::Updated, 0, 1)]);
    assert_eq!(changed(&world), [vec![fp(NAME)]]);
}

#[test]
fn creating_an_entity_with_another_serial_replaces_it() {
    let mut world = world();
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, &[(HEALTH, Signed(5))]))], &[]),
    )
    .unwrap();
    tick(&mut world, 2);
    apply(
        &mut world,
        &Packet::delta().bytes(&[(0, thing(2, &[]))], &[]),
    )
    .unwrap();
    assert_eq!(
        events(&world),
        [
            (EventKind::Left, 0, 1),
            (EventKind::Deleted, 0, 1),
            (EventKind::Created, 0, 2),
            (EventKind::Entered, 0, 2)
        ]
    );
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.serial(), 2);
    assert_eq!(entity.i32(&fp(HEALTH)), None);
    assert!(world.entities.by_handle(Handle::new(0, 1)).is_none());
    assert!(world.entities.by_handle(Handle::new(0, 2)).is_some());
}

#[test]
fn an_entity_created_again_while_outside_the_view_enters() {
    let mut world = world();
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, &[]))], &[]),
    )
    .unwrap();
    tick(&mut world, 2);
    apply(
        &mut world,
        &Packet::delta().bytes(&[(0, Entry::Leave)], &[]),
    )
    .unwrap();
    tick(&mut world, 3);
    apply(
        &mut world,
        &Packet::delta().bytes(&[(0, thing(1, &[(HEALTH, Signed(1))]))], &[]),
    )
    .unwrap();
    assert_eq!(
        events(&world),
        [(EventKind::Entered, 0, 1), (EventKind::Updated, 0, 1)]
    );
}

// --- vectors and pointers ---

#[test]
fn a_vector_grows_with_its_length_and_loses_its_elements_when_it_shrinks() {
    let mut world = world();
    let values = &[
        (VALUES, Unsigned(3)),
        (&[3, 0][..], Unsigned(10)),
        (&[3, 1][..], Unsigned(11)),
        (&[3, 2][..], Unsigned(12)),
    ];
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, values))], &[]),
    )
    .unwrap();
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.vector_length(&fp(VALUES)), 3);
    assert_eq!(entity.u32(&fp(&[3, 2])), Some(12));
    tick(&mut world, 2);
    apply(
        &mut world,
        &Packet::delta().bytes(&[(0, update(&[(VALUES, Unsigned(1))]))], &[]),
    )
    .unwrap();
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.vector_length(&fp(VALUES)), 1);
    assert_eq!(entity.u32(&fp(&[3, 0])), Some(10));
    assert_eq!(entity.u32(&fp(&[3, 1])), None);
    assert_eq!(entity.u32(&fp(&[3, 2])), None);
    assert_eq!(entity.len(), 2);
}

#[test]
fn clearing_a_pointer_drops_the_values_below_it() {
    let mut world = world();
    let set = &[
        (POINTER, Flag(true)),
        (KILLS, Signed(4)),
        (DEATHS, Signed(5)),
    ];
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, set))], &[]),
    )
    .unwrap();
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.i32(&fp(DEATHS)), Some(5));
    assert_eq!(entity.bool(&fp(POINTER)), Some(true));
    tick(&mut world, 2);
    apply(
        &mut world,
        &Packet::delta().bytes(&[(0, update(&[(POINTER, Flag(false))]))], &[]),
    )
    .unwrap();
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.i32(&fp(KILLS)), None);
    assert_eq!(entity.i32(&fp(DEATHS)), None);
    assert_eq!(entity.get(&fp(POINTER)), None);
    assert_eq!(entity.len(), 0);
}

#[test]
fn setting_a_pointer_that_is_set_keeps_the_values_below_it() {
    let mut world = world();
    let set = &[(POINTER, Flag(true)), (KILLS, Signed(4))];
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, set))], &[]),
    )
    .unwrap();
    tick(&mut world, 2);
    apply(
        &mut world,
        &Packet::delta().bytes(&[(0, update(&[(POINTER, Flag(true))]))], &[]),
    )
    .unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(KILLS)), Some(4));
}

#[test]
fn names_and_paths_lead_to_the_same_values() {
    let mut world = world();
    let set = &[
        (POINTER, Flag(true)),
        (KILLS, Signed(4)),
        (&[5, 2][..], Unsigned(8)),
    ];
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, set))], &[]),
    )
    .unwrap();
    let entity = world.entities.get(0).unwrap();
    let kills = path(&world, "m_pStats.m_iKills");
    assert_eq!(kills, fp(KILLS));
    assert_eq!(entity.i32(&kills), Some(4));
    let element = path(&world, "m_arr.0002");
    assert_eq!(entity.u32(&element), Some(8));
    assert_eq!(
        world.entities.name_in(entity, &element).unwrap(),
        "m_arr.0002"
    );
    assert_eq!(
        world
            .entities
            .path(THING, "m_nothing")
            .unwrap_err()
            .to_string(),
        "no field named \"m_nothing\" at name segment 0"
    );
    assert_eq!(
        world
            .entities
            .path(99, "m_iHealth")
            .unwrap_err()
            .to_string(),
        "there is no class with the id 99"
    );
}

// --- the order of things ---

#[test]
fn a_delta_from_a_tick_not_read_yet_waits_for_it() {
    let mut world = world();
    tick(&mut world, 10);
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, &[(HEALTH, Signed(1))]))], &[]),
    )
    .unwrap();
    // From tick 12, which has not been read: held back.
    tick(&mut world, 11);
    let mut late = Packet::delta();
    late.delta_from = Some(12);
    apply(
        &mut world,
        &late.bytes(&[(0, update(&[(HEALTH, Signed(2))]))], &[]),
    )
    .unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(1));
    assert_eq!(events(&world), []);
    // A message from the tick it waited for, read at tick 13, applies it first.
    tick(&mut world, 13);
    let mut next = Packet::delta();
    next.delta_from = Some(10);
    apply(
        &mut world,
        &next.bytes(&[(0, update(&[(MANA, Float(3.0))]))], &[]),
    )
    .unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(2));
    assert_eq!(world.entities.get(0).unwrap().f32(&fp(MANA)), Some(3.0));
    assert_eq!(
        events(&world),
        [(EventKind::Updated, 0, 1), (EventKind::Updated, 0, 1)]
    );
}

#[test]
fn a_full_packet_drops_the_deltas_that_wait() {
    let mut world = world();
    tick(&mut world, 10);
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, &[]))], &[]),
    )
    .unwrap();
    tick(&mut world, 11);
    let mut late = Packet::delta();
    late.delta_from = Some(12);
    apply(
        &mut world,
        &late.bytes(&[(0, update(&[(HEALTH, Signed(2))]))], &[]),
    )
    .unwrap();
    tick(&mut world, 13);
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, &[]))], &[]),
    )
    .unwrap();
    tick(&mut world, 14);
    let mut next = Packet::delta();
    next.delta_from = Some(13);
    apply(
        &mut world,
        &next.bytes(&[(0, update(&[(MANA, Float(3.0))]))], &[]),
    )
    .unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), None);
}

#[test]
fn the_events_of_a_message_are_replaced_by_the_next_message() {
    let mut world = world();
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, &[]))], &[]),
    )
    .unwrap();
    assert_eq!(world.entities.events().len(), 2);
    tick(&mut world, 2);
    assert_eq!(world.entities.events().len(), 0);
    assert_eq!(world.entities.server_tick(), 2);
}

// --- malformed messages ---

#[test]
fn an_index_past_the_last_slot_is_an_error() {
    let mut world = world();
    let mut writer = BitWriter::default();
    writer.ubitvar(16384);
    let packet = Packet::default().bytes_of(1, writer.finish());
    assert_eq!(
        apply(&mut world, &packet).unwrap_err(),
        "entities at bit 0: entity index 16384 is above the greatest, 16383"
    );
}

#[test]
fn a_class_the_server_never_announced_is_an_error() {
    let mut world = world();
    let mut writer = BitWriter::default();
    writer.ubitvar(4).bits(2, 2).bits(3, ID_BITS);
    let packet = Packet::default().bytes_of(1, writer.finish());
    assert_eq!(
        apply(&mut world, &packet).unwrap_err(),
        "entities, entity 4 at bit 0: the class id 3 is not in the class table of 2 classes"
    );
}

#[test]
fn updating_an_entity_that_does_not_exist_is_an_error() {
    let mut world = world();
    let packet = Packet::default().bytes(&[(8, update(&[(HEALTH, Signed(1))]))], &[]);
    assert_eq!(
        apply(&mut world, &packet).unwrap_err(),
        "entities, entity 8 at bit 0: an update is for an entity that does not exist"
    );
}

#[test]
fn a_path_into_a_field_that_does_not_exist_is_an_error() {
    let mut world = world();
    let packet = Packet::default().bytes(&[(0, thing(1, &[(&[7], Signed(1))]))], &[]);
    assert_eq!(
        apply(&mut world, &packet).unwrap_err(),
        "entities, entity 0 (CThing) at bit 0: path 0 (7): component 0 of the field path is 7, but there are only 7 here"
    );
}

#[test]
fn a_path_below_a_plain_value_is_an_error() {
    let mut world = world();
    let packet = Packet::default().bytes(&[(0, thing(1, &[(&[0, 0], Signed(1))]))], &[]);
    assert_eq!(
        apply(&mut world, &packet).unwrap_err(),
        "entities, entity 0 (CThing) at bit 0: path 0 (0/0): component 1 of the field path goes below a field that has no children"
    );
}

#[test]
fn a_path_to_a_field_that_stores_nothing_is_an_error() {
    let mut world = world();
    let packet = Packet::default().bytes(&[(0, thing(1, &[(ARRAY, Unsigned(1))]))], &[]);
    assert_eq!(
        apply(&mut world, &packet).unwrap_err(),
        "entities, entity 0 (CThing) at bit 0: path 0 (5) leads to a field that stores nothing"
    );
}

#[test]
fn paths_that_do_not_ascend_are_an_error() {
    let mut world = world();
    let packet = Packet::default().bytes(
        &[(0, thing(1, &[(MANA, Float(1.0)), (HEALTH, Signed(1))]))],
        &[],
    );
    assert_eq!(
        apply(&mut world, &packet).unwrap_err(),
        "entities, entity 0 (CThing) at bit 0: path 1 (0) does not come after the one before it (1)"
    );
}

#[test]
fn a_vector_longer_than_its_path_can_address_is_an_error() {
    let mut world = world();
    let packet = Packet::default().bytes(&[(0, thing(1, &[(VALUES, Unsigned(4097))]))], &[]);
    assert_eq!(
        apply(&mut world, &packet).unwrap_err(),
        "entities, entity 0 (CThing) at bit 0: path 0 (3) sets a vector to 4097 elements, but there is room for 4096"
    );
}

#[test]
fn a_stream_that_ends_inside_a_value_is_an_error() {
    let mut world = world();
    let mut writer = BitWriter::default();
    writer
        .ubitvar(0)
        .bits(2, 2)
        .bits(THING, ID_BITS)
        .bits(1, SERIAL_BITS)
        .varint32(0);
    write_paths(&mut writer, &[HEALTH, MANA]);
    write_value(&mut writer, Signed(1));
    writer.bits(0, 3);
    let packet = Packet::default().bytes_of(1, writer.finish());
    assert_eq!(
        apply(&mut world, &packet).unwrap_err(),
        "entities, entity 0 (CThing) at bit 0: path 1 (1): bits needs 32 bits but only 3 are left"
    );
}

#[test]
fn a_count_below_zero_is_an_error() {
    let mut world = world();
    let packet = Packet {
        updated_entries: Some(-1),
        ..Packet::default()
    };
    assert_eq!(
        apply(&mut world, &packet.bytes(&[], &[])).unwrap_err(),
        "entities: updated_entries is -1, a count cannot be negative"
    );
}

#[test]
fn a_baseline_set_other_than_0_and_1_is_an_error() {
    let mut world = world();
    let packet = Packet {
        baseline: 2,
        ..Packet::default()
    };
    assert_eq!(
        apply(&mut world, &packet.bytes(&[], &[])).unwrap_err(),
        "entities: baseline 2 is not 0 or 1"
    );
}

#[test]
fn an_alternate_baseline_of_an_entity_past_the_last_slot_is_an_error() {
    let mut world = world();
    let packet = Packet {
        alternate_baselines: vec![(20000, 0)],
        ..Packet::default()
    };
    assert_eq!(
        apply(&mut world, &packet.bytes(&[], &[])).unwrap_err(),
        "entities: entity index 20000 is above the greatest, 16383"
    );
}

#[test]
fn a_delta_from_the_tick_it_is_read_in_is_an_error() {
    let mut world = world();
    tick(&mut world, 1);
    assert_eq!(
        apply(&mut world, &Packet::delta().bytes(&[], &[])).unwrap_err(),
        "entities: a delta update is from the tick 1 it is read in"
    );
}

#[test]
fn deletions_that_name_a_slot_before_the_first_are_an_error() {
    let mut world = world();
    tick(&mut world, 5);
    let mut writer = BitWriter::default();
    writer.ubitvar(1).ubitvar(0);
    let mut packet = Packet::delta();
    packet.delta_from = Some(0);
    assert_eq!(
        apply(&mut world, &packet.bytes_of(0, writer.finish())).unwrap_err(),
        "entities at bit 6: entity index -1 is above the greatest, 16383"
    );
}

#[test]
fn too_many_values_are_an_error() {
    let (serializers, classes) = layout();
    let limits = Limits {
        max_entity_values: 3,
        ..Limits::DEFAULT
    };
    let mut world = World {
        tables: StringTables::default(),
        entities: Entities::with_limits(serializers, classes, limits),
    };
    let values = &[
        (HEALTH, Signed(1)),
        (MANA, Float(1.0)),
        (OWNER, Unsigned(1)),
    ];
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, values))], &[]),
    )
    .unwrap();
    assert_eq!(
        apply(
            &mut world,
            &Packet::default().bytes(&[(1, thing(1, &[(HEALTH, Signed(1))]))], &[])
        )
        .unwrap_err(),
        "entities, entity 1 (CThing) at bit 0: the entities would hold more than 3 values"
    );
    // The state of the failed message is gone: the values are given back.
    assert!(world.entities.get(1).is_none());
    apply(
        &mut world,
        &Packet::default().bytes(&[(0, Entry::Delete)], &[]),
    )
    .unwrap();
    apply(
        &mut world,
        &Packet::default().bytes(&[(1, thing(1, &[(HEALTH, Signed(1))]))], &[]),
    )
    .unwrap();
}

#[test]
fn a_baseline_that_does_not_parse_is_an_error_of_the_entity_that_uses_it() {
    let mut world = world();
    baseline_table(&mut world, &[(THING, vec![0xff, 0xff])]);
    let error = apply(
        &mut world,
        &Packet::default().bytes(&[(0, thing(1, &[]))], &[]),
    )
    .unwrap_err();
    assert!(
        error.starts_with("entities, entity 0 (CThing) at bit 0, in its baseline: "),
        "{error}"
    );
}

// --- polymorphic pointers ---

/// `CHolder` with a pointer to `CA` or `CB`, which have a field each.
fn polymorphic() -> World {
    let mut layout = Layout::default();
    let a = layout.field("int32", "m_iA", None);
    layout.serializer("CA", &[a]);
    let b = layout.field("float32", "m_flB", None);
    layout.serializer("CB", &[b]);
    // The pointer lists its alternatives as nested messages of its field description.
    let kind = layout.symbol("CBase*");
    let name = layout.symbol("m_pBase");
    let (alt_a, alt_b) = (layout.symbol("CA"), layout.symbol("CB"));
    // The serializer of the field is the first alternative, these are the others.
    let alternatives: Vec<Vec<u8>> = [alt_b]
        .iter()
        .map(|&symbol| field_bytes(11, &message(&[field_varint(1, symbol), field_varint(2, 0)])))
        .collect();
    let mut parts = vec![
        field_varint(1, kind),
        field_varint(2, name),
        field_varint(7, alt_a),
        field_varint(8, 0),
    ];
    parts.extend(alternatives);
    layout.fields.push(message(&parts));
    let pointer = layout.fields.len() - 1;
    layout.serializer("CHolder", &[pointer]);
    let serializers = Serializers::from_bytes(&layout.bytes()).expect("the layout is valid");
    let info = message(&[field_bytes(
        1,
        &message(&[field_varint(1, 0), field_bytes(2, b"CHolder")]),
    )]);
    let classes = Classes::new(&serializers, &ClassInfo::decode(&info).unwrap(), 1).unwrap();
    let mut world = World {
        tables: StringTables::default(),
        entities: Entities::new(serializers, classes),
    };
    tick(&mut world, 1);
    world
}

fn holder(world: &mut World, entries: &[(u32, Entry<'_>)]) -> Result<(), String> {
    // One class: its id takes one bit.
    let mut writer = BitWriter::default();
    let mut previous: i64 = -1;
    for &(index, entry) in entries {
        writer.ubitvar((i64::from(index) - previous - 1) as u32);
        previous = i64::from(index);
        match entry {
            Entry::Create { serial, values, .. } => {
                writer
                    .bits(2, 2)
                    .bits(0, 1)
                    .bits(serial, SERIAL_BITS)
                    .varint32(0);
                write_update(&mut writer, values);
            }
            Entry::Update { values, .. } => {
                writer.bits(0, 2);
                write_update(&mut writer, values);
            }
            _ => unreachable!("the tests create and update"),
        }
    }
    let packet = Packet::default().bytes_of(entries.len() as i32, writer.finish());
    apply(world, &packet)
}

#[test]
fn a_polymorphic_pointer_selects_the_fields_below_it_and_changing_it_drops_them() {
    let mut world = polymorphic();
    let create = Entry::Create {
        class: 0,
        serial: 1,
        values: &[(&[0], Alt(Some(0))), (&[0, 0], Signed(7))],
    };
    holder(&mut world, &[(0, create)]).unwrap();
    assert_eq!(
        world
            .entities
            .path(0, "m_pBase.m_iA")
            .unwrap_err()
            .to_string(),
        "component 1 of the field path goes below a polymorphic pointer that is not set"
    );
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.i32(&fp(&[0, 0])), Some(7));
    assert_eq!(
        world.entities.path_in(entity, "m_pBase.m_iA").unwrap(),
        fp(&[0, 0])
    );
    assert_eq!(
        world
            .entities
            .path_in(entity, "m_pBase.m_flB")
            .unwrap_err()
            .to_string(),
        "no field named \"m_flB\" at name segment 1"
    );
    tick(&mut world, 2);
    let switch = Entry::Update {
        visibility: 0,
        values: &[(&[0], Alt(Some(1))), (&[0, 0], Float(2.5))],
    };
    holder(&mut world, &[(0, switch)]).unwrap();
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.f32(&fp(&[0, 0])), Some(2.5));
    assert_eq!(entity.len(), 2);
    assert_eq!(
        world.entities.name_in(entity, &fp(&[0, 0])).unwrap(),
        "m_pBase.m_flB"
    );
    tick(&mut world, 3);
    let clear = Entry::Update {
        visibility: 0,
        values: &[(&[0], Alt(None))],
    };
    holder(&mut world, &[(0, clear)]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().len(), 0);
}

#[test]
fn a_polymorphic_pointer_that_selects_an_alternative_it_does_not_have_is_an_error() {
    let mut world = polymorphic();
    let create = Entry::Create {
        class: 0,
        serial: 1,
        values: &[(&[0], Alt(Some(2)))],
    };
    assert_eq!(
        holder(&mut world, &[(0, create)]).unwrap_err(),
        "entities, entity 0 (CHolder) at bit 0: path 0 (0): polymorphic pointer selects type 2, but it has 2"
    );
}
