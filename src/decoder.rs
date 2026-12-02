//! Field decoders: how one value of an entity's field is stored in the bit stream.
//!
//! Which [`Decoder`] a field gets follows from its declared type and its encoding hints
//! ([`Encoding`]: bit count, range, flags, encoder name), the way the game picks it; see
//! [`Decoder::resolve`]. [`Decoder::decode`] then reads one [`Value`]. Every read is
//! range-checked and every loop is bounded: a string stops after [`MAX_STRING_BYTES`] bytes, a
//! binary block after [`MAX_BLOB_BYTES`], a varint after the bytes its type has (the way the
//! game reads them: see [`BitReader::read_truncated_varint32`]).

use std::sync::Arc;

use crate::bits::BitReader;
use crate::error::Fault;
use crate::quantized::{self, FLAGS_MASK, Quantized};

/// Most bytes a string field retains in [`Decoder::decode`] (and accepts in
/// [`Decoder::decode_strict`]).
pub const MAX_STRING_BYTES: usize = 512;
/// Hard wire ceiling (in bytes, excluding NUL) for draining overlong strings in non-strict
/// [`Decoder::decode`], preventing bitstream desynchronization while bounding DoS work.
pub const MAX_STRING_WIRE_BYTES: usize = 1 << 16;
/// Most bytes a binary field holds.
pub const MAX_BLOB_BYTES: usize = 1 << 20;

const COORD_INTEGER_BITS: u32 = 14;
const COORD_FRACTIONAL_BITS: u32 = 5;
const COORD_RESOLUTION: f32 = 1.0 / (1 << COORD_FRACTIONAL_BITS) as f32;
const NORMAL_FRACTIONAL_BITS: u32 = 11;
const NORMAL_RESOLUTION: f32 = 1.0 / ((1 << NORMAL_FRACTIONAL_BITS) - 1) as f32;
const PRECISE_ANGLE_BITS: u32 = 20;

/// Why no decoder can be made for a field.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum DecoderError {
    /// A quantized float has a bit count it cannot be read with.
    #[error("a quantized float cannot have {bits} bits, only 1 to {max}", max = quantized::MAX_BITS)]
    QuantizedBits {
        /// The bit count.
        bits: i64,
    },
    /// Single precision cannot represent a quantized float's range with its bits.
    #[error("a quantized float of {bits} bits cannot represent the range {min} to {max}")]
    QuantizedRange {
        /// The bit count.
        bits: u32,
        /// The least value.
        min: f32,
        /// The greatest value.
        max: f32,
    },
    /// A decoder is declared with a bit count it cannot be read with.
    #[error("{decoder} cannot have {bits} bits, only {allowed}")]
    BitCount {
        /// Which decoder.
        decoder: &'static str,
        /// The bit count.
        bits: i32,
        /// What it accepts.
        allowed: &'static str,
    },
}

/// What a field declares about how it is encoded, besides its type.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Encoding<'a> {
    /// The number of bits of a quantized float or an angle.
    pub bit_count: Option<i32>,
    /// The least value of a quantized float.
    pub low_value: Option<f32>,
    /// The greatest value of a quantized float.
    pub high_value: Option<f32>,
    /// The flags of a quantized float; only the low four apply.
    pub flags: Option<i32>,
    /// A named encoder: `fixed8`, `fixed64`, `coord`, `normal`, `qangle_precise`, `qangle_pitch_yaw`.
    pub encoder: Option<&'a str>,
}

/// How a float is stored.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum FloatDecoder {
    /// 32 bits, as is.
    NoScale,
    /// The coordinate encoding: flags for an integer and a fraction part (14 and 5 bits).
    Coord,
    /// A number of bits between a minimum and a maximum.
    Quantized(Quantized),
}

/// How an angle triple is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum QAngleDecoder {
    /// Three floats of 32 bits.
    NoScale,
    /// Three flags, then 20 bits for each component that is set.
    Precise,
    /// Three flags, then a coordinate for each component that is set.
    Coords,
    /// Three angles of this many bits (1 to 31).
    Bits(u8),
    /// Pitch and yaw only, of this many bits (1 to 31), or as 32-bit floats when it is 0 or 32.
    PitchYaw(u8),
}

