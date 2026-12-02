//! A bounded little-endian bit reader: the bit order of Source 2's net message streams, where
//! the first bit read is the lowest bit of the first byte.

use std::borrow::Cow;

use crate::bytes::varint;
use crate::error::Fault;

/// Reads bits, ubitvars, varints and byte runs from a slice, every read range-checked.
#[derive(Clone, Debug)]
pub struct BitReader<'a> {
    data: &'a [u8],
    /// The bit the next read starts at; at most `data.len() * 8`.
    position: u64,
}

impl<'a> BitReader<'a> {
    /// A reader at the first bit of `data`.
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, position: 0 }
    }

    /// The bit the next read starts at.
    #[must_use]
    pub fn position(&self) -> u64 {
        self.position
    }

    /// How many bits are left to read.
    #[must_use]
    pub fn bits_left(&self) -> u64 {
        self.data.len() as u64 * 8 - self.position
    }

    /// Reads `count` bits (0 to 32) as a little-endian number.
    ///
    /// # Errors
    ///
    /// When fewer bits are left.
    ///
    /// # Panics
    ///
    /// When `count` is above 32: a caller's mistake, not an input's.
    #[inline]
    pub fn read_bits(&mut self, count: u32) -> Result<u32, Fault> {
        assert!(
            count <= 32,
            "read_bits reads at most 32 bits, asked for {count}"
        );
        self.check("bits", u64::from(count))?;
        let value = self.peek_unchecked(count);
        self.position += u64::from(count);
        Ok(value)
    }

    /// Reads one bit.
    ///
    /// # Errors
    ///
    /// When the stream has ended.
    #[inline]
    pub fn read_bit(&mut self) -> Result<bool, Fault> {
        let byte = self
            .data
            .get((self.position / 8) as usize)
            .ok_or(Fault::TruncatedBits {
                what: "bits",
                needed: 1,
                available: 0,
            })?;
        let value = byte & (1 << (self.position % 8)) != 0;
        self.position += 1;
        Ok(value)
    }

    /// The next `count` bits (0 to 32) without reading them; bits past the end of the stream
    /// are zero.
    ///
    /// # Panics
    ///
    /// When `count` is above 32: a caller's mistake, not an input's.
    #[must_use]
    #[inline]
    pub fn peek_bits(&self, count: u32) -> u32 {
        assert!(
            count <= 32,
            "peek_bits reads at most 32 bits, asked for {count}"
        );
        self.peek_unchecked(count)
    }

    /// Reads up to 32 bits starting at `self.position` without advancing; past-end bits are zero.
    #[inline]
    fn peek_unchecked(&self, count: u32) -> u32 {
        let byte = (self.position / 8) as usize;
        let shift = self.position % 8;
        let data = &self.data[byte..];
        let word = if count <= 8 {
            match data.first_chunk() {
                Some(bytes) => u64::from(u16::from_le_bytes(*bytes)),
                None => u64::from(data.first().copied().unwrap_or(0)),
            }
        } else if let Some(bytes) = data.first_chunk() {
            u64::from_le_bytes(*bytes)
        } else {
            let mut bytes = [0; 8];
            bytes[..data.len()].copy_from_slice(data);
            u64::from_le_bytes(bytes)
        };
        ((word >> shift) & ((1u64 << count) - 1)) as u32
    }

    /// Skips `count` bits.
    ///
    /// # Errors
    ///
    /// When fewer bits are left.
    #[inline]
    pub fn skip_bits(&mut self, what: &'static str, count: u64) -> Result<(), Fault> {
        self.check(what, count)?;
        self.position += count;
        Ok(())
    }

    /// Reads a Source 2 "ubitvar": 6 bits whose bits 4 and 5 select 0, 4, 8 or 28 more bits;
    /// the low 4 bits of the first group are the number's low bits and the extra bits sit above
    /// them. Matches `ReadUBitVar` of the open-source Source 2 demo parsers (Manta, Clarity).
    ///
    /// # Errors
    ///
    /// When the stream ends inside the number.
    #[inline]
    pub fn read_ubitvar(&mut self) -> Result<u32, Fault> {
        let first = self.read_bits(6)?;
        let extra_bits = match first & 0x30 {
            0x00 => return Ok(first),
            0x10 => 4,
            0x20 => 8,
            _ => 28,
        };
        Ok((first & 0xf) | (self.read_bits(extra_bits)? << 4))
    }

    /// Reads a protobuf varint of at most 32 bits, a byte at a time.
    ///
    /// # Errors
    ///
    /// When the stream ends inside the number or it is longer than 5 bytes or above `u32::MAX`.
    pub fn read_varint32(&mut self) -> Result<u32, Fault> {
        varint("varint", 32, || self.read_bits(8).map(|byte| byte as u8)).map(|value| value as u32)
    }

    /// Reads a protobuf varint of at most 64 bits, a byte at a time.
    ///
    /// # Errors
    ///
    /// When the stream ends inside the number or it is longer than 10 bytes or above `u64::MAX`.
    pub fn read_varint64(&mut self) -> Result<u64, Fault> {
        varint("varint", 64, || self.read_bits(8).map(|byte| byte as u8))
    }

    /// Reads a varint the way the game's own reader does, which entity fields are written for:
    /// at most 5 bytes, the 5th ends the number whatever its top bit says, and the bits above
    /// 32 are dropped. A field the game declares as 64 bits wide under a name this crate
    /// does not know (an alias of `uint64`) is read as a 32-bit one by the readers that follow
    /// the game, and arrives here with its high bits dropped.
    ///
    /// # Errors
    ///
    /// When the stream ends inside the number.
    #[inline]
    pub fn read_truncated_varint32(&mut self) -> Result<u32, Fault> {
        Ok(self.read_truncated_varint(5)? as u32)
    }

    /// Reads a zigzag varint of 32 bits as [`read_truncated_varint32`](Self::read_truncated_varint32)
    /// does. The sign is undone on all the 35 bits the 5 bytes hold, and the result then cut to 32,
    /// as the game's reader does.
    ///
    /// # Errors
    ///
    /// When the stream ends inside the number.
    #[inline]
    pub fn read_truncated_signed_varint32(&mut self) -> Result<i32, Fault> {
        let wide = self.read_truncated_varint(5)?;
        Ok(((wide >> 1) ^ (wide & 1).wrapping_neg()) as i32)
    }

    /// As [`read_truncated_varint32`](Self::read_truncated_varint32) for 64 bits and 10 bytes.
    ///
    /// # Errors
    ///
    /// When the stream ends inside the number.
    #[inline]
    pub fn read_truncated_varint64(&mut self) -> Result<u64, Fault> {
        self.read_truncated_varint(10)
    }

    #[inline]
    fn read_truncated_varint(&mut self, bytes: u32) -> Result<u64, Fault> {
        let mut value = 0u64;
        for group in 0..bytes {
            let byte = self.read_bits(8)?;
            value |= u64::from(byte & 0x7f) << (7 * group);
            if byte & 0x80 == 0 {
                break;
            }
        }
        Ok(value)
    }

    /// Reads `len` bytes starting at the current bit, which need not be on a byte boundary:
    /// the bytes are borrowed when it is and copied when it is not.
    ///
    /// # Errors
    ///
    /// When fewer bytes are left.
    pub fn read_bytes(&mut self, len: usize) -> Result<Cow<'a, [u8]>, Fault> {
        let needed = u64::try_from(len)
            .ok()
            .and_then(|n| n.checked_mul(8))
            .ok_or_else(|| Fault::TruncatedBits {
                what: "bytes",
                needed: u64::MAX,
                available: self.bits_left(),
            })?;
        self.check("bytes", needed)?;
        let start = (self.position / 8) as usize;
        let shift = (self.position % 8) as u32;
        self.position += needed;
        if shift == 0 {
            return Ok(Cow::Borrowed(&self.data[start..start + len]));
        }
        Ok(Cow::Owned(
            shifted_bytes(&self.data[start..=start + len], shift).collect(),
        ))
    }

    /// Reads up to `limit` payload bytes up to a terminating zero byte, appending the payload
    /// bytes to `out` (the zero is consumed and not stored). Returns whether the zero was found
    /// within `limit` payload bytes.
    ///
    /// # Errors
    ///
    /// When the stream ends before the zero byte or before checking the byte following the
    /// `limit`th payload byte.
    pub fn read_terminated(&mut self, out: &mut Vec<u8>, limit: usize) -> Result<bool, Fault> {
        for _ in 0..limit {
            match self.read_bits(8)? as u8 {
                0 => return Ok(true),
                byte => out.push(byte),
            }
        }
        self.check("bits", 8)?;
        if self.peek_bits(8) == 0 {
            let _ = self.read_bits(8)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Skips up to `limit` non-zero payload bytes until a terminating zero byte is consumed.
    /// Returns whether the zero byte was found within `limit` payload bytes.
    ///
    /// # Errors
    ///
    /// When the stream ends before the zero byte or before checking the byte following the
    /// `limit`th payload byte.
    pub fn skip_until_zero(&mut self, limit: usize) -> Result<bool, Fault> {
        for _ in 0..limit {
            if self.read_bits(8)? == 0 {
                return Ok(true);
            }
        }
        self.check("bits", 8)?;
        if self.peek_bits(8) == 0 {
            let _ = self.read_bits(8)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Appends `count` bits to `out` as bytes, lowest bit first; a last partial byte has its
    /// unused high bits zero.
    ///
    /// # Errors
    ///
    /// When fewer bits are left.
    pub fn read_bits_into(&mut self, count: u64, out: &mut Vec<u8>) -> Result<(), Fault> {
        self.check("bits", count)?;
        let whole =
            usize::try_from(count / 8).expect("the bits are in the data, which is in memory");
        let start = (self.position / 8) as usize;
        let shift = (self.position % 8) as u32;
        if shift == 0 {
            out.extend_from_slice(&self.data[start..start + whole]);
        } else {
            out.extend(shifted_bytes(&self.data[start..=start + whole], shift));
        }
        self.position += (whole as u64) * 8;
        let rest = (count % 8) as u32;
        if rest > 0 {
            out.push(self.read_bits(rest)? as u8);
        }
        Ok(())
    }

    #[inline]
    fn check(&self, what: &'static str, needed: u64) -> Result<(), Fault> {
        let available = self.bits_left();
        if needed > available {
            return Err(Fault::TruncatedBits {
                what,
                needed,
                available,
            });
        }
        Ok(())
    }
}

// A shifted run needs one extra source byte for the high bits of its last byte.
fn shifted_bytes(data: &[u8], shift: u32) -> impl ExactSizeIterator<Item = u8> + '_ {
    data.iter()
        .zip(&data[1..])
        .map(move |(&low, &high)| (low >> shift) | (high << (8 - shift)))
}
