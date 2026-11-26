//! Dota 2 user messages decoded by the crate.

use crate::combat_log::CombatLogKind;
use crate::kinds::dota_user_messages as kinds;
pub use crate::kinds::{chat_events::ChatEventType, overhead_alerts::OverheadAlert};

use super::net::{Vector, Vector2D};
use super::{Fixed32, Message, MessageError, Sint32};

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
        other => Message::Other(other),
    })
}
