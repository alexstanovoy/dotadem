//! The entity tracker on synthetic packets: creation from baselines, deltas, leaving, deleting,
//! creating again, the vectors and pointers an update changes, and the exact errors of malformed
//! messages.

mod common;

use common::{EntityEntry as Entry, EntityWorld as World, Val::*, *};
use dotadem::message::net::{PacketEntities, UpdateStringTable};
use dotadem::{
    Classes, Entities, EntityFault, EventKind, Handle, Limits, Serializers, StringTables,
};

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

fn layout() -> (Serializers, Classes) {
    let mut b = SerializerBuilder::default();
    b.serializer(
        "CStats",
        vec![value("int32", "m_iKills"), value("int32", "m_iDeaths")],
    );
    b.serializer(
        "CThing",
        vec![
            value("int32", "m_iHealth"),
            value("float32", "m_flMana"),
            value("CUtlString", "m_szName"),
            value("CUtlVector< uint32 >", "m_vecValues"),
            naming("CStats*", "m_pStats", "CStats"),
            value("uint8[3]", "m_arr"),
            value("CHandle< CThing >", "m_hOwner"),
        ],
    );
    let serializers = b.build();
    let classes = classes_for(&serializers, &[(0, "CThing"), (1, "CStats")]);
    assert_eq!(classes.id_bits(), ID_BITS);
    (serializers, classes)
}

fn world() -> World {
    let (serializers, classes) = layout();
    let mut w = World::new(serializers, classes, Limits::DEFAULT, 7);
    w.set_tick(1);
    w
}

fn baseline_table(w: &mut World, entries: &[(u32, Vec<u8>)]) {
    create_baseline_table(&mut w.tables, entries, false);
}

fn replace_baseline(w: &mut World, index: u32, key: u32, val: &[u8]) {
    let key_s = key.to_string();
    let entry = StEntry {
        index: if index == 0 {
            StIndex::Next
        } else {
            StIndex::Skip(index - 1)
        },
        ..st_entry(&key_s, val)
    };
    let data = encode_st_entries(&[entry], StPacking::default());
    let bytes = update_string_table_msg(0, 1, &data);
    w.tables
        .update(&UpdateStringTable::decode(&bytes).unwrap(), |_, _| {})
        .unwrap();
}

fn thing<'a>(serial: u32, values: &'a [(&'a [u16], Val<'a>)]) -> Entry<'a> {
    Entry::create(THING, serial, values)
}

// --- creation & baselines ---

#[test]
fn creation_uses_class_alternate_updated_and_kept_baselines() {
    // Class baseline + override + absent baseline
    let mut w = world();
    baseline_table(
        &mut w,
        &[(
            THING,
            update_bytes(&[(HEALTH, Signed(100)), (MANA, Float(50.0))]),
        )],
    );
    let pkt = w.packet().bytes(
        &[(5, thing(9, &[(MANA, Float(60.0)), (NAME, Text("fiend"))]))],
        &[],
    );
    w.apply(&pkt).unwrap();
    let e = w.entities.get(5).expect("entity exists");
    assert_eq!(
        (e.i32(&fp(HEALTH)), e.f32(&fp(MANA)), e.str(&fp(NAME))),
        (Some(100), Some(60.0), Some("fiend"))
    );
    assert_eq!(
        (e.class_id(), e.serial(), e.handle(), e.spawn_group_handle()),
        (THING, 9, Handle::new(5, 9), 7)
    );
    assert!(e.is_active());
    assert_eq!(
        w.events(),
        [(EventKind::Created, 5, 9), (EventKind::Entered, 5, 9)]
    );

    let mut no_bl = world();
    no_bl
        .apply_entries(None, &[(0, thing(1, &[(HEALTH, Signed(-3))]))])
        .unwrap();
    let e = no_bl.entities.get(0).unwrap();
    assert_eq!((e.len(), e.i32(&fp(HEALTH))), (1, Some(-3)));

    // Alternate baseline
    let mut alt = world();
    baseline_table(
        &mut alt,
        &[
            (THING, update_bytes(&[(HEALTH, Signed(1))])),
            (STATS, update_bytes(&[(HEALTH, Signed(2))])),
        ],
    );
    let mut pkt = alt.packet();
    pkt.alternate_baselines = vec![(3, 1)];
    alt.apply(&pkt.bytes(&[(3, thing(1, &[])), (4, thing(1, &[]))], &[]))
        .unwrap();
    assert_eq!(alt.entities.get(3).unwrap().i32(&fp(HEALTH)), Some(2));
    assert_eq!(alt.entities.get(4).unwrap().i32(&fp(HEALTH)), Some(1));

    // Baseline table update invalidates cached baseline
    let mut upd_bl = world();
    baseline_table(
        &mut upd_bl,
        &[(THING, update_bytes(&[(HEALTH, Signed(1))]))],
    );
    upd_bl.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    assert_eq!(upd_bl.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(1));
    replace_baseline(&mut upd_bl, 0, THING, &update_bytes(&[(HEALTH, Signed(8))]));
    upd_bl.apply_entries(None, &[(1, thing(1, &[]))]).unwrap();
    assert_eq!(upd_bl.entities.get(1).unwrap().i32(&fp(HEALTH)), Some(8));

    // Server-kept baseline (update_baseline = true): reused on same-serial recreate, cleared on
    // direct slot replacement with a new serial.
    let mut kept = world();
    baseline_table(&mut kept, &[(THING, update_bytes(&[(HEALTH, Signed(1))]))]);
    let mut keep = kept.packet();
    keep.update_baseline = true;
    kept.apply(&keep.bytes(&[(0, thing(1, &[(HEALTH, Signed(30))]))], &[]))
        .unwrap();
    let mut from_kept = kept.delta_packet(1);
    from_kept.baseline = 1;
    kept.set_tick(2);
    kept.apply(&from_kept.bytes(&[(0, thing(1, &[]))], &[]))
        .unwrap();
    assert_eq!(kept.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(30));
    kept.set_tick(3);
    kept.apply(&from_kept.bytes(&[(0, thing(2, &[]))], &[]))
        .unwrap();
    assert_eq!(kept.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(1));
}

// --- updates, lifecycle & recreation ---

#[test]
fn updates_visibility_leave_delete_and_recreation() {
    // Field update & changed paths
    let mut w = world();
    w.apply_entries(
        None,
        &[(2, thing(1, &[(HEALTH, Signed(10)), (MANA, Float(5.0))]))],
    )
    .unwrap();
    w.set_tick(2);
    w.apply_entries(
        Some(1),
        &[(
            2,
            Entry::update(&[(HEALTH, Signed(9)), (OWNER, Unsigned(77))]),
        )],
    )
    .unwrap();
    let e = w.entities.get(2).unwrap();
    assert_eq!(
        (
            e.i32(&fp(HEALTH)),
            e.f32(&fp(MANA)),
            e.handle_at(&fp(OWNER))
        ),
        (Some(9), Some(5.0), Some(Handle::from_raw(77)))
    );
    assert_eq!(w.events(), [(EventKind::Updated, 2, 1)]);
    assert_eq!(w.changed(), [vec![fp(HEALTH), fp(OWNER)]]);

    // PVS visibility bits: active no-data, leave with data, silent inactive update, re-enter
    let mut pvs_w = world();
    let mut pvs = pvs_w.packet();
    pvs.pvs_bits = true;
    pvs_w
        .apply(&pvs.bytes(&[(0, thing(1, &[(HEALTH, Signed(1))]))], &[]))
        .unwrap();
    let mut delta = pvs_w.delta_packet(1);
    delta.pvs_bits = true;

    pvs_w.set_tick(2);
    pvs_w
        .apply(&delta.bytes(&[(0, Entry::update_vis(0b11, &[]))], &[]))
        .unwrap();
    assert_eq!(pvs_w.events(), []);

    pvs_w.set_tick(3);
    pvs_w
        .apply(&delta.bytes(&[(0, Entry::update_vis(0b00, &[(HEALTH, Signed(2))]))], &[]))
        .unwrap();
    assert_eq!(
        pvs_w.events(),
        [(EventKind::Updated, 0, 1), (EventKind::Left, 0, 1)]
    );
    assert!(!pvs_w.entities.get(0).unwrap().is_active());

    pvs_w.set_tick(4);
    pvs_w
        .apply(&delta.bytes(&[(0, Entry::update_vis(0b00, &[(HEALTH, Signed(3))]))], &[]))
        .unwrap();
    assert_eq!(pvs_w.events(), []);
    assert_eq!(pvs_w.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(3));

    pvs_w.set_tick(5);
    pvs_w
        .apply(&delta.bytes(&[(0, Entry::update_vis(0b10, &[(HEALTH, Signed(4))]))], &[]))
        .unwrap();
    assert_eq!(
        pvs_w.events(),
        [(EventKind::Entered, 0, 1), (EventKind::Updated, 0, 1)]
    );

    // Leave vs Delete vs explicit deletion list
    let mut ld = world();
    ld.apply_entries(
        None,
        &[(0, thing(1, &[])), (1, thing(1, &[])), (6, thing(2, &[]))],
    )
    .unwrap();
    ld.set_tick(2);
    ld.apply_entries(Some(1), &[(0, Entry::Leave), (1, Entry::Delete)])
        .unwrap();
    assert_eq!(
        ld.events(),
        [
            (EventKind::Left, 0, 1),
            (EventKind::Left, 1, 1),
            (EventKind::Deleted, 1, 1)
        ]
    );
    assert!(ld.entities.get(0).is_some() && ld.entities.get(1).is_none());
    ld.set_tick(3);
    ld.apply(&ld.delta_packet(1).bytes(&[], &[6])).unwrap();
    assert_eq!(
        ld.events(),
        [(EventKind::Left, 6, 2), (EventKind::Deleted, 6, 2)]
    );
    assert!(ld.entities.get(6).is_none());
    assert_eq!(ld.entities.iter().count(), 1);

    // Recreate same serial (diffs against old), different serial (replaces), and while outside view
    let mut rec = world();
    baseline_table(&mut rec, &[(THING, update_bytes(&[(HEALTH, Signed(1))]))]);
    rec.apply_entries(
        None,
        &[(0, thing(1, &[(MANA, Float(1.0)), (NAME, Text("a"))]))],
    )
    .unwrap();
    rec.set_tick(2);
    rec.apply_entries(
        Some(1),
        &[(0, thing(1, &[(MANA, Float(1.0)), (NAME, Text("b"))]))],
    )
    .unwrap();
    assert_eq!(rec.events(), [(EventKind::Updated, 0, 1)]);
    assert_eq!(rec.changed(), [vec![fp(NAME)]]);

    rec.set_tick(3);
    rec.apply_entries(Some(1), &[(0, thing(2, &[]))]).unwrap();
    assert_eq!(
        rec.events(),
        [
            (EventKind::Left, 0, 1),
            (EventKind::Deleted, 0, 1),
            (EventKind::Created, 0, 2),
            (EventKind::Entered, 0, 2),
        ]
    );
    assert_eq!(rec.entities.get(0).unwrap().serial(), 2);
    assert!(rec.entities.by_handle(Handle::new(0, 1)).is_none());
    assert!(rec.entities.by_handle(Handle::new(0, 2)).is_some());

    let mut reenter = world();
    reenter.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    reenter.set_tick(2);
    reenter
        .apply_entries(Some(1), &[(0, Entry::Leave)])
        .unwrap();
    reenter.set_tick(3);
    reenter
        .apply_entries(Some(1), &[(0, thing(1, &[(HEALTH, Signed(1))]))])
        .unwrap();
    assert_eq!(
        reenter.events(),
        [(EventKind::Entered, 0, 1), (EventKind::Updated, 0, 1)]
    );
}

