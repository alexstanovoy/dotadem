//! Snappy decompression of one raw block (the format of `snappy::RawUncompress`, not the framed
//! stream format), bounded in output size and checked at every element.
//!
//! The format is described in Snappy's public `format_description.txt`: a varint preamble with
//! the uncompressed length, then elements, each starting with a tag byte whose low two bits
//! select a literal (`00`) or a copy with a 1-, 2- or 4-byte offset (`01`, `10`, `11`).

use crate::bytes::Cursor;
use crate::error::Fault;

/// The most output bytes one input byte can encode: a 3-byte copy writes 64 bytes. The preamble
/// is checked against it before anything is allocated, so a few input bytes cannot reserve
/// the whole limit.
const MAX_BYTES_PER_INPUT_BYTE: usize = 22;

/// Decompresses `input`, a Snappy block, to at most `limit` bytes.
///
/// # Errors
///
/// When the declared size is above `limit` or more than the input can encode, an element is
/// cut off, writes past the declared size or copies from before the output's start, or the
/// input ends before the declared size is written.
pub fn decompress(input: &[u8], limit: usize) -> Result<Vec<u8>, Fault> {
    let mut cursor = Cursor::new(input);
    let declared = cursor.varint32("snappy length")?;
    let declared = usize::try_from(declared).unwrap_or(usize::MAX);
    if declared > limit {
        return Err(Fault::DecompressedTooLarge {
            size: declared as u64,
            limit: limit as u64,
        });
    }
    let encodable = cursor.remaining().saturating_mul(MAX_BYTES_PER_INPUT_BYTE);
    if declared > encodable {
        return Err(Fault::SnappyImpossibleLength {
            declared: declared as u64,
            input: cursor.remaining() as u64,
        });
    }
    let mut output = Vec::with_capacity(declared);
    // Every element consumes at least its tag byte, so this ends with the input.
    while cursor.remaining() > 0 {
        let at = cursor.pos();
        let tag = cursor.u8("snappy tag")?;
        let (len, offset) = match tag & 0b11 {
            0b00 => {
                let len = literal_len(&mut cursor, tag)?;
                let room = declared - output.len();
                if len > room as u64 {
                    return Err(Fault::SnappyOverrun {
                        at,
                        len,
                        room,
                        declared,
                    });
                }
                // `len <= room <= declared`: it fits a usize.
                output.extend_from_slice(cursor.take("snappy literal", len as usize)?);
                continue;
            }
            0b01 => {
                let low = cursor.u8("snappy copy offset")?;
                let len = 4 + u64::from((tag >> 2) & 0b111);
                (len, u64::from(tag >> 5) << 8 | u64::from(low))
            }
            0b10 => {
                let offset = u16::from_le_bytes(cursor.array("snappy copy offset")?);
                (1 + u64::from(tag >> 2), u64::from(offset))
            }
            _ => {
                let offset = u32::from_le_bytes(cursor.array("snappy copy offset")?);
                (1 + u64::from(tag >> 2), u64::from(offset))
            }
        };
        copy(&mut output, at, len, offset, declared)?;
    }
    if output.len() != declared {
        return Err(Fault::SnappyShort {
            produced: output.len(),
            declared,
        });
    }
    Ok(output)
}

/// The length of the literal a tag starts: in the tag for up to 60 bytes, else in the 1 to 4
/// bytes after it.
fn literal_len(cursor: &mut Cursor<'_>, tag: u8) -> Result<u64, Fault> {
    let small = u64::from(tag >> 2);
    if small < 60 {
        return Ok(small + 1);
    }
    let extra = (small - 59) as usize;
    let mut bytes = [0u8; 4];
    bytes[..extra].copy_from_slice(cursor.take("snappy literal length", extra)?);
    Ok(u64::from(u32::from_le_bytes(bytes)) + 1)
}

/// Appends `len` bytes starting `offset` bytes before the end of `output`; the source may
/// overlap what is being written (offset below length repeats a pattern).
fn copy(
    output: &mut Vec<u8>,
    at: usize,
    len: u64,
    offset: u64,
    declared: usize,
) -> Result<(), Fault> {
    if offset == 0 {
        return Err(Fault::SnappyZeroOffset { at });
    }
    if offset > output.len() as u64 {
        return Err(Fault::SnappyBackReference {
            at,
            offset,
            produced: output.len(),
        });
    }
    let room = declared - output.len();
    if len > room as u64 {
        return Err(Fault::SnappyOverrun {
            at,
            len,
            room,
            declared,
        });
    }
    // Both fit usize: `offset <= output.len()` and `len <= room`.
    let (len, offset) = (len as usize, offset as usize);
    let start = output.len() - offset;
    if offset == 1 {
        output.resize(output.len() + len, output[start]);
    } else if offset >= len {
        output.extend_from_within(start..start + len);
    } else {
        // Each copy doubles the available prefix of the repeating pattern.
        let mut copied = offset;
        output.extend_from_within(start..start + offset);
        while copied < len {
            let chunk = copied.min(len - copied);
            let prefix = start + offset;
            output.extend_from_within(prefix..prefix + chunk);
            copied += chunk;
        }
    }
    Ok(())
}
