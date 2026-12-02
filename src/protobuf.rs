//! A minimal reader of the protobuf wire format: enough to walk a message's fields and pick
//! one out, with every other field (including groups) skipped. It knows no message
//! definitions.

use crate::bytes::Cursor;
use crate::error::Fault;

/// Deepest nesting of (deprecated) groups a skipped field may have.
pub const MAX_GROUP_DEPTH: usize = 16;

pub(crate) const VARINT: u8 = 0;
pub(crate) const FIXED64: u8 = 1;
pub(crate) const LENGTH_DELIMITED: u8 = 2;
const START_GROUP: u8 = 3;
const END_GROUP: u8 = 4;
pub(crate) const FIXED32: u8 = 5;

/// The value of a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value<'a> {
    /// Wire type 0.
    Varint(u64),
    /// Wire type 1.
    Fixed64(u64),
    /// Wire type 2: a string, bytes or an embedded message.
    Bytes(&'a [u8]),
    /// Wire type 5.
    Fixed32(u32),
}

impl Value<'_> {
    /// The wire type that carries this kind of value.
    #[must_use]
    pub fn wire_type(&self) -> u8 {
        match self {
            Value::Varint(_) => VARINT,
            Value::Fixed64(_) => FIXED64,
            Value::Bytes(_) => LENGTH_DELIMITED,
            Value::Fixed32(_) => FIXED32,
        }
    }
}

/// A field: its number and its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field<'a> {
    /// The field number.
    pub number: u32,
    /// The value.
    pub value: Value<'a>,
}

/// The fields of a message in order; groups are skipped, not yielded. Ends after the first
/// error.
#[derive(Clone, Debug)]
pub struct Fields<'a> {
    cursor: Cursor<'a>,
    failed: bool,
}

impl<'a> Fields<'a> {
    /// The fields of `message`.
    pub fn new(message: &'a [u8]) -> Self {
        Self {
            cursor: Cursor::new(message),
            failed: false,
        }
    }

    /// The offset of the next field; after an error, past the bytes read before it failed.
    #[must_use]
    pub fn offset(&self) -> usize {
        self.cursor.pos()
    }

    /// The next field paired with its starting byte offset, or the offset and fault on error.
    #[inline]
    pub(crate) fn next_with_offset(
        &mut self,
    ) -> Option<Result<(usize, Field<'a>), (usize, Fault)>> {
        let offset = self.offset();
        Some(self.next()?.map(|f| (offset, f)).map_err(|e| (offset, e)))
    }

    #[inline]
    fn read(&mut self) -> Result<Option<Field<'a>>, Fault> {
        // A group's fields are skipped, so more than one tag may be read for one field.
        loop {
            if self.cursor.remaining() == 0 {
                return Ok(None);
            }
            let (number, wire_type) = self.tag()?;
            if wire_type == START_GROUP {
                self.skip_group(number)?;
                continue;
            }
            if wire_type == END_GROUP {
                return Err(Fault::ProtobufGroupMismatch { field: number });
            }
            let value = self.value(number, wire_type)?;
            return Ok(Some(Field { number, value }));
        }
    }

    fn tag(&mut self) -> Result<(u32, u8), Fault> {
        let tag = self.cursor.varint32("field tag")?;
        let (number, wire_type) = (tag >> 3, (tag & 7) as u8);
        if number == 0 {
            return Err(Fault::ProtobufFieldZero);
        }
        Ok((number, wire_type))
    }

    fn value(&mut self, field: u32, wire_type: u8) -> Result<Value<'a>, Fault> {
        Ok(match wire_type {
            VARINT => Value::Varint(self.cursor.varint64("varint field")?),
            FIXED64 => Value::Fixed64(u64::from_le_bytes(self.cursor.array("fixed64 field")?)),
            LENGTH_DELIMITED => {
                let len = self.cursor.varint32("field length")?;
                // A length above usize::MAX is above any slice, so `take` reports it.
                let len = usize::try_from(len).unwrap_or(usize::MAX);
                Value::Bytes(self.cursor.take("length-delimited field", len)?)
            }
            FIXED32 => Value::Fixed32(u32::from_le_bytes(self.cursor.array("fixed32 field")?)),
            // Groups are handled by the callers; 6 and 7 do not exist.
            wire_type => return Err(Fault::ProtobufWireType { field, wire_type }),
        })
    }

    /// Skips the fields up to the end tag of the group `number` just opened, with nested
    /// groups, in a loop bounded by [`MAX_GROUP_DEPTH`] and the message's length.
    fn skip_group(&mut self, number: u32) -> Result<(), Fault> {
        let mut open = [0u32; MAX_GROUP_DEPTH];
        let mut depth = 1;
        open[0] = number;
        while depth > 0 {
            let (number, wire_type) = self.tag()?;
            match wire_type {
                START_GROUP => {
                    if depth == MAX_GROUP_DEPTH {
                        return Err(Fault::ProtobufGroupDepth {
                            limit: MAX_GROUP_DEPTH,
                        });
                    }
                    open[depth] = number;
                    depth += 1;
                }
                END_GROUP => {
                    if open[depth - 1] != number {
                        return Err(Fault::ProtobufGroupMismatch { field: number });
                    }
                    depth -= 1;
                }
                other => {
                    self.value(number, other)?;
                }
            }
        }
        Ok(())
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = Result<Field<'a>, Fault>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        match self.read() {
            Ok(field) => field.map(Ok),
            Err(fault) => {
                self.failed = true;
                Some(Err(fault))
            }
        }
    }
}

impl std::iter::FusedIterator for Fields<'_> {}

/// The value of the length-delimited field `number` of `message` (the last one, as protobuf
/// has it when a field is repeated), or `None` when it has none; every other field is skipped.
///
/// # Errors
///
/// With the offset in `message` of the field that failed: when the message is malformed or
/// the field is not length-delimited.
pub fn bytes_field(message: &[u8], number: u32) -> Result<Option<&[u8]>, (usize, Fault)> {
    let mut fields = Fields::new(message);
    let mut found = None;
    while let Some(next) = fields.next_with_offset() {
        let (offset, field) = next?;
        if field.number != number {
            continue;
        }
        match field.value {
            Value::Bytes(bytes) => found = Some(bytes),
            other => {
                return Err((
                    offset,
                    Fault::ProtobufUnexpectedWireType {
                        field: number,
                        found: other.wire_type(),
                        expected: LENGTH_DELIMITED,
                    },
                ));
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_offset_advances_after_success_and_truncated_value() {
        let mut fields = Fields::new(&[0x08, 0x96, 0x01, 0x12, 0x02, b'x']);
        assert_eq!(fields.offset(), 0);
        assert_eq!(
            fields.next(),
            Some(Ok(Field {
                number: 1,
                value: Value::Varint(150)
            }))
        );
        assert_eq!(fields.offset(), 3);
        let error = Fault::Truncated {
            what: "length-delimited field",
            needed: 2,
            available: 1,
        };
        assert_eq!(fields.next(), Some(Err(error)));
        assert_eq!(fields.offset(), 5);
        assert_eq!(fields.next(), None);
    }
}
