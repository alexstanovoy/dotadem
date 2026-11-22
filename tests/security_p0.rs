//! Regression tests for P0 security, memory-amplification, state-machine, and panic bugs.

mod common;

use common::*;
use dotadem::bits::BitReader;
use dotadem::field_type::FieldType;
use dotadem::message::demo::{ClassInfo, StringTablesSnapshot};
use dotadem::message::net::{CreateStringTable, PacketEntities, Tick};
use dotadem::string_tables::MAX_KEY_BYTES;
use dotadem::{
    Classes, Entities, EventKind, Fault, FieldOp, FieldPath, Limits, Message, Serializers,
    StringTables,
};

const THING: u32 = 0;
const ID_BITS: u32 = 1;
const SERIAL_BITS: u32 = 17;

const HEALTH: &[u16] = &[0];
const MANA: &[u16] = &[1];
const VALUES: &[u16] = &[2];
const BLOB: &[u16] = &[3];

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

    fn field(&mut self, var_type: &'static str, name: &'static str) -> usize {
        let parts = vec![
            field_varint(1, self.symbol(var_type)),
            field_varint(2, self.symbol(name)),
        ];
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

fn layout() -> (Serializers, Classes) {
    let mut layout = Layout::default();
    let fields = [
        layout.field("int32", "m_iHealth"),
        layout.field("float32", "m_flMana"),
        layout.field("CUtlVector< uint32 >", "m_vecValues"),
        layout.field("CUtlBinaryBlock", "m_blob"),
    ];
    layout.serializer("CThing", &fields);
    let serializers = Serializers::from_bytes(&layout.bytes()).unwrap();
    let info = message(&[field_bytes(
        1,
        &message(&[field_varint(1, 0), field_bytes(2, b"CThing")]),
    )]);
    let classes = Classes::new(&serializers, &ClassInfo::decode(&info).unwrap(), 1).unwrap();
    assert_eq!(classes.id_bits(), ID_BITS);
    (serializers, classes)
}

#[derive(Clone, Copy)]
enum Val<'a> {
    Signed(i32),
    Unsigned(u32),
    Float(f32),
    Blob(&'a [u8]),
}

fn count(writer: &mut BitWriter, value: u32) {
    let widths = [2, 4, 10, 17, 31];
    let class = widths
        .iter()
        .position(|&width| u64::from(value) < 1 << width)
        .unwrap();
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

fn write_paths(writer: &mut BitWriter, paths: &[&[u16]]) {
    let mut previous: Vec<i64> = vec![-1];
    for path in paths {
        let path: Vec<i64> = path.iter().map(|&c| i64::from(c)).collect();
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

fn write_value(writer: &mut BitWriter, value: Val<'_>) {
    match value {
        Val::Signed(n) => {
            writer.varint32(((n << 1) ^ (n >> 31)) as u32);
        }
        Val::Unsigned(n) => {
            writer.varint32(n);
        }
        Val::Float(n) => {
            writer.bits(n.to_bits(), 32);
        }
        Val::Blob(bytes) => {
            writer.varint32(bytes.len() as u32).bytes(bytes);
        }
    }
}

fn write_update(writer: &mut BitWriter, entries: &[(&[u16], Val<'_>)]) {
    let paths: Vec<&[u16]> = entries.iter().map(|&(p, _)| p).collect();
    write_paths(writer, &paths);
    for &(_, val) in entries {
        write_value(writer, val);
    }
}

fn update_bytes(entries: &[(&[u16], Val<'_>)]) -> Vec<u8> {
    let mut writer = BitWriter::default();
    write_update(&mut writer, entries);
    writer.finish()
}

#[derive(Clone, Copy)]
enum Entry<'a> {
    Create {
        class: u32,
        serial: u32,
        values: &'a [(&'a [u16], Val<'a>)],
    },
    Update {
        values: &'a [(&'a [u16], Val<'a>)],
    },
}

fn entity_data(entries: &[(u32, Entry<'_>)]) -> Vec<u8> {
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
                    .varint32(0);
                write_update(&mut writer, values);
            }
            Entry::Update { values } => {
                writer.bits(0, 2);
                write_update(&mut writer, values);
            }
        }
    }
    writer.finish()
}

fn packet_bytes(delta_from: Option<i32>, entries: &[(u32, Entry<'_>)]) -> Vec<u8> {
    let data = entity_data(entries);
    let mut parts = vec![
        field_varint(2, entries.len() as u64),
        field_varint(3, u64::from(delta_from.is_some())),
        field_bytes(7, &data),
    ];
    if let Some(from) = delta_from {
        parts.push(field_varint(6, from as i64 as u64));
    }
    message(&parts)
}

struct World {
    tables: StringTables,
    entities: Entities,
}

fn world_with_limits(limits: Limits) -> World {
    let (serializers, classes) = layout();
    World {
        tables: StringTables::new(limits),
        entities: Entities::with_limits(serializers, classes, limits),
    }
}

fn set_tick(world: &mut World, t: u32) {
    let bytes = message(&[field_varint(1, u64::from(t))]);
    let tick = Tick::decode(&bytes).unwrap();
    world
        .entities
        .apply_message(&Message::Tick(tick), &world.tables)
        .unwrap();
}

fn apply(world: &mut World, bytes: &[u8]) -> Result<(), String> {
    let packet = PacketEntities::decode(bytes).unwrap();
    world
        .entities
        .apply(&packet, &world.tables)
        .map_err(|e| e.to_string())
}

fn create_baseline_table(tables: &mut StringTables, entries: &[(u32, Vec<u8>)]) {
    let mut writer = BitWriter::default();
    for (class_id, value) in entries {
        let key = class_id.to_string();
        writer
            .bits(1, 1)
            .bits(1, 1)
            .bits(0, 1)
            .bytes(key.as_bytes())
            .bits(0, 8)
            .bits(1, 1)
            .ubitvar(value.len() as u32)
            .bytes(value);
    }
    let data = writer.finish();
    let bytes = message(&[
        field_bytes(1, b"instancebaseline"),
        field_varint(2, entries.len() as u64),
        field_bytes(7, &data),
        field_varint(10, 1),
    ]);
    let create = CreateStringTable::decode(&bytes).unwrap();
    tables.create(&create, |_, _| {}).unwrap();
}

fn fp(components: &[u16]) -> FieldPath {
    FieldPath::new(components).unwrap()
}

// --- P0 #1: Entity heap amplification ---

#[test]
fn p0_1_blob_baseline_amplification_is_bounded() {
    let mut world = world_with_limits(Limits::DEFAULT);
    // ~1 MiB blob in class baseline (fits MAX_STRING_TABLE_VALUE_BYTES with field-path header).
    let blob = vec![0xABu8; (1 << 20) - 64];
    create_baseline_table(
        &mut world.tables,
        &[(THING, update_bytes(&[(BLOB, Val::Blob(&blob))]))],
    );
    // Try to instantiate 300 entities (300 MiB > 256 MiB MAX_ENTITY_BYTES).
    let entries: Vec<(u32, Entry<'_>)> = (0..300)
        .map(|i| {
            (
                i,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[],
                },
            )
        })
        .collect();
    let err = apply(&mut world, &packet_bytes(None, &entries)).unwrap_err();
    assert!(
        err.contains("bytes"),
        "expected byte-budget error, got: {err}"
    );
}

#[test]
fn p0_1_deferred_bytes_budget_is_enforced() {
    let limits = Limits {
        max_deferred_bytes: 256,
        ..Limits::DEFAULT
    };
    let mut world = world_with_limits(limits);
    set_tick(&mut world, 1);
    apply(&mut world, &packet_bytes(None, &[])).unwrap();
    // Defer a packet with a 200-byte blob (fits within 256 bytes).
    set_tick(&mut world, 2);
    let blob = vec![0xCDu8; 200];
    apply(
        &mut world,
        &packet_bytes(
            Some(100),
            &[(
                0,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[(BLOB, Val::Blob(&blob))],
                },
            )],
        ),
    )
    .unwrap();
    // A second deferred 200-byte packet exceeds max_deferred_bytes = 256.
    set_tick(&mut world, 3);
    let err = apply(
        &mut world,
        &packet_bytes(
            Some(100),
            &[(
                1,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[(BLOB, Val::Blob(&blob))],
                },
            )],
        ),
    )
    .unwrap_err();
    assert_eq!(
        err,
        "entities: more than 256 deferred bytes wait for an update they are from"
    );
}

// --- P0 #2: Deferred PacketEntities scheduler ---

#[test]
fn p0_2_too_many_deferred_packets_returns_error() {
    let limits = Limits {
        max_deferred_packets: 2,
        ..Limits::DEFAULT
    };
    let mut world = world_with_limits(limits);
    set_tick(&mut world, 1);
    apply(
        &mut world,
        &packet_bytes(
            None,
            &[(
                0,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[(HEALTH, Val::Signed(1))],
                },
            )],
        ),
    )
    .unwrap();
    for t in 2..=3 {
        set_tick(&mut world, t);
        apply(
            &mut world,
            &packet_bytes(
                Some(100),
                &[(
                    0,
                    Entry::Update {
                        values: &[(HEALTH, Val::Signed(t as i32))],
                    },
                )],
            ),
        )
        .unwrap();
    }
    set_tick(&mut world, 4);
    let err = apply(
        &mut world,
        &packet_bytes(
            Some(100),
            &[(
                0,
                Entry::Update {
                    values: &[(HEALTH, Val::Signed(4))],
                },
            )],
        ),
    )
    .unwrap_err();
    assert_eq!(
        err,
        "entities: more than 2 delta updates wait for an update they are from"
    );
}

#[test]
fn p0_2_same_tick_deferred_packets_both_apply_in_order() {
    let mut world = world_with_limits(Limits::DEFAULT);
    set_tick(&mut world, 10);
    apply(
        &mut world,
        &packet_bytes(
            None,
            &[(
                0,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[(HEALTH, Val::Signed(1)), (MANA, Val::Float(1.0))],
                },
            )],
        ),
    )
    .unwrap();
    // Two deferred packets at the SAME server_tick = 11.
    set_tick(&mut world, 11);
    apply(
        &mut world,
        &packet_bytes(
            Some(12),
            &[(
                0,
                Entry::Update {
                    values: &[(HEALTH, Val::Signed(2))],
                },
            )],
        ),
    )
    .unwrap();
    apply(
        &mut world,
        &packet_bytes(
            Some(12),
            &[(
                0,
                Entry::Update {
                    values: &[(MANA, Val::Float(9.0))],
                },
            )],
        ),
    )
    .unwrap();
    // Now tick 12 arrives: both deferred packets must apply!
    set_tick(&mut world, 12);
    apply(&mut world, &packet_bytes(Some(10), &[])).unwrap();
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.i32(&fp(HEALTH)), Some(2));
    assert_eq!(entity.f32(&fp(MANA)), Some(9.0));
}

#[test]
fn p0_2_deferred_packet_does_not_flush_before_delta_from() {
    let mut world = world_with_limits(Limits::DEFAULT);
    set_tick(&mut world, 10);
    apply(
        &mut world,
        &packet_bytes(
            None,
            &[(
                0,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[(HEALTH, Val::Signed(1))],
                },
            )],
        ),
    )
    .unwrap();
    // Deferred packet waiting for tick 20, arriving at tick 11.
    set_tick(&mut world, 11);
    apply(
        &mut world,
        &packet_bytes(
            Some(20),
            &[(
                0,
                Entry::Update {
                    values: &[(HEALTH, Val::Signed(99))],
                },
            )],
        ),
    )
    .unwrap();
    // Tick 15 arrives (delta_from = 10): entities_tick becomes 15 < 20, so deferred MUST NOT flush.
    set_tick(&mut world, 15);
    apply(
        &mut world,
        &packet_bytes(
            Some(10),
            &[(
                0,
                Entry::Update {
                    values: &[(MANA, Val::Float(5.0))],
                },
            )],
        ),
    )
    .unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(1));
    assert_eq!(world.entities.get(0).unwrap().f32(&fp(MANA)), Some(5.0));
    // Tick 20 arrives: NOW deferred flushes.
    set_tick(&mut world, 20);
    apply(&mut world, &packet_bytes(Some(15), &[])).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(99));
}

