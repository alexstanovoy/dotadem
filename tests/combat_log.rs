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
use dotadem::message::dota::{CombatLogBulkData, CombatLogEntry};
use dotadem::message::net::{GameEvent, GameEventList};
use dotadem::{Demo, DemoMessage, GameEvents, Limits, StringTables};

fn build_combat_log_names_table(entries: &[&[u8]]) -> StringTables {
    // Create the "CombatLogNames" table first, then populate it via a DEM_StringTables snapshot.
    let create_bytes = message(&[text(1, COMBAT_LOG_NAMES_TABLE), field_varint(2, 0)]);
    let create = dotadem::message::net::CreateStringTable::decode(&create_bytes).unwrap();
    let mut tables = StringTables::default();
    tables.create(&create, |_, _| {}).unwrap();

    let items: Vec<Vec<u8>> = entries
        .iter()
        .map(|key| snapshot_item_bytes(key, None))
        .collect();
    let snapshot_bytes = string_table_snapshot(&[(COMBAT_LOG_NAMES_TABLE, items)]);
    let snapshot = dotadem::message::demo::StringTablesSnapshot::decode(&snapshot_bytes).unwrap();
    tables.apply_snapshot(&snapshot, |_, _| {}).unwrap();
    tables
}

type DescriptorSpec<'a> = (Option<i32>, Option<&'a str>, &'a [(i32, &'a str)]);

