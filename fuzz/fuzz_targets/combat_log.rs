//! Fuzzes `CombatLogEntry` and `CombatLogBulkData` decoding across all three delivery paths
//! (`DOTA_UM_CombatLogDataHLTV`, `DOTA_UM_CombatLogBulkData`, `DOTA_UM_CombatLogData`) and
//! `assist_players` extraction under tight `Limits`: no input panics, and iteration is always
//! bounded by `Limits`.
#![no_main]

use dotadem::combat_log::{self, CombatLogNames};
use dotadem::kinds::dota_user_messages;
use dotadem::{Limits, StringTables};
use libfuzzer_sys::fuzz_target;

const KINDS: [u32; 4] = [
    dota_user_messages::COMBAT_LOG_DATA_HLTV,
    dota_user_messages::COMBAT_LOG_BULK_DATA,
    dota_user_messages::COMBAT_LOG_DATA,
    dota_user_messages::CHAT_EVENT,
];

fuzz_target!(|data: &[u8]| {
    let Some((&selector, payload)) = data.split_first() else {
        return;
    };
    let kind = KINDS[usize::from(selector) % KINDS.len()];
    let limits = Limits {
        max_combat_log_entries_per_message: 64,
        max_combat_log_assist_players: 16,
        ..Limits::DEFAULT
    };
    let tables = StringTables::new(limits);
    let names = CombatLogNames::new(&tables);

    let Ok(Some(entries)) = combat_log::decode_net_message(kind, payload, &limits) else {
        return;
    };

    let mut count = 0usize;
    for entry in entries {
        let Ok(entry) = entry else {
            break;
        };
        count += 1;
        assert!(count <= limits.max_combat_log_entries_per_message);

        let _ = entry.kind.map(|k| k.name());
        let _ = names.get(entry.attacker_name);
        let _ = names.get(entry.target_name);
        let _ = names.get(entry.inflictor_name);
        let _ = names.get(entry.damage_source_name);
        let _ = names.get(entry.target_source_name);
        if let Ok(assists) = combat_log::assist_players(&entry, &limits) {
            assert!(assists.len() <= limits.max_combat_log_assist_players);
        }
    }
});
