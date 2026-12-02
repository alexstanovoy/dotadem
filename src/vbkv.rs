//! Bounded, zero-allocation reader for Valve Binary KeyValues1 (`VBKV`) payloads, such as
//! `CSVCMsg_GameSessionConfiguration.data`, `CSVCMsg_CmdKeyValues.data`, and
//! `CSVCMsg_Menu.menu_key_values`.

use std::iter::FusedIterator;

/// Magic header of a Valve Binary KeyValues1 payload.
pub const MAGIC: [u8; 4] = *b"VBKV";
/// Header size: 4-byte magic plus 4-byte little-endian CRC32.
pub const HEADER_BYTES: usize = 8;
/// Deepest section nesting allowed by [`VbkvReader`].
pub const MAX_DEPTH: usize = 32;

const TYPE_SECTION: u8 = 0x00;
const TYPE_STRING: u8 = 0x01;
const TYPE_I32: u8 = 0x02;
const TYPE_F32: u8 = 0x03;
const TYPE_PTR: u8 = 0x04;
const TYPE_WSTRING: u8 = 0x05;
const TYPE_COLOR: u8 = 0x06;
const TYPE_U64: u8 = 0x07;
const TYPE_COMPILED_INT_BYTE: u8 = 0x08;
const TYPE_COMPILED_INT_0: u8 = 0x09;
const TYPE_COMPILED_INT_1: u8 = 0x0a;
const TYPE_END: u8 = 0x0b;

/// Why a `VBKV` payload could not be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum VbkvError {
    /// Payload does not start with `VBKV`.
    #[error("VBKV magic is {found:02x?}, expected VBKV (56 42 4b 56)")]
    BadMagic {
        /// The first 4 bytes found.
        found: [u8; 4],
    },
    /// Payload ends inside the header, a key/string, or a scalar value.
    #[error("VBKV payload truncated while reading {what} at byte {offset}")]
    Truncated {
        /// What was being read.
        what: &'static str,
        /// Byte offset where truncation occurred.
        offset: usize,
    },
    /// A key or string value is not valid UTF-8.
    #[error("VBKV {what} at byte {offset} is not valid UTF-8")]
    InvalidUtf8 {
        /// Whether it was a key or string value.
        what: &'static str,
        /// Byte offset where the string began.
        offset: usize,
    },
    /// An unrecognized entry type tag was encountered.
    #[error("VBKV unknown entry type 0x{tag:02x} at byte {offset}")]
    UnknownType {
        /// The type byte.
        tag: u8,
        /// Byte offset of the type tag.
        offset: usize,
    },
    /// Nested sections exceed [`MAX_DEPTH`].
    #[error("VBKV section nesting exceeds {limit} levels at byte {offset}")]
    DepthExceeded {
        /// Maximum allowed depth.
        limit: usize,
        /// Byte offset of the offending section.
        offset: usize,
    },
    /// Extra bytes remain after the root section terminator.
    #[error("VBKV payload has {remaining} trailing bytes after root terminator at byte {offset}")]
    TrailingBytes {
        /// Offset of the first trailing byte.
        offset: usize,
        /// Number of trailing bytes.
        remaining: usize,
    },
    /// A wide string (`TYPE_WSTRING`) declared a negative character count.
    #[error("VBKV negative wstring length {length} at byte {offset}")]
    InvalidLength {
        /// The signed 16-bit character count read from the stream.
        length: i16,
        /// Byte offset of the length field.
        offset: usize,
    },
    /// Payload ended while one or more sections were still open.
    #[error("VBKV payload ended with {open_sections} unclosed sections")]
    UnclosedSections {
        /// Number of open sections at EOF.
        open_sections: usize,
    },
}

/// One event yielded by [`VbkvReader`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum KeyValueEvent<'a> {
    /// Enters a nested subkey section.
    BeginSection {
        /// The section name.
        name: &'a str,
    },
    /// Leaves the most recently opened subkey section.
    EndSection,
    /// A UTF-8 string entry.
    String {
        /// The entry key.
        name: &'a str,
        /// The string value.
        value: &'a str,
    },
    /// A signed 32-bit integer entry.
    I32 {
        /// The entry key.
        name: &'a str,
        /// The integer value.
        value: i32,
    },
    /// A 32-bit floating-point entry.
    F32 {
        /// The entry key.
        name: &'a str,
        /// The float value.
        value: f32,
    },
    /// A 32-bit pointer/unsigned integer entry.
    Ptr {
        /// The entry key.
        name: &'a str,
        /// The raw value.
        value: u32,
    },
    /// A UTF-16LE wide string entry (`TYPE_WSTRING`), stored as raw little-endian code-unit bytes.
    WString {
        /// The entry key.
        name: &'a str,
        /// The UTF-16LE code-unit bytes (always an even byte length).
        value: &'a [u8],
    },
    /// A 4-byte RGBA color entry.
    Color {
        /// The entry key.
        name: &'a str,
        /// The RGBA bytes.
        value: [u8; 4],
    },
    /// An unsigned 64-bit integer entry.
    U64 {
        /// The entry key.
        name: &'a str,
        /// The 64-bit value.
        value: u64,
    },
}

/// Zero-allocation streaming reader over a Valve Binary KeyValues1 (`VBKV`) byte slice.
/// Ends after the root terminator or the first error.
#[derive(Clone, Debug)]
pub struct VbkvReader<'a> {
    data: &'a [u8],
    pos: usize,
    crc32: u32,
    depth: usize,
    done: bool,
}

