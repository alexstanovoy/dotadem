//! Tests for Dota 2 combat log decoding (`CombatLogEntry`, `CombatLogBulkData`, `CombatLogNames`,
//! `CombatLogKind`) and typed Source 2 game events (`GameEvents`, `DecodedGameEvent`), including
//! adversarial / hostile input bounds.

mod common;

use common::*;
use dotadem::combat_log::{
    self, COMBAT_LOG_NAMES_TABLE, CombatLogBuffer, CombatLogError, CombatLogKind, CombatLogNames,
};
use dotadem::game_events::{GameEventError, GameEventValue};
use dotadem::kinds::{combat_log as cl, dota_user_messages, svc_messages};
use dotadem::message::demo::StringTablesSnapshot;
use dotadem::message::dota::{CombatLogBulkData, CombatLogEntry};
use dotadem::message::net::{CreateStringTable, GameEvent, GameEventList};
use dotadem::{Demo, DemoMessage, Fault, GameEvents, Limits, StringTables};

fn build_combat_log_names_table(entries: &[&[u8]]) -> StringTables {
    let create_bytes = message(&[text(1, COMBAT_LOG_NAMES_TABLE), field_varint(2, 0)]);
    let mut tables = StringTables::default();
    tables
        .create(
            &CreateStringTable::decode(&create_bytes).unwrap(),
            |_, _| {},
        )
        .unwrap();

    let items: Vec<_> = entries
        .iter()
        .map(|key| snapshot_item_bytes(key, None))
        .collect();
    let snapshot_bytes = string_table_snapshot(&[(COMBAT_LOG_NAMES_TABLE, items)]);
    let snapshot = StringTablesSnapshot::decode(&snapshot_bytes).unwrap();
    tables.apply_snapshot(&snapshot, |_, _| {}).unwrap();
    tables
}

fn decode_cl<'a>(
    kind: u32,
    payload: &'a [u8],
    limits: &Limits,
) -> Vec<Result<CombatLogEntry<'a>, CombatLogError>> {
    combat_log::decode_net_message(kind, payload, limits)
        .unwrap()
        .unwrap()
        .collect()
}

fn decode_cl_ok<'a>(kind: u32, payload: &'a [u8], limits: &Limits) -> Vec<CombatLogEntry<'a>> {
    decode_cl(kind, payload, limits)
        .into_iter()
        .map(Result::unwrap)
        .collect()
}

type DescriptorSpec<'a> = (Option<i32>, Option<&'a str>, &'a [(i32, &'a str)]);

