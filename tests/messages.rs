//! The message decoders on synthetic messages: what they read, what they skip and the exact
//! errors of malformed ones.

mod common;

use common::*;
use dotadem::kinds::{
    base_entity_messages, base_game_events, base_user_messages, demo_commands, dota_user_messages,
    net_messages, svc_messages, te_messages,
};
use dotadem::message::dota::DotaUnitEventType;
use dotadem::message::match_data::EconItem;
use dotadem::message::net::{
    GameSessionConfiguration, NonTransmittedEntities, NonTransmittedEntity,
};
use dotadem::message::{Decode, demo, net};
use dotadem::{
    Demo, DemoMessage, Fault, FrameKind, KeyValueEvent, Limits, Message, VbkvError, VbkvReader,
};

fn error(result: Result<impl std::fmt::Debug, dotadem::MessageError>) -> String {
    result.unwrap_err().to_string()
}

fn class(id: u64, name: &str) -> Vec<u8> {
    message(&[field_varint(1, id), text(2, name)])
}

// --- scalars ---

#[test]
fn scalars_of_every_type_edge_cases_and_unknown_fields() {
    let bytes = message(&[
        text(1, "genericprecache"),
        field_varint(2, 7),
        field_varint(3, 1),
        field_bytes(7, &[1, 2, 3]),
    ]);
    let table = net::CreateStringTable::decode(&bytes).unwrap();
    fields!(
        table,
        name = "genericprecache",
        num_entries = 7,
        user_data_fixed_size = true,
        string_data = &[1u8, 2, 3][..]
    );
    assert_eq!((table.flags, table.data_compressed), (None, None));

    // Float bits, negative 10-byte int32, low-bit varint truncation, non-zero bools, last-wins.
    assert_eq!(
        net::ServerInfo::decode(&field_fixed32(13, 0x3d08_8889))
            .unwrap()
            .tick_interval
            .map(f32::to_bits),
        Some(0x3d08_8889)
    );
    assert_eq!(
        net::ServerInfo::decode(&field_varint(12, u64::MAX))
            .unwrap()
            .player_slot,
        Some(-1)
    );
    let truncated = message(&[
        field_varint(1, (1 << 32) | 5),
        field_varint(12, (1 << 33) | 9),
    ]);
    assert_eq!(net::Tick::decode(&truncated).unwrap().tick, Some(5));
    assert_eq!(
        net::UpdateStringTable::decode(&field_varint(1, 0x1_0000_0003))
            .unwrap()
            .table_id,
        Some(3)
    );
    let flags = message(&[field_varint(3, 2), field_varint(4, 0)]);
    let info = net::ServerInfo::decode(&flags).unwrap();
    assert_eq!((info.is_dedicated, info.is_hltv), (Some(true), Some(false)));
    assert_eq!(
        net::Tick::decode(&message(&[field_varint(1, 10), field_varint(1, 20)]))
            .unwrap()
            .tick,
        Some(20)
    );

    // Unknown fields of every wire type and groups are skipped; empty messages decode absent.
    let mut skipped = message(&[
        field_varint(1, 9),
        field_varint(100, 1),
        field_bytes(101, b"skip me"),
        field_fixed32(102, 5),
        field_fixed64(103, 0),
    ]);
    skipped.extend(varint(104 << 3 | 3));
    skipped.extend(field_varint(1, 99));
    skipped.extend(varint(104 << 3 | 4));
    assert_eq!(net::Tick::decode(&skipped).unwrap().tick, Some(9));
    assert_eq!(net::Tick::decode(&[]).unwrap().tick, None);
    demo::SyncTick::decode(&[]).unwrap();
}

// --- errors ---

#[test]
fn malformed_messages_report_message_offset_and_reason() {
    let mut truncated_len = field_varint(1, 1);
    truncated_len.extend(varint(14 << 3 | 2));
    truncated_len.extend(varint(20));
    truncated_len.extend(b"abc");

    let mut stray_group_end = field_varint(1, 1);
    stray_group_end.extend(varint(50 << 3 | 4));

    assert_eq!(
        error(net::Tick::decode(&field_bytes(1, b"x"))),
        "CNETMsg_Tick at byte 0: field 1 has wire type 2, expected 0"
    );
    assert_eq!(
        error(net::UpdateStringTable::decode(&message(&[
            field_varint(1, 1),
            field_bytes(2, b"x"),
        ]))),
        "CSVCMsg_UpdateStringTable at byte 2: field 2 has wire type 2, expected 0"
    );
    assert_eq!(
        error(net::ServerInfo::decode(&field_bytes(
            14,
            &[b'a', 0xff, b'b']
        ))),
        "CSVCMsg_ServerInfo at byte 0: field 14 is not valid UTF-8: valid up to byte 1"
    );
    assert_eq!(
        error(net::ServerInfo::decode(&truncated_len)),
        "CSVCMsg_ServerInfo at byte 2: length-delimited field needs 20 bytes but only 3 are left"
    );
    assert_eq!(
        error(net::Tick::decode(&[0x08])),
        "CNETMsg_Tick at byte 0: varint field needs 1 bytes but only 0 are left"
    );
    assert_eq!(
        error(net::Tick::decode(&[0x00, 0x01])),
        "CNETMsg_Tick at byte 0: field number 0 is invalid"
    );
    assert_eq!(
        error(net::Tick::decode(&stray_group_end)),
        "CNETMsg_Tick at byte 2: protobuf group end of field 50 does not match an open group"
    );
}

// --- nested and repeated fields ---

#[test]
fn repeated_messages_and_scalars_decode_in_order_and_fuse_on_error() {
    // Ordered repeated messages
    let bytes = message(&[
        field_bytes(1, &class(0, "CWorld")),
        field_varint(9, 1),
        field_bytes(1, &class(1, "CDOTA_Unit")),
    ]);
    let info = demo::ClassInfo::decode(&bytes).unwrap();
    assert_eq!(info.classes().checked_len(), Ok(2));
    let classes: Vec<_> = info
        .classes()
        .map(|c| {
            let c = c.unwrap();
            (c.class_id, c.network_name)
        })
        .collect();
    assert_eq!(
        classes,
        [(Some(0), Some("CWorld")), (Some(1), Some("CDOTA_Unit"))]
    );

    // Malformed repeated message ends iteration and is fused
    let bad_elem = message(&[
        field_bytes(1, &class(0, "CWorld")),
        field_bytes(1, &[0x08]),
        field_bytes(1, &class(2, "never reached")),
    ]);
    let info = demo::ClassInfo::decode(&bad_elem).unwrap();
    let mut it = info.classes();
    assert!(it.next().unwrap().is_ok());
    assert_eq!(
        error(it.next().unwrap()),
        "CDemoClassInfo.class_t at byte 0: varint field needs 1 bytes but only 0 are left"
    );
    assert!(it.next().is_none() && it.next().is_none());

    // Repeated scalars: happy path + fused error
    let good_scalars = message(&[field_bytes(3, b"a"), field_bytes(3, b"bc")]);
    let groups = demo::SpawnGroups::decode(&good_scalars).unwrap();
    assert_eq!(
        groups.msgs().map(Result::unwrap).collect::<Vec<_>>(),
        [&b"a"[..], &b"bc"[..]]
    );
    let bad_scalars = message(&[
        field_bytes(3, b"first"),
        field_varint(3, 99),
        field_bytes(3, b"never reached"),
    ]);
    let groups = demo::SpawnGroups::decode(&bad_scalars).unwrap();
    let mut msgs = groups.msgs();
    assert_eq!(msgs.next().unwrap().unwrap(), b"first");
    assert_eq!(
        error(msgs.next().unwrap()),
        "CDemoSpawnGroups at byte 7: field 3 has wire type 0, expected 2"
    );
    assert!(msgs.next().is_none() && msgs.next().is_none());

    // Counting skips inner decode, still catches broken outer wire, wrong wire type errors lazily.
    let unvalidated = message(&[field_bytes(1, &[0xff]), field_bytes(1, &[])]);
    assert_eq!(
        demo::ClassInfo::decode(&unvalidated)
            .unwrap()
            .classes()
            .checked_len(),
        Ok(2)
    );
    let mut broken = field_bytes(1, &[]);
    broken.extend(varint(1 << 3 | 2));
    broken.push(5);
    assert_eq!(
        error(demo::ClassInfo::decode(&broken)),
        "CDemoClassInfo at byte 2: length-delimited field needs 5 bytes but only 0 are left"
    );
    let wrong_wire_bytes = field_varint(1, 3);
    let wrong_wire = demo::ClassInfo::decode(&wrong_wire_bytes).unwrap();
    assert_eq!(
        error(wrong_wire.classes().next().unwrap()),
        "CDemoClassInfo at byte 0: field 1 has wire type 0, expected 2"
    );
}