/// How the value of a field is stored.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Decoder {
    /// One bit.
    Bool,
    /// A varint, as an unsigned 32-bit number.
    VarUnsigned32,
    /// A zigzag varint, as a signed 32-bit number.
    VarSigned32,
    /// A varint, as an unsigned 64-bit number.
    VarUnsigned64,
    /// A zigzag varint, as a signed 64-bit number.
    VarSigned64,
    /// A varint, minus one, as a signed 32-bit number (so that 0 reads as -1).
    MinusOne,
    /// This many bits (at most 32) as an unsigned number.
    Unsigned(u8),
    /// This many bits (at most 32) as a signed number.
    Signed(u8),
    /// 64 bits as an unsigned number.
    Fixed64,
    /// Bytes up to a zero byte, at most [`MAX_STRING_BYTES`].
    String,
    /// A varint length and that many bytes.
    Blob,
    /// A float.
    Float(FloatDecoder),
    /// Three angles.
    QAngle(QAngleDecoder),
    /// 2 to 4, or 6 (`CTransform` / `CTransformWS`), floats.
    Vector {
        /// How many components.
        dimensions: u8,
        /// How each is stored.
        element: FloatDecoder,
    },
    /// A unit vector: two flagged components of 12 bits, the third from the length and a sign bit.
    VectorNormal,
    /// One bit: whether the field's serializer is in use.
    Pointer,
    /// A flag, and when it is set the index of the alternative serializer in use.
    PolymorphicPointer {
        /// How many alternatives there are.
        types: u16,
    },
}

/// A decoded value.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Value {
    /// A boolean, or whether a pointer is set.
    Bool(bool),
    /// An unsigned number of up to 32 bits.
    U32(u32),
    /// A signed number of up to 32 bits.
    I32(i32),
    /// An unsigned 64-bit number.
    U64(u64),
    /// A signed 64-bit number.
    I64(i64),
    /// A float.
    F32(f32),
    /// Two floats.
    Vector2([f32; 2]),
    /// Three floats: a vector or angles.
    Vector3([f32; 3]),
    /// Four floats.
    Vector4([f32; 4]),
    /// Six floats: a Source 2 `CTransform` / `CTransformWS` (`position + QAngle`).
    Transform(Arc<[f32; 6]>),
    /// A string's bytes, not necessarily UTF-8.
    String(Arc<[u8]>),
    /// A binary block.
    Blob(Arc<[u8]>),
    /// The alternative serializer a polymorphic pointer selects, if it is set.
    Pointer(Option<u32>),
}

