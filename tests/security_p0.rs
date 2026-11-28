//! Regression tests for P0 security, memory-amplification, state-machine, and panic bugs.

mod common;

use common::*;
use dotadem::bits::BitReader;
use dotadem::entities::MAX_ENTITIES;
use dotadem::field_type::FieldType;
use dotadem::message::demo::{ClassInfo, StringTablesSnapshot};
use dotadem::message::net::UpdateStringTable;
use dotadem::string_tables::MAX_KEY_BYTES;
use dotadem::{Classes, Fault, FieldPath, Limits, Serializers, StringTables};

const THING: u32 = 0;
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
    assert_eq!(classes.id_bits(), 1);
    (serializers, classes)
}

fn world_with_limits(limits: Limits) -> EntityWorld {
    let (serializers, classes) = layout();
    EntityWorld::new(serializers, classes, limits, 0)
}

fn create_baseline(tables: &mut StringTables, entries: &[(u32, Vec<u8>)]) {
    create_baseline_table(tables, entries, true);
}

fn thing<'a>(serial: u32, values: &'a [(&'a [u16], Val<'a>)]) -> EntityEntry<'a> {
    EntityEntry::create(THING, serial, values)
}

fn upd<'a>(values: &'a [(&'a [u16], Val<'a>)]) -> EntityEntry<'a> {
    EntityEntry::update_vis(0, values)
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
    let entries: Vec<_> = (0..300).map(|i| (i, thing(1, &[]))).collect();
    let err = world.apply_entries(None, &entries).unwrap_err();
    assert!(
        err.contains("bytes"),
        "expected byte-budget error, got: {err}"
    );
}

#[test]
fn p0_1_deferred_bytes_budget_is_enforced() {
    let mut world = world_with_limits(Limits {
        max_deferred_bytes: 256,
        ..Limits::DEFAULT
    });
    world.set_tick(1);
    world.apply_entries(None, &[]).unwrap();
    // Defer a packet with a 200-byte blob (fits within 256 bytes).
    world.set_tick(2);
    let blob = vec![0xCDu8; 200];
    world
        .apply_entries(Some(100), &[(0, thing(1, &[(BLOB, Val::Blob(&blob))]))])
        .unwrap();
    // A second deferred 200-byte packet exceeds max_deferred_bytes = 256.
    world.set_tick(3);
    let err = world
        .apply_entries(Some(100), &[(1, thing(1, &[(BLOB, Val::Blob(&blob))]))])
        .unwrap_err();
    assert_eq!(
        err,
        "entities: more than 256 deferred bytes wait for an update they are from"
    );
}

// --- P0 #2: Deferred PacketEntities scheduler ---

#[test]
fn p0_2_too_many_deferred_packets_returns_error() {
    let mut world = world_with_limits(Limits {
        max_deferred_packets: 2,
        ..Limits::DEFAULT
    });
    world.set_tick(1);
    world
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Val::Signed(1))]))])
        .unwrap();
    for t in 2..=3 {
        world.set_tick(t);
        world
            .apply_entries(Some(100), &[(0, upd(&[(HEALTH, Val::Signed(t as i32))]))])
            .unwrap();
    }
    world.set_tick(4);
    let err = world
        .apply_entries(Some(100), &[(0, upd(&[(HEALTH, Val::Signed(4))]))])
        .unwrap_err();
    assert_eq!(
        err,
        "entities: more than 2 delta updates wait for an update they are from"
    );
}

