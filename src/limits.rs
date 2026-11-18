//! What reading may take. Every loop and every allocation of this crate is bounded by one of
//! these, so no input makes a reader run forever or reserve memory a real file never needs.

/// Largest file [`Demo::parse`](crate::Demo::parse) accepts. A long match is a few hundred
/// MiB once its payloads are decompressed; offsets in the file header are 32-bit anyway.
pub const MAX_FILE_BYTES: usize = 1 << 30;
/// Largest payload a frame stores (compressed, when it is compressed).
pub const MAX_PAYLOAD_BYTES: usize = 64 << 20;
/// Largest payload a frame decompresses to; also the largest packet read.
pub const MAX_DECOMPRESSED_BYTES: usize = 64 << 20;
/// Most frames one file iterates. A frame takes at least 3 bytes, so the file size bounds
/// this too; real matches have a few hundred thousand.
pub const MAX_FRAMES: u64 = 1 << 24;
/// Most net messages one packet iterates. A message takes at least 14 bits, so the packet size
/// bounds this too; real packets have a few thousand at the most.
pub const MAX_NET_MESSAGES: usize = 1 << 20;

/// Most string tables alive at once. Real matches have a few dozen.
pub const MAX_STRING_TABLES: usize = 256;
/// Most entries one string table holds, and most one message changes. Real tables have up to a
/// few thousand.
pub const MAX_STRING_TABLE_ENTRIES: usize = 1 << 17;
/// Largest value of one string table entry, decompressed. A real one is a few kilobytes.
pub const MAX_STRING_TABLE_VALUE_BYTES: usize = 1 << 20;
/// Most bytes all string tables store together (keys, values and a fixed cost per entry).
pub const MAX_STRING_TABLES_BYTES: usize = 256 << 20;

const _: () = assert!(MAX_PAYLOAD_BYTES <= MAX_FILE_BYTES);
const _: () = assert!(MAX_DECOMPRESSED_BYTES <= MAX_FILE_BYTES);
const _: () = assert!(MAX_PAYLOAD_BYTES <= u32::MAX as usize);

const _: () = assert!(MAX_STRING_TABLE_VALUE_BYTES <= MAX_STRING_TABLES_BYTES);

/// The bounds one reading runs under; [`Limits::DEFAULT`] holds the constants of this module.
/// Lower a field to read untrusted files with less memory, or use small values in a test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Largest file, in bytes.
    pub max_file_bytes: usize,
    /// Largest payload a frame stores, in bytes.
    pub max_payload_bytes: usize,
    /// Largest payload a frame decompresses to, in bytes.
    pub max_decompressed_bytes: usize,
    /// Most frames in one file.
    pub max_frames: u64,
    /// Most net messages in one packet.
    pub max_net_messages: usize,
    /// Most string tables alive at once.
    pub max_string_tables: usize,
    /// Most entries in one string table, and in one message that changes it.
    pub max_string_table_entries: usize,
    /// Largest decompressed value of a string table entry, in bytes.
    pub max_string_table_value_bytes: usize,
    /// Most bytes all string tables store together.
    pub max_string_tables_bytes: usize,
}

impl Limits {
    /// The limits of this module's constants.
    pub const DEFAULT: Self = Self {
        max_file_bytes: MAX_FILE_BYTES,
        max_payload_bytes: MAX_PAYLOAD_BYTES,
        max_decompressed_bytes: MAX_DECOMPRESSED_BYTES,
        max_frames: MAX_FRAMES,
        max_net_messages: MAX_NET_MESSAGES,
        max_string_tables: MAX_STRING_TABLES,
        max_string_table_entries: MAX_STRING_TABLE_ENTRIES,
        max_string_table_value_bytes: MAX_STRING_TABLE_VALUE_BYTES,
        max_string_tables_bytes: MAX_STRING_TABLES_BYTES,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}
