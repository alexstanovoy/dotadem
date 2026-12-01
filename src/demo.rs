use std::borrow::Cow;
use std::io::{self, Read, Seek, SeekFrom};
use std::iter::FusedIterator;

use crate::bytes::{Cursor, varint};
use crate::error::{Error, Fault, Result};
use crate::kinds::demo_commands as command;
use crate::limits::Limits;
use crate::snappy;

/// The first 8 bytes of a Source 2 demo.
pub const MAGIC: [u8; 8] = *b"PBDEMS2\0";
/// The size of the file header: the magic and two 32-bit offsets.
pub const HEADER_BYTES: usize = 16;
/// The tick value that means "no tick": frames before the game starts carry it.
pub const NO_TICK: u32 = u32::MAX;
/// The bit of a frame's command that says its payload is Snappy-compressed (`DEM_IsCompressed`).
const COMPRESSED_FLAG: u32 = command::IS_COMPRESSED as u32;
/// A command of all ones is `DEM_Error` (-1); no real file holds one, and it carries no flag.
const ERROR_COMMAND: u32 = command::ERROR as u32;

/// The kind of a frame (`EDemoCommands`). New kinds Valve adds read as [`FrameKind::Unknown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FrameKind {
    /// `DEM_Error`, -1.
    Error,
    /// `DEM_Stop`, 0.
    Stop,
    /// `DEM_FileHeader`, 1.
    FileHeader,
    /// `DEM_FileInfo`, 2.
    FileInfo,
    /// `DEM_SyncTick`, 3.
    SyncTick,
    /// `DEM_SendTables`, 4.
    SendTables,
    /// `DEM_ClassInfo`, 5.
    ClassInfo,
    /// `DEM_StringTables`, 6.
    StringTables,
    /// `DEM_Packet`, 7.
    Packet,
    /// `DEM_SignonPacket`, 8.
    SignonPacket,
    /// `DEM_ConsoleCmd`, 9.
    ConsoleCmd,
    /// `DEM_CustomData`, 10.
    CustomData,
    /// `DEM_CustomDataCallbacks`, 11.
    CustomDataCallbacks,
    /// `DEM_UserCmd`, 12.
    UserCmd,
    /// `DEM_FullPacket`, 13.
    FullPacket,
    /// `DEM_SaveGame`, 14.
    SaveGame,
    /// `DEM_SpawnGroups`, 15.
    SpawnGroups,
    /// `DEM_AnimationData`, 16.
    AnimationData,
    /// `DEM_AnimationHeader`, 17.
    AnimationHeader,
    /// `DEM_Recovery`, 18.
    Recovery,
    /// A command this crate does not know, without the compression bit.
    Unknown(u32),
}

impl FrameKind {
    /// The kind a frame's command holds and whether the command says the payload is compressed.
    #[must_use]
    pub fn from_command(command: u32) -> (Self, bool) {
        if command == ERROR_COMMAND {
            return (Self::Error, false);
        }
        let compressed = command & COMPRESSED_FLAG != 0;
        (Self::from_code(command & !COMPRESSED_FLAG), compressed)
    }

    /// The kind with `EDemoCommands` value `code`.
    #[must_use]
    pub fn from_code(code: u32) -> Self {
        match code as i32 {
            command::ERROR => Self::Error,
            command::STOP => Self::Stop,
            command::FILE_HEADER => Self::FileHeader,
            command::FILE_INFO => Self::FileInfo,
            command::SYNC_TICK => Self::SyncTick,
            command::SEND_TABLES => Self::SendTables,
            command::CLASS_INFO => Self::ClassInfo,
            command::STRING_TABLES => Self::StringTables,
            command::PACKET => Self::Packet,
            command::SIGNON_PACKET => Self::SignonPacket,
            command::CONSOLE_CMD => Self::ConsoleCmd,
            command::CUSTOM_DATA => Self::CustomData,
            command::CUSTOM_DATA_CALLBACKS => Self::CustomDataCallbacks,
            command::USER_CMD => Self::UserCmd,
            command::FULL_PACKET => Self::FullPacket,
            command::SAVE_GAME => Self::SaveGame,
            command::SPAWN_GROUPS => Self::SpawnGroups,
            command::ANIMATION_DATA => Self::AnimationData,
            command::ANIMATION_HEADER => Self::AnimationHeader,
            command::RECOVERY => Self::Recovery,
            _ => Self::Unknown(code),
        }
    }