// --- vectors, pointers, and names ---

#[test]
fn vectors_pointers_and_dotted_names_work_end_to_end() {
    let mut w = world();
    w.apply_entries(
        None,
        &[(
            0,
            thing(
                1,
                &[
                    (VALUES, Unsigned(3)),
                    (&[3, 0], Unsigned(10)),
                    (&[3, 1], Unsigned(11)),
                    (&[3, 2], Unsigned(12)),
                ],
            ),
        )],
    )
    .unwrap();
    let e = w.entities.get(0).unwrap();
    assert_eq!(
        (e.vector_length(&fp(VALUES)), e.u32(&fp(&[3, 2]))),
        (3, Some(12))
    );
    w.set_tick(2);
    w.apply_entries(Some(1), &[(0, Entry::update(&[(VALUES, Unsigned(1))]))])
        .unwrap();
    let e = w.entities.get(0).unwrap();
    assert_eq!(
        (
            e.vector_length(&fp(VALUES)),
            e.u32(&fp(&[3, 0])),
            e.u32(&fp(&[3, 1])),
            e.u32(&fp(&[3, 2])),
            e.len()
        ),
        (1, Some(10), None, None, 2)
    );

    // Pointer set, re-set (keeps children), and clear (drops children)
    let mut pw = world();
    pw.apply_entries(
        None,
        &[(
            0,
            thing(
                1,
                &[
                    (POINTER, Flag(true)),
                    (KILLS, Signed(4)),
                    (DEATHS, Signed(5)),
                ],
            ),
        )],
    )
    .unwrap();
    let e = pw.entities.get(0).unwrap();
    assert_eq!(
        (e.i32(&fp(DEATHS)), e.bool(&fp(POINTER))),
        (Some(5), Some(true))
    );
    pw.set_tick(2);
    pw.apply_entries(Some(1), &[(0, Entry::update(&[(POINTER, Flag(true))]))])
        .unwrap();
    assert_eq!(pw.entities.get(0).unwrap().i32(&fp(KILLS)), Some(4));
    pw.set_tick(3);
    pw.apply_entries(Some(1), &[(0, Entry::update(&[(POINTER, Flag(false))]))])
        .unwrap();
    let e = pw.entities.get(0).unwrap();
    assert_eq!(
        (
            e.i32(&fp(KILLS)),
            e.i32(&fp(DEATHS)),
            e.get(&fp(POINTER)),
            e.len()
        ),
        (None, None, None, 0)
    );

    // Names and paths
    let mut nw = world();
    nw.apply_entries(
        None,
        &[(
            0,
            thing(
                1,
                &[
                    (POINTER, Flag(true)),
                    (KILLS, Signed(4)),
                    (&[5, 2], Unsigned(8)),
                ],
            ),
        )],
    )
    .unwrap();
    let e = nw.entities.get(0).unwrap();
    let kills = nw.entities.path(THING, "m_pStats.m_iKills").unwrap();
    assert_eq!((kills, e.i32(&kills)), (fp(KILLS), Some(4)));
    let elem = nw.entities.path(THING, "m_arr.0002").unwrap();
    assert_eq!(e.u32(&elem), Some(8));
    assert_eq!(nw.entities.name_in(e, &elem).unwrap(), "m_arr.0002");
    assert_eq!(
        nw.entities
            .path(THING, "m_nothing")
            .unwrap_err()
            .to_string(),
        "no field named \"m_nothing\" at name segment 0"
    );
    assert_eq!(
        nw.entities.path(99, "m_iHealth").unwrap_err().to_string(),
        "there is no class with the id 99"
    );
}

// --- ordering & tick scheduling ---

#[test]
fn delta_scheduling_waiting_full_packet_drop_and_event_clearing() {
    let mut w = world();
    w.set_tick(10);
    w.apply_entries(None, &[(0, thing(1, &[(HEALTH, Signed(1))]))])
        .unwrap();
    assert_eq!(w.entities.events().len(), 2);

    // Waiting delta held until delta_from tick arrives
    w.set_tick(11);
    assert_eq!(
        (w.entities.events().len(), w.entities.server_tick()),
        (0, 11)
    );
    w.apply_entries(Some(12), &[(0, Entry::update(&[(HEALTH, Signed(2))]))])
        .unwrap();
    assert_eq!(
        (w.entities.get(0).unwrap().i32(&fp(HEALTH)), w.events()),
        (Some(1), vec![])
    );

    w.set_tick(13);
    w.apply_entries(Some(10), &[(0, Entry::update(&[(MANA, Float(3.0))]))])
        .unwrap();
    let e = w.entities.get(0).unwrap();
    assert_eq!((e.i32(&fp(HEALTH)), e.f32(&fp(MANA))), (Some(2), Some(3.0)));
    assert_eq!(
        w.events(),
        [(EventKind::Updated, 0, 1), (EventKind::Updated, 0, 1)]
    );

    // Full packet drops waiting deltas
    let mut drop_w = world();
    drop_w.set_tick(10);
    drop_w.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    drop_w.set_tick(11);
    drop_w
        .apply_entries(Some(12), &[(0, Entry::update(&[(HEALTH, Signed(2))]))])
        .unwrap();
    drop_w.set_tick(13);
    drop_w.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    drop_w.set_tick(14);
    drop_w
        .apply_entries(Some(13), &[(0, Entry::update(&[(MANA, Float(3.0))]))])
        .unwrap();
    assert_eq!(drop_w.entities.get(0).unwrap().i32(&fp(HEALTH)), None);
}

// --- malformed messages & limits ---

