//! Regression tests for P0 security, memory-amplification, state-machine, and panic bugs.

mod common;

use common::{Val::*, *};
use dotadem::bits::BitReader;
use dotadem::entities::MAX_ENTITIES;
use dotadem::field_type::FieldType;
use dotadem::message::demo::{ClassInfo, StringTablesSnapshot};
use dotadem::message::net::UpdateStringTable;
use dotadem::string_tables::MAX_KEY_BYTES;
use dotadem::{Classes, Fault, FieldPath, Limits, Serializers, StringTables, Value};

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

fn world_with_bytes(
    serializers: Serializers,
    classes: Classes,
    max_entity_bytes: usize,
) -> EntityWorld {
    EntityWorld::new(
        serializers,
        classes,
        Limits {
            max_entity_bytes,
            ..Limits::DEFAULT
        },
        0,
    )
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

fn poly_pointer_layout() -> (Serializers, Classes) {
    let mut b = SerializerBuilder::default();
    b.serializer("CInner", vec![value("int32", "m_val")]);
    b.serializer("CAltA", vec![naming("CInner*", "m_ptr", "CInner")]);
    b.serializer("CAltB", vec![naming("CInner*", "m_ptr", "CInner")]);
    b.serializer(
        "CHolder",
        vec![naming("CBase*", "m_poly", "CAltA").alt("CAltB", 0)],
    );
    let serializers = b.build();
    let classes = classes_for(&serializers, &[(0, "CHolder")]);
    (serializers, classes)
}

// --- P0 #1: Entity heap amplification ---

#[test]
fn p0_1_blob_baseline_amplification_is_bounded() {
    let mut world = world_with_limits(Limits::DEFAULT);
    let blob = vec![0xABu8; (1 << 20) - 64];
    create_baseline(
        &mut world.tables,
        &[(THING, update_bytes(&[(BLOB, Blob(&blob))]))],
    );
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
    let blob = vec![0xCDu8; 200];
    world.set_tick(2);
    world
        .apply_entries(Some(100), &[(0, thing(1, &[(BLOB, Blob(&blob))]))])
        .unwrap();
    world.set_tick(3);
    assert_eq!(
        world
            .apply_entries(Some(100), &[(1, thing(1, &[(BLOB, Blob(&blob))]))])
            .unwrap_err(),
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
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Signed(1))]))])
        .unwrap();
    for t in 2..=3 {
        world.set_tick(t);
        world
            .apply_entries(Some(100), &[(0, upd(&[(HEALTH, Signed(t as i32))]))])
            .unwrap();
    }
    world.set_tick(4);
    assert_eq!(
        world
            .apply_entries(Some(100), &[(0, upd(&[(HEALTH, Signed(4))]))])
            .unwrap_err(),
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
            &[(0, thing(1, &[(HEALTH, Signed(1)), (MANA, Float(1.0))]))],
        )
        .unwrap();
    world.set_tick(11);
    world
        .apply_entries(
            Some(12),
            &[(0, upd(&[(HEALTH, Signed(2)), (MANA, Float(9.0))]))],
        )
        .unwrap();
    world
        .apply_entries(Some(12), &[(0, upd(&[(HEALTH, Signed(3))]))])
        .unwrap();
    world.set_tick(12);
    world.apply_entries(Some(10), &[]).unwrap();
    let entity = world.entities.get(0).unwrap();
    assert_eq!(
        (entity.i32(&fp(HEALTH)), entity.f32(&fp(MANA))),
        (Some(3), Some(9.0))
    );
}

#[test]
fn p0_2_deferred_packet_does_not_flush_before_delta_from() {
    let mut world = world_with_limits(Limits::DEFAULT);
    world.set_tick(10);
    world
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Signed(1))]))])
        .unwrap();
    world.set_tick(11);
    world
        .apply_entries(Some(20), &[(0, upd(&[(HEALTH, Signed(99))]))])
        .unwrap();
    world.set_tick(15);
    world
        .apply_entries(Some(10), &[(0, upd(&[(MANA, Float(5.0))]))])
        .unwrap();
    let e = world.entities.get(0).unwrap();
    assert_eq!((e.i32(&fp(HEALTH)), e.f32(&fp(MANA))), (Some(1), Some(5.0)));
    world.set_tick(20);
    world.apply_entries(Some(15), &[]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(99));
}

