//! The message decoders on synthetic messages: what they read, what they skip and the exact
//! errors of malformed ones.

mod common;

use common::*;
use dotadem::kinds::{
    base_game_events, demo_commands, dota_user_messages, net_messages, svc_messages,
};
use dotadem::message::{Decode, demo, net};
use dotadem::{Demo, DemoMessage, FrameKind, Message};

// --- scalars ---

#[test]
fn scalars_of_every_type_are_read_and_absent_fields_are_none() {
    let bytes = message(&[
        text(1, "genericprecache"),
        field_varint(2, 7),
        field_varint(3, 1),
        field_bytes(7, &[1, 2, 3]),
    ]);
    let table = net::CreateStringTable::decode(&bytes).unwrap();
    assert_eq!(table.name, Some("genericprecache"));
    assert_eq!(table.num_entries, Some(7));
    assert_eq!(table.user_data_fixed_size, Some(true));
    assert_eq!(table.string_data, Some(&[1u8, 2, 3][..]));
    assert_eq!(table.flags, None);
    assert_eq!(table.data_compressed, None);
}

#[test]
fn a_float_is_read_from_its_bits() {
    let bytes = field_fixed32(13, 0x3d08_8889);
    let info = net::ServerInfo::decode(&bytes).unwrap();
    assert_eq!(info.tick_interval.map(f32::to_bits), Some(0x3d08_8889));
}

#[test]
fn a_negative_int32_sent_as_ten_bytes_is_read_as_minus_one() {
    let bytes = field_varint(12, u64::MAX);
    assert_eq!(
        net::ServerInfo::decode(&bytes).unwrap().player_slot,
        Some(-1)
    );
}

#[test]
fn integers_keep_the_low_bits_of_their_varint_as_protobuf_libraries_do() {
    let bytes = message(&[
        field_varint(1, (1 << 32) | 5),
        field_varint(12, (1 << 33) | 9),
    ]);
    assert_eq!(net::Tick::decode(&bytes).unwrap().tick, Some(5));
    assert_eq!(
        net::UpdateStringTable::decode(&field_varint(1, 0x1_0000_0003))
            .unwrap()
            .table_id,
        Some(3)
    );
}

#[test]
fn a_bool_is_true_when_its_varint_is_not_zero() {
    let bytes = message(&[field_varint(3, 2), field_varint(4, 0)]);
    let info = net::ServerInfo::decode(&bytes).unwrap();
    assert_eq!((info.is_dedicated, info.is_hltv), (Some(true), Some(false)));
}

#[test]
fn a_field_that_appears_twice_keeps_its_last_value() {
    let bytes = message(&[field_varint(1, 10), field_varint(1, 20)]);
    assert_eq!(net::Tick::decode(&bytes).unwrap().tick, Some(20));
}

#[test]
fn unknown_fields_of_every_wire_type_and_groups_are_skipped() {
    let mut bytes = field_varint(1, 9);
    bytes.extend(field_varint(100, 1));
    bytes.extend(field_bytes(101, b"skip me"));
    bytes.extend(field_fixed32(102, 5));
    bytes.extend(varint(103 << 3 | 1));
    bytes.extend([0; 8]);
    bytes.extend(varint(104 << 3 | 3));
    bytes.extend(field_varint(1, 99));
    bytes.extend(varint(104 << 3 | 4));
    assert_eq!(net::Tick::decode(&bytes).unwrap().tick, Some(9));
}

#[test]
fn an_empty_message_decodes_with_every_field_absent() {
    let tick = net::Tick::decode(&[]).unwrap();
    assert_eq!(tick.tick, None);
    demo::SyncTick::decode(&[]).unwrap();
}

// --- errors ---

fn error(result: Result<impl std::fmt::Debug, dotadem::MessageError>) -> String {
    result.unwrap_err().to_string()
}

#[test]
fn a_field_with_another_wire_type_than_its_definition_is_an_error() {
    let bytes = field_bytes(1, b"x");
    assert_eq!(
        error(net::Tick::decode(&bytes)),
        "CNETMsg_Tick at byte 0: field 1 has wire type 2, expected 0"
    );
    let bytes = message(&[field_varint(1, 1), field_bytes(2, b"x")]);
    assert_eq!(
        error(net::UpdateStringTable::decode(&bytes)),
        "CSVCMsg_UpdateStringTable at byte 2: field 2 has wire type 2, expected 0"
    );
}

#[test]
fn a_string_that_is_not_utf8_is_an_error_naming_the_field() {
    let bytes = field_bytes(14, &[b'a', 0xff, b'b']);
    assert_eq!(
        error(net::ServerInfo::decode(&bytes)),
        "CSVCMsg_ServerInfo at byte 0: field 14 is not valid UTF-8: valid up to byte 1"
    );
}

#[test]
fn a_truncated_field_reports_how_many_bytes_it_needs() {
    let mut bytes = field_varint(1, 1);
    bytes.extend(varint(14 << 3 | 2));
    bytes.extend(varint(20));
    bytes.extend(b"abc");
    assert_eq!(
        error(net::ServerInfo::decode(&bytes)),
        "CSVCMsg_ServerInfo at byte 2: length-delimited field needs 20 bytes but only 3 are left"
    );
}

#[test]
fn a_truncated_varint_and_field_number_zero_are_errors_with_their_offset() {
    assert_eq!(
        error(net::Tick::decode(&[0x08])),
        "CNETMsg_Tick at byte 0: varint field needs 1 bytes but only 0 are left"
    );
    assert_eq!(
        error(net::Tick::decode(&[0x00, 0x01])),
        "CNETMsg_Tick at byte 0: field number 0 is invalid"
    );
}