#[test]
fn malformed_entity_packets_report_exact_errors() {
    let w = world();

    let mut past_slot = BitWriter::default();
    past_slot.ubitvar(16384);

    let mut bad_class = BitWriter::default();
    bad_class.ubitvar(4).bits(2, 2).bits(3, ID_BITS);

    let mut trunc_val = BitWriter::default();
    trunc_val
        .ubitvar(0)
        .bits(2, 2)
        .bits(THING, ID_BITS)
        .bits(1, SERIAL_BITS)
        .varint32(0);
    trunc_val.write_paths(&[HEALTH, MANA]);
    write_value(&mut trunc_val, Signed(1));
    trunc_val.bits(0, 3);

    let mut neg_del = BitWriter::default();
    neg_del.ubitvar(1).ubitvar(0);
    let mut neg_del_pkt = w.delta_packet(0);
    neg_del_pkt.server_tick = Some(5);

    let cases: Vec<(Vec<u8>, &str)> = vec![
        (
            w.packet().bytes_of(1, past_slot.finish()),
            "entities at bit 0: entity index 16384 is above the greatest, 16383",
        ),
        (
            w.packet().bytes_of(1, bad_class.finish()),
            "entities, entity 4 at bit 0: the class id 3 is not in the class table of 2 classes",
        ),
        (
            w.packet()
                .bytes(&[(8, Entry::update(&[(HEALTH, Signed(1))]))], &[]),
            "entities, entity 8 at bit 0: an update is for an entity that does not exist",
        ),
        (
            w.packet()
                .bytes(&[(0, thing(1, &[(&[7], Signed(1))]))], &[]),
            "entities, entity 0 (CThing) at bit 0: path 0 (7): component 0 of the field path is 7, but there are only 7 here",
        ),
        (
            w.packet()
                .bytes(&[(0, thing(1, &[(&[0, 0], Signed(1))]))], &[]),
            "entities, entity 0 (CThing) at bit 0: path 0 (0/0): component 1 of the field path goes below a field that has no children",
        ),
        (
            w.packet()
                .bytes(&[(0, thing(1, &[(ARRAY, Unsigned(1))]))], &[]),
            "entities, entity 0 (CThing) at bit 0: path 0 (5) leads to a field that stores nothing",
        ),
        (
            w.packet().bytes(
                &[(0, thing(1, &[(MANA, Float(1.0)), (HEALTH, Signed(1))]))],
                &[],
            ),
            "entities, entity 0 (CThing) at bit 0: path 1 (0) does not come after the one before it (1)",
        ),
        (
            w.packet()
                .bytes(&[(0, thing(1, &[(VALUES, Unsigned(4097))]))], &[]),
            "entities, entity 0 (CThing) at bit 0: path 0 (3) sets a vector to 4097 elements, but there is room for 4096",
        ),
        (
            w.packet().bytes_of(1, trunc_val.finish()),
            "entities, entity 0 (CThing) at bit 0: path 1 (1): bits needs 32 bits but only 3 are left",
        ),
        (
            PacketBuilder {
                updated_entries: Some(-1),
                ..w.packet()
            }
            .bytes(&[], &[]),
            "entities: updated_entries is -1, a count cannot be negative",
        ),
        (
            PacketBuilder {
                baseline: 2,
                ..w.packet()
            }
            .bytes(&[], &[]),
            "entities: baseline 2 is not 0 or 1",
        ),
        (
            PacketBuilder {
                alternate_baselines: vec![(20000, 0)],
                ..w.packet()
            }
            .bytes(&[], &[]),
            "entities: entity index 20000 is above the greatest, 16383",
        ),
        (
            w.delta_packet(1).bytes(&[], &[]),
            "entities: a delta update is from the tick 1 it is read in",
        ),
        (
            neg_del_pkt.bytes_of(0, neg_del.finish()),
            "entities at bit 6: entity index -1 is above the greatest, 16383",
        ),
    ];
    for (bytes, expected) in cases {
        assert_eq!(world().apply(&bytes).unwrap_err(), expected);
    }

    // Value limit refunds on error; broken baseline reports entity context
    let (serializers, classes) = layout();
    let mut tight = World::new(
        serializers,
        classes,
        Limits {
            max_entity_values: 3,
            ..Limits::DEFAULT
        },
        7,
    );
    tight
        .apply_entries(
            None,
            &[(
                0,
                thing(
                    1,
                    &[
                        (HEALTH, Signed(1)),
                        (MANA, Float(1.0)),
                        (OWNER, Unsigned(1)),
                    ],
                ),
            )],
        )
        .unwrap();
    assert_eq!(
        tight
            .apply_entries(None, &[(1, thing(1, &[(HEALTH, Signed(1))]))])
            .unwrap_err(),
        "entities, entity 1 (CThing) at bit 0: the entities would hold more than 3 values"
    );
    assert!(tight.entities.get(1).is_none());
    tight.apply_entries(None, &[(0, Entry::Delete)]).unwrap();
    tight
        .apply_entries(None, &[(1, thing(1, &[(HEALTH, Signed(1))]))])
        .unwrap();

    let mut broken_bl = world();
    baseline_table(&mut broken_bl, &[(THING, vec![0xff, 0xff])]);
    let err = broken_bl
        .apply_entries(None, &[(0, thing(1, &[]))])
        .unwrap_err();
    assert!(
        err.starts_with("entities, entity 0 (CThing) at bit 0, in its baseline: "),
        "{err}"
    );
}

// --- polymorphic pointers ---

fn polymorphic() -> World {
    let mut b = SerializerBuilder::default();
    b.serializer("CA", vec![value("int32", "m_iA")]);
    b.serializer("CB", vec![value("float32", "m_flB")]);
    b.serializer(
        "CHolder",
        vec![naming("CBase*", "m_pBase", "CA").alt("CB", 0)],
    );
    let serializers = b.build();
    let classes = classes_for(&serializers, &[(0, "CHolder")]);
    let mut w = World::new(serializers, classes, Limits::DEFAULT, 0);
    w.set_tick(1);
    w
}

#[test]
fn polymorphic_pointers_select_switch_clear_and_reject_invalid_alternatives() {
    let mut w = polymorphic();
    w.apply_entries(
        None,
        &[(
            0,
            Entry::create(0, 1, &[(&[0], Alt(Some(0))), (&[0, 0], Signed(7))]),
        )],
    )
    .unwrap();
    assert_eq!(
        w.entities.path(0, "m_pBase.m_iA").unwrap_err().to_string(),
        "component 1 of the field path goes below a polymorphic pointer that is not set"
    );
    let e = w.entities.get(0).unwrap();
    assert_eq!(e.i32(&fp(&[0, 0])), Some(7));
    assert_eq!(w.entities.path_in(e, "m_pBase.m_iA").unwrap(), fp(&[0, 0]));
    assert_eq!(
        w.entities
            .path_in(e, "m_pBase.m_flB")
            .unwrap_err()
            .to_string(),
        "no field named \"m_flB\" at name segment 1"
    );

    w.apply_entries(None, &[(0, Entry::update(&[(&[0, 0], Signed(9))]))])
        .unwrap();
    assert_eq!(w.entities.get(0).unwrap().i32(&fp(&[0, 0])), Some(9));

    w.set_tick(2);
    w.apply_entries(
        None,
        &[(
            0,
            Entry::update_vis(0, &[(&[0], Alt(Some(1))), (&[0, 0], Float(2.5))]),
        )],
    )
    .unwrap();
    let e = w.entities.get(0).unwrap();
    assert_eq!((e.f32(&fp(&[0, 0])), e.len()), (Some(2.5), 2));
    assert_eq!(
        w.entities.name_in(e, &fp(&[0, 0])).unwrap(),
        "m_pBase.m_flB"
    );

    w.set_tick(3);
    w.apply_entries(None, &[(0, Entry::update_vis(0, &[(&[0], Alt(None))]))])
        .unwrap();
    assert_eq!(w.entities.get(0).unwrap().len(), 0);

    assert_eq!(
        polymorphic()
            .apply_entries(None, &[(0, Entry::create(0, 1, &[(&[0], Alt(Some(2)))]))])
            .unwrap_err(),
        "entities, entity 0 (CHolder) at bit 0: path 0 (0): polymorphic pointer selects type 2, but it has 2"
    );
}

#[test]
fn apply_snapshot_removes_absent_entities_and_is_atomic_on_error() {
    let mut w = world();
    let mut first = w.packet();
    first.server_tick = Some(100);
    first.update_baseline = true;
    w.apply(&first.bytes(
        &[
            (0, thing(1, &[(HEALTH, Signed(10))])),
            (1, thing(2, &[(HEALTH, Signed(20))])),
            (2, thing(3, &[(HEALTH, Signed(30))])),
        ],
        &[],
    ))
    .unwrap();
    assert_eq!(
        (w.entities.server_tick(), w.entities.iter().count()),
        (100, 3)
    );

    let mut seek = w.packet();
    seek.server_tick = Some(500);
    let seek_bytes = seek.bytes(
        &[
            (0, thing(1, &[(HEALTH, Signed(99))])),
            (4, thing(5, &[(HEALTH, Signed(40))])),
        ],
        &[],
    );
    w.apply_snapshot(&seek_bytes).unwrap();
    assert_eq!(
        (w.entities.server_tick(), w.entities.iter().count()),
        (500, 2)
    );
    assert_eq!(w.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(99));
    assert!(w.entities.get(1).is_none() && w.entities.get(2).is_none());
    assert_eq!(w.entities.get(4).unwrap().i32(&fp(HEALTH)), Some(40));
    assert_eq!(
        w.events(),
        [
            (EventKind::Updated, 0, 1),
            (EventKind::Created, 4, 5),
            (EventKind::Entered, 4, 5),
            (EventKind::Left, 1, 2),
            (EventKind::Deleted, 1, 2),
            (EventKind::Left, 2, 3),
            (EventKind::Deleted, 2, 3),
        ]
    );

    // Delta rejected without mutating live entities
    let mut delta = w.delta_packet(500);
    delta.server_tick = Some(502);
    let err = w
        .apply_snapshot(&delta.bytes(&[(0, Entry::update(&[(HEALTH, Signed(50))]))], &[]))
        .unwrap_err();
    assert!(matches!(*err.fault, EntityFault::DeltaSnapshot));
    assert_eq!(
        (
            w.entities.server_tick(),
            w.entities.get(0).unwrap().i32(&fp(HEALTH))
        ),
        (500, Some(99))
    );

    // Malformed snapshot leaves live state intact; clear wipes everything
    let bad = w.packet().bytes(&[(0, Entry::create(99, 1, &[]))], &[]);
    assert!(w.apply_snapshot(&bad).is_err());
    assert_eq!(
        (
            w.entities.iter().count(),
            w.entities.get(0).unwrap().i32(&fp(HEALTH))
        ),
        (2, Some(99))
    );
    w.entities.clear();
    assert_eq!(w.entities.iter().count(), 0);
    assert!(w.entities.events().is_empty());
}