#[test]
fn p0_2_same_tick_deferred_packets_both_apply_in_order() {
    let mut world = world_with_limits(Limits::DEFAULT);
    world.set_tick(10);
    world
        .apply_entries(
            None,
            &[(
                0,
                thing(1, &[(HEALTH, Val::Signed(1)), (MANA, Val::Float(1.0))]),
            )],
        )
        .unwrap();
    // Two deferred packets at the SAME server_tick = 11 writing the SAME field:
    // second must NOT overwrite first in the queue, and FIFO order must leave HEALTH == 3.
    world.set_tick(11);
    world
        .apply_entries(
            Some(12),
            &[(0, upd(&[(HEALTH, Val::Signed(2)), (MANA, Val::Float(9.0))]))],
        )
        .unwrap();
    world
        .apply_entries(Some(12), &[(0, upd(&[(HEALTH, Val::Signed(3))]))])
        .unwrap();
    // Now tick 12 arrives: both deferred packets must apply in FIFO order!
    world.set_tick(12);
    world.apply_entries(Some(10), &[]).unwrap();
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.i32(&fp(HEALTH)), Some(3));
    assert_eq!(entity.f32(&fp(MANA)), Some(9.0));
}

#[test]
fn p0_2_deferred_packet_does_not_flush_before_delta_from() {
    let mut world = world_with_limits(Limits::DEFAULT);
    world.set_tick(10);
    world
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Val::Signed(1))]))])
        .unwrap();
    // Deferred packet waiting for tick 20, arriving at tick 11.
    world.set_tick(11);
    world
        .apply_entries(Some(20), &[(0, upd(&[(HEALTH, Val::Signed(99))]))])
        .unwrap();
    // Tick 15 arrives (delta_from = 10): entities_tick becomes 15 < 20, so deferred MUST NOT flush.
    world.set_tick(15);
    world
        .apply_entries(Some(10), &[(0, upd(&[(MANA, Val::Float(5.0))]))])
        .unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(1));
    assert_eq!(world.entities.get(0).unwrap().f32(&fp(MANA)), Some(5.0));
    // Tick 20 arrives: NOW deferred flushes.
    world.set_tick(20);
    world.apply_entries(Some(15), &[]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(99));
}

#[test]
fn p0_2_negative_delta_from_is_not_self_referential_at_no_tick() {
    let mut world = world_with_limits(Limits::DEFAULT);
    world.set_tick(u32::MAX);
    world
        .apply_entries(Some(-1), &[(0, thing(1, &[(HEALTH, Val::Signed(7))]))])
        .unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(7));
}

// --- P0 #3: Atomic State::apply, ClearAllStringTables, Op::Recreate diff ---

#[test]
fn p0_3_state_apply_over_budget_leaves_prior_values_unchanged() {
    let mut world = world_with_limits(Limits {
        max_entity_values: 1,
        ..Limits::DEFAULT
    });
    world
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Val::Signed(10))]))])
        .unwrap();
    // Overwrite HEALTH to 99 AND insert MANA -> exceeds max_entity_values = 1.
    let err = world
        .apply_entries(
            None,
            &[(
                0,
                upd(&[(HEALTH, Val::Signed(99)), (MANA, Val::Float(5.0))]),
            )],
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
    let mut world = world_with_limits(Limits {
        max_entity_values: 2,
        ..Limits::DEFAULT
    });
    create_baseline(
        &mut world.tables,
        &[(THING, update_bytes(&[(HEALTH, Val::Signed(10))]))],
    );
    world.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(10));

    // Clear all string tables, then create entity 1 with HEALTH = 20.
    // Without generation invalidation, the stale cached baseline still holds 1 value of budget
    // and entity 1 would fail with TooManyValues!
    world.tables.clear();
    world
        .apply_entries(None, &[(1, thing(1, &[(HEALTH, Val::Signed(20))]))])
        .unwrap();
    assert_eq!(world.entities.get(1).unwrap().i32(&fp(HEALTH)), Some(20));
}

