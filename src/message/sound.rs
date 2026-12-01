//! Source 2 sound-event game messages and packed parameter decoding.

use std::iter::FusedIterator;

use crate::bytes::Cursor;
use crate::error::Fault;

use super::Fixed32;

/// `CUtlStringToken` hash for `"public.position"` (world-space `[x, y, z]` sound origin).
pub const PARAM_PUBLIC_POSITION: u32 = 0x5a7c_ce4d;
/// `CUtlStringToken` hash for `"public.volume_atten"` (volume attenuation scalar).
pub const PARAM_PUBLIC_VOLUME_ATTEN: u32 = 0x2d84_64af;
/// Wire type tag observed for 32-bit float packed sound parameters.
pub const PARAM_TYPE_FLOAT: u8 = 0x08;
/// Wire type tag observed for 3-component float vector (`[f32; 3]`) packed sound parameters.
pub const PARAM_TYPE_VECTOR3: u8 = 0x0a;

messages! { SOUND_EVENTS in "gameevents.proto";
    /// A sound started by the server. Packed parameters can be read via [`Self::params`] or
    /// [`Self::position`].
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

/// One parameter entry decoded from a sound event's `packed_params` or `packed_fields` byte slice.
///
/// Wire layout: `name_hash: u32` (`CUtlStringToken`, see [`crate::string_token`]), `param_type: u8`,
/// `size: u16` (little-endian), followed by `size` payload bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackedParam<'a> {
    /// `CUtlStringToken` hash of the parameter name (for example [`PARAM_PUBLIC_POSITION`]).
    pub name_hash: u32,
    /// Source 2 sound-operator field type tag (for example [`PARAM_TYPE_VECTOR3`]).
    pub param_type: u8,
    /// Raw little-endian parameter value bytes.
    pub data: &'a [u8],
}

impl<'a> PackedParam<'a> {
    /// Reads a 4-byte little-endian `f32` value.
    #[must_use]
    pub fn as_f32(&self) -> Option<f32> {
        let bytes: [u8; 4] = self.data.try_into().ok()?;
        Some(f32::from_le_bytes(bytes))
    }

    /// Reads a 12-byte little-endian `[f32; 3]` vector value (such as `"public.position"`).
    #[must_use]
    pub fn as_vec3(&self) -> Option<[f32; 3]> {
        if self.data.len() != 12 {
            return None;
        }
        let x = f32::from_le_bytes(self.data[0..4].try_into().ok()?);
        let y = f32::from_le_bytes(self.data[4..8].try_into().ok()?);
        let z = f32::from_le_bytes(self.data[8..12].try_into().ok()?);
        Some([x, y, z])
    }

    /// Reads a 4-byte little-endian `u32` value.
    #[must_use]
    pub fn as_u32(&self) -> Option<u32> {
        let bytes: [u8; 4] = self.data.try_into().ok()?;
        Some(u32::from_le_bytes(bytes))
    }

    /// Reads a 4-byte little-endian `i32` value.
    #[must_use]
    pub fn as_i32(&self) -> Option<i32> {
        let bytes: [u8; 4] = self.data.try_into().ok()?;
        Some(i32::from_le_bytes(bytes))
    }

    /// Reads an 8-byte little-endian `u64` value.
    #[must_use]
    pub fn as_u64(&self) -> Option<u64> {
        let bytes: [u8; 8] = self.data.try_into().ok()?;
        Some(u64::from_le_bytes(bytes))
    }

    /// Reads a UTF-8 string value, stripping a trailing NUL byte if present.
    #[must_use]
    pub fn as_str(&self) -> Option<&'a str> {
        let bytes = self.data.strip_suffix(&[0]).unwrap_or(self.data);
        std::str::from_utf8(bytes).ok()
    }
}

/// Zero-allocation iterator over packed sound-event parameters. Ends after the first error.
#[derive(Clone, Debug)]
pub struct PackedParams<'a> {
    cursor: Cursor<'a>,
    failed: bool,
}

impl<'a> PackedParams<'a> {
    /// Reads packed sound parameters from `bytes`.
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self {
            cursor: Cursor::new(bytes),
            failed: false,
        }
    }

    fn read_one(&mut self) -> Result<Option<PackedParam<'a>>, Fault> {
        if self.cursor.remaining() == 0 {
            return Ok(None);
        }
        let header = self.cursor.array::<7>("sound packed param header")?;
        let name_hash = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let param_type = header[4];
        let size = usize::from(u16::from_le_bytes([header[5], header[6]]));
        let data = self.cursor.take("sound packed param value", size)?;
        Ok(Some(PackedParam {
            name_hash,
            param_type,
            data,
        }))
    }
}

impl<'a> Iterator for PackedParams<'a> {
    type Item = Result<PackedParam<'a>, Fault>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        match self.read_one() {
            Ok(Some(param)) => Some(Ok(param)),
            Ok(None) => None,
            Err(fault) => {
                self.failed = true;
                Some(Err(fault))
            }
        }
    }
}

impl FusedIterator for PackedParams<'_> {}

fn find_position(bytes: Option<&[u8]>) -> Option<[f32; 3]> {
    for param in PackedParams::new(bytes?) {
        let param = param.ok()?;
        if param.name_hash == PARAM_PUBLIC_POSITION {
            return param.as_vec3();
        }
    }
    None
}

impl<'a> SoundEventStart<'a> {
    /// Iterates the packed parameters of this sound event, if any.
    #[must_use]
    pub fn params(&self) -> PackedParams<'a> {
        PackedParams::new(self.packed_params.unwrap_or_default())
    }

    /// World-space `[x, y, z]` position from `"public.position"`, if present and well-formed.
    #[must_use]
    pub fn position(&self) -> Option<[f32; 3]> {
        find_position(self.packed_params)
    }
}

impl<'a> SoundEventParams<'a> {
    /// Iterates the packed parameter updates of this message, if any.
    #[must_use]
    pub fn params(&self) -> PackedParams<'a> {
        PackedParams::new(self.packed_params.unwrap_or_default())
    }

    /// World-space `[x, y, z]` position from `"public.position"`, if present and well-formed.
    #[must_use]
    pub fn position(&self) -> Option<[f32; 3]> {
        find_position(self.packed_params)
    }
}

impl<'a> SoundEventStackFields<'a> {
    /// Iterates the packed stack field entries of this message, if any.
    #[must_use]
    pub fn fields(&self) -> PackedParams<'a> {
        PackedParams::new(self.packed_fields.unwrap_or_default())
    }
}