#[test]
fn packet_server_tick_deferred_tick_recreate_spawn_group_and_geom_accessors() {
    // Packet server_tick advances without Message::Tick (>20 deltas)
    let mut w = world();
    let mut first = w.packet();
    first.server_tick = Some(720);
    w.apply(&first.bytes(&[(0, thing(1, &[(HEALTH, Signed(10))]))], &[]))
        .unwrap();
    assert_eq!(w.entities.server_tick(), 720);
    for step in 1..=25u32 {
        let mut delta = w.delta_packet((720 + (step - 1) * 2) as i32);
        delta.server_tick = Some(720 + step * 2);
        w.apply(&delta.bytes(
            &[(0, Entry::update(&[(HEALTH, Signed(10 + step as i32))]))],
            &[],
        ))
        .unwrap();
    }
    assert_eq!(
        (
            w.entities.server_tick(),
            w.entities.get(0).unwrap().i32(&fp(HEALTH))
        ),
        (770, Some(35))
    );

    // Deferred packet does not advance server_tick until drained
    let mut dw = world();
    let mut base = dw.packet();
    base.server_tick = Some(100);
    dw.apply(&base.bytes(&[(0, thing(1, &[(HEALTH, Signed(10))]))], &[]))
        .unwrap();
    let mut future = dw.delta_packet(101);
    future.server_tick = Some(102);
    dw.apply(&future.bytes(&[(0, Entry::update(&[(HEALTH, Signed(30))]))], &[]))
        .unwrap();
    assert_eq!(
        (
            dw.entities.server_tick(),
            dw.entities.get(0).unwrap().i32(&fp(HEALTH))
        ),
        (100, Some(10))
    );
    let mut middle = dw.delta_packet(100);
    middle.server_tick = Some(101);
    dw.apply(&middle.bytes(&[(0, Entry::update(&[(HEALTH, Signed(20))]))], &[]))
        .unwrap();
    assert_eq!(
        (
            dw.entities.server_tick(),
            dw.entities.get(0).unwrap().i32(&fp(HEALTH))
        ),
        (102, Some(30))
    );

    // Recreating updates spawn_group_handle
    let mut sg = world();
    let mut p1 = sg.packet();
    p1.spawn_group = 11;
    sg.apply(&p1.bytes(&[(0, thing(1, &[(HEALTH, Signed(10))]))], &[]))
        .unwrap();
    assert_eq!(sg.entities.get(0).unwrap().spawn_group_handle(), 11);
    let mut p2 = sg.packet();
    p2.spawn_group = 42;
    sg.apply(&p2.bytes(&[(0, thing(1, &[(HEALTH, Signed(20))]))], &[]))
        .unwrap();
    let ent = sg.entities.get(0).unwrap();
    assert_eq!(
        (ent.serial(), ent.i32(&fp(HEALTH)), ent.spawn_group_handle()),
        (1, Some(20), 42)
    );

    // Zigzag, Vector2D, and Vector4D accessors
    let mut sb = SerializerBuilder::default();
    sb.serializer(
        "CGeom",
        vec![
            value("PlayerID_t", "m_nPlayerID"),
            value("Vector2D", "m_v2"),
            value("Vector4D", "m_v4"),
        ],
    );
    let serializers = sb.build();
    let classes = classes_for(&serializers, &[(0, "CGeom")]);
    let mut entities = Entities::new(serializers, classes);
    let mut bw = BitWriter::default();
    bw.ubitvar(0).bits(2, 2).bits(0, 1).bits(1, 17).varint32(0);
    bw.write_paths(&[&[0], &[1], &[2]]);
    bw.varint32(1)
        .bits(1.5f32.to_bits(), 32)
        .bits((-2.5f32).to_bits(), 32)
        .bits(1.0f32.to_bits(), 32)
        .bits(2.0f32.to_bits(), 32)
        .bits(3.0f32.to_bits(), 32)
        .bits(4.0f32.to_bits(), 32);
    let pkt_bytes = PacketBuilder::new(1, 0).bytes_of(1, bw.finish());
    entities
        .apply(
            &PacketEntities::decode(&pkt_bytes).unwrap(),
            &StringTables::default(),
        )
        .unwrap();
    let ent = entities.get(0).unwrap();
    assert_eq!(
        (ent.u32(&fp(&[0])), ent.zigzag_i32(&fp(&[0]))),
        (Some(1), Some(-1))
    );
    assert_eq!(ent.vector2(&fp(&[1])), Some([1.5, -2.5]));
    assert_eq!(ent.vector4(&fp(&[2])), Some([1.0, 2.0, 3.0, 4.0]));
}

#[test]
fn d1_cross_class_slot_reuse_does_not_inherit_prior_entity_baseline() {
    let mut w = world();
    baseline_table(
        &mut w,
        &[
            (THING, update_bytes(&[(HEALTH, Signed(10))])),
            (STATS, update_bytes(&[(HEALTH, Signed(5))])),
        ],
    );
    // Create CThing in slot 0 with update_baseline=true and fields CStats doesn't have (e.g. MANA, NAME).
    let mut keep = w.packet();
    keep.update_baseline = true;
    w.apply(&keep.bytes(
        &[(
            0,
            thing(
                1,
                &[
                    (HEALTH, Signed(99)),
                    (MANA, Float(77.0)),
                    (NAME, Text("old")),
                ],
            ),
        )],
        &[],
    ))
    .unwrap();

    // Direct slot reuse in delta packet referencing baseline=1 with DIFFERENT class CStats:
    // Per Valve CL_CopyNewEntity (`baseline && baseline->m_pClientClass == pClass`), must use CStats's
    // class baseline (field 0 = 5), NOT CThing's kept per-entity baseline (field 0 = 99, field 1 = 77.0, field 2 = "old").
    let mut reuse = w.delta_packet(1);
    reuse.baseline = 1;
    w.set_tick(2);
    w.apply(&reuse.bytes(&[(0, Entry::create(STATS, 2, &[]))], &[]))
        .unwrap();
    let e = w.entities.get(0).unwrap();
    assert_eq!(e.class_id(), STATS);
    assert_eq!(e.i32(&fp(&[0])), Some(5));
    assert_eq!(e.get(&fp(&[1])), None);
    assert_eq!(e.get(&fp(&[2])), None);
}