macro_rules! value_getters {
    ($($(#[$meta:meta])* $name:ident -> $variant:ident ($ret:ty);)+) => {
        $(
            $(#[$meta])*
            #[must_use]
            pub fn $name(&self) -> Option<$ret> {
                match *self {
                    Self::$variant(value) => Some(value),
                    _ => None,
                }
            }
        )+
    };
}

impl Value {
    value_getters! {
        /// The boolean, if the value is one.
        as_bool -> Bool(bool);
        /// The float, if the value is one.
        as_f32 -> F32(f32);
        /// The components of a two-dimensional vector, if the value is one.
        as_vector2 -> Vector2([f32; 2]);
        /// The components of a vector or angle triple, if the value is one.
        as_vector3 -> Vector3([f32; 3]);
        /// The components of a four-dimensional vector or quaternion, if the value is one.
        as_vector4 -> Vector4([f32; 4]);
        /// The selected alternative of a polymorphic pointer, if the value is one.
        as_pointer -> Pointer(Option<u32>);
    }

    /// The six components of a `CTransform` / `CTransformWS` (`position + QAngle`), if the
    /// value is one.
    #[must_use]
    pub fn as_transform(&self) -> Option<[f32; 6]> {
        match self {
            Self::Transform(values) => Some(**values),
            _ => None,
        }
    }

    /// The value as an `i32`, if it is an integer that fits.
    #[must_use]
    pub fn as_i32(&self) -> Option<i32> {
        match *self {
            Self::I32(number) => Some(number),
            Self::U32(number) => i32::try_from(number).ok(),
            _ => None,
        }
    }

    /// The value as a `u32`, if it is an integer that fits.
    #[must_use]
    pub fn as_u32(&self) -> Option<u32> {
        match *self {
            Self::U32(number) => Some(number),
            Self::I32(number) => u32::try_from(number).ok(),
            _ => None,
        }
    }

    /// Interprets a raw unsigned 32-bit value (such as a zigzag-encoded signed integer alias
    /// decoded via [`Decoder::VarUnsigned32`], e.g. `AbilityID_t` or `PlayerID_t`) as `i32`.
    #[must_use]
    pub fn as_zigzag_i32(&self) -> Option<i32> {
        match *self {
            Self::U32(raw) => Some((raw >> 1) as i32 ^ -((raw & 1) as i32)),
            _ => None,
        }
    }

    /// The value as an `i64`, if it is an integer that fits.
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Self::I64(number) => Some(number),
            Self::U64(number) => i64::try_from(number).ok(),
            Self::I32(number) => Some(number.into()),
            Self::U32(number) => Some(number.into()),
            _ => None,
        }
    }

    /// The value as a `u64`, if it is an integer that fits.
    #[must_use]
    pub fn as_u64(&self) -> Option<u64> {
        match *self {
            Self::U64(number) => Some(number),
            Self::I64(number) => u64::try_from(number).ok(),
            Self::U32(number) => Some(number.into()),
            Self::I32(number) => u64::try_from(number).ok(),
            _ => None,
        }
    }

    /// The bytes of a string or binary block.
    #[must_use]
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::String(bytes) | Self::Blob(bytes) => Some(bytes),
            _ => None,
        }
    }

    /// The text of a string, if the value is one and its bytes are UTF-8.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(bytes) => std::str::from_utf8(bytes).ok(),
            _ => None,
        }
    }
}

impl FloatDecoder {
    fn new(encoding: &Encoding<'_>) -> Result<Self, DecoderError> {
        if encoding.encoder == Some("coord") {
            return Ok(Self::Coord);
        }
        let bits = encoding.bit_count.unwrap_or(0);
        if bits <= 0 || bits >= 32 {
            return Ok(Self::NoScale);
        }
        let flags = (encoding.flags.unwrap_or(0) & i32::from(FLAGS_MASK)) as u8;
        Quantized::new(
            bits as u32,
            flags,
            encoding.low_value.unwrap_or(0.0),
            encoding.high_value.unwrap_or(1.0),
        )
        .map(Self::Quantized)
    }

    /// Reads one float.
    ///
    /// # Errors
    ///
    /// When the stream ends inside it.
    pub fn read(&self, reader: &mut BitReader<'_>) -> Result<f32, Fault> {
        match self {
            Self::NoScale => Ok(f32::from_bits(reader.read_bits(32)?)),
            Self::Coord => read_coord(reader),
            Self::Quantized(quantized) => quantized.read(reader),
        }
    }
}

impl QAngleDecoder {
    fn new(encoding: &Encoding<'_>) -> Result<Self, DecoderError> {
        let bits = encoding.bit_count.unwrap_or(0);
        let wrong = |decoder, allowed| DecoderError::BitCount {
            decoder,
            bits,
            allowed,
        };
        if encoding.encoder == Some("qangle_pitch_yaw") {
            return match bits {
                0..=32 => Ok(Self::PitchYaw(bits as u8)),
                _ => Err(wrong("a pitch and yaw angle", "0 to 32")),
            };
        }
        // 32 bits mean raw floats, whatever the encoder is called: the server writes them so.
        if bits == 32 {
            return Ok(Self::NoScale);
        }
        if encoding.encoder == Some("qangle_precise") {
            return Ok(Self::Precise);
        }
        match bits {
            0 => Ok(Self::Coords),
            1..=31 => Ok(Self::Bits(bits as u8)),
            _ => Err(wrong("an angle", "0 to 32")),
        }
    }