#[test]
fn p0_2_negative_delta_from_is_not_self_referential_at_no_tick() {
    let mut world = world_with_limits(Limits::DEFAULT);
    set_tick(&mut world, u32::MAX);
    apply(
        &mut world,
        &packet_bytes(
            Some(-1),
            &[(
                0,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[(HEALTH, Val::Signed(7))],
                },
            )],
        ),
    )
    .unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(7));
}

// --- P0 #3: Atomic State::apply, ClearAllStringTables, Op::Recreate diff ---

#[test]
fn p0_3_state_apply_over_budget_leaves_prior_values_unchanged() {
    let limits = Limits {
        max_entity_values: 1,
        ..Limits::DEFAULT
    };
    let mut world = world_with_limits(limits);
    apply(
        &mut world,
        &packet_bytes(
            None,
            &[(
                0,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[(HEALTH, Val::Signed(10))],
                },
            )],
        ),
    )
    .unwrap();
    // Overwrite HEALTH to 99 AND insert MANA -> exceeds max_entity_values = 1.
    let err = apply(
        &mut world,
        &packet_bytes(
            None,
            &[(
                0,
                Entry::Update {
                    values: &[(HEALTH, Val::Signed(99)), (MANA, Val::Float(5.0))],
                },
            )],
        ),
    )
    .unwrap_err();
    assert!(err.contains("more than 1 values"), "{err}");
    // Prior value MUST remain 10 (atomic failure).
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(10));
}