#[test]
fn p0_2_negative_delta_from_is_not_self_referential_at_no_tick() {
    let mut world = world_with_limits(Limits::DEFAULT);
    world.set_tick(u32::MAX);
    world
        .apply_entries(Some(-1), &[(0, thing(1, &[(HEALTH, Signed(7))]))])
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
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Signed(10))]))])
        .unwrap();
    let err = world
        .apply_entries(
            None,
            &[(0, upd(&[(HEALTH, Signed(99)), (MANA, Float(5.0))]))],
        )
        .unwrap_err();
    assert!(err.contains("more than 1 values"), "{err}");
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(10));
}

#[test]
fn p0_3_clear_all_string_tables_invalidates_cached_baselines() {
    let mut world = world_with_limits(Limits {
        max_entity_values: 2,
        ..Limits::DEFAULT
    });
    create_baseline(
        &mut world.tables,
        &[(THING, update_bytes(&[(HEALTH, Signed(10))]))],
    );
    world.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(10));
    world.tables.clear();
    world
        .apply_entries(None, &[(1, thing(1, &[(HEALTH, Signed(20))]))])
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
                        (HEALTH, Signed(1)),
                        (VALUES, Unsigned(2)),
                        (&[2, 0], Unsigned(10)),
                        (&[2, 1], Unsigned(20)),
                    ],
                ),
            )],
        )
        .unwrap();
    world.set_tick(2);
    world
        .apply_entries(
            Some(1),
            &[(
                0,
                thing(
                    1,
                    &[
                        (HEALTH, Signed(1)),
                        (VALUES, Unsigned(1)),
                        (&[2, 0], Unsigned(10)),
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
    let info = field_bytes(1, &message(&[field_varint(1, 0), text(2, "CThing")]));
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
    let mut tables = StringTables::new(Limits {
        max_string_table_value_bytes: 16,
        ..Limits::DEFAULT
    });
    create_baseline(&mut tables, &[]);

    let big_key = vec![b'k'; MAX_KEY_BYTES + 1];
    let big_val = vec![b'v'; 32];
    for (item, what) in [
        (snapshot_item_bytes(&big_key, None), "bytes in a key"),
        (snapshot_item("0", Some(&big_val)), "bytes in a value"),
    ] {
        let snap = string_table_snapshot(&[("instancebaseline", vec![item])]);
        let err = tables
            .apply_snapshot(&StringTablesSnapshot::decode(&snap).unwrap(), |_, _| {})
            .unwrap_err();
        assert!(
            matches!(err.fault, Fault::StringTableLimit { what: w, .. } if w == what),
            "{err}"
        );
    }
}

#[test]
fn p0_4_field_type_parse_rejects_oversized_and_handles_adversarial_linearly() {
    let err = FieldType::parse(&("<  >".repeat(25_000) + "x")).unwrap_err();
    assert!(err.to_string().contains("limit"), "{err}");

    let crafted = "<  >".repeat(250) + "x";
    let parsed = FieldType::parse(&crafted).unwrap();
    assert_eq!(parsed.base(), crafted);
    assert!(parsed.generic().is_none() && !parsed.is_pointer() && parsed.element_count().is_none());
}

// --- Review Round 1 fixes: CRITICAL-1, HIGH-2, HIGH-3, MEDIUM-5, MEDIUM-6 ---

#[test]
fn critical_1_class_baseline_revision_invalidation_and_empty_clears_slot() {
    let mut world = world_with_limits(Limits {
        max_entity_values: 3,
        ..Limits::DEFAULT
    });
    create_baseline(
        &mut world.tables,
        &[(THING, update_bytes(&[(HEALTH, Signed(10))]))],
    );
    world.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(10));

    let update_entry0 = |tables: &mut StringTables, raw: &[u8]| {
        let data = encode_st_entries(
            &[StEntry {
                index: StIndex::Next,
                key: StKey::None,
                value: Some(raw),
                compressed: false,
            }],
            StPacking {
                varint_bit_counts: true,
                ..StPacking::default()
            },
        );
        let msg = update_string_table_msg(0, 1, &data);
        tables
            .update(&UpdateStringTable::decode(&msg).unwrap(), |_, _| {})
            .unwrap();
    };

    update_entry0(&mut world.tables, &update_bytes(&[(HEALTH, Signed(42))]));
    world.apply_entries(None, &[(0, thing(2, &[]))]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(42));
    world.apply_entries(None, &[(1, thing(1, &[]))]).unwrap();
    assert_eq!(world.entities.get(1).unwrap().i32(&fp(HEALTH)), Some(42));

    update_entry0(&mut world.tables, &[]);
    world
        .apply_entries(None, &[(2, thing(1, &[(HEALTH, Signed(77))]))])
        .unwrap();
    assert_eq!(world.entities.get(2).unwrap().i32(&fp(HEALTH)), Some(77));
}

#[test]
fn high_2_changed_paths_and_alternate_baselines_are_bounded() {
    let mut tiny = world_with_limits(Limits {
        max_entity_bytes: std::mem::size_of::<FieldPath>() - 1,
        ..Limits::DEFAULT
    });
    tiny.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    let err = tiny
        .apply_entries(None, &[(0, upd(&[(VALUES, Unsigned(0))]))])
        .unwrap_err();
    assert!(err.contains("bytes"), "expected TooManyBytes, got: {err}");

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
    let (serializers, classes) = vector_pointer_layout();
    let mut world = EntityWorld::new(serializers, classes, Limits::DEFAULT, 0);

    world
        .apply_entries(
            None,
            &[(
                0,
                EntityEntry::create(
                    0,
                    1,
                    &[
                        (&[0], Unsigned(3)),
                        (&[0, 0, 0], Flag(true)),
                        (&[0, 0, 0, 0], Signed(10)),
                        (&[0, 2, 0], Flag(true)),
                        (&[0, 2, 0, 0], Signed(20)),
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

    world
        .apply_entries(
            None,
            &[(0, upd(&[(&[0], Unsigned(2)), (&[0, 0, 0], Flag(false))]))],
        )
        .unwrap();
    let e = world.entities.get(0).unwrap();
    assert_eq!(e.u32(&fp(&[0])), Some(2));
    for dropped in [&[0, 0, 0][..], &[0, 0, 0, 0], &[0, 2, 0], &[0, 2, 0, 0]] {
        assert_eq!(e.get(&fp(dropped)), None);
    }
}

#[test]
fn medium_5_update_only_packet_after_clear_reclaims_baseline_budget() {
    let mut world = world_with_limits(Limits {
        max_entity_values: 2,
        ..Limits::DEFAULT
    });
    create_baseline(
        &mut world.tables,
        &[(THING, update_bytes(&[(HEALTH, Signed(10))]))],
    );
    world.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    world.tables.clear();
    world
        .apply_entries(None, &[(0, upd(&[(MANA, Float(5.0))]))])
        .unwrap();
    assert_eq!(world.entities.get(0).unwrap().f32(&fp(MANA)), Some(5.0));
}

#[test]
fn medium_6_recreate_polymorphic_leaf_to_non_leaf_emits_change() {
    let mut b = SerializerBuilder::default();
    b.serializer("CAltLeaf", vec![value("uint32", "m_leaf")]);
    b.serializer("CAltVec", vec![value("CUtlVector< uint32 >", "m_vec")]);
    b.serializer(
        "CHolder",
        vec![naming("CAltBase*", "m_poly", "CAltLeaf").alt("CAltVec", 0)],
    );
    let serializers = b.build();
    let classes = classes_for(&serializers, &[(0, "CHolder")]);
    let mut world = EntityWorld::new(serializers, classes, Limits::DEFAULT, 0);

    world
        .apply_entries(
            None,
            &[(
                0,
                EntityEntry::create(0, 1, &[(&[0], Alt(Some(0))), (&[0, 0], Unsigned(1))]),
            )],
        )
        .unwrap();
    world
        .apply_entries(
            None,
            &[(
                0,
                EntityEntry::create(0, 1, &[(&[0], Alt(Some(1))), (&[0, 0], Unsigned(1))]),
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
            (THING, update_bytes(&[(HEALTH, Signed(10))])),
            (99, update_bytes(&[(HEALTH, Signed(999))])),
        ],
    );
    let mut bad_pkt = world.packet();
    bad_pkt.alternate_baselines = vec![(0, 1)];
    assert!(world.apply(&bad_pkt.bytes_of(1, Vec::new())).is_err());
    world.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(10));
}

#[test]
fn alternate_baseline_lifecycle_across_clear_and_slot_replacement() {
    let mut world = world_with_limits(Limits::DEFAULT);
    create_baseline(
        &mut world.tables,
        &[
            (THING, update_bytes(&[(HEALTH, Signed(10))])),
            (99, update_bytes(&[(HEALTH, Signed(99))])),
        ],
    );
    let pkt_with_alt = |world: &EntityWorld, serial: u32, alt_entry: i32| {
        let mut pkt = world.packet();
        pkt.alternate_baselines = vec![(0, alt_entry)];
        pkt.bytes(&[(0, thing(serial, &[]))], &[])
    };

    let pkt = pkt_with_alt(&world, 1, 1);
    world.apply(&pkt).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(99));

    world.tables.clear();
    create_baseline(
        &mut world.tables,
        &[
            (THING, update_bytes(&[(HEALTH, Signed(20))])),
            (99, update_bytes(&[(HEALTH, Signed(777))])),
        ],
    );
    world.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(20));

    let pkt = pkt_with_alt(&world, 2, 1);
    world.apply(&pkt).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(777));
    world.apply_entries(None, &[(0, thing(2, &[]))]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(777));

    world.apply_entries(None, &[(0, thing(3, &[]))]).unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(20));
}

#[test]
fn failed_packets_are_transactional_for_updates_baselines_and_deferred() {
    // (2a) Valid update + failing entry leaves entity and budget untouched
    let mut world = world_with_limits(Limits {
        max_entity_values: 2,
        ..Limits::DEFAULT
    });
    world
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Signed(10))]))])
        .unwrap();
    let err = world
        .apply_entries(
            None,
            &[
                (0, upd(&[(HEALTH, Signed(99)), (MANA, Float(5.0))])),
                (1, upd(&[])),
            ],
        )
        .unwrap_err();
    assert!(err.contains("does not exist"), "{err}");
    let e0 = world.entities.get(0).unwrap();
    assert_eq!((e0.i32(&fp(HEALTH)), e0.get(&fp(MANA))), (Some(10), None));
    world
        .apply_entries(None, &[(0, upd(&[(MANA, Float(2.0))]))])
        .unwrap();
    assert_eq!(world.entities.get(0).unwrap().f32(&fp(MANA)), Some(2.0));

    // (2b) Failing update_baseline clone on entity 1 must not commit entity 0
    let mut b_world = world_with_limits(Limits {
        max_entity_values: 2,
        ..Limits::DEFAULT
    });
    let mut pkt = b_world.packet();
    pkt.update_baseline = true;
    let bytes = pkt.bytes(
        &[
            (0, thing(1, &[(HEALTH, Signed(1))])),
            (1, thing(1, &[(HEALTH, Signed(2))])),
        ],
        &[],
    );
    assert!(b_world.apply(&bytes).is_err());
    assert!(b_world.entities.get(0).is_none() && b_world.entities.get(1).is_none());

    // (2c) Malformed non-delta packet must NOT clear queued deferred deltas
    let mut d_world = world_with_limits(Limits::DEFAULT);
    d_world.set_tick(1);
    d_world
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Signed(1))]))])
        .unwrap();
    d_world.set_tick(6);
    d_world
        .apply_entries(Some(5), &[(0, upd(&[(HEALTH, Signed(42))]))])
        .unwrap();
    let bad_full = d_world.packet().bytes_of(1, Vec::new());
    assert!(d_world.apply(&bad_full).is_err());
    d_world.set_tick(5);
    d_world.apply_entries(Some(1), &[]).unwrap();
    assert_eq!(d_world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(42));
}