    /// The `EDemoCommands` value, as an unsigned number (`DEM_Error` is `u32::MAX`).
    #[must_use]
    pub fn code(self) -> u32 {
        let code = match self {
            Self::Error => command::ERROR,
            Self::Stop => command::STOP,
            Self::FileHeader => command::FILE_HEADER,
            Self::FileInfo => command::FILE_INFO,
            Self::SyncTick => command::SYNC_TICK,
            Self::SendTables => command::SEND_TABLES,
            Self::ClassInfo => command::CLASS_INFO,
            Self::StringTables => command::STRING_TABLES,
            Self::Packet => command::PACKET,
            Self::SignonPacket => command::SIGNON_PACKET,
            Self::ConsoleCmd => command::CONSOLE_CMD,
            Self::CustomData => command::CUSTOM_DATA,
            Self::CustomDataCallbacks => command::CUSTOM_DATA_CALLBACKS,
            Self::UserCmd => command::USER_CMD,
            Self::FullPacket => command::FULL_PACKET,
            Self::SaveGame => command::SAVE_GAME,
            Self::SpawnGroups => command::SPAWN_GROUPS,
            Self::AnimationData => command::ANIMATION_DATA,
            Self::AnimationHeader => command::ANIMATION_HEADER,
            Self::Recovery => command::RECOVERY,
            Self::Unknown(code) => return code,
        };
        code as u32
    }
}

/// The file header: the magic, then two offsets into the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// The offset of the file-info frame, the last frame of a finished recording, or 0 when
    /// the recording was not finished.
    pub file_info_offset: u32,
    /// The second offset of the header, with the same range as the first. Its meaning is not
    /// documented; in the recordings checked it is the offset of the spawn-groups frame, which
    /// precedes the file-info frame.
    pub secondary_offset: u32,
}

/// A demo file in memory, its header checked.
#[derive(Clone, Copy, Debug)]
pub struct Demo<'a> {
    data: &'a [u8],
    header: Header,
    limits: Limits,
}

impl<'a> Demo<'a> {
    /// Checks the header of `data` (a whole file) under [`Limits::DEFAULT`].
    ///
    /// # Errors
    ///
    /// When the file is above the limit, shorter than a header, does not start with the magic,
    /// or has an offset outside the file.
    pub fn parse(data: &'a [u8]) -> Result<Self> {
        Self::parse_with_limits(data, Limits::DEFAULT)
    }

    /// Checks the header of `data` under `limits`, which then also bound its frames.
    ///
    /// # Errors
    ///
    /// As [`Demo::parse`].
    pub fn parse_with_limits(data: &'a [u8], limits: Limits) -> Result<Self> {
        let header = parse_header(data, &limits).map_err(|fault| Error::Header { fault })?;
        Ok(Self {
            data,
            header,
            limits,
        })
    }

    /// The file header.
    #[must_use]
    pub fn header(&self) -> Header {
        self.header
    }

