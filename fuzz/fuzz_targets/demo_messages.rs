//! The payload of a frame decoded as each kind of frame the crate has a decoder for (the first
//! byte picks the kind), every nested and repeated field walked: no input panics, nothing read
//! lies outside the input, and a repeated field never yields more elements than the input has
//! bytes.
#![no_main]

use dotadem::message::demo;
use dotadem::{DemoMessage, FrameKind, MessageError};
use libfuzzer_sys::fuzz_target;

const KINDS: [FrameKind; 19] = [
    FrameKind::Stop,
    FrameKind::FileHeader,
    FrameKind::FileInfo,
    FrameKind::SyncTick,
    FrameKind::SendTables,
    FrameKind::ClassInfo,
    FrameKind::StringTables,
    FrameKind::Packet,
    FrameKind::SignonPacket,
    FrameKind::ConsoleCmd,
    FrameKind::CustomData,
    FrameKind::CustomDataCallbacks,
    FrameKind::UserCmd,
    FrameKind::FullPacket,
    FrameKind::SaveGame,
    FrameKind::SpawnGroups,
    FrameKind::AnimationData,
    FrameKind::AnimationHeader,
    FrameKind::Recovery,
];

fn walk<T>(elements: impl Iterator<Item = Result<T, MessageError>>, bound: usize) -> usize {
    let mut yielded = 0;
    for element in elements {
        if element.is_err() {
            break;
        }
        yielded += 1;
        assert!(yielded <= bound, "more elements than bytes");
    }
    yielded
}

fn walk_snapshot(snapshot: &demo::StringTablesSnapshot<'_>, bound: usize) {
    for table in snapshot.tables().flatten() {
        walk(table.items(), bound);
        walk(table.items_clientside(), bound);
    }
}

fn walk_packet(packet: &demo::Packet<'_>, bound: usize) {
    for message in packet.messages().flatten() {
        assert!(message.payload.len() <= bound);
        let _ = message.decode();
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&selector, payload)) = data.split_first() else {
        return;
    };
    let kind = KINDS[usize::from(selector) % KINDS.len()];
    let bound = payload.len();
    let Ok(message) = DemoMessage::decode(kind, payload) else {
        return;
    };
    match message {
        DemoMessage::FileInfo(info) => {
            if let Ok(Some(game)) = info.game_info() {
                let _ = game.dota();
                let _ = game.cs();
            }
        }
        DemoMessage::SendTables(tables) => {
            if let Ok(serializer) = tables.serializer() {
                assert!(serializer.len() <= tables.data.map_or(0, <[u8]>::len));
            }
        }
        DemoMessage::ClassInfo(info) => {
            let yielded = walk(info.classes(), bound);
            if let Ok(count) = info.classes().checked_len() {
                assert!(yielded <= count);
            }
        }
        DemoMessage::StringTables(snapshot) => walk_snapshot(&snapshot, bound),
        DemoMessage::Packet(packet) => walk_packet(&packet, bound),
        DemoMessage::CustomDataCallbacks(cbs) => {
            walk(cbs.save_id(), bound);
        }
        DemoMessage::FullPacket(full) => {
            if let Ok(Some(snapshot)) = full.string_table() {
                walk_snapshot(&snapshot, bound);
            }
            if let Ok(Some(packet)) = full.packet() {
                walk_packet(&packet, bound);
            }
        }
        DemoMessage::SpawnGroups(groups) => {
            walk(groups.msgs(), bound);
            for msg in groups.messages().flatten() {
                assert!(msg.payload.len() <= bound);
                let _ = msg.decode();
            }
        }
        DemoMessage::Recovery(rec) => {
            let _ = rec.initial_spawn_group();
            for msg in rec.messages().flatten() {
                assert!(msg.payload.len() <= bound);
                let _ = msg.decode();
            }
        }
        _ => {}
    }
});