#[test]
fn staged_replacement_blobs_and_oversized_blobs_respect_entity_byte_budget() {
    let mut world = world_with_limits(Limits {
        max_entity_bytes: 1500,
        ..Limits::DEFAULT
    });
    let blob_a = vec![0x11u8; 900];
    world
        .apply_entries(None, &[(0, thing(1, &[(BLOB, Blob(&blob_a))]))])
        .unwrap();
    let blob_b = vec![0x22u8; 900];
    let err = world
        .apply_entries(None, &[(0, upd(&[(BLOB, Blob(&blob_b))]))])
        .unwrap_err();
    assert!(err.contains("more than 1500 bytes"), "{err}");
    assert_eq!(
        world.entities.get(0).unwrap().bytes(&fp(BLOB)),
        Some(blob_a.as_slice())
    );

    let mut small = world_with_limits(Limits {
        max_entity_bytes: 512,
        ..Limits::DEFAULT
    });
    small
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Signed(10))]))])
        .unwrap();
    let big = vec![0x5Au8; 1024];
    let err = small
        .apply_entries(None, &[(0, upd(&[(BLOB, Blob(&big))]))])
        .unwrap_err();
    assert!(err.contains("more than 512 bytes"), "{err}");
    let e = small.entities.get(0).unwrap();
    assert_eq!((e.i32(&fp(HEALTH)), e.get(&fp(BLOB))), (Some(10), None));
}