#[test]
fn an_error_in_a_skipped_field_is_still_an_error() {
    let mut bytes = field_varint(1, 1);
    bytes.extend(varint(50 << 3 | 4));
    assert_eq!(
        error(net::Tick::decode(&bytes)),
        "CNETMsg_Tick at byte 2: protobuf group end of field 50 does not match an open group"
    );
}

// --- nested and repeated fields ---

fn class(id: u64, name: &str) -> Vec<u8> {
    message(&[field_varint(1, id), text(2, name)])
}

#[test]
fn repeated_messages_are_decoded_in_order_when_asked() {
    let bytes = message(&[
        field_bytes(1, &class(0, "CWorld")),
        field_varint(9, 1),
        field_bytes(1, &class(1, "CDOTA_Unit")),
    ]);
    let info = demo::ClassInfo::decode(&bytes).unwrap();
    assert_eq!(info.classes().checked_len(), Ok(2));
    let classes: Vec<_> = info
        .classes()
        .map(|class| {
            let class = class.unwrap();
            (class.class_id, class.network_name)
        })
        .collect();
    assert_eq!(
        classes,
        [(Some(0), Some("CWorld")), (Some(1), Some("CDOTA_Unit"))]
    );
}

#[test]
fn a_malformed_element_is_reported_when_reached_and_ends_the_iteration() {
    let bytes = message(&[
        field_bytes(1, &class(0, "CWorld")),
        field_bytes(1, &[0x08]),
        field_bytes(1, &class(2, "never reached")),
    ]);
    let info = demo::ClassInfo::decode(&bytes).unwrap();
    let mut classes = info.classes();
    assert!(classes.next().unwrap().is_ok());
    assert_eq!(
        classes.next().unwrap().unwrap_err().to_string(),
        "CDemoClassInfo.class_t at byte 0: varint field needs 1 bytes but only 0 are left"
    );
    assert!(classes.next().is_none());
    assert!(classes.next().is_none());
}

#[test]
fn repeated_scalars_end_after_first_error_and_are_fused() {
    let bytes = message(&[
        field_bytes(3, b"first"),
        field_varint(3, 99),
        field_bytes(3, b"never reached"),
    ]);
    let groups = demo::SpawnGroups::decode(&bytes).unwrap();
    let mut msgs = groups.msgs();
    assert_eq!(msgs.next().unwrap().unwrap(), b"first");
    assert_eq!(
        msgs.next().unwrap().unwrap_err().to_string(),
        "CDemoSpawnGroups at byte 7: field 3 has wire type 0, expected 2"
    );
    assert!(msgs.next().is_none());
    assert!(msgs.next().is_none());
}

#[test]
fn counting_elements_does_not_decode_them_but_finds_a_broken_outer_message() {
    let bytes = message(&[field_bytes(1, &[0xff]), field_bytes(1, &[])]);
    assert_eq!(
        demo::ClassInfo::decode(&bytes)
            .unwrap()
            .classes()
            .checked_len(),
        Ok(2)
    );
    let mut broken = field_bytes(1, &[]);
    broken.extend(varint(1 << 3 | 2));
    broken.push(5);
    let info = demo::ClassInfo::decode(&broken);
    assert_eq!(
        error(info),
        "CDemoClassInfo at byte 2: length-delimited field needs 5 bytes but only 0 are left"
    );
}

#[test]
fn a_repeated_field_sent_with_another_wire_type_is_an_error_when_iterated() {
    let bytes = field_varint(1, 3);
    let info = demo::ClassInfo::decode(&bytes).unwrap();
    assert_eq!(
        info.classes().next().unwrap().unwrap_err().to_string(),
        "CDemoClassInfo at byte 0: field 1 has wire type 0, expected 2"
    );
}

#[test]
fn repeated_scalars_are_iterated_in_order() {
    let bytes = message(&[field_bytes(3, b"a"), field_bytes(3, b"bc")]);
    let groups = demo::SpawnGroups::decode(&bytes).unwrap();
    let all: Vec<_> = groups.msgs().map(Result::unwrap).collect();
    assert_eq!(all, [&b"a"[..], &b"bc"[..]]);
}

#[test]
fn file_info_reaches_the_match_through_two_nested_messages() {
    let dota = message(&[
        field_varint(1, 9_048_931_878),
        field_varint(2, 21),
        field_varint(3, 2),
        field_varint(5, 11845),
        field_varint(11, 1_792_234_791),
    ]);
    let game_info = field_bytes(4, &dota);
    let bytes = message(&[
        field_fixed32(1, 0x4441_6aab),
        field_varint(2, 23210),
        field_varint(3, 11605),
        field_bytes(4, &game_info),
    ]);
    let info = demo::FileInfo::decode(&bytes).unwrap();
    assert_eq!(info.playback_ticks, Some(23210));
    let dota = info.game_info().unwrap().unwrap().dota().unwrap().unwrap();
    assert_eq!(dota.match_id, Some(9_048_931_878));
    assert_eq!(
        (dota.game_mode, dota.game_winner, dota.leagueid),
        (Some(21), Some(2), Some(11845))
    );
    assert_eq!(dota.end_time, Some(1_792_234_791));
}

#[test]
fn file_info_without_a_game_has_no_game_info() {
    let bytes = field_varint(2, 5);
    let info = demo::FileInfo::decode(&bytes).unwrap();
    assert_eq!(info.game_info().unwrap(), None);
}

