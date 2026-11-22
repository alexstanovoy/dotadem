//! Regression tests for P0 security, memory-amplification, state-machine, and panic bugs.

mod common;

use common::*;
use dotadem::bits::BitReader;
use dotadem::entities::MAX_ENTITIES;
use dotadem::field_type::FieldType;
use dotadem::message::demo::{ClassInfo, StringTablesSnapshot};
use dotadem::message::net::{CreateStringTable, PacketEntities, Tick, UpdateStringTable};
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
    // Two deferred packets at the SAME server_tick = 11 writing the SAME field:
    // second must NOT overwrite first in the queue, and FIFO order must leave HEALTH == 3.
    set_tick(&mut world, 11);
    apply(
        &mut world,
        &packet_bytes(
            Some(12),
            &[(
                0,
                Entry::Update {
                    values: &[(HEALTH, Val::Signed(2)), (MANA, Val::Float(9.0))],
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
                    values: &[(HEALTH, Val::Signed(3))],
                },
            )],
        ),
    )
    .unwrap();
    // Now tick 12 arrives: both deferred packets must apply in FIFO order!
    set_tick(&mut world, 12);
    apply(&mut world, &packet_bytes(Some(10), &[])).unwrap();
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.i32(&fp(HEALTH)), Some(3));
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
    let err = reader.read_bytes(usize::MAX).unwrap_err();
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

#[test]
fn p0_4_field_type_parse_handles_adversarial_input_within_limit_linearly() {
    // 1,001 bytes <= MAX_TYPE_NAME_LEN: exercises split_name directly.
    let crafted = "<  >".repeat(250) + "x";
    let parsed = FieldType::parse(&crafted).unwrap();
    assert_eq!(parsed.base(), crafted);
    assert!(parsed.generic().is_none());
    assert!(!parsed.is_pointer());
    assert!(parsed.element_count().is_none());
}

// --- Review Round 1 fixes: CRITICAL-1, HIGH-2, HIGH-3, MEDIUM-5, MEDIUM-6 ---

#[test]
fn critical_1_class_baseline_revision_invalidation_and_empty_clears_slot() {
    // Budget allows 3 values: 1 in cached baseline + 2 in entities.
    let limits = Limits {
        max_entity_values: 3,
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

    // Update entry 0 to a new baseline value (HEALTH = 42): revision bumps, cache reparses.
    let new_raw = update_bytes(&[(HEALTH, Val::Signed(42))]);
    let mut writer = BitWriter::default();
    writer
        .bits(1, 1)
        .bits(0, 1)
        .bits(1, 1)
        .ubitvar(new_raw.len() as u32)
        .bytes(&new_raw);
    let update_msg = message(&[
        field_varint(1, 0),
        field_varint(2, 1),
        field_bytes(3, &writer.finish()),
    ]);
    world
        .tables
        .update(&UpdateStringTable::decode(&update_msg).unwrap(), |_, _| {})
        .unwrap();
    apply(
        &mut world,
        &packet_bytes(
            None,
            &[(
                0,
                Entry::Create {
                    class: THING,
                    serial: 2,
                    values: &[],
                },
            )],
        ),
    )
    .unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(42));
    // Create entity 1 using the cached baseline (now 1 cached + 2 entities = 3 values).
    apply(
        &mut world,
        &packet_bytes(
            None,
            &[(
                1,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[],
                },
            )],
        ),
    )
    .unwrap();
    assert_eq!(world.entities.get(1).unwrap().i32(&fp(HEALTH)), Some(42));

    // Update entry 0 to an empty value: cached baseline slot must be cleared so its budget is freed
    // and entity 2 can take the 3rd value slot!
    let mut empty_writer = BitWriter::default();
    empty_writer.bits(1, 1).bits(0, 1).bits(1, 1).ubitvar(0);
    let empty_msg = message(&[
        field_varint(1, 0),
        field_varint(2, 1),
        field_bytes(3, &empty_writer.finish()),
    ]);
    world
        .tables
        .update(&UpdateStringTable::decode(&empty_msg).unwrap(), |_, _| {})
        .unwrap();
    apply(
        &mut world,
        &packet_bytes(
            None,
            &[(
                2,
                Entry::Create {
                    class: THING,
                    serial: 1,
                    values: &[(HEALTH, Val::Signed(77))],
                },
            )],
        ),
    )
    .unwrap();
    assert_eq!(world.entities.get(2).unwrap().i32(&fp(HEALTH)), Some(77));
}

