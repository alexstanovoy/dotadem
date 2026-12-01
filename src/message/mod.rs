//! Decoders of the protobuf messages in a demo: the payloads of its frames and the net messages
//! of its packets. They are written by hand over [`protobuf::Fields`],
//! read only the fields general readers use, borrow strings and bytes from the input and skip
//! everything else, unknown fields and kinds included. The definitions they follow are the files
//! in `proto/`; see [`definitions`](crate::definitions).
//!
//! Every loop of a decoder walks the bytes of the message it was given (frame and net message
//! sizes are bounded by [`Limits`] before a decoder sees them), nested messages are
//! a fixed number of levels deep by their types, and no decoder allocates.

pub mod demo;
pub mod dota;
pub(crate) mod dota_extra;
pub mod match_data;
pub mod net;
pub mod particles;
pub mod sound;
pub mod te;
pub mod user;

use std::iter::FusedIterator;
use std::marker::PhantomData;

use crate::bytes::Cursor;
use crate::error::Fault;
use crate::protobuf::{self, Fields, Value};
use crate::{Frame, FrameKind, Limits, NetMessage, kinds};

/// A malformed message: which one, where in its bytes and what is wrong with them.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message} at byte {offset}: {fault}")]
#[non_exhaustive]
pub struct MessageError {
    /// The name of the protobuf message in the `.proto` file.
    pub message: &'static str,
    /// The offset in the message's bytes of the field that failed.
    pub offset: usize,
    /// What is wrong.
    pub fault: Fault,
}

impl MessageError {
    pub(crate) fn new(message: &'static str, offset: usize, fault: Fault) -> Self {
        Self {
            message,
            offset,
            fault,
        }
    }
}

/// A message decoder.
pub trait Decode<'a>: Sized {
    /// The protobuf name of the message.
    const NAME: &'static str;

    /// Reads the message from its bytes.
    ///
    /// # Errors
    ///
    /// When the bytes are malformed.
    fn decode(message: &'a [u8]) -> Result<Self, MessageError>;
}

/// A protobuf scalar type, how it is read from a field and what the `.proto` files call it.
pub trait FieldValue<'a>: Sized {
    /// The type's name in a `.proto` file.
    const PROTO_TYPE: &'static str;
    /// The wire type the field must have.
    const WIRE_TYPE: u8;

    /// Reads the value of field `field`.
    ///
    /// # Errors
    ///
    /// When the value has another wire type or is not valid for the type.
    fn from_value(field: u32, value: Value<'a>) -> Result<Self, Fault>;
}

fn wrong_wire_type(field: u32, found: Value<'_>, expected: u8) -> Fault {
    Fault::ProtobufUnexpectedWireType {
        field,
        found: found.wire_type(),
        expected,
    }
}

/// Integers keep the low bits of their varint, as protobuf libraries do: a negative `int32` is
/// sent as 10 bytes, and an `int32` field holding more than 32 bits is read truncated.
macro_rules! varint_value {
    ($($ty:ty => $proto:literal),+) => {$(
        impl FieldValue<'_> for $ty {
            const PROTO_TYPE: &'static str = $proto;
            const WIRE_TYPE: u8 = protobuf::VARINT;

            fn from_value(field: u32, value: Value<'_>) -> Result<Self, Fault> {
                match value {
                    Value::Varint(number) => Ok(number as $ty),
                    other => Err(wrong_wire_type(field, other, Self::WIRE_TYPE)),
                }
            }
        }
    )+};
}

varint_value!(i32 => "int32", u32 => "uint32", u64 => "uint64", i64 => "int64");

impl FieldValue<'_> for bool {
    const PROTO_TYPE: &'static str = "bool";
    const WIRE_TYPE: u8 = protobuf::VARINT;

    fn from_value(field: u32, value: Value<'_>) -> Result<Self, Fault> {
        match value {
            Value::Varint(number) => Ok(number != 0),
            other => Err(wrong_wire_type(field, other, Self::WIRE_TYPE)),
        }
    }
}

impl FieldValue<'_> for f32 {
    const PROTO_TYPE: &'static str = "float";
    const WIRE_TYPE: u8 = protobuf::FIXED32;

    fn from_value(field: u32, value: Value<'_>) -> Result<Self, Fault> {
        match value {
            Value::Fixed32(bits) => Ok(f32::from_bits(bits)),
            other => Err(wrong_wire_type(field, other, Self::WIRE_TYPE)),
        }
    }
}

impl FieldValue<'_> for f64 {
    const PROTO_TYPE: &'static str = "double";
    const WIRE_TYPE: u8 = protobuf::FIXED64;

    fn from_value(field: u32, value: Value<'_>) -> Result<Self, Fault> {
        match value {
            Value::Fixed64(bits) => Ok(f64::from_bits(bits)),
            other => Err(wrong_wire_type(field, other, Self::WIRE_TYPE)),
        }
    }
}

impl<'a> FieldValue<'a> for &'a [u8] {
    const PROTO_TYPE: &'static str = "bytes";
    const WIRE_TYPE: u8 = protobuf::LENGTH_DELIMITED;

    fn from_value(field: u32, value: Value<'a>) -> Result<Self, Fault> {
        match value {
            Value::Bytes(bytes) => Ok(bytes),
            other => Err(wrong_wire_type(field, other, Self::WIRE_TYPE)),
        }
    }
}

impl<'a> FieldValue<'a> for &'a str {
    const PROTO_TYPE: &'static str = "string";
    const WIRE_TYPE: u8 = protobuf::LENGTH_DELIMITED;

    fn from_value(field: u32, value: Value<'a>) -> Result<Self, Fault> {
        let bytes = <&[u8]>::from_value(field, value)?;
        std::str::from_utf8(bytes).map_err(|error| Fault::InvalidUtf8 {
            field,
            valid_up_to: error.valid_up_to(),
        })
    }
}

macro_rules! fixed_value {
    ($name:ident, $type:ty, $wire:ident, $variant:ident, $proto:literal) => {
        #[derive(Clone, Copy, Debug)]
        pub(crate) struct $name($type);

        impl From<$name> for $type {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl FieldValue<'_> for $name {
            const PROTO_TYPE: &'static str = $proto;
            const WIRE_TYPE: u8 = protobuf::$wire;

            fn from_value(field: u32, value: Value<'_>) -> Result<Self, Fault> {
                match value {
                    Value::$variant(value) => Ok(Self(value)),
                    other => Err(wrong_wire_type(field, other, Self::WIRE_TYPE)),
                }
            }
        }
    };
}

fixed_value!(Fixed32, u32, FIXED32, Fixed32, "fixed32");
fixed_value!(Fixed64, u64, FIXED64, Fixed64, "fixed64");

#[derive(Clone, Copy, Debug)]
pub(crate) struct Sfixed32(i32);

impl From<Sfixed32> for i32 {
    fn from(value: Sfixed32) -> Self {
        value.0
    }
}

impl FieldValue<'_> for Sfixed32 {
    const PROTO_TYPE: &'static str = "sfixed32";
    const WIRE_TYPE: u8 = protobuf::FIXED32;

    fn from_value(field: u32, value: Value<'_>) -> Result<Self, Fault> {
        match value {
            Value::Fixed32(bits) => Ok(Self(bits as i32)),
            other => Err(wrong_wire_type(field, other, Self::WIRE_TYPE)),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Sint32(i32);

impl From<Sint32> for i32 {
    fn from(value: Sint32) -> Self {
        value.0
    }
}

impl FieldValue<'_> for Sint32 {
    const PROTO_TYPE: &'static str = "sint32";
    const WIRE_TYPE: u8 = protobuf::VARINT;

    fn from_value(field: u32, value: Value<'_>) -> Result<Self, Fault> {
        let zigzag = u32::from_value(field, value)?;
        Ok(Self((zigzag >> 1) as i32 ^ -((zigzag & 1) as i32)))
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct StringBytes<'a>(&'a [u8]);

impl<'a> From<StringBytes<'a>> for &'a [u8] {
    fn from(value: StringBytes<'a>) -> Self {
        value.0
    }
}

impl<'a> FieldValue<'a> for StringBytes<'a> {
    const PROTO_TYPE: &'static str = "string";
    const WIRE_TYPE: u8 = protobuf::LENGTH_DELIMITED;

    fn from_value(field: u32, value: Value<'a>) -> Result<Self, Fault> {
        <&[u8]>::from_value(field, value).map(Self)
    }
}

/// The values of one field of a message, in order, without reading them: its raw wire values.
#[derive(Clone, Debug)]
struct Occurrences<'a> {
    message: &'static str,
    fields: Fields<'a>,
    number: u32,
}

impl<'a> Occurrences<'a> {
    fn new(message: &'static str, raw: &'a [u8], number: u32) -> Self {
        Self {
            message,
            fields: Fields::new(raw),
            number,
        }
    }

    /// The next value of the field and the offset it starts at.
    fn next(&mut self) -> Option<Result<(usize, Value<'a>), MessageError>> {
        loop {
            match self.fields.next_with_offset()? {
                Err((offset, fault)) => {
                    return Some(Err(MessageError::new(self.message, offset, fault)));
                }
                Ok((offset, field)) if field.number == self.number => {
                    return Some(Ok((offset, field.value)));
                }
                Ok(_) => {}
            }
        }
    }

    fn checked_len(mut self) -> Result<usize, MessageError> {
        let mut len = 0;
        while let Some(next) = self.next() {
            next?;
            len += 1;
        }
        Ok(len)
    }
}

