//! Quantized floats: a float in a range stored as a number of bits, with flags that reserve
//! the range's ends and zero.
//!
//! The server quantizes a float to `bits` bits between a minimum and a maximum; the flags make
//! the bounds (or zero, or whole numbers) exact. The reader needs the range the server ended up
//! with, which is not the one the field declares: rounding flags shrink the range by one step,
//! and the "integers exactly" flag replaces it. [`Quantized::new`] repeats that arithmetic, in
//! the same single-precision operations, so that decoded values are bit for bit the server's.

use crate::bits::BitReader;
use crate::decoder::DecoderError;
use crate::error::Fault;

/// The value the minimum is rounded to is stored as a flag instead of a number.
const ROUND_DOWN: u8 = 0x1;
/// The value the maximum is rounded to is stored as a flag instead of a number.
const ROUND_UP: u8 = 0x2;
/// Zero is stored as a flag instead of a number.
const ENCODE_ZERO_EXACTLY: u8 = 0x4;
/// The range is whole numbers.
const ENCODE_INTEGERS_EXACTLY: u8 = 0x8;
/// The flags the field's encode flags are reduced to.
pub(crate) const FLAGS_MASK: u8 = 0xF;

/// The most bits a quantized float has. Fields declare 32 or more for floats that are not
/// quantized at all, and those are not read as quantized floats.
pub const MAX_BITS: u32 = 31;

/// A quantized float, ready to read: the bits, the range and the flags as they apply to reading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quantized {
    bits: u8,
    flags: u8,
    min: f32,
    max: f32,
    multiplier: f32,
}

/// The bits a number needs, as the game counts them (one more than the highest set bit for
/// numbers that have one).
fn bits_needed(mut number: i64) -> u32 {
    if number == 0 {
        return 0;
    }
    let mut bits = 32;
    for (limit, shift) in [
        (0xFFFF, 16),
        (0xFF_FFFF, 8),
        (0xFFF_FFFF, 4),
        (0x3FFF_FFFF, 2),
        (0x7FFF_FFFF, 1),
    ] {
        if number <= limit {
            bits -= shift;
            number <<= shift;
        }
    }
    bits
}

/// What the flags amount to for a range, before the range is adjusted: zero as a flag is only
/// kept when zero is strictly inside the range, and is otherwise the rounding of an end.
fn effective_flags(mut flags: u8, min: f32, max: f32) -> u8 {
    if (min == 0.0 && flags & ROUND_DOWN != 0) || (max == 0.0 && flags & ROUND_UP != 0) {
        flags &= !ENCODE_ZERO_EXACTLY;
    }
    if min == 0.0 && flags & ENCODE_ZERO_EXACTLY != 0 {
        flags |= ROUND_DOWN;
        flags &= !ENCODE_ZERO_EXACTLY;
    }
    if max == 0.0 && flags & ENCODE_ZERO_EXACTLY != 0 {
        flags |= ROUND_UP;
        flags &= !ENCODE_ZERO_EXACTLY;
    }
    if !(min < 0.0 && max > 0.0) {
        flags &= !ENCODE_ZERO_EXACTLY;
    }
    if flags & ENCODE_INTEGERS_EXACTLY != 0 {
        flags &= !(ROUND_UP | ROUND_DOWN | ENCODE_ZERO_EXACTLY);
    }
    flags
}

/// The factor that maps a range onto the numbers of `bits` bits, lowered a little when the range is
/// too fine for single precision to keep the top number inside.
fn range_multiplier(bits: u32, range: f32) -> Option<f32> {
    if !range.is_finite() {
        return None;
    }
    let high: i64 = (1 << bits) - 1;
    let overflows = |multiplier: f32| {
        let scaled = multiplier * range;
        !scaled.is_finite() || scaled as i64 > high || f64::from(scaled) > high as f64
    };
    let mut multiplier = if f64::from(range.abs()) <= 0.001 {
        high as f32
    } else {
        high as f32 / range
    };
    if !multiplier.is_finite() {
        return None;
    }
    if overflows(multiplier) {
        let lowered = [0.9999f32, 0.99, 0.9, 0.8, 0.7]
            .into_iter()
            .map(|factor| (high as f32 / range) * factor)
            .find(|&candidate| candidate.is_finite() && !overflows(candidate))?;
        multiplier = lowered;
    }
    Some(multiplier)
}