    fn read(self, reader: &mut BitReader<'_>) -> Result<[f32; 3], Fault> {
        match self {
            Self::NoScale => Ok([
                f32::from_bits(reader.read_bits(32)?),
                f32::from_bits(reader.read_bits(32)?),
                f32::from_bits(reader.read_bits(32)?),
            ]),
            Self::Precise => read_flagged(reader, |reader| read_angle(reader, PRECISE_ANGLE_BITS)),
            Self::Coords => read_flagged(reader, read_coord),
            Self::Bits(bits) => {
                let bits = u32::from(bits);
                Ok([
                    read_angle(reader, bits)?,
                    read_angle(reader, bits)?,
                    read_angle(reader, bits)?,
                ])
            }
            Self::PitchYaw(0 | 32) => Ok([
                f32::from_bits(reader.read_bits(32)?),
                f32::from_bits(reader.read_bits(32)?),
                0.0,
            ]),
            Self::PitchYaw(bits) => {
                let bits = u32::from(bits);
                Ok([read_angle(reader, bits)?, read_angle(reader, bits)?, 0.0])
            }
        }
    }
}

/// The coordinate encoding: flags for an integer and a fractional part, a sign when either is
/// there, the integer part minus one in 14 bits and the fraction in 32nds.
fn read_coord(reader: &mut BitReader<'_>) -> Result<f32, Fault> {
    let has_integer = reader.read_bit()?;
    let has_fraction = reader.read_bit()?;
    if !has_integer && !has_fraction {
        return Ok(0.0);
    }
    let negative = reader.read_bit()?;
    let mut value = 0.0f32;
    if has_integer {
        value = (reader.read_bits(COORD_INTEGER_BITS)? + 1) as f32;
    }
    if has_fraction {
        value += reader.read_bits(COORD_FRACTIONAL_BITS)? as f32 * COORD_RESOLUTION;
    }
    Ok(if negative { -value } else { value })
}

/// A sign bit and 11 bits of a fraction of one.
fn read_normal(reader: &mut BitReader<'_>) -> Result<f32, Fault> {
    let negative = reader.read_bit()?;
    let value = reader.read_bits(NORMAL_FRACTIONAL_BITS)? as f32 * NORMAL_RESOLUTION;
    Ok(if negative { -value } else { value })
}

/// An angle of `bits` bits (1 to 31): a fraction of the full circle in degrees.
fn read_angle(reader: &mut BitReader<'_>, bits: u32) -> Result<f32, Fault> {
    let bits = bits.min(32);
    // The divisor is the game's 32-bit `1 << bits`, which is negative for 31 bits.
    Ok(reader.read_bits(bits)? as f32 * 360.0 / 1i32.wrapping_shl(bits) as f32)
}

