//! Regression tests for P0 security, memory-amplification, state-machine, and panic bugs.

mod common;

use common::*;
use dotadem::bits::BitReader;
use dotadem::entities::MAX_ENTITIES;
use dotadem::field_type::FieldType;
use dotadem::message::demo::{ClassInfo, StringTablesSnapshot};
use dotadem::message::net::{PacketEntities, Tick, UpdateStringTable};
use dotadem::string_tables::MAX_KEY_BYTES;
use dotadem::{
    Classes, Entities, EventKind, Fault, FieldPath, Limits, Message, Serializers, StringTables,
};

const THING: u32 = 0;
const ID_BITS: u32 = 1;
const SERIAL_BITS: u32 = 17;

const HEALTH: &[u16] = &[0];
const MANA: &[u16] = &[1];
const VALUES: &[u16] = &[2];
const BLOB: &[u16] = &[3];

fn layout() -> (Serializers, Classes) {
    let mut b = SerializerBuilder::default();
    b.serializer(
        "CThing",
        vec![
            value("int32", "m_iHealth"),
            value("float32", "m_flMana"),
            value("CUtlVector< uint32 >", "m_vecValues"),
            value("CUtlBinaryBlock", "m_blob"),
        ],
    );
    let serializers = b.build();
    let classes = classes_for(&serializers, &[(0, "CThing")]);
    assert_eq!(classes.id_bits(), ID_BITS);
    (serializers, classes)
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
    let converted: Vec<(u32, EntityEntry<'_>)> = entries
        .iter()
        .map(|&(index, entry)| {
            (
                index,
                match entry {
                    Entry::Create {
                        class,
                        serial,
                        values,
                    } => EntityEntry::Create {
                        class,
                        serial,
                        values,
                    },
                    Entry::Update { values } => EntityEntry::Update {
                        visibility: 0,
                        values,
                    },
                },
            )
        })
        .collect();
    encode_entity_data(&converted, &[], ID_BITS, 0, false)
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

fn create_baseline(tables: &mut StringTables, entries: &[(u32, Vec<u8>)]) {
    create_baseline_table(tables, entries, true);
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
    create_baseline(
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
    create_baseline(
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
    create_baseline(&mut tables, &[]);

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
    create_baseline(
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
    // 1. Entities::changed is bounded by max_entity_bytes (just below size_of::<FieldPath>()).
    let mut tiny = world_with_limits(Limits {
        max_entity_bytes: std::mem::size_of::<FieldPath>() - 1,
        ..Limits::DEFAULT
    });
    apply(
        &mut tiny,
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
        &mut tiny,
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
    let mut world = world_with_limits(Limits::DEFAULT);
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
    let mut b = SerializerBuilder::default();
    b.serializer("CInner", vec![value("int32", "m_val")]);
    b.serializer("CWrap", vec![naming("CInner*", "m_pInner", "CInner")]);
    b.serializer(
        "COuter",
        vec![naming("CUtlVector< CWrap >", "m_vecWraps", "CWrap")],
    );
    let serializers = b.build();
    let classes = classes_for(&serializers, &[(0, "COuter")]);
    let mut entities = Entities::new(serializers, classes);
    let tables = StringTables::default();

    // Create entity 0 with vector length 3: elements 0 and 2 have set pointers with m_val.
    let mut w = BitWriter::default();
    w.ubitvar(0)
        .bits(2, 2)
        .bits(0, 1)
        .bits(1, SERIAL_BITS)
        .varint32(0)
        .write_paths(&[&[0], &[0, 0, 0], &[0, 0, 0, 0], &[0, 2, 0], &[0, 2, 0, 0]])
        .varint32(3) // vector len = 3
        .bits(1, 1) // [0, 0, 0] pointer = true
        .varint32(20) // [0, 0, 0, 0] = 10 (zigzag 20)
        .bits(1, 1) // [0, 2, 0] pointer = true
        .varint32(40); // [0, 2, 0, 0] = 20 (zigzag 40)
    let create_pkt = message(&[field_varint(2, 1), field_bytes(7, &w.finish())]);
    entities
        .apply(&PacketEntities::decode(&create_pkt).unwrap(), &tables)
        .unwrap();
    assert_eq!(entities.get(0).unwrap().i32(&fp(&[0, 0, 0, 0])), Some(10));
    assert_eq!(entities.get(0).unwrap().i32(&fp(&[0, 2, 0, 0])), Some(20));

    // Update: set vector length to 2 (drops [0, 2..]) AND clear pointer [0, 0, 0] (drops [0, 0, 0..]).
    // [0, 2..] is queued BEFORE [0, 0, 0..], so the second drop range precedes the first!
    let mut w2 = BitWriter::default();
    w2.ubitvar(0)
        .bits(0, 2)
        .write_paths(&[&[0], &[0, 0, 0]])
        .varint32(2) // vector len = 2 (drops [0, 2, 0] and [0, 2, 0, 0])
        .bits(0, 1); // [0, 0, 0] pointer = false (drops [0, 0, 0] and [0, 0, 0, 0])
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
    create_baseline(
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
    let mut b = SerializerBuilder::default();
    b.serializer("CAltLeaf", vec![value("uint32", "m_leaf")]);
    b.serializer("CAltVec", vec![value("CUtlVector< uint32 >", "m_vec")]);
    b.serializer(
        "CHolder",
        vec![Spec {
            alternatives: vec![("CAltVec", 0)],
            ..naming("CAltBase*", "m_poly", "CAltLeaf")
        }],
    );
    let serializers = b.build();
    let classes = classes_for(&serializers, &[(0, "CHolder")]);
    let mut entities = Entities::new(serializers, classes);
    let tables = StringTables::default();

    // Create entity 0 with alternative 0 (leaf uint32 = 1 at [0, 0]).
    let mut w1 = BitWriter::default();
    w1.ubitvar(0)
        .bits(2, 2)
        .bits(0, 1)
        .bits(1, SERIAL_BITS)
        .varint32(0)
        .write_paths(&[&[0], &[0, 0]])
        .bits(1, 1)
        .ubitvar(0) // alt 0
        .varint32(1); // leaf = 1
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
        .varint32(0)
        .write_paths(&[&[0], &[0, 0]])
        .bits(1, 1)
        .ubitvar(1) // alt 1
        .varint32(1); // vector len = 1 (stored as Value::U32(1))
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

#[test]
fn failed_packet_does_not_leak_alternate_baselines() {
    let mut world = world_with_limits(Limits::DEFAULT);
    create_baseline(
        &mut world.tables,
        &[
            (THING, update_bytes(&[(HEALTH, Val::Signed(10))])),
            (99, update_bytes(&[(HEALTH, Val::Signed(999))])),
        ],
    );
    // Packet sets alternate_baseline[0] = entry 1 (HEALTH=999), then fails on truncated entity_data.
    let alt = message(&[field_varint(1, 0), field_varint(2, 1)]);
    let bad_pkt = message(&[
        field_varint(2, 1),
        field_bytes(7, &[]),
        field_bytes(15, &alt),
    ]);
    assert!(apply(&mut world, &bad_pkt).is_err());

    // A subsequent valid create of entity 0 must still use class baseline (HEALTH=10), not leaked 999.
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
}

#[test]
fn alternate_baseline_lifecycle_across_clear_and_slot_replacement() {
    let mut world = world_with_limits(Limits::DEFAULT);
    // Entry 0: class THING (HEALTH=10); Entry 1: alternate (HEALTH=99).
    create_baseline(
        &mut world.tables,
        &[
            (THING, update_bytes(&[(HEALTH, Val::Signed(10))])),
            (99, update_bytes(&[(HEALTH, Val::Signed(99))])),
        ],
    );
    let pkt_with_alt = |entries: &[(u32, Entry<'_>)], alt_entry: u64| {
        let data = entity_data(entries);
        let alt = message(&[field_varint(1, 0), field_varint(2, alt_entry)]);
        message(&[
            field_varint(2, entries.len() as u64),
            field_bytes(7, &data),
            field_bytes(15, &alt),
        ])
    };
    let create = |serial| {
        (
            0,
            Entry::Create {
                class: THING,
                serial,
                values: &[],
            },
        )
    };

    // Create entity 0 (serial 1) with alternate baseline entry 1 -> HEALTH=99.
    apply(&mut world, &pkt_with_alt(&[create(1)], 1)).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(99));

    // (1a) ClearAllStringTables + repopulate with different entry 1 -> Recreate (serial 1)
    // must NOT reuse stale alternate entry 1 from the old generation; falls back to class (HEALTH=20).
    world.tables.clear();
    create_baseline(
        &mut world.tables,
        &[
            (THING, update_bytes(&[(HEALTH, Val::Signed(20))])),
            (99, update_bytes(&[(HEALTH, Val::Signed(777))])),
        ],
    );
    apply(&mut world, &packet_bytes(None, &[create(1)])).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(20));

    // (1b) Replace occupied slot (serial 2, same==false) WITH alternate entry 1 (HEALTH=777):
    // Delete(old) must not wipe the new entity's alternate_baseline, so a later Recreate keeps 777.
    apply(&mut world, &pkt_with_alt(&[create(2)], 1)).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(777));
    apply(&mut world, &packet_bytes(None, &[create(2)])).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(777));

    // (1c) Replace occupied slot (serial 3, same==false) WITHOUT alternate_baseline:
    // must NOT inherit the dead entity's alternate_baseline (777); must use class baseline (20).
    apply(&mut world, &packet_bytes(None, &[create(3)])).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(20));
}

#[test]
fn failed_packets_are_transactional_for_updates_baselines_and_deferred() {
    // (2a) Valid Update on entity 0 + failing entry 1 leaves entity 0 and budget untouched.
    let mut world = world_with_limits(Limits {
        max_entity_values: 2,
        ..Limits::DEFAULT
    });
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
    // Update entity 0 (adds MANA=5.0, consuming 2nd value slot) then fail on MissingEntity at slot 1.
    let err = apply(
        &mut world,
        &packet_bytes(
            None,
            &[
                (
                    0,
                    Entry::Update {
                        values: &[(HEALTH, Val::Signed(99)), (MANA, Val::Float(5.0))],
                    },
                ),
                (1, Entry::Update { values: &[] }),
            ],
        ),
    )
    .unwrap_err();
    assert!(err.contains("does not exist"), "{err}");
    let e0 = world.entities.get(0).unwrap();
    assert_eq!(e0.i32(&fp(HEALTH)), Some(10));
    assert_eq!(e0.get(&fp(MANA)), None);
    // Budget reservation from the rolled-back MANA insert was released, so a valid update fits.
    apply(
        &mut world,
        &packet_bytes(
            None,
            &[(
                0,
                Entry::Update {
                    values: &[(MANA, Val::Float(2.0))],
                },
            )],
        ),
    )
    .unwrap();
    assert_eq!(world.entities.get(0).unwrap().f32(&fp(MANA)), Some(2.0));

    // (2b) Failing update_baseline clone on entity 1 must not commit entity 0 from the same packet.
    let mut b_world = world_with_limits(Limits {
        max_entity_values: 2,
        ..Limits::DEFAULT
    });
    let data = entity_data(&[
        (
            0,
            Entry::Create {
                class: THING,
                serial: 1,
                values: &[(HEALTH, Val::Signed(1))],
            },
        ),
        (
            1,
            Entry::Create {
                class: THING,
                serial: 1,
                values: &[(HEALTH, Val::Signed(2))],
            },
        ),
    ]);
    // update_baseline = true needs 4 values total (2 states + 2 baseline copies) > limit 2.
    let pkt = message(&[
        field_varint(2, 2),
        field_varint(4, 1),
        field_bytes(7, &data),
    ]);
    assert!(apply(&mut b_world, &pkt).is_err());
    assert!(b_world.entities.get(0).is_none());
    assert!(b_world.entities.get(1).is_none());

    // (2c) Malformed non-delta packet must NOT clear queued deferred deltas.
    let mut d_world = world_with_limits(Limits::DEFAULT);
    set_tick(&mut d_world, 1);
    apply(
        &mut d_world,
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
    // Defer a delta from tick 5 that sets HEALTH = 42.
    set_tick(&mut d_world, 6);
    apply(
        &mut d_world,
        &packet_bytes(
            Some(5),
            &[(
                0,
                Entry::Update {
                    values: &[(HEALTH, Val::Signed(42))],
                },
            )],
        ),
    )
    .unwrap();
    // Send a malformed non-delta full packet (updated_entries=1, empty entity_data) -> fails.
    let bad_full = message(&[field_varint(2, 1), field_bytes(7, &[])]);
    assert!(apply(&mut d_world, &bad_full).is_err());
    // Now advance entities_tick to 5 via a valid delta -> deferred tick-6 delta must still drain!
    set_tick(&mut d_world, 5);
    apply(&mut d_world, &packet_bytes(Some(1), &[])).unwrap();
    assert_eq!(d_world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(42));
}