#[test]
fn d2_deferred_min_tick_order_drops_stale_prevents_server_tick_rollback_and_omitted_delta_from_zero()
 {
    // (1) Stale causal deferred packet (tick=102, delta_from=101) must be discarded when a newer
    // packet jumps straight to tick=104 (delta_from=100), and must NOT roll server_tick back to 102.
    let mut stale_w = world();
    let mut base = stale_w.packet();
    base.server_tick = Some(100);
    stale_w
        .apply(&base.bytes(&[(0, thing(1, &[(HEALTH, Signed(10))]))], &[]))
        .unwrap();

    let mut p_stale = stale_w.delta_packet(101);
    p_stale.server_tick = Some(102);
    stale_w
        .apply(&p_stale.bytes(&[(0, Entry::update(&[(HEALTH, Signed(20))]))], &[]))
        .unwrap();

    let mut p_jump = stale_w.delta_packet(100);
    p_jump.server_tick = Some(104);
    stale_w
        .apply(&p_jump.bytes(&[(0, Entry::update(&[(HEALTH, Signed(40))]))], &[]))
        .unwrap();
    assert_eq!(stale_w.entities.server_tick(), 104);
    assert_eq!(stale_w.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(40));

    // (2) Out-of-order deferred packets (tick=103 queued BEFORE tick=102, both delta_from=101)
    // must drain in ascending tick order (102 then 103), leaving tick=103's value and server_tick=103.
    let mut order_w = world();
    let mut base2 = order_w.packet();
    base2.server_tick = Some(100);
    order_w
        .apply(&base2.bytes(&[(0, thing(1, &[(HEALTH, Signed(10))]))], &[]))
        .unwrap();

    let mut p103 = order_w.delta_packet(101);
    p103.server_tick = Some(103);
    order_w
        .apply(&p103.bytes(&[(0, Entry::update(&[(HEALTH, Signed(30))]))], &[]))
        .unwrap();

    let mut p102 = order_w.delta_packet(101);
    p102.server_tick = Some(102);
    order_w
        .apply(&p102.bytes(&[(0, Entry::update(&[(HEALTH, Signed(20))]))], &[]))
        .unwrap();

    let mut p101 = order_w.delta_packet(100);
    p101.server_tick = Some(101);
    order_w
        .apply(&p101.bytes(&[(0, Entry::update(&[(HEALTH, Signed(15))]))], &[]))
        .unwrap();
    assert_eq!(order_w.entities.server_tick(), 103);
    assert_eq!(order_w.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(30));

    // (3) Delta packet at tick 0 with omitted delta_from must NOT falsely fail SelfReferentialDelta.
    let mut zero_w = world();
    zero_w.set_tick(0);
    let data = encode_entity_data(
        &[(0, thing(1, &[(HEALTH, Signed(7))]))],
        &[],
        ID_BITS,
        7,
        false,
    );
    let raw_delta_no_from = message(&[
        field_i32(2, 1),
        field_varint(3, 1), // legacy_is_delta = true, field 6 (delta_from) omitted
        field_bytes(7, &data),
        field_varint(12, 0), // server_tick = 0
    ]);
    zero_w.apply(&raw_delta_no_from).unwrap();
    assert_eq!(zero_w.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(7));
}

#[test]
fn d5_entity_unterminated_string_errors_instead_of_desyncing() {
    let mut w = world();
    // Craft an entity create with a string exceeding Limits::DEFAULT.max_entity_string_bytes.
    let over = Limits::DEFAULT.max_entity_string_bytes + 8;
    let mut bw = BitWriter::default();
    bw.ubitvar(0)
        .bits(2, 2)
        .bits(THING, ID_BITS)
        .bits(1, SERIAL_BITS)
        .varint32(0);
    bw.write_paths(&[NAME]);
    bw.bytes(&vec![b'x'; over]).bits(0, 8);
    let pkt = w.packet().bytes_of(1, bw.finish());
    let err = w.apply(&pkt).unwrap_err();
    assert!(
        err.contains("not terminated within the 4096 byte limit"),
        "expected strict string error, got: {err}"
    );
}

#[test]
fn d6_alternate_baseline_announced_before_entity_creation_applies_to_later_create() {
    let mut w = world();
    baseline_table(
        &mut w,
        &[
            (THING, update_bytes(&[(HEALTH, Signed(10))])),
            (99, update_bytes(&[(HEALTH, Signed(777))])),
        ],
    );
    // Packet 1 announces alternate_baseline for slot 3 while slot 3 is still empty.
    let mut announce = w.packet();
    announce.alternate_baselines = vec![(3, 1)];
    w.apply(&announce.bytes(&[], &[])).unwrap();
    assert!(w.entities.get(3).is_none());

    // Packet 2 creates entity in slot 3 without repeating alternate_baselines; must use entry 1 (777).
    w.set_tick(2);
    w.apply_entries(Some(1), &[(3, thing(1, &[]))]).unwrap();
    assert_eq!(w.entities.get(3).unwrap().i32(&fp(HEALTH)), Some(777));
}

#[test]
fn r2_p1_1_trailing_12_bit_entity_deletion_is_not_dropped() {
    let mut w = world();
    w.apply_entries(
        None,
        &[
            (0, thing(1, &[(HEALTH, Signed(10))])),
            (16, thing(2, &[(HEALTH, Signed(20))])),
        ],
    )
    .unwrap();
    assert!(w.entities.get(0).is_some());
    assert!(w.entities.get(16).is_some());

    // Craft delta entity_data where updated_entries (1 LEAVE on slot 16) takes exactly 12 bits
    // (10-bit ubitvar(16) + 2-bit LEAVE), leaving EXACTLY 12 bits for the trailing deletion list
    // (6-bit ubitvar count=1 + 6-bit ubitvar step=1 => deletes slot 0). Total = 24 bits (3 bytes).
    let mut bw = BitWriter::default();
    bw.ubitvar(16).bits(1, 2); // slot 16, LEAVE (12 bits)
    bw.ubitvar(1).ubitvar(1); // count=1, step=1 => slot 0 (12 bits)
    let raw = bw.finish();
    assert_eq!(
        raw.len(),
        3,
        "exact 24-bit payload => 12 bits left for deletions"
    );
    let pkt = w.delta_packet(1).bytes_of(1, raw);
    w.set_tick(2);
    w.apply(&pkt).unwrap();

    assert!(
        w.entities.get(0).is_none(),
        "slot 0 must be deleted by exact 12-bit trailing deletion section"
    );
    assert!(
        w.entities
            .events()
            .iter()
            .any(|e| e.index == 0 && e.kind == EventKind::Deleted),
        "Deleted event must be emitted for slot 0"
    );

    // Exact 12 trailing zero padding bits (count = 0) must be a clean no-op.
    let mut pad = BitWriter::default();
    pad.ubitvar(16).bits(1, 2); // 12 bits
    pad.bits(0, 12); // 12 zero padding bits
    let pad_raw = pad.finish();
    assert_eq!(pad_raw.len(), 3);
    let pad_pkt = w.delta_packet(2).bytes_of(1, pad_raw);
    w.set_tick(3);
    w.apply(&pad_pkt).unwrap();
    assert!(w.entities.get(16).is_some());
}

#[test]
fn r2_p1_2_same_class_slot_replacement_does_not_inherit_old_entity_baseline() {
    let mut w = world();
    baseline_table(&mut w, &[(THING, update_bytes(&[(HEALTH, Signed(1))]))]);

    // Tick 1: create slot 0 (THING, serial=1, HEALTH=30) with update_baseline=true -> baseline slot 1.
    let mut keep = w.packet();
    keep.update_baseline = true;
    w.apply(&keep.bytes(&[(0, thing(1, &[(HEALTH, Signed(30))]))], &[]))
        .unwrap();
    assert_eq!(w.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(30));

    // Atomicity check: a failing packet containing a direct slot replacement on slot 0 must NOT
    // wipe entity_baselines[0], so a subsequent valid same-serial recreate still sees HEALTH=30.
    let mut failing = w.delta_packet(1);
    failing.baseline = 1;
    w.set_tick(2);
    assert!(
        w.apply(&failing.bytes(&[(0, thing(2, &[])), (1, Entry::update(&[]))], &[]))
            .is_err()
    );

    // Surviving same-serial recreate (e.g. PVS re-enter of serial=1) MUST still use kept baseline (30).
    let mut reenter = w.delta_packet(1);
    reenter.baseline = 1;
    w.set_tick(2);
    w.apply(&reenter.bytes(&[(0, thing(1, &[]))], &[])).unwrap();
    assert_eq!(
        w.entities.get(0).unwrap().i32(&fp(HEALTH)),
        Some(30),
        "same-serial recreate should still reuse kept entity baseline"
    );

    // Direct same-class slot replacement (new serial=2 on occupied slot 0 without prior DELETE)
    // MUST NOT inherit old entity's entity_baselines (30); it must start from instancebaseline (1).
    let mut replace = w.delta_packet(2);
    replace.baseline = 1;
    w.set_tick(3);
    w.apply(&replace.bytes(&[(0, thing(2, &[]))], &[])).unwrap();
    assert_eq!(
        w.entities.get(0).unwrap().i32(&fp(HEALTH)),
        Some(1),
        "direct slot replacement with new serial must not inherit old entity baseline"
    );
}

#[test]
fn r2_p1_5_entity_strict_string_accepts_legitimate_source2_length_and_enforces_limit() {
    let mut w = world();
    let long_str = "s".repeat(1024);
    w.apply_entries(
        None,
        &[(
            0,
            thing(1, &[(HEALTH, Signed(42)), (NAME, Text(&long_str))]),
        )],
    )
    .unwrap();
    let ent = w.entities.get(0).unwrap();
    assert_eq!(ent.i32(&fp(HEALTH)), Some(42));
    assert_eq!(ent.str(&fp(NAME)), Some(long_str.as_str()));

    // Custom Limits::max_entity_string_bytes is enforced strictly.
    let (serializers, classes) = layout();
    let mut tight = World::new(
        serializers,
        classes,
        Limits {
            max_entity_string_bytes: 64,
            ..Limits::DEFAULT
        },
        7,
    );
    tight.set_tick(1);
    let ok64 = "a".repeat(64);
    tight
        .apply_entries(None, &[(0, thing(1, &[(NAME, Text(&ok64))]))])
        .unwrap();
    assert_eq!(
        tight.entities.get(0).unwrap().str(&fp(NAME)),
        Some(ok64.as_str())
    );
    let too_long = "b".repeat(65);
    let err = tight
        .apply_entries(None, &[(1, thing(1, &[(NAME, Text(&too_long))]))])
        .unwrap_err();
    assert!(
        err.contains("not terminated within the 64 byte limit"),
        "expected configured string limit error, got: {err}"
    );
}