#[test]
fn file_info_nested_messages_players_and_errors() {
    let dota = message(&varints(&[
        (1, 9_048_931_878),
        (2, 21),
        (3, 2),
        (5, 11845),
        (11, 1_792_234_791),
    ]));
    let bytes = message(&[
        field_fixed32(1, 0x4441_6aab),
        field_varint(2, 23210),
        field_varint(3, 11605),
        field_bytes(4, &field_bytes(4, &dota)),
    ]);
    let info = demo::FileInfo::decode(&bytes).unwrap();
    assert_eq!(info.playback_ticks, Some(23210));
    let dota = info.game_info().unwrap().unwrap().dota().unwrap().unwrap();
    fields!(
        dota,
        match_id = 9_048_931_878,
        game_mode = 21,
        game_winner = 2,
        leagueid = 11845,
        end_time = 1_792_234_791
    );

    assert_eq!(
        demo::FileInfo::decode(&field_varint(2, 5))
            .unwrap()
            .game_info()
            .unwrap(),
        None
    );

    // Players in wire order
    let first = message(&[
        text(1, "npc_dota_hero_axe"),
        text(2, "Player"),
        field_varint(3, 0),
        field_varint(4, 76_561_198_000_000_001),
        field_varint(5, 2),
        field_bytes(100, &[0xff]),
    ]);
    let second = message(&[
        text(1, "npc_dota_hero_lina"),
        field_varint(3, 1),
        field_varint(5, 3),
    ]);
    let players_dota = message(&[
        field_bytes(4, &first),
        field_varint(5, 1),
        field_bytes(4, &second),
    ]);
    let bytes = field_bytes(4, &field_bytes(4, &players_dota));
    let info = unwrap_pat!(
        DemoMessage::decode(FrameKind::FileInfo, &bytes).unwrap(),
        DemoMessage::FileInfo(i) => i
    );
    let dota = info.game_info().unwrap().unwrap().dota().unwrap().unwrap();
    assert_eq!(dota.player_info().checked_len(), Ok(2));
    let mut players = dota.player_info();
    let p1 = players.next().unwrap().unwrap();
    fields!(
        p1,
        hero_name = "npc_dota_hero_axe",
        player_name = b"Player".as_slice(),
        is_fake_client = false,
        steamid = 76_561_198_000_000_001,
        game_team = 2
    );
    let p2 = players.next().unwrap().unwrap();
    fields!(
        p2,
        hero_name = "npc_dota_hero_lina",
        is_fake_client = true,
        game_team = 3
    );
    assert_eq!((p2.player_name, p2.steamid), (None, None));
    assert!(players.next().is_none());

    // Malformed nested player & malformed nested dota info
    let bad_players = field_bytes(
        4,
        &field_bytes(
            4,
            &message(&[
                field_bytes(4, &text(1, "npc_dota_hero_axe")),
                field_bytes(4, &[0x20]),
            ]),
        ),
    );
    let dota = demo::FileInfo::decode(&bad_players)
        .unwrap()
        .game_info()
        .unwrap()
        .unwrap()
        .dota()
        .unwrap()
        .unwrap();
    let mut it = dota.player_info();
    assert_eq!(
        it.next().unwrap().unwrap().hero_name,
        Some("npc_dota_hero_axe")
    );
    assert_eq!(
        error(it.next().unwrap()),
        "CGameInfo.CDotaGameInfo.CPlayerInfo at byte 0: varint field needs 1 bytes but only 0 are left"
    );
    assert!(it.next().is_none());

    let bad_nested = field_bytes(4, &field_bytes(4, &field_bytes(1, b"x")));
    let game = demo::FileInfo::decode(&bad_nested)
        .unwrap()
        .game_info()
        .unwrap()
        .unwrap();
    assert_eq!(
        error(game.dota()),
        "CGameInfo.CDotaGameInfo at byte 0: field 1 has wire type 2, expected 0"
    );
}

#[test]
fn string_table_snapshot_full_packet_and_send_tables_serializer() {
    let item = |k: &str, d: &[u8]| field_bytes(2, &message(&[text(1, k), field_bytes(2, d)]));
    let table = message(&[
        text(1, "instancebaseline"),
        item("1", &[9]),
        item("2", &[]),
        field_varint(4, 1),
    ]);
    let snap_bytes = field_bytes(1, &table);
    let snapshot = demo::StringTablesSnapshot::decode(&snap_bytes).unwrap();
    let table = snapshot.tables().next().unwrap().unwrap();
    fields!(table, table_name = "instancebaseline", table_flags = 1);
    let items: Vec<_> = table.items().map(Result::unwrap).collect();
    assert_eq!(items.len(), 2);
    assert_eq!(
        (items[0].str, items[0].data),
        (Some(b"1".as_slice()), Some(&[9u8][..]))
    );
    assert_eq!(table.items_clientside().checked_len(), Ok(0));

    let stream = net_stream(&[(net_messages::TICK, &field_varint(1, 7))]);
    let bytes = message(&[
        field_bytes(1, &[]),
        field_bytes(2, &field_bytes(3, &stream)),
    ]);
    let full = demo::FullPacket::decode(&bytes).unwrap();
    assert!(full.string_table().unwrap().is_some());
    let inner = full.packet().unwrap().unwrap();
    assert_eq!(inner.data, Some(&stream[..]));
    assert_eq!(
        inner.messages().next().unwrap().unwrap().kind,
        net_messages::TICK
    );

    // SendTables::serializer
    let ok_bytes = field_bytes(1, &[3, 7, 8, 9, 0xaa]);
    let ok = demo::SendTables::decode(&ok_bytes).unwrap();
    assert_eq!(ok.serializer().unwrap(), &[7, 8, 9]);
    let short_bytes = field_bytes(1, &[5, 1, 2]);
    let short = demo::SendTables::decode(&short_bytes).unwrap();
    assert_eq!(
        short.serializer().unwrap_err().to_string(),
        "CDemoSendTables at byte 1: serializer needs 5 bytes but only 2 are left"
    );
    let empty = demo::SendTables::decode(&[]).unwrap();
    assert_eq!(
        empty.serializer().unwrap_err().to_string(),
        "CDemoSendTables at byte 0: serializer length needs 1 bytes but only 0 are left"
    );
}

// --- dispatch ---

#[test]
fn dispatch_decodes_known_kinds_leaves_unknown_unread_and_errors_on_malformed() {
    macro_rules! check_demo {
        ($($kind:expr => $pat:pat),+ $(,)?) => {
            $(assert!(matches!(DemoMessage::decode($kind, &[]).unwrap(), $pat));)+
        };
    }
    assert!(matches!(
        DemoMessage::decode(FrameKind::FileHeader, &text(1, "PBDEMS2")).unwrap(),
        DemoMessage::FileHeader(h) if h.demo_file_stamp == Some("PBDEMS2")
    ));
    check_demo!(
        FrameKind::FileInfo => DemoMessage::FileInfo(_),
        FrameKind::SyncTick => DemoMessage::SyncTick(_),
        FrameKind::SendTables => DemoMessage::SendTables(_),
        FrameKind::ClassInfo => DemoMessage::ClassInfo(_),
        FrameKind::StringTables => DemoMessage::StringTables(_),
        FrameKind::Packet => DemoMessage::Packet(_),
        FrameKind::SignonPacket => DemoMessage::Packet(_),
        FrameKind::FullPacket => DemoMessage::FullPacket(_),
        FrameKind::SpawnGroups => DemoMessage::SpawnGroups(_),
        FrameKind::ConsoleCmd => DemoMessage::ConsoleCmd(_),
    );
    assert_eq!(
        DemoMessage::decode(FrameKind::Error, &[0xff]).unwrap(),
        DemoMessage::Other(FrameKind::Error)
    );
    assert_eq!(
        DemoMessage::decode(FrameKind::Unknown(99), &[]).unwrap(),
        DemoMessage::Other(FrameKind::Unknown(99))
    );

    macro_rules! check_net {
        ($($kind:expr => $pat:pat),+ $(,)?) => {
            $(assert!(matches!(Message::decode($kind, &[]).unwrap(), $pat));)+
        };
    }
    assert!(matches!(
        Message::decode(net_messages::TICK, &field_varint(1, 5)).unwrap(),
        Message::Tick(t) if t.tick == Some(5)
    ));
    check_net!(
        svc_messages::SERVER_INFO => Message::ServerInfo(_),
        svc_messages::CLASS_INFO => Message::ClassInfo(_),
        svc_messages::CREATE_STRING_TABLE => Message::CreateStringTable(_),
        svc_messages::UPDATE_STRING_TABLE => Message::UpdateStringTable(_),
        svc_messages::CLEAR_ALL_STRING_TABLES => Message::ClearAllStringTables(_),
        svc_messages::PACKET_ENTITIES => Message::PacketEntities(_),
        svc_messages::USER_MESSAGE => Message::UserMessage(_),
        base_game_events::SOURCE1_LEGACY_GAME_EVENT_LIST => Message::GameEventList(_),
        base_game_events::SOURCE1_LEGACY_GAME_EVENT => Message::GameEvent(_),
        dota_user_messages::COMBAT_HERO_POSITIONS => Message::CombatHeroPositions(_),
    );
    assert_eq!(
        Message::decode(u32::MAX, &[0xff, 0xff]).unwrap(),
        Message::Other(u32::MAX)
    );

    assert_eq!(
        error(Message::decode(net_messages::TICK, &[0x08])),
        "CNETMsg_Tick at byte 0: varint field needs 1 bytes but only 0 are left"
    );
    assert_eq!(
        error(DemoMessage::decode(FrameKind::FileHeader, &[0x0a, 0x05])),
        "CDemoFileHeader at byte 0: length-delimited field needs 5 bytes but only 0 are left"
    );
}