    /// The limits this reader runs under.
    #[must_use]
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// The frames of the file, in order, up to its end: a [`FrameKind::Stop`] frame is
    /// yielded like any other (a finished recording continues after it with the spawn-groups
    /// and file-info frames). Ends after the first error.
    #[must_use]
    pub fn frames(&self) -> Frames<'a> {
        Frames {
            data: self.data,
            position: HEADER_BYTES,
            index: 0,
            limits: self.limits,
            failed: false,
        }
    }

    /// Reads a single frame starting at byte `offset` in the demo without scanning earlier
    /// frames. Useful for jumping directly to [`Header::file_info_offset`],
    /// [`Header::secondary_offset`], or a saved `DEM_FullPacket` offset.
    ///
    /// # Errors
    ///
    /// When `offset` is outside `HEADER_BYTES..file_len`, or the frame at `offset` is malformed
    /// or exceeds [`Limits`].
    pub fn frame_at(&self, offset: usize) -> Result<Frame<'a>> {
        if !(HEADER_BYTES..self.data.len()).contains(&offset) {
            return Err(Error::Header {
                fault: Fault::BadOffset {
                    what: "frame",
                    offset: u32::try_from(offset).unwrap_or(u32::MAX),
                    first: HEADER_BYTES,
                    end: self.data.len(),
                },
            });
        }
        let mut cursor = Cursor::new(&self.data[offset..]);
        read_frame_from_cursor(&mut cursor, &self.limits).map_err(|fault| Error::Frame {
            index: 0,
            offset,
            fault,
        })
    }

    /// Reads the frame at [`Header::file_info_offset`] (typically `DEM_FileInfo`) directly,
    /// returning `Ok(None)` when `file_info_offset` is `0` (an unfinished recording).
    ///
    /// # Errors
    ///
    /// When the frame at `file_info_offset` is malformed or exceeds [`Limits`].
    pub fn file_info_frame(&self) -> Result<Option<Frame<'a>>> {
        if self.header.file_info_offset == 0 {
            return Ok(None);
        }
        self.frame_at(self.header.file_info_offset as usize)
            .map(Some)
    }

    /// Reads the frame at [`Header::secondary_offset`] (typically `DEM_SpawnGroups`) directly,
    /// returning `Ok(None)` when `secondary_offset` is `0`.
    ///
    /// # Errors
    ///
    /// When the frame at `secondary_offset` is malformed or exceeds [`Limits`].
    pub fn secondary_frame(&self) -> Result<Option<Frame<'a>>> {
        if self.header.secondary_offset == 0 {
            return Ok(None);
        }
        self.frame_at(self.header.secondary_offset as usize)
            .map(Some)
    }
}

fn read_header_fields(
    magic: [u8; 8],
    mut read_u32: impl FnMut() -> std::result::Result<[u8; 4], Fault>,
    end: usize,
) -> std::result::Result<Header, Fault> {
    if magic != MAGIC {
        return Err(Fault::BadMagic { found: magic });
    }
    let file_info_offset = u32::from_le_bytes(read_u32()?);
    let secondary_offset = u32::from_le_bytes(read_u32()?);
    for (what, offset) in [
        ("file info", file_info_offset),
        ("secondary", secondary_offset),
    ] {
        if offset != 0 && !(HEADER_BYTES..end).contains(&(offset as usize)) {
            return Err(Fault::BadOffset {
                what,
                offset,
                first: HEADER_BYTES,
                end,
            });
        }
    }
    Ok(Header {
        file_info_offset,
        secondary_offset,
    })
}

fn check_frame_limit(index: u64, limits: &Limits) -> std::result::Result<(), Fault> {
    if index >= limits.max_frames {
        return Err(Fault::TooManyFrames {
            limit: limits.max_frames,
        });
    }
    Ok(())
}

fn check_payload_limit(size: u32, limits: &Limits) -> std::result::Result<usize, Fault> {
    let size = usize::try_from(size).unwrap_or(usize::MAX);
    if size > limits.max_payload_bytes {
        return Err(Fault::PayloadTooLarge {
            size: size as u64,
            limit: limits.max_payload_bytes as u64,
        });
    }
    Ok(size)
}

fn finish_frame<'a>(
    command: u32,
    tick: u32,
    stored: Cow<'a, [u8]>,
    limits: &Limits,
) -> std::result::Result<Frame<'a>, Fault> {
    let (kind, compressed) = FrameKind::from_command(command);
    let payload = if compressed {
        Cow::Owned(snappy::decompress(&stored, limits.max_decompressed_bytes)?)
    } else {
        stored
    };
    Ok(Frame {
        kind,
        tick: (tick != NO_TICK).then_some(tick),
        payload,
        limits: *limits,
    })
}

fn parse_header(data: &[u8], limits: &Limits) -> std::result::Result<Header, Fault> {
    if data.len() > limits.max_file_bytes {
        return Err(Fault::FileTooLarge {
            size: data.len() as u64,
            limit: limits.max_file_bytes as u64,
        });
    }
    let mut cursor = Cursor::new(data);
    let magic = cursor.array("file header")?;
    read_header_fields(magic, || cursor.array("file header"), data.len())
}