impl<'a> VbkvReader<'a> {
    /// Validates the `VBKV` header and prepares a streaming reader.
    ///
    /// # Errors
    ///
    /// Returns [`VbkvError::Truncated`] if `data` is shorter than 8 bytes, or
    /// [`VbkvError::BadMagic`] if the first 4 bytes are not `VBKV`.
    pub fn new(data: &'a [u8]) -> Result<Self, VbkvError> {
        if data.len() < HEADER_BYTES {
            return Err(VbkvError::Truncated {
                what: "header",
                offset: 0,
            });
        }
        let magic: [u8; 4] = data[..4].try_into().expect("checked length >= 8");
        if magic != MAGIC {
            return Err(VbkvError::BadMagic { found: magic });
        }
        let crc32 = u32::from_le_bytes(data[4..8].try_into().expect("checked length >= 8"));
        Ok(Self {
            data,
            pos: HEADER_BYTES,
            crc32,
            depth: 0,
            done: false,
        })
    }

    /// The CRC32 stored in the `VBKV` header.
    #[must_use]
    pub fn crc32(&self) -> u32 {
        self.crc32
    }

    /// Current section nesting depth.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.depth
    }

    fn read_cstr(&mut self, what: &'static str) -> Result<&'a str, VbkvError> {
        let start = self.pos;
        let Some(rel_nul) = self.data[start..].iter().position(|&b| b == 0) else {
            return Err(VbkvError::Truncated {
                what,
                offset: start,
            });
        };
        let slice = &self.data[start..start + rel_nul];
        self.pos = start + rel_nul + 1;
        std::str::from_utf8(slice).map_err(|_| VbkvError::InvalidUtf8 {
            what,
            offset: start,
        })
    }

    fn read_bytes<const N: usize>(&mut self, what: &'static str) -> Result<[u8; N], VbkvError> {
        let start = self.pos;
        let Some(slice) = self.data.get(start..start + N) else {
            return Err(VbkvError::Truncated {
                what,
                offset: start,
            });
        };
        self.pos = start + N;
        Ok(slice.try_into().expect("exact slice length"))
    }

    fn read_next(&mut self) -> Result<Option<KeyValueEvent<'a>>, VbkvError> {
        if self.pos >= self.data.len() {
            if self.depth > 0 {
                return Err(VbkvError::UnclosedSections {
                    open_sections: self.depth,
                });
            }
            return Ok(None);
        }
        let tag_offset = self.pos;
        let tag = self.data[self.pos];
        self.pos += 1;
        if tag == TYPE_END {
            if self.depth == 0 {
                if self.pos < self.data.len() {
                    return Err(VbkvError::TrailingBytes {
                        offset: self.pos,
                        remaining: self.data.len() - self.pos,
                    });
                }
                self.done = true;
                return Ok(None);
            }
            self.depth -= 1;
            return Ok(Some(KeyValueEvent::EndSection));
        }
        let name = self.read_cstr("key")?;
        let event = match tag {
            TYPE_SECTION => {
                if self.depth >= MAX_DEPTH {
                    return Err(VbkvError::DepthExceeded {
                        limit: MAX_DEPTH,
                        offset: tag_offset,
                    });
                }
                self.depth += 1;
                KeyValueEvent::BeginSection { name }
            }
            TYPE_STRING => KeyValueEvent::String {
                name,
                value: self.read_cstr("string value")?,
            },
            TYPE_I32 => KeyValueEvent::I32 {
                name,
                value: i32::from_le_bytes(self.read_bytes("int32 value")?),
            },
            TYPE_F32 => KeyValueEvent::F32 {
                name,
                value: f32::from_le_bytes(self.read_bytes("float value")?),
            },
            TYPE_PTR => KeyValueEvent::Ptr {
                name,
                value: u32::from_le_bytes(self.read_bytes("ptr value")?),
            },
            TYPE_WSTRING => {
                let len_offset = self.pos;
                let char_count = i16::from_le_bytes(self.read_bytes("wstring length")?);
                let Ok(chars) = usize::try_from(char_count) else {
                    return Err(VbkvError::InvalidLength {
                        length: char_count,
                        offset: len_offset,
                    });
                };
                let byte_len = chars * 2;
                let start = self.pos;
                let Some(slice) = self.data.get(start..start + byte_len) else {
                    return Err(VbkvError::Truncated {
                        what: "wstring value",
                        offset: start,
                    });
                };
                self.pos = start + byte_len;
                KeyValueEvent::WString { name, value: slice }
            }
            TYPE_COLOR => KeyValueEvent::Color {
                name,
                value: self.read_bytes("color value")?,
            },
            TYPE_U64 => KeyValueEvent::U64 {
                name,
                value: u64::from_le_bytes(self.read_bytes("uint64 value")?),
            },
            TYPE_COMPILED_INT_BYTE => KeyValueEvent::I32 {
                name,
                value: i32::from(i8::from_le_bytes(self.read_bytes("compiled int8 value")?)),
            },
            TYPE_COMPILED_INT_0 => KeyValueEvent::I32 { name, value: 0 },
            TYPE_COMPILED_INT_1 => KeyValueEvent::I32 { name, value: 1 },
            _ => {
                return Err(VbkvError::UnknownType {
                    tag,
                    offset: tag_offset,
                });
            }
        };
        Ok(Some(event))
    }
}

impl<'a> Iterator for VbkvReader<'a> {
    type Item = Result<KeyValueEvent<'a>, VbkvError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        match self.read_next() {
            Ok(Some(event)) => Some(Ok(event)),
            Ok(None) => {
                self.done = true;
                None
            }
            Err(err) => {
                self.done = true;
                Some(Err(err))
            }
        }
    }
}

impl FusedIterator for VbkvReader<'_> {}
