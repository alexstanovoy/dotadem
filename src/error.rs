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
    /// A string table limit is exceeded.
    #[error("{what} exceed the limit of {limit}")]
    StringTableLimit {
        /// What there is too much of.
        what: &'static str,
        /// The limit.
        limit: u64,
    },
    /// A count or size of a string table message is negative.
    #[error("{what} is {value}, a count cannot be negative")]
    StringTableNegative {
        /// Which one.
        what: &'static str,
        /// Its value.
        value: i32,
    },
    /// A string table is created under the name of one that exists.
    #[error("a string table named {name:?} exists already")]
    StringTableDuplicate {
        /// The name.
        name: String,
    },
    /// An update names a table that does not exist.
    #[error("there is no string table with id {id}, only {tables} exist")]
    StringTableUnknown {
        /// The id in the message.
        id: i32,
        /// How many tables exist.
        tables: usize,
    },
    /// An entry's index is past the end of its table.
    #[error("entry index {index} skips past the {entries} entries of the table")]
    StringTableIndex {
        /// The index.
        index: u64,
        /// How many entries the table has.
        entries: usize,
    },
    /// An entry reuses a key from the history before that many keys were read.
    #[error("key history slot {slot} is empty, only {filled} keys were read before it")]
    StringTableHistory {
        /// The slot.
        slot: usize,
        /// How many keys the message read before this entry.
        filled: usize,
    },
    /// An entry reuses more bytes of a historic key than it has.
    #[error("key prefix of {len} bytes is longer than the {available} bytes of the key it reuses")]
    StringTablePrefix {
        /// The prefix length.
        len: usize,
        /// The length of the historic key.
        available: usize,
    },
    /// A new entry carries no key.
    #[error("the new entry {index} has no key")]
    StringTableNoKey {
        /// The index of the entry.
        index: usize,
    },
    /// An entry that exists is sent again under another key.
    #[error("entry {index} is sent with key {sent:?}, the table has it as {kept:?}")]
    StringTableKey {
        /// The index.
        index: usize,
        /// The key in the message, lossily as text.
        sent: String,
        /// The key in the table, lossily as text.
        kept: String,
    },
    /// A snapshot has fewer entries than its table.
    #[error("the snapshot has {snapshot} entries, fewer than the {entries} the table has")]
    StringTableSnapshot {
        /// The entries in the snapshot.
        snapshot: usize,
        /// The entries in the table.
        entries: usize,
    },
    /// A compressed block is not the size the message says.
    #[error("the string data decompresses to {actual} bytes, the message declares {declared}")]
    StringTableSize {
        /// The size in the message.
        declared: i32,
        /// The size found.
        actual: usize,
    },
    /// A field path component leaves the range its depth allows.
    #[error("field path component {depth} would be {value}, but the range is 0 to {max}")]
    FieldPathComponent {
        /// The component's depth, from 0.
        depth: usize,
        /// The value it would take.
        value: i64,
        /// The greatest value that depth holds.
        max: u16,
    },
    /// A field path would get deeper than the limit.
    #[error("field path would get deeper than {limit} levels")]
    FieldPathDepth {
        /// The limit.
        limit: usize,
    },
    /// A field path is told to leave more levels than it has.
    #[error("field path leaves {count} levels, but its last component is at depth {depth}")]
    FieldPathPop {
        /// How many levels the op leaves.
        count: usize,
        /// The depth of the path's last component.
        depth: usize,
    },
    /// An op needs the second-to-last component of a path that has one component.
    #[error("field path has no second-to-last component")]
    FieldPathNoParent,
    /// An entity update lists more field paths than the limit.
    #[error("more than {limit} field paths")]
    TooManyFieldPaths {
        /// The limit.
        limit: usize,
    },
    /// A binary field is longer than the limit.
    #[error("binary field is {size} bytes, above the {limit} limit")]
    BlobTooLarge {
        /// The size the field declares.
        size: u64,
        /// The limit.
        limit: u64,
    },
    /// A string field did not terminate within the byte limit.
    #[error("string field is not terminated within the {limit} byte limit")]
    StringTooLong {
        /// The limit.
        limit: u64,
    },
    /// A polymorphic pointer names an alternative it does not have.
    #[error("polymorphic pointer selects type {index}, but it has {types}")]
    PolymorphicIndex {
        /// The selected index.
        index: u32,
        /// How many alternatives the pointer has.
        types: usize,
    },
    /// Groups nest deeper than the limit.
    #[error("protobuf groups are nested deeper than {limit}")]
    ProtobufGroupDepth {
        /// The limit.
        limit: usize,
    },
    /// Repeated singular submessages requiring wire-level merging nest deeper than the limit.
    #[error("merged protobuf submessages are nested deeper than {limit}")]
    ProtobufMergeDepth {
        /// The limit.
        limit: usize,
    },
    /// A group ends without starting, or with another field's number.
    #[error("protobuf group end of field {field} does not match an open group")]
    ProtobufGroupMismatch {
        /// The number in the end tag.
        field: u32,
    },
    /// Reading from the underlying stream failed with an I/O error.
    #[error("I/O error ({kind:?}): {message}")]
    Io {
        /// The kind of I/O error.
        kind: std::io::ErrorKind,
        /// The error message from the underlying reader.
        message: String,
    },
    /// A count field is negative where a non-negative count is required.
    #[error("{what} is {value}, a count cannot be negative")]
    NegativeCount {
        /// Which count field was negative.
        what: &'static str,
        /// The negative value.
        value: i32,
    },
    /// An entity index is outside the valid entity slot range.
    #[error("entity index {index} is outside the valid slot range")]
    InvalidEntityIndex {
        /// The out-of-range index.
        index: i64,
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