#[test]
fn p0_3_recreate_emits_removed_dynamic_keys() {
    let mut world = world_with_limits(Limits::DEFAULT);
    world.set_tick(1);
    world
        .apply_entries(
            None,
            &[(
                0,
                thing(
                    1,
                    &[
                        (HEALTH, Val::Signed(1)),
                        (VALUES, Val::Unsigned(2)),
                        (&[2, 0], Val::Unsigned(10)),
                        (&[2, 1], Val::Unsigned(20)),
                    ],
                ),
            )],
        )
        .unwrap();
    world.set_tick(2);
    // Recreate with same serial, dropping element [2, 1].
    world
        .apply_entries(
            Some(1),
            &[(
                0,
                thing(
                    1,
                    &[
                        (HEALTH, Val::Signed(1)),
                        (VALUES, Val::Unsigned(1)),
                        (&[2, 0], Val::Unsigned(10)),
                    ],
                ),
            )],
        )
        .unwrap();
    assert_eq!(world.changed(), vec![vec![fp(&[2, 1])]]);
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
    let snap_big_key = string_table_snapshot(&[(
        "instancebaseline",
        vec![snapshot_item_bytes(&big_key, None)],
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
    let snap_big_val =
        string_table_snapshot(&[("instancebaseline", vec![snapshot_item("0", Some(&big_val))])]);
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
    let mut world = world_with_limits(Limits {
        max_entity_values: 3,
        ..Limits::DEFAULT
    });
    create_baseline(
        &mut world.tables,
        &[(THING, update_bytes(&[(HEALTH, Val::Signed(10))]))],
    );
    world.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(10));

    let update_entry0 = |tables: &mut StringTables, raw: &[u8]| {
        let mut writer = BitWriter::default();
        writer
            .bits(1, 1)
            .bits(0, 1)
            .bits(1, 1)
            .ubitvar(raw.len() as u32)
            .bytes(raw);
        let msg = update_string_table_msg(0, 1, &writer.finish());
        tables
            .update(&UpdateStringTable::decode(&msg).unwrap(), |_, _| {})
            .unwrap();
    };

    // Update entry 0 to a new baseline value (HEALTH = 42): revision bumps, cache reparses.
    update_entry0(
        &mut world.tables,
        &update_bytes(&[(HEALTH, Val::Signed(42))]),
    );
    world.apply_entries(None, &[(0, thing(2, &[]))]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(42));
    // Create entity 1 using the cached baseline (now 1 cached + 2 entities = 3 values).
    world.apply_entries(None, &[(1, thing(1, &[]))]).unwrap();
    assert_eq!(world.entities.get(1).unwrap().i32(&fp(HEALTH)), Some(42));

    // Update entry 0 to an empty value: cached baseline slot must be cleared so its budget is freed
    // and entity 2 can take the 3rd value slot!
    update_entry0(&mut world.tables, &[]);
    world
        .apply_entries(None, &[(2, thing(1, &[(HEALTH, Val::Signed(77))]))])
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
    tiny.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    let err = tiny
        .apply_entries(None, &[(0, upd(&[(VALUES, Val::Unsigned(0))]))])
        .unwrap_err();
    assert!(err.contains("bytes"), "expected TooManyBytes, got: {err}");

    // 2. Body::alternate_baselines > MAX_ENTITIES is rejected.
    let mut world = world_with_limits(Limits::DEFAULT);
    let mut pkt = world.packet();
    pkt.alternate_baselines = vec![(0, 0); MAX_ENTITIES + 1];
    let err = world.apply(&pkt.bytes(&[], &[])).unwrap_err();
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
    let mut world = EntityWorld::new(serializers, classes, Limits::DEFAULT, 0);

    // Create entity 0 with vector length 3: elements 0 and 2 have set pointers with m_val.
    world
        .apply_entries(
            None,
            &[(
                0,
                EntityEntry::create(
                    0,
                    1,
                    &[
                        (&[0], Val::Unsigned(3)),
                        (&[0, 0, 0], Val::Flag(true)),
                        (&[0, 0, 0, 0], Val::Signed(10)),
                        (&[0, 2, 0], Val::Flag(true)),
                        (&[0, 2, 0, 0], Val::Signed(20)),
                    ],
                ),
            )],
        )
        .unwrap();
    assert_eq!(
        world.entities.get(0).unwrap().i32(&fp(&[0, 0, 0, 0])),
        Some(10)
    );
    assert_eq!(
        world.entities.get(0).unwrap().i32(&fp(&[0, 2, 0, 0])),
        Some(20)
    );

    // Update: set vector length to 2 (drops [0, 2..]) AND clear pointer [0, 0, 0] (drops [0, 0, 0..]).
    // [0, 2..] is queued BEFORE [0, 0, 0..], so the second drop range precedes the first!
    world
        .apply_entries(
            None,
            &[(
                0,
                upd(&[(&[0], Val::Unsigned(2)), (&[0, 0, 0], Val::Flag(false))]),
            )],
        )
        .unwrap();
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.u32(&fp(&[0])), Some(2));
    assert_eq!(entity.get(&fp(&[0, 0, 0])), None);
    assert_eq!(entity.get(&fp(&[0, 0, 0, 0])), None);
    assert_eq!(entity.get(&fp(&[0, 2, 0])), None);
    assert_eq!(entity.get(&fp(&[0, 2, 0, 0])), None);
}

#[test]
fn medium_5_update_only_packet_after_clear_reclaims_baseline_budget() {
    // Budget allows 2 values: 1 cached baseline + 1 in entity 0.
    let mut world = world_with_limits(Limits {
        max_entity_values: 2,
        ..Limits::DEFAULT
    });
    create_baseline(
        &mut world.tables,
        &[(THING, update_bytes(&[(HEALTH, Val::Signed(10))]))],
    );
    world.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();

    // Clear string tables, then send an Update-only packet adding MANA to entity 0.
    // Without eager invalidation in process(), cached baseline still holds 1 value and MANA fails!
    world.tables.clear();
    world
        .apply_entries(None, &[(0, upd(&[(MANA, Val::Float(5.0))]))])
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
    let mut world = EntityWorld::new(serializers, classes, Limits::DEFAULT, 0);

    // Create entity 0 with alternative 0 (leaf uint32 = 1 at [0, 0]).
    world
        .apply_entries(
            None,
            &[(
                0,
                EntityEntry::create(
                    0,
                    1,
                    &[(&[0], Val::Alt(Some(0))), (&[0, 0], Val::Unsigned(1))],
                ),
            )],
        )
        .unwrap();

    // Recreate entity 0 with same serial, switching to alternative 1 (vector len = 1 at [0, 0]).
    // Both store Value::U32(1) at [0, 0], so same_value is true, yet [0, 0] changed from leaf -> non-leaf!
    world
        .apply_entries(
            None,
            &[(
                0,
                EntityEntry::create(
                    0,
                    1,
                    &[(&[0], Val::Alt(Some(1))), (&[0, 0], Val::Unsigned(1))],
                ),
            )],
        )
        .unwrap();
    assert_eq!(world.changed(), vec![vec![fp(&[0, 0])]]);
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
    let mut bad_pkt = world.packet();
    bad_pkt.alternate_baselines = vec![(0, 1)];
    assert!(world.apply(&bad_pkt.bytes_of(1, Vec::new())).is_err());

    // A subsequent valid create of entity 0 must still use class baseline (HEALTH=10), not leaked 999.
    world.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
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
    let pkt_with_alt = |world: &EntityWorld, serial: u32, alt_entry: i32| {
        let mut pkt = world.packet();
        pkt.alternate_baselines = vec![(0, alt_entry)];
        pkt.bytes(&[(0, thing(serial, &[]))], &[])
    };

    // Create entity 0 (serial 1) with alternate baseline entry 1 -> HEALTH=99.
    let pkt = pkt_with_alt(&world, 1, 1);
    world.apply(&pkt).unwrap();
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
    world.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(20));

    // (1b) Replace occupied slot (serial 2, same==false) WITH alternate entry 1 (HEALTH=777):
    // Delete(old) must not wipe the new entity's alternate_baseline, so a later Recreate keeps 777.
    let pkt = pkt_with_alt(&world, 2, 1);
    world.apply(&pkt).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(777));
    world.apply_entries(None, &[(0, thing(2, &[]))]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(777));

    // (1c) Replace occupied slot (serial 3, same==false) WITHOUT alternate_baseline:
    // must NOT inherit the dead entity's alternate_baseline (777); must use class baseline (20).
    world.apply_entries(None, &[(0, thing(3, &[]))]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(20));
}

