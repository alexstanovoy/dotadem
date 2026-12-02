use crate::error::Fault;

/// A bounds-checked reader over a byte slice.
#[derive(Clone, Debug)]
pub(crate) struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    #[inline]
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    #[inline]
    pub(crate) fn pos(&self) -> usize {
        self.pos
    }

    #[inline]
    pub(crate) fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    #[inline]
    pub(crate) fn take(&mut self, what: &'static str, len: usize) -> Result<&'a [u8], Fault> {
        let end = self
            .pos
            .checked_add(len)
            .filter(|&end| end <= self.data.len())
            .ok_or(Fault::Truncated {
                what,
                needed: len as u64,
                available: self.remaining() as u64,
            })?;
        let bytes = &self.data[self.pos..end];
        self.pos = end;
        Ok(bytes)
    }

    #[inline]
    pub(crate) fn array<const N: usize>(&mut self, what: &'static str) -> Result<[u8; N], Fault> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(what, N)?);
        Ok(out)
    }

    #[inline]
    pub(crate) fn u8(&mut self, what: &'static str) -> Result<u8, Fault> {
        let byte = *self.data.get(self.pos).ok_or(Fault::Truncated {
            what,
            needed: 1,
            available: 0,
        })?;
        self.pos += 1;
        Ok(byte)
    }

    #[inline]
    pub(crate) fn varint32(&mut self, what: &'static str) -> Result<u32, Fault> {
        varint(what, 32, || self.u8(what)).map(|value| value as u32)
    }

    #[inline]
    pub(crate) fn varint64(&mut self, what: &'static str) -> Result<u64, Fault> {
        varint(what, 64, || self.u8(what))
    }
}

/// A little-endian base-128 varint of at most `bits` (32 or 64) bits, from `next_byte`. The
/// length is bounded by the width of the type, and bits above it are an error rather than
/// silently dropped.
#[inline]
pub(crate) fn varint(
    what: &'static str,
    bits: u32,
    mut next_byte: impl FnMut() -> Result<u8, Fault>,
) -> Result<u64, Fault> {
    assert!(bits == 32 || bits == 64, "varints are 32 or 64 bits wide");
    let last_group = bits.div_ceil(7) - 1;
    let mut value = 0u64;
    for group in 0..last_group {
        let byte = next_byte()?;
        if byte < 0x80 {
            return Ok(value | (u64::from(byte) << (7 * group)));
        }
        value |= u64::from(byte & 0x7f) << (7 * group);
    }
    let last = u64::from(next_byte()?);
    let shift = 7 * last_group;
    if last >= 1 << (bits - shift) {
        return Err(Fault::VarintOverflow { what, bits });
    }
    Ok(value | (last << shift))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_reads_each_byte_once_and_reports_end_position() {
        let mut cursor = Cursor::new(&[0x12, 0x34]);
        assert_eq!(cursor.u8("byte"), Ok(0x12));
        assert_eq!((cursor.pos(), cursor.remaining()), (1, 1));
        assert_eq!(cursor.u8("byte"), Ok(0x34));
        assert_eq!(
            cursor.u8("byte"),
            Err(Fault::Truncated {
                what: "byte",
                needed: 1,
                available: 0
            })
        );
        assert_eq!((cursor.pos(), cursor.remaining()), (2, 0));
    }
}
