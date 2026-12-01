//! Particle manager user messages.

pub use crate::kinds::particle_messages::ParticleMessageType;

use super::net::{QAngle, Quaternion, Vector};
use super::{Fixed32, Fixed64};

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
            set_scene_object_generic_flag: SetSceneObjectGenericFlag = 24,
            set_scene_object_tint_and_desat: SetSceneObjectTintAndDesat = 25,
            destroy_particle_named: DestroyParticleNamed = 26,
            particle_skip_to_time: ParticleSkipToTime = 27,
            particle_can_freeze: ParticleCanFreeze = 28,
            set_named_value_context: SetParticleNamedValueContext = 29,
            update_particle_transform: UpdateParticleTransform = 30,
            particle_freeze_transition_override: ParticleFreezeTransitionOverride = 31,
            freeze_particle_involving: FreezeParticleInvolving = 32,
            add_modellist_override_element: AddModellistOverrideElement = 33,
            clear_modellist_override: ClearModellistOverride = 34,
            create_physics_sim: CreatePhysicsSim = 35,
            destroy_physics_sim: DestroyPhysicsSim = 36,
            set_vdata: SetVData = 37,
            set_material_override: SetMaterialOverride = 38,
            add_fan: AddFan = 39,
            update_fan: UpdateFan = 40,
            set_particle_cluster_growth: SetParticleClusterGrowth = 41,
            remove_fan: RemoveFan = 42,
            create_smoke_grid: CreateSmokeGrid = 43,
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

    /// `CUserMsg_ParticleManager.SetSceneObjectGenericFlag`.
    SetSceneObjectGenericFlag<'a> = "CUserMsg_ParticleManager.SetSceneObjectGenericFlag" {
        optional { flag_value: bool = 1 }
    }

    /// `CUserMsg_ParticleManager.SetSceneObjectTintAndDesat`.
    SetSceneObjectTintAndDesat<'a> = "CUserMsg_ParticleManager.SetSceneObjectTintAndDesat" {
        optional {
            tint: u32 as Fixed32 = 1,
            desat: f32 = 2,
        }
    }

    /// `CUserMsg_ParticleManager.ParticleSkipToTime`.
    ParticleSkipToTime<'a> = "CUserMsg_ParticleManager.ParticleSkipToTime" {
        optional { skip_to_time: f32 = 1 }
    }

    /// `CUserMsg_ParticleManager.ParticleCanFreeze`.
    ParticleCanFreeze<'a> = "CUserMsg_ParticleManager.ParticleCanFreeze" {
        optional { can_freeze: bool = 1 }
    }

    /// `CUserMsg_ParticleManager.ParticleFreezeTransitionOverride`.
    ParticleFreezeTransitionOverride<'a> = "CUserMsg_ParticleManager.ParticleFreezeTransitionOverride" {
        optional { freeze_transition_override: f32 = 1 }
    }

    /// `CUserMsg_ParticleManager.FreezeParticleInvolving`.
    FreezeParticleInvolving<'a> = "CUserMsg_ParticleManager.FreezeParticleInvolving" {
        optional {
            set_frozen: bool = 1,
            transition_duration: f32 = 2,
            entity_handle: u32 = 3,
        }
    }

    /// `CUserMsg_ParticleManager.AddModellistOverrideElement`.
    AddModellistOverrideElement<'a> = "CUserMsg_ParticleManager.AddModellistOverrideElement" {
        optional {
            model_name: &'a str = 1,
            spawn_probability: f32 = 2,
            groupid: u32 = 3,
        }
    }

    /// `CUserMsg_ParticleManager.ClearModellistOverride`.
    ClearModellistOverride<'a> = "CUserMsg_ParticleManager.ClearModellistOverride" {
        optional { groupid: u32 = 1 }
    }

    /// `CUserMsg_ParticleManager.SetParticleNamedValueContext.FloatContextValue`.
    FloatContextValue<'a> = "CUserMsg_ParticleManager.SetParticleNamedValueContext.FloatContextValue" {
        optional {
            value_name_hash: u32 = 1,
            value: f32 = 2,
        }
    }

    /// `CUserMsg_ParticleManager.SetParticleNamedValueContext.VectorContextValue`.
    VectorContextValue<'a> = "CUserMsg_ParticleManager.SetParticleNamedValueContext.VectorContextValue" {
        optional { value_name_hash: u32 = 1 }
        message { value: Vector = 2 }
    }

    /// `CUserMsg_ParticleManager.SetParticleNamedValueContext.TransformContextValue`.
    TransformContextValue<'a> = "CUserMsg_ParticleManager.SetParticleNamedValueContext.TransformContextValue" {
        optional { value_name_hash: u32 = 1 }
        message {
            angles: QAngle = 2,
            translation: Vector = 3,
        }
    }

    /// `CUserMsg_ParticleManager.SetParticleNamedValueContext.EHandleContext`.
    EHandleContext<'a> = "CUserMsg_ParticleManager.SetParticleNamedValueContext.EHandleContext" {
        optional {
            value_name_hash: u32 = 1,
            ent_index: u32 = 2,
        }
    }

    /// `CUserMsg_ParticleManager.SetParticleNamedValueContext`.
    SetParticleNamedValueContext<'a> = "CUserMsg_ParticleManager.SetParticleNamedValueContext" {
        messages {
            float_values: FloatContextValue = 1,
            vector_values: VectorContextValue = 2,
            transform_values: TransformContextValue = 3,
            ehandle_values: EHandleContext = 4,
        }
    }

    /// `CUserMsg_ParticleManager.CreatePhysicsSim`.
    CreatePhysicsSim<'a> = "CUserMsg_ParticleManager.CreatePhysicsSim" {
        optional {
            prop_group_name: &'a str = 1,
            use_high_quality_simulation: bool = 2,
            max_particle_count: u32 = 3,
        }
    }

    /// `CUserMsg_ParticleManager.DestroyPhysicsSim`.
    DestroyPhysicsSim<'a> = "CUserMsg_ParticleManager.DestroyPhysicsSim" {}

    /// `CUserMsg_ParticleManager.CreateSmokeGrid`.
    CreateSmokeGrid<'a> = "CUserMsg_ParticleManager.CreateSmokeGrid" {
        optional { vdata_name: &'a str = 1 }
    }

    /// `CUserMsg_ParticleManager.SetVData`.
    SetVData<'a> = "CUserMsg_ParticleManager.SetVData" {
        optional { vdata_name: &'a str = 1 }
    }

    /// `CUserMsg_ParticleManager.SetMaterialOverride`.
    SetMaterialOverride<'a> = "CUserMsg_ParticleManager.SetMaterialOverride" {
        optional {
            material_name: &'a str = 1,
            include_children: bool = 2,
        }
    }

    /// `CUserMsg_ParticleManager.AddFan`.
    AddFan<'a> = "CUserMsg_ParticleManager.AddFan" {
        optional {
            active: bool = 1,
            force: f32 = 7,
            fan_force_curve: &'a str = 8,
            falloff: bool = 9,
            pull_towards_point: bool = 10,
            curve_min_dist: f32 = 11,
            curve_max_dist: f32 = 12,
            fan_type: u32 = 13,
            cone_start_radius: f32 = 14,
            cone_end_radius: f32 = 15,
            cone_length: f32 = 16,
            entity_handle: u32 = 17,
            attachment_name: &'a str = 18,
        }
        message {
            bounds_mins: Vector = 2,
            bounds_maxs: Vector = 3,
            fan_origin: Vector = 4,
            fan_origin_offset: Vector = 5,
            fan_direction: Vector = 6,
        }
    }

    /// `CUserMsg_ParticleManager.UpdateFan`.
    UpdateFan<'a> = "CUserMsg_ParticleManager.UpdateFan" {
        optional {
            active: bool = 1,
            fan_ramp_ratio: f32 = 7,
        }
        message {
            fan_origin: Vector = 2,
            fan_origin_offset: Vector = 3,
            fan_direction: Vector = 4,
            bounds_mins: Vector = 5,
            bounds_maxs: Vector = 6,
        }
    }

    /// `CUserMsg_ParticleManager.RemoveFan`.
    RemoveFan<'a> = "CUserMsg_ParticleManager.RemoveFan" {}

    /// `CUserMsg_ParticleManager.SetParticleClusterGrowth`.
    SetParticleClusterGrowth<'a> = "CUserMsg_ParticleManager.SetParticleClusterGrowth" {
        optional { duration: f32 = 1 }
        message { origin: Vector = 2 }
    }
}