#[test]
fn failed_packets_are_transactional_for_updates_baselines_and_deferred() {
    // (2a) Valid Update on entity 0 + failing entry 1 leaves entity 0 and budget untouched.
    let mut world = world_with_limits(Limits {
        max_entity_values: 2,
        ..Limits::DEFAULT
    });
    world
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Val::Signed(10))]))])
        .unwrap();
    // Update entity 0 (adds MANA=5.0, consuming 2nd value slot) then fail on MissingEntity at slot 1.
    let err = world
        .apply_entries(
            None,
            &[
                (
                    0,
                    upd(&[(HEALTH, Val::Signed(99)), (MANA, Val::Float(5.0))]),
                ),
                (1, upd(&[])),
            ],
        )
        .unwrap_err();
    assert!(err.contains("does not exist"), "{err}");
    let e0 = world.entities.get(0).unwrap();
    assert_eq!(e0.i32(&fp(HEALTH)), Some(10));
    assert_eq!(e0.get(&fp(MANA)), None);
    // Budget reservation from the rolled-back MANA insert was released, so a valid update fits.
    world
        .apply_entries(None, &[(0, upd(&[(MANA, Val::Float(2.0))]))])
        .unwrap();
    assert_eq!(world.entities.get(0).unwrap().f32(&fp(MANA)), Some(2.0));

    // (2b) Failing update_baseline clone on entity 1 must not commit entity 0 from the same packet.
    let mut b_world = world_with_limits(Limits {
        max_entity_values: 2,
        ..Limits::DEFAULT
    });
    let mut pkt = b_world.packet();
    pkt.update_baseline = true;
    // update_baseline = true needs 4 values total (2 states + 2 baseline copies) > limit 2.
    let bytes = pkt.bytes(
        &[
            (0, thing(1, &[(HEALTH, Val::Signed(1))])),
            (1, thing(1, &[(HEALTH, Val::Signed(2))])),
        ],
        &[],
    );
    assert!(b_world.apply(&bytes).is_err());
    assert!(b_world.entities.get(0).is_none());
    assert!(b_world.entities.get(1).is_none());

    // (2c) Malformed non-delta packet must NOT clear queued deferred deltas.
    let mut d_world = world_with_limits(Limits::DEFAULT);
    d_world.set_tick(1);
    d_world
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Val::Signed(1))]))])
        .unwrap();
    // Defer a delta from tick 5 that sets HEALTH = 42.
    d_world.set_tick(6);
    d_world
        .apply_entries(Some(5), &[(0, upd(&[(HEALTH, Val::Signed(42))]))])
        .unwrap();
    // Send a malformed non-delta full packet (updated_entries=1, empty entity_data) -> fails.
    let bad_full = d_world.packet().bytes_of(1, Vec::new());
    assert!(d_world.apply(&bad_full).is_err());
    // Now advance entities_tick to 5 via a valid delta -> deferred tick-6 delta must still drain!
    d_world.set_tick(5);
    d_world.apply_entries(Some(1), &[]).unwrap();
    assert_eq!(d_world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(42));
}