#[test]
fn p0_3_clear_all_string_tables_invalidates_cached_baselines() {
    // Budget allows 2 values: 1 in cached baseline + 1 in entity 0.
    // After clearing string tables (no new baseline), creating entity 1 should
    // release the stale cached baseline so its budget is freed.
    let limits = Limits {
        max_entity_values: 2,
        ..Limits::DEFAULT
    };
    let mut world = world_with_limits(limits);
    create_baseline_table(
        &mut world.tables,
        &[(THING, update_bytes(&[(HEALTH, Val::Signed(10))]))],
    );
    apply(
        &mut world,
        &packet_bytes(
            None,
            &[(
                0,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[],
                },
            )],
        ),
    )
    .unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(10));

    // Clear all string tables, then create entity 1 with HEALTH = 20.
    // Without generation invalidation, the stale cached baseline still holds 1 value of budget
    // and entity 1 would fail with TooManyValues!
    world.tables.clear();
    apply(
        &mut world,
        &packet_bytes(
            None,
            &[(
                1,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[(HEALTH, Val::Signed(20))],
                },
            )],
        ),
    )
    .unwrap();
    assert_eq!(world.entities.get(1).unwrap().i32(&fp(HEALTH)), Some(20));
}

#[test]
fn p0_3_recreate_emits_removed_dynamic_keys() {
    let mut world = world_with_limits(Limits::DEFAULT);
    set_tick(&mut world, 1);
    apply(
        &mut world,
        &packet_bytes(
            None,
            &[(
                0,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[
                        (HEALTH, Val::Signed(1)),
                        (VALUES, Val::Unsigned(2)),
                        (&[2, 0], Val::Unsigned(10)),
                        (&[2, 1], Val::Unsigned(20)),
                    ],
                },
            )],
        ),
    )
    .unwrap();
    set_tick(&mut world, 2);
    // Recreate with same serial, dropping element [2, 1].
    apply(
        &mut world,
        &packet_bytes(
            Some(1),
            &[(
                0,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[
                        (HEALTH, Val::Signed(1)),
                        (VALUES, Val::Unsigned(1)),
                        (&[2, 0], Val::Unsigned(10)),
                    ],
                },
            )],
        ),
    )
    .unwrap();
    let updated: Vec<_> = world
        .entities
        .events()
        .iter()
        .filter(|e| e.kind == EventKind::Updated)
        .map(|e| world.entities.changed_paths(e).to_vec())
        .collect();
    assert_eq!(updated, vec![vec![fp(&[2, 1])]]);
}