#[test]
fn the_frame_and_net_message_decoders_read_a_whole_synthetic_demo() {
    let tick = field_varint(1, 231);
    let created = message(&[text(1, "instancebaseline"), field_varint(2, 163)]);
    let packet = packet_payload(&[
        (net_messages::TICK, &tick),
        (svc_messages::CREATE_STRING_TABLE, &created),
        (999_999, &[1, 2, 3]),
    ]);
    let file = demo(&[
        frame(
            demo_commands::FILE_HEADER as u32,
            NO_TICK,
            &text(1, "PBDEMS2"),
        ),
        frame(demo_commands::SIGNON_PACKET as u32, 0, &packet),
    ]);
    let parsed = Demo::parse(&file).unwrap();
    let frames: Vec<_> = parsed.frames().map(Result::unwrap).collect();
    assert!(matches!(
        frames[0].decode().unwrap(),
        DemoMessage::FileHeader(_)
    ));
    let body = unwrap_pat!(frames[1].decode().unwrap(), DemoMessage::Packet(b) => b);
    let messages: Vec<_> = body.messages().map(Result::unwrap).collect();
    let decoded: Vec<_> = messages.iter().map(|m| m.decode().unwrap()).collect();
    assert!(matches!(decoded[0], Message::Tick(t) if t.tick == Some(231)));
    assert!(
        matches!(decoded[1], Message::CreateStringTable(t) if t.name == Some("instancebaseline") && t.num_entries == Some(163))
    );
    assert_eq!(decoded[2], Message::Other(999_999));
}

#[test]
fn debug_output_leaves_out_raw_bytes_and_decoders_know_protobuf_names() {
    let tick_bytes = field_varint(1, 5);
    let tick = net::Tick::decode(&tick_bytes).unwrap();
    let formatted = format!("{tick:?}");
    assert!(
        formatted.starts_with("Tick { tick: Some(5), "),
        "{formatted}"
    );
    assert!(formatted.ends_with(", .. }"), "{formatted}");
    assert!(!formatted.contains("raw"), "{formatted}");

    assert_eq!(
        <net::PacketEntities as Decode>::NAME,
        "CSVCMsg_PacketEntities"
    );
    assert_eq!(
        <demo::SnapshotTable as Decode>::NAME,
        "CDemoStringTables.table_t"
    );
}

#[test]
fn stop_recovery_and_file_info_picks_bans_decode() {
    assert!(matches!(
        DemoMessage::decode(FrameKind::Stop, &[]).unwrap(),
        DemoMessage::Stop(_)
    ));

    let init_sg = message(&[field_varint(1, 7), field_varint(2, 1)]);
    let rec_bytes = message(&[field_bytes(1, &init_sg), field_bytes(2, b"sg")]);
    let rec = unwrap_pat!(
        DemoMessage::decode(FrameKind::Recovery, &rec_bytes).unwrap(),
        DemoMessage::Recovery(r) => r
    );
    assert_eq!(rec.spawn_group_message, Some(&b"sg"[..]));
    let sg = rec.initial_spawn_group().unwrap().unwrap();
    fields!(sg, spawngrouphandle = 7, was_created = true);

    let pick = message(&varints(&[(1, 1), (2, 2), (3, 14)]));
    let dota_info = message(&[
        field_varint(1, 9105766118),
        field_bytes(6, &pick),
        field_varint(7, 1001),
        field_varint(8, 1002),
        text(9, "RAD"),
        text(10, "DIR"),
    ]);
    let info_bytes = field_bytes(4, &field_bytes(4, &dota_info));
    let info = unwrap_pat!(
        DemoMessage::decode(FrameKind::FileInfo, &info_bytes).unwrap(),
        DemoMessage::FileInfo(i) => i
    );
    let dota = info.game_info().unwrap().unwrap().dota().unwrap().unwrap();
    fields!(
        dota,
        radiant_team_id = 1001,
        dire_team_id = 1002,
        radiant_team_tag = b"RAD".as_slice(),
        dire_team_tag = b"DIR".as_slice()
    );
    let pb: Vec<_> = dota.picks_bans().collect::<Result<_, _>>().unwrap();
    assert_eq!(pb.len(), 1);
    fields!(pb[0], is_pick = true, team = 2, hero_id = 14);
}

#[test]
fn newly_decoded_net_svc_um_te_and_dota_messages_decode() {
    let cvar = message(&[text(1, "sv_cheats"), text(2, "0")]);
    let scv_bytes = field_bytes(1, &field_bytes(1, &cvar));
    let scv = unwrap_pat!(
        Message::decode(net_messages::SET_CON_VAR, &scv_bytes).unwrap(),
        Message::SetConVar(m) => m
    );
    let cv = scv
        .convars()
        .unwrap()
        .unwrap()
        .cvars()
        .next()
        .unwrap()
        .unwrap();
    fields!(cv, name = "sv_cheats", value = "0");

    let ss_bytes = message(&[field_varint(1, 6), text(5, "dota")]);
    let ss = unwrap_pat!(
        Message::decode(net_messages::SIGNON_STATE, &ss_bytes).unwrap(),
        Message::SignonState(m) => m
    );
    fields!(ss, signon_state = net::SignonState::FULL, map_name = "dota");

    let hs_bytes = message(&[text(1, "master"), field_varint(2, 42)]);
    let hs = unwrap_pat!(
        Message::decode(svc_messages::HLTV_STATUS, &hs_bytes).unwrap(),
        Message::HltvStatus(m) => m
    );
    fields!(hs, master = "master", clients = 42);

    let sa_bytes = message(&[text(1, "announcer_killing_spree"), field_varint(2, 0)]);
    let sa = unwrap_pat!(
        Message::decode(base_user_messages::SEND_AUDIO, &sa_bytes).unwrap(),
        Message::SendAudio(m) => m
    );
    fields!(sa, soundname = "announcer_killing_spree", stop = false);

    let effect_data = message(&[
        field_fixed32(5, 12345),
        field_varint(18, 2),
        field_f32(7, 1.5),
    ]);
    let ed_bytes = field_bytes(1, &effect_data);
    let ed = unwrap_pat!(
        Message::decode(te_messages::EFFECT_DISPATCH, &ed_bytes).unwrap(),
        Message::EffectDispatch(m) => m
    );
    let edata = ed.effectdata().unwrap().unwrap();
    fields!(edata, entity = 12345, effectname = 2, scale = 1.5);

    let gesture = message(&[field_varint(1, 1500), field_f32(5, 1.0)]);
    let ue_bytes = message(&[
        field_varint(1, 2),
        field_varint(2, 512),
        field_bytes(5, &gesture),
    ]);
    let unit_ev = unwrap_pat!(
        Message::decode(dota_user_messages::UNIT_EVENT, &ue_bytes).unwrap(),
        Message::UnitEvent(m) => m
    );
    fields!(
        unit_ev,
        msg_type = DotaUnitEventType::ADD_GESTURE,
        entity_index = 512
    );
    assert_eq!(unit_ev.add_gesture().unwrap().unwrap().activity, Some(1500));

    assert!(matches!(
        Message::decode(dota_user_messages::GAMERULES_STATE_CHANGED, &field_varint(1, 5)).unwrap(),
        Message::GamerulesStateChanged(m) if m.state == Some(5)
    ));
    let steal = message(&varints(&[(1, 3), (2, 5023), (3, 4)]));
    assert!(matches!(
        Message::decode(dota_user_messages::ABILITY_STEAL, &steal).unwrap(),
        Message::AbilitySteal(m) if m.player_id == Some(3) && m.ability_id == Some(5023) && m.ability_level == Some(4)
    ));
    let cl = message(&varints(&[(1, 0), (13, 250)]));
    assert!(matches!(
        Message::decode(dota_user_messages::COMBAT_LOG_DATA_HLTV, &cl).unwrap(),
        Message::CombatLogEntry(e) if e.value == Some(250)
    ));

    let pm_bytes = message(&[
        field_varint(1, 11),
        field_varint(2, 77),
        field_bytes(14, &field_varint(1, 1)),
        field_bytes(15, &message(&[field_varint(1, 1), field_f32(2, 0.25)])),
        field_bytes(19, &message(&[text(1, "hello"), field_varint(2, 0)])),
    ]);
    let pm = unwrap_pat!(
        Message::decode(base_user_messages::PARTICLE_MANAGER, &pm_bytes).unwrap(),
        Message::ParticleManager(m) => m
    );
    assert_eq!(
        pm.update_particle_should_draw()
            .unwrap()
            .unwrap()
            .should_draw,
        Some(true)
    );
    assert_eq!(
        pm.update_particle_set_frozen()
            .unwrap()
            .unwrap()
            .transition_duration,
        Some(0.25)
    );
    assert_eq!(pm.set_particle_text().unwrap().unwrap().text, Some("hello"));
}