/// Three flags, then a number for each component whose flag is set; the others are 0.
fn read_flagged(
    reader: &mut BitReader<'_>,
    mut component: impl FnMut(&mut BitReader<'_>) -> Result<f32, Fault>,
) -> Result<[f32; 3], Fault> {
    let present = [reader.read_bit()?, reader.read_bit()?, reader.read_bit()?];
    let mut values = [0.0f32; 3];
    for (value, present) in values.iter_mut().zip(present) {
        if present {
            *value = component(reader)?;
        }
    }
    Ok(values)
}

fn read_normal_vector(reader: &mut BitReader<'_>) -> Result<[f32; 3], Fault> {
    let has_x = reader.read_bit()?;
    let has_y = reader.read_bit()?;
    let x = if has_x { read_normal(reader)? } else { 0.0 };
    let y = if has_y { read_normal(reader)? } else { 0.0 };
    let negative = reader.read_bit()?;
    let squared = x * x + y * y;
    let mut z = if squared < 1.0 {
        (1.0 - squared).sqrt()
    } else {
        0.0
    };
    if negative {
        z = -z;
    }
    Ok([x, y, z])
}

impl Decoder {
    /// The decoder the game uses for a field of `base_type` (the type without generic arguments,
    /// pointer star and array length, like `float32` or `CHandle`) encoded as `encoding` says.
    ///
    /// A type this crate does not know is read as an unsigned varint, which includes enumerations
    /// and 32-bit integer aliases (`ECourierState`, `AbilityID_t`, `PlayerID_t`). Signed boxed
    /// aliases left on `VarUnsigned32` for wire compatibility can be unzigzagged with
    /// [`Value::as_zigzag_i32`]. 64-bit unsigned aliases (`MatchID_t`, `itemid_t`,
    /// `HeroFacetKey_t`, `ResourceId_t`, `CStrongHandle`, `ButtonBitMask_t`, `TakeDamageFlags_t`)
    /// resolve to [`Decoder::VarUnsigned64`].
    ///
    /// # Errors
    ///
    /// When the encoding is not one a float or angle can be read with.
    pub fn resolve(encoding: &Encoding<'_>, base_type: &str) -> Result<Self, DecoderError> {
        match encoding.encoder {
            Some("fixed8") => {
                return Ok(if base_type == "int8" {
                    Self::Signed(8)
                } else {
                    Self::Unsigned(8)
                });
            }
            Some("fixed64") => return Ok(Self::Fixed64),
            _ => {}
        }
        let vector = |dimensions| -> Result<Self, DecoderError> {
            Ok(Self::Vector {
                dimensions,
                element: FloatDecoder::new(encoding)?,
            })
        };
        match base_type {
            "float32" | "CNetworkedQuantizedFloat" => FloatDecoder::new(encoding).map(Self::Float),
            "QAngle" => QAngleDecoder::new(encoding).map(Self::QAngle),
            "Vector2D" => vector(2),
            "Vector" | "VectorWS" if encoding.encoder == Some("normal") => Ok(Self::VectorNormal),
            "Vector" | "VectorWS" => vector(3),
            "Vector4D" | "Quaternion" => vector(4),
            "CTransform" | "CTransformWS" => vector(6),
            "bool" => Ok(Self::Bool),
            "int8" | "int16" | "int32" | "HeroID_t" => Ok(Self::VarSigned32),
            "int64" => Ok(Self::VarSigned64),
            "uint64" | "CStrongHandle" | "ResourceId_t" | "HeroFacetKey_t" | "MatchID_t"
            | "itemid_t" | "ButtonBitMask_t" | "TakeDamageFlags_t" => Ok(Self::VarUnsigned64),
            "CUtlSymbolLarge" | "char" | "CUtlString" | "CGlobalSymbol" => Ok(Self::String),
            "CUtlBinaryBlock" => Ok(Self::Blob),
            "HSequence" => Ok(Self::MinusOne),
            "GameTime_t" => Ok(Self::Float(FloatDecoder::NoScale)),
            "BloodType" => Ok(Self::Unsigned(8)),
            // Unsigned 8/16/32-bit ints, handles, colors, enumerations, and 32-bit aliases.
            _ => Ok(Self::VarUnsigned32),
        }
    }

    /// Reads one value using Source 2 wire compatibility: a string longer than [`MAX_STRING_BYTES`]
    /// retains its first [`MAX_STRING_BYTES`] bytes and drains the remainder through its NUL
    /// terminator (up to [`MAX_STRING_WIRE_BYTES`]) so the bit stream stays aligned. Use
    /// [`Decoder::decode_strict`] to fail immediately if a string exceeds [`MAX_STRING_BYTES`].
    ///
    /// # Errors
    ///
    /// When the stream ends inside it, or it is malformed: a string exceeding
    /// [`MAX_STRING_WIRE_BYTES`], a binary block above [`MAX_BLOB_BYTES`], or a polymorphic
    /// pointer selecting a type it does not have.
    pub fn decode(&self, reader: &mut BitReader<'_>) -> Result<Value, Fault> {
        self.decode_with_limits(reader, MAX_STRING_BYTES, MAX_BLOB_BYTES, false)
    }

    /// As [`Decoder::decode`], but returns [`Fault::StringTooLong`] if a string reaches
    /// [`MAX_STRING_BYTES`] without a zero terminator instead of retaining a prefix.
    ///
    /// # Errors
    ///
    /// As [`Decoder::decode`], plus [`Fault::StringTooLong`].
    pub fn decode_strict(&self, reader: &mut BitReader<'_>) -> Result<Value, Fault> {
        self.decode_with_limits(reader, MAX_STRING_BYTES, MAX_BLOB_BYTES, true)
    }

    pub(crate) fn decode_with_limits(
        &self,
        reader: &mut BitReader<'_>,
        max_string_bytes: usize,
        max_blob_bytes: usize,
        strict_string: bool,
    ) -> Result<Value, Fault> {
        Ok(match *self {
            Self::Bool | Self::Pointer => Value::Bool(reader.read_bit()?),
            Self::VarUnsigned32 => Value::U32(reader.read_truncated_varint32()?),
            Self::VarSigned32 => Value::I32(reader.read_truncated_signed_varint32()?),
            Self::VarUnsigned64 => Value::U64(reader.read_truncated_varint64()?),
            Self::VarSigned64 => {
                let value = reader.read_truncated_varint64()?;
                Value::I64((value >> 1) as i64 ^ -((value & 1) as i64))
            }
            Self::MinusOne => {
                Value::I32((reader.read_truncated_varint32()? as i32).wrapping_sub(1))
            }
            Self::Unsigned(bits) => Value::U32(reader.read_bits(u32::from(bits).min(32))?),
            Self::Signed(bits) => {
                let bits = u32::from(bits).min(32);
                let unused = 32 - bits;
                Value::I32(
                    (reader.read_bits(bits)?.wrapping_shl(unused) as i32).wrapping_shr(unused),
                )
            }
            Self::Fixed64 => {
                let low = u64::from(reader.read_bits(32)?);
                Value::U64(low | u64::from(reader.read_bits(32)?) << 32)
            }
            Self::String => decode_string(reader, max_string_bytes, strict_string)?,
            Self::Blob => decode_blob(reader, max_blob_bytes)?,
            Self::Float(float) => Value::F32(float.read(reader)?),
            Self::QAngle(angle) => Value::Vector3(angle.read(reader)?),
            Self::Vector {
                dimensions,
                element,
            } => decode_vector(reader, dimensions, element)?,
            Self::VectorNormal => Value::Vector3(read_normal_vector(reader)?),
            Self::PolymorphicPointer { types } => decode_polymorphic(reader, types)?,
        })
    }
}

const _: () = assert!(std::mem::size_of::<Value>() <= 24);

fn decode_string(
    reader: &mut BitReader<'_>,
    max_bytes: usize,
    strict: bool,
) -> Result<Value, Fault> {
    let mut bytes = Vec::new();
    let terminated = reader.read_terminated(&mut bytes, max_bytes)?;
    if !terminated {
        if strict {
            return Err(Fault::StringTooLong {
                limit: max_bytes as u64,
            });
        }
        let drain_limit = MAX_STRING_WIRE_BYTES.saturating_sub(max_bytes);
        if !reader.skip_until_zero(drain_limit)? {
            return Err(Fault::StringTooLong {
                limit: MAX_STRING_WIRE_BYTES as u64,
            });
        }
    }
    Ok(Value::String(bytes.into()))
}

fn decode_blob(reader: &mut BitReader<'_>, max_blob_bytes: usize) -> Result<Value, Fault> {
    let size = reader.read_truncated_varint32()?;
    // Check MAX_BLOB_BYTES first so callers can distinguish hard limit vs remaining budget.
    for limit in [MAX_BLOB_BYTES, max_blob_bytes] {
        if size as usize > limit {
            return Err(Fault::BlobTooLarge {
                size: size.into(),
                limit: limit as u64,
            });
        }
    }
    Ok(Value::Blob(Arc::from(
        reader.read_bytes(size as usize)?.as_ref(),
    )))
}

fn decode_vector(
    reader: &mut BitReader<'_>,
    dimensions: u8,
    element: FloatDecoder,
) -> Result<Value, Fault> {
    Ok(match dimensions {
        2 => Value::Vector2([element.read(reader)?, element.read(reader)?]),
        3 => Value::Vector3([
            element.read(reader)?,
            element.read(reader)?,
            element.read(reader)?,
        ]),
        6 => Value::Transform(Arc::new([
            element.read(reader)?,
            element.read(reader)?,
            element.read(reader)?,
            element.read(reader)?,
            element.read(reader)?,
            element.read(reader)?,
        ])),
        _ => Value::Vector4([
            element.read(reader)?,
            element.read(reader)?,
            element.read(reader)?,
            element.read(reader)?,
        ]),
    })
}

fn decode_polymorphic(reader: &mut BitReader<'_>, types: u16) -> Result<Value, Fault> {
    if !reader.read_bit()? {
        return Ok(Value::Pointer(None));
    }
    let index = reader.read_ubitvar()?;
    if index >= u32::from(types) {
        return Err(Fault::PolymorphicIndex {
            index,
            types: types.into(),
        });
    }
    Ok(Value::Pointer(Some(index)))
}

/// Reads one value of a field with `decoder`; the entry point for reading entity updates.
///
/// # Errors
///
/// See [`Decoder::decode`].
pub fn decode_field(reader: &mut BitReader<'_>, decoder: &Decoder) -> Result<Value, Fault> {
    decoder.decode(reader)
}

impl std::fmt::Display for FloatDecoder {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoScale => formatter.write_str("float32"),
            Self::Coord => formatter.write_str("coord"),
            Self::Quantized(quantized) => write!(
                formatter,
                "quantized:bits={},flags={},min=0x{:08x},max=0x{:08x},multiplier=0x{:08x}",
                quantized.bits(),
                quantized.flags(),
                quantized.min().to_bits(),
                quantized.max().to_bits(),
                quantized.multiplier().to_bits()
            ),
        }
    }
}