/// The values of a repeated scalar field, in order. Ends after the first error.
#[derive(Clone, Debug)]
pub struct Repeated<'a, T> {
    occurrences: Occurrences<'a>,
    failed: bool,
    marker: PhantomData<fn() -> T>,
}

impl<'a, T> Repeated<'a, T> {
    pub(crate) fn new(message: &'static str, raw: &'a [u8], number: u32) -> Self {
        Self {
            occurrences: Occurrences::new(message, raw, number),
            failed: false,
            marker: PhantomData,
        }
    }

    /// How many values the field has, without reading them.
    ///
    /// # Errors
    ///
    /// When the message is malformed before the last of them.
    pub fn checked_len(&self) -> Result<usize, MessageError> {
        self.occurrences.clone().checked_len()
    }
}

impl<'a, T: FieldValue<'a>> Iterator for Repeated<'a, T> {
    type Item = Result<T, MessageError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        let name = self.occurrences.message;
        let number = self.occurrences.number;
        let value = self.occurrences.next()?.and_then(|(offset, value)| {
            T::from_value(number, value).map_err(|fault| MessageError::new(name, offset, fault))
        });
        self.failed = value.is_err();
        Some(value)
    }
}

impl<'a, T: FieldValue<'a>> FusedIterator for Repeated<'a, T> {}

/// The values of a repeated varint field in wire order, accepting packed and unpacked
/// occurrences in the same message. Ends after the first error.
#[derive(Clone, Debug)]
pub struct PackedVarints<'a, T> {
    occurrences: Occurrences<'a>,
    packed: Cursor<'a>,
    offset: usize,
    failed: bool,
    marker: PhantomData<fn() -> T>,
}

impl<'a, T> PackedVarints<'a, T> {
    pub(crate) fn new(message: &'static str, raw: &'a [u8], number: u32) -> Self {
        Self {
            occurrences: Occurrences::new(message, raw, number),
            packed: Cursor::new(&[]),
            offset: 0,
            failed: false,
            marker: PhantomData,
        }
    }
}

impl<'a, T: FieldValue<'a>> PackedVarints<'a, T> {
    fn read(&mut self) -> Option<Result<T, MessageError>> {
        let name = self.occurrences.message;
        let number = self.occurrences.number;
        let value = loop {
            if self.packed.remaining() != 0 {
                let value = self.packed.varint64("packed varint").map(Value::Varint);
                break value;
            }
            let (offset, value) = match self.occurrences.next()? {
                Ok(field) => field,
                Err(error) => return Some(Err(error)),
            };
            self.offset = offset;
            match value {
                Value::Bytes(bytes) => self.packed = Cursor::new(bytes),
                value => break Ok(value),
            }
        };
        Some(
            value
                .and_then(|value| T::from_value(number, value))
                .map_err(|fault| MessageError::new(name, self.offset, fault)),
        )
    }
}

impl<'a, T: FieldValue<'a>> Iterator for PackedVarints<'a, T> {
    type Item = Result<T, MessageError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        let value = self.read()?;
        self.failed = value.is_err();
        Some(value)
    }
}

impl<'a, T: FieldValue<'a>> FusedIterator for PackedVarints<'a, T> {}

/// The values of a repeated `sint32` field in wire order, accepting packed and unpacked
/// occurrences in the same message. Ends after the first error.
#[derive(Clone, Debug)]
pub struct PackedSint32<'a> {
    inner: PackedVarints<'a, Sint32>,
}

impl<'a> PackedSint32<'a> {
    pub(crate) fn new(message: &'static str, raw: &'a [u8], number: u32) -> Self {
        Self {
            inner: PackedVarints::new(message, raw, number),
        }
    }
}

impl Iterator for PackedSint32<'_> {
    type Item = Result<i32, MessageError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next().map(|res| res.map(i32::from))
    }
}

impl FusedIterator for PackedSint32<'_> {}

/// The values of a repeated `float` field in wire order, accepting packed and unpacked
/// occurrences in the same message. Ends after the first error.
#[derive(Clone, Debug)]
pub struct PackedFloats<'a> {
    occurrences: Occurrences<'a>,
    packed: Cursor<'a>,
    offset: usize,
    failed: bool,
}

impl<'a> PackedFloats<'a> {
    pub(crate) fn new(message: &'static str, raw: &'a [u8], number: u32) -> Self {
        Self {
            occurrences: Occurrences::new(message, raw, number),
            packed: Cursor::new(&[]),
            offset: 0,
            failed: false,
        }
    }

    fn read(&mut self) -> Option<Result<f32, MessageError>> {
        let name = self.occurrences.message;
        let number = self.occurrences.number;
        let value = loop {
            if self.packed.remaining() != 0 {
                let value = self
                    .packed
                    .array::<4>("packed float")
                    .map(|bytes| f32::from_bits(u32::from_le_bytes(bytes)));
                break value;
            }
            let (offset, value) = match self.occurrences.next()? {
                Ok(field) => field,
                Err(error) => return Some(Err(error)),
            };
            self.offset = offset;
            match value {
                Value::Bytes(bytes) => self.packed = Cursor::new(bytes),
                Value::Fixed32(bits) => break Ok(f32::from_bits(bits)),
                other => break Err(wrong_wire_type(number, other, protobuf::FIXED32)),
            }
        };
        Some(value.map_err(|fault| MessageError::new(name, self.offset, fault)))
    }
}

impl Iterator for PackedFloats<'_> {
    type Item = Result<f32, MessageError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        let value = self.read()?;
        self.failed = value.is_err();
        Some(value)
    }
}

impl FusedIterator for PackedFloats<'_> {}

/// The nested messages of a repeated field, in order, each decoded when it is reached. Ends
/// after the first error.
#[derive(Clone, Debug)]
pub struct Submessages<'a, T> {
    occurrences: Occurrences<'a>,
    failed: bool,
    marker: PhantomData<fn() -> T>,
}

impl<'a, T> Submessages<'a, T> {
    pub(crate) fn new(message: &'static str, raw: &'a [u8], number: u32) -> Self {
        Self {
            occurrences: Occurrences::new(message, raw, number),
            failed: false,
            marker: PhantomData,
        }
    }

    /// How many messages the field has, without decoding them.
    ///
    /// # Errors
    ///
    /// When the outer message is malformed before the last of them.
    pub fn checked_len(&self) -> Result<usize, MessageError> {
        self.occurrences.clone().checked_len()
    }
}

impl<'a, T: Decode<'a>> Iterator for Submessages<'a, T> {
    type Item = Result<T, MessageError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        let name = self.occurrences.message;
        let number = self.occurrences.number;
        let value = self.occurrences.next()?.and_then(|(offset, value)| {
            let bytes = <&[u8]>::from_value(number, value)
                .map_err(|fault| MessageError::new(name, offset, fault))?;
            T::decode(bytes)
        });
        self.failed = value.is_err();
        Some(value)
    }
}

impl<'a, T: Decode<'a>> FusedIterator for Submessages<'a, T> {}