#[test]
fn staged_replacement_blobs_respect_gross_entity_byte_budget() {
    let mut world = world_with_limits(Limits {
        max_entity_bytes: 1500,
        ..Limits::DEFAULT
    });
    let blob_a = vec![0x11u8; 900];
    world
        .apply_entries(None, &[(0, thing(1, &[(BLOB, Val::Blob(&blob_a))]))])
        .unwrap();
    // Replacing 900-byte blob with another 900-byte blob holds both live (~1800 > 1500) during
    // staging and must fail before commit without mutating entity 0.
    let blob_b = vec![0x22u8; 900];
    let err = world
        .apply_entries(None, &[(0, upd(&[(BLOB, Val::Blob(&blob_b))]))])
        .unwrap_err();
    assert!(err.contains("more than 1500 bytes"), "{err}");
    assert_eq!(
        world.entities.get(0).unwrap().bytes(&fp(BLOB)),
        Some(blob_a.as_slice())
    );
}

#[test]
fn stale_event_changed_paths_returns_empty_without_panicking() {
    let mut world = world_with_limits(Limits::DEFAULT);
    world
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Val::Signed(1))]))])
        .unwrap();
    world
        .apply_entries(
            None,
            &[(0, upd(&[(HEALTH, Val::Signed(2)), (MANA, Val::Float(3.0))]))],
        )
        .unwrap();
    let stale_event = world.entities.events()[0];
    assert_eq!(world.entities.changed_paths(&stale_event).len(), 2);
    // Tick clears events/changed; querying the stale event must not panic.
    world.set_tick(2);
    assert!(world.entities.changed_paths(&stale_event).is_empty());
    // A subsequent shorter update must not leak its paths through the stale event either.
    world
        .apply_entries(None, &[(0, upd(&[(HEALTH, Val::Signed(5))]))])
        .unwrap();
    assert!(world.entities.changed_paths(&stale_event).is_empty());
}

