//! Dota 2 user messages decoded by the crate.

use crate::combat_log::CombatLogKind;
use crate::kinds::dota_user_messages as kinds;
pub use crate::kinds::{
    ability_ping_types::AbilityPingType, chat_events::ChatEventType,
    dota_unit_events::DotaUnitEventType, guild_challenge_types::GuildChallengeType,
    overhead_alerts::OverheadAlert, ping_sources::PingSource,
    projection_events::ProjectionEventType, response_fact_types::ResponseFactType,
    unit_orders::UnitOrder,
};

pub use super::dota_extra::*;
pub use super::match_data::{EconItem, MatchDetails, MatchMetadataFile};
use super::net::{Vector, Vector2D};
use super::{Fixed32, Message, MessageError, Sfixed32, Sint32};

messages! { DOTA_COMMON_MESSAGES in "dota_commonmessages.proto";
    /// Coordinates and navigation directions of a ping waypoint path.
    PingWaypointPath<'a> = "CDOTAMsg_PingWaypointPath" {
        optional { x: i32 = 1, y: i32 = 2, grid_nav_directions: &'a [u8] = 3 }
    }

    /// The location, target, and source of a map ping.
    LocationPingData<'a> = "CDOTAMsg_LocationPing" {
        optional {
            x: i32 = 1,
            y: i32 = 2,
            target: i32 = 3,
            direct_ping: bool = 4,
            ping_type as "type": u32 = 5,
            ping_source: PingSource = 6,
        }
        message { waypoint_path: PingWaypointPath = 7 }
    }

    /// The coordinates and item of an item alert.
    ItemAlertData<'a> = "CDOTAMsg_ItemAlert" {
        optional { x: i32 = 1, y: i32 = 2, item_ability_id: i32 = 3 }
    }

    /// A point on a line drawn on the map.
    MapLineData<'a> = "CDOTAMsg_MapLine" {
        optional { x: i32 = 1, y: i32 = 2, initial: bool = 3 }
    }
}