#[test]
fn r2_p2_6_handle_is_valid_rejects_u32_max_and_invalid_entity_index() {
    assert!(!Handle::INVALID.is_valid());
    assert!(
        !Handle::from_raw(u32::MAX).is_valid(),
        "0xFFFF_FFFF (INVALID_EHANDLE_INDEX) must not be valid"
    );
    assert!(
        !Handle::new(0x3FFF, 0).is_valid(),
        "index 0x3FFF (MAX_ENTITIES - 1 sentinel) must not be valid"
    );
    assert!(
        !Handle::new(0x3FFF, 42).is_valid(),
        "index 0x3FFF with arbitrary serial must not be valid"
    );
    assert!(Handle::new(0, 0).is_valid());
    assert!(Handle::new(0x3FFE, 1).is_valid());
}

#[test]
fn r2_p3_10_entities_events_are_deterministic_across_instances() {
    let mut w1 = world();
    let mut w2 = world();
    let pkt1 = w1.packet().bytes(
        &[(0, thing(1, &[(HEALTH, Signed(10)), (MANA, Float(2.5))]))],
        &[],
    );
    w1.apply(&pkt1).unwrap();
    w2.apply(&pkt1).unwrap();
    assert_eq!(
        w1.entities.events(),
        w2.entities.events(),
        "identical replays parsed by two Entities instances must yield equal Event slices"
    );
    assert_eq!(
        format!("{:?}", w1.entities.events()),
        format!("{:?}", w2.entities.events()),
        "Event Debug output must not expose non-deterministic global tracker_id"
    );

    // Cross-tracker safety guard must STILL reject foreign events in changed_paths().
    w1.set_tick(2);
    w2.set_tick(2);
    let pkt2 = w1
        .delta_packet(1)
        .bytes(&[(0, Entry::update(&[(HEALTH, Signed(99))]))], &[]);
    w1.apply(&pkt2).unwrap();
    w2.apply(&pkt2).unwrap();
    assert_eq!(w1.entities.events(), w2.entities.events());
    assert_eq!(
        w1.entities.changed_paths(&w1.entities.events()[0]),
        &[fp(HEALTH)]
    );
    assert!(
        w1.entities
            .changed_paths(&w2.entities.events()[0])
            .is_empty(),
        "cross-tracker changed_paths guard must still return empty slice"
    );
}

#[test]
fn r2_p1_3_entity_ctransform_decodes_and_accounts_for_bytes() {
    let mut b = SerializerBuilder::default();
    b.serializer(
        "CTransformOwner",
        vec![
            value("CTransform", "m_xInitialPathWorldToLocal").bits(32),
            value("int32", "m_iMarker"),
        ],
    );
    let serializers = b.build();
    let classes = classes_for(&serializers, &[(0, "CTransformOwner")]);
    let id_bits = classes.id_bits();
    let mut w = World::new(serializers, classes, Limits::DEFAULT, 0);
    w.set_tick(1);

    let expected = [10.0f32, -20.5, 30.25, 15.0, 90.0, -45.0];
    let mut bw = BitWriter::default();
    bw.ubitvar(0)
        .bits(2, 2)
        .bits(0, id_bits)
        .bits(1, SERIAL_BITS)
        .varint32(0);
    bw.write_paths(&[&[0], &[1]]);
    for v in expected {
        bw.bits(v.to_bits(), 32);
    }
    bw.signed_varint32(999);
    let pkt = w.packet().bytes_of(1, bw.finish());
    w.apply(&pkt).unwrap();

    let ent = w.entities.get(0).unwrap();
    assert_eq!(ent.transform(&fp(&[0])), Some(expected));
    assert_eq!(ent.i32(&fp(&[1])), Some(999));
}

#[test]
fn failed_snapshot_does_not_consume_class_baseline_budget() {
    let (serializers, classes) = layout();
    let mut w = World::new(
        serializers,
        classes,
        Limits {
            max_entity_values: 2,
            ..Limits::DEFAULT
        },
        7,
    );
    baseline_table(&mut w, &[(THING, update_bytes(&[(HEALTH, Signed(10))]))]);
    let bad = w
        .packet()
        .bytes(&[(0, thing(1, &[])), (1, Entry::update(&[]))], &[]);
    let err = w.apply_snapshot(&bad).unwrap_err();
    assert!(matches!(*err.fault, EntityFault::MissingEntity));
    assert_eq!(err.index, Some(1));
    assert!(w.entities.events().is_empty());

    let values = &[(HEALTH, Signed(4)), (MANA, Signed(8))];
    w.apply_entries(None, &[(2, Entry::create(STATS, 1, values))])
        .unwrap();
    let stats = w.entities.get(2).unwrap();
    assert_eq!(
        (stats.i32(&fp(HEALTH)), stats.i32(&fp(MANA))),
        (Some(4), Some(8))
    );
}

#[test]
fn handles_round_trip_raw_slot_and_serial() {
    let handle = Handle::from_raw(0x48d_4123);
    assert_eq!(handle.raw(), 0x48d_4123);
    assert_eq!((handle.index(), handle.serial()), (0x123, 0x1235));
    assert_eq!(Handle::new(0x123, 0x1235), handle);
}

#[test]
fn entity_value_count_and_indices_include_retained_inactive_entities() {
    let mut w = world();
    w.apply_entries(
        None,
        &[(4, thing(7, &[])), (9, thing(8, &[(HEALTH, Signed(42))]))],
    )
    .unwrap();
    w.set_tick(2);
    w.apply_entries(Some(1), &[(9, Entry::Leave)]).unwrap();
    let entries: Vec<_> = w
        .entities
        .iter()
        .map(|entity| (entity.index(), entity.is_empty(), entity.is_active()))
        .collect();
    assert_eq!(entries, [(4, true, true), (9, false, false)]);
    let entity = w.entities.get(9).unwrap();
    assert_eq!(w.entities.class_of(entity).unwrap().name(), "CThing");
    assert_eq!(w.entities.get(9).unwrap().i32(&fp(HEALTH)), Some(42));
}

#[test]
fn events_distinguish_slot_class_serial_kind_and_packet_generation() {
    let mut w = world();
    w.apply_entries(None, &[(3, thing(21, &[]))]).unwrap();
    let created = w.entities.events()[0];
    assert_ne!(created, w.entities.events()[1]);
    assert!(format!("{created:?}").starts_with("Event { kind: Created, index: 3, serial: 21"));

    let mut different_index = created;
    different_index.index = 4;
    let mut different_serial = created;
    different_serial.serial = 22;
    let mut different_class = created;
    different_class.class_id = STATS;
    for other in [different_index, different_serial, different_class] {
        assert_ne!(created, other);
    }

    w.set_tick(2);
    let update = [(3, Entry::update(&[(HEALTH, Signed(15))]))];
    w.apply_entries(Some(1), &update).unwrap();
    let first = w.entities.events()[0];
    w.set_tick(3);
    w.apply_entries(Some(2), &update).unwrap();
    assert_ne!(first, w.entities.events()[0]);
    assert!(w.entities.changed_paths(&first).is_empty());
    assert_eq!(
        w.entities.changed_paths(&w.entities.events()[0]),
        [fp(HEALTH)]
    );
}

#[test]
fn updating_baseline_revision_releases_the_old_cache_before_decoding() {
    let (serializers, classes) = layout();
    let mut w = World::new(
        serializers,
        classes,
        Limits {
            max_entity_values: 2,
            ..Limits::DEFAULT
        },
        7,
    );
    baseline_table(&mut w, &[(THING, update_bytes(&[(HEALTH, Signed(10))]))]);
    w.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    w.apply_entries(None, &[(0, Entry::Delete)]).unwrap();
    replace_baseline(&mut w, 0, THING, &update_bytes(&[(HEALTH, Signed(30))]));
    w.apply_entries(None, &[(1, thing(1, &[]))]).unwrap();
    assert_eq!(w.entities.get(1).unwrap().i32(&fp(HEALTH)), Some(30));
}