#[test]
fn high_2_changed_paths_and_alternate_baselines_are_bounded() {
    // 1. Entities::changed is bounded by max_entity_bytes.
    let limits = Limits {
        max_entity_bytes: 160,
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
                    values: &[(HEALTH, Val::Signed(1))],
                },
            )],
        ),
    )
    .unwrap();
    // Create a second entity with enough updates in one packet so `changed` exceeds 160 bytes.
    // Each FieldPath is 16 bytes -> 11 paths = 176 bytes > 160.
    let mut updates = Vec::new();
    for i in 1..=12u32 {
        updates.push((
            i,
            Entry::Create {
                class: THING,
                serial: 1,
                values: &[(HEALTH, Val::Signed(1))],
            },
        ));
    }
    // Use a larger budget to create, or test directly with 2 entities and 11-byte limit:
    drop(updates);
    let tiny_limits = Limits {
        max_entity_bytes: std::mem::size_of::<FieldPath>() * 2 + 64,
        ..Limits::DEFAULT
    };
    let mut tiny = world_with_limits(tiny_limits);
    // Entity 0 with 1 value (key+Value = 40 bytes).
    apply(
        &mut tiny,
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
    // Now set max_entity_bytes to just below size_of::<FieldPath>() so even 1 changed path fails.
    let mut tiny2 = world_with_limits(Limits {
        max_entity_bytes: std::mem::size_of::<FieldPath>() - 1,
        ..Limits::DEFAULT
    });
    apply(
        &mut tiny2,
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
    let err = apply(
        &mut tiny2,
        &packet_bytes(
            None,
            &[(
                0,
                Entry::Update {
                    values: &[(VALUES, Val::Unsigned(0))],
                },
            )],
        ),
    )
    .unwrap_err();
    assert!(err.contains("bytes"), "expected TooManyBytes, got: {err}");

    // 2. Body::alternate_baselines > MAX_ENTITIES is rejected.
    let alt_entry = message(&[field_varint(1, 0), field_varint(2, 0)]);
    let mut parts = vec![field_varint(2, 0), field_bytes(7, &[])];
    for _ in 0..=MAX_ENTITIES {
        parts.push(field_bytes(15, &alt_entry));
    }
    let packet = message(&parts);
    let err = apply(&mut world, &packet).unwrap_err();
    assert!(
        err.contains(&MAX_ENTITIES.to_string()),
        "expected alternate_baselines cap error, got: {err}"
    );
}

#[test]
fn high_3_non_ascending_child_drop_after_vector_length_is_not_lost() {
    // Build a serializer with a vector of structs `CWrap { m_pInner: CInner* }` where `CInner { m_val: int32 }`.
    let mut l = Layout::default();
    let val = l.field("int32", "m_val");
    l.serializer("CInner", &[val]);
    let ptr_field = {
        let parts = vec![
            field_varint(1, l.symbol("CInner*")),
            field_varint(2, l.symbol("m_pInner")),
            field_varint(7, l.symbol("CInner")),
            field_varint(8, 0),
        ];
        l.fields.push(message(&parts));
        l.fields.len() - 1
    };
    l.serializer("CWrap", &[ptr_field]);
    let vec_field = {
        let parts = vec![
            field_varint(1, l.symbol("CUtlVector< CWrap >")),
            field_varint(2, l.symbol("m_vecWraps")),
            field_varint(7, l.symbol("CWrap")),
            field_varint(8, 0),
        ];
        l.fields.push(message(&parts));
        l.fields.len() - 1
    };
    l.serializer("COuter", &[vec_field]);
    let serializers = Serializers::from_bytes(&l.bytes()).unwrap();
    let info = message(&[field_bytes(
        1,
        &message(&[field_varint(1, 0), field_bytes(2, b"COuter")]),
    )]);
    let classes = Classes::new(&serializers, &ClassInfo::decode(&info).unwrap(), 1).unwrap();
    let mut entities = Entities::new(serializers, classes);
    let tables = StringTables::default();

    // Create entity 0 with vector length 3: elements 0 and 2 have set pointers with m_val.
    let mut w = BitWriter::default();
    w.ubitvar(0)
        .bits(2, 2)
        .bits(0, 1)
        .bits(1, SERIAL_BITS)
        .varint32(0);
    write_paths(
        &mut w,
        &[&[0], &[0, 0, 0], &[0, 0, 0, 0], &[0, 2, 0], &[0, 2, 0, 0]],
    );
    w.varint32(3); // vector len = 3
    w.bits(1, 1); // [0, 0, 0] pointer = true
    w.varint32(20); // [0, 0, 0, 0] = 10 (zigzag 20)
    w.bits(1, 1); // [0, 2, 0] pointer = true
    w.varint32(40); // [0, 2, 0, 0] = 20 (zigzag 40)
    let create_pkt = message(&[field_varint(2, 1), field_bytes(7, &w.finish())]);
    entities
        .apply(&PacketEntities::decode(&create_pkt).unwrap(), &tables)
        .unwrap();
    assert_eq!(entities.get(0).unwrap().i32(&fp(&[0, 0, 0, 0])), Some(10));
    assert_eq!(entities.get(0).unwrap().i32(&fp(&[0, 2, 0, 0])), Some(20));

    // Update: set vector length to 2 (drops [0, 2..]) AND clear pointer [0, 0, 0] (drops [0, 0, 0..]).
    // [0, 2..] is queued BEFORE [0, 0, 0..], so the second drop range precedes the first!
    let mut w2 = BitWriter::default();
    w2.ubitvar(0).bits(0, 2);
    write_paths(&mut w2, &[&[0], &[0, 0, 0]]);
    w2.varint32(2); // vector len = 2 (drops [0, 2, 0] and [0, 2, 0, 0])
    w2.bits(0, 1); // [0, 0, 0] pointer = false (drops [0, 0, 0] and [0, 0, 0, 0])
    let update_pkt = message(&[field_varint(2, 1), field_bytes(7, &w2.finish())]);
    entities
        .apply(&PacketEntities::decode(&update_pkt).unwrap(), &tables)
        .unwrap();
    let entity = entities.get(0).unwrap();
    assert_eq!(entity.u32(&fp(&[0])), Some(2));
    assert_eq!(entity.get(&fp(&[0, 0, 0])), None);
    assert_eq!(entity.get(&fp(&[0, 0, 0, 0])), None);
    assert_eq!(entity.get(&fp(&[0, 2, 0])), None);
    assert_eq!(entity.get(&fp(&[0, 2, 0, 0])), None);
}

#[test]
fn medium_5_update_only_packet_after_clear_reclaims_baseline_budget() {
    // Budget allows 2 values: 1 cached baseline + 1 in entity 0.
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

    // Clear string tables, then send an Update-only packet adding MANA to entity 0.
    // Without eager invalidation in process(), cached baseline still holds 1 value and MANA fails!
    world.tables.clear();
    apply(
        &mut world,
        &packet_bytes(
            None,
            &[(
                0,
                Entry::Update {
                    values: &[(MANA, Val::Float(5.0))],
                },
            )],
        ),
    )
    .unwrap();
    assert_eq!(world.entities.get(0).unwrap().f32(&fp(MANA)), Some(5.0));
}

#[test]
fn medium_6_recreate_polymorphic_leaf_to_non_leaf_emits_change() {
    // Alternative 0 (`CAltLeaf`): field 0 is `uint32` (leaf Value).
    // Alternative 1 (`CAltVec`): field 0 is `CUtlVector< uint32 >` (non-leaf Vector, also stores Value::U32(0)!).
    let mut l = Layout::default();
    let f_leaf = l.field("uint32", "m_leaf");
    l.serializer("CAltLeaf", &[f_leaf]);
    let f_vec = l.field("CUtlVector< uint32 >", "m_vec");
    l.serializer("CAltVec", &[f_vec]);
    let poly_field = {
        let alt0 = l.symbol("CAltLeaf");
        let alt1 = message(&[field_varint(1, l.symbol("CAltVec")), field_varint(2, 0)]);
        let parts = vec![
            field_varint(1, l.symbol("CAltBase*")),
            field_varint(2, l.symbol("m_poly")),
            field_varint(7, alt0),
            field_varint(8, 0),
            field_bytes(11, &alt1),
        ];
        l.fields.push(message(&parts));
        l.fields.len() - 1
    };
    l.serializer("CHolder", &[poly_field]);
    let serializers = Serializers::from_bytes(&l.bytes()).unwrap();
    let info = message(&[field_bytes(
        1,
        &message(&[field_varint(1, 0), field_bytes(2, b"CHolder")]),
    )]);
    let classes = Classes::new(&serializers, &ClassInfo::decode(&info).unwrap(), 1).unwrap();
    let mut entities = Entities::new(serializers, classes);
    let tables = StringTables::default();

    // Create entity 0 with alternative 0 (leaf uint32 = 1 at [0, 0]).
    let mut w1 = BitWriter::default();
    w1.ubitvar(0)
        .bits(2, 2)
        .bits(0, 1)
        .bits(1, SERIAL_BITS)
        .varint32(0);
    write_paths(&mut w1, &[&[0], &[0, 0]]);
    w1.bits(1, 1).ubitvar(0); // alt 0
    w1.varint32(1); // leaf = 1
    let pkt1 = message(&[field_varint(2, 1), field_bytes(7, &w1.finish())]);
    entities
        .apply(&PacketEntities::decode(&pkt1).unwrap(), &tables)
        .unwrap();

    // Recreate entity 0 with same serial, switching to alternative 1 (vector len = 1 at [0, 0]).
    // Both store Value::U32(1) at [0, 0], so same_value is true, yet [0, 0] changed from leaf -> non-leaf!
    let mut w2 = BitWriter::default();
    w2.ubitvar(0)
        .bits(2, 2)
        .bits(0, 1)
        .bits(1, SERIAL_BITS)
        .varint32(0);
    write_paths(&mut w2, &[&[0], &[0, 0]]);
    w2.bits(1, 1).ubitvar(1); // alt 1
    w2.varint32(1); // vector len = 1 (stored as Value::U32(1))
    let pkt2 = message(&[field_varint(2, 1), field_bytes(7, &w2.finish())]);
    entities
        .apply(&PacketEntities::decode(&pkt2).unwrap(), &tables)
        .unwrap();

    let updated: Vec<_> = entities
        .events()
        .iter()
        .filter(|e| e.kind == EventKind::Updated)
        .map(|e| entities.changed_paths(e).to_vec())
        .collect();
    assert_eq!(updated, vec![vec![fp(&[0, 0])]]);
}