#[test]
fn oversized_blob_exceeding_remaining_budget_fails_without_mutating_state() {
    let mut world = world_with_limits(Limits {
        max_entity_bytes: 512,
        ..Limits::DEFAULT
    });
    world
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Val::Signed(10))]))])
        .unwrap();
    let big = vec![0x5Au8; 1024];
    let err = world
        .apply_entries(None, &[(0, upd(&[(BLOB, Val::Blob(&big))]))])
        .unwrap_err();
    assert!(err.contains("more than 512 bytes"), "{err}");
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(10));
    assert_eq!(world.entities.get(0).unwrap().get(&fp(BLOB)), None);
}

#[test]
fn alternate_baselines_preserve_last_wins_with_large_and_duplicate_lists() {
    let mut world = world_with_limits(Limits::DEFAULT);
    create_baseline(
        &mut world.tables,
        &[
            (THING, update_bytes(&[(HEALTH, Val::Signed(10))])),
            (10, update_bytes(&[(HEALTH, Val::Signed(100))])),
            (20, update_bytes(&[(HEALTH, Val::Signed(200))])),
        ],
    );
    let mut pkt = world.packet();
    // Populate 4,096 alternates plus duplicate overrides for entity 7 (1 -> 2 -> 1 -> 2).
    pkt.alternate_baselines = (0..4096i32).map(|i| (i, 1)).collect();
    pkt.alternate_baselines.push((7, 2));
    pkt.alternate_baselines.push((9, -1));
    let bytes = pkt.bytes(
        &[(7, thing(1, &[])), (9, thing(1, &[])), (12, thing(1, &[]))],
        &[],
    );
    world.apply(&bytes).unwrap();
    assert_eq!(world.entities.get(7).unwrap().i32(&fp(HEALTH)), Some(200));
    assert_eq!(world.entities.get(9).unwrap().i32(&fp(HEALTH)), Some(10));
    assert_eq!(world.entities.get(12).unwrap().i32(&fp(HEALTH)), Some(100));
}

#[test]
fn deferred_drain_failure_keeps_committed_prefix_and_preserves_queue_accounting() {
    let mut world = world_with_limits(Limits {
        max_deferred_packets: 2,
        ..Limits::DEFAULT
    });
    world.set_tick(10);
    world
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Val::Signed(1))]))])
        .unwrap();
    // Queue two deferred deltas waiting for tick 12: first valid, second fails (MissingEntity 9).
    world.set_tick(11);
    world
        .apply_entries(Some(12), &[(0, upd(&[(HEALTH, Val::Signed(2))]))])
        .unwrap();
    world
        .apply_entries(Some(12), &[(9, upd(&[(HEALTH, Val::Signed(9))]))])
        .unwrap();
    // Triggering delta at tick 12 commits MANA=5.0, drains first deferred (HEALTH=2), fails on second.
    world.set_tick(12);
    let err = world
        .apply_entries(Some(10), &[(0, upd(&[(MANA, Val::Float(5.0))]))])
        .unwrap_err();
    assert!(err.contains("does not exist"), "{err}");
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.f32(&fp(MANA)), Some(5.0));
    assert_eq!(entity.i32(&fp(HEALTH)), Some(2));
    // Failing deferred entry stays queued cleanly and is cleared by a subsequent full packet.
    world.set_tick(13);
    world
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Val::Signed(7))]))])
        .unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(7));
}