#[test]
fn equally_timed_deferred_deltas_keep_wire_order_and_separate_changed_paths() {
    let mut w = world();
    w.set_tick(10);
    w.apply_entries(None, &[(3, thing(7, &[]))]).unwrap();

    let mut pending = w.delta_packet(12);
    pending.server_tick = Some(13);
    w.apply(&pending.bytes(&[(3, Entry::update(&[(HEALTH, Signed(11))]))], &[]))
        .unwrap();
    w.apply(&pending.bytes(
        &[(
            3,
            Entry::update(&[(HEALTH, Signed(22)), (MANA, Float(8.0))]),
        )],
        &[],
    ))
    .unwrap();
    assert!(w.entities.events().is_empty());

    let mut base = w.delta_packet(10);
    base.server_tick = Some(12);
    w.apply(&base.bytes(&[(3, Entry::update(&[(NAME, Text("base"))]))], &[]))
        .unwrap();
    let entity = w.entities.get(3).unwrap();
    assert_eq!(entity.i32(&fp(HEALTH)), Some(22));
    assert_eq!(w.entities.server_tick(), 13);
    let paths: Vec<_> = w
        .entities
        .events()
        .iter()
        .map(|event| w.entities.changed_paths(event).to_vec())
        .collect();
    assert_eq!(
        paths,
        [vec![fp(NAME)], vec![fp(HEALTH)], vec![fp(HEALTH), fp(MANA)]]
    );
    assert_ne!(w.entities.events()[1], w.entities.events()[2]);
}

#[test]
fn deferred_failure_keeps_earlier_commits_and_requeues_the_rejected_delta() {
    let mut w = world();
    w.set_tick(10);
    w.apply_entries(None, &[(3, thing(7, &[(HEALTH, Signed(10))]))])
        .unwrap();
    let mut pending = w.delta_packet(12);
    pending.server_tick = Some(14);
    w.apply(&pending.bytes(
        &[
            (3, Entry::update(&[(HEALTH, Signed(90))])),
            (9, Entry::update(&[])),
        ],
        &[],
    ))
    .unwrap();

    let mut trigger = w.delta_packet(10);
    trigger.server_tick = Some(12);
    let packet = trigger.bytes(&[(3, Entry::update(&[(HEALTH, Signed(20))]))], &[]);
    let error = w.apply(&packet).unwrap_err();
    assert!(error.starts_with("entities, entity 9 at bit "));
    assert!(error.ends_with("an update is for an entity that does not exist"));
    assert_eq!(w.entities.get(3).unwrap().i32(&fp(HEALTH)), Some(20));
    assert_eq!(w.entities.server_tick(), 12);
    assert_eq!(w.events(), [(EventKind::Updated, 3, 7)]);

    let mut next = w.delta_packet(12);
    next.server_tick = Some(15);
    assert_eq!(w.apply(&next.bytes(&[], &[])).unwrap_err(), error);
    assert_eq!(w.entities.get(3).unwrap().i32(&fp(HEALTH)), Some(20));
    assert_eq!(w.entities.server_tick(), 12);
}

#[test]
fn snapshot_tracks_presence_across_slots_and_bitset_word_boundaries() {
    let mut w = world();
    let initial = [1, 63, 64, 65, 127, 128, 129, 16382]
        .map(|index| (index, thing(index, &[(HEALTH, Signed(1))])));
    w.apply_entries(None, &initial).unwrap();

    let keep = [63, 64, 129, 16382].map(|index| (index, thing(index, &[])));
    let snapshot = w.packet().bytes(&keep, &[]);
    w.apply_snapshot(&snapshot).unwrap();
    assert_eq!(
        w.entities
            .iter()
            .map(dotadem::Entity::index)
            .collect::<Vec<_>>(),
        [63, 64, 129, 16382]
    );
}

#[test]
fn deletion_list_checks_count_before_reading_indices_and_accepts_exact_limit() {
    let mut w = world();
    w.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    let mut delta = w.delta_packet(1);
    delta.server_tick = Some(2);

    let max = dotadem::entities::MAX_ENTITIES;
    let mut overflow = BitWriter::default();
    overflow.ubitvar(max as u32 + 1);
    let packet = delta.bytes_of(0, overflow.finish());
    let error = w
        .entities
        .apply(&PacketEntities::decode(&packet).unwrap(), &w.tables)
        .unwrap_err();
    assert!(matches!(*error.fault, EntityFault::Deletions { count } if count == max as u32 + 1));
    assert_eq!(error.bit, Some(0));
    assert!(w.entities.get(0).is_some());

    let deletions: Vec<_> = (0..max as u32).collect();
    let packet = delta.bytes(&[], &deletions);
    w.apply(&packet).unwrap();
    assert!(w.entities.get(0).is_none());
    assert_eq!(
        w.events(),
        [(EventKind::Left, 0, 1), (EventKind::Deleted, 0, 1)]
    );
}

#[test]
fn deferred_arrival_retains_events_applied_while_draining_older_ready_delta() {
    let mut w = world();
    baseline_table(&mut w, &[(THING, vec![0xff, 0xff])]);
    w.set_tick(10);
    w.apply_entries(None, &[]).unwrap();
    let mut waiting = w.delta_packet(12);
    waiting.server_tick = Some(13);
    w.apply(&waiting.bytes(&[(3, thing(7, &[]))], &[])).unwrap();

    let mut base = w.delta_packet(10);
    base.server_tick = Some(12);
    assert!(
        w.apply(&base.bytes(&[], &[]))
            .unwrap_err()
            .contains("in its baseline")
    );
    assert!(w.entities.get(3).is_none());

    replace_baseline(&mut w, 0, THING, &update_bytes(&[(HEALTH, Signed(8))]));
    let mut later = w.delta_packet(16);
    later.server_tick = Some(15);
    w.apply(&later.bytes(&[], &[])).unwrap();
    assert_eq!(w.entities.get(3).unwrap().i32(&fp(HEALTH)), Some(8));
    assert_eq!(w.entities.server_tick(), 13);
    assert_eq!(
        w.events(),
        [(EventKind::Created, 3, 7), (EventKind::Entered, 3, 7)]
    );
}

#[test]
fn deferred_arrival_clears_stale_events_once_before_accumulating_ready_updates() {
    let mut w = world();
    baseline_table(&mut w, &[(THING, vec![0xff, 0xff])]);
    w.set_tick(10);
    w.apply_entries(None, &[]).unwrap();
    let mut waiting = w.delta_packet(12);
    waiting.server_tick = Some(13);
    w.apply(&waiting.bytes(&[(3, thing(7, &[]))], &[])).unwrap();

    waiting.server_tick = Some(14);
    w.apply(&waiting.bytes(&[(3, Entry::update(&[(MANA, Float(2.5))]))], &[]))
        .unwrap();

    let mut base = w.delta_packet(10);
    base.server_tick = Some(12);
    let packet = base.bytes(&[(1, Entry::create(STATS, 2, &[]))], &[]);
    assert!(w.apply(&packet).unwrap_err().contains("in its baseline"));
    assert_eq!(
        w.events(),
        [(EventKind::Created, 1, 2), (EventKind::Entered, 1, 2)]
    );
    assert!(w.entities.get(3).is_none());

    replace_baseline(&mut w, 0, THING, &update_bytes(&[(HEALTH, Signed(8))]));
    let mut later = w.delta_packet(16);
    later.server_tick = Some(15);
    w.apply(&later.bytes(&[], &[])).unwrap();
    assert_eq!(w.entities.get(3).unwrap().i32(&fp(HEALTH)), Some(8));
    assert_eq!(w.entities.get(3).unwrap().f32(&fp(MANA)), Some(2.5));
    assert_eq!(w.entities.server_tick(), 14);
    assert_eq!(
        w.events(),
        [
            (EventKind::Created, 3, 7),
            (EventKind::Entered, 3, 7),
            (EventKind::Updated, 3, 7),
        ]
    );
}

#[test]
fn baseline_switch_from_set_one_copies_untouched_and_stores_created_and_recreated() {
    let mut w = world();
    let mut initial = w.packet();
    initial.update_baseline = true;
    w.apply(&initial.bytes(
        &[
            (0, thing(1, &[(HEALTH, Signed(10))])),
            (1, thing(1, &[(HEALTH, Signed(40))])),
        ],
        &[],
    ))
    .unwrap();

    let mut switch = w.delta_packet(1);
    switch.server_tick = Some(2);
    switch.update_baseline = true;
    switch.baseline = 1;
    w.apply(&switch.bytes(
        &[
            (0, thing(1, &[(HEALTH, Signed(20))])),
            (2, thing(1, &[(HEALTH, Signed(30))])),
        ],
        &[],
    ))
    .unwrap();

    let mut read_set_zero = w.delta_packet(2);
    read_set_zero.server_tick = Some(3);
    w.apply(&read_set_zero.bytes(
        &[(0, thing(1, &[])), (1, thing(1, &[])), (2, thing(1, &[]))],
        &[],
    ))
    .unwrap();
    assert_eq!(
        [0, 1, 2].map(|index| w.entities.get(index).unwrap().i32(&fp(HEALTH))),
        [Some(20), Some(40), Some(30)]
    );
}

#[test]
fn trailing_deletion_targets_old_slot_occupant_after_create_replaces_it() {
    for (class, serial) in [(THING, 8), (STATS, 7)] {
        let mut w = world();
        w.apply_entries(None, &[(3, thing(7, &[]))]).unwrap();

        let mut delta = w.delta_packet(1);
        delta.server_tick = Some(2);
        w.apply(&delta.bytes(&[(3, Entry::create(class, serial, &[]))], &[3]))
            .unwrap();
        let entity = w.entities.get(3).unwrap();
        assert_eq!((entity.class_id(), entity.serial()), (class, serial));
        assert_eq!(
            w.events(),
            [
                (EventKind::Left, 3, 7),
                (EventKind::Deleted, 3, 7),
                (EventKind::Created, 3, serial),
                (EventKind::Entered, 3, serial),
            ]
        );
    }
}