messages! { DOTA_SHARED_ENUMS in "dota_shared_enums.proto";
    /// `CMsgDOTACombatLogEntry`: one entry of the Dota 2 combat log.
    ///
    /// Delivered directly in `DOTA_UM_CombatLogDataHLTV` (554) and `DOTA_UM_CombatLogData` (468),
    /// or repeated inside `CDOTAUserMsg_CombatLogBulkData` (470).
    CombatLogEntry<'a> = "CMsgDOTACombatLogEntry" {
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
    CombatLogBulkData<'a> = "CDOTAUserMsg_CombatLogBulkData" {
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

    /// A unit order sent to spectators. Known order types are in [`crate::kinds::unit_orders`].
    SpectatorUnitOrders<'a> = "CDOTAUserMsg_SpectatorPlayerUnitOrders" {
        optional {
            entindex: i32 = 1,
            order_type: i32 = 2,
            target_index: i32 = 4,
            ability_id: i32 = 5,
            queue: bool = 7,
            sequence_number: i32 = 8,
            flags: u32 = 9,
            last_order_latency: u32 = 10,
            ping: u32 = 11,
        }
        repeated { units: i32 = 3 packed }
        message { position: Vector = 6 }
    }

    /// A numeric or visual alert displayed over a unit.
    OverheadEvent = "CDOTAUserMsg_OverheadEvent" {
        optional {
            message_type: OverheadAlert = 1,
            value: i32 = 2,
            target_player_entindex: i32 = 3,
            target_entindex: i32 = 4,
            source_player_entindex: i32 = 5,
        }
    }

    /// A projectile particle control point and its vector.
    ProjectileParticleCpData<'a> = "CDOTAUserMsg_ProjectileParticleCPData" {
        optional { control_point: i32 = 1 }
        message { vector: Vector = 2 }
    }

    /// A tracking projectile emitted from an entity.
    Projectile<'a> = "CDOTAUserMsg_TE_Projectile" {
        optional {
            source: u32 = 1,
            target: u32 = 2,
            move_speed: i32 = 3,
            source_attachment: i32 = 4,
            particle_system_handle: i64 = 5,
            dodgeable: bool = 6,
            is_attack: bool = 7,
            expire_time: f32 = 9,
            maximpacttime: f32 = 10,
            colorgemcolor: u32 as Fixed32 = 11,
            launch_tick: i32 = 12,
            handle: i32 = 13,
            additional_particle_system_handle: i64 = 16,
            original_move_speed: i32 = 17,
            ability: u32 = 18,
            target_projectile_handle: i32 = 19,
        }
        message { target_loc: Vector = 14 }
        messages { particle_cp_data: ProjectileParticleCpData = 15 }
    }

    /// A tracking projectile with an explicit source location.
    ProjectileLoc<'a> = "CDOTAUserMsg_TE_ProjectileLoc" {
        optional {
            target: u32 = 2,
            move_speed: i32 = 3,
            particle_system_handle: i64 = 4,
            dodgeable: bool = 5,
            is_attack: bool = 6,
            expire_time: f32 = 9,
            colorgemcolor: u32 as Fixed32 = 11,
            launch_tick: i32 = 12,
            handle: i32 = 13,
            source: u32 = 14,
            source_attachment: i32 = 15,
            additional_particle_system_handle: i64 = 17,
            original_move_speed: i32 = 18,
        }
        message { source_loc: Vector = 1, target_loc: Vector = 10 }
        messages { particle_cp_data: ProjectileParticleCpData = 16 }
    }

    /// Destruction of a tracking projectile.
    DestroyTrackingProjectile = "CDOTAUserMsg_TE_DestroyProjectile" {
        optional { handle: i32 = 1 => 0 }
    }

    /// Disjoints tracking projectiles targeting an entity.
    DodgeTrackingProjectiles = "CDOTAUserMsg_DodgeTrackingProjectiles" {
        optional { entindex: i32 = 1 => -1, attacks_only: bool = 2 => false }
    }

    /// Creation of a linear projectile.
    CreateLinearProjectile<'a> = "CDOTAUserMsg_CreateLinearProjectile" {
        optional {
            entindex: i32 = 4,
            particle_index: u64 = 5,
            handle: i32 = 6,
            max_speed: f32 = 8,
            fow_radius: f32 = 9,
            sticky_fow_reveal: bool = 10,
            distance: f32 = 11,
            colorgemcolor: u32 as Fixed32 = 12,
        }
        message { origin: Vector = 1, velocity: Vector2D = 2, acceleration: Vector2D = 7 }
        messages { particle_cp_data: ProjectileParticleCpData = 13 }
    }

    /// Destruction of a linear projectile.
    DestroyLinearProjectile = "CDOTAUserMsg_DestroyLinearProjectile" {
        optional { handle: i32 = 1 }
    }

    /// A control point update for a linear projectile.
    UpdateLinearProjectileCpData<'a> = "CDOTAUserMsg_UpdateLinearProjectileCPData" {
        optional { handle: i32 = 1, control_point: i32 = 2 }
        message { vector: Vector = 3 }
    }

    /// Starts or changes a unit animation.
    UnitAnimationStart = "CDOTAUserMsg_TE_UnitAnimation" {
        optional {
            entity: u32 = 1,
            sequence_variant: i32 = 2,
            playbackrate: f32 = 3,
            castpoint: f32 = 4,
            animation_type as "type": i32 = 5,
            activity: i32 = 6,
            lag_compensation_time: f32 = 7,
        }
    }

    /// Ends a unit animation.
    UnitAnimationEnd = "CDOTAUserMsg_TE_UnitAnimationEnd" {
        optional { entity: u32 = 1, snap: bool = 2 }
    }

    /// Blood impact on an entity.
    BloodImpact = "CDOTAUserMsg_TE_DotaBloodImpact" {
        optional { entity: u32 = 1, scale: f32 = 2, xnormal: f32 = 3, ynormal: f32 = 4 }
    }

    /// A structured chat event.
    ChatEvent = "CDOTAUserMsg_ChatEvent" {
        optional {
            event_type as "type": ChatEventType = 1,
            value: u32 = 2,
            playerid_1: i32 as Sint32 = 3,
            playerid_2: i32 as Sint32 = 4,
            playerid_3: i32 as Sint32 = 5,
            playerid_4: i32 as Sint32 = 6,
            playerid_5: i32 as Sint32 = 7,
            playerid_6: i32 as Sint32 = 8,
            value2: u32 = 9,
            value3: u32 = 10,
            time: f32 = 11,
        }
    }

    /// A change to a named shared cooldown.
    SharedCooldown<'a> = "CDOTAUserMsg_SharedCooldown" {
        optional { entindex: i32 = 1, name: &'a str = 2, cooldown: f32 = 3, name_index: i32 = 4 }
    }

    /// A player's ping on the map.
    LocationPing<'a> = "CDOTAUserMsg_LocationPing" {
        optional { player_id: i32 = 1 }
        message { location_ping: LocationPingData = 2 }
    }

    /// A player's map drawing.
    MapLine<'a> = "CDOTAUserMsg_MapLine" {
        optional { player_id: i32 = 1 }
        message { mapline: MapLineData = 2 }
    }

    /// A player click sent to spectators.
    SpectatorPlayerClick = "CDOTAUserMsg_SpectatorPlayerClick" {
        optional { entindex: i32 = 1, order_type: i32 = 2, target_index: i32 = 3 }
    }

    /// A player's alert about an item.
    ItemAlert<'a> = "CDOTAUserMsg_ItemAlert" {
        optional { player_id: i32 = 1 }
        message { item_alert: ItemAlertData = 2 }
    }

    /// A message sent through the chat wheel.
    ChatWheel = "CDOTAUserMsg_ChatWheel" {
        optional {
            chat_message_id: u32 = 1,
            player_id: i32 = 2,
            account_id: u32 = 3,
            param_hero_id: i32 = 4,
            emoticon_id: u32 = 5,
        }
    }

    /// A player's ping about an ability or item.
    AbilityPing = "CDOTAUserMsg_AbilityPing" {
        optional {
            player_id: i32 = 1,
            ability_id: i32 = 2,
            ping_type as "type": AbilityPingType = 3,
            cooldown_seconds: u32 = 4,
            level: u32 = 5,
            passive: bool = 6,
            mana_needed: u32 = 7,
            entity_id: u32 = 8,
            primary_charges: i32 = 9,
            secondary_charges: i32 = 10,
            ctrl_held: bool = 12,
            reclaim_time: f32 = 13,
            owner_entity: i32 = 14,
        }
    }

    /// An alert about a planned item purchase.
    WillPurchaseAlert = "CDOTAUserMsg_WillPurchaseAlert" {
        optional {
            item_ability_id: i32 = 1,
            player_id: i32 = 2,
            gold_remaining: u32 = 3,
            suggestion_player_id: i32 = 4,
        }
    }

    /// An alert about a player's buyback state.
    BuyBackStateAlert = "CDOTAUserMsg_BuyBackStateAlert" {
        optional { player_id: i32 = 1 }
    }

    /// An alert about the team's glyph.
    GlyphAlert = "CDOTAUserMsg_GlyphAlert" {
        optional { player_id: i32 = 1, negative: bool = 2 }
    }

    /// An item sale.
    ItemSold = "CDOTAUserMsg_ItemSold" {
        optional { item_ability_id: i32 = 1 }
    }

    /// An alert about the team's scan.
    RadarAlert = "CDOTAUserMsg_RadarAlert" {
        optional { player_id: i32 = 1, negative: bool = 2 }
    }

    /// A neutral item and its enhancement.
    FoundNeutralItem = "CDOTAUserMsg_FoundNeutralItem" {
        optional {
            player_id: i32 = 1,
            item_ability_id: i32 = 2,
            item_tier: u32 = 3,
            tier_item_count: u32 = 4,
            enhancement_ability_id: i32 = 5,
            enhancement_level: i32 = 6,
            trinket_level: i32 = 7,
        }
    }

    /// A text message sent to a chat channel.
    ChatMessage<'a> = "CDOTAUserMsg_ChatMessage" {
        optional { source_player_id: i32 = 1, channel_type: u32 = 2, message_text: &'a str = 3 }
    }

    /// A float interval inside `CDOTAUserMsg_UnitEvent.Speech`.
    UnitEventInterval<'a> = "CDOTAUserMsg_UnitEvent.Interval" {
        optional { start: f32 = 1, range: f32 = 2 }
    }

    /// Speech payload of `DOTA_UM_UnitEvent`.
    UnitEventSpeech<'a> = "CDOTAUserMsg_UnitEvent.Speech" {
        optional {
            speech_concept: i32 = 1,
            response: &'a str = 2,
            recipient_type: i32 = 3,
            muteable: bool = 5,
            flags: u32 = 7,
            response_type: i32 = 8,
            speech_target_entity_index: i32 = 9,
        }
        message { predelay: UnitEventInterval = 6 }
    }

    /// Speech mute payload of `DOTA_UM_UnitEvent`.
    UnitEventSpeechMute<'a> = "CDOTAUserMsg_UnitEvent.SpeechMute" {
        optional { delay: f32 = 1 }
    }

    /// Add-gesture payload of `DOTA_UM_UnitEvent`.
    UnitEventAddGesture<'a> = "CDOTAUserMsg_UnitEvent.AddGesture" {
        optional {
            activity: i32 = 1,
            slot: i32 = 2,
            fade_in: f32 = 3,
            fade_out: f32 = 4,
            playback_rate: f32 = 5,
            sequence_variant: i32 = 6,
        }
    }

    /// Remove-gesture payload of `DOTA_UM_UnitEvent`.
    UnitEventRemoveGesture<'a> = "CDOTAUserMsg_UnitEvent.RemoveGesture" {
        optional { activity: i32 = 1 }
    }

    /// Blood-impact payload of `DOTA_UM_UnitEvent`.
    UnitEventBloodImpact<'a> = "CDOTAUserMsg_UnitEvent.BloodImpact" {
        optional { scale: i32 = 1, x_normal: i32 = 2, y_normal: i32 = 3 }
    }

    /// Fade-gesture payload of `DOTA_UM_UnitEvent`.
    UnitEventFadeGesture<'a> = "CDOTAUserMsg_UnitEvent.FadeGesture" {
        optional { activity: i32 = 1 }
    }

    /// A single response-rule fact inside `CDOTAResponseQuerySerialized`.
    ResponseQueryFact<'a> = "CDOTAResponseQuerySerialized.Fact" {
        optional {
            key: i32 = 1,
            valtype: ResponseFactType = 2,
            val_numeric: f32 = 3,
            val_string: &'a str = 4,
            val_stringtable_index: i32 = 5,
            val_int_numeric: i32 as Sint32 = 6,
        }
    }

    /// Serialized response query attached to client-side speech matching.
    ResponseQuerySerialized<'a> = "CDOTAResponseQuerySerialized" {
        messages { facts: ResponseQueryFact = 1 }
    }

    /// Client-side speech match payload of `DOTA_UM_UnitEvent`.
    SpeechMatchOnClient<'a> = "CDOTASpeechMatchOnClient" {
        optional {
            speech_concept: i32 = 1,
            recipient_type: i32 = 2,
            randomseed: i32 as Sfixed32 = 4,
        }
        message { responsequery: ResponseQuerySerialized = 3 }
    }

    /// `DOTA_UM_UnitEvent`: unit speech, gesture, and blood-impact notifications.
    UnitEvent<'a> = "CDOTAUserMsg_UnitEvent" {
        optional {
            msg_type: DotaUnitEventType = 1,
            entity_index: i32 = 2,
        }
        message {
            speech: UnitEventSpeech = 3,
            speech_mute: UnitEventSpeechMute = 4,
            add_gesture: UnitEventAddGesture = 5,
            remove_gesture: UnitEventRemoveGesture = 6,
            blood_impact: UnitEventBloodImpact = 7,
            fade_gesture: UnitEventFadeGesture = 8,
            speech_match_on_client: SpeechMatchOnClient = 9,
        }
    }

    /// `DOTA_UM_MinimapEvent`: minimap event indicator.
    MinimapEvent = "CDOTAUserMsg_MinimapEvent" {
        optional {
            event_type: i32 = 1,
            entity_handle: u32 = 2,
            x: i32 = 3,
            y: i32 = 4,
            duration: i32 = 5,
            target_entity_handle: u32 = 6,
        }
    }

    /// `DOTA_UM_GamerulesStateChanged`: transition of the Dota 2 game-rules state machine.
    GamerulesStateChanged = "CDOTAUserMsg_GamerulesStateChanged" {
        optional { state: u32 = 1 }
    }

    /// `DOTA_UM_SendRoshanPopup`: Roshan Aegis reclaim or spawn popup.
    SendRoshanPopup = "CDOTAUserMsg_SendRoshanPopup" {
        optional { reclaimed: bool = 1, gametime: i32 = 2 }
    }

    /// `DOTA_UM_AbilitySteal`: Rubick Spell Steal notification.
    AbilitySteal = "CDOTAUserMsg_AbilitySteal" {
        optional { player_id: i32 = 1, ability_id: i32 = 2, ability_level: u32 = 3 }
    }

    /// An item lost when a courier is killed.
    CourierLostItem<'a> = "CDOTAUserMsg_CourierKilledAlert.LostItem" {
        optional { item_ability_id: i32 = 1, quantity: u32 = 2 }
    }

    /// `DOTA_UM_CourierKilledAlert`: notification that a team's courier was killed.
    CourierKilledAlert<'a> = "CDOTAUserMsg_CourierKilledAlert" {
        optional {
            team: u32 = 1,
            gold_value: u32 = 2,
            entity_handle: u32 = 3,
            timestamp: i32 = 4,
            killer_player_id: i32 = 6,
            owning_player_id: i32 = 7,
        }
        messages { lost_items: CourierLostItem = 5 }
    }

    /// `DOTA_UM_ProjectionAbility`: stage/broadcast ability projection event.
    ProjectionAbility<'a> = "CDOTAUserMsg_ProjectionAbility" {
        optional {
            ability_id: i32 = 1,
            caster_ent_index: i32 = 2,
            caster_team: i32 = 3,
            channel_end: bool = 4,
            track_caster_only: bool = 6,
            end_time: f32 = 7,
            victim_ent_index: i32 = 8,
        }
        message { origin: Vector = 5 }
    }

    /// `DOTA_UM_ProjectionEvent`: stage/broadcast match milestone event.
    ProjectionEvent = "CDOTAUserMsg_ProjectionEvent" {
        optional { event_id: ProjectionEventType = 1, team: u32 = 2 }
    }

    /// `DOTA_UM_SelectPenaltyGold`: draft pick-timeout gold penalty.
    SelectPenaltyGold = "CDOTAUserMsg_SelectPenaltyGold" {
        optional { player_id: i32 = 1, cost: i32 as Sint32 = 2 }
    }

    /// `DOTA_UM_TeamCaptainChanged`: Captain's Mode team captain assignment.
    TeamCaptainChanged = "CDOTAUserMessage_TeamCaptainChanged" {
        optional { team: u32 = 1, captain_player_id: i32 = 2 }
    }

    /// `DOTA_UM_HeroRelicProgress`: hero relic progress update.
    HeroRelicProgress = "CDOTAUserMsg_HeroRelicProgress" {
        optional {
            hero_relic_type: u32 = 1,
            value: u32 = 2,
            ehandle: u32 = 3,
            event_id: u32 = 4,
            value_display: f32 = 5,
        }
    }

    /// `DOTA_UM_DamageReport`: damage report broadcast.
    DamageReport = "CDOTAUserMsg_DamageReport" {
        optional {
            player_id: i32 = 1,
            target_hero_id: i32 = 2,
            source_hero_id: i32 = 3,
            damage_amount: i32 = 4,
            broadcast: bool = 5,
        }
    }

    /// `DOTA_UM_SalutePlayer`: in-game player tip/salute.
    SalutePlayer<'a> = "CDOTAUserMsg_SalutePlayer" {
        optional {
            source_player_id: i32 = 1,
            target_player_id: i32 = 2,
            tip_amount: u32 = 3,
            event_id: u32 = 4,
            custom_tip_style: &'a str = 5,
            num_recent_tips: u32 = 6,
        }
    }

    /// `DOTA_UM_TipAlert`: text tip alert.
    TipAlert<'a> = "CDOTAUserMsg_TipAlert" {
        optional { player_id: i32 = 1, tip_text: &'a str = 2 }
    }

    /// `DOTA_UM_MarsArenaOfBloodAttack`: Mars Arena of Blood wall attack.
    MarsArenaOfBloodAttack = "CDOTAUserMsg_MarsArenaOfBloodAttack" {
        optional { source_ehandle: u32 = 1, target_ehandle: u32 = 2, warrior_index: i32 = 3 }
    }

    /// `DOTA_UM_HighFiveLeftHanging`: unanswered high-five notification.
    HighFiveLeftHanging = "CDOTAUserMsg_HighFiveLeftHanging" {
        optional { player_id: i32 = 1 }
    }

    /// `DOTA_UM_HighFiveCompleted`: completed high-five notification.
    HighFiveCompleted = "CDOTAUserMsg_HighFiveCompleted" {
        optional {
            player_id_1: i32 = 1,
            player_id_2: i32 = 2,
            special_high_five: bool = 3,
            special_entindex: i32 = 4,
        }
    }

    /// `DOTA_UM_OutpostCaptured`: outpost capture event.
    OutpostCaptured = "CDOTAUserMsg_OutpostCaptured" {
        optional { outpost_entindex: i32 = 1, team_id: u32 = 2 }
    }

    /// `DOTA_UM_OutpostGrantedXP`: outpost periodic XP grant.
    OutpostGrantedXp = "CDOTAUserMsg_OutpostGrantedXP" {
        optional { team_id: u32 = 1, xp_amount: u32 = 2 }
    }

    /// Per-player guild challenge progress entry.
    GuildChallengePlayerProgress<'a> = "CDOTAUserMsg_GuildChallenge_Progress.PlayerProgress" {
        optional { player_id: i32 = 1, progress: u32 = 6 }
    }

    /// `DOTA_UM_GuildChallenge_Progress`: guild challenge progress update.
    GuildChallengeProgress<'a> = "CDOTAUserMsg_GuildChallenge_Progress" {
        optional {
            guild_id: u32 = 2,
            challenge_instance_id: u32 = 3,
            challenge_parameter: u32 = 4,
            challenge_type: GuildChallengeType = 5,
            challenge_progress_at_start: u32 = 7,
            complete: bool = 8,
        }
        messages { player_progress: GuildChallengePlayerProgress = 1 }
    }

    /// `DOTA_UM_MutedPlayers`: players muted for text or voice.
    MutedPlayers<'a> = "CDOTAUserMsg_MutedPlayers" {
        repeated {
            text_muted_player_ids: i32 = 1,
            voice_muted_player_ids: i32 = 2,
        }
    }

    /// `DOTA_UM_KillEffect`: kill effect trigger.
    KillEffect = "CDOTAUserMsg_KillEffect" {
        optional { victim_ent_index: i32 = 1, killer_player_id: i32 = 2 }
    }

    /// `DOTA_UM_NevermoreRequiem`: Shadow Fiend Requiem of Souls release.
    NevermoreRequiem<'a> = "CDOTAUserMsg_NevermoreRequiem" {
        optional { entity_handle: u32 = 1, lines: i32 = 2, reverse: bool = 4 }
        message { origin: Vector = 3 }
    }

    /// `DOTA_UM_GlobalLightColor`: global lighting color transition.
    GlobalLightColor = "CDOTAUserMsg_GlobalLightColor" {
        optional { color: u32 = 1, duration: f32 = 2 }
    }

    /// `DOTA_UM_GlobalLightDirection`: global lighting direction transition.
    GlobalLightDirection<'a> = "CDOTAUserMsg_GlobalLightDirection" {
        optional { duration: f32 = 2 }
        message { direction: Vector = 1 }
    }

    /// `DOTA_UM_BotChat`: bot chat line.
    BotChat<'a> = "CDOTAUserMsg_BotChat" {
        optional {
            player_id: i32 = 1,
            message: &'a str = 3,
            target: &'a str = 4,
            team_only: bool = 5,
        }
    }
}

