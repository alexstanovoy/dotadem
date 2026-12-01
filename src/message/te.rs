//! Temporary-entity (`TE_*`) messages (`te.proto`).

use super::net::{QAngle, Vector};
use super::{Fixed32, Fixed64};

messages! { TE_MESSAGES in "te.proto";
    /// Effect dispatch payload (`CMsgEffectData`).
    EffectData<'a> = "CMsgEffectData" {
        entity: u32 as Fixed32 = 5,
        otherentity: u32 as Fixed32 = 6,
        scale: f32 = 7,
        magnitude: f32 = 8,
        radius: f32 = 9,
        surfaceprop: u32 as Fixed32 = 10,
        effectindex: u64 as Fixed64 = 11,
        damagetype: u32 = 12,
        material: u32 = 13,
        hitbox: u32 = 14,
        color: u32 = 15,
        flags: u32 = 16,
        attachmentindex: i32 = 17,
        effectname: u32 = 18,
        attachmentname: u32 = 19,
        msg origin: Vector = 1,
        msg start: Vector = 2,
        msg normal: Vector = 3,
        msg angles: QAngle = 4,
    }

    /// `TE_EffectDispatch`: temporary-entity effect dispatch.
    EffectDispatch<'a> = "CMsgTEEffectDispatch" { msg effectdata: EffectData = 1 }

    /// `TE_ArmorRicochet`: armor ricochet spark.
    ArmorRicochet<'a> = "CMsgTEArmorRicochet" { msg pos: Vector = 1, msg dir: Vector = 2 }

    /// Shared beam parameters (`CMsgTEBaseBeam`).
    BaseBeam<'a> = "CMsgTEBaseBeam" {
        modelindex: u64 as Fixed64 = 1,
        haloindex: u64 as Fixed64 = 2,
        startframe: u32 = 3,
        framerate: u32 = 4,
        life: f32 = 5,
        width: f32 = 6,
        endwidth: f32 = 7,
        fadelength: u32 = 8,
        amplitude: f32 = 9,
        color: u32 as Fixed32 = 10,
        speed: u32 = 11,
        flags: u32 = 12,
    }

    /// `TE_BeamEntPoint`: beam between an entity and a world point.
    BeamEntPoint<'a> = "CMsgTEBeamEntPoint" {
        startentity: u32 = 2,
        endentity: u32 = 3,
        msg base: BaseBeam = 1,
        msg start: Vector = 4,
        msg end: Vector = 5,
    }

    /// `TE_BeamEnts`: beam between two entities.
    BeamEnts<'a> = "CMsgTEBeamEnts" {
        startentity: u32 = 2,
        endentity: u32 = 3,
        msg base: BaseBeam = 1,
    }

    /// `TE_BeamPoints`: beam between two world points.
    BeamPoints<'a> = "CMsgTEBeamPoints" {
        msg base: BaseBeam = 1,
        msg start: Vector = 2,
        msg end: Vector = 3,
    }

    /// `TE_BeamRing`: beam ring between two entities.
    BeamRing<'a> = "CMsgTEBeamRing" {
        startentity: u32 = 2,
        endentity: u32 = 3,
        msg base: BaseBeam = 1,
    }

    /// `TE_Bubbles`: bubble volume effect.
    Bubbles<'a> = "CMsgTEBubbles" {
        height: f32 = 3,
        count: u32 = 4,
        speed: f32 = 5,
        msg mins: Vector = 1,
        msg maxs: Vector = 2,
    }

    /// `TE_BubbleTrail`: bubble trail effect.
    BubbleTrail<'a> = "CMsgTEBubbleTrail" {
        waterz: f32 = 3,
        count: u32 = 4,
        speed: f32 = 5,
        msg mins: Vector = 1,
        msg maxs: Vector = 2,
    }

    /// `TE_Decal`: decal projected onto an entity.
    Decal<'a> = "CMsgTEDecal" {
        entity: i32 = 3,
        hitbox: u32 = 4,
        index: u32 = 5,
        msg origin: Vector = 1,
        msg start: Vector = 2,
    }

    /// `TE_WorldDecal`: decal projected onto world geometry.
    WorldDecal<'a> = "CMsgTEWorldDecal" {
        index: u32 = 3,
        msg origin: Vector = 1,
        msg normal: Vector = 2,
    }

    /// `TE_EnergySplash`: energy splash effect.
    EnergySplash<'a> = "CMsgTEEnergySplash" {
        explosive: bool = 3,
        msg pos: Vector = 1,
        msg dir: Vector = 2,
    }

    /// `TE_Fizz`: fizz particles on an entity.
    Fizz = "CMsgTEFizz" { entity: i32 = 1, density: u32 = 2, current: i32 = 3 }

    /// `TE_ShatterSurface`: surface shatter effect.
    ShatterSurface<'a> = "CMsgTEShatterSurface" {
        width: f32 = 5,
        height: f32 = 6,
        shardsize: f32 = 7,
        surfacetype: u32 = 8,
        frontcolor: u32 as Fixed32 = 9,
        backcolor: u32 as Fixed32 = 10,
        msg origin: Vector = 1,
        msg angles: QAngle = 2,
        msg force: Vector = 3,
        msg forcepos: Vector = 4,
    }

    /// `TE_GlowSprite`: glowing sprite effect.
    GlowSprite<'a> = "CMsgTEGlowSprite" {
        scale: f32 = 2,
        life: f32 = 3,
        brightness: u32 = 4,
        msg origin: Vector = 1,
    }

    /// `TE_Impact`: surface impact effect.
    Impact<'a> = "CMsgTEImpact" {
        impact_type as "type": u32 = 3,
        msg origin: Vector = 1,
        msg normal: Vector = 2,
    }

    /// `TE_MuzzleFlash`: weapon muzzle flash effect.
    MuzzleFlash<'a> = "CMsgTEMuzzleFlash" {
        scale: f32 = 3,
        flash_type as "type": u32 = 4,
        msg origin: Vector = 1,
        msg angles: QAngle = 2,
    }

    /// `TE_BloodStream`: directional blood stream effect.
    BloodStream<'a> = "CMsgTEBloodStream" {
        color: u32 as Fixed32 = 3,
        amount: u32 = 4,
        msg origin: Vector = 1,
        msg direction: Vector = 2,
    }

    /// `TE_Explosion`: explosion effect.
    Explosion<'a> = "CMsgTEExplosion" {
        flags: u32 = 3,
        radius: u32 = 6,
        magnitude: u32 = 7,
        affect_ragdolls: bool = 9,
        sound_name: &'a str = 10,
        explosion_type: u32 = 11,
        create_debris: bool = 12,
        debris_surfaceprop: u32 as Fixed32 = 14,
        explosion_type_name: u32 = 15,
        msg origin: Vector = 1,
        msg normal: Vector = 4,
        msg debris_origin: Vector = 13,
    }

    /// `TE_Dust`: dust puff effect.
    Dust<'a> = "CMsgTEDust" {
        size: f32 = 2,
        speed: f32 = 3,
        msg origin: Vector = 1,
        msg direction: Vector = 4,
    }

    /// `TE_LargeFunnel`: large funnel particle effect.
    LargeFunnel<'a> = "CMsgTELargeFunnel" { reversed: u32 = 2, msg origin: Vector = 1 }

    /// `TE_Sparks`: spark shower effect.
    Sparks<'a> = "CMsgTESparks" {
        magnitude: u32 = 2,
        length: u32 = 3,
        msg origin: Vector = 1,
        msg direction: Vector = 4,
    }

    /// `TE_PhysicsProp`: temporary physics prop effect.
    PhysicsProp<'a> = "CMsgTEPhysicsProp" {
        skin: u32 as Fixed32 = 4,
        flags: u32 = 5,
        effects: u32 = 6,
        color: u32 as Fixed32 = 7,
        modelindex: u64 as Fixed64 = 8,
        unused_breakmodelsnottomake: u32 = 9,
        scale: f32 = 10,
        dmgtype: i32 = 13,
        msg origin: Vector = 1,
        msg velocity: Vector = 2,
        msg angles: QAngle = 3,
        msg dmgpos: Vector = 11,
        msg dmgdir: Vector = 12,
    }

    /// `TE_Smoke`: smoke puff effect.
    Smoke<'a> = "CMsgTESmoke" { scale: f32 = 2, msg origin: Vector = 1 }
}