fn encode_game_event_list(descriptors: &[DescriptorSpec<'_>]) -> Vec<u8> {
    let mut list_parts = Vec::new();
    for &(eventid, name, keys) in descriptors {
        let mut desc_parts = Vec::new();
        if let Some(id) = eventid {
            desc_parts.push(field_varint(1, id as i64 as u64));
        }
        if let Some(name) = name {
            desc_parts.push(text(2, name));
        }
        for &(key_type, key_name) in keys {
            let key_bytes = message(&[field_varint(1, key_type as i64 as u64), text(2, key_name)]);
            desc_parts.push(field_bytes(3, &key_bytes));
        }
        list_parts.push(field_bytes(1, &message(&desc_parts)));
    }
    message(&list_parts)
}

// --- CombatLog tests ---

#[test]
fn combat_log_entry_decodes_fields_and_kind_across_all_delivery_paths() {
    let entry_bytes = message(&[
        field_varint(1, cl::DAMAGE as i64 as u64),
        field_varint(2, 1),                    // target_name
        field_varint(4, 0),                    // attacker_name
        field_varint(6, 2),                    // inflictor_name
        field_varint(8, 1),                    // is_attacker_hero
        field_varint(10, 1),                   // is_target_hero
        field_varint(13, 250),                 // value
        field_varint(14, 420),                 // health
        field_fixed32(15, 123.5f32.to_bits()), // timestamp
        field_varint(40, 3),                   // assist_players[0]
        field_varint(40, 7),                   // assist_players[1]
        field_varint(82, 0),                   // heal_from_regen
    ]);

    let limits = Limits::DEFAULT;

    // 1. DOTA_UM_CombatLogDataHLTV (554)
    let hltv: Vec<_> = combat_log::decode_net_message(
        dota_user_messages::COMBAT_LOG_DATA_HLTV,
        &entry_bytes,
        &limits,
    )
    .unwrap()
    .unwrap()
    .collect::<Result<Vec<_>, _>>()
    .unwrap();
    assert_eq!(hltv.len(), 1);
    let e = hltv[0];
    assert_eq!(e.kind, Some(CombatLogKind(cl::DAMAGE)));
    assert_eq!(e.kind.unwrap().name(), Some("DOTA_COMBATLOG_DAMAGE"));
    assert_eq!(e.kind.unwrap().short_name(), Some("DAMAGE"));
    assert_eq!(e.kind.unwrap().to_string(), "DAMAGE");
    assert_eq!(e.value, Some(250));
    assert_eq!(e.health, Some(420));
    assert_eq!(e.timestamp, Some(123.5));
    assert_eq!(e.is_attacker_hero, Some(true));
    assert_eq!(e.heal_from_regen, Some(false));
    assert_eq!(combat_log::assist_players(&e, &limits).unwrap(), vec![3, 7]);

    // 2. DOTA_UM_CombatLogData (468)
    let legacy: Vec<_> =
        combat_log::decode_net_message(dota_user_messages::COMBAT_LOG_DATA, &entry_bytes, &limits)
            .unwrap()
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
    assert_eq!(legacy, hltv);

    // 3. DOTA_UM_CombatLogBulkData (470)
    let bulk_bytes = message(&[
        field_bytes(1, &entry_bytes),
        field_bytes(1, &entry_bytes),
        field_fixed32(2, 124.0f32.to_bits()),
        field_varint(4, u64::MAX), // player_id = -1
    ]);
    let bulk_entries: Vec<_> = combat_log::decode_net_message(
        dota_user_messages::COMBAT_LOG_BULK_DATA,
        &bulk_bytes,
        &limits,
    )
    .unwrap()
    .unwrap()
    .collect::<Result<Vec<_>, _>>()
    .unwrap();
    assert_eq!(bulk_entries.len(), 2);
    assert_eq!(bulk_entries[0], e);
    assert_eq!(bulk_entries[1], e);

    // Unknown combat log kind decodes losslessly.
    let unknown = CombatLogKind(999);
    assert_eq!(unknown.raw(), 999);
    assert_eq!(unknown.name(), None);
    assert_eq!(unknown.to_string(), "UNKNOWN(999)");

    // Non-combat-log message returns None.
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
    assert_eq!(names.get(Some(3)), None); // out of range
    assert_eq!(names.get(Some(u32::MAX)), None); // huge out of range
    assert_eq!(names.get(None), None);
}

#[test]
fn combat_log_enforces_limits_and_rejects_malformed_input() {
    // Bulk entries limit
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
    let results: Vec<_> = combat_log::decode_net_message(
        dota_user_messages::COMBAT_LOG_BULK_DATA,
        &bulk_bytes,
        &tight,
    )
    .unwrap()
    .unwrap()
    .collect();
    assert_eq!(results.len(), 3);
    assert!(results[0].is_ok());
    assert!(results[1].is_ok());
    assert_eq!(
        results[2],
        Err(CombatLogError::Limit {
            what: "combat log entries per message",
            limit: 2,
        })
    );

    // Assist players limit
    let assists_bytes = message(&[
        field_varint(40, 0),
        field_varint(40, 1),
        field_varint(40, 2),
    ]);
    let entry = CombatLogEntry::decode(&assists_bytes).unwrap();
    assert_eq!(
        combat_log::assist_players(&entry, &tight),
        Err(CombatLogError::Limit {
            what: "combat log assist players",
            limit: 2,
        })
    );

    // Truncated varint in CombatLogEntry and CombatLogBulkData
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
    let list = GameEventList::decode(&list_bytes).unwrap();
    let mut registry = GameEvents::default();
    registry.apply_list(&list).unwrap();
    assert_eq!(registry.len(), 1);
    assert_eq!(registry.descriptor(42).unwrap().name.as_ref(), "test_event");

    let key = |parts: &[Vec<u8>]| field_bytes(3, &message(parts));
    let event_bytes = message(&[
        field_varint(2, 42),
        field_varint(4, 1500),
        key(&[field_varint(1, 1), text(2, "hello")]),
        key(&[field_varint(1, 2), field_fixed32(3, 3.25f32.to_bits())]),
        key(&[field_varint(1, 3), field_varint(4, (-7i64) as u64)]),
        key(&[field_varint(1, 4), field_varint(5, 12)]),
        key(&[field_varint(1, 5), field_varint(6, 3)]),
        key(&[field_varint(1, 6), field_varint(7, 1)]),
        key(&[field_varint(1, 7), field_varint(8, 0x1234_5678_9abc_def0)]),
    ]);
    let raw = GameEvent::decode(&event_bytes).unwrap();
    let decoded = registry.decode(&raw).unwrap();

    assert_eq!(decoded.event_id(), 42);
    assert_eq!(decoded.name(), "test_event");
    assert_eq!(decoded.server_tick(), Some(1500));
    assert_eq!(decoded.str("s"), Some("hello"));
    assert_eq!(decoded.f32("f"), Some(3.25));
    assert_eq!(decoded.i32("l"), Some(-7));
    assert_eq!(decoded.i32("sh"), Some(12));
    assert_eq!(decoded.i32("b"), Some(3));
    assert_eq!(decoded.bool("flag"), Some(true));
    assert_eq!(decoded.u64("id64"), Some(0x1234_5678_9abc_def0));
    assert_eq!(decoded.str("l"), None); // wrong type accessor returns None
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
    let fewer = GameEvent::decode(&fewer_bytes).unwrap();
    let decoded_fewer = registry.decode(&fewer).unwrap();
    assert!(decoded_fewer.fields().is_empty());
    assert_eq!(decoded_fewer.i32("only_one"), None);

    // More keys than descriptor + unknown key type with fallback value and empty key
    let k1 = field_bytes(
        3,
        &message(&[field_varint(1, 1), text(2, "string_not_int")]),
    );
    let k2 = field_bytes(3, &message(&[field_varint(1, 99), field_varint(4, 55)]));
    let k3 = field_bytes(3, &message(&[field_varint(1, 99)]));
    let more_bytes = message(&[field_varint(2, 7), k1, k2, k3]);
    let more = GameEvent::decode(&more_bytes).unwrap();
    let decoded_more = registry.decode(&more).unwrap();
    assert_eq!(decoded_more.fields().len(), 3);
    assert_eq!(decoded_more.str("only_one"), Some("string_not_int"));
    assert_eq!(decoded_more.i32("only_one"), None);
    assert_eq!(decoded_more.fields()[1].name, "");
    assert_eq!(decoded_more.fields()[1].value, GameEventValue::Long(55));
    assert_eq!(decoded_more.fields()[2].value, GameEventValue::Empty);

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

    // Too many descriptors -> error, previous state preserved
    let too_many_desc = encode_game_event_list(&[
        (Some(10), Some("a"), &[]),
        (Some(11), Some("b"), &[]),
        (Some(12), Some("c"), &[]),
    ]);
    assert_eq!(
        registry.apply_list(&GameEventList::decode(&too_many_desc).unwrap()),
        Err(GameEventError::Limit {
            what: "game event descriptors",
            limit: 2,
        })
    );
    assert_eq!(registry.len(), 1);
    assert!(registry.descriptor(1).is_some());

    // Too many keys in descriptor -> error, previous state preserved
    let too_many_keys =
        encode_game_event_list(&[(Some(10), Some("wide"), &[(3, "k1"), (3, "k2"), (3, "k3")])]);
    assert_eq!(
        registry.apply_list(&GameEventList::decode(&too_many_keys).unwrap()),
        Err(GameEventError::Limit {
            what: "game event keys",
            limit: 2,
        })
    );
    assert_eq!(registry.len(), 1);

    // Byte budget exceeded -> error, previous state preserved
    let long_name = "x".repeat(300);
    let too_big = encode_game_event_list(&[(Some(10), Some(&long_name), &[])]);
    assert_eq!(
        registry.apply_list(&GameEventList::decode(&too_big).unwrap()),
        Err(GameEventError::Limit {
            what: "game events bytes",
            limit: 256,
        })
    );
    assert_eq!(registry.len(), 1);

    // Too many keys on GameEvent decode
    let k = field_bytes(3, &field_varint(1, 3));
    let wide_bytes = message(&[field_varint(2, 1), k.clone(), k.clone(), k]);
    let wide_event = GameEvent::decode(&wide_bytes).unwrap();
    assert_eq!(
        registry.decode(&wide_event),
        Err(GameEventError::Limit {
            what: "game event keys",
            limit: 2,
        })
    );

    // Truncated varint in GameEventList / GameEvent
    assert!(GameEventList::decode(&[0x0a, 0x05, 0x08]).is_err());
    assert!(GameEvent::decode(&[0x10]).is_err());
}

#[test]
fn combat_log_kind_accepts_negative_one_and_rejects_out_of_i32_range() {
    // Negative enum (-1 = DOTA_COMBATLOG_INVALID) encoded as 64-bit sign-extended varint
    let neg_one = field_varint(1, (-1i64) as u64);
    let entry = CombatLogEntry::decode(&neg_one).unwrap();
    assert_eq!(entry.kind, Some(CombatLogKind(cl::INVALID)));
    assert_eq!(entry.kind.unwrap().name(), Some("DOTA_COMBATLOG_INVALID"));

    // Out of i32 range (above i32::MAX or below i32::MIN) is rejected
    let above_i32_max = field_varint(1, (i32::MAX as u64) + 1);
    let err = CombatLogEntry::decode(&above_i32_max).unwrap_err();
    assert_eq!(
        err.fault,
        dotadem::Fault::VarintOverflow {
            what: "DOTA_COMBATLOG_TYPES",
            bits: 32,
        }
    );

    let below_i32_min = field_varint(1, ((i32::MIN as i64) - 1) as u64);
    assert_eq!(
        CombatLogEntry::decode(&below_i32_min).unwrap_err().fault,
        dotadem::Fault::VarintOverflow {
            what: "DOTA_COMBATLOG_TYPES",
            bits: 32,
        }
    );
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

    // Each key declares its type but omits its value field.
    let event_bytes = message(&[
        field_varint(2, 11),
        field_bytes(3, &field_varint(1, 1)),
        field_bytes(3, &field_varint(1, 2)),
        field_bytes(3, &field_varint(1, 3)),
        field_bytes(3, &field_varint(1, 6)),
        field_bytes(3, &field_varint(1, 7)),
    ]);
    let raw = GameEvent::decode(&event_bytes).unwrap();
    let decoded = registry.decode(&raw).unwrap();

    for name in ["s", "f", "l", "b", "u"] {
        assert_eq!(decoded.get(name), Some(GameEventValue::Empty), "key {name}");
    }
    assert_eq!(decoded.str("s"), None);
    assert_eq!(decoded.f32("f"), None);
    assert_eq!(decoded.i32("l"), None);
    assert_eq!(decoded.bool("b"), None);
    assert_eq!(decoded.u64("u"), None);
}

#[test]
fn combat_log_entry_roundtrips_all_82_fields() {
    let f = |n: u32, v: f32| field_fixed32(n, v.to_bits());
    let u = |n: u32, v: u64| field_varint(n, v);
    let b = |n: u32, v: bool| field_varint(n, u64::from(v));

    let bytes = message(&[
        u(1, cl::DEATH as u64),
        u(2, 2),
        u(3, 3),
        u(4, 4),
        u(5, 5),
        u(6, 6),
        b(7, true),
        b(8, false),
        b(9, true),
        b(10, true),
        b(11, true),
        b(12, false),
        u(13, 13),
        u(14, (-14i64) as u64),
        f(15, 15.5),
        f(16, 16.5),
        f(17, 17.5),
        b(18, true),
        b(19, false),
        u(20, 20),
        f(21, -21.25),
        f(22, 22.75),
        u(23, 23),
        f(24, 24.5),
        f(25, 25.5),
        u(26, 26),
        u(27, 27),
        u(28, 28),
        u(29, 29),
        u(30, 30),
        u(31, 31),
        u(32, 32),
        u(33, 33),
        u(34, 34),
        u(35, 35),
        b(36, true),
        b(37, true),
        u(38, 38),
        u(39, 39),
        u(40, 1),
        u(40, 4),
        b(41, true),
        b(42, true),
        u(43, 43),
        u(44, 44),
        u(45, 45),
        u(46, 46),
        u(47, 47),
        b(48, true),
        u(49, 49),
        b(50, true),
        u(51, 51),
        u(52, 52),
        u(53, 53),
        f(54, 54.5),
        b(55, true),
        b(56, true),
        b(57, true),
        b(58, true),
        b(59, true),
        b(60, true),
        u(61, 61),
        u(62, 62),
        b(63, true),
        u(64, 64),
        b(65, true),
        b(66, true),
        b(67, true),
        u(68, 68),
        b(69, true),
        b(70, true),
        u(71, 71),
        u(72, 72),
        b(73, true),
        b(74, true),
        b(75, true),
        u(76, 76),
        f(77, 77.5),
        b(78, true),
        b(79, true),
        u(80, 80),
        f(81, 81.5),
        b(82, true),
    ]);

    let e = CombatLogEntry::decode(&bytes).unwrap();
    assert_eq!(e.kind, Some(CombatLogKind(cl::DEATH)));
    assert_eq!(e.target_name, Some(2));
    assert_eq!(e.target_source_name, Some(3));
    assert_eq!(e.attacker_name, Some(4));
    assert_eq!(e.damage_source_name, Some(5));
    assert_eq!(e.inflictor_name, Some(6));
    assert_eq!(e.is_attacker_illusion, Some(true));
    assert_eq!(e.is_attacker_hero, Some(false));
    assert_eq!(e.is_target_illusion, Some(true));
    assert_eq!(e.is_target_hero, Some(true));
    assert_eq!(e.is_visible_radiant, Some(true));
    assert_eq!(e.is_visible_dire, Some(false));
    assert_eq!(e.value, Some(13));
    assert_eq!(e.health, Some(-14));
    assert_eq!(e.timestamp, Some(15.5));
    assert_eq!(e.stun_duration, Some(16.5));
    assert_eq!(e.slow_duration, Some(17.5));
    assert_eq!(e.is_ability_toggle_on, Some(true));
    assert_eq!(e.is_ability_toggle_off, Some(false));
    assert_eq!(e.ability_level, Some(20));
    assert_eq!(e.location_x, Some(-21.25));
    assert_eq!(e.location_y, Some(22.75));
    assert_eq!(e.gold_reason, Some(23));
    assert_eq!(e.timestamp_raw, Some(24.5));
    assert_eq!(e.modifier_duration, Some(25.5));
    assert_eq!(e.xp_reason, Some(26));
    assert_eq!(e.last_hits, Some(27));
    assert_eq!(e.attacker_team, Some(28));
    assert_eq!(e.target_team, Some(29));
    assert_eq!(e.obs_wards_placed, Some(30));
    assert_eq!(e.assist_player0, Some(31));
    assert_eq!(e.assist_player1, Some(32));
    assert_eq!(e.assist_player2, Some(33));
    assert_eq!(e.assist_player3, Some(34));
    assert_eq!(e.stack_count, Some(35));
    assert_eq!(e.hidden_modifier, Some(true));
    assert_eq!(e.is_target_building, Some(true));
    assert_eq!(e.neutral_camp_type, Some(38));
    assert_eq!(e.rune_type, Some(39));
    assert_eq!(
        combat_log::assist_players(&e, &Limits::DEFAULT).unwrap(),
        vec![1, 4]
    );
    assert_eq!(e.is_heal_save, Some(true));
    assert_eq!(e.is_ultimate_ability, Some(true));
    assert_eq!(e.attacker_hero_level, Some(43));
    assert_eq!(e.target_hero_level, Some(44));
    assert_eq!(e.xpm, Some(45));
    assert_eq!(e.gpm, Some(46));
    assert_eq!(e.event_location, Some(47));
    assert_eq!(e.target_is_self, Some(true));
    assert_eq!(e.damage_type, Some(49));
    assert_eq!(e.invisibility_modifier, Some(true));
    assert_eq!(e.damage_category, Some(51));
    assert_eq!(e.networth, Some(52));
    assert_eq!(e.building_type, Some(53));
    assert_eq!(e.modifier_elapsed_duration, Some(54.5));
    assert_eq!(e.silence_modifier, Some(true));
    assert_eq!(e.heal_from_lifesteal, Some(true));
    assert_eq!(e.modifier_purged, Some(true));
    assert_eq!(e.spell_evaded, Some(true));
    assert_eq!(e.motion_controller_modifier, Some(true));
    assert_eq!(e.long_range_kill, Some(true));
    assert_eq!(e.modifier_purge_ability, Some(61));
    assert_eq!(e.modifier_purge_npc, Some(62));
    assert_eq!(e.root_modifier, Some(true));
    assert_eq!(e.total_unit_death_count, Some(64));
    assert_eq!(e.aura_modifier, Some(true));
    assert_eq!(e.armor_debuff_modifier, Some(true));
    assert_eq!(e.no_physical_damage_modifier, Some(true));
    assert_eq!(e.modifier_ability, Some(68));
    assert_eq!(e.modifier_hidden, Some(true));
    assert_eq!(e.inflictor_is_stolen_ability, Some(true));
    assert_eq!(e.kill_eater_event, Some(71));
    assert_eq!(e.unit_status_label, Some(72));
    assert_eq!(e.spell_generated_attack, Some(true));
    assert_eq!(e.at_night_time, Some(true));
    assert_eq!(e.attacker_has_scepter, Some(true));
    assert_eq!(e.neutral_camp_team, Some(76));
    assert_eq!(e.regenerated_health, Some(77.5));
    assert_eq!(e.will_reincarnate, Some(true));
    assert_eq!(e.uses_charges, Some(true));
    assert_eq!(e.tracked_stat_id, Some(80));
    assert_eq!(e.modifier_purged_duration, Some(81.5));
    assert_eq!(e.heal_from_regen, Some(true));
}

fn encode_string_table_keys(entries: &[(u32, &str)]) -> Vec<u8> {
    let mut writer = BitWriter::default();
    let mut previous: i64 = -1;
    for &(index, key) in entries {
        let delta = i64::from(index) - previous;
        if delta == 1 {
            writer.bits(1, 1);
        } else {
            writer.bits(0, 1).varint32((delta - 2) as u32);
        }
        writer
            .bits(1, 1) // has key
            .bits(0, 1) // fresh key (no history reuse)
            .bytes(key.as_bytes())
            .bits(0, 8) // null terminator
            .bits(0, 1); // no value
        previous = i64::from(index);
    }
    writer.finish()
}

#[test]
fn combat_log_buffer_resolves_names_updated_later_in_same_packet() {
    // Packet 1 creates "CombatLogNames" with only entry 0 ("npc_dota_hero_earthshaker").
    let create_data = encode_string_table_keys(&[(0, "npc_dota_hero_earthshaker")]);
    let create_msg = message(&[
        text(1, COMBAT_LOG_NAMES_TABLE),
        field_varint(2, 1),
        field_bytes(7, &create_data),
    ]);
    let packet1 = packet_payload(&[(svc_messages::CREATE_STRING_TABLE, &create_msg)]);

    // Packet 2 mirrors real Source 2 replay ordering: DOTA_UM_CombatLogDataHLTV and
    // DOTA_UM_CombatLogBulkData appear BEFORE SVC_UpdateStringTable adds entries 1..=3.
    let hltv_entry = message(&[
        field_varint(1, cl::ABILITY as i64 as u64),
        field_varint(4, 0), // attacker_name = earthshaker (already present)
        field_varint(2, 1), // target_name = lion (added later in this packet)
        field_varint(6, 2), // inflictor_name = earthshaker_fissure (added later in this packet)
        field_varint(20, 1),
    ]);
    let bulk_entry = message(&[
        field_varint(1, cl::DAMAGE as i64 as u64),
        field_varint(4, 1), // attacker_name = lion (added later in this packet)
        field_varint(6, 3), // inflictor_name = lion_impale (added later in this packet)
        field_varint(13, 80),
    ]);
    let bulk_msg = field_bytes(1, &bulk_entry);
    let update_data = encode_string_table_keys(&[
        (1, "npc_dota_hero_lion"),
        (2, "earthshaker_fissure"),
        (3, "lion_impale"),
    ]);
    let update_msg = update_string_table_msg(0, 3, &update_data);
    let packet2 = packet_payload(&[
        (dota_user_messages::COMBAT_LOG_DATA_HLTV, &hltv_entry),
        (dota_user_messages::COMBAT_LOG_BULK_DATA, &bulk_msg),
        (svc_messages::UPDATE_STRING_TABLE, &update_msg),
    ]);

    let demo_bytes = demo(&[frame(PACKET, 100, &packet1), frame(PACKET, 200, &packet2)]);
    let demo = Demo::parse(&demo_bytes).unwrap();

    // First verify naive immediate resolution drops the newly introduced names in packet 2.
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
                    let entry = entry.unwrap();
                    naive_inflictors.push(names.get(entry.inflictor_name).map(str::to_owned));
                }
                continue;
            }
            naive_tables
                .apply_message(&msg.decode().unwrap(), |_, _| {})
                .unwrap();
        }
    }
    assert_eq!(naive_inflictors, vec![None, None]);

    // Now resolve with per-packet CombatLogBuffer after all string-table updates in the packet.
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
            if pending.push_message(&msg).unwrap() {
                continue;
            }
            tables
                .apply_message(&msg.decode().unwrap(), |_, _| {})
                .unwrap();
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
    let small = field_varint(1, cl::DAMAGE as i64 as u64);

    // Non-combat-log messages are ignored and do not consume budget.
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
    assert_eq!(buffer.len(), 2);
    assert_eq!(buffer.buffered_bytes(), small.len() * 2);

    // Message count limit enforced.
    assert_eq!(
        buffer.push_net_message(dota_user_messages::COMBAT_LOG_DATA_HLTV, &small),
        Err(CombatLogError::Limit {
            what: "buffered combat log messages",
            limit: 2,
        })
    );

    // Clearing resets count and bytes so the buffer can be reused.
    buffer.clear();
    assert!(buffer.is_empty());
    assert_eq!(buffer.buffered_bytes(), 0);

    // Byte budget limit enforced.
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
        field_varint(1, cl::MODIFIER_STACK_EVENT as i64 as u64),
        field_varint(2, 0),                    // target_name
        field_varint(6, 1),                    // inflictor_name
        field_varint(13, 0),                   // value = 0 on wire
        field_fixed32(15, 240.5f32.to_bits()), // timestamp
        field_fixed32(25, 12.0f32.to_bits()),  // modifier_duration
        field_varint(35, 9),                   // stack_count
    ]);
    let entry = CombatLogEntry::decode(&entry_bytes).unwrap();
    assert_eq!(entry.kind, Some(CombatLogKind(cl::MODIFIER_STACK_EVENT)));
    assert_eq!(entry.kind.unwrap().to_string(), "MODIFIER_STACK_EVENT");
    assert_eq!(entry.value, Some(0));
    assert_eq!(entry.stack_count, Some(9));
    assert_eq!(entry.modifier_duration, Some(12.0));
}