/// One frame of a demo.
#[derive(Clone, Debug)]
pub struct Frame<'a> {
    /// What the payload is.
    pub kind: FrameKind,
    /// The game tick of the frame, or `None` before the game starts ([`NO_TICK`] in the file).
    pub tick: Option<u32>,
    /// The payload, a protobuf message: borrowed from the file when it was stored as is, owned
    /// when it was decompressed.
    pub payload: Cow<'a, [u8]>,
    pub(crate) limits: Limits,
}

impl Frame<'_> {
    /// The [`Limits`] profile of the reader that yielded this frame.
    #[must_use]
    pub fn limits(&self) -> Limits {
        self.limits
    }
}

impl PartialEq for Frame<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.tick == other.tick && self.payload == other.payload
    }
}

impl Eq for Frame<'_> {}

/// The frames of a demo, see [`Demo::frames`].
#[derive(Clone, Debug)]
pub struct Frames<'a> {
    data: &'a [u8],
    position: usize,
    index: u64,
    limits: Limits,
    failed: bool,
}

fn read_frame_from_cursor<'a>(
    cursor: &mut Cursor<'a>,
    limits: &Limits,
) -> std::result::Result<Frame<'a>, Fault> {
    let command = cursor.varint32("frame command")?;
    let tick = cursor.varint32("frame tick")?;
    let size = check_payload_limit(cursor.varint32("frame size")?, limits)?;
    let stored = cursor.take("frame payload", size)?;
    finish_frame(command, tick, Cow::Borrowed(stored), limits)
}

impl<'a> Frames<'a> {
    fn read(&mut self) -> std::result::Result<Frame<'a>, Fault> {
        check_frame_limit(self.index, &self.limits)?;
        let mut cursor = Cursor::new(&self.data[self.position..]);
        let frame = read_frame_from_cursor(&mut cursor, &self.limits)?;
        self.position += cursor.pos();
        Ok(frame)
    }
}

impl<'a> Iterator for Frames<'a> {
    type Item = Result<Frame<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed || self.position >= self.data.len() {
            return None;
        }
        let offset = self.position;
        let index = self.index;
        let frame = self.read().map_err(|fault| {
            self.failed = true;
            Error::Frame {
                index,
                offset,
                fault,
            }
        });
        self.index += 1;
        Some(frame)
    }
}

impl FusedIterator for Frames<'_> {}

/// Maximum retained capacity of `DemoReader`'s reusable compressed-payload scratch buffer.
const MAX_RETAINED_SCRATCH_BYTES: usize = 256 * 1024;

/// A streaming Source 2 demo reader over any [`Read`], its header checked.
///
/// Unlike [`Demo`], which borrows the whole file in memory, `DemoReader` reads one frame at a
/// time so peak memory is `O(max_decompressed_bytes)` rather than `O(file_size)`. Wrap
/// unbuffered readers such as `std::fs::File` in [`std::io::BufReader`] to avoid per-byte
/// syscalls when reading frame headers.
///
/// Enforces the same [`Limits`] as [`Demo`] (`max_file_bytes`, `max_payload_bytes`,
/// `max_decompressed_bytes`, `max_frames`). A [`FrameKind::Stop`] frame is yielded like any
/// other; iteration ends after EOF or the first error.
#[derive(Debug)]
pub struct DemoReader<R> {
    reader: R,
    header: Header,
    position: u64,
    index: u64,
    limits: Limits,
    done: bool,
    scratch: Vec<u8>,
}

impl<R: Read> DemoReader<R> {
    /// Reads and validates the file header from `reader` under [`Limits::DEFAULT`].
    ///
    /// # Errors
    ///
    /// When the stream is shorter than a header, exceeds `max_file_bytes`, does not start with
    /// the magic, has an offset inside the header or outside `max_file_bytes`, or fails with an
    /// I/O error.
    pub fn new(reader: R) -> Result<Self> {
        Self::with_limits(reader, Limits::DEFAULT)
    }