#[test]
fn remaining_demo_net_svc_te_user_particle_and_dota_messages_decode() {
    assert!(matches!(
        DemoMessage::decode(FrameKind::ConsoleCmd, &text(1, "dota_toggle_autoattack")).unwrap(),
        DemoMessage::ConsoleCmd(m) if m.cmdstring == Some(b"dota_toggle_autoattack".as_slice())
    ));
    assert!(matches!(
        DemoMessage::decode(
            FrameKind::CustomData,
            &message(&[field_varint(1, 3), field_bytes(2, b"payload")]),
        )
        .unwrap(),
        DemoMessage::CustomData(m) if m.callback_index == Some(3) && m.data == Some(&b"payload"[..])
    ));
    let cb_bytes = message(&[text(1, "cb0"), text(1, "cb1")]);
    let cbs = unwrap_pat!(
        DemoMessage::decode(FrameKind::CustomDataCallbacks, &cb_bytes).unwrap(),
        DemoMessage::CustomDataCallbacks(m) => m
    );
    assert_eq!(
        cbs.save_id().collect::<Result<Vec<_>, _>>().unwrap(),
        ["cb0", "cb1"]
    );
    assert!(matches!(
        DemoMessage::decode(
            FrameKind::UserCmd,
            &message(&[field_varint(1, 99), field_bytes(2, b"u")]),
        )
        .unwrap(),
        DemoMessage::UserCmd(m) if m.cmd_number == Some(99) && m.data == Some(&b"u"[..])
    ));
    assert!(matches!(
        DemoMessage::decode(FrameKind::AnimationData, &message(&varints(&[(1, 3), (2, 10), (3, 20)])))
            .unwrap(),
        DemoMessage::AnimationData(m)
            if m.entity_id == Some(-2) && m.start_tick == Some(10) && m.end_tick == Some(20)
    ));

    // PackedSint32 (PacketEntities.cmd_recv_status) and PackedFloats (DebugOverlay.dimensions)
    let pe_bytes = message(&[field_bytes(22, &[0, 1, 2]), field_varint(22, 3)]);
    let pe = unwrap_pat!(
        Message::decode(svc_messages::PACKET_ENTITIES, &pe_bytes).unwrap(),
        Message::PacketEntities(m) => m
    );
    assert_eq!(
        pe.cmd_recv_status().collect::<Result<Vec<_>, _>>().unwrap(),
        [0, -1, 1, -2]
    );
    let mut packed_f32 = 1.5f32.to_le_bytes().to_vec();
    packed_f32.extend_from_slice(&(-2.25f32).to_le_bytes());
    let dbg_bytes = message(&[
        field_varint(1, 7),
        field_bytes(4, &packed_f32),
        field_f32(4, 3.0),
    ]);
    let dbg = unwrap_pat!(
        Message::decode(net_messages::DEBUG_OVERLAY, &dbg_bytes).unwrap(),
        Message::DebugOverlay(m) => m
    );
    assert_eq!(
        dbg.dimensions().collect::<Result<Vec<_>, _>>().unwrap(),
        [1.5, -2.25, 3.0]
    );

    // SVC / GE / TE / EM / UM
    assert!(matches!(
        Message::decode(svc_messages::PRINT, &text(1, "hi")).unwrap(),
        Message::Print(m) if m.text == Some("hi")
    ));
    assert!(matches!(
        Message::decode(
            base_game_events::CLEAR_DECALS_FOR_ENTITY_EVENT,
            &message(&varints(&[(1, 5), (2, 99)])),
        )
        .unwrap(),
        Message::ClearDecalsForEntity(m) if m.flagstoclear == Some(5) && m.entityhandle == Some(99)
    ));
    assert!(matches!(
        Message::decode(te_messages::SMOKE, &field_f32(2, 2.5)).unwrap(),
        Message::TeSmoke(m) if m.scale == Some(2.5)
    ));
    assert!(matches!(
        Message::decode(base_entity_messages::SCREEN_OVERLAY, &field_varint(1, 1)).unwrap(),
        Message::ScreenOverlay(m) if m.start_effect == Some(true)
    ));
    assert!(matches!(
        Message::decode(base_user_messages::HUD_TEXT, &text(1, "banner")).unwrap(),
        Message::HudText(m) if m.message == Some("banner")
    ));

    // ParticleManager tint/desat (25) and named value context (29)
    let float_ctx = message(&[field_varint(1, 0x1234), field_f32(2, 4.5)]);
    let pm_bytes = message(&[
        field_varint(1, 26),
        field_varint(2, 55),
        field_bytes(
            25,
            &message(&[field_fixed32(1, 0xff00_ff00), field_f32(2, 0.5)]),
        ),
        field_bytes(29, &field_bytes(1, &float_ctx)),
    ]);
    let pm = unwrap_pat!(
        Message::decode(dota_user_messages::PARTICLE_MANAGER, &pm_bytes).unwrap(),
        Message::ParticleManager(m) => m
    );
    let tint = pm.set_scene_object_tint_and_desat().unwrap().unwrap();
    fields!(tint, tint = 0xff00_ff00, desat = 0.5);
    let fvals: Vec<_> = pm
        .set_named_value_context()
        .unwrap()
        .unwrap()
        .float_values()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(fvals.len(), 1);
    fields!(fvals[0], value_name_hash = 0x1234, value = 4.5);

    // Dota user messages: WorldLine, RollDiceResult, ESArcanaCombo, InnatePing, TidehunterArcana
    let wl = message(&[
        field_varint(1, 4),
        field_bytes(2, &message(&varints(&[(1, 100), (2, 200)]))),
    ]);
    let world_line = unwrap_pat!(
        Message::decode(dota_user_messages::WORLD_LINE, &wl).unwrap(),
        Message::WorldLine(m) => m
    );
    assert_eq!(world_line.player_id, Some(4));
    assert_eq!(world_line.worldline().unwrap().unwrap().x, Some(100));

    assert!(matches!(
        Message::decode(
            dota_user_messages::ROLL_DICE_RESULT,
            &message(&varints(&[(1, 2), (3, 1), (4, 100), (5, 73)])),
        )
        .unwrap(),
        Message::RollDiceResult(m) if m.player_id == Some(2) && m.result == Some(73)
    ));
    assert!(matches!(
        Message::decode(
            dota_user_messages::ES_ARCANA_COMBO,
            &message(&varints(&[(1, 10), (2, 5), (3, 2)])),
        )
        .unwrap(),
        Message::EsArcanaCombo(m) if m.combo_count == Some(5) && m.arcana_level == Some(2)
    ));
    assert!(matches!(
        Message::decode(
            dota_user_messages::INNATE_PING,
            &message(&varints(&[(1, 3), (2, 1234), (3, 1)])),
        )
        .unwrap(),
        Message::InnatePing(m) if m.player_id == Some(3) && m.entity_id == Some(1234) && m.all_chat == Some(true)
    ));
    assert!(matches!(
        Message::decode(dota_user_messages::TIDEHUNTER_ARCANA_PROGRESS_RAVAGES, &[]).unwrap(),
        Message::TidehunterArcanaProgressRavages(_)
    ));
}

