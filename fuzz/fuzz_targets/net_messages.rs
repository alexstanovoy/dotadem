//! The payload of a net message decoded as each kind the crate has a decoder for, and as one it
//! has none for (the first byte picks the kind): no input panics, nothing read lies outside the
//! input, and a repeated field never yields more elements than the input has bytes.
#![no_main]

use dotadem::kinds::{base_game_events, dota_user_messages, net_messages, svc_messages};
use dotadem::{Message, MessageError};
use libfuzzer_sys::fuzz_target;

const KINDS: [u32; 14] = [
    net_messages::TICK,
    svc_messages::SERVER_INFO,
    svc_messages::CLASS_INFO,
    svc_messages::CREATE_STRING_TABLE,
    svc_messages::UPDATE_STRING_TABLE,
    svc_messages::CLEAR_ALL_STRING_TABLES,
    svc_messages::PACKET_ENTITIES,
    svc_messages::USER_MESSAGE,
    base_game_events::SOURCE1_LEGACY_GAME_EVENT_LIST,
    base_game_events::SOURCE1_LEGACY_GAME_EVENT,
    dota_user_messages::COMBAT_LOG_DATA_HLTV,
    dota_user_messages::COMBAT_LOG_BULK_DATA,
    dota_user_messages::COMBAT_LOG_DATA,
    dota_user_messages::CHAT_EVENT,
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

fn inside(field: Option<&[u8]>, bound: usize) {
    assert!(field.map_or(0, <[u8]>::len) <= bound);
}

fuzz_target!(|data: &[u8]| {
    let Some((&selector, payload)) = data.split_first() else {
        return;
    };
    let kind = KINDS[usize::from(selector) % KINDS.len()];
    let bound = payload.len();
    let Ok(message) = Message::decode(kind, payload) else {
        return;
    };
    match message {
        Message::ClassInfo(info) => {
            let yielded = walk(info.classes(), bound);
            if let Ok(count) = info.classes().checked_len() {
                assert!(yielded <= count);
            }
        }
        Message::CreateStringTable(table) => inside(table.string_data, bound),
        Message::UpdateStringTable(table) => inside(table.string_data, bound),
        Message::PacketEntities(entities) => {
            inside(entities.entity_data, bound);
            inside(entities.serialized_entities, bound);
            walk(entities.alternate_baselines(), bound);
        }
        Message::UserMessage(user) => inside(user.msg_data, bound),
        Message::GameEventList(list) => {
            for descriptor in list.descriptors() {
                let Ok(descriptor) = descriptor else {
                    break;
                };
                walk(descriptor.keys(), bound);
            }
        }
        Message::GameEvent(event) => {
            walk(event.keys(), bound);
        }
        _ => {}
    }
});