fn poly_pointer_layout() -> (Serializers, Classes) {
    let mut b = SerializerBuilder::default();
    b.serializer("CInner", vec![value("int32", "m_val")]);
    b.serializer("CAltA", vec![naming("CInner*", "m_ptr", "CInner")]);
    b.serializer("CAltB", vec![naming("CInner*", "m_ptr", "CInner")]);
    b.serializer(
        "CHolder",
        vec![Spec {
            alternatives: vec![("CAltB", 0)],
            ..naming("CBase*", "m_poly", "CAltA")
        }],
    );
    let serializers = b.build();
    let classes = classes_for(&serializers, &[(0, "CHolder")]);
    (serializers, classes)
}

#[test]
fn polymorphic_switch_with_nested_fixed_pointer_enforces_staging_budget() {
    let (serializers, classes) = poly_pointer_layout();
    let entry_size = std::mem::size_of::<u64>() + std::mem::size_of::<dotadem::Value>();
    let create = EntityEntry::create(
        0,
        1,
        &[(&[0], Val::Alt(Some(0))), (&[0, 0], Val::Flag(true))],
    );
    let switch = upd(&[(&[0], Val::Alt(Some(1))), (&[0, 0], Val::Flag(true))]);

    // (a) Tight budget (2 live + 1 staged): switching alt + re-setting nested pointer stages 2.
    let mut tight = EntityWorld::new(
        serializers.clone(),
        classes.clone(),
        Limits {
            max_entity_bytes: entry_size * 3,
            ..Limits::DEFAULT
        },
        0,
    );
    tight.apply_entries(None, &[(0, create)]).unwrap();
    let err = tight.apply_entries(None, &[(0, switch)]).unwrap_err();
    assert!(err.contains("bytes"), "expected TooManyBytes, got: {err}");
    assert_eq!(
        tight.entities.get(0).unwrap().get(&fp(&[0])),
        Some(&dotadem::Value::Pointer(Some(0)))
    );

    // (b) Ample budget (2 live + 2 staged): succeeds without panicking added_bytes <= staged_bytes.
    let mut ample = EntityWorld::new(
        serializers,
        classes,
        Limits {
            max_entity_bytes: entry_size * 4,
            ..Limits::DEFAULT
        },
        0,
    );
    ample.apply_entries(None, &[(0, create)]).unwrap();
    ample.apply_entries(None, &[(0, switch)]).unwrap();
    let entity = ample.entities.get(0).unwrap();
    assert_eq!(
        entity.get(&fp(&[0])),
        Some(&dotadem::Value::Pointer(Some(1)))
    );
    assert_eq!(entity.bool(&fp(&[0, 0])), Some(true));
}

#[test]
fn cross_tracker_event_changed_paths_returns_empty() {
    let mut world_a = world_with_limits(Limits::DEFAULT);
    let mut world_b = world_with_limits(Limits::DEFAULT);
    world_a.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    world_b.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    world_a
        .apply_entries(None, &[(0, upd(&[(HEALTH, Val::Signed(10))]))])
        .unwrap();
    world_b
        .apply_entries(None, &[(0, upd(&[(MANA, Val::Float(2.0))]))])
        .unwrap();
    let event_a = world_a.entities.events()[0];
    let event_b = world_b.entities.events()[0];
    assert_eq!(world_a.entities.changed_paths(&event_a), &[fp(HEALTH)]);
    assert_eq!(world_b.entities.changed_paths(&event_b), &[fp(MANA)]);
    assert!(world_b.entities.changed_paths(&event_a).is_empty());
    assert!(world_a.entities.changed_paths(&event_b).is_empty());
}