#[test]
fn file_info_reads_dota_players_in_wire_order() {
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
    let dota = message(&[
        field_bytes(4, &first),
        field_varint(5, 1),
        field_bytes(4, &second),
    ]);
    let bytes = field_bytes(4, &field_bytes(4, &dota));
    let DemoMessage::FileInfo(info) = DemoMessage::decode(FrameKind::FileInfo, &bytes).unwrap()
    else {
        panic!("expected file info");
    };
    let dota = info.game_info().unwrap().unwrap().dota().unwrap().unwrap();
    assert_eq!(dota.player_info().checked_len(), Ok(2));
    let mut players = dota.player_info();
    let first = players.next().unwrap().unwrap();
    assert_eq!(first.hero_name, Some("npc_dota_hero_axe"));
    assert_eq!(first.player_name, Some("Player"));
    assert_eq!(first.is_fake_client, Some(false));
    assert_eq!(first.steamid, Some(76_561_198_000_000_001));
    assert_eq!(first.game_team, Some(2));
    let second = players.next().unwrap().unwrap();
    assert_eq!(second.hero_name, Some("npc_dota_hero_lina"));
    assert_eq!(second.player_name, None);
    assert_eq!(second.is_fake_client, Some(true));
    assert_eq!(second.steamid, None);
    assert_eq!(second.game_team, Some(3));
    assert!(players.next().is_none());
}

#[test]
fn malformed_dota_player_is_rejected_when_read() {
    let dota = message(&[
        field_bytes(4, &text(1, "npc_dota_hero_axe")),
        field_bytes(4, &[0x20]),
    ]);
    let bytes = field_bytes(4, &field_bytes(4, &dota));
    let info = demo::FileInfo::decode(&bytes).unwrap();
    let dota = info.game_info().unwrap().unwrap().dota().unwrap().unwrap();
    let mut players = dota.player_info();
    assert_eq!(
        players.next().unwrap().unwrap().hero_name,
        Some("npc_dota_hero_axe")
    );
    assert_eq!(
        error(players.next().unwrap()),
        "CGameInfo.CDotaGameInfo.CPlayerInfo at byte 0: varint field needs 1 bytes but only 0 are left"
    );
    assert!(players.next().is_none());
}

#[test]
fn an_error_in_a_nested_message_names_the_nested_message() {
    let bytes = field_bytes(4, &field_bytes(4, &field_bytes(1, b"x")));
    let info = demo::FileInfo::decode(&bytes).unwrap();
    let game = info.game_info().unwrap().unwrap();
    assert_eq!(
        game.dota().unwrap_err().to_string(),
        "CGameInfo.CDotaGameInfo at byte 0: field 1 has wire type 2, expected 0"
    );
}

#[test]
fn a_string_table_snapshot_exposes_tables_and_items() {
    let item =
        |key: &str, data: &[u8]| field_bytes(2, &message(&[text(1, key), field_bytes(2, data)]));
    let table = message(&[
        text(1, "instancebaseline"),
        item("1", &[9]),
        item("2", &[]),
        field_varint(4, 1),
    ]);
    let bytes = field_bytes(1, &table);
    let snapshot = demo::StringTablesSnapshot::decode(&bytes).unwrap();
    let table = snapshot.tables().next().unwrap().unwrap();
    assert_eq!(
        (table.table_name, table.table_flags),
        (Some("instancebaseline"), Some(1))
    );
    let items: Vec<_> = table.items().map(|item| item.unwrap()).collect();
    assert_eq!(items.len(), 2);
    assert_eq!((items[0].str, items[0].data), (Some("1"), Some(&[9u8][..])));
    assert_eq!(table.items_clientside().checked_len(), Ok(0));
}

#[test]
fn a_full_packet_exposes_its_packet_and_string_table_snapshot() {
    let stream = net_stream(&[(net_messages::TICK, &field_varint(1, 7))]);
    let packet = field_bytes(3, &stream);
    let bytes = message(&[field_bytes(1, &[]), field_bytes(2, &packet)]);
    let full = demo::FullPacket::decode(&bytes).unwrap();
    assert!(full.string_table().unwrap().is_some());
    let inner = full.packet().unwrap().unwrap();
    assert_eq!(inner.data, Some(&stream[..]));
    assert_eq!(
        inner.messages().next().unwrap().unwrap().kind,
        net_messages::TICK
    );
}

// --- the serializer of the send tables ---

#[test]
fn the_serializer_is_the_data_behind_its_length_and_trailing_bytes_are_ignored() {
    let bytes = field_bytes(1, &[3, 7, 8, 9, 0xaa]);
    let tables = demo::SendTables::decode(&bytes).unwrap();
    assert_eq!(tables.serializer().unwrap(), &[7, 8, 9]);
}

#[test]
fn a_serializer_longer_than_the_data_is_an_error() {
    let bytes = field_bytes(1, &[5, 1, 2]);
    let tables = demo::SendTables::decode(&bytes).unwrap();
    assert_eq!(
        tables.serializer().unwrap_err().to_string(),
        "CDemoSendTables at byte 1: serializer needs 5 bytes but only 2 are left"
    );
}

#[test]
fn send_tables_without_data_have_no_serializer_length() {
    let tables = demo::SendTables::decode(&[]).unwrap();
    assert_eq!(
        tables.serializer().unwrap_err().to_string(),
        "CDemoSendTables at byte 0: serializer length needs 1 bytes but only 0 are left"
    );
}

// --- dispatch ---

