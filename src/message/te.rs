//! Temporary-entity (`TE_*`) messages (`te.proto`).

use super::net::{QAngle, Vector};
use super::{Fixed32, Fixed64};

messages! { TE_MESSAGES in "te.proto";
    /// Effect dispatch payload (`CMsgEffectData`).
    EffectData<'a> = "CMsgEffectData" {
        optional {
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
        }
        message {
            origin: Vector = 1,
            start: Vector = 2,
            normal: Vector = 3,
            angles: QAngle = 4,
        }
    }

    /// `TE_EffectDispatch`: temporary-entity effect dispatch.
    EffectDispatch<'a> = "CMsgTEEffectDispatch" {
        message { effectdata: EffectData = 1 }
    }

    /// `TE_ArmorRicochet`: armor ricochet spark.
    ArmorRicochet<'a> = "CMsgTEArmorRicochet" {
        message {
            pos: Vector = 1,
            dir: Vector = 2,
        }
    }

    /// Shared beam parameters (`CMsgTEBaseBeam`).
    BaseBeam<'a> = "CMsgTEBaseBeam" {
        optional {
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
    }

    /// `TE_BeamEntPoint`: beam between an entity and a world point.
    BeamEntPoint<'a> = "CMsgTEBeamEntPoint" {
        optional {
            startentity: u32 = 2,
            endentity: u32 = 3,
        }
        message {
            base: BaseBeam = 1,
            start: Vector = 4,
            end: Vector = 5,
        }
    }

    /// `TE_BeamEnts`: beam between two entities.
    BeamEnts<'a> = "CMsgTEBeamEnts" {
        optional {
            startentity: u32 = 2,
            endentity: u32 = 3,
        }
        message { base: BaseBeam = 1 }
    }

    /// `TE_BeamPoints`: beam between two world points.
    BeamPoints<'a> = "CMsgTEBeamPoints" {
        message {
            base: BaseBeam = 1,
            start: Vector = 2,
            end: Vector = 3,
        }
    }

    /// `TE_BeamRing`: beam ring between two entities.
    BeamRing<'a> = "CMsgTEBeamRing" {
        optional {
            startentity: u32 = 2,
            endentity: u32 = 3,
        }
        message { base: BaseBeam = 1 }
    }

    /// `TE_Bubbles`: bubble volume effect.
    Bubbles<'a> = "CMsgTEBubbles" {
        optional {
            height: f32 = 3,
            count: u32 = 4,
            speed: f32 = 5,
        }
        message {
            mins: Vector = 1,
            maxs: Vector = 2,
        }
    }

    /// `TE_BubbleTrail`: bubble trail effect.
    BubbleTrail<'a> = "CMsgTEBubbleTrail" {
        optional {
            waterz: f32 = 3,
            count: u32 = 4,
            speed: f32 = 5,
        }
        message {
            mins: Vector = 1,
            maxs: Vector = 2,
        }
    }

    /// `TE_Decal`: decal projected onto an entity.
    Decal<'a> = "CMsgTEDecal" {
        optional {
            entity: i32 = 3,
            hitbox: u32 = 4,
            index: u32 = 5,
        }
        message {
            origin: Vector = 1,
            start: Vector = 2,
        }
    }

    /// `TE_WorldDecal`: decal projected onto world geometry.
    WorldDecal<'a> = "CMsgTEWorldDecal" {
        optional { index: u32 = 3 }
        message {
            origin: Vector = 1,
            normal: Vector = 2,
        }
    }

    /// `TE_EnergySplash`: energy splash effect.
    EnergySplash<'a> = "CMsgTEEnergySplash" {
        optional { explosive: bool = 3 }
        message {
            pos: Vector = 1,
            dir: Vector = 2,
        }
    }

    /// `TE_Fizz`: fizz particles on an entity.
    Fizz = "CMsgTEFizz" {
        optional {
            entity: i32 = 1,
            density: u32 = 2,
            current: i32 = 3,
        }
    }

    /// `TE_ShatterSurface`: surface shatter effect.
    ShatterSurface<'a> = "CMsgTEShatterSurface" {
        optional {
            width: f32 = 5,
            height: f32 = 6,
            shardsize: f32 = 7,
            surfacetype: u32 = 8,
            frontcolor: u32 as Fixed32 = 9,
            backcolor: u32 as Fixed32 = 10,
        }
        message {
            origin: Vector = 1,
            angles: QAngle = 2,
            force: Vector = 3,
            forcepos: Vector = 4,
        }
    }

    /// `TE_GlowSprite`: glowing sprite effect.
    GlowSprite<'a> = "CMsgTEGlowSprite" {
        optional {
            scale: f32 = 2,
            life: f32 = 3,
            brightness: u32 = 4,
        }
        message { origin: Vector = 1 }
    }

    /// `TE_Impact`: surface impact effect.
    Impact<'a> = "CMsgTEImpact" {
        optional { impact_type as "type": u32 = 3 }
        message {
            origin: Vector = 1,
            normal: Vector = 2,
        }
    }

    /// `TE_MuzzleFlash`: weapon muzzle flash effect.
    MuzzleFlash<'a> = "CMsgTEMuzzleFlash" {
        optional {
            scale: f32 = 3,
            flash_type as "type": u32 = 4,
        }
        message {
            origin: Vector = 1,
            angles: QAngle = 2,
        }
    }

    /// `TE_BloodStream`: directional blood stream effect.
    BloodStream<'a> = "CMsgTEBloodStream" {
        optional {
            color: u32 as Fixed32 = 3,
            amount: u32 = 4,
        }
        message {
            origin: Vector = 1,
            direction: Vector = 2,
        }
    }

    /// `TE_Explosion`: explosion effect.
    Explosion<'a> = "CMsgTEExplosion" {
        optional {
            flags: u32 = 3,
            radius: u32 = 6,
            magnitude: u32 = 7,
            affect_ragdolls: bool = 9,
            sound_name: &'a str = 10,
            explosion_type: u32 = 11,
            create_debris: bool = 12,
            debris_surfaceprop: u32 as Fixed32 = 14,
            explosion_type_name: u32 = 15,
        }
        message {
            origin: Vector = 1,
            normal: Vector = 4,
            debris_origin: Vector = 13,
        }
    }

    /// `TE_Dust`: dust puff effect.
    Dust<'a> = "CMsgTEDust" {
        optional {
            size: f32 = 2,
            speed: f32 = 3,
        }
        message {
            origin: Vector = 1,
            direction: Vector = 4,
        }
    }

    /// `TE_LargeFunnel`: large funnel particle effect.
    LargeFunnel<'a> = "CMsgTELargeFunnel" {
        optional { reversed: u32 = 2 }
        message { origin: Vector = 1 }
    }

    /// `TE_Sparks`: spark shower effect.
    Sparks<'a> = "CMsgTESparks" {
        optional {
            magnitude: u32 = 2,
            length: u32 = 3,
        }
        message {
            origin: Vector = 1,
            direction: Vector = 4,
        }
    }

    /// `TE_PhysicsProp`: temporary physics prop effect.
    PhysicsProp<'a> = "CMsgTEPhysicsProp" {
        optional {
            skin: u32 as Fixed32 = 4,
            flags: u32 = 5,
            effects: u32 = 6,
            color: u32 as Fixed32 = 7,
            modelindex: u64 as Fixed64 = 8,
            unused_breakmodelsnottomake: u32 = 9,
            scale: f32 = 10,
            dmgtype: i32 = 13,
        }
        message {
            origin: Vector = 1,
            velocity: Vector = 2,
            angles: QAngle = 3,
            dmgpos: Vector = 11,
            dmgdir: Vector = 12,
        }
    }

    /// `TE_Smoke`: smoke puff effect.
    Smoke<'a> = "CMsgTESmoke" {
        optional { scale: f32 = 2 }
        message { origin: Vector = 1 }
    }
}
