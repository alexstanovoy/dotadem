//! Dota 2 user messages decoded by the crate.

use crate::combat_log::CombatLogKind;

messages! { DOTA_SHARED_ENUMS in "dota_shared_enums.proto";
    /// `CMsgDOTACombatLogEntry`: one entry of the Dota 2 combat log.
    ///
    /// Delivered directly in `DOTA_UM_CombatLogDataHLTV` (554) and `DOTA_UM_CombatLogData` (468),
    /// or repeated inside `CDOTAUserMsg_CombatLogBulkData` (470).
    CombatLogEntry = "CMsgDOTACombatLogEntry" {
        optional {
            kind as "type": CombatLogKind = 1,
            target_name: u32 = 2,
            target_source_name: u32 = 3,
            attacker_name: u32 = 4,
            damage_source_name: u32 = 5,
            inflictor_name: u32 = 6,
            is_attacker_illusion: bool = 7,
            is_attacker_hero: bool = 8,
            is_target_illusion: bool = 9,
            is_target_hero: bool = 10,
            is_visible_radiant: bool = 11,
            is_visible_dire: bool = 12,
            value: u32 = 13,
            health: i32 = 14,
            timestamp: f32 = 15,
            stun_duration: f32 = 16,
            slow_duration: f32 = 17,
            is_ability_toggle_on: bool = 18,
            is_ability_toggle_off: bool = 19,
            ability_level: u32 = 20,
            location_x: f32 = 21,
            location_y: f32 = 22,
            gold_reason: u32 = 23,
            timestamp_raw: f32 = 24,
            modifier_duration: f32 = 25,
            xp_reason: u32 = 26,
            last_hits: u32 = 27,
            attacker_team: u32 = 28,
            target_team: u32 = 29,
            obs_wards_placed: u32 = 30,
            assist_player0: u32 = 31,
            assist_player1: u32 = 32,
            assist_player2: u32 = 33,
            assist_player3: u32 = 34,
            stack_count: u32 = 35,
            hidden_modifier: bool = 36,
            is_target_building: bool = 37,
            neutral_camp_type: u32 = 38,
            rune_type: u32 = 39,
            is_heal_save: bool = 41,
            is_ultimate_ability: bool = 42,
            attacker_hero_level: u32 = 43,
            target_hero_level: u32 = 44,
            xpm: u32 = 45,
            gpm: u32 = 46,
            event_location: u32 = 47,
            target_is_self: bool = 48,
            damage_type: u32 = 49,
            invisibility_modifier: bool = 50,
            damage_category: u32 = 51,
            networth: u32 = 52,
            building_type: u32 = 53,
            modifier_elapsed_duration: f32 = 54,
            silence_modifier: bool = 55,
            heal_from_lifesteal: bool = 56,
            modifier_purged: bool = 57,
            spell_evaded: bool = 58,
            motion_controller_modifier: bool = 59,
            long_range_kill: bool = 60,
            modifier_purge_ability: u32 = 61,
            modifier_purge_npc: u32 = 62,
            root_modifier: bool = 63,
            total_unit_death_count: u32 = 64,
            aura_modifier: bool = 65,
            armor_debuff_modifier: bool = 66,
            no_physical_damage_modifier: bool = 67,
            modifier_ability: u32 = 68,
            modifier_hidden: bool = 69,
            inflictor_is_stolen_ability: bool = 70,
            kill_eater_event: u32 = 71,
            unit_status_label: u32 = 72,
            spell_generated_attack: bool = 73,
            at_night_time: bool = 74,
            attacker_has_scepter: bool = 75,
            neutral_camp_team: u32 = 76,
            regenerated_health: f32 = 77,
            will_reincarnate: bool = 78,
            uses_charges: bool = 79,
            tracked_stat_id: u32 = 80,
            modifier_purged_duration: f32 = 81,
            heal_from_regen: bool = 82,
        }
        repeated {
            assist_players: i32 = 40,
        }
    }
}

messages! { DOTA_USER_MESSAGES in "dota_usermessages.proto";
    /// `DOTA_UM_CombatLogBulkData`: a batch of combat log entries.
    CombatLogBulkData = "CDOTAUserMsg_CombatLogBulkData" {
        optional {
            timestamp: f32 = 2,
            duration: f32 = 3,
            player_id: i32 = 4,
            request_time: f32 = 5,
        }
        messages {
            combat_entries: CombatLogEntry = 1,
        }
    }
}
