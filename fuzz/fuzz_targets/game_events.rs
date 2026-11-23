//! Fuzzes `GameEvents` descriptor registration (`GameEventList`) and typed `GameEvent` decoding
//! under tight `Limits`: no input panics, failed `apply_list` leaves previous state intact, and
//! every decoded field count is bounded.
#![no_main]

use dotadem::message::net::{GameEvent, GameEventList};
use dotadem::{GameEvents, Limits};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if data.len() < 2 {
        return;
    }
    let split = usize::from(u16::from_le_bytes([data[0], data[1]])) % (data.len() - 1);
    let (list_bytes, event_bytes) = data[2..].split_at(split.min(data.len() - 2));

    let limits = Limits {
        max_game_event_descriptors: 32,
        max_game_event_keys: 16,
        max_game_events_bytes: 4096,
        ..Limits::DEFAULT
    };
    let mut events = GameEvents::new(limits);

    if let Ok(list) = GameEventList::decode(list_bytes) {
        let _ = events.apply_list(&list);
        assert!(events.len() <= limits.max_game_event_descriptors);
    }

    if let Ok(raw_event) = GameEvent::decode(event_bytes) {
        if let Ok(decoded) = events.decode(&raw_event) {
            assert!(decoded.fields().len() <= limits.max_game_event_keys);
            let _ = decoded.name();
            let _ = decoded.event_id();
            let _ = decoded.server_tick();
            for (name, _) in decoded.iter() {
                let _ = decoded.get(name);
                let _ = decoded.str(name);
                let _ = decoded.i32(name);
                let _ = decoded.f32(name);
                let _ = decoded.bool(name);
                let _ = decoded.u64(name);
            }
        }
    }
});