#[test]
fn stale_and_cross_tracker_event_changed_paths_return_empty_without_panicking() {
    let mut world_a = world_with_limits(Limits::DEFAULT);
    let mut world_b = world_with_limits(Limits::DEFAULT);
    world_a
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Signed(1))]))])
        .unwrap();
    world_b.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    world_a
        .apply_entries(
            None,
            &[(0, upd(&[(HEALTH, Signed(2)), (MANA, Float(3.0))]))],
        )
        .unwrap();
    world_b
        .apply_entries(None, &[(0, upd(&[(MANA, Float(2.0))]))])
        .unwrap();
    let event_a = world_a.entities.events()[0];
    let event_b = world_b.entities.events()[0];
    assert_eq!(world_a.entities.changed_paths(&event_a).len(), 2);
    assert_eq!(world_b.entities.changed_paths(&event_b), &[fp(MANA)]);
    assert!(world_b.entities.changed_paths(&event_a).is_empty());
    assert!(world_a.entities.changed_paths(&event_b).is_empty());

    world_a.set_tick(2);
    assert!(world_a.entities.changed_paths(&event_a).is_empty());
    world_a
        .apply_entries(None, &[(0, upd(&[(HEALTH, Signed(5))]))])
        .unwrap();
    assert!(world_a.entities.changed_paths(&event_a).is_empty());
}