/// The decoder and every parameter that changes what it reads, in one word-like string: the
/// form the `dump` example prints.
impl std::fmt::Display for Decoder {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bool => formatter.write_str("bool"),
            Self::VarUnsigned32 => formatter.write_str("varuint32"),
            Self::VarSigned32 => formatter.write_str("varsint32"),
            Self::VarUnsigned64 => formatter.write_str("varuint64"),
            Self::VarSigned64 => formatter.write_str("varsint64"),
            Self::MinusOne => formatter.write_str("varuint32_minus_one"),
            Self::Unsigned(bits) => write!(formatter, "uint:{bits}"),
            Self::Signed(bits) => write!(formatter, "sint:{bits}"),
            Self::Fixed64 => formatter.write_str("uint64:64"),
            Self::String => formatter.write_str("string"),
            Self::Blob => formatter.write_str("blob"),
            Self::Float(float) => float.fmt(formatter),
            Self::QAngle(QAngleDecoder::NoScale) => formatter.write_str("qangle_noscale"),
            Self::QAngle(QAngleDecoder::Precise) => formatter.write_str("qangle_precise"),
            Self::QAngle(QAngleDecoder::Coords) => formatter.write_str("qangle"),
            Self::QAngle(QAngleDecoder::Bits(bits)) => write!(formatter, "qangle_bits:{bits}"),
            Self::QAngle(QAngleDecoder::PitchYaw(bits)) => {
                write!(formatter, "qangle_pitch_yaw:{bits}")
            }
            Self::Vector {
                dimensions,
                element,
            } => write!(formatter, "vector:{dimensions}({element})"),
            Self::VectorNormal => formatter.write_str("vector_normal"),
            Self::Pointer => formatter.write_str("pointer"),
            Self::PolymorphicPointer { .. } => formatter.write_str("polymorphic_pointer"),
        }
    }
}