fn encode_game_event_list(descriptors: &[DescriptorSpec<'_>]) -> Vec<u8> {
    let list_parts: Vec<_> = descriptors
        .iter()
        .map(|&(eventid, name, keys)| {
            let mut desc = Vec::new();
            if let Some(id) = eventid {
                desc.push(field_i32(1, id));
            }
            if let Some(name) = name {
                desc.push(text(2, name));
            }
            for &(key_type, key_name) in keys {
                desc.push(field_bytes(
                    3,
                    &message(&[field_i32(1, key_type), text(2, key_name)]),
                ));
            }
            field_bytes(1, &message(&desc))
        })
        .collect();
    message(&list_parts)
}

fn encode_st_keys(entries: &[(StIndex, &str)]) -> Vec<u8> {
    let st_entries: Vec<_> = entries
        .iter()
        .map(|&(index, key)| StEntry {
            index,
            key: StKey::Fresh(key),
            value: None,
            compressed: false,
        })
        .collect();
    encode_st_entries(&st_entries, StPacking::default())
}

// --- CombatLog tests ---

#[test]
fn combat_log_entry_decodes_fields_and_kind_across_all_delivery_paths() {
    let mut parts = varints(&[
        (2, 1),  // target_name
        (4, 0),  // attacker_name
        (6, 2),  // inflictor_name
        (8, 1),  // is_attacker_hero
        (10, 1), // is_target_hero
        (13, 250),
        (14, 420),
        (40, 3), // assist_players[0]
        (40, 7), // assist_players[1]
        (82, 0), // heal_from_regen
    ]);
    parts.extend([field_i32(1, cl::DAMAGE), field_f32(15, 123.5)]);
    let entry_bytes = message(&parts);
    let limits = Limits::DEFAULT;

    // 1. DOTA_UM_CombatLogDataHLTV (554)
    let hltv = decode_cl_ok(
        dota_user_messages::COMBAT_LOG_DATA_HLTV,
        &entry_bytes,
        &limits,
    );
    assert_eq!(hltv.len(), 1);
    let e = hltv[0];
    fields!(
        e,
        kind = CombatLogKind(cl::DAMAGE),
        value = 250,
        health = 420,
        timestamp = 123.5,
        is_attacker_hero = true,
        heal_from_regen = false
    );
    assert_eq!(e.kind.unwrap().name(), Some("DOTA_COMBATLOG_DAMAGE"));
    assert_eq!(e.kind.unwrap().short_name(), Some("DAMAGE"));
    assert_eq!(e.kind.unwrap().to_string(), "DAMAGE");
    assert_eq!(combat_log::assist_players(&e, &limits).unwrap(), vec![3, 7]);

    // 2. DOTA_UM_CombatLogData (468)
    assert_eq!(
        decode_cl_ok(dota_user_messages::COMBAT_LOG_DATA, &entry_bytes, &limits),
        hltv
    );

    // 3. DOTA_UM_CombatLogBulkData (470)
    let bulk_bytes = message(&[
        field_bytes(1, &entry_bytes),
        field_bytes(1, &entry_bytes),
        field_f32(2, 124.0),
        field_i32(4, -1),
    ]);
    assert_eq!(
        decode_cl_ok(
            dota_user_messages::COMBAT_LOG_BULK_DATA,
            &bulk_bytes,
            &limits
        ),
        vec![e, e]
    );

    // Unknown combat log kind decodes losslessly; non-combat-log returns None.
    let unknown = CombatLogKind(999);
    assert_eq!((unknown.raw(), unknown.name()), (999, None));
    assert_eq!(unknown.to_string(), "UNKNOWN(999)");
    assert!(
        combat_log::decode_net_message(dota_user_messages::CHAT_EVENT, &[], &limits)
            .unwrap()
            .is_none()
    );
}

#[test]
fn combat_log_names_resolves_indices_and_handles_missing_or_out_of_range() {
    let empty = StringTables::default();
    let empty_names = CombatLogNames::new(&empty);
    assert!(empty_names.is_empty());
    assert_eq!(empty_names.get(Some(0)), None);

    let tables = build_combat_log_names_table(&[
        b"npc_dota_hero_lina",
        b"npc_dota_hero_axe",
        b"lina_laguna_blade",
    ]);
    let names = CombatLogNames::new(&tables);
    assert_eq!(names.len(), 3);
    assert_eq!(names.get(Some(0)), Some("npc_dota_hero_lina"));
    assert_eq!(names.get(Some(1)), Some("npc_dota_hero_axe"));
    assert_eq!(names.get_index(2), Some("lina_laguna_blade"));
    assert_eq!(names.get(Some(3)), None);
    assert_eq!(names.get(Some(u32::MAX)), None);
    assert_eq!(names.get(None), None);
}

#[test]
fn combat_log_enforces_limits_and_rejects_malformed_input() {
    let entry_bytes = field_varint(1, 0);
    let bulk_bytes = message(&[
        field_bytes(1, &entry_bytes),
        field_bytes(1, &entry_bytes),
        field_bytes(1, &entry_bytes),
    ]);
    let tight = Limits {
        max_combat_log_entries_per_message: 2,
        max_combat_log_assist_players: 2,
        ..Limits::DEFAULT
    };
    let results = decode_cl(
        dota_user_messages::COMBAT_LOG_BULK_DATA,
        &bulk_bytes,
        &tight,
    );
    assert_eq!(results.len(), 3);
    assert!(results[0].is_ok() && results[1].is_ok());
    assert_eq!(
        results[2],
        Err(CombatLogError::Limit {
            what: "combat log entries per message",
            limit: 2,
        })
    );

    let assists_bytes = message(&varints(&[(40, 0), (40, 1), (40, 2)]));
    let entry = CombatLogEntry::decode(&assists_bytes).unwrap();
    assert_eq!(
        combat_log::assist_players(&entry, &tight),
        Err(CombatLogError::Limit {
            what: "combat log assist players",
            limit: 2,
        })
    );

    assert!(CombatLogEntry::decode(&[0x08]).is_err());
    assert!(CombatLogBulkData::decode(&[0x0a, 0x05, 0x08]).is_err());
}

// --- GameEvents tests ---

#[test]
fn game_events_registers_descriptors_and_decodes_all_value_types() {
    let list_bytes = encode_game_event_list(&[(
        Some(42),
        Some("test_event"),
        &[
            (1, "s"),
            (2, "f"),
            (3, "l"),
            (4, "sh"),
            (5, "b"),
            (6, "flag"),
            (7, "id64"),
        ],
    )]);
    let mut registry = GameEvents::default();
    registry
        .apply_list(&GameEventList::decode(&list_bytes).unwrap())
        .unwrap();
    assert_eq!(registry.len(), 1);
    assert_eq!(registry.descriptor(42).unwrap().name.as_ref(), "test_event");

    let key = |parts: &[Vec<u8>]| field_bytes(3, &message(parts));
    let event_bytes = message(&[
        field_varint(2, 42),
        field_varint(4, 1500),
        key(&[field_varint(1, 1), text(2, "hello")]),
        key(&[field_varint(1, 2), field_f32(3, 3.25)]),
        key(&[field_varint(1, 3), field_i32(4, -7)]),
        key(&[field_varint(1, 4), field_varint(5, 12)]),
        key(&[field_varint(1, 5), field_varint(6, 3)]),
        key(&[field_varint(1, 6), field_varint(7, 1)]),
        key(&[field_varint(1, 7), field_varint(8, 0x1234_5678_9abc_def0)]),
    ]);
    let decoded = registry
        .decode(&GameEvent::decode(&event_bytes).unwrap())
        .unwrap();

    assert_eq!(
        (decoded.event_id(), decoded.name(), decoded.server_tick()),
        (42, "test_event", Some(1500))
    );
    assert_eq!(decoded.str("s"), Some("hello"));
    assert_eq!(decoded.f32("f"), Some(3.25));
    assert_eq!(decoded.i32("l"), Some(-7));
    assert_eq!(decoded.i32("sh"), Some(12));
    assert_eq!(decoded.i32("b"), Some(3));
    assert_eq!(decoded.bool("flag"), Some(true));
    assert_eq!(decoded.u64("id64"), Some(0x1234_5678_9abc_def0));
    assert_eq!(decoded.str("l"), None);
    assert_eq!(decoded.get("missing"), None);
    assert_eq!(decoded.iter().len(), 7);
}

#[test]
fn game_events_handles_mismatched_key_counts_and_types_without_panicking() {
    let list_bytes = encode_game_event_list(&[(Some(7), Some("short_desc"), &[(3, "only_one")])]);
    let mut registry = GameEvents::default();
    registry
        .apply_list(&GameEventList::decode(&list_bytes).unwrap())
        .unwrap();

    // Fewer keys than descriptor (0 keys)
    let fewer_bytes = field_varint(2, 7);
    let fewer = registry
        .decode(&GameEvent::decode(&fewer_bytes).unwrap())
        .unwrap();
    assert!(fewer.fields().is_empty());
    assert_eq!(fewer.i32("only_one"), None);

    // More keys than descriptor + unknown key type with fallback value and empty key
    let k1 = field_bytes(
        3,
        &message(&[field_varint(1, 1), text(2, "string_not_int")]),
    );
    let k2 = field_bytes(3, &message(&[field_varint(1, 99), field_varint(4, 55)]));
    let k3 = field_bytes(3, &field_varint(1, 99));
    let more_bytes = message(&[field_varint(2, 7), k1, k2, k3]);
    let more = registry
        .decode(&GameEvent::decode(&more_bytes).unwrap())
        .unwrap();
    assert_eq!(more.fields().len(), 3);
    assert_eq!(more.str("only_one"), Some("string_not_int"));
    assert_eq!(more.i32("only_one"), None);
    assert_eq!(more.fields()[1].name, "");
    assert_eq!(more.fields()[1].value, GameEventValue::Long(55));
    assert_eq!(more.fields()[2].value, GameEventValue::Empty);

    // Missing and unknown eventid
    assert_eq!(
        registry.decode(&GameEvent::decode(&[]).unwrap()),
        Err(GameEventError::MissingEventId)
    );
    assert_eq!(
        registry.decode(&GameEvent::decode(&field_varint(2, 999)).unwrap()),
        Err(GameEventError::UnknownEvent { eventid: 999 })
    );
}

#[test]
fn game_events_enforces_limits_and_preserves_state_atomically_on_error() {
    let limits = Limits {
        max_game_event_descriptors: 2,
        max_game_event_keys: 2,
        max_game_events_bytes: 256,
        ..Limits::DEFAULT
    };
    let mut registry = GameEvents::new(limits);

    let ok_list = encode_game_event_list(&[(Some(1), Some("valid"), &[(3, "a")])]);
    registry
        .apply_list(&GameEventList::decode(&ok_list).unwrap())
        .unwrap();
    assert_eq!(registry.len(), 1);

    let long_name = "x".repeat(300);
    let rejected_lists: &[(&[DescriptorSpec<'_>], &str, usize)] = &[
        (
            &[
                (Some(10), Some("a"), &[]),
                (Some(11), Some("b"), &[]),
                (Some(12), Some("c"), &[]),
            ],
            "game event descriptors",
            2,
        ),
        (
            &[(Some(10), Some("wide"), &[(3, "k1"), (3, "k2"), (3, "k3")])],
            "game event keys",
            2,
        ),
        (
            &[(Some(10), Some(&long_name), &[])],
            "game events bytes",
            256,
        ),
    ];
    for &(specs, what, limit) in rejected_lists {
        let bytes = encode_game_event_list(specs);
        assert_eq!(
            registry.apply_list(&GameEventList::decode(&bytes).unwrap()),
            Err(GameEventError::Limit { what, limit })
        );
        assert_eq!(registry.len(), 1);
        assert!(registry.descriptor(1).is_some());
    }

    // Too many keys on GameEvent decode
    let k = field_bytes(3, &field_varint(1, 3));
    let wide_bytes = message(&[field_varint(2, 1), k.clone(), k.clone(), k]);
    assert_eq!(
        registry.decode(&GameEvent::decode(&wide_bytes).unwrap()),
        Err(GameEventError::Limit {
            what: "game event keys",
            limit: 2,
        })
    );

    assert!(GameEventList::decode(&[0x0a, 0x05, 0x08]).is_err());
    assert!(GameEvent::decode(&[0x10]).is_err());
}

#[test]
fn combat_log_kind_accepts_negative_one_and_rejects_out_of_i32_range() {
    let neg_one = field_i32(1, -1);
    let entry = CombatLogEntry::decode(&neg_one).unwrap();
    assert_eq!(entry.kind, Some(CombatLogKind(cl::INVALID)));
    assert_eq!(entry.kind.unwrap().name(), Some("DOTA_COMBATLOG_INVALID"));

    for bad in [(i32::MAX as u64) + 1, ((i32::MIN as i64) - 1) as u64] {
        assert_eq!(
            CombatLogEntry::decode(&field_varint(1, bad))
                .unwrap_err()
                .fault,
            Fault::VarintOverflow {
                what: "DOTA_COMBATLOG_TYPES",
                bits: 32,
            }
        );
    }
}

#[test]
fn game_events_omitted_typed_key_values_decode_as_empty() {
    let list_bytes = encode_game_event_list(&[(
        Some(11),
        Some("omitted_values"),
        &[(1, "s"), (2, "f"), (3, "l"), (6, "b"), (7, "u")],
    )]);
    let mut registry = GameEvents::default();
    registry
        .apply_list(&GameEventList::decode(&list_bytes).unwrap())
        .unwrap();

    let mut parts = vec![field_varint(2, 11)];
    for kind in [1, 2, 3, 6, 7] {
        parts.push(field_bytes(3, &field_varint(1, kind)));
    }
    let event_bytes = message(&parts);
    let decoded = registry
        .decode(&GameEvent::decode(&event_bytes).unwrap())
        .unwrap();

    for name in ["s", "f", "l", "b", "u"] {
        assert_eq!(decoded.get(name), Some(GameEventValue::Empty), "key {name}");
    }
    assert_eq!(
        (
            decoded.str("s"),
            decoded.f32("f"),
            decoded.i32("l"),
            decoded.bool("b"),
            decoded.u64("u"),
        ),
        (None, None, None, None, None)
    );
}

#[test]
fn combat_log_entry_roundtrips_all_82_fields() {
    let mut parts = vec![
        field_varint(1, cl::DEATH as u64),
        field_i32(14, -14),
        field_varint(40, 1),
        field_varint(40, 4),
    ];
    for tag in [
        2, 3, 4, 5, 6, 13, 20, 23, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 38, 39, 43, 44, 45, 46,
        47, 49, 51, 52, 53, 61, 62, 64, 68, 71, 72, 76, 80,
    ] {
        parts.push(field_varint(tag, u64::from(tag)));
    }
    for tag in [
        7, 9, 10, 11, 18, 36, 37, 41, 42, 48, 50, 55, 56, 57, 58, 59, 60, 63, 65, 66, 67, 69, 70,
        73, 74, 75, 78, 79, 82,
    ] {
        parts.push(field_varint(tag, 1));
    }
    for tag in [8, 12, 19] {
        parts.push(field_varint(tag, 0));
    }
    for (tag, val) in [
        (15, 15.5),
        (16, 16.5),
        (17, 17.5),
        (21, -21.25),
        (22, 22.75),
        (24, 24.5),
        (25, 25.5),
        (54, 54.5),
        (77, 77.5),
        (81, 81.5),
    ] {
        parts.push(field_f32(tag, val));
    }

    let bytes = message(&parts);
    let e = CombatLogEntry::decode(&bytes).unwrap();
    fields!(
        e,
        kind = CombatLogKind(cl::DEATH),
        target_name = 2,
        target_source_name = 3,
        attacker_name = 4,
        damage_source_name = 5,
        inflictor_name = 6,
        is_attacker_illusion = true,
        is_attacker_hero = false,
        is_target_illusion = true,
        is_target_hero = true,
        is_visible_radiant = true,
        is_visible_dire = false,
        value = 13,
        health = -14,
        timestamp = 15.5,
        stun_duration = 16.5,
        slow_duration = 17.5,
        is_ability_toggle_on = true,
        is_ability_toggle_off = false,
        ability_level = 20,
        location_x = -21.25,
        location_y = 22.75,
        gold_reason = 23,
        timestamp_raw = 24.5,
        modifier_duration = 25.5,
        xp_reason = 26,
        last_hits = 27,
        attacker_team = 28,
        target_team = 29,
        obs_wards_placed = 30,
        assist_player0 = 31,
        assist_player1 = 32,
        assist_player2 = 33,
        assist_player3 = 34,
        stack_count = 35,
        hidden_modifier = true,
        is_target_building = true,
        neutral_camp_type = 38,
        rune_type = 39,
        is_heal_save = true,
        is_ultimate_ability = true,
        attacker_hero_level = 43,
        target_hero_level = 44,
        xpm = 45,
        gpm = 46,
        event_location = 47,
        target_is_self = true,
        damage_type = 49,
        invisibility_modifier = true,
        damage_category = 51,
        networth = 52,
        building_type = 53,
        modifier_elapsed_duration = 54.5,
        silence_modifier = true,
        heal_from_lifesteal = true,
        modifier_purged = true,
        spell_evaded = true,
        motion_controller_modifier = true,
        long_range_kill = true,
        modifier_purge_ability = 61,
        modifier_purge_npc = 62,
        root_modifier = true,
        total_unit_death_count = 64,
        aura_modifier = true,
        armor_debuff_modifier = true,
        no_physical_damage_modifier = true,
        modifier_ability = 68,
        modifier_hidden = true,
        inflictor_is_stolen_ability = true,
        kill_eater_event = 71,
        unit_status_label = 72,
        spell_generated_attack = true,
        at_night_time = true,
        attacker_has_scepter = true,
        neutral_camp_team = 76,
        regenerated_health = 77.5,
        will_reincarnate = true,
        uses_charges = true,
        tracked_stat_id = 80,
        modifier_purged_duration = 81.5,
        heal_from_regen = true
    );
    assert_eq!(
        combat_log::assist_players(&e, &Limits::DEFAULT).unwrap(),
        vec![1, 4]
    );
}

#[test]
fn combat_log_buffer_resolves_names_updated_later_in_same_packet() {
    let create_data = encode_st_keys(&[(StIndex::Next, "npc_dota_hero_earthshaker")]);
    let create_msg = create_st_msg(
        COMBAT_LOG_NAMES_TABLE,
        1,
        &create_data,
        StPacking::default(),
    );
    let packet1 = packet_payload(&[(svc_messages::CREATE_STRING_TABLE, &create_msg)]);

    // Packet 2 mirrors real Source 2 replay ordering: combat log arrives BEFORE UpdateStringTable.
    let hltv_entry = message(&[
        field_i32(1, cl::ABILITY),
        field_varint(4, 0),
        field_varint(2, 1),
        field_varint(6, 2),
        field_varint(20, 1),
    ]);
    let bulk_entry = message(&[
        field_i32(1, cl::DAMAGE),
        field_varint(4, 1),
        field_varint(6, 3),
        field_varint(13, 80),
    ]);
    let bulk_msg = field_bytes(1, &bulk_entry);
    let update_data = encode_st_keys(&[
        (StIndex::Skip(0), "npc_dota_hero_lion"),
        (StIndex::Next, "earthshaker_fissure"),
        (StIndex::Next, "lion_impale"),
    ]);
    let update_msg = update_string_table_msg(0, 3, &update_data);
    let packet2 = packet_payload(&[
        (dota_user_messages::COMBAT_LOG_DATA_HLTV, &hltv_entry),
        (dota_user_messages::COMBAT_LOG_BULK_DATA, &bulk_msg),
        (svc_messages::UPDATE_STRING_TABLE, &update_msg),
    ]);

    let demo_bytes = demo(&[frame(PACKET, 100, &packet1), frame(PACKET, 200, &packet2)]);
    let demo = Demo::parse(&demo_bytes).unwrap();

    // Naive immediate resolution drops the newly introduced names in packet 2.
    let mut naive_tables = StringTables::default();
    let mut naive_inflictors = Vec::new();
    for frame in demo.frames() {
        let frame = frame.unwrap();
        let DemoMessage::Packet(packet) = frame.decode().unwrap() else {
            continue;
        };
        for msg in packet.messages() {
            let msg = msg.unwrap();
            if let Some(entries) = combat_log::decode_message(&msg, &Limits::DEFAULT).unwrap() {
                let names = CombatLogNames::new(&naive_tables);
                for entry in entries {
                    naive_inflictors
                        .push(names.get(entry.unwrap().inflictor_name).map(str::to_owned));
                }
            } else {
                naive_tables
                    .apply_message(&msg.decode().unwrap(), |_, _| {})
                    .unwrap();
            }
        }
    }
    assert_eq!(naive_inflictors, vec![None, None]);

    // Per-packet CombatLogBuffer resolves after all string-table updates in the packet.
    let mut tables = StringTables::default();
    let mut pending = CombatLogBuffer::default();
    let mut resolved = Vec::new();
    for frame in demo.frames() {
        let frame = frame.unwrap();
        let DemoMessage::Packet(packet) = frame.decode().unwrap() else {
            continue;
        };
        pending.clear();
        for msg in packet.messages() {
            let msg = msg.unwrap();
            if !pending.push_message(&msg).unwrap() {
                tables
                    .apply_message(&msg.decode().unwrap(), |_, _| {})
                    .unwrap();
            }
        }
        let names = CombatLogNames::new(&tables);
        for entry in pending.entries() {
            let entry = entry.unwrap();
            resolved.push((
                entry.kind.unwrap().short_name().unwrap(),
                names.get(entry.attacker_name).map(str::to_owned),
                names.get(entry.target_name).map(str::to_owned),
                names.get(entry.inflictor_name).map(str::to_owned),
            ));
        }
    }
    assert_eq!(
        resolved,
        vec![
            (
                "ABILITY",
                Some("npc_dota_hero_earthshaker".to_owned()),
                Some("npc_dota_hero_lion".to_owned()),
                Some("earthshaker_fissure".to_owned()),
            ),
            (
                "DAMAGE",
                Some("npc_dota_hero_lion".to_owned()),
                None,
                Some("lion_impale".to_owned()),
            ),
        ]
    );
}

#[test]
fn combat_log_buffer_enforces_limits_and_clears_cleanly() {
    let tight = Limits {
        max_net_messages: 2,
        max_decompressed_bytes: 16,
        ..Limits::DEFAULT
    };
    let mut buffer = CombatLogBuffer::new(tight);
    let small = field_i32(1, cl::DAMAGE);

    assert!(
        !buffer
            .push_net_message(dota_user_messages::CHAT_EVENT, &[0u8; 64])
            .unwrap()
    );
    assert!(buffer.is_empty());

    assert!(
        buffer
            .push_net_message(dota_user_messages::COMBAT_LOG_DATA_HLTV, &small)
            .unwrap()
    );
    assert!(
        buffer
            .push_net_message(dota_user_messages::COMBAT_LOG_DATA, &small)
            .unwrap()
    );
    assert_eq!(
        (buffer.len(), buffer.buffered_bytes()),
        (2, small.len() * 2)
    );

    assert_eq!(
        buffer.push_net_message(dota_user_messages::COMBAT_LOG_DATA_HLTV, &small),
        Err(CombatLogError::Limit {
            what: "buffered combat log messages",
            limit: 2,
        })
    );

    buffer.clear();
    assert!(buffer.is_empty());
    assert_eq!(buffer.buffered_bytes(), 0);

    assert_eq!(
        buffer.push_net_message(dota_user_messages::COMBAT_LOG_DATA_HLTV, &[0u8; 17]),
        Err(CombatLogError::Limit {
            what: "buffered combat log bytes",
            limit: 16,
        })
    );
    assert!(buffer.is_empty());
}

#[test]
fn modifier_stack_event_decodes_stack_count_and_duration_alongside_zero_value() {
    let entry_bytes = message(&[
        field_i32(1, cl::MODIFIER_STACK_EVENT),
        field_varint(2, 0),
        field_varint(6, 1),
        field_varint(13, 0),
        field_f32(15, 240.5),
        field_f32(25, 12.0),
        field_varint(35, 9),
    ]);
    let entry = CombatLogEntry::decode(&entry_bytes).unwrap();
    fields!(
        entry,
        kind = CombatLogKind(cl::MODIFIER_STACK_EVENT),
        value = 0,
        stack_count = 9,
        modifier_duration = 12.0
    );
    assert_eq!(entry.kind.unwrap().to_string(), "MODIFIER_STACK_EVENT");
}

#[test]
fn p3_combat_log_enforces_zero_limit_on_single_and_does_not_decode_past_bulk_limit() {
    let zero_limit = Limits {
        max_combat_log_entries_per_message: 0,
        ..Limits::DEFAULT
    };
    let single = field_i32(1, cl::DAMAGE);
    let mut iter = combat_log::decode_net_message(
        dota_user_messages::COMBAT_LOG_DATA_HLTV,
        &single,
        &zero_limit,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        iter.next(),
        Some(Err(CombatLogError::Limit {
            what: "combat log entries per message",
            limit: 0,
        }))
    );

    // Bulk with limit = 1 and a MALFORMED 2nd entry: limit must trigger BEFORE decoding entry 2.
    let one_limit = Limits {
        max_combat_log_entries_per_message: 1,
        ..Limits::DEFAULT
    };
    let bulk = message(&[
        field_bytes(1, &single),
        field_bytes(1, &[0x08]), // truncated varint inside 2nd entry
    ]);
    let mut bulk_iter =
        combat_log::decode_net_message(dota_user_messages::COMBAT_LOG_BULK_DATA, &bulk, &one_limit)
            .unwrap()
            .unwrap();
    assert!(bulk_iter.next().unwrap().is_ok());
    assert_eq!(
        bulk_iter.next(),
        Some(Err(CombatLogError::Limit {
            what: "combat log entries per message",
            limit: 1,
        }))
    );
}
