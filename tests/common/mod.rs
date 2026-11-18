//! Builders of synthetic demo bytes: the tests write the formats from the specification
//! instead of reading any recorded file.
#![allow(dead_code)]

/// A protobuf varint.
pub fn varint(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let low = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(low);
            return out;
        }
        out.push(low | 0x80);
    }
}

/// A raw Snappy block under construction: the preamble, then elements.
pub struct Snappy(Vec<u8>);

impl Snappy {
    /// A block that declares `uncompressed_len` output bytes.
    pub fn declaring(uncompressed_len: u64) -> Self {
        Self(varint(uncompressed_len))
    }

    /// A literal, with the shortest length encoding the format has for it.
    pub fn literal(mut self, bytes: &[u8]) -> Self {
        let len = bytes.len() - 1;
        if len < 60 {
            self.0.push((len as u8) << 2);
        } else {
            let le = (len as u32).to_le_bytes();
            let extra = if len < 1 << 8 {
                1
            } else if len < 1 << 16 {
                2
            } else if len < 1 << 24 {
                3
            } else {
                4
            };
            self.0.push((59 + extra as u8) << 2);
            self.0.extend_from_slice(&le[..extra]);
        }
        self.0.extend_from_slice(bytes);
        self
    }

    /// A literal whose length is written in `extra` (1 to 4) bytes, however short it is.
    pub fn literal_with_length_bytes(mut self, bytes: &[u8], extra: usize) -> Self {
        let len = (bytes.len() - 1) as u32;
        self.0.push((59 + extra as u8) << 2);
        self.0.extend_from_slice(&len.to_le_bytes()[..extra]);
        self.0.extend_from_slice(bytes);
        self
    }

    /// A copy of 4 to 11 bytes from up to 2047 bytes back.
    pub fn copy1(mut self, len: u8, offset: u16) -> Self {
        assert!((4..=11).contains(&len) && offset < 2048);
        self.0
            .push(0b01 | ((len - 4) << 2) | (((offset >> 8) as u8) << 5));
        self.0.push(offset as u8);
        self
    }

    /// A copy of 1 to 64 bytes from up to 65535 bytes back.
    pub fn copy2(mut self, len: u8, offset: u16) -> Self {
        assert!((1..=64).contains(&len));
        self.0.push(0b10 | ((len - 1) << 2));
        self.0.extend_from_slice(&offset.to_le_bytes());
        self
    }

    /// A copy of 1 to 64 bytes with a 32-bit offset.
    pub fn copy4(mut self, len: u8, offset: u32) -> Self {
        assert!((1..=64).contains(&len));
        self.0.push(0b11 | ((len - 1) << 2));
        self.0.extend_from_slice(&offset.to_le_bytes());
        self
    }

    pub fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }

    pub fn build(self) -> Vec<u8> {
        self.0
    }
}

/// A block holding `bytes` as one literal.
pub fn snappy_of(bytes: &[u8]) -> Vec<u8> {
    Snappy::declaring(bytes.len() as u64).literal(bytes).build()
}

/// One frame as the file stores it.
pub fn frame(command: u32, tick: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = varint(command.into());
    out.extend(varint(tick.into()));
    out.extend(varint(payload.len() as u64));
    out.extend_from_slice(payload);
    out
}

pub const COMPRESSED: u32 = 64;
pub const NO_TICK: u32 = u32::MAX;
pub const STOP: u32 = 0;
pub const FILE_INFO: u32 = 2;
pub const PACKET: u32 = 7;
pub const SIGNON_PACKET: u32 = 8;
pub const FULL_PACKET: u32 = 13;

/// A file header with the given offsets, then `frames`.
pub fn demo_with_offsets(first: u32, second: u32, frames: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"PBDEMS2\0".to_vec();
    out.extend_from_slice(&first.to_le_bytes());
    out.extend_from_slice(&second.to_le_bytes());
    for frame in frames {
        out.extend_from_slice(frame);
    }
    out
}

/// A file whose header has no offsets, then `frames`.
pub fn demo(frames: &[Vec<u8>]) -> Vec<u8> {
    demo_with_offsets(0, 0, frames)
}

/// Writes bits the way the net message stream has them: lowest bit first.
#[derive(Default)]
pub struct BitWriter {
    bytes: Vec<u8>,
    bits: usize,
}

impl BitWriter {
    pub fn bits(&mut self, value: u32, count: u32) -> &mut Self {
        for bit in 0..count {
            if self.bits.is_multiple_of(8) {
                self.bytes.push(0);
            }
            if bit < 32 && (value >> bit) & 1 == 1 {
                *self.bytes.last_mut().unwrap() |= 1 << (self.bits % 8);
            }
            self.bits += 1;
        }
        self
    }

    /// A ubitvar in the shortest of its four forms.
    pub fn ubitvar(&mut self, value: u32) -> &mut Self {
        if value < 16 {
            self.bits(value, 6)
        } else if value < 1 << 8 {
            self.bits((value & 15) | 0x10, 6).bits(value >> 4, 4)
        } else if value < 1 << 12 {
            self.bits((value & 15) | 0x20, 6).bits(value >> 4, 8)
        } else {
            assert!(value >> 4 < 1 << 28, "a ubitvar holds at most 32 bits");
            self.bits((value & 15) | 0x30, 6).bits(value >> 4, 28)
        }
    }

    pub fn varint32(&mut self, value: u32) -> &mut Self {
        for byte in varint(value.into()) {
            self.bits(byte.into(), 8);
        }
        self
    }

    pub fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        for &byte in bytes {
            self.bits(byte.into(), 8);
        }
        self
    }

    /// One net message: type, size, payload.
    pub fn message(&mut self, kind: u32, payload: &[u8]) -> &mut Self {
        self.ubitvar(kind)
            .varint32(payload.len() as u32)
            .bytes(payload)
    }

    pub fn bit_len(&self) -> usize {
        self.bits
    }

    pub fn finish(&self) -> Vec<u8> {
        self.bytes.clone()
    }
}

/// The bit stream of `messages`.
pub fn net_stream(messages: &[(u32, &[u8])]) -> Vec<u8> {
    let mut writer = BitWriter::default();
    for (kind, payload) in messages {
        writer.message(*kind, payload);
    }
    writer.finish()
}

/// A length-delimited protobuf field.
pub fn field_bytes(number: u32, bytes: &[u8]) -> Vec<u8> {
    let mut out = varint(u64::from(number) << 3 | 2);
    out.extend(varint(bytes.len() as u64));
    out.extend_from_slice(bytes);
    out
}

/// A varint protobuf field.
pub fn field_varint(number: u32, value: u64) -> Vec<u8> {
    let mut out = varint(u64::from(number) << 3);
    out.extend(varint(value));
    out
}

/// The payload of a packet frame: a protobuf message holding the bit stream as field 3.
pub fn packet_payload(messages: &[(u32, &[u8])]) -> Vec<u8> {
    field_bytes(3, &net_stream(messages))
}

/// A fixed32 protobuf field.
pub fn field_fixed32(number: u32, value: u32) -> Vec<u8> {
    let mut out = varint(u64::from(number) << 3 | 5);
    out.extend_from_slice(&value.to_le_bytes());
    out
}

/// A message made of the given fields.
pub fn message(fields: &[Vec<u8>]) -> Vec<u8> {
    fields.concat()
}