#[test]
fn every_kind_with_a_decoder_decodes_to_its_variant_and_others_stay_unread() {
    fn decode(kind: FrameKind, payload: &[u8]) -> DemoMessage<'_> {
        DemoMessage::decode(kind, payload).unwrap()
    }
    assert!(
        matches!(decode(FrameKind::FileHeader, &text(1, "PBDEMS2")), DemoMessage::FileHeader(h) if h.demo_file_stamp == Some("PBDEMS2"))
    );
    assert!(matches!(
        decode(FrameKind::FileInfo, &[]),
        DemoMessage::FileInfo(_)
    ));
    assert!(matches!(
        decode(FrameKind::SyncTick, &[]),
        DemoMessage::SyncTick(_)
    ));
    assert!(matches!(
        decode(FrameKind::SendTables, &[]),
        DemoMessage::SendTables(_)
    ));
    assert!(matches!(
        decode(FrameKind::ClassInfo, &[]),
        DemoMessage::ClassInfo(_)
    ));
    assert!(matches!(
        decode(FrameKind::StringTables, &[]),
        DemoMessage::StringTables(_)
    ));
    assert!(matches!(
        decode(FrameKind::Packet, &[]),
        DemoMessage::Packet(_)
    ));
    assert!(matches!(
        decode(FrameKind::SignonPacket, &[]),
        DemoMessage::Packet(_)
    ));
    assert!(matches!(
        decode(FrameKind::FullPacket, &[]),
        DemoMessage::FullPacket(_)
    ));
    assert!(matches!(
        decode(FrameKind::SpawnGroups, &[]),
        DemoMessage::SpawnGroups(_)
    ));
    assert!(matches!(
        decode(FrameKind::ConsoleCmd, &[]),
        DemoMessage::ConsoleCmd(_)
    ));
    assert_eq!(
        decode(FrameKind::Error, &[0xff]),
        DemoMessage::Other(FrameKind::Error)
    );
    assert_eq!(
        decode(FrameKind::Unknown(99), &[]),
        DemoMessage::Other(FrameKind::Unknown(99))
    );
}

#[test]
fn net_messages_decode_by_kind_and_unknown_kinds_are_not_read() {
    fn decode(kind: u32, payload: &[u8]) -> Message<'_> {
        Message::decode(kind, payload).unwrap()
    }
    assert!(
        matches!(decode(net_messages::TICK, &field_varint(1, 5)), Message::Tick(t) if t.tick == Some(5))
    );
    assert!(matches!(
        decode(svc_messages::SERVER_INFO, &[]),
        Message::ServerInfo(_)
    ));
    assert!(matches!(
        decode(svc_messages::CLASS_INFO, &[]),
        Message::ClassInfo(_)
    ));
    assert!(matches!(
        decode(svc_messages::CREATE_STRING_TABLE, &[]),
        Message::CreateStringTable(_)
    ));
    assert!(matches!(
        decode(svc_messages::UPDATE_STRING_TABLE, &[]),
        Message::UpdateStringTable(_)
    ));
    assert!(matches!(
        decode(svc_messages::CLEAR_ALL_STRING_TABLES, &[]),
        Message::ClearAllStringTables(_)
    ));
    assert!(matches!(
        decode(svc_messages::PACKET_ENTITIES, &[]),
        Message::PacketEntities(_)
    ));
    assert!(matches!(
        decode(svc_messages::USER_MESSAGE, &[]),
        Message::UserMessage(_)
    ));
    assert!(matches!(
        decode(base_game_events::SOURCE1_LEGACY_GAME_EVENT_LIST, &[]),
        Message::GameEventList(_)
    ));
    assert!(matches!(
        decode(base_game_events::SOURCE1_LEGACY_GAME_EVENT, &[]),
        Message::GameEvent(_)
    ));
    assert!(matches!(
        decode(dota_user_messages::COMBAT_HERO_POSITIONS, &[]),
        Message::CombatHeroPositions(_)
    ));
    assert_eq!(decode(u32::MAX, &[0xff, 0xff]), Message::Other(u32::MAX));
}