    /// Reads and validates the file header from `reader` under `limits`, which then also bound
    /// its frames.
    ///
    /// # Errors
    ///
    /// As [`DemoReader::new`].
    pub fn with_limits(mut reader: R, limits: Limits) -> Result<Self> {
        let mut position = 0u64;
        let header = read_header(&mut reader, &mut position, &limits)
            .map_err(|fault| Error::Header { fault })?;
        Ok(Self {
            reader,
            header,
            position,
            index: 0,
            limits,
            done: false,
            scratch: Vec::new(),
        })
    }

    fn read_optional_byte(&mut self) -> std::result::Result<Option<u8>, Fault> {
        let mut byte = [0u8; 1];
        loop {
            match self.reader.read(&mut byte) {
                Ok(0) => return Ok(None),
                Ok(_) => {
                    self.position = self.position.saturating_add(1);
                    if self.position > self.limits.max_file_bytes as u64 {
                        return Err(Fault::FileTooLarge {
                            size: self.position,
                            limit: self.limits.max_file_bytes as u64,
                        });
                    }
                    return Ok(Some(byte[0]));
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(io_fault(err)),
            }
        }
    }

    fn read_byte(&mut self, what: &'static str) -> std::result::Result<u8, Fault> {
        self.read_optional_byte()?.ok_or(Fault::Truncated {
            what,
            needed: 1,
            available: 0,
        })
    }

    fn read_payload_into(
        &mut self,
        size: usize,
        out: &mut Vec<u8>,
    ) -> std::result::Result<(), Fault> {
        let end = self.position.saturating_add(size as u64);
        if end > self.limits.max_file_bytes as u64 {
            return Err(Fault::FileTooLarge {
                size: end,
                limit: self.limits.max_file_bytes as u64,
            });
        }
        // Cap initial reservation so a truncated stream declaring a large payload cannot
        // force a multi-megabyte allocation before hitting EOF.
        const INITIAL_CAP: usize = 64 * 1024;
        out.clear();
        let reserve = size.min(INITIAL_CAP);
        if out.capacity() < reserve {
            out.reserve(reserve - out.len());
        }
        let mut remaining = size;
        let mut buf = [0u8; 8192];
        while remaining > 0 {
            let to_read = remaining.min(buf.len());
            match self.reader.read(&mut buf[..to_read]) {
                Ok(0) => {
                    return Err(Fault::Truncated {
                        what: "frame payload",
                        needed: size as u64,
                        available: out.len() as u64,
                    });
                }
                Ok(n) => {
                    out.extend_from_slice(&buf[..n]);
                    remaining -= n;
                    self.position = self.position.saturating_add(n as u64);
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(io_fault(err)),
            }
        }
        Ok(())
    }

    fn read_frame(&mut self, first_byte: u8) -> std::result::Result<Frame<'static>, Fault> {
        check_frame_limit(self.index, &self.limits)?;
        let mut first = Some(first_byte);
        let command = varint("frame command", 32, || {
            first
                .take()
                .map_or_else(|| self.read_byte("frame command"), Ok)
        })? as u32;
        let tick = varint("frame tick", 32, || self.read_byte("frame tick"))? as u32;
        let size = varint("frame size", 32, || self.read_byte("frame size"))? as u32;
        let size = check_payload_limit(size, &self.limits)?;
        let (kind, compressed) = FrameKind::from_command(command);
        let payload = if compressed {
            let mut scratch = std::mem::take(&mut self.scratch);
            let read_result = self.read_payload_into(size, &mut scratch);
            let decompressed = read_result
                .and_then(|()| snappy::decompress(&scratch, self.limits.max_decompressed_bytes));
            scratch.clear();
            if scratch.capacity() > MAX_RETAINED_SCRATCH_BYTES {
                scratch.shrink_to(MAX_RETAINED_SCRATCH_BYTES);
            }
            self.scratch = scratch;
            Cow::Owned(decompressed?)
        } else {
            let mut out = Vec::new();
            self.read_payload_into(size, &mut out)?;
            Cow::Owned(out)
        };
        Ok(Frame {
            kind,
            tick: (tick != NO_TICK).then_some(tick),
            payload,
            limits: self.limits,
        })
    }
}

impl<R: Read + Seek> DemoReader<R> {
    /// Seeks the underlying stream to byte `offset` so the next call to [`Iterator::next`] reads
    /// the frame beginning there (for example [`Header::file_info_offset`],
    /// [`Header::secondary_offset`], or a saved `DEM_FullPacket` offset).
    ///
    /// The frame counter is preserved across seeks so [`Limits::max_frames`] cannot be bypassed.
    ///
    /// # Errors
    ///
    /// When `offset` is inside the file header (`< HEADER_BYTES`), exceeds `max_file_bytes`, or
    /// the underlying seek fails.
    pub fn seek_to_offset(&mut self, offset: u64) -> Result<()> {
        if offset < HEADER_BYTES as u64 || offset > self.limits.max_file_bytes as u64 {
            return Err(Error::Header {
                fault: Fault::BadOffset {
                    what: "seek",
                    offset: u32::try_from(offset).unwrap_or(u32::MAX),
                    first: HEADER_BYTES,
                    end: self.limits.max_file_bytes,
                },
            });
        }
        let landed = self
            .reader
            .seek(SeekFrom::Start(offset))
            .map_err(|err| Error::Header {
                fault: io_fault(err),
            })?;
        self.position = landed;
        self.done = false;
        Ok(())
    }
}

impl<R> DemoReader<R> {
    /// The file header.
    #[must_use]
    pub fn header(&self) -> Header {
        self.header
    }

