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
pub mod net;
pub mod particles;
pub mod sound;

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
    /// `DEM_FullPacket`.
    FullPacket(demo::FullPacket<'a>),
    /// `DEM_SpawnGroups`.
    SpawnGroups(demo::SpawnGroups<'a>),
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
            FrameKind::FullPacket => {
                Self::FullPacket(demo::FullPacket::decode(payload)?.with_limits(limits))
            }
            FrameKind::SpawnGroups => Self::SpawnGroups(demo::SpawnGroups::decode(payload)?),
            FrameKind::Recovery => Self::Recovery(demo::Recovery::decode(payload)?),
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
    /// `net_Tick`.
    Tick(net::Tick<'a>),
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
    /// `svc_ServerInfo`.
    ServerInfo(net::ServerInfo<'a>),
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
    /// `svc_ClearAllStringTables`.
    ClearAllStringTables(net::ClearAllStringTables<'a>),
    /// `svc_PacketEntities`.
    PacketEntities(net::PacketEntities<'a>),
    /// `svc_HLTVStatus`.
    HltvStatus(net::HltvStatus<'a>),
    /// `GE_Source1LegacyGameEventList`.
    GameEventList(net::GameEventList<'a>),
    /// `GE_Source1LegacyGameEvent`.
    GameEvent(net::GameEvent<'a>),
    /// `svc_UserMessage`.
    UserMessage(net::UserMessage<'a>),
    /// `UM_SayText2`.
    SayText2(net::SayText2<'a>),
    /// `UM_VoiceMask`.
    VoiceMask(net::VoiceMask<'a>),
    /// `UM_SendAudio`.
    SendAudio(net::SendAudio<'a>),
    /// `TE_EffectDispatch`.
    EffectDispatch(net::EffectDispatch<'a>),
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
            kinds::net_messages::TICK => Self::Tick(net::Tick::decode(payload)?),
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
            kinds::svc_messages::SERVER_INFO => Self::ServerInfo(net::ServerInfo::decode(payload)?),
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
            kinds::svc_messages::CLEAR_ALL_STRING_TABLES => {
                Self::ClearAllStringTables(net::ClearAllStringTables::decode(payload)?)
            }
            kinds::svc_messages::PACKET_ENTITIES => {
                Self::PacketEntities(net::PacketEntities::decode(payload)?)
            }
            kinds::svc_messages::HLTV_STATUS => Self::HltvStatus(net::HltvStatus::decode(payload)?),
            kinds::base_game_events::SOURCE1_LEGACY_GAME_EVENT_LIST => {
                Self::GameEventList(net::GameEventList::decode(payload)?)
            }
            kinds::base_game_events::SOURCE1_LEGACY_GAME_EVENT => {
                Self::GameEvent(net::GameEvent::decode(payload)?)
            }
            kinds::svc_messages::USER_MESSAGE => {
                Self::UserMessage(net::UserMessage::decode(payload)?)
            }
            kinds::base_user_messages::SAY_TEXT2 => Self::SayText2(net::SayText2::decode(payload)?),
            kinds::base_user_messages::VOICE_MASK => {
                Self::VoiceMask(net::VoiceMask::decode(payload)?)
            }
            kinds::base_user_messages::SEND_AUDIO => {
                Self::SendAudio(net::SendAudio::decode(payload)?)
            }
            kinds::base_user_messages::PARTICLE_MANAGER => {
                Self::ParticleManager(particles::ParticleManager::decode(payload)?)
            }
            kinds::te_messages::EFFECT_DISPATCH => {
                Self::EffectDispatch(net::EffectDispatch::decode(payload)?)
            }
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