#[test]
fn class_baseline_cache_reuses_same_layout_and_decodes_shared_entry_per_class() {
    let mut builder = SerializerBuilder::default();
    builder.serializer("CSigned", vec![value("int32", "m_value")]);
    builder.serializer("CUnsigned", vec![value("uint32", "m_value")]);
    let serializers = builder.build();
    let classes = classes_for(&serializers, &[(0, "CSigned"), (1, "CUnsigned")]);
    let mut w = World::new(
        serializers,
        classes,
        Limits {
            max_entity_values: 3,
            ..Limits::DEFAULT
        },
        7,
    );
    baseline_table(&mut w, &[(THING, update_bytes(&[(HEALTH, Signed(-1))]))]);
    w.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    w.apply_entries(None, &[(1, thing(1, &[]))]).unwrap();
    assert_eq!(
        w.entities.get(1).unwrap().get(&fp(HEALTH)),
        Some(&dotadem::Value::I32(-1))
    );
    w.apply_entries(None, &[(0, Entry::Delete), (1, Entry::Delete)])
        .unwrap();

    let mut alternate = w.packet();
    alternate.alternate_baselines = vec![(2, 0)];
    w.apply(&alternate.bytes(&[(2, Entry::create(STATS, 1, &[]))], &[]))
        .unwrap();
    assert_eq!(
        w.entities.get(2).unwrap().get(&fp(HEALTH)),
        Some(&dotadem::Value::U32(1))
    );
}

#[test]
fn clearing_tables_invalidates_cached_class_and_slot_alternate_baselines() {
    let mut w = world();
    baseline_table(
        &mut w,
        &[
            (THING, update_bytes(&[(HEALTH, Signed(2))])),
            (STATS, update_bytes(&[(HEALTH, Signed(90))])),
        ],
    );
    let mut first = w.packet();
    first.alternate_baselines = vec![(3, 1)];
    w.apply(&first.bytes(&[(0, thing(1, &[]))], &[])).unwrap();

    w.tables.clear();
    baseline_table(
        &mut w,
        &[
            (THING, update_bytes(&[(HEALTH, Signed(8))])),
            (STATS, update_bytes(&[(HEALTH, Signed(30))])),
        ],
    );
    w.apply_entries(None, &[(3, thing(1, &[]))]).unwrap();
    assert_eq!(w.entities.get(0).unwrap().i32(&fp(HEALTH)), Some(2));
    assert_eq!(w.entities.get(3).unwrap().i32(&fp(HEALTH)), Some(8));
}

#[test]
fn recreate_diff_interleaves_removed_added_and_changed_leaves_in_path_order() {
    let mut w = world();
    let old = &[
        (HEALTH, Signed(1)),
        (NAME, Text("old")),
        (OWNER, Unsigned(32)),
    ];
    w.apply_entries(None, &[(0, thing(1, old))]).unwrap();
    let new = &[
        (MANA, Float(8.0)),
        (NAME, Text("new")),
        (POINTER, Flag(true)),
        (KILLS, Signed(9)),
    ];
    w.apply_entries(None, &[(0, thing(1, new))]).unwrap();
    let [event] = w.entities.events() else {
        panic!("expected one recreation update")
    };
    assert_eq!(event.kind, EventKind::Updated);
    assert_eq!(
        w.entities.changed_paths(event),
        [fp(HEALTH), fp(MANA), fp(NAME), fp(KILLS), fp(OWNER)]
    );
}

#[test]
fn vector_length_at_field_path_capacity_keeps_last_addressable_child() {
    let mut w = world();
    let last = &[3, 4095];
    w.apply_entries(
        None,
        &[(
            0,
            thing(1, &[(VALUES, Unsigned(4096)), (last, Unsigned(27))]),
        )],
    )
    .unwrap();
    let entity = w.entities.get(0).unwrap();
    assert_eq!(entity.vector_length(&fp(VALUES)), 4096);
    assert_eq!(entity.u32(&fp(last)), Some(27));
}

#[test]
fn reinterpreting_shared_baseline_releases_previous_layout_at_value_limit() {
    let (serializers, classes) = layout();
    let mut w = World::new(
        serializers,
        classes,
        Limits {
            max_entity_values: 2,
            ..Limits::DEFAULT
        },
        7,
    );
    baseline_table(&mut w, &[(THING, update_bytes(&[(HEALTH, Signed(10))]))]);
    w.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    w.apply_entries(None, &[(0, Entry::Delete)]).unwrap();

    let mut alternate = w.packet();
    alternate.alternate_baselines = vec![(1, 0)];
    w.apply(&alternate.bytes(&[(1, Entry::create(STATS, 1, &[]))], &[]))
        .unwrap();
    assert_eq!(w.entities.get(1).unwrap().i32(&fp(HEALTH)), Some(10));
}

#[test]
fn clearing_entities_refunds_a_committed_sparse_alternate_baseline() {
    let (serializers, classes) = layout();
    let mut w = World::new(
        serializers,
        classes,
        Limits {
            max_entity_values: 2,
            ..Limits::DEFAULT
        },
        7,
    );
    baseline_table(
        &mut w,
        &[
            (4, vec![]),
            (5, vec![]),
            (6, vec![]),
            (7, update_bytes(&[(HEALTH, Signed(50))])),
        ],
    );
    let mut alternate = w.packet();
    alternate.alternate_baselines = vec![(3, 3)];
    w.apply(&alternate.bytes(&[(3, thing(1, &[]))], &[]))
        .unwrap();
    assert_eq!(w.entities.get(3).unwrap().i32(&fp(HEALTH)), Some(50));

    w.entities.clear();
    w.apply_entries(
        None,
        &[(
            2,
            Entry::create(STATS, 1, &[(HEALTH, Signed(4)), (MANA, Signed(8))]),
        )],
    )
    .unwrap();
    assert_eq!(w.entities.get(2).unwrap().i32(&fp(MANA)), Some(8));
}

#[test]
fn rejected_snapshot_preserves_budget_charge_for_a_reused_class_baseline() {
    let (serializers, classes) = layout();
    let mut w = World::new(
        serializers,
        classes,
        Limits {
            max_entity_values: 2,
            ..Limits::DEFAULT
        },
        7,
    );
    baseline_table(&mut w, &[(THING, update_bytes(&[(HEALTH, Signed(10))]))]);
    w.apply_entries(None, &[(0, thing(1, &[]))]).unwrap();
    w.apply_entries(None, &[(0, Entry::Delete)]).unwrap();

    let bad = w
        .packet()
        .bytes(&[(0, thing(1, &[])), (1, Entry::update(&[]))], &[]);
    let err = w.apply_snapshot(&bad).unwrap_err();
    assert!(matches!(*err.fault, EntityFault::MissingEntity));

    let values = &[(HEALTH, Signed(4)), (MANA, Signed(8))];
    let packet = w
        .packet()
        .bytes(&[(2, Entry::create(STATS, 1, values))], &[]);
    let error = w
        .entities
        .apply(&PacketEntities::decode(&packet).unwrap(), &w.tables)
        .unwrap_err();
    assert!(matches!(
        *error.fault,
        EntityFault::TooManyValues { limit: 2 }
    ));

    w.entities.clear();
    w.apply(&packet).unwrap();
    assert_eq!(w.entities.get(2).unwrap().i32(&fp(MANA)), Some(8));
}

#[test]
fn deferred_queue_applies_older_ready_packet_before_newer_ready_packet() {
    let mut w = world();
    w.set_tick(10);
    w.apply_entries(None, &[(3, thing(7, &[]))]).unwrap();

    let mut pending = w.delta_packet(12);
    pending.server_tick = Some(14);
    w.apply(&pending.bytes(&[(3, Entry::update(&[(MANA, Float(8.0))]))], &[]))
        .unwrap();
    pending.server_tick = Some(13);
    w.apply(&pending.bytes(&[(3, Entry::update(&[(HEALTH, Signed(11))]))], &[]))
        .unwrap();

    let mut base = w.delta_packet(10);
    base.server_tick = Some(12);
    w.apply(&base.bytes(&[(3, Entry::update(&[(NAME, Text("base"))]))], &[]))
        .unwrap();
    let entity = w.entities.get(3).unwrap();
    assert_eq!(
        (entity.i32(&fp(HEALTH)), entity.f32(&fp(MANA))),
        (Some(11), Some(8.0))
    );
    let paths: Vec<_> = w
        .entities
        .events()
        .iter()
        .map(|event| w.entities.changed_paths(event).to_vec())
        .collect();
    assert_eq!(paths, [vec![fp(NAME)], vec![fp(HEALTH)], vec![fp(MANA)]]);
}