// --- P0 #4: Safe-Rust panics, merge_snapshot, FieldType::parse ---

#[test]
fn p0_4_classes_with_zero_max_classes_returns_error() {
    let (serializers, _) = layout();
    let info = message(&[field_bytes(
        1,
        &message(&[field_varint(1, 0), field_bytes(2, b"CThing")]),
    )]);
    let limits = Limits {
        max_classes: 0,
        ..Limits::DEFAULT
    };
    let err = Classes::with_limits(&serializers, &ClassInfo::decode(&info).unwrap(), 1, &limits)
        .unwrap_err();
    assert!(err.to_string().contains("limit of 0"), "{err}");
}

#[test]
fn p0_4_bit_reader_read_bytes_overflow_returns_truncated() {
    let mut reader = BitReader::new(&[0u8; 4]);
    let err = reader.read_bytes(1usize << 61).unwrap_err();
    assert!(matches!(err, Fault::TruncatedBits { .. }), "{err:?}");
}

#[test]
fn p0_4_merge_snapshot_enforces_key_and_value_limits() {
    let limits = Limits {
        max_string_table_value_bytes: 16,
        ..Limits::DEFAULT
    };
    let mut tables = StringTables::new(limits);
    create_baseline_table(&mut tables, &[]);

    // Oversized key (> MAX_KEY_BYTES)
    let big_key = vec![b'k'; MAX_KEY_BYTES + 1];
    let snap_big_key = message(&[field_bytes(
        1,
        &message(&[
            field_bytes(1, b"instancebaseline"),
            field_bytes(2, &message(&[field_bytes(1, &big_key)])),
        ]),
    )]);
    let err = tables
        .apply_snapshot(
            &StringTablesSnapshot::decode(&snap_big_key).unwrap(),
            |_, _| {},
        )
        .unwrap_err();
    assert!(
        matches!(
            err.fault,
            Fault::StringTableLimit {
                what: "bytes in a key",
                ..
            }
        ),
        "{err}"
    );

    // Oversized value (> max_string_table_value_bytes = 16)
    let big_val = vec![b'v'; 32];
    let snap_big_val = message(&[field_bytes(
        1,
        &message(&[
            field_bytes(1, b"instancebaseline"),
            field_bytes(
                2,
                &message(&[field_bytes(1, b"0"), field_bytes(2, &big_val)]),
            ),
        ]),
    )]);
    let err = tables
        .apply_snapshot(
            &StringTablesSnapshot::decode(&snap_big_val).unwrap(),
            |_, _| {},
        )
        .unwrap_err();
    assert!(
        matches!(
            err.fault,
            Fault::StringTableLimit {
                what: "bytes in a value",
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn p0_4_field_type_parse_rejects_oversized_crafted_input_fast() {
    let crafted = "<  >".repeat(25_000) + "x";
    let err = FieldType::parse(&crafted).unwrap_err();
    assert!(err.to_string().contains("limit"), "{err}");
}