fn vector_pointer_layout() -> (Serializers, Classes) {
    let mut b = SerializerBuilder::default();
    b.serializer("CInner", vec![value("int32", "m_val")]);
    b.serializer("CElem", vec![naming("CInner*", "m_ptr", "CInner")]);
    b.serializer(
        "CContainer",
        vec![naming("CUtlVector< CElem >", "m_vec", "CElem")],
    );
    let serializers = b.build();
    let classes = classes_for(&serializers, &[(0, "CContainer")]);
    (serializers, classes)
}

#[test]
fn vector_length_repeat_keeps_in_range_pointer_within_staging_budget() {
    let (serializers, classes) = vector_pointer_layout();
    let entry_size = std::mem::size_of::<u64>() + std::mem::size_of::<dotadem::Value>();
    let mut world = EntityWorld::new(
        serializers,
        classes,
        Limits {
            max_entity_bytes: entry_size * 3,
            ..Limits::DEFAULT
        },
        0,
    );
    let create = EntityEntry::create(
        0,
        1,
        &[(&[0], Val::Unsigned(1)), (&[0, 0, 0], Val::Flag(true))],
    );
    let repeat = upd(&[(&[0], Val::Unsigned(1)), (&[0, 0, 0], Val::Flag(true))]);
    world.apply_entries(None, &[(0, create)]).unwrap();
    world.apply_entries(None, &[(0, repeat)]).unwrap();
    let entity = world.entities.get(0).unwrap();
    assert_eq!(entity.vector_length(&fp(&[0])), 1);
    assert_eq!(entity.bool(&fp(&[0, 0, 0])), Some(true));
}

#[test]
fn vector_shrink_charges_only_dropped_tail_children_in_staging_budget() {
    let (serializers, classes) = vector_pointer_layout();
    let entry_size = std::mem::size_of::<u64>() + std::mem::size_of::<dotadem::Value>();
    let create = EntityEntry::create(
        0,
        1,
        &[
            (&[0], Val::Unsigned(2)),
            (&[0, 0, 0], Val::Flag(true)),
            (&[0, 1, 0], Val::Flag(true)),
        ],
    );
    let make_world = |cap_entries: usize| {
        let mut world = EntityWorld::new(
            serializers.clone(),
            classes.clone(),
            Limits {
                max_entity_bytes: entry_size * cap_entries,
                ..Limits::DEFAULT
            },
            0,
        );
        world.apply_entries(None, &[(0, create)]).unwrap();
        world
    };

    // Shrinking 2 -> 1 while keeping child 0 stages only the length replacement (3 live + 1).
    let mut kept = make_world(4);
    let shrink_keep = upd(&[(&[0], Val::Unsigned(1)), (&[0, 0, 0], Val::Flag(true))]);
    kept.apply_entries(None, &[(0, shrink_keep)]).unwrap();
    let entity = kept.entities.get(0).unwrap();
    assert_eq!(entity.vector_length(&fp(&[0])), 1);
    assert_eq!(entity.bool(&fp(&[0, 0, 0])), Some(true));
    assert_eq!(entity.bool(&fp(&[0, 1, 0])), None);

    // Shrinking 2 -> 1 and writing dropped tail child 1 stages 2 entries (3 live + 2 > 4).
    let mut tight = make_world(4);
    let shrink_tail = upd(&[(&[0], Val::Unsigned(1)), (&[0, 1, 0], Val::Flag(true))]);
    let err = tight.apply_entries(None, &[(0, shrink_tail)]).unwrap_err();
    assert!(err.contains("bytes"), "expected TooManyBytes, got: {err}");
    assert_eq!(tight.entities.get(0).unwrap().vector_length(&fp(&[0])), 2);

    // With 5-entry budget (3 live + 2 staged), the same shrink + tail write commits cleanly.
    let mut ample = make_world(5);
    ample.apply_entries(None, &[(0, shrink_tail)]).unwrap();
    assert_eq!(ample.entities.get(0).unwrap().vector_length(&fp(&[0])), 1);
    assert_eq!(
        ample.entities.get(0).unwrap().bool(&fp(&[0, 1, 0])),
        Some(true)
    );
}
