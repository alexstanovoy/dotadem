//! Source 2 sound-event game messages.

use super::Fixed32;

messages! { SOUND_EVENTS in "gameevents.proto";
    /// A sound started by the server. Packed parameters are preserved as opaque bytes.
    SoundEventStart<'a> = "CMsgSosStartSoundEvent" {
        optional {
            soundevent_guid: i32 = 1,
            soundevent_hash: u32 as Fixed32 = 2,
            source_entity_index: i32 = 3,
            seed: i32 = 4,
            packed_params: &'a [u8] = 5,
            start_time: f32 = 6,
        }
    }
    /// A sound stopped by its event GUID.
    SoundEventStop = "CMsgSosStopSoundEvent" {
        optional { soundevent_guid: i32 = 1 }
    }
    /// A sound stopped by name hash, optionally bound to an entity.
    SoundEventStopHash = "CMsgSosStopSoundEventHash" {
        optional { soundevent_hash: u32 as Fixed32 = 1, source_entity_index: i32 = 2 }
    }
    /// Packed parameter changes for a running sound.
    SoundEventParams<'a> = "CMsgSosSetSoundEventParams" {
        optional { soundevent_guid: i32 = 1, packed_params: &'a [u8] = 5 }
    }
    /// Packed fields for a sound-library stack.
    SoundEventStackFields<'a> = "CMsgSosSetLibraryStackFields" {
        optional { stack_hash: u32 as Fixed32 = 1, packed_fields: &'a [u8] = 5 }
    }
}