#[test]
fn match_metadata_match_details_and_econ_item_decode() {
    let neutral = message(&varints(&[(1, 355), (2, 901), (3, 2)]));
    let player_meta = message(&[
        field_varint(3, 0),
        field_f32(23, 5200.0),
        field_varint(63, 2),
        field_bytes(64, &neutral),
    ]);
    let team_meta = message(&[
        field_varint(1, 2),
        field_bytes(2, &player_meta),
        field_f32(5, 15000.0),
    ]);
    let meta_file = message(&[
        field_varint(1, 2),
        field_varint(2, 9_105_766_118),
        field_bytes(3, &field_bytes(1, &team_meta)),
    ]);
    let decoded_meta = unwrap_pat!(
        Message::decode(dota_user_messages::MATCH_METADATA, &meta_file).unwrap(),
        Message::MatchMetadata(m) => m
    );
    fields!(decoded_meta, version = 2, match_id = 9_105_766_118);
    let teams: Vec<_> = decoded_meta
        .metadata()
        .unwrap()
        .unwrap()
        .teams()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(teams.len(), 1);
    assert_eq!(
        teams[0]
            .graph_net_worth()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        [15000.0]
    );
    let players: Vec<_> = teams[0].players().collect::<Result<_, _>>().unwrap();
    assert_eq!(players[0].wisdom_shrines_taken, Some(2));
    let neutrals: Vec<_> = players[0]
        .neutral_items()
        .collect::<Result<_, _>>()
        .unwrap();
    fields!(
        neutrals[0],
        trinket_id = 355,
        enchantment_id = 901,
        tier = 2
    );

    let details_player = message(&[
        field_varint(1, 123_456),
        field_varint(3, 42),
        text(29, "player0"),
        field_varint(85, 37),
    ]);
    let details_bytes = message(&[
        field_varint(3, 2400),
        field_bytes(5, &details_player),
        field_varint(6, 9_105_766_118),
    ]);
    let details = unwrap_pat!(
        Message::decode(dota_user_messages::MATCH_DETAILS, &details_bytes).unwrap(),
        Message::MatchDetails(m) => m
    );
    fields!(details, duration = 2400, match_id = 9_105_766_118);
    let dplayers: Vec<_> = details.players().collect::<Result<_, _>>().unwrap();
    fields!(
        dplayers[0],
        account_id = 123_456,
        hero_id = 42,
        player_name = b"player0".as_slice(),
        disable_duration = 37
    );

    let econ_bytes = message(&[
        field_varint(1, 999),
        field_varint(4, 12345),
        field_bytes(12, &message(&varints(&[(1, 211), (2, 7)]))),
    ]);
    let econ = EconItem::decode(&econ_bytes).unwrap();
    fields!(econ, id = 999, def_index = 12345);
    let attrs: Vec<_> = econ.attribute().collect::<Result<_, _>>().unwrap();
    fields!(attrs[0], def_index = 211, value = 7);
}

#[test]
fn spawn_groups_recovery_non_transmitted_and_vbkv_decode() {
    let sg_load = message(&[text(1, "maps/dota.vpk"), field_varint(4, 9)]);
    let sg_tick = message(&varints(&[(1, 9), (2, 120)]));
    let stream1 = net_stream(&[(net_messages::SPAWN_GROUP_LOAD, &sg_load)]);
    let stream2 = net_stream(&[(net_messages::SPAWN_GROUP_SET_CREATION_TICK, &sg_tick)]);
    let sg_frame = message(&[field_bytes(3, &stream1), field_bytes(3, &stream2)]);
    let groups = unwrap_pat!(
        DemoMessage::decode_with_limits(FrameKind::SpawnGroups, &sg_frame, Limits::DEFAULT)
            .unwrap(),
        DemoMessage::SpawnGroups(g) => g
    );
    let raw_msgs: Vec<_> = groups.messages().collect::<Result<_, _>>().unwrap();
    let decoded: Vec<_> = raw_msgs.iter().map(|m| m.decode().unwrap()).collect();
    assert!(matches!(decoded[0], Message::SpawnGroupLoad(m) if m.spawngrouphandle == Some(9)));
    assert!(
        matches!(decoded[1], Message::SpawnGroupSetCreationTick(m) if m.tickcount == Some(120))
    );

    let rec_frame = field_bytes(2, &stream1);
    let rec = unwrap_pat!(
        DemoMessage::decode_with_limits(FrameKind::Recovery, &rec_frame, Limits::DEFAULT).unwrap(),
        DemoMessage::Recovery(r) => r
    );
    let rec_raw: Vec<_> = rec.messages().collect::<Result<_, _>>().unwrap();
    assert!(matches!(
        rec_raw[0].decode().unwrap(),
        Message::SpawnGroupLoad(m) if m.worldname == Some("maps/dota.vpk")
    ));

    // NonTransmittedEntities::headers(): (delta=5 -> 5, present=true), (delta=2 -> 8, present=false).
    let bits_val: u16 = 0b00_0101 | (1 << 6) | (0b00_0010 << 7);
    let nt_bytes = message(&[field_varint(1, 2), field_bytes(2, &bits_val.to_le_bytes())]);
    let nt = NonTransmittedEntities::decode(&nt_bytes).unwrap();
    assert_eq!(
        nt.headers().collect::<Result<Vec<_>, _>>().unwrap(),
        [
            NonTransmittedEntity {
                entity_index: 5,
                present: true,
            },
            NonTransmittedEntity {
                entity_index: 8,
                present: false,
            },
        ]
    );
    let neg_bytes = field_varint(1, (-1i32) as u64);
    let neg_nt = NonTransmittedEntities::decode(&neg_bytes).unwrap();
    let mut neg_iter = neg_nt.headers();
    assert!(matches!(
        neg_iter.next().unwrap().unwrap_err(),
        Fault::NegativeCount { value: -1, .. }
    ));
    assert!(neg_iter.next().is_none());

    // VBKV on GameSessionConfiguration::key_values()
    let mut vbkv = Vec::new();
    vbkv.extend_from_slice(b"VBKV");
    vbkv.extend_from_slice(&0x1234_5678u32.to_le_bytes());
    vbkv.push(0x00);
    vbkv.extend_from_slice(b"options\0");
    vbkv.push(0x01);
    vbkv.extend_from_slice(b"levelname\0dota\0");
    vbkv.push(0x02);
    vbkv.extend_from_slice(b"mode\0");
    vbkv.extend_from_slice(&22i32.to_le_bytes());
    vbkv.push(0x07);
    vbkv.extend_from_slice(b"lobby\0");
    vbkv.extend_from_slice(&9_876_543_210u64.to_le_bytes());
    vbkv.extend_from_slice(&[0x0b, 0x0b]);

    let cfg_bytes = field_bytes(14, &vbkv);
    let cfg = GameSessionConfiguration::decode(&cfg_bytes).unwrap();
    let reader = cfg.key_values().unwrap().unwrap();
    assert_eq!(reader.crc32(), 0x1234_5678);
    assert_eq!(
        reader.collect::<Result<Vec<_>, _>>().unwrap(),
        [
            KeyValueEvent::BeginSection { name: "options" },
            KeyValueEvent::String {
                name: "levelname",
                value: "dota",
            },
            KeyValueEvent::I32 {
                name: "mode",
                value: 22,
            },
            KeyValueEvent::U64 {
                name: "lobby",
                value: 9_876_543_210,
            },
            KeyValueEvent::EndSection,
        ]
    );

    assert!(matches!(
        VbkvReader::new(b"NOPE1234"),
        Err(VbkvError::BadMagic { .. })
    ));
    let mut trailing = vbkv;
    trailing.push(0x99);
    let mut bad_iter = VbkvReader::new(&trailing).unwrap();
    let last = bad_iter.by_ref().find(Result::is_err).unwrap();
    assert!(matches!(
        last,
        Err(VbkvError::TrailingBytes { remaining: 1, .. })
    ));
    assert!(bad_iter.next().is_none());
}

#[test]
fn d3_non_utf8_snapshot_keys_and_user_strings_decode_without_invalid_utf8() {
    let bad_utf8: &[u8] = b"trunc\xe4\xb8";

    // SnapshotItem::str (CDemoStringTables.items_t.str)
    let snap_item = field_bytes(1, bad_utf8);
    assert!(
        demo::SnapshotItem::decode(&snap_item).is_ok(),
        "SnapshotItem::str must allow raw non-UTF-8 string table keys"
    );

    // DotaPlayerInfo::player_name (CDemoFileInfo)
    let dpi = field_bytes(2, bad_utf8);
    assert!(
        demo::DotaPlayerInfo::decode(&dpi).is_ok(),
        "DotaPlayerInfo::player_name must allow Q_strncpy-truncated bytes"
    );

    // PlayerInfo::name (userinfo string table)
    let pi = field_bytes(1, bad_utf8);
    assert!(
        net::PlayerInfo::decode(&pi).is_ok(),
        "PlayerInfo::name must allow Q_strncpy-truncated bytes"
    );

    // ChatMessage::message_text
    let chat = field_bytes(3, bad_utf8);
    assert!(
        Message::decode(dota_user_messages::CHAT_MESSAGE, &chat).is_ok(),
        "ChatMessage::message_text must allow Q_strncpy-truncated bytes"
    );

    // ConsoleCmd::cmdstring & StringCmd::command
    assert!(DemoMessage::decode(FrameKind::ConsoleCmd, &field_bytes(1, bad_utf8)).is_ok());
    assert!(Message::decode(net_messages::STRING_CMD, &field_bytes(1, bad_utf8)).is_ok());

    // MatchDetailsPlayer::player_name
    let mdp = field_bytes(29, bad_utf8);
    assert!(dotadem::message::match_data::MatchDetailsPlayer::decode(&mdp).is_ok());
}

