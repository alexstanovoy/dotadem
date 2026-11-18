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

const _: () = assert!(MAX_PAYLOAD_BYTES <= MAX_FILE_BYTES);
const _: () = assert!(MAX_DECOMPRESSED_BYTES <= MAX_FILE_BYTES);
const _: () = assert!(MAX_PAYLOAD_BYTES <= u32::MAX as usize);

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
}

impl Limits {
    /// The limits of this module's constants.
    pub const DEFAULT: Self = Self {
        max_file_bytes: MAX_FILE_BYTES,
        max_payload_bytes: MAX_PAYLOAD_BYTES,
        max_decompressed_bytes: MAX_DECOMPRESSED_BYTES,
        max_frames: MAX_FRAMES,
        max_net_messages: MAX_NET_MESSAGES,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}
