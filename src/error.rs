/// What is wrong with some bytes, without saying where in the file they are: [`Error`] adds the
/// frame, packet or net message that held them. The offsets a fault names are inside the
/// bytes it was found in (a Snappy block's input, a protobuf message).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Fault {
    /// Fewer bytes are left than a read needs.
    #[error("{what} needs {needed} bytes but only {available} are left")]
    Truncated {
        /// What was being read.
        what: &'static str,
        /// How many bytes it needs.
        needed: u64,
        /// How many are left.
        available: u64,
    },
    /// Fewer bits are left than a read needs.
    #[error("{what} needs {needed} bits but only {available} are left")]
    TruncatedBits {
        /// What was being read.
        what: &'static str,
        /// How many bits it needs.
        needed: u64,
        /// How many are left.
        available: u64,
    },
    /// A varint is longer than its type.
    #[error("{what} varint does not fit in {bits} bits")]
    VarintOverflow {
        /// What was being read.
        what: &'static str,
        /// The width of its type.
        bits: u32,
    },
    /// The file does not start with `PBDEMS2\0`.
    #[error("magic is {found:02x?}, expected PBDEMS2\\0 (50 42 44 45 4d 53 32 00)")]
    BadMagic {
        /// The first 8 bytes.
        found: [u8; 8],
    },
    /// An offset of the file header points outside the file.
    #[error("{what} offset {offset} is outside the file ({first}..{end}) and is not 0")]
    BadOffset {
        /// Which offset.
        what: &'static str,
        /// Its value.
        offset: u32,
        /// The first byte after the header.
        first: usize,
        /// The file's size.
        end: usize,
    },
    /// The file is larger than the limit.
    #[error("file is {size} bytes, above the {limit} limit")]
    FileTooLarge {
        /// The file's size.
        size: u64,
        /// The limit.
        limit: u64,
    },
    /// A payload (or a net message) is larger than the limit.
    #[error("payload is {size} bytes, above the {limit} limit")]
    PayloadTooLarge {
        /// The payload's size.
        size: u64,
        /// The limit.
        limit: u64,
    },
    /// A compressed payload would decompress to more than the limit.
    #[error("compressed payload decompresses to {size} bytes, above the {limit} limit")]
    DecompressedTooLarge {
        /// The size the Snappy preamble declares.
        size: u64,
        /// The limit.
        limit: u64,
    },
    /// The file has more frames than the limit.
    #[error("more than {limit} frames")]
    TooManyFrames {
        /// The limit.
        limit: u64,
    },
    /// A packet has more net messages than the limit.
    #[error("more than {limit} net messages")]
    TooManyNetMessages {
        /// The limit.
        limit: u64,
    },
    /// The Snappy preamble declares more output than its input can encode.
    #[error("snappy declares {declared} output bytes, more than {input} input bytes can encode")]
    SnappyImpossibleLength {
        /// The declared size.
        declared: u64,
        /// The input bytes after the preamble.
        input: u64,
    },
    /// A Snappy copy has offset 0.
    #[error("snappy copy at input byte {at} has offset 0")]
    SnappyZeroOffset {
        /// The copy's tag.
        at: usize,
    },
    /// A Snappy copy reaches before the start of the output.
    #[error(
        "snappy copy at input byte {at} reaches {offset} bytes back but only {produced} are produced"
    )]
    SnappyBackReference {
        /// The copy's tag.
        at: usize,
        /// How far back it reaches.
        offset: u64,
        /// How many bytes exist.
        produced: usize,
    },
    /// A Snappy element writes past the declared size.
    #[error(
        "snappy element at input byte {at} writes {len} bytes but only {room} fit in the declared {declared}"
    )]
    SnappyOverrun {
        /// The element's tag.
        at: usize,
        /// How many bytes it writes.
        len: u64,
        /// How many fit.
        room: usize,
        /// The declared size.
        declared: usize,
    },
    /// The Snappy input ends before the declared size is written.
    #[error("snappy produced {produced} bytes, the preamble declares {declared}")]
    SnappyShort {
        /// How many bytes were written.
        produced: usize,
        /// The declared size.
        declared: usize,
    },
    /// A protobuf field has a wire type that does not exist.
    #[error("field {field} has invalid wire type {wire_type}")]
    ProtobufWireType {
        /// The field number.
        field: u32,
        /// The wire type.
        wire_type: u8,
    },
    /// A protobuf field has number 0.
    #[error("field number 0 is invalid")]
    ProtobufFieldZero,
    /// A protobuf field is not the wire type its reader expects.
    #[error("field {field} has wire type {found}, expected {expected}")]
    ProtobufUnexpectedWireType {
        /// The field number.
        field: u32,
        /// The wire type found.
        found: u8,
        /// The wire type expected.
        expected: u8,
    },
    /// A string field holds bytes that are not UTF-8.
    #[error("field {field} is not valid UTF-8: valid up to byte {valid_up_to}")]
    InvalidUtf8 {
        /// The field number.
        field: u32,
        /// How many bytes of the string are valid.
        valid_up_to: usize,
    },
    /// Groups nest deeper than the limit.
    #[error("protobuf groups are nested deeper than {limit}")]
    ProtobufGroupDepth {
        /// The limit.
        limit: usize,
    },
    /// A group ends without starting, or with another field's number.
    #[error("protobuf group end of field {field} does not match an open group")]
    ProtobufGroupMismatch {
        /// The number in the end tag.
        field: u32,
    },
}

/// Everything that can go wrong reading a demo. Every input is an untrusted file, so a malformed
/// one is an ordinary error, never a panic.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The file header is wrong.
    #[error("header: {fault}")]
    Header {
        /// What is wrong.
        fault: Fault,
    },
    /// A frame is wrong.
    #[error("frame {index} at byte {offset}: {fault}")]
    Frame {
        /// The frame's index in the file, from 0.
        index: u64,
        /// The offset of the frame's first byte.
        offset: usize,
        /// What is wrong.
        fault: Fault,
    },
    /// The protobuf message around a packet's bit stream is wrong.
    #[error("packet at byte {offset}: {fault}")]
    Packet {
        /// The offset in the packet payload where the field that failed starts.
        offset: usize,
        /// What is wrong.
        fault: Fault,
    },
    /// A net message in a packet's bit stream is wrong.
    #[error("net message {index} at bit {bit}: {fault}")]
    NetMessage {
        /// The message's index in the packet, from 0.
        index: usize,
        /// The bit offset of the message in the packet's bit stream.
        bit: u64,
        /// What is wrong.
        fault: Fault,
    },
}

/// A result of this crate's [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;