#[test]
fn alternate_baselines_preserve_last_wins_with_large_and_duplicate_lists() {
    let mut world = world_with_limits(Limits::DEFAULT);
    create_baseline(
        &mut world.tables,
        &[
            (THING, update_bytes(&[(HEALTH, Signed(10))])),
            (10, update_bytes(&[(HEALTH, Signed(100))])),
            (20, update_bytes(&[(HEALTH, Signed(200))])),
        ],
    );
    let mut pkt = world.packet();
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
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Signed(1))]))])
        .unwrap();
    world.set_tick(11);
    world
        .apply_entries(Some(12), &[(0, upd(&[(HEALTH, Signed(2))]))])
        .unwrap();
    world
        .apply_entries(Some(12), &[(9, upd(&[(HEALTH, Signed(9))]))])
        .unwrap();
    world.set_tick(12);
    let err = world
        .apply_entries(Some(10), &[(0, upd(&[(MANA, Float(5.0))]))])
        .unwrap_err();
    assert!(err.contains("does not exist"), "{err}");
    let entity = world.entities.get(0).unwrap();
    assert_eq!(
        (entity.f32(&fp(MANA)), entity.i32(&fp(HEALTH))),
        (Some(5.0), Some(2))
    );
    world.set_tick(13);
    world
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Signed(7))]))])
        .unwrap();
    assert_eq!(world.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(7));
}