#[test]
fn d4_repeated_numeric_fields_accept_packed_and_mixed_encoding() {
    let packed_varints = |field: u32, vals: &[u64]| -> Vec<u8> {
        let mut inner = Vec::new();
        for &v in vals {
            inner.extend(varint(v));
        }
        field_bytes(field, &inner)
    };
    let packed_floats = |field: u32, vals: &[f32]| -> Vec<u8> {
        let mut inner = Vec::new();
        for &v in vals {
            inner.extend(v.to_le_bytes());
        }
        field_bytes(field, &inner)
    };

    // 1. SerializerEntry::fields_index (net.rs:352)
    let se_bytes = message(&[packed_varints(3, &[1, 2]), field_varint(3, 3)]);
    let se = net::SerializerEntry::decode(&se_bytes).unwrap();
    assert_eq!(
        se.fields_index().collect::<Result<Vec<_>, _>>().unwrap(),
        vec![1, 2, 3]
    );

    // 2. CombatLogEntry::assist_players (dota.rs:130)
    let cl_bytes = packed_varints(40, &[0, 4, 7]);
    let cl = dotadem::message::dota::CombatLogEntry::decode(&cl_bytes).unwrap();
    assert_eq!(
        cl.assist_players().collect::<Result<Vec<_>, _>>().unwrap(),
        vec![0, 4, 7]
    );

    // 3 & 4. MutedPlayers::{text_muted_player_ids, voice_muted_player_ids} (dota.rs:603-604)
    let mp_bytes = message(&[packed_varints(1, &[1, 2]), packed_varints(2, &[3, 4])]);
    let mp = dotadem::message::dota::MutedPlayers::decode(&mp_bytes).unwrap();
    assert_eq!(
        mp.text_muted_player_ids()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        vec![1, 2]
    );
    assert_eq!(
        mp.voice_muted_player_ids()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        vec![3, 4]
    );

    // 5 & 6. ModifierEntry::{custom_int_values, custom_float_values} (modifiers.rs:53-54)
    let mod_bytes = message(&[
        packed_varints(43, &[10, 20]),
        packed_floats(44, &[1.25, 2.5]),
    ]);
    let me = dotadem::ModifierEntry::decode(&mod_bytes).unwrap();
    assert_eq!(
        me.custom_int_values()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        vec![10, 20]
    );
    assert_eq!(
        me.custom_float_values()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        vec![1.25, 2.5]
    );

    // 7. CsGameInfo::round_start_ticks (demo.rs:61)
    let cs_bytes = packed_varints(1, &[100, 200]);
    let cs = demo::CsGameInfo::decode(&cs_bytes).unwrap();
    assert_eq!(
        cs.round_start_ticks()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        vec![100, 200]
    );

    // 8 & 9. VoiceMask::{gamerules_masks, ban_masks} (user.rs:127-128)
    let vm_bytes = message(&[packed_varints(1, &[5, 6]), packed_varints(2, &[7, 8])]);
    let vm = dotadem::message::user::VoiceMask::decode(&vm_bytes).unwrap();
    assert_eq!(
        vm.gamerules_masks().collect::<Result<Vec<_>, _>>().unwrap(),
        vec![5, 6]
    );
    assert_eq!(
        vm.ban_masks().collect::<Result<Vec<_>, _>>().unwrap(),
        vec![7, 8]
    );

    // 10 & 11. UtilActionResponse::{crc_part, crc_part2} (user.rs:293-294)
    let ua_bytes = message(&[packed_varints(5, &[11, 12]), packed_varints(6, &[13, 14])]);
    let ua = dotadem::message::user::UtilActionResponse::decode(&ua_bytes).unwrap();
    assert_eq!(
        ua.crc_part().collect::<Result<Vec<_>, _>>().unwrap(),
        vec![11, 12]
    );
    assert_eq!(
        ua.crc_part2().collect::<Result<Vec<_>, _>>().unwrap(),
        vec![13, 14]
    );
}

#[test]
fn r2_p2_9_monster_hunter_material_quantity_declares_and_decodes_material_counts() {
    use dotadem::message::dota::MonsterHunterMaterialQuantity;
    assert!(
        MonsterHunterMaterialQuantity::DEFINITION
            .fields
            .iter()
            .any(|f| f.name == "material_counts" && f.number == 1),
        "CMsgMonsterHunterMaterialQuantity must declare and decode material_counts (field 1)"
    );

    let entry1 = message(&[field_varint(1, 101), field_i32(2, 5)]);
    let entry2 = message(&[field_varint(1, 202), field_i32(2, -3)]);
    let entry_defaults = message(&[field_varint(1, 303)]);
    let raw = message(&[
        field_bytes(1, &entry1),
        field_bytes(1, &entry2),
        field_bytes(1, &entry_defaults),
    ]);
    let qty = MonsterHunterMaterialQuantity::decode(&raw).unwrap();
    let decoded: Vec<(u32, i32)> = qty
        .material_counts()
        .map(|res| res.map(|e| (e.key, e.value)))
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(decoded, vec![(101, 5), (202, -3), (303, 0)]);

    // Wire-type error inside map entry propagates cleanly.
    let bad = field_bytes(1, &field_fixed32(1, 9));
    let qty_bad = MonsterHunterMaterialQuantity::decode(&bad).unwrap();
    assert!(qty_bad.material_counts().next().unwrap().is_err());
}

#[test]
fn r2_p2_11_vbkv_decodes_wstring_and_compiled_int_tags() {
    let mut vbkv = Vec::new();
    vbkv.extend_from_slice(b"VBKV");
    vbkv.extend_from_slice(&0u32.to_le_bytes());
    // 0x05 TYPE_WSTRING: i16 char count = 2, UTF-16LE "Hi"
    vbkv.push(0x05);
    vbkv.extend_from_slice(b"wide\0");
    vbkv.extend_from_slice(&2i16.to_le_bytes());
    let hi_utf16 = [b'H', 0, b'i', 0];
    vbkv.extend_from_slice(&hi_utf16);
    // 0x08 TYPE_COMPILED_INT_BYTE: Valve KeyValues::ReadAsBinaryPooledFormat reads signed char
    // (`buffer.GetChar()`), so bytes 0x80..=0xFF decode as -128..=-1 and 0x7F as 127.
    vbkv.push(0x08);
    vbkv.extend_from_slice(b"neg\0");
    vbkv.push((-5i8) as u8);
    vbkv.push(0x08);
    vbkv.extend_from_slice(b"min_i8\0");
    vbkv.push(0x80);
    vbkv.push(0x08);
    vbkv.extend_from_slice(b"neg_one\0");
    vbkv.push(0xFF);
    vbkv.push(0x08);
    vbkv.extend_from_slice(b"max_i8\0");
    vbkv.push(0x7F);
    // 0x09 TYPE_COMPILED_INT_0: implicit 0
    vbkv.push(0x09);
    vbkv.extend_from_slice(b"zero\0");
    // 0x0a TYPE_COMPILED_INT_1: implicit 1
    vbkv.push(0x0a);
    vbkv.extend_from_slice(b"one\0");
    // 0x0b TYPE_NUMTYPES (end)
    vbkv.push(0x0b);

    let events = VbkvReader::new(&vbkv)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        events,
        vec![
            KeyValueEvent::WString {
                name: "wide",
                value: &hi_utf16,
            },
            KeyValueEvent::I32 {
                name: "neg",
                value: -5,
            },
            KeyValueEvent::I32 {
                name: "min_i8",
                value: -128,
            },
            KeyValueEvent::I32 {
                name: "neg_one",
                value: -1,
            },
            KeyValueEvent::I32 {
                name: "max_i8",
                value: 127,
            },
            KeyValueEvent::I32 {
                name: "zero",
                value: 0,
            },
            KeyValueEvent::I32 {
                name: "one",
                value: 1,
            },
        ]
    );

    // Negative WString length returns InvalidLength.
    let mut neg_len = Vec::new();
    neg_len.extend_from_slice(b"VBKV\0\0\0\0");
    neg_len.push(0x05);
    neg_len.extend_from_slice(b"bad\0");
    neg_len.extend_from_slice(&(-1i16).to_le_bytes());
    let err = VbkvReader::new(&neg_len)
        .unwrap()
        .next()
        .unwrap()
        .unwrap_err();
    assert!(matches!(err, VbkvError::InvalidLength { length: -1, .. }));

    // Truncated WString returns Truncated.
    let mut trunc = Vec::new();
    trunc.extend_from_slice(b"VBKV\0\0\0\0");
    trunc.push(0x05);
    trunc.extend_from_slice(b"short\0");
    trunc.extend_from_slice(&4i16.to_le_bytes());
    trunc.extend_from_slice(&[b'A', 0]);
    let err = VbkvReader::new(&trunc)
        .unwrap()
        .next()
        .unwrap()
        .unwrap_err();
    assert!(matches!(
        err,
        VbkvError::Truncated {
            what: "wstring value",
            ..
        }
    ));
}