impl SpectatorUnitOrders<'_> {
    /// The typed unit order opcode, preserving unknown numeric values on the wire.
    #[must_use]
    pub fn order(&self) -> Option<UnitOrder> {
        self.order_type.map(UnitOrder)
    }
}

/// A tracking projectile launch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrackingProjectile<'a> {
    /// `TE_Projectile`.
    Entity(Projectile<'a>),
    /// `TE_ProjectileLoc`.
    Location(ProjectileLoc<'a>),
}

/// A linear projectile change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LinearProjectile<'a> {
    /// Create a projectile.
    Create(CreateLinearProjectile<'a>),
    /// Destroy a projectile.
    Destroy(DestroyLinearProjectile),
    /// Update a particle control point.
    UpdateCpData(UpdateLinearProjectileCpData<'a>),
}

/// A unit animation change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UnitAnimation {
    /// Start or change an animation.
    Start(UnitAnimationStart),
    /// End an animation.
    End(UnitAnimationEnd),
}

pub(super) fn decode_message(kind: u32, payload: &[u8]) -> Result<Message<'_>, MessageError> {
    Ok(match kind {
        kinds::SPECTATOR_PLAYER_UNIT_ORDERS => {
            Message::SpectatorUnitOrders(SpectatorUnitOrders::decode(payload)?)
        }
        kinds::OVERHEAD_EVENT => Message::OverheadEvent(OverheadEvent::decode(payload)?),
        kinds::TE_PROJECTILE => {
            Message::TrackingProjectile(TrackingProjectile::Entity(Projectile::decode(payload)?))
        }
        kinds::TE_PROJECTILE_LOC => Message::TrackingProjectile(TrackingProjectile::Location(
            ProjectileLoc::decode(payload)?,
        )),
        kinds::TE_DESTROY_PROJECTILE => Message::DestroyTrackingProjectile {
            handle: DestroyTrackingProjectile::decode(payload)?.handle,
        },
        kinds::DODGE_TRACKING_PROJECTILES => {
            let DodgeTrackingProjectiles {
                entindex,
                attacks_only,
            } = DodgeTrackingProjectiles::decode(payload)?;
            Message::DodgeTrackingProjectiles {
                entindex,
                attacks_only,
            }
        }
        kinds::CREATE_LINEAR_PROJECTILE => Message::LinearProjectile(LinearProjectile::Create(
            CreateLinearProjectile::decode(payload)?,
        )),
        kinds::DESTROY_LINEAR_PROJECTILE => Message::LinearProjectile(LinearProjectile::Destroy(
            DestroyLinearProjectile::decode(payload)?,
        )),
        kinds::UPDATE_LINEAR_PROJECTILE_CP_DATA => Message::LinearProjectile(
            LinearProjectile::UpdateCpData(UpdateLinearProjectileCpData::decode(payload)?),
        ),
        kinds::TE_UNIT_ANIMATION => {
            Message::UnitAnimation(UnitAnimation::Start(UnitAnimationStart::decode(payload)?))
        }
        kinds::TE_UNIT_ANIMATION_END => {
            Message::UnitAnimation(UnitAnimation::End(UnitAnimationEnd::decode(payload)?))
        }
        kinds::TE_DOTA_BLOOD_IMPACT => Message::BloodImpact(BloodImpact::decode(payload)?),
        kinds::CHAT_EVENT => Message::ChatEvent(ChatEvent::decode(payload)?),
        kinds::SHARED_COOLDOWN => Message::SharedCooldown(SharedCooldown::decode(payload)?),
        kinds::LOCATION_PING => Message::LocationPing(LocationPing::decode(payload)?),
        kinds::MAP_LINE => Message::MapLine(MapLine::decode(payload)?),
        kinds::SPECTATOR_PLAYER_CLICK => {
            Message::SpectatorPlayerClick(SpectatorPlayerClick::decode(payload)?)
        }
        kinds::ITEM_ALERT => Message::ItemAlert(ItemAlert::decode(payload)?),
        kinds::CHAT_WHEEL => Message::ChatWheel(ChatWheel::decode(payload)?),
        kinds::ABILITY_PING => Message::AbilityPing(AbilityPing::decode(payload)?),
        kinds::WILL_PURCHASE_ALERT => {
            Message::WillPurchaseAlert(WillPurchaseAlert::decode(payload)?)
        }
        kinds::BUY_BACK_STATE_ALERT => {
            Message::BuyBackStateAlert(BuyBackStateAlert::decode(payload)?)
        }
        kinds::GLYPH_ALERT => Message::GlyphAlert(GlyphAlert::decode(payload)?),
        kinds::ITEM_SOLD => Message::ItemSold(ItemSold::decode(payload)?),
        kinds::RADAR_ALERT => Message::RadarAlert(RadarAlert::decode(payload)?),
        kinds::FOUND_NEUTRAL_ITEM => Message::FoundNeutralItem(FoundNeutralItem::decode(payload)?),
        kinds::CHAT_MESSAGE => Message::ChatMessage(ChatMessage::decode(payload)?),
        kinds::COMBAT_LOG_DATA_HLTV | kinds::COMBAT_LOG_DATA => {
            Message::CombatLogEntry(CombatLogEntry::decode(payload)?)
        }
        kinds::COMBAT_LOG_BULK_DATA => {
            Message::CombatLogBulkData(CombatLogBulkData::decode(payload)?)
        }
        kinds::UNIT_EVENT => Message::UnitEvent(UnitEvent::decode(payload)?),
        kinds::MINIMAP_EVENT => Message::MinimapEvent(MinimapEvent::decode(payload)?),
        kinds::GAMERULES_STATE_CHANGED => {
            Message::GamerulesStateChanged(GamerulesStateChanged::decode(payload)?)
        }
        kinds::SEND_ROSHAN_POPUP => Message::SendRoshanPopup(SendRoshanPopup::decode(payload)?),
        kinds::ABILITY_STEAL => Message::AbilitySteal(AbilitySteal::decode(payload)?),
        kinds::COURIER_KILLED_ALERT => {
            Message::CourierKilledAlert(CourierKilledAlert::decode(payload)?)
        }
        kinds::PROJECTION_ABILITY => {
            Message::ProjectionAbility(ProjectionAbility::decode(payload)?)
        }
        kinds::PROJECTION_EVENT => Message::ProjectionEvent(ProjectionEvent::decode(payload)?),
        kinds::SELECT_PENALTY_GOLD => {
            Message::SelectPenaltyGold(SelectPenaltyGold::decode(payload)?)
        }
        kinds::TEAM_CAPTAIN_CHANGED => {
            Message::TeamCaptainChanged(TeamCaptainChanged::decode(payload)?)
        }
        kinds::HERO_RELIC_PROGRESS => {
            Message::HeroRelicProgress(HeroRelicProgress::decode(payload)?)
        }
        kinds::DAMAGE_REPORT => Message::DamageReport(DamageReport::decode(payload)?),
        kinds::SALUTE_PLAYER => Message::SalutePlayer(SalutePlayer::decode(payload)?),
        kinds::TIP_ALERT => Message::TipAlert(TipAlert::decode(payload)?),
        kinds::MARS_ARENA_OF_BLOOD_ATTACK => {
            Message::MarsArenaOfBloodAttack(MarsArenaOfBloodAttack::decode(payload)?)
        }
        kinds::HIGH_FIVE_LEFT_HANGING => {
            Message::HighFiveLeftHanging(HighFiveLeftHanging::decode(payload)?)
        }
        kinds::HIGH_FIVE_COMPLETED => {
            Message::HighFiveCompleted(HighFiveCompleted::decode(payload)?)
        }
        kinds::OUTPOST_CAPTURED => Message::OutpostCaptured(OutpostCaptured::decode(payload)?),
        kinds::OUTPOST_GRANTED_XP => Message::OutpostGrantedXp(OutpostGrantedXp::decode(payload)?),
        kinds::GUILD_CHALLENGE_PROGRESS => {
            Message::GuildChallengeProgress(GuildChallengeProgress::decode(payload)?)
        }
        kinds::MUTED_PLAYERS => Message::MutedPlayers(MutedPlayers::decode(payload)?),
        kinds::KILL_EFFECT => Message::KillEffect(KillEffect::decode(payload)?),
        kinds::NEVERMORE_REQUIEM => Message::NevermoreRequiem(NevermoreRequiem::decode(payload)?),
        kinds::GLOBAL_LIGHT_COLOR => Message::GlobalLightColor(GlobalLightColor::decode(payload)?),
        kinds::GLOBAL_LIGHT_DIRECTION => {
            Message::GlobalLightDirection(GlobalLightDirection::decode(payload)?)
        }
        kinds::BOT_CHAT => Message::BotChat(BotChat::decode(payload)?),
        kinds::MATCH_METADATA => Message::MatchMetadata(MatchMetadataFile::decode(payload)?),
        kinds::MATCH_DETAILS => Message::MatchDetails(MatchDetails::decode(payload)?),
        other => return super::dota_extra::decode_message(other, payload),
    })
}
