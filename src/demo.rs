use std::borrow::Cow;

use crate::bytes::Cursor;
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
}

fn parse_header(data: &[u8], limits: &Limits) -> std::result::Result<Header, Fault> {
    if data.len() > limits.max_file_bytes {
        return Err(Fault::FileTooLarge {
            size: data.len() as u64,
            limit: limits.max_file_bytes as u64,
        });
    }
    let mut cursor = Cursor::new(data);
    let magic = cursor.array::<8>("file header")?;
    if magic != MAGIC {
        return Err(Fault::BadMagic { found: magic });
    }
    let file_info_offset = u32::from_le_bytes(cursor.array("file header")?);
    let secondary_offset = u32::from_le_bytes(cursor.array("file header")?);
    for (what, offset) in [
        ("file info", file_info_offset),
        ("secondary", secondary_offset),
    ] {
        let inside = (HEADER_BYTES..data.len()).contains(&(offset as usize));
        if offset != 0 && !inside {
            return Err(Fault::BadOffset {
                what,
                offset,
                first: HEADER_BYTES,
                end: data.len(),
            });
        }
    }
    Ok(Header {
        file_info_offset,
        secondary_offset,
    })
}

/// One frame of a demo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    /// What the payload is.
    pub kind: FrameKind,
    /// The game tick of the frame, or `None` before the game starts ([`NO_TICK`] in the file).
    pub tick: Option<u32>,
    /// The payload, a protobuf message: borrowed from the file when it was stored as is, owned
    /// when it was decompressed.
    pub payload: Cow<'a, [u8]>,
}

/// The frames of a demo, see [`Demo::frames`].
#[derive(Clone, Debug)]
pub struct Frames<'a> {
    data: &'a [u8],
    position: usize,
    index: u64,
    limits: Limits,
    failed: bool,
}

impl<'a> Frames<'a> {
    fn read(&mut self) -> std::result::Result<Frame<'a>, Fault> {
        if self.index >= self.limits.max_frames {
            return Err(Fault::TooManyFrames {
                limit: self.limits.max_frames,
            });
        }
        let mut cursor = Cursor::new(&self.data[self.position..]);
        let command = cursor.varint32("frame command")?;
        let tick = cursor.varint32("frame tick")?;
        let size = cursor.varint32("frame size")?;
        let size = usize::try_from(size).unwrap_or(usize::MAX);
        if size > self.limits.max_payload_bytes {
            return Err(Fault::PayloadTooLarge {
                size: size as u64,
                limit: self.limits.max_payload_bytes as u64,
            });
        }
        let stored = cursor.take("frame payload", size)?;
        let (kind, compressed) = FrameKind::from_command(command);
        let payload = if compressed {
            Cow::Owned(snappy::decompress(
                stored,
                self.limits.max_decompressed_bytes,
            )?)
        } else {
            Cow::Borrowed(stored)
        };
        self.position += cursor.pos();
        Ok(Frame {
            kind,
            tick: (tick != NO_TICK).then_some(tick),
            payload,
        })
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
