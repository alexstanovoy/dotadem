//! Particle manager user messages.

pub use crate::kinds::particle_messages::ParticleMessageType;

use super::net::{QAngle, Quaternion, Vector};
use super::{Fixed32, Fixed64};

messages! { USER_MESSAGES in "usermessages.proto";
    /// A particle manager event. The submessage for an operation is decoded by its accessor.
    ParticleManager<'a> = "CUserMsg_ParticleManager" {
        event_type as "type": ParticleMessageType = 1,
        index: u32 = 2,
        lazy release_particle_index: ReleaseParticleIndex = 3,
        lazy create_particle: CreateParticle = 4,
        lazy destroy_particle: DestroyParticle = 5,
        lazy destroy_particle_involving: DestroyParticleInvolving = 6,
        lazy update_particle: UpdateParticle = 7,
        lazy update_particle_fwd: UpdateParticleFwd = 8,
        lazy update_particle_orient: UpdateParticleOrient = 9,
        lazy update_particle_fallback: UpdateParticleFallback = 10,
        lazy update_particle_offset: UpdateParticleOffset = 11,
        lazy update_particle_ent: UpdateParticleEnt = 12,
        lazy update_particle_should_draw: UpdateParticleShouldDraw = 14,
        lazy update_particle_set_frozen: UpdateParticleSetFrozen = 15,
        lazy change_control_point_attachment: ChangeControlPointAttachment = 16,
        lazy update_entity_position: UpdateEntityPosition = 17,
        lazy set_particle_fow_properties: SetParticleFowProperties = 18,
        lazy set_particle_text: SetParticleText = 19,
        lazy set_particle_should_check_fow: SetParticleShouldCheckFow = 20,
        lazy set_control_point_model: SetControlPointModel = 21,
        lazy set_control_point_snapshot: SetControlPointSnapshot = 22,
        lazy set_texture_attribute: SetTextureAttribute = 23,
        lazy set_scene_object_generic_flag: SetSceneObjectGenericFlag = 24,
        lazy set_scene_object_tint_and_desat: SetSceneObjectTintAndDesat = 25,
        lazy destroy_particle_named: DestroyParticleNamed = 26,
        lazy particle_skip_to_time: ParticleSkipToTime = 27,
        lazy particle_can_freeze: ParticleCanFreeze = 28,
        lazy set_named_value_context: SetParticleNamedValueContext = 29,
        lazy update_particle_transform: UpdateParticleTransform = 30,
        lazy particle_freeze_transition_override: ParticleFreezeTransitionOverride = 31,
        lazy freeze_particle_involving: FreezeParticleInvolving = 32,
        lazy add_modellist_override_element: AddModellistOverrideElement = 33,
        lazy clear_modellist_override: ClearModellistOverride = 34,
        lazy create_physics_sim: CreatePhysicsSim = 35,
        lazy destroy_physics_sim: DestroyPhysicsSim = 36,
        lazy set_vdata: SetVData = 37,
        lazy set_material_override: SetMaterialOverride = 38,
        lazy add_fan: AddFan = 39,
        lazy update_fan: UpdateFan = 40,
        lazy set_particle_cluster_growth: SetParticleClusterGrowth = 41,
        lazy remove_fan: RemoveFan = 42,
        lazy create_smoke_grid: CreateSmokeGrid = 43,
        lazy set_override_texture: SetOverrideTexture = 44,
    }

    ReleaseParticleIndex<'a> = "CUserMsg_ParticleManager.ReleaseParticleIndex" {}

    CreateParticle<'a> = "CUserMsg_ParticleManager.CreateParticle" {
        particle_name_index: u64 as Fixed64 = 1,
        attach_type: i32 = 2,
        entity_handle: u32 = 3,
        entity_handle_for_modifiers: u32 = 4,
        apply_voice_ban_rules: bool = 5,
        team_behavior: i32 = 6,
        control_point_configuration: &'a str = 7,
        cluster: bool = 8,
        endcap_time: f32 = 9,
        msg aggregation_position: Vector = 10,
    }

    DestroyParticle<'a> = "CUserMsg_ParticleManager.DestroyParticle" {
        destroy_immediately: bool = 1,
    }

    DestroyParticleInvolving<'a> = "CUserMsg_ParticleManager.DestroyParticleInvolving" {
        destroy_immediately: bool = 1,
        entity_handle: u32 = 3,
    }

    UpdateParticle<'a> = "CUserMsg_ParticleManager.UpdateParticle_OBSOLETE" {
        control_point: i32 = 1,
        msg position: Vector = 2,
    }

    UpdateParticleFwd<'a> = "CUserMsg_ParticleManager.UpdateParticleFwd_OBSOLETE" {
        control_point: i32 = 1,
        msg forward: Vector = 2,
    }

    UpdateParticleOrient<'a> = "CUserMsg_ParticleManager.UpdateParticleOrient_OBSOLETE" {
        control_point: i32 = 1,
        msg forward: Vector = 2,
        msg deprecated_right: Vector = 3,
        msg up: Vector = 4,
        msg left: Vector = 5,
    }

    UpdateParticleFallback<'a> = "CUserMsg_ParticleManager.UpdateParticleFallback" {
        control_point: i32 = 1,
        msg position: Vector = 2,
    }

    UpdateParticleOffset<'a> = "CUserMsg_ParticleManager.UpdateParticleOffset" {
        control_point: i32 = 1,
        msg origin_offset: Vector = 2,
        msg angle_offset: QAngle = 3,
    }

    UpdateParticleEnt<'a> = "CUserMsg_ParticleManager.UpdateParticleEnt" {
        control_point: i32 = 1,
        entity_handle: u32 = 2,
        attach_type: i32 = 3,
        attachment: i32 = 4,
        include_wearables: bool = 6,
        msg fallback_position: Vector = 5,
        msg offset_position: Vector = 7,
        msg offset_angles: QAngle = 8,
    }

    ChangeControlPointAttachment<'a> = "CUserMsg_ParticleManager.ChangeControlPointAttachment" {
        attachment_old: i32 = 1,
        attachment_new: i32 = 2,
        entity_handle: u32 = 3,
    }

    UpdateEntityPosition<'a> = "CUserMsg_ParticleManager.UpdateEntityPosition" {
        entity_handle: u32 = 1,
        msg position: Vector = 2,
    }

    SetParticleFowProperties<'a> = "CUserMsg_ParticleManager.SetParticleFoWProperties" {
        fow_control_point: i32 = 1,
        fow_control_point2: i32 = 2,
        fow_radius: f32 = 3,
    }

    SetParticleShouldCheckFow<'a> = "CUserMsg_ParticleManager.SetParticleShouldCheckFoW" {
        check_fow: bool = 1,
    }

    SetControlPointModel<'a> = "CUserMsg_ParticleManager.SetControlPointModel" {
        control_point: i32 = 1,
        model_name: &'a str = 2,
    }

    SetControlPointSnapshot<'a> = "CUserMsg_ParticleManager.SetControlPointSnapshot" {
        control_point: i32 = 1,
        snapshot_name: &'a str = 2,
    }

    SetTextureAttribute<'a> = "CUserMsg_ParticleManager.SetTextureAttribute" {
        attribute_name: &'a str = 1,
        texture_name: &'a str = 2,
    }

    DestroyParticleNamed<'a> = "CUserMsg_ParticleManager.DestroyParticleNamed" {
        particle_name_index: u64 as Fixed64 = 1,
        entity_handle: u32 = 2,
        destroy_immediately: bool = 3,
        play_endcap: bool = 4,
    }

    UpdateParticleTransform<'a> = "CUserMsg_ParticleManager.UpdateParticleTransform" {
        control_point: i32 = 1,
        interpolation_interval: f32 = 4,
        msg position: Vector = 2,
        msg orientation: Quaternion = 3,
    }

    UpdateParticleShouldDraw<'a> = "CUserMsg_ParticleManager.UpdateParticleShouldDraw" {
        should_draw: bool = 1,
    }

    UpdateParticleSetFrozen<'a> = "CUserMsg_ParticleManager.UpdateParticleSetFrozen" {
        set_frozen: bool = 1,
        transition_duration: f32 = 2,
    }

    SetParticleText<'a> = "CUserMsg_ParticleManager.SetParticleText" {
        text: &'a str = 1,
        localize: bool = 2,
    }

    SetOverrideTexture<'a> = "CUserMsg_ParticleManager.SetOverrideTexture" {
        texture_name: &'a str = 1,
    }

    SetSceneObjectGenericFlag<'a> = "CUserMsg_ParticleManager.SetSceneObjectGenericFlag" {
        flag_value: bool = 1,
    }

    SetSceneObjectTintAndDesat<'a> = "CUserMsg_ParticleManager.SetSceneObjectTintAndDesat" {
        tint: u32 as Fixed32 = 1,
        desat: f32 = 2,
    }

    ParticleSkipToTime<'a> = "CUserMsg_ParticleManager.ParticleSkipToTime" { skip_to_time: f32 = 1 }
    ParticleCanFreeze<'a> = "CUserMsg_ParticleManager.ParticleCanFreeze" { can_freeze: bool = 1 }

    ParticleFreezeTransitionOverride<'a> = "CUserMsg_ParticleManager.ParticleFreezeTransitionOverride" {
        freeze_transition_override: f32 = 1,
    }

    FreezeParticleInvolving<'a> = "CUserMsg_ParticleManager.FreezeParticleInvolving" {
        set_frozen: bool = 1,
        transition_duration: f32 = 2,
        entity_handle: u32 = 3,
    }

    AddModellistOverrideElement<'a> = "CUserMsg_ParticleManager.AddModellistOverrideElement" {
        model_name: &'a str = 1,
        spawn_probability: f32 = 2,
        groupid: u32 = 3,
    }

    ClearModellistOverride<'a> = "CUserMsg_ParticleManager.ClearModellistOverride" {
        groupid: u32 = 1,
    }

    FloatContextValue<'a> = "CUserMsg_ParticleManager.SetParticleNamedValueContext.FloatContextValue" {
        value_name_hash: u32 = 1,
        value: f32 = 2,
    }

    VectorContextValue<'a> = "CUserMsg_ParticleManager.SetParticleNamedValueContext.VectorContextValue" {
        value_name_hash: u32 = 1,
        msg value: Vector = 2,
    }

    TransformContextValue<'a> = "CUserMsg_ParticleManager.SetParticleNamedValueContext.TransformContextValue" {
        value_name_hash: u32 = 1,
        msg angles: QAngle = 2,
        msg translation: Vector = 3,
    }

    EHandleContext<'a> = "CUserMsg_ParticleManager.SetParticleNamedValueContext.EHandleContext" {
        value_name_hash: u32 = 1,
        ent_index: u32 = 2,
    }

    SetParticleNamedValueContext<'a> = "CUserMsg_ParticleManager.SetParticleNamedValueContext" {
        msgs float_values: FloatContextValue = 1,
        msgs vector_values: VectorContextValue = 2,
        msgs transform_values: TransformContextValue = 3,
        msgs ehandle_values: EHandleContext = 4,
    }

    CreatePhysicsSim<'a> = "CUserMsg_ParticleManager.CreatePhysicsSim" {
        prop_group_name: &'a str = 1,
        use_high_quality_simulation: bool = 2,
        max_particle_count: u32 = 3,
    }

    DestroyPhysicsSim<'a> = "CUserMsg_ParticleManager.DestroyPhysicsSim" {}
    CreateSmokeGrid<'a> = "CUserMsg_ParticleManager.CreateSmokeGrid" { vdata_name: &'a str = 1 }
    SetVData<'a> = "CUserMsg_ParticleManager.SetVData" { vdata_name: &'a str = 1 }

    SetMaterialOverride<'a> = "CUserMsg_ParticleManager.SetMaterialOverride" {
        material_name: &'a str = 1,
        include_children: bool = 2,
    }

    AddFan<'a> = "CUserMsg_ParticleManager.AddFan" {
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
        msg bounds_mins: Vector = 2,
        msg bounds_maxs: Vector = 3,
        msg fan_origin: Vector = 4,
        msg fan_origin_offset: Vector = 5,
        msg fan_direction: Vector = 6,
    }

    UpdateFan<'a> = "CUserMsg_ParticleManager.UpdateFan" {
        active: bool = 1,
        fan_ramp_ratio: f32 = 7,
        msg fan_origin: Vector = 2,
        msg fan_origin_offset: Vector = 3,
        msg fan_direction: Vector = 4,
        msg bounds_mins: Vector = 5,
        msg bounds_maxs: Vector = 6,
    }

    RemoveFan<'a> = "CUserMsg_ParticleManager.RemoveFan" {}

    SetParticleClusterGrowth<'a> = "CUserMsg_ParticleManager.SetParticleClusterGrowth" {
        duration: f32 = 1,
        msg origin: Vector = 2,
    }
}
