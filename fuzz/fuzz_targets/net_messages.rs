//! The payload of a net message decoded as each kind the crate has a decoder for, and as one it
//! has none for (the first byte picks the kind): no input panics, nothing read lies outside the
//! input, and a repeated field never yields more elements than the input has bytes.
#![no_main]

use dotadem::kinds::{
    base_game_events, base_user_messages, dota_user_messages, net_messages, svc_messages,
    te_messages,
};
use dotadem::message::match_data::EconItem;
use dotadem::message::net::PlayerInfo;
use dotadem::{Message, MessageError};
use libfuzzer_sys::fuzz_target;

const KINDS: [u32; 25] = [
    net_messages::TICK,
    net_messages::DEBUG_OVERLAY,
    svc_messages::SERVER_INFO,
    svc_messages::CLASS_INFO,
    svc_messages::CREATE_STRING_TABLE,
    svc_messages::UPDATE_STRING_TABLE,
    svc_messages::CLEAR_ALL_STRING_TABLES,
    svc_messages::PACKET_ENTITIES,
    svc_messages::CMD_KEY_VALUES,
    svc_messages::USER_MESSAGE,
    base_game_events::SOURCE1_LEGACY_GAME_EVENT_LIST,
    base_game_events::SOURCE1_LEGACY_GAME_EVENT,
    base_game_events::SOS_START_SOUND_EVENT,
    base_game_events::SOS_SET_SOUND_EVENT_PARAMS,
    base_user_messages::PARTICLE_MANAGER,
    base_user_messages::NOTIFY_RESPONSE_FOUND,
    te_messages::EFFECT_DISPATCH,
    te_messages::EXPLOSION,
    dota_user_messages::COMBAT_LOG_DATA_HLTV,
    dota_user_messages::COMBAT_LOG_BULK_DATA,
    dota_user_messages::COMBAT_LOG_DATA,
    dota_user_messages::CHAT_EVENT,
    dota_user_messages::MATCH_METADATA,
    dota_user_messages::MATCH_DETAILS,
    dota_user_messages::WORLD_LINE,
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
    let _ = PlayerInfo::decode(payload);
    if let Ok(econ) = EconItem::decode(payload) {
        walk(econ.attribute(), bound);
        walk(econ.equipped_state(), bound);
    }
    let Ok(message) = Message::decode(kind, payload) else {
        return;
    };
    match message {
        Message::ServerInfo(info) => {
            if let Ok(Some(cfg)) = info.game_session_config() {
                if let Some(Ok(kv)) = cfg.key_values() {
                    for ev in kv {
                        if ev.is_err() {
                            break;
                        }
                    }
                }
            }
        }
        Message::CmdKeyValues(cmd) => {
            if let Some(Ok(kv)) = cmd.key_values() {
                for ev in kv {
                    if ev.is_err() {
                        break;
                    }
                }
            }
        }
        Message::DebugOverlay(dbg) => {
            walk(dbg.dimensions(), bound);
            walk(dbg.times(), bound);
            walk(dbg.strings(), bound);
        }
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
            walk(entities.cmd_recv_status(), bound);
            if let Ok(Some(nt)) = entities.non_transmitted_entities() {
                for h in nt.headers() {
                    if h.is_err() {
                        break;
                    }
                }
            }
        }
        Message::SoundEventStart(s) => {
            let _ = s.position();
            for p in s.params() {
                if p.is_err() {
                    break;
                }
            }
        }
        Message::SoundEventParams(s) => {
            let _ = s.position();
            for p in s.params() {
                if p.is_err() {
                    break;
                }
            }
        }
        Message::ParticleManager(pm) => {
            let _ = pm.create_particle();
            let _ = pm.set_scene_object_tint_and_desat();
            if let Ok(Some(ctx)) = pm.set_named_value_context() {
                walk(ctx.float_values(), bound);
                walk(ctx.vector_values(), bound);
            }
            let _ = pm.add_fan();
        }
        Message::MatchMetadata(file) => {
            if let Ok(Some(meta)) = file.metadata() {
                for team in meta.teams().flatten() {
                    walk(team.graph_net_worth(), bound);
                    for player in team.players().flatten() {
                        walk(player.items(), bound);
                        walk(player.neutral_items(), bound);
                    }
                }
            }
        }
        Message::MatchDetails(details) => {
            for player in details.players().flatten() {
                walk(player.ability_upgrades(), bound);
                walk(player.permanent_buffs(), bound);
            }
            walk(details.picks_bans(), bound);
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