    /// The limits this reader runs under.
    #[must_use]
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Current byte offset in the stream (the start of the next frame to be read).
    #[must_use]
    pub fn position(&self) -> u64 {
        self.position
    }

    /// Number of frames read so far from this reader.
    #[must_use]
    pub fn frame_index(&self) -> u64 {
        self.index
    }

    /// Consumes the reader, returning the underlying [`Read`] stream.
    #[must_use]
    pub fn into_inner(self) -> R {
        self.reader
    }

    /// Borrows the underlying [`Read`] stream.
    #[must_use]
    pub fn get_ref(&self) -> &R {
        &self.reader
    }

    /// Mutably borrows the underlying [`Read`] stream.
    #[must_use]
    pub fn get_mut(&mut self) -> &mut R {
        &mut self.reader
    }
}

impl<R: Read> Iterator for DemoReader<R> {
    type Item = Result<Frame<'static>>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let offset = usize::try_from(self.position).unwrap_or(usize::MAX);
        let index = self.index;
        let first_byte = match self.read_optional_byte() {
            Ok(Some(byte)) => byte,
            Ok(None) => {
                self.done = true;
                return None;
            }
            Err(fault) => {
                self.done = true;
                self.index += 1;
                return Some(Err(Error::Frame {
                    index,
                    offset,
                    fault,
                }));
            }
        };
        let frame = self.read_frame(first_byte).map_err(|fault| {
            self.done = true;
            Error::Frame {
                index,
                offset,
                fault,
            }
        });
        self.index += 1;
        Some(frame)
    }
}

impl<R: Read> FusedIterator for DemoReader<R> {}

fn io_fault(err: io::Error) -> Fault {
    Fault::Io {
        kind: err.kind(),
        message: err.to_string(),
    }
}

fn read_exact_array<const N: usize, R: Read>(
    reader: &mut R,
    position: &mut u64,
    max_file_bytes: usize,
    what: &'static str,
) -> std::result::Result<[u8; N], Fault> {
    let mut buf = [0u8; N];
    let mut filled = 0;
    while filled < N {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => {
                return Err(Fault::Truncated {
                    what,
                    needed: N as u64,
                    available: filled as u64,
                });
            }
            Ok(n) => {
                filled += n;
                *position = position.saturating_add(n as u64);
                if *position > max_file_bytes as u64 {
                    return Err(Fault::FileTooLarge {
                        size: *position,
                        limit: max_file_bytes as u64,
                    });
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(io_fault(err)),
        }
    }
    Ok(buf)
}

fn read_header<R: Read>(
    reader: &mut R,
    position: &mut u64,
    limits: &Limits,
) -> std::result::Result<Header, Fault> {
    let limit = limits.max_file_bytes;
    let magic = read_exact_array(reader, position, limit, "file header")?;
    read_header_fields(
        magic,
        || read_exact_array(reader, position, limit, "file header"),
        limit,
    )
}