impl Quantized {
    /// The reading of a float declared with `bits` bits (1 to [`MAX_BITS`]), `flags` (the low four
    /// bits of the field's encode flags) and the range `min` to `max`.
    ///
    /// # Errors
    ///
    /// When the bits are out of range, the range is not finite or single precision cannot
    /// represent it with them.
    pub fn new(bits: u32, flags: u8, min: f32, max: f32) -> Result<Self, DecoderError> {
        if !(1..=MAX_BITS).contains(&bits) {
            return Err(DecoderError::QuantizedBits { bits: bits.into() });
        }
        if !min.is_finite() || !max.is_finite() {
            return Err(DecoderError::QuantizedRange { bits, min, max });
        }
        let declared = flags & FLAGS_MASK;
        let mut encoded = effective_flags(declared, min, max);
        let (mut bits, mut min, mut max) = (bits, min, max);
        let step = |range: f32, bits: u32| range / 1i32.wrapping_shl(bits) as f32;

        if declared & ROUND_DOWN != 0 {
            max -= step(max - min, bits);
        } else if declared & ROUND_UP != 0 {
            min += step(max - min, bits);
        }
        if declared & ENCODE_INTEGERS_EXACTLY != 0 {
            // The game computes the span as minimum minus maximum, so the span is 1 unless the range is
            // reversed, and the integer range two numbers wide.
            let span = i64::from((min as i32).wrapping_sub(max as i32)).max(1);
            let true_range = 1i32.wrapping_shl(bits_needed(span));
            let mut needed = bits;
            while 1i32.wrapping_shl(needed) < true_range {
                needed += 1;
                if needed > MAX_BITS {
                    return Err(DecoderError::QuantizedBits {
                        bits: needed.into(),
                    });
                }
            }
            bits = bits.max(needed);
            let float_range = true_range as f32;
            max = min + float_range - step(float_range, bits);
        }

        if !min.is_finite() || !max.is_finite() || !(max - min).is_finite() {
            return Err(DecoderError::QuantizedRange { bits, min, max });
        }
        let range_factor = range_multiplier(bits, max - min)
            .ok_or(DecoderError::QuantizedRange { bits, min, max })?;
        if range_factor == 0.0 {
            return Err(DecoderError::QuantizedRange { bits, min, max });
        }
        let decode_multiplier = 1.0 / (1i32.wrapping_shl(bits).wrapping_sub(1)) as f32;

        // A flag whose value the quantizer reaches anyway is never written.
        let quantize = |value: f32| {
            if value < min {
                min
            } else if value > max {
                max
            } else {
                let steps = ((value - min) * range_factor) as i32;
                min + (max - min) * (steps as f32 * decode_multiplier)
            }
        };
        if encoded & ROUND_DOWN != 0 && quantize(min) == min {
            encoded &= !ROUND_DOWN;
        }
        if encoded & ROUND_UP != 0 && quantize(max) == max {
            encoded &= !ROUND_UP;
        }
        if encoded & ENCODE_ZERO_EXACTLY != 0 && quantize(0.0) == 0.0 {
            encoded &= !ENCODE_ZERO_EXACTLY;
        }

        Ok(Self {
            bits: bits as u8,
            flags: encoded,
            min,
            max,
            multiplier: decode_multiplier,
        })
    }

    /// How many bits the number takes.
    #[must_use]
    pub fn bits(&self) -> u32 {
        self.bits.into()
    }

    /// The flags that apply to reading: those of the field, as far as they are written to the
    /// stream (bit 0 round down, 1 round up, 2 zero exactly; each is a flag bit before the number).
    #[must_use]
    pub fn flags(&self) -> u8 {
        self.flags
    }

    /// The least value, after the range was adjusted.
    #[must_use]
    pub fn min(&self) -> f32 {
        self.min
    }

    /// The greatest value, after the range was adjusted.
    #[must_use]
    pub fn max(&self) -> f32 {
        self.max
    }

    /// What the number is multiplied with: one over the greatest number.
    #[must_use]
    pub fn multiplier(&self) -> f32 {
        self.multiplier
    }

    /// Reads one value.
    ///
    /// # Errors
    ///
    /// When the stream ends inside it.
    pub fn read(&self, reader: &mut BitReader<'_>) -> Result<f32, Fault> {
        if self.flags & ROUND_DOWN != 0 && reader.read_bit()? {
            return Ok(self.min);
        }
        if self.flags & ROUND_UP != 0 && reader.read_bit()? {
            return Ok(self.max);
        }
        if self.flags & ENCODE_ZERO_EXACTLY != 0 && reader.read_bit()? {
            return Ok(0.0);
        }
        let number = reader.read_bits(self.bits())?;
        Ok(self.min + (self.max - self.min) * (number as f32 * self.multiplier))
    }
}