#[test]
fn polymorphic_switch_with_nested_fixed_pointer_enforces_staging_budget() {
    let (serializers, classes) = poly_pointer_layout();
    let entry_size = std::mem::size_of::<u64>() + std::mem::size_of::<Value>();
    let create = EntityEntry::create(0, 1, &[(&[0], Alt(Some(0))), (&[0, 0], Flag(true))]);
    let switch = upd(&[(&[0], Alt(Some(1))), (&[0, 0], Flag(true))]);

    let mut tight = world_with_bytes(serializers.clone(), classes.clone(), entry_size * 3);
    tight.apply_entries(None, &[(0, create)]).unwrap();
    let err = tight.apply_entries(None, &[(0, switch)]).unwrap_err();
    assert!(err.contains("bytes"), "expected TooManyBytes, got: {err}");
    assert_eq!(
        tight.entities.get(0).unwrap().get(&fp(&[0])),
        Some(&Value::Pointer(Some(0)))
    );

    let mut ample = world_with_bytes(serializers, classes, entry_size * 4);
    ample.apply_entries(None, &[(0, create)]).unwrap();
    ample.apply_entries(None, &[(0, switch)]).unwrap();
    let entity = ample.entities.get(0).unwrap();
    assert_eq!(entity.get(&fp(&[0])), Some(&Value::Pointer(Some(1))));
    assert_eq!(entity.bool(&fp(&[0, 0])), Some(true));
}

#[test]
fn vector_length_repeat_keeps_in_range_pointer_within_staging_budget() {
    let (serializers, classes) = vector_pointer_layout();
    let entry_size = std::mem::size_of::<u64>() + std::mem::size_of::<Value>();
    let mut world = world_with_bytes(serializers, classes, entry_size * 3);
    let create = EntityEntry::create(0, 1, &[(&[0], Unsigned(1)), (&[0, 0, 0], Flag(true))]);
    let repeat = upd(&[(&[0], Unsigned(1)), (&[0, 0, 0], Flag(true))]);
    world.apply_entries(None, &[(0, create)]).unwrap();
    world.apply_entries(None, &[(0, repeat)]).unwrap();
    let entity = world.entities.get(0).unwrap();
    assert_eq!(
        (
            entity.vector_length(&fp(&[0])),
            entity.bool(&fp(&[0, 0, 0]))
        ),
        (1, Some(true))
    );
}

#[test]
fn vector_shrink_charges_only_dropped_tail_children_in_staging_budget() {
    let (serializers, classes) = vector_pointer_layout();
    let entry_size = std::mem::size_of::<u64>() + std::mem::size_of::<Value>();
    let create = EntityEntry::create(
        0,
        1,
        &[
            (&[0], Unsigned(2)),
            (&[0, 0, 0], Flag(true)),
            (&[0, 1, 0], Flag(true)),
        ],
    );
    let make_world = |cap_entries: usize| {
        let mut world = world_with_bytes(
            serializers.clone(),
            classes.clone(),
            entry_size * cap_entries,
        );
        world.apply_entries(None, &[(0, create)]).unwrap();
        world
    };

    // Shrinking 2 -> 1 while keeping child 0 stages only the length replacement (3 live + 1).
    let mut kept = make_world(4);
    kept.apply_entries(
        None,
        &[(0, upd(&[(&[0], Unsigned(1)), (&[0, 0, 0], Flag(true))]))],
    )
    .unwrap();
    let entity = kept.entities.get(0).unwrap();
    assert_eq!(
        (
            entity.vector_length(&fp(&[0])),
            entity.bool(&fp(&[0, 0, 0])),
            entity.bool(&fp(&[0, 1, 0]))
        ),
        (1, Some(true), None)
    );

    // Shrinking 2 -> 1 and writing dropped tail child 1 stages 2 entries (3 live + 2 > 4).
    let mut tight = make_world(4);
    let shrink_tail = upd(&[(&[0], Unsigned(1)), (&[0, 1, 0], Flag(true))]);
    let err = tight.apply_entries(None, &[(0, shrink_tail)]).unwrap_err();
    assert!(err.contains("bytes"), "expected TooManyBytes, got: {err}");
    assert_eq!(tight.entities.get(0).unwrap().vector_length(&fp(&[0])), 2);

    // With 5-entry budget (3 live + 2 staged), the same shrink + tail write commits cleanly.
    let mut ample = make_world(5);
    ample.apply_entries(None, &[(0, shrink_tail)]).unwrap();
    let e = ample.entities.get(0).unwrap();
    assert_eq!(
        (e.vector_length(&fp(&[0])), e.bool(&fp(&[0, 1, 0]))),
        (1, Some(true))
    );
}