/// The decoded payload of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum DemoMessage<'a> {
    /// `DEM_Stop`.
    Stop(demo::Stop<'a>),
    /// `DEM_FileHeader`.
    FileHeader(demo::FileHeader<'a>),
    /// `DEM_FileInfo`.
    FileInfo(demo::FileInfo<'a>),
    /// `DEM_SyncTick`.
    SyncTick(demo::SyncTick<'a>),
    /// `DEM_SendTables`.
    SendTables(demo::SendTables<'a>),
    /// `DEM_ClassInfo`.
    ClassInfo(demo::ClassInfo<'a>),
    /// `DEM_StringTables`.
    StringTables(demo::StringTablesSnapshot<'a>),
    /// `DEM_Packet` and `DEM_SignonPacket`.
    Packet(demo::Packet<'a>),
    /// `DEM_ConsoleCmd`.
    ConsoleCmd(demo::ConsoleCmd<'a>),
    /// `DEM_CustomData`.
    CustomData(demo::CustomData<'a>),
    /// `DEM_CustomDataCallbacks`.
    CustomDataCallbacks(demo::CustomDataCallbacks<'a>),
    /// `DEM_UserCmd`.
    UserCmd(demo::UserCmd<'a>),
    /// `DEM_FullPacket`.
    FullPacket(demo::FullPacket<'a>),
    /// `DEM_SaveGame`.
    SaveGame(demo::SaveGame<'a>),
    /// `DEM_SpawnGroups`.
    SpawnGroups(demo::SpawnGroups<'a>),
    /// `DEM_AnimationData`.
    AnimationData(demo::AnimationData<'a>),
    /// `DEM_AnimationHeader`.
    AnimationHeader(demo::AnimationHeader<'a>),
    /// `DEM_Recovery`.
    Recovery(demo::Recovery<'a>),
    /// A kind this crate has no decoder for.
    Other(FrameKind),
}

impl<'a> DemoMessage<'a> {
    /// Decodes the payload of a frame of `kind` under [`Limits::DEFAULT`].
    ///
    /// # Errors
    ///
    /// When the payload is malformed.
    pub fn decode(kind: FrameKind, payload: &'a [u8]) -> Result<Self, MessageError> {
        Self::decode_with_limits(kind, payload, Limits::DEFAULT)
    }

    /// Decodes the payload of a frame of `kind`, propagating `limits` into decoded packets.
    ///
    /// # Errors
    ///
    /// When the payload is malformed.
    pub fn decode_with_limits(
        kind: FrameKind,
        payload: &'a [u8],
        limits: Limits,
    ) -> Result<Self, MessageError> {
        Ok(match kind {
            FrameKind::Stop => Self::Stop(demo::Stop::decode(payload)?),
            FrameKind::FileHeader => Self::FileHeader(demo::FileHeader::decode(payload)?),
            FrameKind::FileInfo => Self::FileInfo(demo::FileInfo::decode(payload)?),
            FrameKind::SyncTick => Self::SyncTick(demo::SyncTick::decode(payload)?),
            FrameKind::SendTables => Self::SendTables(demo::SendTables::decode(payload)?),
            FrameKind::ClassInfo => Self::ClassInfo(demo::ClassInfo::decode(payload)?),
            FrameKind::StringTables => {
                Self::StringTables(demo::StringTablesSnapshot::decode(payload)?)
            }
            FrameKind::Packet | FrameKind::SignonPacket => {
                Self::Packet(demo::Packet::decode(payload)?.with_limits(limits))
            }
            FrameKind::ConsoleCmd => Self::ConsoleCmd(demo::ConsoleCmd::decode(payload)?),
            FrameKind::CustomData => Self::CustomData(demo::CustomData::decode(payload)?),
            FrameKind::CustomDataCallbacks => {
                Self::CustomDataCallbacks(demo::CustomDataCallbacks::decode(payload)?)
            }
            FrameKind::UserCmd => Self::UserCmd(demo::UserCmd::decode(payload)?),
            FrameKind::FullPacket => {
                Self::FullPacket(demo::FullPacket::decode(payload)?.with_limits(limits))
            }
            FrameKind::SaveGame => Self::SaveGame(demo::SaveGame::decode(payload)?),
            FrameKind::SpawnGroups => {
                Self::SpawnGroups(demo::SpawnGroups::decode(payload)?.with_limits(limits))
            }
            FrameKind::AnimationData => Self::AnimationData(demo::AnimationData::decode(payload)?),
            FrameKind::AnimationHeader => {
                Self::AnimationHeader(demo::AnimationHeader::decode(payload)?)
            }
            FrameKind::Recovery => {
                Self::Recovery(demo::Recovery::decode(payload)?.with_limits(limits))
            }
            other => Self::Other(other),
        })
    }
}

impl<'a> Frame<'a> {
    /// Decodes the payload, propagating this frame's [`Limits`] into decoded packets;
    /// see [`DemoMessage::decode_with_limits`].
    ///
    /// # Errors
    ///
    /// When the payload is malformed.
    pub fn decode(&'a self) -> Result<DemoMessage<'a>, MessageError> {
        DemoMessage::decode_with_limits(self.kind, &self.payload, self.limits)
    }
}

/// The decoded payload of a net message.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Message<'a> {
    /// `net_NOP`.
    Nop(net::Nop),
    /// `net_SplitScreenUser`.
    SplitScreenUser(net::SplitScreenUser),
    /// `net_Tick`.
    Tick(net::Tick<'a>),
    /// `net_StringCmd`.
    StringCmd(net::StringCmd<'a>),
    /// `net_SetConVar`.
    SetConVar(net::SetConVar<'a>),
    /// `net_SignonState`.
    SignonState(net::SignonStateMessage<'a>),
    /// `net_SpawnGroup_Load`.
    SpawnGroupLoad(net::SpawnGroupLoad<'a>),
    /// `net_SpawnGroup_ManifestUpdate`.
    SpawnGroupManifestUpdate(net::SpawnGroupManifestUpdate<'a>),
    /// `net_SpawnGroup_SetCreationTick`.
    SpawnGroupSetCreationTick(net::SpawnGroupSetCreationTick),
    /// `net_SpawnGroup_Unload`.
    SpawnGroupUnload(net::SpawnGroupUnload),
    /// `net_SpawnGroup_LoadCompleted`.
    SpawnGroupLoadCompleted(net::SpawnGroupLoadCompleted),
    /// `net_DebugOverlay`.
    DebugOverlay(net::DebugOverlay<'a>),
    /// `svc_ServerInfo`.
    ServerInfo(net::ServerInfo<'a>),
    /// `svc_FlattenedSerializer`.
    FlattenedSerializer(net::FlattenedSerializer<'a>),
    /// `svc_ClassInfo`.
    ClassInfo(net::ClassInfo<'a>),
    /// `svc_SetPause`.
    SetPause(net::SetPause),
    /// `svc_CreateStringTable`.
    CreateStringTable(net::CreateStringTable<'a>),
    /// `svc_UpdateStringTable`.
    UpdateStringTable(net::UpdateStringTable<'a>),
    /// `svc_VoiceInit`.
    VoiceInit(net::VoiceInit<'a>),
    /// `svc_VoiceData`.
    VoiceData(net::VoiceData<'a>),
    /// `svc_Print`.
    Print(net::Print<'a>),
    /// `svc_Sounds`.
    Sounds(net::Sounds<'a>),
    /// `svc_SetView`.
    SetView(net::SetView),
    /// `svc_ClearAllStringTables`.
    ClearAllStringTables(net::ClearAllStringTables<'a>),
    /// `svc_CmdKeyValues`.
    CmdKeyValues(net::CmdKeyValues<'a>),
    /// `svc_BSPDecal`.
    BspDecal(net::BspDecal<'a>),
    /// `svc_SplitScreen`.
    SplitScreen(net::SplitScreen),
    /// `svc_PacketEntities`.
    PacketEntities(net::PacketEntities<'a>),
    /// `svc_Prefetch`.
    Prefetch(net::Prefetch),
    /// `svc_Menu`.
    Menu(net::Menu<'a>),
    /// `svc_GetCvarValue`.
    GetCvarValue(net::GetCvarValue<'a>),
    /// `svc_StopSound`.
    StopSound(net::StopSound),
    /// `svc_PeerList`.
    PeerList(net::PeerList<'a>),
    /// `svc_PacketReliable`.
    PacketReliable(net::PacketReliable),
    /// `svc_HLTVStatus`.
    HltvStatus(net::HltvStatus<'a>),
    /// `svc_ServerSteamID`.
    ServerSteamId(net::ServerSteamId),
    /// `svc_FullFrameSplit`.
    FullFrameSplit(net::FullFrameSplit<'a>),
    /// `svc_RconServerDetails`.
    RconServerDetails(net::RconServerDetails<'a>),
    /// `svc_UserMessage`.
    UserMessage(net::UserMessage<'a>),
    /// `svc_Broadcast_Command`.
    BroadcastCommand(net::BroadcastCommand<'a>),
    /// `svc_HltvFixupOperatorStatus`.
    HltvFixupOperatorStatus(net::HltvFixupOperatorStatus<'a>),
    /// `svc_UserCmds` / `svc_UserCmdKeyframe`.
    UserCommands(net::UserCommands<'a>),
    /// `svc_NextMsgPredicted`.
    NextMsgPredicted(net::NextMsgPredicted),
    /// `svc_EncryptedData`.
    EncryptedData(net::EncryptedData<'a>),
    /// `GE_VDebugGameSessionIDEvent`.
    VDebugGameSessionId(net::VDebugGameSessionId<'a>),
    /// `GE_PlaceDecalEvent`.
    PlaceDecal(net::PlaceDecal<'a>),
    /// `GE_ClearWorldDecalsEvent`.
    ClearWorldDecals(net::ClearWorldDecals),
    /// `GE_ClearEntityDecalsEvent`.
    ClearEntityDecals(net::ClearEntityDecals),
    /// `GE_ClearDecalsForEntityEvent`.
    ClearDecalsForEntity(net::ClearDecalsForEntity),
    /// `GE_Source1LegacyGameEventList`.
    GameEventList(net::GameEventList<'a>),
    /// `GE_Source1LegacyListenEvents`.
    Source1LegacyListenEvents(net::Source1LegacyListenEvents<'a>),
    /// `GE_Source1LegacyGameEvent`.
    GameEvent(net::GameEvent<'a>),
    /// `GE_ClothStiffenAnimEvent`.
    ClothStiffenAnimEvent(net::ClothStiffenAnimEvent),
    /// `GE_ClothEffectAnimEvent`.
    ClothEffectAnimEvent(net::ClothEffectAnimEvent<'a>),
    /// `UM_AchievementEvent`.
    AchievementEvent(user::AchievementEvent),
    /// `UM_CurrentTimescale`.
    CurrentTimescale(user::CurrentTimescale),
    /// `UM_DesiredTimescale`.
    DesiredTimescale(user::DesiredTimescale),
    /// `UM_Fade`.
    Fade(user::Fade),
    /// `UM_GameTitle`.
    GameTitle(user::GameTitle),
    /// `UM_HudMsg`.
    HudMsg(user::HudMsg<'a>),
    /// `UM_HudText`.
    HudText(user::HudText<'a>),
    /// `UM_ColoredText`.
    ColoredText(user::ColoredText<'a>),
    /// `UM_RequestState`.
    RequestState(user::RequestState),
    /// `UM_ResetHUD`.
    ResetHud(user::ResetHud),
    /// `UM_Rumble`.
    Rumble(user::Rumble),
    /// `UM_SayText`.
    SayText(user::SayText<'a>),
    /// `UM_SayText2`.
    SayText2(user::SayText2<'a>),
    /// `UM_SayTextChannel`.
    SayTextChannel(user::SayTextChannel<'a>),
    /// `UM_Shake`.
    Shake(user::Shake<'a>),
    /// `UM_ShakeDir`.
    ShakeDir(user::ShakeDir<'a>),
    /// `UM_WaterShake`.
    WaterShake(user::WaterShake),
    /// `UM_TextMsg`.
    TextMsg(user::TextMsg<'a>),
    /// `UM_ScreenTilt`.
    ScreenTilt(user::ScreenTilt<'a>),
    /// `UM_VoiceMask`.
    VoiceMask(user::VoiceMask<'a>),
    /// `UM_SendAudio`.
    SendAudio(user::SendAudio<'a>),
    /// `UM_ItemPickup`.
    ItemPickup(user::ItemPickup<'a>),
    /// `UM_AmmoDenied`.
    AmmoDenied(user::AmmoDenied),
    /// `UM_ShowMenu`.
    ShowMenu(user::ShowMenu<'a>),
    /// `UM_CreditsMsg`.
    CreditsMsg(user::CreditsMsg),
    /// `UM_CloseCaptionPlaceholder`.
    CloseCaptionPlaceholder(user::CloseCaptionPlaceholder<'a>),
    /// `UM_CameraTransition`.
    CameraTransition(user::CameraTransition<'a>),
    /// `UM_AudioParameter`.
    AudioParameter(user::AudioParameter),
    /// `UM_HudError`.
    BaseHudError(user::BaseHudError),
    /// `UM_CustomGameEvent`.
    CustomGameEvent(user::CustomGameEvent<'a>),
    /// `UM_AnimGraphUpdate`.
    AnimStateGraphState(user::AnimStateGraphState<'a>),
    /// `UM_HapticsManagerPulse`.
    HapticsManagerPulse(user::HapticsManagerPulse),
    /// `UM_HapticsManagerEffect`.
    HapticsManagerEffect(user::HapticsManagerEffect),
    /// `UM_UpdateCssClasses`.
    UpdateCssClasses(user::UpdateCssClasses<'a>),
    /// `UM_ServerFrameTime`.
    ServerFrameTime(user::ServerFrameTime),
    /// `UM_LagCompensationError`.
    LagCompensationError(user::LagCompensationError),
    /// `UM_RequestDllStatus`.
    RequestDllStatus(user::RequestDllStatus<'a>),
    /// `UM_RequestUtilAction`.
    RequestUtilAction(user::RequestUtilAction),
    /// `UM_UtilActionResponse`.
    UtilActionResponse(user::UtilActionResponse<'a>),
    /// `UM_DllStatusResponse`.
    DllStatusResponse(user::DllStatusResponse<'a>),
    /// `UM_RequestInventory`.
    RequestInventory(user::RequestInventory),
    /// `UM_InventoryResponse`.
    InventoryResponse(user::InventoryResponse<'a>),
    /// `UM_RequestDiagnostic`.
    RequestDiagnostic(user::RequestDiagnostic<'a>),
    /// `UM_DiagnosticResponse`.
    DiagnosticResponse(user::DiagnosticResponse<'a>),
    /// `UM_ExtraUserData`.
    ExtraUserData(user::ExtraUserData<'a>),
    /// `UM_NotifyResponseFound`.
    NotifyResponseFound(user::NotifyResponseFound<'a>),
    /// `UM_PlayResponseConditional`.
    PlayResponseConditional(user::PlayResponseConditional<'a>),
    /// `UM_UsageReport`.
    UsageReport(user::UsageReport<'a>),
    /// `UM_RemoteServerCommand`.
    RemoteServerCommand(user::RemoteServerCommand<'a>),
    /// `UM_RemoteServerResponse`.
    RemoteServerResponse(user::RemoteServerResponse<'a>),
    /// `EM_PlayJingle`.
    PlayJingle(user::PlayJingle<'a>),
    /// `EM_ScreenOverlay`.
    ScreenOverlay(user::ScreenOverlay<'a>),
    /// `EM_PropagateForce`.
    PropagateForce(user::PropagateForce<'a>),
    /// `EM_DoSpark`.
    DoSpark(user::DoSpark<'a>),
    /// `EM_FixAngle`.
    EntityFixAngle(user::EntityFixAngle<'a>),
    /// `TE_EffectDispatch`.
    EffectDispatch(te::EffectDispatch<'a>),
    /// `TE_ArmorRicochet`.
    TeArmorRicochet(te::ArmorRicochet<'a>),
    /// `TE_BeamEntPoint`.
    TeBeamEntPoint(te::BeamEntPoint<'a>),
    /// `TE_BeamEnts`.
    TeBeamEnts(te::BeamEnts<'a>),
    /// `TE_BeamPoints`.
    TeBeamPoints(te::BeamPoints<'a>),
    /// `TE_BeamRing`.
    TeBeamRing(te::BeamRing<'a>),
    /// `TE_Bubbles`.
    TeBubbles(te::Bubbles<'a>),
    /// `TE_BubbleTrail`.
    TeBubbleTrail(te::BubbleTrail<'a>),
    /// `TE_Decal`.
    TeDecal(te::Decal<'a>),
    /// `TE_WorldDecal`.
    TeWorldDecal(te::WorldDecal<'a>),
    /// `TE_EnergySplash`.
    TeEnergySplash(te::EnergySplash<'a>),
    /// `TE_Fizz`.
    TeFizz(te::Fizz),
    /// `TE_ShatterSurface`.
    TeShatterSurface(te::ShatterSurface<'a>),
    /// `TE_GlowSprite`.
    TeGlowSprite(te::GlowSprite<'a>),
    /// `TE_Impact`.
    TeImpact(te::Impact<'a>),
    /// `TE_MuzzleFlash`.
    TeMuzzleFlash(te::MuzzleFlash<'a>),
    /// `TE_BloodStream`.
    TeBloodStream(te::BloodStream<'a>),
    /// `TE_Explosion`.
    TeExplosion(te::Explosion<'a>),
    /// `TE_Dust`.
    TeDust(te::Dust<'a>),
    /// `TE_LargeFunnel`.
    TeLargeFunnel(te::LargeFunnel<'a>),
    /// `TE_Sparks`.
    TeSparks(te::Sparks<'a>),
    /// `TE_PhysicsProp`.
    TePhysicsProp(te::PhysicsProp<'a>),
    /// `TE_Smoke`.
    TeSmoke(te::Smoke<'a>),
    /// A single combat log entry (`DOTA_UM_CombatLogDataHLTV` or `DOTA_UM_CombatLogData`).
    CombatLogEntry(dota::CombatLogEntry<'a>),
    /// A batch of combat log entries (`DOTA_UM_CombatLogBulkData`).
    CombatLogBulkData(dota::CombatLogBulkData<'a>),
    /// A spectator unit order.
    SpectatorUnitOrders(dota::SpectatorUnitOrders<'a>),
    /// An overhead alert.
    OverheadEvent(dota::OverheadEvent),
    /// A tracking projectile launch.
    TrackingProjectile(dota::TrackingProjectile<'a>),
    /// A tracking projectile was destroyed.
    DestroyTrackingProjectile {
        /// Projectile handle.
        handle: i32,
    },
    /// Tracking projectiles targeting an entity were disjointed.
    DodgeTrackingProjectiles {
        /// Index of the entity.
        entindex: i32,
        /// Whether only attack projectiles were affected.
        attacks_only: bool,
    },
    /// A linear projectile change.
    LinearProjectile(dota::LinearProjectile<'a>),
    /// A unit animation change.
    UnitAnimation(dota::UnitAnimation),
    /// A blood impact.
    BloodImpact(dota::BloodImpact),
    /// A structured chat event.
    ChatEvent(dota::ChatEvent),
    /// A shared cooldown change.
    SharedCooldown(dota::SharedCooldown<'a>),
    /// A player's map ping.
    LocationPing(dota::LocationPing<'a>),
    /// A line drawn on the map.
    MapLine(dota::MapLine<'a>),
    /// A player click sent to spectators.
    SpectatorPlayerClick(dota::SpectatorPlayerClick),
    /// A player's alert about an item.
    ItemAlert(dota::ItemAlert<'a>),
    /// A chat wheel message.
    ChatWheel(dota::ChatWheel),
    /// A player's ping about an ability or item.
    AbilityPing(dota::AbilityPing),
    /// An alert about a planned item purchase.
    WillPurchaseAlert(dota::WillPurchaseAlert),
    /// An alert about a player's buyback state.
    BuyBackStateAlert(dota::BuyBackStateAlert),
    /// An alert about the team's glyph.
    GlyphAlert(dota::GlyphAlert),
    /// An item sale.
    ItemSold(dota::ItemSold),
    /// An alert about the team's scan.
    RadarAlert(dota::RadarAlert),
    /// A neutral item and its enhancement.
    FoundNeutralItem(dota::FoundNeutralItem),
    /// A text message sent to a chat channel.
    ChatMessage(dota::ChatMessage<'a>),
    /// A unit gesture, speech, or blood-impact event (`DOTA_UM_UnitEvent`).
    UnitEvent(dota::UnitEvent<'a>),
    /// A minimap event (`DOTA_UM_MinimapEvent`).
    MinimapEvent(dota::MinimapEvent),
    /// A game-rules state transition (`DOTA_UM_GamerulesStateChanged`).
    GamerulesStateChanged(dota::GamerulesStateChanged),
    /// A Roshan popup notification (`DOTA_UM_SendRoshanPopup`).
    SendRoshanPopup(dota::SendRoshanPopup),
    /// An ability steal event (`DOTA_UM_AbilitySteal`).
    AbilitySteal(dota::AbilitySteal),
    /// A courier kill alert (`DOTA_UM_CourierKilledAlert`).
    CourierKilledAlert(dota::CourierKilledAlert<'a>),
    /// A broadcast projection ability event (`DOTA_UM_ProjectionAbility`).
    ProjectionAbility(dota::ProjectionAbility<'a>),
    /// A broadcast projection event (`DOTA_UM_ProjectionEvent`).
    ProjectionEvent(dota::ProjectionEvent),
    /// Draft penalty gold deduction (`DOTA_UM_SelectPenaltyGold`).
    SelectPenaltyGold(dota::SelectPenaltyGold),
    /// Captain change in Captain's Mode (`DOTA_UM_TeamCaptainChanged`).
    TeamCaptainChanged(dota::TeamCaptainChanged),
    /// Hero relic progress update (`DOTA_UM_HeroRelicProgress`).
    HeroRelicProgress(dota::HeroRelicProgress),
    /// Damage report (`DOTA_UM_DamageReport`).
    DamageReport(dota::DamageReport),
    /// Player tip/salute (`DOTA_UM_SalutePlayer`).
    SalutePlayer(dota::SalutePlayer<'a>),
    /// Tip alert (`DOTA_UM_TipAlert`).
    TipAlert(dota::TipAlert<'a>),
    /// Mars Arena of Blood spear attack (`DOTA_UM_MarsArenaOfBloodAttack`).
    MarsArenaOfBloodAttack(dota::MarsArenaOfBloodAttack),
    /// High-five left hanging (`DOTA_UM_HighFiveLeftHanging`).
    HighFiveLeftHanging(dota::HighFiveLeftHanging),
    /// High-five completed (`DOTA_UM_HighFiveCompleted`).
    HighFiveCompleted(dota::HighFiveCompleted),
    /// Outpost captured (`DOTA_UM_OutpostCaptured`).
    OutpostCaptured(dota::OutpostCaptured),
    /// Outpost XP granted (`DOTA_UM_OutpostGrantedXP`).
    OutpostGrantedXp(dota::OutpostGrantedXp),
    /// Guild challenge progress (`DOTA_UM_GuildChallenge_Progress`).
    GuildChallengeProgress(dota::GuildChallengeProgress<'a>),
    /// Muted players list (`DOTA_UM_MutedPlayers`).
    MutedPlayers(dota::MutedPlayers<'a>),
    /// Kill effect (`DOTA_UM_KillEffect`).
    KillEffect(dota::KillEffect),
    /// Shadow Fiend Requiem of Souls (`DOTA_UM_NevermoreRequiem`).
    NevermoreRequiem(dota::NevermoreRequiem<'a>),
    /// Global lighting color override (`DOTA_UM_GlobalLightColor`).
    GlobalLightColor(dota::GlobalLightColor),
    /// Global lighting direction override (`DOTA_UM_GlobalLightDirection`).
    GlobalLightDirection(dota::GlobalLightDirection<'a>),
    /// Bot chat line (`DOTA_UM_BotChat`).
    BotChat(dota::BotChat<'a>),
    /// `DOTA_UM_AIDebugLine`.
    AiDebugLine(dota::AiDebugLine<'a>),
    /// `DOTA_UM_CombatHeroPositions`.
    CombatHeroPositions(dota::CombatHeroPositions<'a>),
    /// `DOTA_UM_InvalidCommand`.
    InvalidCommand(dota::InvalidCommand<'a>),
    /// `DOTA_UM_MiniKillCamInfo`.
    MiniKillCamInfo(dota::MiniKillCamInfo<'a>),
    /// `DOTA_UM_MinimapDebugPoint`.
    MinimapDebugPoint(dota::MinimapDebugPoint<'a>),
    /// `DOTA_UM_SetNextAutobuyItem`.
    SetNextAutobuyItem(dota::SetNextAutobuyItem<'a>),
    /// `DOTA_UM_TutorialTipInfo`.
    TutorialTipInfo(dota::TutorialTipInfo<'a>),
    /// `DOTA_UM_HudError`.
    HudError(dota::HudError),
    /// `DOTA_UM_ItemPurchased`.
    ItemPurchased(dota::ItemPurchased),
    /// `DOTA_UM_Ping`.
    Ping(dota::Ping),
    /// `DOTA_UM_ItemFound`.
    ItemFound(dota::ItemFound),
    /// `DOTA_UM_SwapVerify`.
    SwapVerify(dota::SwapVerify),
    /// `DOTA_UM_WorldLine`.
    WorldLine(dota::WorldLine<'a>),
    /// `DOTA_UM_HalloweenDrops`.
    HalloweenDrops(dota::HalloweenDrops<'a>),
    /// `DOTA_UM_ReceivedXmasGift`.
    ReceivedXmasGift(dota::ReceivedXmasGift<'a>),
    /// `DOTA_UM_UpdateSharedContent`.
    UpdateSharedContent(dota::UpdateSharedContent),
    /// `DOTA_UM_TutorialRequestExp`.
    TutorialRequestExp(dota::TutorialRequestExp),
    /// `DOTA_UM_TutorialPingMinimap`.
    TutorialPingMinimap(dota::TutorialPingMinimap),
    /// `DOTA_UM_ShowSurvey`.
    ShowSurvey(dota::ShowSurvey<'a>),
    /// `DOTA_UM_TutorialFade`.
    TutorialFade(dota::TutorialFade),
    /// `DOTA_UM_AddQuestLogEntry`.
    AddQuestLogEntry(dota::AddQuestLogEntry<'a>),
    /// `DOTA_UM_SendStatPopup`.
    SendStatPopup(dota::SendStatPopup<'a>),
    /// `DOTA_UM_TutorialFinish`.
    TutorialFinish(dota::TutorialFinish<'a>),
    /// `DOTA_UM_SendGenericToolTip`.
    SendGenericToolTip(dota::SendGenericToolTip<'a>),
    /// `DOTA_UM_SendFinalGold`.
    SendFinalGold(dota::SendFinalGold<'a>),
    /// `DOTA_UM_CustomMsg`.
    CustomMsg(dota::CustomMsg<'a>),
    /// `DOTA_UM_CoachHUDPing`.
    CoachHudPing(dota::CoachHudPing<'a>),
    /// `DOTA_UM_ClientLoadGridNav`.
    ClientLoadGridNav(dota::ClientLoadGridNav),
    /// `DOTA_UM_ShowGenericPopup`.
    ShowGenericPopup(dota::ShowGenericPopup<'a>),
    /// `DOTA_UM_VoteStart`.
    VoteStart(dota::VoteStart<'a>),
    /// `DOTA_UM_VoteUpdate`.
    VoteUpdate(dota::VoteUpdate<'a>),
    /// `DOTA_UM_VoteEnd`.
    VoteEnd(dota::VoteEnd),
    /// `DOTA_UM_BoosterState`.
    BoosterState(dota::BoosterState<'a>),
    /// `DOTA_UM_TutorialMinimapPosition`.
    TutorialMinimapPosition(dota::TutorialMinimapPosition),
    /// `DOTA_UM_EnemyItemAlert`.
    EnemyItemAlert(dota::EnemyItemAlert),
    /// `DOTA_UM_StatsMatchDetails`.
    StatsMatchDetails(dota::StatsMatchDetails<'a>),
    /// `DOTA_UM_MiniTaunt`.
    MiniTaunt(dota::MiniTaunt),
    /// `DOTA_UM_SpeechBubble`.
    SpeechBubble(dota::SpeechBubble),
    /// `DOTA_UM_CustomHeaderMessage`.
    CustomHeaderMessage(dota::CustomHeaderMessage<'a>),
    /// `DOTA_UM_QuickBuyAlert`.
    QuickBuyAlert(dota::QuickBuyAlert),
    /// `DOTA_UM_StatsHeroDetails`.
    CombatAnalyzerStats(dota::CombatAnalyzerStats<'a>),
    /// `DOTA_UM_ModifierAlert`.
    ModifierAlert(dota::ModifierAlert<'a>),
    /// `DOTA_UM_HPManaAlert`.
    HpManaAlert(dota::HpManaAlert),
    /// `DOTA_UM_BeastChat`.
    BeastChat(dota::BeastChat<'a>),
    /// `DOTA_UM_CustomHudElement_Create`.
    CustomHudElementCreate(dota::CustomHudElementCreate<'a>),
    /// `DOTA_UM_CustomHudElement_Modify`.
    CustomHudElementModify(dota::CustomHudElementModify<'a>),
    /// `DOTA_UM_CustomHudElement_Destroy`.
    CustomHudElementDestroy(dota::CustomHudElementDestroy<'a>),
    /// `DOTA_UM_CompendiumState`.
    CompendiumState(dota::CompendiumState<'a>),
    /// `DOTA_UM_XPAlert`.
    XpAlert(dota::XpAlert),
    /// `DOTA_UM_UpdateQuestProgress`.
    UpdateQuestProgress(dota::UpdateQuestProgress),
    /// `DOTA_UM_MatchMetadata`: post-match metadata file (`CDOTAMatchMetadataFile`).
    MatchMetadata(match_data::MatchMetadataFile<'a>),
    /// `DOTA_UM_MatchDetails`: post-match summary (`CMsgDOTAMatch`).
    MatchDetails(match_data::MatchDetails<'a>),
    /// `DOTA_UM_QuestStatus`.
    QuestStatus(dota::QuestStatus),
    /// `DOTA_UM_SuggestHeroPick`.
    SuggestHeroPick(dota::SuggestHeroPick),
    /// `DOTA_UM_SuggestHeroRole`.
    SuggestHeroRole(dota::SuggestHeroRole<'a>),
    /// `DOTA_UM_KillcamDamageTaken`.
    KillcamDamageTaken(dota::KillcamDamageTaken<'a>),
    /// `DOTA_UM_RollDiceResult`.
    RollDiceResult(dota::RollDiceResult),
    /// `DOTA_UM_FlipCoinResult`.
    FlipCoinResult(dota::FlipCoinResult),
    /// `DOTA_UM_RequestItemSuggestions`.
    RequestItemSuggestions(dota::RequestItemSuggestions),
    /// `DOTA_UM_SendRoshanSpectatorPhase`.
    SendRoshanSpectatorPhase(dota::SendRoshanSpectatorPhase),
    /// `DOTA_UM_ChatWheelCooldown`.
    ChatWheelCooldown(dota::ChatWheelCooldown),
    /// `DOTA_UM_DismissAllStatPopups`.
    DismissAllStatPopups(dota::DismissAllStatPopups<'a>),
    /// `DOTA_UM_AbilityDraftRequestAbility`.
    AbilityDraftRequestAbility(dota::AbilityDraftRequestAbility),
    /// `DOTA_UM_ReplaceQueryUnit`.
    ReplaceQueryUnit(dota::ReplaceQueryUnit),
    /// `DOTA_UM_EmptyTeleportAlert`.
    EmptyTeleportAlert(dota::EmptyTeleportAlert),
    /// `DOTA_UM_ESArcanaCombo`.
    EsArcanaCombo(dota::EsArcanaCombo),
    /// `DOTA_UM_ESArcanaComboSummary`.
    EsArcanaComboSummary(dota::EsArcanaComboSummary),
    /// `DOTA_UM_ShovelUnearth`.
    ShovelUnearth(dota::ShovelUnearth<'a>),
    /// `DOTA_UM_AllStarEvent`.
    AllStarEvent(dota::AllStarEvent<'a>),
    /// `DOTA_UM_TalentTreeAlert`.
    TalentTreeAlert(dota::TalentTreeAlert),
    /// `DOTA_UM_QueuedOrderRemoved`.
    QueuedOrderRemoved(dota::QueuedOrderRemoved<'a>),
    /// `DOTA_UM_DebugChallenge`.
    DebugChallenge(dota::DebugChallenge),
    /// `DOTA_UM_OMArcanaCombo`.
    OmArcanaCombo(dota::OmArcanaCombo),
    /// `DOTA_UM_MoveCameraToUnit`.
    MoveCameraToUnit(dota::MoveCameraToUnit),
    /// `DOTA_UM_PauseMinigameData`.
    PauseMinigameData(dota::PauseMinigameData<'a>),
    /// `DOTA_UM_VersusScene_PlayerBehavior`.
    VersusScenePlayerBehaviorMsg(dota::VersusScenePlayerBehaviorMsg<'a>),
    /// `DOTA_UM_QoP_ArcanaSummary`.
    QopArcanaSummary(dota::QopArcanaSummary),
    /// `DOTA_UM_HotPotato_Created`.
    HotPotatoCreated(dota::HotPotatoCreated),
    /// `DOTA_UM_HotPotato_Exploded`.
    HotPotatoExploded(dota::HotPotatoExploded),
    /// `DOTA_UM_WK_Arcana_Progress`.
    WkArcanaProgress(dota::WkArcanaProgress),
    /// `DOTA_UM_WRArcanaProgress`.
    WrArcanaProgress(dota::WrArcanaProgress),
    /// `DOTA_UM_WRArcanaSummary`.
    WrArcanaSummary(dota::WrArcanaSummary),
    /// `DOTA_UM_EmptyItemSlotAlert`.
    EmptyItemSlotAlert(dota::EmptyItemSlotAlert),
    /// `DOTA_UM_AghsStatusAlert`.
    AghsStatusAlert(dota::AghsStatusAlert),
    /// `DOTA_UM_PingConfirmation`.
    PingConfirmation(dota::PingConfirmation<'a>),
    /// `DOTA_UM_ContextualTip`.
    ContextualTip(dota::ContextualTip<'a>),
    /// `DOTA_UM_NeutralCampAlert`.
    NeutralCampAlert(dota::NeutralCampAlert),
    /// `DOTA_UM_RockPaperScissorsStarted`.
    RockPaperScissorsStarted(dota::RockPaperScissorsStarted),
    /// `DOTA_UM_RockPaperScissorsFinished`.
    RockPaperScissorsFinished(dota::RockPaperScissorsFinished),
    /// `DOTA_UM_DuelOpponentKilled`.
    DuelOpponentKilled(dota::DuelOpponentKilled),
    /// `DOTA_UM_DuelAccepted`.
    DuelAccepted(dota::DuelAccepted),
    /// `DOTA_UM_DuelRequested`.
    DuelRequested(dota::DuelRequested),
    /// `DOTA_UM_MuertaReleaseEvent_AssignedTargetKilled`.
    MuertaAssignedTargetKilled(dota::MuertaAssignedTargetKilled),
    /// `DOTA_UM_PlayerDraftSuggestPick`.
    PlayerDraftSuggestPick(dota::PlayerDraftSuggestPick),
    /// `DOTA_UM_PlayerDraftPick`.
    PlayerDraftPick(dota::PlayerDraftPick),
    /// `DOTA_UM_GiftPlayer`.
    GiftPlayer(dota::GiftPlayer),
    /// `DOTA_UM_FacetPing`.
    FacetPing(dota::FacetPing),
    /// `DOTA_UM_InnatePing`.
    InnatePing(dota::InnatePing),
    /// `DOTA_UM_RoshanTimer`.
    RoshanTimer(dota::RoshanTimer),
    /// `DOTA_UM_NeutralCraftAvailable`.
    NeutralCraftAvailable(dota::NeutralCraftAvailable),
    /// `DOTA_UM_TimerAlert`.
    TimerAlert(dota::TimerAlert),
    /// `DOTA_UM_MadstoneAlert`.
    MadstoneAlert(dota::MadstoneAlert),
    /// `DOTA_UM_CourierLeftFountainAlert`.
    CourierLeftFountainAlert(dota::CourierLeftFountainAlert),
    /// `DOTA_UM_MonsterHunter_InvestigationsAvailable`.
    MonsterHunterInvestigationsAvailable(dota::MonsterHunterInvestigationsAvailable<'a>),
    /// `DOTA_UM_MonsterHunter_InvestigationGameState`.
    MonsterHunterInvestigationGameState(dota::MonsterHunterInvestigationGameState<'a>),
    /// `DOTA_UM_MonsterHunter_HuntAlert`.
    MonsterHunterHuntAlert(dota::MonsterHunterHuntAlert),
    /// `DOTA_UM_TormentorTimer`.
    TormentorTimer(dota::TormentorTimer),
    /// `DOTA_UM_GiveItem`.
    GiveItem(dota::GiveItem),
    /// `DOTA_UM_TidehunterArcanaProgress_Ravages`.
    TidehunterArcanaProgressRavages(dota::TidehunterArcanaProgressRavages),
    /// `DOTA_UM_TidehunterArcanaProgress_Fish`.
    TidehunterArcanaProgressFish(dota::TidehunterArcanaProgressFish),
    /// A particle system change.
    ParticleManager(particles::ParticleManager<'a>),
    /// A server sound event started.
    SoundEventStart(sound::SoundEventStart<'a>),
    /// A server sound event stopped by GUID.
    SoundEventStop(sound::SoundEventStop),
    /// A server sound event stopped by name hash.
    SoundEventStopHash(sound::SoundEventStopHash),
    /// A server sound event's parameters changed.
    SoundEventParams(sound::SoundEventParams<'a>),
    /// Fields of a server sound-library stack changed.
    SoundEventStackFields(sound::SoundEventStackFields<'a>),
    /// A kind this crate has no decoder for.
    Other(u32),
}

impl<'a> Message<'a> {
    /// Decodes the payload of a net message of `kind`.
    ///
    /// # Errors
    ///
    /// When the payload is malformed.
    pub fn decode(kind: u32, payload: &'a [u8]) -> Result<Self, MessageError> {
        Ok(match kind {
            kinds::net_messages::NOP => Self::Nop(net::Nop::decode(payload)?),
            kinds::net_messages::SPLIT_SCREEN_USER => {
                Self::SplitScreenUser(net::SplitScreenUser::decode(payload)?)
            }
            kinds::net_messages::TICK => Self::Tick(net::Tick::decode(payload)?),
            kinds::net_messages::STRING_CMD => Self::StringCmd(net::StringCmd::decode(payload)?),
            kinds::net_messages::SET_CON_VAR => Self::SetConVar(net::SetConVar::decode(payload)?),
            kinds::net_messages::SIGNON_STATE => {
                Self::SignonState(net::SignonStateMessage::decode(payload)?)
            }
            kinds::net_messages::SPAWN_GROUP_LOAD => {
                Self::SpawnGroupLoad(net::SpawnGroupLoad::decode(payload)?)
            }
            kinds::net_messages::SPAWN_GROUP_MANIFEST_UPDATE => {
                Self::SpawnGroupManifestUpdate(net::SpawnGroupManifestUpdate::decode(payload)?)
            }
            kinds::net_messages::SPAWN_GROUP_SET_CREATION_TICK => {
                Self::SpawnGroupSetCreationTick(net::SpawnGroupSetCreationTick::decode(payload)?)
            }
            kinds::net_messages::SPAWN_GROUP_UNLOAD => {
                Self::SpawnGroupUnload(net::SpawnGroupUnload::decode(payload)?)
            }
            kinds::net_messages::SPAWN_GROUP_LOAD_COMPLETED => {
                Self::SpawnGroupLoadCompleted(net::SpawnGroupLoadCompleted::decode(payload)?)
            }
            kinds::net_messages::DEBUG_OVERLAY => {
                Self::DebugOverlay(net::DebugOverlay::decode(payload)?)
            }
            kinds::svc_messages::SERVER_INFO => Self::ServerInfo(net::ServerInfo::decode(payload)?),
            kinds::svc_messages::FLATTENED_SERIALIZER => {
                Self::FlattenedSerializer(net::FlattenedSerializer::decode(payload)?)
            }
            kinds::svc_messages::CLASS_INFO => Self::ClassInfo(net::ClassInfo::decode(payload)?),
            kinds::svc_messages::SET_PAUSE => Self::SetPause(net::SetPause::decode(payload)?),
            kinds::svc_messages::CREATE_STRING_TABLE => {
                Self::CreateStringTable(net::CreateStringTable::decode(payload)?)
            }
            kinds::svc_messages::UPDATE_STRING_TABLE => {
                Self::UpdateStringTable(net::UpdateStringTable::decode(payload)?)
            }
            kinds::svc_messages::VOICE_INIT => Self::VoiceInit(net::VoiceInit::decode(payload)?),
            kinds::svc_messages::VOICE_DATA => Self::VoiceData(net::VoiceData::decode(payload)?),
            kinds::svc_messages::PRINT => Self::Print(net::Print::decode(payload)?),
            kinds::svc_messages::SOUNDS => Self::Sounds(net::Sounds::decode(payload)?),
            kinds::svc_messages::SET_VIEW => Self::SetView(net::SetView::decode(payload)?),
            kinds::svc_messages::CLEAR_ALL_STRING_TABLES => {
                Self::ClearAllStringTables(net::ClearAllStringTables::decode(payload)?)
            }
            kinds::svc_messages::CMD_KEY_VALUES => {
                Self::CmdKeyValues(net::CmdKeyValues::decode(payload)?)
            }
            kinds::svc_messages::BSP_DECAL => Self::BspDecal(net::BspDecal::decode(payload)?),
            kinds::svc_messages::SPLIT_SCREEN => {
                Self::SplitScreen(net::SplitScreen::decode(payload)?)
            }
            kinds::svc_messages::PACKET_ENTITIES => {
                Self::PacketEntities(net::PacketEntities::decode(payload)?)
            }
            kinds::svc_messages::PREFETCH => Self::Prefetch(net::Prefetch::decode(payload)?),
            kinds::svc_messages::MENU => Self::Menu(net::Menu::decode(payload)?),
            kinds::svc_messages::GET_CVAR_VALUE => {
                Self::GetCvarValue(net::GetCvarValue::decode(payload)?)
            }
            kinds::svc_messages::STOP_SOUND => Self::StopSound(net::StopSound::decode(payload)?),
            kinds::svc_messages::PEER_LIST => Self::PeerList(net::PeerList::decode(payload)?),
            kinds::svc_messages::PACKET_RELIABLE => {
                Self::PacketReliable(net::PacketReliable::decode(payload)?)
            }
            kinds::svc_messages::HLTV_STATUS => Self::HltvStatus(net::HltvStatus::decode(payload)?),
            kinds::svc_messages::SERVER_STEAM_ID => {
                Self::ServerSteamId(net::ServerSteamId::decode(payload)?)
            }
            kinds::svc_messages::FULL_FRAME_SPLIT => {
                Self::FullFrameSplit(net::FullFrameSplit::decode(payload)?)
            }
            kinds::svc_messages::RCON_SERVER_DETAILS => {
                Self::RconServerDetails(net::RconServerDetails::decode(payload)?)
            }
            kinds::svc_messages::USER_MESSAGE => {
                Self::UserMessage(net::UserMessage::decode(payload)?)
            }
            kinds::svc_messages::BROADCAST_COMMAND => {
                Self::BroadcastCommand(net::BroadcastCommand::decode(payload)?)
            }
            kinds::svc_messages::HLTV_FIXUP_OPERATOR_STATUS => {
                Self::HltvFixupOperatorStatus(net::HltvFixupOperatorStatus::decode(payload)?)
            }
            kinds::svc_messages::USER_CMDS | kinds::svc_messages::USER_CMD_KEYFRAME => {
                Self::UserCommands(net::UserCommands::decode(payload)?)
            }
            kinds::svc_messages::NEXT_MSG_PREDICTED => {
                Self::NextMsgPredicted(net::NextMsgPredicted::decode(payload)?)
            }
            kinds::svc_messages::ENCRYPTED_DATA => {
                Self::EncryptedData(net::EncryptedData::decode(payload)?)
            }
            kinds::base_game_events::V_DEBUG_GAME_SESSION_ID_EVENT => {
                Self::VDebugGameSessionId(net::VDebugGameSessionId::decode(payload)?)
            }
            kinds::base_game_events::PLACE_DECAL_EVENT => {
                Self::PlaceDecal(net::PlaceDecal::decode(payload)?)
            }
            kinds::base_game_events::CLEAR_WORLD_DECALS_EVENT => {
                Self::ClearWorldDecals(net::ClearWorldDecals::decode(payload)?)
            }
            kinds::base_game_events::CLEAR_ENTITY_DECALS_EVENT => {
                Self::ClearEntityDecals(net::ClearEntityDecals::decode(payload)?)
            }
            kinds::base_game_events::CLEAR_DECALS_FOR_ENTITY_EVENT => {
                Self::ClearDecalsForEntity(net::ClearDecalsForEntity::decode(payload)?)
            }
            kinds::base_game_events::SOURCE1_LEGACY_GAME_EVENT_LIST => {
                Self::GameEventList(net::GameEventList::decode(payload)?)
            }
            kinds::base_game_events::SOURCE1_LEGACY_LISTEN_EVENTS => {
                Self::Source1LegacyListenEvents(net::Source1LegacyListenEvents::decode(payload)?)
            }
            kinds::base_game_events::SOURCE1_LEGACY_GAME_EVENT => {
                Self::GameEvent(net::GameEvent::decode(payload)?)
            }
            kinds::base_game_events::CLOTH_STIFFEN_ANIM_EVENT => {
                Self::ClothStiffenAnimEvent(net::ClothStiffenAnimEvent::decode(payload)?)
            }
            kinds::base_game_events::CLOTH_EFFECT_ANIM_EVENT => {
                Self::ClothEffectAnimEvent(net::ClothEffectAnimEvent::decode(payload)?)
            }
            kinds::base_user_messages::ACHIEVEMENT_EVENT => {
                Self::AchievementEvent(user::AchievementEvent::decode(payload)?)
            }
            kinds::base_user_messages::CURRENT_TIMESCALE => {
                Self::CurrentTimescale(user::CurrentTimescale::decode(payload)?)
            }
            kinds::base_user_messages::DESIRED_TIMESCALE => {
                Self::DesiredTimescale(user::DesiredTimescale::decode(payload)?)
            }
            kinds::base_user_messages::FADE => Self::Fade(user::Fade::decode(payload)?),
            kinds::base_user_messages::GAME_TITLE => {
                Self::GameTitle(user::GameTitle::decode(payload)?)
            }
            kinds::base_user_messages::HUD_MSG => Self::HudMsg(user::HudMsg::decode(payload)?),
            kinds::base_user_messages::HUD_TEXT => Self::HudText(user::HudText::decode(payload)?),
            kinds::base_user_messages::COLORED_TEXT => {
                Self::ColoredText(user::ColoredText::decode(payload)?)
            }
            kinds::base_user_messages::REQUEST_STATE => {
                Self::RequestState(user::RequestState::decode(payload)?)
            }
            kinds::base_user_messages::RESET_HUD => {
                Self::ResetHud(user::ResetHud::decode(payload)?)
            }
            kinds::base_user_messages::RUMBLE => Self::Rumble(user::Rumble::decode(payload)?),
            kinds::base_user_messages::SAY_TEXT => Self::SayText(user::SayText::decode(payload)?),
            kinds::base_user_messages::SAY_TEXT2 => {
                Self::SayText2(user::SayText2::decode(payload)?)
            }
            kinds::base_user_messages::SAY_TEXT_CHANNEL => {
                Self::SayTextChannel(user::SayTextChannel::decode(payload)?)
            }
            kinds::base_user_messages::SHAKE => Self::Shake(user::Shake::decode(payload)?),
            kinds::base_user_messages::SHAKE_DIR => {
                Self::ShakeDir(user::ShakeDir::decode(payload)?)
            }
            kinds::base_user_messages::WATER_SHAKE => {
                Self::WaterShake(user::WaterShake::decode(payload)?)
            }
            kinds::base_user_messages::TEXT_MSG => Self::TextMsg(user::TextMsg::decode(payload)?),
            kinds::base_user_messages::SCREEN_TILT => {
                Self::ScreenTilt(user::ScreenTilt::decode(payload)?)
            }
            kinds::base_user_messages::VOICE_MASK => {
                Self::VoiceMask(user::VoiceMask::decode(payload)?)
            }
            kinds::base_user_messages::SEND_AUDIO => {
                Self::SendAudio(user::SendAudio::decode(payload)?)
            }
            kinds::base_user_messages::ITEM_PICKUP => {
                Self::ItemPickup(user::ItemPickup::decode(payload)?)
            }
            kinds::base_user_messages::AMMO_DENIED => {
                Self::AmmoDenied(user::AmmoDenied::decode(payload)?)
            }
            kinds::base_user_messages::SHOW_MENU => {
                Self::ShowMenu(user::ShowMenu::decode(payload)?)
            }
            kinds::base_user_messages::CREDITS_MSG => {
                Self::CreditsMsg(user::CreditsMsg::decode(payload)?)
            }
            kinds::base_user_messages::CLOSE_CAPTION_PLACEHOLDER => {
                Self::CloseCaptionPlaceholder(user::CloseCaptionPlaceholder::decode(payload)?)
            }
            kinds::base_user_messages::CAMERA_TRANSITION => {
                Self::CameraTransition(user::CameraTransition::decode(payload)?)
            }
            kinds::base_user_messages::AUDIO_PARAMETER => {
                Self::AudioParameter(user::AudioParameter::decode(payload)?)
            }
            kinds::base_user_messages::PARTICLE_MANAGER
            | kinds::dota_user_messages::PARTICLE_MANAGER => {
                Self::ParticleManager(particles::ParticleManager::decode(payload)?)
            }
            kinds::base_user_messages::HUD_ERROR => {
                Self::BaseHudError(user::BaseHudError::decode(payload)?)
            }
            kinds::base_user_messages::CUSTOM_GAME_EVENT => {
                Self::CustomGameEvent(user::CustomGameEvent::decode(payload)?)
            }
            kinds::base_user_messages::ANIM_GRAPH_UPDATE => {
                Self::AnimStateGraphState(user::AnimStateGraphState::decode(payload)?)
            }
            kinds::base_user_messages::HAPTICS_MANAGER_PULSE => {
                Self::HapticsManagerPulse(user::HapticsManagerPulse::decode(payload)?)
            }
            kinds::base_user_messages::HAPTICS_MANAGER_EFFECT => {
                Self::HapticsManagerEffect(user::HapticsManagerEffect::decode(payload)?)
            }
            kinds::base_user_messages::UPDATE_CSS_CLASSES => {
                Self::UpdateCssClasses(user::UpdateCssClasses::decode(payload)?)
            }
            kinds::base_user_messages::SERVER_FRAME_TIME => {
                Self::ServerFrameTime(user::ServerFrameTime::decode(payload)?)
            }
            kinds::base_user_messages::LAG_COMPENSATION_ERROR => {
                Self::LagCompensationError(user::LagCompensationError::decode(payload)?)
            }
            kinds::base_user_messages::REQUEST_DLL_STATUS => {
                Self::RequestDllStatus(user::RequestDllStatus::decode(payload)?)
            }
            kinds::base_user_messages::REQUEST_UTIL_ACTION => {
                Self::RequestUtilAction(user::RequestUtilAction::decode(payload)?)
            }
            kinds::base_user_messages::UTIL_ACTION_RESPONSE => {
                Self::UtilActionResponse(user::UtilActionResponse::decode(payload)?)
            }
            kinds::base_user_messages::DLL_STATUS_RESPONSE => {
                Self::DllStatusResponse(user::DllStatusResponse::decode(payload)?)
            }
            kinds::base_user_messages::REQUEST_INVENTORY => {
                Self::RequestInventory(user::RequestInventory::decode(payload)?)
            }
            kinds::base_user_messages::INVENTORY_RESPONSE => {
                Self::InventoryResponse(user::InventoryResponse::decode(payload)?)
            }
            kinds::base_user_messages::REQUEST_DIAGNOSTIC => {
                Self::RequestDiagnostic(user::RequestDiagnostic::decode(payload)?)
            }
            kinds::base_user_messages::DIAGNOSTIC_RESPONSE => {
                Self::DiagnosticResponse(user::DiagnosticResponse::decode(payload)?)
            }
            kinds::base_user_messages::EXTRA_USER_DATA => {
                Self::ExtraUserData(user::ExtraUserData::decode(payload)?)
            }
            kinds::base_user_messages::NOTIFY_RESPONSE_FOUND => {
                Self::NotifyResponseFound(user::NotifyResponseFound::decode(payload)?)
            }
            kinds::base_user_messages::PLAY_RESPONSE_CONDITIONAL => {
                Self::PlayResponseConditional(user::PlayResponseConditional::decode(payload)?)
            }
            kinds::base_user_messages::USAGE_REPORT => {
                Self::UsageReport(user::UsageReport::decode(payload)?)
            }
            kinds::base_user_messages::REMOTE_SERVER_COMMAND => {
                Self::RemoteServerCommand(user::RemoteServerCommand::decode(payload)?)
            }
            kinds::base_user_messages::REMOTE_SERVER_RESPONSE => {
                Self::RemoteServerResponse(user::RemoteServerResponse::decode(payload)?)
            }
            kinds::base_entity_messages::PLAY_JINGLE => {
                Self::PlayJingle(user::PlayJingle::decode(payload)?)
            }
            kinds::base_entity_messages::SCREEN_OVERLAY => {
                Self::ScreenOverlay(user::ScreenOverlay::decode(payload)?)
            }
            kinds::base_entity_messages::PROPAGATE_FORCE => {
                Self::PropagateForce(user::PropagateForce::decode(payload)?)
            }
            kinds::base_entity_messages::DO_SPARK => Self::DoSpark(user::DoSpark::decode(payload)?),
            kinds::base_entity_messages::FIX_ANGLE => {
                Self::EntityFixAngle(user::EntityFixAngle::decode(payload)?)
            }
            kinds::te_messages::EFFECT_DISPATCH => {
                Self::EffectDispatch(te::EffectDispatch::decode(payload)?)
            }
            kinds::te_messages::ARMOR_RICOCHET => {
                Self::TeArmorRicochet(te::ArmorRicochet::decode(payload)?)
            }
            kinds::te_messages::BEAM_ENT_POINT => {
                Self::TeBeamEntPoint(te::BeamEntPoint::decode(payload)?)
            }
            kinds::te_messages::BEAM_ENTS => Self::TeBeamEnts(te::BeamEnts::decode(payload)?),
            kinds::te_messages::BEAM_POINTS => Self::TeBeamPoints(te::BeamPoints::decode(payload)?),
            kinds::te_messages::BEAM_RING => Self::TeBeamRing(te::BeamRing::decode(payload)?),
            kinds::te_messages::BUBBLES => Self::TeBubbles(te::Bubbles::decode(payload)?),
            kinds::te_messages::BUBBLE_TRAIL => {
                Self::TeBubbleTrail(te::BubbleTrail::decode(payload)?)
            }
            kinds::te_messages::DECAL => Self::TeDecal(te::Decal::decode(payload)?),
            kinds::te_messages::WORLD_DECAL => Self::TeWorldDecal(te::WorldDecal::decode(payload)?),
            kinds::te_messages::ENERGY_SPLASH => {
                Self::TeEnergySplash(te::EnergySplash::decode(payload)?)
            }
            kinds::te_messages::FIZZ => Self::TeFizz(te::Fizz::decode(payload)?),
            kinds::te_messages::SHATTER_SURFACE => {
                Self::TeShatterSurface(te::ShatterSurface::decode(payload)?)
            }
            kinds::te_messages::GLOW_SPRITE => Self::TeGlowSprite(te::GlowSprite::decode(payload)?),
            kinds::te_messages::IMPACT => Self::TeImpact(te::Impact::decode(payload)?),
            kinds::te_messages::MUZZLE_FLASH => {
                Self::TeMuzzleFlash(te::MuzzleFlash::decode(payload)?)
            }
            kinds::te_messages::BLOOD_STREAM => {
                Self::TeBloodStream(te::BloodStream::decode(payload)?)
            }
            kinds::te_messages::EXPLOSION => Self::TeExplosion(te::Explosion::decode(payload)?),
            kinds::te_messages::DUST => Self::TeDust(te::Dust::decode(payload)?),
            kinds::te_messages::LARGE_FUNNEL => {
                Self::TeLargeFunnel(te::LargeFunnel::decode(payload)?)
            }
            kinds::te_messages::SPARKS => Self::TeSparks(te::Sparks::decode(payload)?),
            kinds::te_messages::PHYSICS_PROP => {
                Self::TePhysicsProp(te::PhysicsProp::decode(payload)?)
            }
            kinds::te_messages::SMOKE => Self::TeSmoke(te::Smoke::decode(payload)?),
            kinds::base_game_events::SOS_START_SOUND_EVENT => {
                Self::SoundEventStart(sound::SoundEventStart::decode(payload)?)
            }
            kinds::base_game_events::SOS_STOP_SOUND_EVENT => {
                Self::SoundEventStop(sound::SoundEventStop::decode(payload)?)
            }
            kinds::base_game_events::SOS_STOP_SOUND_EVENT_HASH => {
                Self::SoundEventStopHash(sound::SoundEventStopHash::decode(payload)?)
            }
            kinds::base_game_events::SOS_SET_SOUND_EVENT_PARAMS => {
                Self::SoundEventParams(sound::SoundEventParams::decode(payload)?)
            }
            kinds::base_game_events::SOS_SET_LIBRARY_STACK_FIELDS => {
                Self::SoundEventStackFields(sound::SoundEventStackFields::decode(payload)?)
            }
            other => return dota::decode_message(other, payload),
        })
    }
}

impl<'a> NetMessage<'a> {
    /// Decodes the payload; see [`Message::decode`].
    ///
    /// # Errors
    ///
    /// When the payload is malformed.
    pub fn decode(&'a self) -> Result<Message<'a>, MessageError> {
        Message::decode(self.kind, &self.payload)
    }
}