#[test]
fn a_malformed_payload_of_a_known_kind_is_an_error_naming_the_message() {
    assert_eq!(
        Message::decode(net_messages::TICK, &[0x08])
            .unwrap_err()
            .to_string(),
        "CNETMsg_Tick at byte 0: varint field needs 1 bytes but only 0 are left"
    );
    assert_eq!(
        DemoMessage::decode(FrameKind::FileHeader, &[0x0a, 0x05])
            .unwrap_err()
            .to_string(),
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
    let DemoMessage::Packet(body) = frames[1].decode().unwrap() else {
        panic!("a packet frame decodes to a packet");
    };
    let messages: Vec<_> = body.messages().map(Result::unwrap).collect();
    let decoded: Vec<_> = messages
        .iter()
        .map(|message| message.decode().unwrap())
        .collect();
    assert!(matches!(decoded[0], Message::Tick(t) if t.tick == Some(231)));
    assert!(
        matches!(decoded[1], Message::CreateStringTable(t) if t.name == Some("instancebaseline") && t.num_entries == Some(163))
    );
    assert_eq!(decoded[2], Message::Other(999_999));
}

#[test]
fn debug_output_leaves_out_the_raw_bytes_of_the_message() {
    let bytes = field_varint(1, 5);
    let tick = net::Tick::decode(&bytes).unwrap();
    let formatted = format!("{tick:?}");
    assert!(
        formatted.starts_with("Tick { tick: Some(5), "),
        "{formatted}"
    );
    assert!(formatted.ends_with(", .. }"), "{formatted}");
    assert!(!formatted.contains("raw"), "{formatted}");
}

#[test]
fn decoders_know_the_protobuf_name_of_their_message() {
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
    let recovery_bytes = message(&[field_bytes(1, &init_sg), field_bytes(2, b"sg")]);
    let DemoMessage::Recovery(rec) =
        DemoMessage::decode(FrameKind::Recovery, &recovery_bytes).unwrap()
    else {
        panic!("expected Recovery");
    };
    assert_eq!(rec.spawn_group_message, Some(&b"sg"[..]));
    let sg = rec.initial_spawn_group().unwrap().unwrap();
    assert_eq!(sg.spawngrouphandle, Some(7));
    assert_eq!(sg.was_created, Some(true));

    let pick = message(&[field_varint(1, 1), field_varint(2, 2), field_varint(3, 14)]);
    let dota_info = message(&[
        field_varint(1, 9105766118),
        field_bytes(6, &pick),
        field_varint(7, 1001),
        field_varint(8, 1002),
        text(9, "RAD"),
        text(10, "DIR"),
    ]);
    let file_info = message(&[field_bytes(4, &field_bytes(4, &dota_info))]);
    let DemoMessage::FileInfo(info) = DemoMessage::decode(FrameKind::FileInfo, &file_info).unwrap()
    else {
        panic!("expected FileInfo");
    };
    let dota = info.game_info().unwrap().unwrap().dota().unwrap().unwrap();
    assert_eq!(dota.radiant_team_id, Some(1001));
    assert_eq!(dota.dire_team_id, Some(1002));
    assert_eq!(dota.radiant_team_tag, Some("RAD"));
    assert_eq!(dota.dire_team_tag, Some("DIR"));
    let pb: Vec<_> = dota.picks_bans().collect::<Result<_, _>>().unwrap();
    assert_eq!(pb.len(), 1);
    assert_eq!(
        (pb[0].is_pick, pb[0].team, pb[0].hero_id),
        (Some(true), Some(2), Some(14))
    );
}

#[test]
fn newly_decoded_net_svc_um_te_and_dota_messages_decode() {
    use dotadem::kinds::{
        base_user_messages, dota_user_messages, net_messages, svc_messages, te_messages,
    };

    // net_SetConVar
    let cvar = message(&[text(1, "sv_cheats"), text(2, "0")]);
    let set_cvar = field_bytes(1, &field_bytes(1, &cvar));
    let Message::SetConVar(scv) = Message::decode(net_messages::SET_CON_VAR, &set_cvar).unwrap()
    else {
        panic!("expected SetConVar");
    };
    let cv = scv
        .convars()
        .unwrap()
        .unwrap()
        .cvars()
        .next()
        .unwrap()
        .unwrap();
    assert_eq!((cv.name, cv.value), (Some("sv_cheats"), Some("0")));

    // net_SignonState
    let signon = message(&[field_varint(1, 6), text(5, "dota")]);
    let Message::SignonState(ss) = Message::decode(net_messages::SIGNON_STATE, &signon).unwrap()
    else {
        panic!("expected SignonState");
    };
    assert_eq!(ss.signon_state, Some(net::SignonState::FULL));
    assert_eq!(ss.map_name, Some("dota"));

    // svc_HLTVStatus
    let hltv = message(&[text(1, "master"), field_varint(2, 42)]);
    let Message::HltvStatus(hs) = Message::decode(svc_messages::HLTV_STATUS, &hltv).unwrap() else {
        panic!("expected HltvStatus");
    };
    assert_eq!((hs.master, hs.clients), (Some("master"), Some(42)));

    // UM_SendAudio
    let audio = message(&[text(1, "announcer_killing_spree"), field_varint(2, 0)]);
    let Message::SendAudio(sa) = Message::decode(base_user_messages::SEND_AUDIO, &audio).unwrap()
    else {
        panic!("expected SendAudio");
    };
    assert_eq!(
        (sa.soundname, sa.stop),
        (Some("announcer_killing_spree"), Some(false))
    );

    // TE_EffectDispatch
    let effect_data = message(&[
        field_fixed32(5, 12345),
        field_varint(18, 2),
        field_fixed32(7, 1.5f32.to_bits()),
    ]);
    let te = field_bytes(1, &effect_data);
    let Message::EffectDispatch(ed) = Message::decode(te_messages::EFFECT_DISPATCH, &te).unwrap()
    else {
        panic!("expected EffectDispatch");
    };
    let edata = ed.effectdata().unwrap().unwrap();
    assert_eq!(
        (edata.entity, edata.effectname, edata.scale),
        (Some(12345), Some(2), Some(1.5))
    );

    // DOTA_UM_UnitEvent (add gesture)
    let gesture = message(&[field_varint(1, 1500), field_fixed32(5, 1.0f32.to_bits())]);
    let ue = message(&[
        field_varint(1, 2),
        field_varint(2, 512),
        field_bytes(5, &gesture),
    ]);
    let Message::UnitEvent(unit_ev) = Message::decode(dota_user_messages::UNIT_EVENT, &ue).unwrap()
    else {
        panic!("expected UnitEvent");
    };
    assert_eq!(
        unit_ev.msg_type,
        Some(dotadem::message::dota::DotaUnitEventType::ADD_GESTURE)
    );
    assert_eq!(unit_ev.entity_index, Some(512));
    assert_eq!(unit_ev.add_gesture().unwrap().unwrap().activity, Some(1500));

    // DOTA_UM_GamerulesStateChanged & DOTA_UM_AbilitySteal & DOTA_UM_CombatLogDataHLTV
    let gs = field_varint(1, 5);
    assert!(matches!(
        Message::decode(dota_user_messages::GAMERULES_STATE_CHANGED, &gs).unwrap(),
        Message::GamerulesStateChanged(m) if m.state == Some(5)
    ));
    let steal = message(&[
        field_varint(1, 3),
        field_varint(2, 5023),
        field_varint(3, 4),
    ]);
    assert!(matches!(
        Message::decode(dota_user_messages::ABILITY_STEAL, &steal).unwrap(),
        Message::AbilitySteal(m) if m.player_id == Some(3) && m.ability_id == Some(5023) && m.ability_level == Some(4)
    ));
    let cl = message(&[field_varint(1, 0), field_varint(13, 250)]);
    assert!(matches!(
        Message::decode(dota_user_messages::COMBAT_LOG_DATA_HLTV, &cl).unwrap(),
        Message::CombatLogEntry(e) if e.value == Some(250)
    ));

    // ParticleManager newly covered submessages: should_draw (14), set_frozen (15), set_text (19)
    let pm_bytes = message(&[
        field_varint(1, 11),
        field_varint(2, 77),
        field_bytes(14, &field_varint(1, 1)),
        field_bytes(
            15,
            &message(&[field_varint(1, 1), field_fixed32(2, 0.25f32.to_bits())]),
        ),
        field_bytes(19, &message(&[text(1, "hello"), field_varint(2, 0)])),
    ]);
    let Message::ParticleManager(pm) =
        Message::decode(base_user_messages::PARTICLE_MANAGER, &pm_bytes).unwrap()
    else {
        panic!("expected ParticleManager");
    };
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
    use dotadem::kinds::{base_entity_messages, base_user_messages, te_messages};

    // Remaining demo frames: ConsoleCmd, CustomData, CustomDataCallbacks, UserCmd, SaveGame,
    // AnimationHeader, AnimationData.
    let cmd = text(1, "dota_toggle_autoattack");
    assert!(matches!(
        DemoMessage::decode(FrameKind::ConsoleCmd, &cmd).unwrap(),
        DemoMessage::ConsoleCmd(m) if m.cmdstring == Some("dota_toggle_autoattack")
    ));
    let custom = message(&[field_varint(1, 3), field_bytes(2, b"payload")]);
    assert!(matches!(
        DemoMessage::decode(FrameKind::CustomData, &custom).unwrap(),
        DemoMessage::CustomData(m) if m.callback_index == Some(3) && m.data == Some(&b"payload"[..])
    ));
    let callbacks = message(&[text(1, "cb0"), text(1, "cb1")]);
    let DemoMessage::CustomDataCallbacks(cbs) =
        DemoMessage::decode(FrameKind::CustomDataCallbacks, &callbacks).unwrap()
    else {
        panic!("expected CustomDataCallbacks");
    };
    assert_eq!(
        cbs.save_id().collect::<Result<Vec<_>, _>>().unwrap(),
        ["cb0", "cb1"]
    );
    let ucmd = message(&[field_varint(1, 99), field_bytes(2, b"u")]);
    assert!(matches!(
        DemoMessage::decode(FrameKind::UserCmd, &ucmd).unwrap(),
        DemoMessage::UserCmd(m) if m.cmd_number == Some(99) && m.data == Some(&b"u"[..])
    ));
    let anim = message(&[
        field_varint(1, 3), // zigzag -2
        field_varint(2, 10),
        field_varint(3, 20),
    ]);
    assert!(matches!(
        DemoMessage::decode(FrameKind::AnimationData, &anim).unwrap(),
        DemoMessage::AnimationData(m)
            if m.entity_id == Some(-2) && m.start_tick == Some(10) && m.end_tick == Some(20)
    ));

    // PackedSint32 on PacketEntities.cmd_recv_status (packed [0 -> 0, 1 -> -1, 2 -> 1] + unpacked 3 -> -2).
    let pe_bytes = message(&[field_bytes(22, &[0, 1, 2]), field_varint(22, 3)]);
    let Message::PacketEntities(pe) =
        Message::decode(svc_messages::PACKET_ENTITIES, &pe_bytes).unwrap()
    else {
        panic!("expected PacketEntities");
    };
    assert_eq!(
        pe.cmd_recv_status().collect::<Result<Vec<_>, _>>().unwrap(),
        [0, -1, 1, -2]
    );

    // PackedFloats on DebugOverlay.dimensions (packed + unpacked).
    let mut packed_f32 = Vec::new();
    packed_f32.extend_from_slice(&1.5f32.to_le_bytes());
    packed_f32.extend_from_slice(&(-2.25f32).to_le_bytes());
    let dbg_bytes = message(&[
        field_varint(1, 7),
        field_bytes(4, &packed_f32),
        field_fixed32(4, 3.0f32.to_bits()),
    ]);
    let Message::DebugOverlay(dbg) =
        Message::decode(net_messages::DEBUG_OVERLAY, &dbg_bytes).unwrap()
    else {
        panic!("expected DebugOverlay");
    };
    assert_eq!(
        dbg.dimensions().collect::<Result<Vec<_>, _>>().unwrap(),
        [1.5, -2.25, 3.0]
    );

    // SVC / GE / TE / EM / UM coverage.
    assert!(matches!(
        Message::decode(svc_messages::PRINT, &text(1, "hi")).unwrap(),
        Message::Print(m) if m.text == Some("hi")
    ));
    assert!(matches!(
        Message::decode(
            base_game_events::CLEAR_DECALS_FOR_ENTITY_EVENT,
            &message(&[field_varint(1, 5), field_varint(2, 99)])
        )
        .unwrap(),
        Message::ClearDecalsForEntity(m) if m.flagstoclear == Some(5) && m.entityhandle == Some(99)
    ));
    assert!(matches!(
        Message::decode(te_messages::SMOKE, &field_fixed32(2, 2.5f32.to_bits())).unwrap(),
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

    // ParticleManager remaining submessages: tint/desat (25), named value context (29).
    let float_ctx = message(&[field_varint(1, 0x1234), field_fixed32(2, 4.5f32.to_bits())]);
    let ctx_bytes = field_bytes(1, &float_ctx);
    let pm_bytes = message(&[
        field_varint(1, 26),
        field_varint(2, 55),
        field_bytes(
            25,
            &message(&[
                field_fixed32(1, 0xff00_ff00),
                field_fixed32(2, 0.5f32.to_bits()),
            ]),
        ),
        field_bytes(29, &ctx_bytes),
    ]);
    let Message::ParticleManager(pm) =
        Message::decode(dota_user_messages::PARTICLE_MANAGER, &pm_bytes).unwrap()
    else {
        panic!("expected ParticleManager");
    };
    let tint = pm.set_scene_object_tint_and_desat().unwrap().unwrap();
    assert_eq!(tint.tint, Some(0xff00_ff00));
    assert_eq!(tint.desat, Some(0.5));
    let ctx = pm.set_named_value_context().unwrap().unwrap();
    let fvals: Vec<_> = ctx.float_values().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(fvals.len(), 1);
    assert_eq!(fvals[0].value_name_hash, Some(0x1234));
    assert_eq!(fvals[0].value, Some(4.5));

    // Dota user messages observed in real replays: WorldLine, RollDiceResult, FlipCoinResult,
    // ESArcanaCombo, WRArcanaProgress, InnatePing, TidehunterArcanaProgress_Ravages.
    let wl = message(&[
        field_varint(1, 4),
        field_bytes(2, &message(&[field_varint(1, 100), field_varint(2, 200)])),
    ]);
    let Message::WorldLine(world_line) =
        Message::decode(dota_user_messages::WORLD_LINE, &wl).unwrap()
    else {
        panic!("expected WorldLine");
    };
    assert_eq!(world_line.player_id, Some(4));
    assert_eq!(world_line.worldline().unwrap().unwrap().x, Some(100));

    let dice = message(&[
        field_varint(1, 2),
        field_varint(3, 1),
        field_varint(4, 100),
        field_varint(5, 73),
    ]);
    assert!(matches!(
        Message::decode(dota_user_messages::ROLL_DICE_RESULT, &dice).unwrap(),
        Message::RollDiceResult(m) if m.player_id == Some(2) && m.result == Some(73)
    ));
    let es = message(&[field_varint(1, 10), field_varint(2, 5), field_varint(3, 2)]);
    assert!(matches!(
        Message::decode(dota_user_messages::ES_ARCANA_COMBO, &es).unwrap(),
        Message::EsArcanaCombo(m) if m.combo_count == Some(5) && m.arcana_level == Some(2)
    ));
    let innate = message(&[
        field_varint(1, 3),
        field_varint(2, 1234),
        field_varint(3, 1),
    ]);
    assert!(matches!(
        Message::decode(dota_user_messages::INNATE_PING, &innate).unwrap(),
        Message::InnatePing(m) if m.player_id == Some(3) && m.entity_id == Some(1234) && m.all_chat == Some(true)
    ));
    assert!(matches!(
        Message::decode(dota_user_messages::TIDEHUNTER_ARCANA_PROGRESS_RAVAGES, &[]).unwrap(),
        Message::TidehunterArcanaProgressRavages(_)
    ));
}

#[test]
fn match_metadata_match_details_and_econ_item_decode() {
    use dotadem::message::match_data::EconItem;

    let neutral = message(&[
        field_varint(1, 355),
        field_varint(2, 901),
        field_varint(3, 2),
    ]);
    let player_meta = message(&[
        field_varint(3, 0),
        field_fixed32(23, 5200.0f32.to_bits()),
        field_varint(63, 2),
        field_bytes(64, &neutral),
    ]);
    let team_meta = message(&[
        field_varint(1, 2),
        field_bytes(2, &player_meta),
        field_fixed32(5, 15000.0f32.to_bits()),
    ]);
    let meta = message(&[field_bytes(1, &team_meta)]);
    let meta_file = message(&[
        field_varint(1, 2),
        field_varint(2, 9_105_766_118),
        field_bytes(3, &meta),
    ]);
    let Message::MatchMetadata(decoded_meta) =
        Message::decode(dota_user_messages::MATCH_METADATA, &meta_file).unwrap()
    else {
        panic!("expected MatchMetadata");
    };
    assert_eq!(decoded_meta.version, Some(2));
    assert_eq!(decoded_meta.match_id, Some(9_105_766_118));
    let inner = decoded_meta.metadata().unwrap().unwrap();
    let teams: Vec<_> = inner.teams().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(teams.len(), 1);
    assert_eq!(
        teams[0]
            .graph_net_worth()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        [15000.0]
    );
    let players: Vec<_> = teams[0].players().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(players[0].wisdom_shrines_taken, Some(2));
    let neutrals: Vec<_> = players[0]
        .neutral_items()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(neutrals[0].trinket_id, Some(355));
    assert_eq!(neutrals[0].enchantment_id, Some(901));
    assert_eq!(neutrals[0].tier, Some(2));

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
    let Message::MatchDetails(details) =
        Message::decode(dota_user_messages::MATCH_DETAILS, &details_bytes).unwrap()
    else {
        panic!("expected MatchDetails");
    };
    assert_eq!(details.duration, Some(2400));
    assert_eq!(details.match_id, Some(9_105_766_118));
    let dplayers: Vec<_> = details.players().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(dplayers[0].account_id, Some(123_456));
    assert_eq!(dplayers[0].hero_id, Some(42));
    assert_eq!(dplayers[0].player_name, Some("player0"));
    assert_eq!(dplayers[0].disable_duration, Some(37));

    let attr = message(&[field_varint(1, 211), field_varint(2, 7)]);
    let econ_bytes = message(&[
        field_varint(1, 999),
        field_varint(4, 12345),
        field_bytes(12, &attr),
    ]);
    let econ = EconItem::decode(&econ_bytes).unwrap();
    assert_eq!(econ.id, Some(999));
    assert_eq!(econ.def_index, Some(12345));
    let attrs: Vec<_> = econ.attribute().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(attrs[0].def_index, Some(211));
    assert_eq!(attrs[0].value, Some(7));
}

#[test]
fn spawn_groups_recovery_non_transmitted_and_vbkv_decode() {
    use dotadem::message::net::{
        GameSessionConfiguration, NonTransmittedEntities, NonTransmittedEntity,
    };
    use dotadem::{Fault, KeyValueEvent, Limits, VbkvError, VbkvReader};

    // SpawnGroups::messages & Recovery::messages parse embedded bit streams under propagated limits.
    let sg_load = message(&[text(1, "maps/dota.vpk"), field_varint(4, 9)]);
    let sg_tick = message(&[field_varint(1, 9), field_varint(2, 120)]);
    let stream1 = net_stream(&[(net_messages::SPAWN_GROUP_LOAD, &sg_load)]);
    let stream2 = net_stream(&[(net_messages::SPAWN_GROUP_SET_CREATION_TICK, &sg_tick)]);
    let sg_frame = message(&[field_bytes(3, &stream1), field_bytes(3, &stream2)]);
    let DemoMessage::SpawnGroups(groups) =
        DemoMessage::decode_with_limits(FrameKind::SpawnGroups, &sg_frame, Limits::DEFAULT)
            .unwrap()
    else {
        panic!("expected SpawnGroups");
    };
    let raw_msgs: Vec<_> = groups.messages().collect::<Result<Vec<_>, _>>().unwrap();
    let decoded: Vec<_> = raw_msgs.iter().map(|m| m.decode().unwrap()).collect();
    assert!(matches!(decoded[0], Message::SpawnGroupLoad(m) if m.spawngrouphandle == Some(9)));
    assert!(
        matches!(decoded[1], Message::SpawnGroupSetCreationTick(m) if m.tickcount == Some(120))
    );

    let rec_frame = field_bytes(2, &stream1);
    let DemoMessage::Recovery(rec) =
        DemoMessage::decode_with_limits(FrameKind::Recovery, &rec_frame, Limits::DEFAULT).unwrap()
    else {
        panic!("expected Recovery");
    };
    let rec_raw: Vec<_> = rec.messages().collect::<Result<Vec<_>, _>>().unwrap();
    let rec_msgs: Vec<_> = rec_raw.iter().map(|m| m.decode().unwrap()).collect();
    assert!(
        matches!(rec_msgs[0], Message::SpawnGroupLoad(m) if m.worldname == Some("maps/dota.vpk"))
    );

    // NonTransmittedEntities::headers() decodes bit-packed (delta_ubitvar, present_bit) entries.
    // Encode two entries: (delta=5 -> index 5, present=true) and (delta=2 -> index 8, present=false).
    // ubitvar(5) = 6 bits (00_0101), bit(1) = 1 -> 7 bits: 0b1_000101
    // ubitvar(2) = 6 bits (00_0010), bit(0) = 0 -> 7 bits: 0b0_000010
    // Packed LSB-first into 14 bits:
    let bits_val: u16 = 0b00_0101 | (1 << 6) | (0b00_0010 << 7);
    let nt_data = bits_val.to_le_bytes();
    let nt_bytes = message(&[field_varint(1, 2), field_bytes(2, &nt_data)]);
    let nt = NonTransmittedEntities::decode(&nt_bytes).unwrap();
    let headers: Vec<_> = nt.headers().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(
        headers,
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

    // Negative header_count reports NegativeCount and ends fused.
    let neg_bytes = field_varint(1, (-1i32) as u64);
    let neg_nt = NonTransmittedEntities::decode(&neg_bytes).unwrap();
    let mut neg_iter = neg_nt.headers();
    assert!(matches!(
        neg_iter.next().unwrap().unwrap_err(),
        Fault::NegativeCount { value: -1, .. }
    ));
    assert!(neg_iter.next().is_none());

    // VBKV decoding on GameSessionConfiguration::key_values().
    let mut vbkv = Vec::new();
    vbkv.extend_from_slice(b"VBKV");
    vbkv.extend_from_slice(&0x1234_5678u32.to_le_bytes());
    vbkv.push(0x00); // BeginSection "options"
    vbkv.extend_from_slice(b"options\0");
    vbkv.push(0x01); // String "levelname" = "dota"
    vbkv.extend_from_slice(b"levelname\0dota\0");
    vbkv.push(0x02); // I32 "mode" = 22
    vbkv.extend_from_slice(b"mode\0");
    vbkv.extend_from_slice(&22i32.to_le_bytes());
    vbkv.push(0x07); // U64 "lobby" = 9876543210
    vbkv.extend_from_slice(b"lobby\0");
    vbkv.extend_from_slice(&9_876_543_210u64.to_le_bytes());
    vbkv.push(0x0b); // EndSection "options"
    vbkv.push(0x0b); // Root terminator

    let cfg_bytes = field_bytes(14, &vbkv);
    let cfg = GameSessionConfiguration::decode(&cfg_bytes).unwrap();
    let reader = cfg.key_values().unwrap().unwrap();
    assert_eq!(reader.crc32(), 0x1234_5678);
    let events: Vec<_> = reader.collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(
        events,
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
    let mut trailing = vbkv.clone();
    trailing.push(0x99);
    let mut bad_iter = VbkvReader::new(&trailing).unwrap();
    let last = bad_iter.by_ref().find(Result::is_err).unwrap();
    assert!(matches!(
        last,
        Err(VbkvError::TrailingBytes { remaining: 1, .. })
    ));
    assert!(bad_iter.next().is_none());
}