#[test]
fn r2_p2_11_repeated_singular_submessages_merge_fields() {
    use dotadem::ModifierEntry;
    use dotadem::message::particles::ParticleManager;

    // 1. Eager `msg` singular submessage split across two wire occurrences (ModifierEntry.v_start = 16).
    let raw_mod = message(&[
        field_bytes(16, &message(&[field_f32(1, 1.0), field_f32(2, 2.0)])),
        field_bytes(16, &message(&[field_f32(2, 20.0), field_f32(3, 3.0)])),
    ]);
    let entry = ModifierEntry::decode(&raw_mod).unwrap();
    let v = entry.v_start().unwrap().unwrap();
    assert_eq!(
        (v.x, v.y, v.z),
        (Some(1.0), Some(20.0), Some(3.0)),
        "repeated singular msg submessage must merge fields instead of discarding earlier occurrence"
    );

    // 2. Lazy `lazy` singular submessage split across two wire occurrences (ParticleManager.create_particle = 4).
    let raw_pm = message(&[
        field_bytes(4, &message(&[field_varint(2, 7), field_varint(3, 100)])),
        field_bytes(4, &message(&[field_varint(3, 200), field_varint(5, 1)])),
    ]);
    let pm = ParticleManager::decode(&raw_pm).unwrap();
    let cp = pm.create_particle().unwrap().unwrap();
    assert_eq!(
        (cp.attach_type, cp.entity_handle, cp.apply_voice_ban_rules),
        (Some(7), Some(200), Some(true)),
        "repeated singular lazy submessage must merge fields instead of discarding earlier occurrence"
    );
}

#[test]
fn r2_audit_merged_singular_submessages_preserve_repeated_and_nested_submessages() {
    use dotadem::message::dota::{
        MonsterHunterInvestigation, MonsterHunterInvestigationGameStateData, SendStatPopup,
    };
    use dotadem::message::match_data::EconItem;
    use dotadem::message::particles::ParticleManager;
    use dotadem::message::te::EffectDispatch;

    // 1. Merged singular `msg` whose inner message has `msgs` (MonsterHunterInvestigation.match_rewards):
    //    both occurrences' map entries must be yielded in wire order, including when occurrence 1 is empty.
    let e1 = message(&[field_varint(1, 101), field_i32(2, 5)]);
    let e2 = message(&[field_varint(1, 202), field_i32(2, -3)]);
    let raw_inv = message(&[
        field_bytes(3, &[]),
        field_bytes(3, &field_bytes(1, &e1)),
        field_bytes(3, &field_bytes(1, &e2)),
    ]);
    let inv = MonsterHunterInvestigation::decode(&raw_inv).unwrap();
    let mr = inv.match_rewards().unwrap().unwrap();
    assert_eq!(mr.material_counts().checked_len(), Ok(2));
    let counts: Vec<(u32, i32)> = mr
        .material_counts()
        .map(|res| res.map(|e| (e.key, e.value)))
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(counts, vec![(101, 5), (202, -3)]);

    // 2. Merged singular `msg` whose inner message has `rep` (both unpacked strings and packed ints):
    let raw_popup = message(&[
        field_bytes(
            2,
            &message(&[
                field_bytes(2, b"first"),
                field_bytes(3, &[1, 2]),
                field_f32(5, 1.5),
            ]),
        ),
        field_bytes(
            2,
            &message(&[
                field_bytes(2, b"second"),
                field_varint(3, 3),
                field_f32(5, 4.0),
            ]),
        ),
    ]);
    let popup = SendStatPopup::decode(&raw_popup).unwrap();
    let data = popup.statpopup().unwrap().unwrap();
    assert_eq!(data.duration, Some(4.0));
    assert_eq!(
        data.stat_strings().collect::<Result<Vec<_>, _>>().unwrap(),
        vec!["first", "second"]
    );
    assert_eq!(
        data.stat_images().collect::<Result<Vec<_>, _>>().unwrap(),
        vec![1, 2, 3]
    );

    // 3. Nested singular `msg` inside a merged singular `msg` (EffectDispatch.effectdata.origin):
    let raw_eff = message(&[
        field_bytes(
            1,
            &field_bytes(1, &message(&[field_f32(1, 10.0), field_f32(2, 20.0)])),
        ),
        field_bytes(
            1,
            &field_bytes(1, &message(&[field_f32(2, 25.0), field_f32(3, 30.0)])),
        ),
    ]);
    let eff = EffectDispatch::decode(&raw_eff).unwrap();
    let ed = eff.effectdata().unwrap().unwrap();
    let origin = ed.origin().unwrap().unwrap();
    assert_eq!(
        (origin.x, origin.y, origin.z),
        (Some(10.0), Some(25.0), Some(30.0))
    );

    // 4. Nested singular `msg` inside a merged `lazy` submessage (ParticleManager.update_particle.position):
    let raw_pm = message(&[
        field_bytes(
            7,
            &message(&[field_varint(1, 2), field_bytes(2, &field_f32(1, 7.0))]),
        ),
        field_bytes(7, &field_bytes(2, &field_f32(3, 9.0))),
    ]);
    let pm = ParticleManager::decode(&raw_pm).unwrap();
    let up = pm.update_particle().unwrap().unwrap();
    assert_eq!(up.control_point, Some(2));
    let pos = up.position().unwrap().unwrap();
    assert_eq!((pos.x, pos.y, pos.z), (Some(7.0), None, Some(9.0)));

    // 5. Multi-level split: GameStateData -> selected_investigation (split) -> match_rewards (split) -> material_counts:
    let raw_gs = message(&[
        field_bytes(
            1,
            &message(&[field_varint(1, 14), field_bytes(3, &field_bytes(1, &e1))]),
        ),
        field_bytes(
            1,
            &message(&[field_varint(2, 99), field_bytes(3, &field_bytes(1, &e2))]),
        ),
    ]);
    let gs = MonsterHunterInvestigationGameStateData::decode(&raw_gs).unwrap();
    let sel = gs.selected_investigation().unwrap().unwrap();
    assert_eq!((sel.hero_id, sel.persona_id), (Some(14), Some(99)));
    let rewards = sel.match_rewards().unwrap().unwrap();
    let nested_counts: Vec<(u32, i32)> = rewards
        .material_counts()
        .map(|res| res.map(|e| (e.key, e.value)))
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(nested_counts, vec![(101, 5), (202, -3)]);

    // 6. Asymmetric split cases for nested `msg`:
    //    (a) occ1 has two `origin`s, occ2 has none;
    //    (b) occ1 has none, occ2 has two `origin`s;
    //    (c) occ1 has none, occ2 has one `origin`;
    //    (d) wire-type error in occurrence 2 propagates cleanly.
    let raw_eff_a = message(&[
        field_bytes(
            1,
            &message(&[
                field_bytes(1, &field_f32(1, 1.0)),
                field_bytes(1, &field_f32(2, 2.0)),
            ]),
        ),
        field_bytes(1, &field_f32(9, 7.0)),
    ]);
    let ed_a = EffectDispatch::decode(&raw_eff_a)
        .unwrap()
        .effectdata()
        .unwrap()
        .unwrap();
    assert_eq!(ed_a.radius, Some(7.0));
    let orig_a = ed_a.origin().unwrap().unwrap();
    assert_eq!((orig_a.x, orig_a.y, orig_a.z), (Some(1.0), Some(2.0), None));

    let raw_eff_b = message(&[
        field_bytes(1, &field_f32(9, 7.0)),
        field_bytes(
            1,
            &message(&[
                field_bytes(1, &field_f32(1, 3.0)),
                field_bytes(1, &field_f32(3, 4.0)),
            ]),
        ),
    ]);
    let ed_b = EffectDispatch::decode(&raw_eff_b)
        .unwrap()
        .effectdata()
        .unwrap()
        .unwrap();
    let orig_b = ed_b.origin().unwrap().unwrap();
    assert_eq!((orig_b.x, orig_b.y, orig_b.z), (Some(3.0), None, Some(4.0)));

    let raw_eff_c = message(&[
        field_bytes(1, &[]),
        field_bytes(1, &field_bytes(1, &field_f32(2, 8.0))),
    ]);
    let ed_c = EffectDispatch::decode(&raw_eff_c)
        .unwrap()
        .effectdata()
        .unwrap()
        .unwrap();
    let orig_c = ed_c.origin().unwrap().unwrap();
    assert_eq!((orig_c.x, orig_c.y, orig_c.z), (None, Some(8.0), None));

    let raw_eff_bad = message(&[
        field_bytes(1, &field_f32(9, 7.0)),
        field_bytes(1, &field_varint(9, 7)),
    ]);
    let err_bad = EffectDispatch::decode(&raw_eff_bad)
        .unwrap()
        .effectdata()
        .unwrap_err();
    assert!(matches!(
        err_bad.fault,
        dotadem::Fault::ProtobufUnexpectedWireType {
            field: 9,
            found: 0,
            expected: 5,
        }
    ));

    // 7. Split FullPacket.string_table merges tables across occurrences, and split FullPacket.packet
    //    preserves propagated Limits.
    let tbl1 = field_bytes(1, b"first_tbl");
    let tbl2 = field_bytes(1, b"second_tbl");
    let raw_fp = message(&[
        field_bytes(1, &field_bytes(1, &tbl1)),
        field_bytes(1, &field_bytes(1, &tbl2)),
        field_bytes(2, &field_bytes(3, b"pkt")),
        field_bytes(2, &[]),
    ]);
    let custom_limits = dotadem::Limits {
        max_net_messages: 77,
        ..dotadem::Limits::DEFAULT
    };
    let dotadem::DemoMessage::FullPacket(fp) = dotadem::DemoMessage::decode_with_limits(
        dotadem::FrameKind::FullPacket,
        &raw_fp,
        custom_limits,
    )
    .unwrap() else {
        panic!("expected FullPacket");
    };
    let table_names: Vec<&str> = fp
        .string_table()
        .unwrap()
        .unwrap()
        .tables()
        .map(|t| t.unwrap().table_name.unwrap())
        .collect();
    assert_eq!(table_names, vec!["first_tbl", "second_tbl"]);
    let pkt = fp.packet().unwrap().unwrap();
    assert_eq!(pkt.data, Some(&b"pkt"[..]));
    assert_eq!(pkt.limits().max_net_messages, 77);

    // 8. Unsplit deep EconItem (10 levels, single occurrence each) does NOT hit merge depth limit.
    let mut unsplit = field_varint(1, 99);
    for _ in 0..10 {
        unsplit = field_bytes(13, &unsplit);
    }
    let mut cur = EconItem::decode(&unsplit).unwrap();
    for _ in 0..10 {
        cur = cur.interior_item().unwrap().unwrap();
    }
    assert_eq!(cur.id, Some(99));

    // 9. Adversarial deeply-nested split self-recursive EconItem hits depth limit cleanly without stack blowup.
    let mut nested = field_varint(1, 42);
    for _ in 0..10 {
        nested = message(&[field_bytes(13, &nested), field_bytes(13, &[])]);
    }
    let mut item = EconItem::decode(&nested).unwrap();
    let mut hit_err = false;
    for _ in 0..10 {
        match item.interior_item() {
            Ok(Some(next)) => item = next,
            Ok(None) => break,
            Err(err) => {
                assert!(
                    matches!(err.fault, dotadem::Fault::ProtobufMergeDepth { limit: 5 }),
                    "expected ProtobufMergeDepth, got: {err}"
                );
                hit_err = true;
                break;
            }
        }
    }
    assert!(
        hit_err,
        "10 consecutive split EconItem levels must hit merge depth limit"
    );
}

