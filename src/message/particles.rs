//! Particle manager user messages.

pub use crate::kinds::particle_messages::ParticleMessageType;

use super::Fixed64;
use super::net::{QAngle, Quaternion, Vector};

messages! { USER_MESSAGES in "usermessages.proto";
    /// A particle manager event. The submessage for an operation is decoded by its accessor.
    ParticleManager<'a> = "CUserMsg_ParticleManager" {
        optional { event_type as "type": ParticleMessageType = 1, index: u32 = 2 }
        lazy {
            release_particle_index: ReleaseParticleIndex = 3,
            create_particle: CreateParticle = 4,
            destroy_particle: DestroyParticle = 5,
            destroy_particle_involving: DestroyParticleInvolving = 6,
            update_particle: UpdateParticle = 7,
            update_particle_fwd: UpdateParticleFwd = 8,
            update_particle_orient: UpdateParticleOrient = 9,
            update_particle_fallback: UpdateParticleFallback = 10,
            update_particle_offset: UpdateParticleOffset = 11,
            update_particle_ent: UpdateParticleEnt = 12,
            update_particle_should_draw: UpdateParticleShouldDraw = 14,
            update_particle_set_frozen: UpdateParticleSetFrozen = 15,
            change_control_point_attachment: ChangeControlPointAttachment = 16,
            update_entity_position: UpdateEntityPosition = 17,
            set_particle_fow_properties: SetParticleFowProperties = 18,
            set_particle_text: SetParticleText = 19,
            set_particle_should_check_fow: SetParticleShouldCheckFow = 20,
            set_control_point_model: SetControlPointModel = 21,
            set_control_point_snapshot: SetControlPointSnapshot = 22,
            set_texture_attribute: SetTextureAttribute = 23,
            destroy_particle_named: DestroyParticleNamed = 26,
            update_particle_transform: UpdateParticleTransform = 30,
            set_override_texture: SetOverrideTexture = 44,
        }
    }

    /// `CUserMsg_ParticleManager.ReleaseParticleIndex`.
    ReleaseParticleIndex<'a> = "CUserMsg_ParticleManager.ReleaseParticleIndex" {}

    /// `CUserMsg_ParticleManager.CreateParticle`.
    CreateParticle<'a> = "CUserMsg_ParticleManager.CreateParticle" {
        optional {
            particle_name_index: u64 as Fixed64 = 1,
            attach_type: i32 = 2,
            entity_handle: u32 = 3,
            entity_handle_for_modifiers: u32 = 4,
            apply_voice_ban_rules: bool = 5,
            team_behavior: i32 = 6,
            control_point_configuration: &'a str = 7,
            cluster: bool = 8,
            endcap_time: f32 = 9,
        }
        message { aggregation_position: Vector = 10 }
    }

    /// `CUserMsg_ParticleManager.DestroyParticle`.
    DestroyParticle<'a> = "CUserMsg_ParticleManager.DestroyParticle" {
        optional { destroy_immediately: bool = 1 }
    }

    /// `CUserMsg_ParticleManager.DestroyParticleInvolving`.
    DestroyParticleInvolving<'a> = "CUserMsg_ParticleManager.DestroyParticleInvolving" {
        optional {
            destroy_immediately: bool = 1,
            entity_handle: u32 = 3,
        }
    }

    /// `CUserMsg_ParticleManager.UpdateParticle_OBSOLETE`.
    UpdateParticle<'a> = "CUserMsg_ParticleManager.UpdateParticle_OBSOLETE" {
        optional { control_point: i32 = 1 }
        message { position: Vector = 2 }
    }

    /// `CUserMsg_ParticleManager.UpdateParticleFwd_OBSOLETE`.
    UpdateParticleFwd<'a> = "CUserMsg_ParticleManager.UpdateParticleFwd_OBSOLETE" {
        optional { control_point: i32 = 1 }
        message { forward: Vector = 2 }
    }

    /// `CUserMsg_ParticleManager.UpdateParticleOrient_OBSOLETE`.
    UpdateParticleOrient<'a> = "CUserMsg_ParticleManager.UpdateParticleOrient_OBSOLETE" {
        optional { control_point: i32 = 1 }
        message {
            forward: Vector = 2,
            deprecated_right: Vector = 3,
            up: Vector = 4,
            left: Vector = 5,
        }
    }

    /// `CUserMsg_ParticleManager.UpdateParticleFallback`.
    UpdateParticleFallback<'a> = "CUserMsg_ParticleManager.UpdateParticleFallback" {
        optional { control_point: i32 = 1 }
        message { position: Vector = 2 }
    }

    /// `CUserMsg_ParticleManager.UpdateParticleOffset`.
    UpdateParticleOffset<'a> = "CUserMsg_ParticleManager.UpdateParticleOffset" {
        optional { control_point: i32 = 1 }
        message {
            origin_offset: Vector = 2,
            angle_offset: QAngle = 3,
        }
    }

    /// `CUserMsg_ParticleManager.UpdateParticleEnt`.
    UpdateParticleEnt<'a> = "CUserMsg_ParticleManager.UpdateParticleEnt" {
        optional {
            control_point: i32 = 1,
            entity_handle: u32 = 2,
            attach_type: i32 = 3,
            attachment: i32 = 4,
            include_wearables: bool = 6,
        }
        message {
            fallback_position: Vector = 5,
            offset_position: Vector = 7,
            offset_angles: QAngle = 8,
        }
    }

    /// `CUserMsg_ParticleManager.ChangeControlPointAttachment`.
    ChangeControlPointAttachment<'a> = "CUserMsg_ParticleManager.ChangeControlPointAttachment" {
        optional {
            attachment_old: i32 = 1,
            attachment_new: i32 = 2,
            entity_handle: u32 = 3,
        }
    }

    /// `CUserMsg_ParticleManager.UpdateEntityPosition`.
    UpdateEntityPosition<'a> = "CUserMsg_ParticleManager.UpdateEntityPosition" {
        optional { entity_handle: u32 = 1 }
        message { position: Vector = 2 }
    }

    /// `CUserMsg_ParticleManager.SetParticleFoWProperties`.
    SetParticleFowProperties<'a> = "CUserMsg_ParticleManager.SetParticleFoWProperties" {
        optional {
            fow_control_point: i32 = 1,
            fow_control_point2: i32 = 2,
            fow_radius: f32 = 3,
        }
    }

    /// `CUserMsg_ParticleManager.SetParticleShouldCheckFoW`.
    SetParticleShouldCheckFow<'a> = "CUserMsg_ParticleManager.SetParticleShouldCheckFoW" {
        optional { check_fow: bool = 1 }
    }

    /// `CUserMsg_ParticleManager.SetControlPointModel`.
    SetControlPointModel<'a> = "CUserMsg_ParticleManager.SetControlPointModel" {
        optional {
            control_point: i32 = 1,
            model_name: &'a str = 2,
        }
    }

    /// `CUserMsg_ParticleManager.SetControlPointSnapshot`.
    SetControlPointSnapshot<'a> = "CUserMsg_ParticleManager.SetControlPointSnapshot" {
        optional {
            control_point: i32 = 1,
            snapshot_name: &'a str = 2,
        }
    }

    /// `CUserMsg_ParticleManager.SetTextureAttribute`.
    SetTextureAttribute<'a> = "CUserMsg_ParticleManager.SetTextureAttribute" {
        optional {
            attribute_name: &'a str = 1,
            texture_name: &'a str = 2,
        }
    }

    /// `CUserMsg_ParticleManager.DestroyParticleNamed`.
    DestroyParticleNamed<'a> = "CUserMsg_ParticleManager.DestroyParticleNamed" {
        optional {
            particle_name_index: u64 as Fixed64 = 1,
            entity_handle: u32 = 2,
            destroy_immediately: bool = 3,
            play_endcap: bool = 4,
        }
    }

    /// `CUserMsg_ParticleManager.UpdateParticleTransform`.
    UpdateParticleTransform<'a> = "CUserMsg_ParticleManager.UpdateParticleTransform" {
        optional {
            control_point: i32 = 1,
            interpolation_interval: f32 = 4,
        }
        message {
            position: Vector = 2,
            orientation: Quaternion = 3,
        }
    }

    /// `CUserMsg_ParticleManager.UpdateParticleShouldDraw`.
    UpdateParticleShouldDraw<'a> = "CUserMsg_ParticleManager.UpdateParticleShouldDraw" {
        optional { should_draw: bool = 1 }
    }

    /// `CUserMsg_ParticleManager.UpdateParticleSetFrozen`.
    UpdateParticleSetFrozen<'a> = "CUserMsg_ParticleManager.UpdateParticleSetFrozen" {
        optional {
            set_frozen: bool = 1,
            transition_duration: f32 = 2,
        }
    }

    /// `CUserMsg_ParticleManager.SetParticleText`.
    SetParticleText<'a> = "CUserMsg_ParticleManager.SetParticleText" {
        optional {
            text: &'a str = 1,
            localize: bool = 2,
        }
    }

    /// `CUserMsg_ParticleManager.SetOverrideTexture`.
    SetOverrideTexture<'a> = "CUserMsg_ParticleManager.SetOverrideTexture" {
        optional { texture_name: &'a str = 1 }
    }
}