#[test]
fn vbkv_depth_counts_nested_sections_and_fuses_at_the_root() {
    let mut payload = b"VBKV\x78\x56\x34\x12".to_vec();
    let max_depth = dotadem::vbkv::MAX_DEPTH;
    for _ in 0..max_depth {
        payload.extend_from_slice(b"\0section\0");
    }
    let deepest = payload.len();
    payload.extend(std::iter::repeat_n(0x0b, max_depth + 1));

    let mut reader = VbkvReader::new(&payload).unwrap();
    assert_eq!(reader.depth(), 0);
    for depth in 1..=max_depth {
        assert_eq!(
            reader.next(),
            Some(Ok(KeyValueEvent::BeginSection { name: "section" }))
        );
        assert_eq!(reader.depth(), depth);
    }
    for depth in (0..max_depth).rev() {
        assert_eq!(reader.next(), Some(Ok(KeyValueEvent::EndSection)));
        assert_eq!(reader.depth(), depth);
    }
    assert_eq!(reader.next(), None);
    assert_eq!(reader.next(), None);

    let mut too_deep = payload[..deepest].to_vec();
    too_deep.extend_from_slice(b"\0extra\0");
    let mut reader = VbkvReader::new(&too_deep).unwrap();
    assert_eq!(
        reader.nth(max_depth),
        Some(Err(VbkvError::DepthExceeded {
            limit: max_depth,
            offset: deepest,
        }))
    );
    assert_eq!(reader.next(), None);

    let mut unclosed = VbkvReader::new(&payload[..deepest]).unwrap();
    assert_eq!(
        unclosed.nth(max_depth),
        Some(Err(VbkvError::UnclosedSections {
            open_sections: max_depth,
        }))
    );
    assert_eq!(unclosed.next(), None);
}

#[test]
fn vbkv_scalars_keep_wire_byte_order_and_report_precise_truncation() {
    let bytes =
        b"VBKV\0\0\0\0\x03f\0\x00\x00\x20\xc0\x04p\0\x78\x56\x34\x12\x06c\0\xf0\xc0\x10\x80\x0b";
    assert_eq!(
        VbkvReader::new(bytes)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        [
            KeyValueEvent::F32 {
                name: "f",
                value: -2.5
            },
            KeyValueEvent::Ptr {
                name: "p",
                value: 0x1234_5678
            },
            KeyValueEvent::Color {
                name: "c",
                value: [0xf0, 0xc0, 0x10, 0x80]
            },
        ]
    );

    assert_eq!(
        VbkvReader::new(b"VBKV\x00\x00\x00").unwrap_err(),
        VbkvError::Truncated {
            what: "header",
            offset: 0
        }
    );
    for (body, error) in [
        (
            b"\x03key\0\x00\x00\x20".as_slice(),
            VbkvError::Truncated {
                what: "float value",
                offset: 13,
            },
        ),
        (
            b"\x05w\0\xff\xff\x0b".as_slice(),
            VbkvError::InvalidLength {
                length: -1,
                offset: 11,
            },
        ),
        (
            b"\x05w\0\x02\x00H\0i".as_slice(),
            VbkvError::Truncated {
                what: "wstring value",
                offset: 13,
            },
        ),
        (
            b"\x01\xff\0valid\0".as_slice(),
            VbkvError::InvalidUtf8 {
                what: "key",
                offset: 9,
            },
        ),
        (
            b"\x01key\0\xff\0".as_slice(),
            VbkvError::InvalidUtf8 {
                what: "string value",
                offset: 13,
            },
        ),
        (
            b"\x01key".as_slice(),
            VbkvError::Truncated {
                what: "key",
                offset: 9,
            },
        ),
        (
            b"\x0ckey\0".as_slice(),
            VbkvError::UnknownType {
                tag: 0x0c,
                offset: 8,
            },
        ),
        (
            b"\x0b\x01key\0value\0".as_slice(),
            VbkvError::TrailingBytes {
                offset: 9,
                remaining: 11,
            },
        ),
    ] {
        let data = [b"VBKV\0\0\0\0".as_slice(), body].concat();
        let mut reader = VbkvReader::new(&data).unwrap();
        assert_eq!(reader.next(), Some(Err(error)));
        assert_eq!(reader.next(), None);
    }
}

#[test]
fn vbkv_accepts_top_level_eof_and_reads_single_utf16_code_unit() {
    let payload = b"VBKV\0\0\0\0\x05text\0\x01\0Z\0\x09done\0";
    let mut reader = VbkvReader::new(payload).unwrap();
    assert_eq!(
        reader.next(),
        Some(Ok(KeyValueEvent::WString {
            name: "text",
            value: b"Z\0"
        }))
    );
    assert_eq!(
        reader.next(),
        Some(Ok(KeyValueEvent::I32 {
            name: "done",
            value: 0
        }))
    );
    assert_eq!(reader.next(), None);
    assert_eq!(reader.next(), None);
}
