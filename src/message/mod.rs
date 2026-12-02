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

/// Deepest chain of consecutively split singular submessages supported without heap allocation.
pub(crate) const MAX_MERGE_DEPTH: usize = 5;

/// Zero-allocation wire backing for a decoded message: either a single contiguous slice
/// (`depth == 0`) or the ordered leaf slices reached by descending `path[..depth]` inside `root`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct WireSource<'a> {
    root: &'a [u8],
    path: [u16; MAX_MERGE_DEPTH],
    depth: u8,
}

const _: () = assert!(std::mem::size_of::<WireSource<'_>>() <= 32);

impl<'a> WireSource<'a> {
    #[inline]
    pub(crate) const fn slice(raw: &'a [u8]) -> Self {
        Self {
            root: raw,
            path: [0; MAX_MERGE_DEPTH],
            depth: 0,
        }
    }

    pub(crate) fn push(self, field: u32) -> Option<Self> {
        let depth = usize::from(self.depth);
        if depth >= MAX_MERGE_DEPTH {
            return None;
        }
        let field = u16::try_from(field).ok()?;
        let mut path = self.path;
        path[depth] = field;
        Some(Self {
            root: self.root,
            path,
            depth: self.depth + 1,
        })
    }

    pub(crate) fn chunks(self) -> WireChunks<'a> {
        if self.depth == 0 {
            return WireChunks::Single(Some(self.root));
        }
        let mut frames = [&[][..]; MAX_MERGE_DEPTH];
        frames[0] = self.root;
        WireChunks::Nested {
            path: self.path,
            depth: self.depth,
            level: 0,
            done: false,
            frames,
        }
    }
}

/// Walks the leaf byte slices of a [`WireSource`] in exact wire order without allocating.
#[derive(Clone, Debug)]
pub(crate) enum WireChunks<'a> {
    Single(Option<&'a [u8]>),
    Nested {
        path: [u16; MAX_MERGE_DEPTH],
        depth: u8,
        level: u8,
        done: bool,
        frames: [&'a [u8]; MAX_MERGE_DEPTH],
    },
}

impl<'a> WireChunks<'a> {
    fn finish(&mut self) {
        match self {
            Self::Single(slice) => *slice = None,
            Self::Nested { done, .. } => *done = true,
        }
    }

    pub(crate) fn next_chunk(
        &mut self,
        message: &'static str,
    ) -> Option<Result<(usize, &'a [u8]), MessageError>> {
        match self {
            Self::Single(slice) => slice.take().map(|bytes| Ok((0, bytes))),
            Self::Nested {
                path,
                depth,
                level,
                done,
                frames,
            } => {
                if *done {
                    return None;
                }
                loop {
                    let idx = usize::from(*level);
                    let mut fields = Fields::new(frames[idx]);
                    let target = u32::from(path[idx]);
                    match fields.next_with_offset() {
                        Some(Err((offset, fault))) => {
                            *done = true;
                            return Some(Err(MessageError::new(message, offset, fault)));
                        }
                        Some(Ok((offset, field))) => {
                            frames[idx] = &frames[idx][fields.offset()..];
                            if field.number != target {
                                continue;
                            }
                            let bytes = match <&[u8] as FieldValue>::from_value(
                                field.number,
                                field.value,
                            ) {
                                Ok(bytes) => bytes,
                                Err(fault) => {
                                    *done = true;
                                    return Some(Err(MessageError::new(message, offset, fault)));
                                }
                            };
                            if *level + 1 == *depth {
                                return Some(Ok((offset, bytes)));
                            }
                            *level += 1;
                            frames[usize::from(*level)] = bytes;
                        }
                        None => {
                            frames[idx] = &[];
                            if *level == 0 {
                                *done = true;
                                return None;
                            }
                            *level -= 1;
                        }
                    }
                }
            }
        }
    }
}

/// Decodes and merges every occurrence of singular submessage `field_number` across `raw`.
pub(crate) fn merge_field<'a, T>(
    proto: &'static str,
    raw: WireSource<'a>,
    field_number: u32,
    mut decode_first: impl FnMut(&'a [u8]) -> Result<T, MessageError>,
    mut set_raw: impl FnMut(&mut T, WireSource<'a>),
    mut merge_next: impl FnMut(&mut T, &'a [u8]) -> Result<(), MessageError>,
) -> Result<Option<T>, MessageError> {
    let mut merged: Option<T> = None;
    let mut promoted = false;
    let mut chunks = raw.chunks();
    while let Some(chunk) = chunks.next_chunk(proto) {
        let (_, chunk) = chunk?;
        let mut fields = Fields::new(chunk);
        while let Some(next) = fields.next_with_offset() {
            let (offset, field) =
                next.map_err(|(offset, fault)| MessageError::new(proto, offset, fault))?;
            if field.number != field_number {
                continue;
            }
            let bytes = <&[u8] as FieldValue>::from_value(field.number, field.value)
                .map_err(|fault| MessageError::new(proto, offset, fault))?;
            match &mut merged {
                None => merged = Some(decode_first(bytes)?),
                Some(acc) => {
                    if !promoted {
                        let merged_raw = raw.push(field_number).ok_or_else(|| {
                            MessageError::new(
                                proto,
                                offset,
                                Fault::ProtobufMergeDepth {
                                    limit: MAX_MERGE_DEPTH,
                                },
                            )
                        })?;
                        set_raw(acc, merged_raw);
                        promoted = true;
                    }
                    merge_next(acc, bytes)?;
                }
            }
        }
    }
    Ok(merged)
}

/// Raw-slice state for an eager singular submessage field inside a `messages!` struct.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Submsg<'a> {
    Absent,
    Single(&'a [u8]),
    Merged,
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
macro_rules! field_value {
    ($($ty:ty => ($proto:literal, $wire:ident, $pat:pat => $out:expr);)+) => {$(
        impl FieldValue<'_> for $ty {
            const PROTO_TYPE: &'static str = $proto;
            const WIRE_TYPE: u8 = protobuf::$wire;

            fn from_value(field: u32, value: Value<'_>) -> Result<Self, Fault> {
                match value {
                    $pat => Ok($out),
                    other => Err(wrong_wire_type(field, other, Self::WIRE_TYPE)),
                }
            }
        }
    )+};
}

field_value! {
    i32 => ("int32", VARINT, Value::Varint(n) => n as i32);
    u32 => ("uint32", VARINT, Value::Varint(n) => n as u32);
    u64 => ("uint64", VARINT, Value::Varint(n) => n);
    i64 => ("int64", VARINT, Value::Varint(n) => n as i64);
    bool => ("bool", VARINT, Value::Varint(n) => n != 0);
    f32 => ("float", FIXED32, Value::Fixed32(b) => f32::from_bits(b));
    f64 => ("double", FIXED64, Value::Fixed64(b) => f64::from_bits(b));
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

macro_rules! wire_wrapper {
    ($($name:ident $(<$lt:lifetime>)? ($ty:ty) => ($proto:literal, $wire:ident, |$field:ident, $val:ident| $decode:expr);)+) => {$(
        #[derive(Clone, Copy, Debug)]
        pub(crate) struct $name $(<$lt>)? ($ty);

        impl $(<$lt>)? From<$name $(<$lt>)?> for $ty {
            fn from(value: $name $(<$lt>)?) -> Self {
                value.0
            }
        }

        impl<'a> FieldValue<'a> for $name $(<$lt>)? {
            const PROTO_TYPE: &'static str = $proto;
            const WIRE_TYPE: u8 = protobuf::$wire;

            fn from_value($field: u32, $val: Value<'a>) -> Result<Self, Fault> {
                $decode.map(Self)
            }
        }
    )+};
}

wire_wrapper! {
    Fixed32(u32) => ("fixed32", FIXED32, |f, v| match v { Value::Fixed32(b) => Ok(b), o => Err(wrong_wire_type(f, o, Self::WIRE_TYPE)) });
    Fixed64(u64) => ("fixed64", FIXED64, |f, v| match v { Value::Fixed64(b) => Ok(b), o => Err(wrong_wire_type(f, o, Self::WIRE_TYPE)) });
    Sfixed32(i32) => ("sfixed32", FIXED32, |f, v| match v { Value::Fixed32(b) => Ok(b as i32), o => Err(wrong_wire_type(f, o, Self::WIRE_TYPE)) });
    Sint32(i32) => ("sint32", VARINT, |f, v| u32::from_value(f, v).map(|z| (z >> 1) as i32 ^ -((z & 1) as i32)));
    StringBytes<'a>(&'a [u8]) => ("string", LENGTH_DELIMITED, |f, v| <&[u8]>::from_value(f, v));
}

/// The values of one field of a message, in order, without reading them: its raw wire values.
#[derive(Clone, Debug)]
struct Occurrences<'a> {
    message: &'static str,
    chunks: WireChunks<'a>,
    fields: Fields<'a>,
    number: u32,
}

impl<'a> Occurrences<'a> {
    fn new(message: &'static str, raw: WireSource<'a>, number: u32) -> Self {
        let (fields, chunks) = if raw.depth == 0 {
            (Fields::new(raw.root), WireChunks::Single(None))
        } else {
            (Fields::new(&[]), raw.chunks())
        };
        Self {
            message,
            chunks,
            fields,
            number,
        }
    }

    /// The next value of the field and the offset it starts at.
    fn next(&mut self) -> Option<Result<(usize, Value<'a>), MessageError>> {
        loop {
            match self.fields.next_with_offset() {
                Some(Err((offset, fault))) => {
                    self.chunks.finish();
                    return Some(Err(MessageError::new(self.message, offset, fault)));
                }
                Some(Ok((offset, field))) if field.number == self.number => {
                    return Some(Ok((offset, field.value)));
                }
                Some(Ok(_)) => continue,
                None => {}
            }
            match self.chunks.next_chunk(self.message)? {
                Ok((_, chunk)) => self.fields = Fields::new(chunk),
                Err(error) => return Some(Err(error)),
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

    fn next_fused<T>(
        &mut self,
        failed: &mut bool,
        decode: impl FnOnce(&'static str, u32, usize, Value<'a>) -> Result<T, MessageError>,
    ) -> Option<Result<T, MessageError>> {
        if *failed {
            return None;
        }
        let (name, number) = (self.message, self.number);
        let value = self
            .next()?
            .and_then(|(offset, value)| decode(name, number, offset, value));
        *failed = value.is_err();
        Some(value)
    }
}

/// Shared state for packed-or-unpacked repeated scalar iterators. Ends after the first error.
#[derive(Clone, Debug)]
struct PackedStream<'a> {
    occurrences: Occurrences<'a>,
    packed: Cursor<'a>,
    offset: usize,
    failed: bool,
}

impl<'a> PackedStream<'a> {
    fn new(message: &'static str, raw: WireSource<'a>, number: u32) -> Self {
        Self {
            occurrences: Occurrences::new(message, raw, number),
            packed: Cursor::new(&[]),
            offset: 0,
            failed: false,
        }
    }

    fn next_with<T: FieldValue<'a>>(
        &mut self,
        mut read_packed: impl FnMut(&mut Cursor<'a>) -> Result<Value<'a>, Fault>,
    ) -> Option<Result<T, MessageError>> {
        if self.failed {
            return None;
        }
        let (name, number) = (self.occurrences.message, self.occurrences.number);
        let value = loop {
            if self.packed.remaining() != 0 {
                break read_packed(&mut self.packed);
            }
            let (offset, value) = match self.occurrences.next()? {
                Ok(field) => field,
                Err(error) => {
                    self.failed = true;
                    return Some(Err(error));
                }
            };
            self.offset = offset;
            match value {
                Value::Bytes(bytes) => self.packed = Cursor::new(bytes),
                value => break Ok(value),
            }
        }
        .and_then(|value| T::from_value(number, value))
        .map_err(|fault| MessageError::new(name, self.offset, fault));
        self.failed = value.is_err();
        Some(value)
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
    pub(crate) fn new(message: &'static str, raw: WireSource<'a>, number: u32) -> Self {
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
        self.occurrences
            .next_fused(&mut self.failed, |name, number, offset, value| {
                T::from_value(number, value).map_err(|fault| MessageError::new(name, offset, fault))
            })
    }
}

impl<'a, T: FieldValue<'a>> FusedIterator for Repeated<'a, T> {}

/// The values of a repeated varint field in wire order, accepting packed and unpacked
/// occurrences in the same message. Ends after the first error.
#[derive(Clone, Debug)]
pub struct PackedVarints<'a, T> {
    stream: PackedStream<'a>,
    marker: PhantomData<fn() -> T>,
}

impl<'a, T> PackedVarints<'a, T> {
    pub(crate) fn new(message: &'static str, raw: WireSource<'a>, number: u32) -> Self {
        Self {
            stream: PackedStream::new(message, raw, number),
            marker: PhantomData,
        }
    }
}

impl<'a, T: FieldValue<'a>> Iterator for PackedVarints<'a, T> {
    type Item = Result<T, MessageError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.stream
            .next_with(|cursor| cursor.varint64("packed varint").map(Value::Varint))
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
    pub(crate) fn new(message: &'static str, raw: WireSource<'a>, number: u32) -> Self {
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
    stream: PackedStream<'a>,
}

impl<'a> PackedFloats<'a> {
    pub(crate) fn new(message: &'static str, raw: WireSource<'a>, number: u32) -> Self {
        Self {
            stream: PackedStream::new(message, raw, number),
        }
    }
}

impl Iterator for PackedFloats<'_> {
    type Item = Result<f32, MessageError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.stream.next_with(|cursor| {
            cursor
                .array::<4>("packed float")
                .map(|bytes| Value::Fixed32(u32::from_le_bytes(bytes)))
        })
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
    pub(crate) fn new(message: &'static str, raw: WireSource<'a>, number: u32) -> Self {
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

    /// Checks whether another occurrence of the submessage field exists without decoding it.
    pub(crate) fn has_next_raw(&mut self) -> Option<Result<(), MessageError>> {
        if self.failed {
            return None;
        }
        match self.occurrences.next()? {
            Ok(_) => Some(Ok(())),
            Err(error) => {
                self.failed = true;
                Some(Err(error))
            }
        }
    }
}

impl<'a, T: Decode<'a>> Iterator for Submessages<'a, T> {
    type Item = Result<T, MessageError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.occurrences
            .next_fused(&mut self.failed, |name, number, offset, value| {
                let bytes = <&[u8]>::from_value(number, value)
                    .map_err(|fault| MessageError::new(name, offset, fault))?;
                T::decode(bytes)
            })
    }
}

impl<'a, T: Decode<'a>> FusedIterator for Submessages<'a, T> {}

macro_rules! demo_decode_arm {
    ($ty:ty, $payload:ident, $limits:ident) => {
        <$ty as Decode>::decode($payload)?
    };
    ($ty:ty, $payload:ident, $limits:ident, with_limits) => {
        <$ty as Decode>::decode($payload)?.with_limits($limits)
    };
}

macro_rules! demo_messages {
    ($($variant:ident($ty:ty) = $first:ident $(| $rest:ident)* $(=> $wl:ident)?,)+) => {
        /// The decoded payload of a frame.
        #[derive(Clone, Copy, Debug, PartialEq)]
        #[non_exhaustive]
        pub enum DemoMessage<'a> {
            $(
                #[doc = concat!("Decoded [`FrameKind::", stringify!($first), "`] payload.")]
                $variant($ty),
            )+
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
                    $(
                        FrameKind::$first $(| FrameKind::$rest)* => {
                            Self::$variant(demo_decode_arm!($ty, payload, limits $(, $wl)?))
                        }
                    )+
                    other => Self::Other(other),
                })
            }
        }
    };
}

demo_messages! {
    Stop(demo::Stop<'a>) = Stop,
    FileHeader(demo::FileHeader<'a>) = FileHeader,
    FileInfo(demo::FileInfo<'a>) = FileInfo,
    SyncTick(demo::SyncTick<'a>) = SyncTick,
    SendTables(demo::SendTables<'a>) = SendTables,
    ClassInfo(demo::ClassInfo<'a>) = ClassInfo,
    StringTables(demo::StringTablesSnapshot<'a>) = StringTables,
    Packet(demo::Packet<'a>) = Packet | SignonPacket => with_limits,
    ConsoleCmd(demo::ConsoleCmd<'a>) = ConsoleCmd,
    CustomData(demo::CustomData<'a>) = CustomData,
    CustomDataCallbacks(demo::CustomDataCallbacks<'a>) = CustomDataCallbacks,
    UserCmd(demo::UserCmd<'a>) = UserCmd,
    FullPacket(demo::FullPacket<'a>) = FullPacket => with_limits,
    SaveGame(demo::SaveGame<'a>) = SaveGame,
    SpawnGroups(demo::SpawnGroups<'a>) = SpawnGroups => with_limits,
    AnimationData(demo::AnimationData<'a>) = AnimationData,
    AnimationHeader(demo::AnimationHeader<'a>) = AnimationHeader,
    Recovery(demo::Recovery<'a>) = Recovery => with_limits,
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

macro_rules! net_messages {
    (
        $(
            group $kinds_mod:ident {
                $($variant:ident($ty:ty) = $first:ident $(| $rest:ident)*),+ $(,)?
            }
        )+
        custom { $($custom_variants:tt)* }
        decode($payload:ident) { $($custom_arms:tt)* }
    ) => {
        /// The decoded payload of a net message.
        #[derive(Clone, Copy, Debug, PartialEq)]
        #[non_exhaustive]
        pub enum Message<'a> {
            $($(
                #[doc = concat!("Decoded [`crate::kinds::", stringify!($kinds_mod), "::", stringify!($first), "`] message.")]
                $variant($ty),
            )+)+
            $($custom_variants)*
            /// A kind this crate has no decoder for.
            Other(u32),
        }

        impl<'a> Message<'a> {
            /// Decodes the payload of a net message of `kind`.
            ///
            /// # Errors
            ///
            /// When the payload is malformed.
            pub fn decode(kind: u32, $payload: &'a [u8]) -> Result<Self, MessageError> {
                Ok(match kind {
                    $($(
                        kinds::$kinds_mod::$first $(| kinds::$kinds_mod::$rest)* => {
                            Self::$variant(<$ty as Decode>::decode($payload)?)
                        }
                    )+)+
                    $($custom_arms)*
                    other => Self::Other(other),
                })
            }
        }
    };
}

net_messages! {
    group net_messages {
        Nop(net::Nop) = NOP,
        SplitScreenUser(net::SplitScreenUser) = SPLIT_SCREEN_USER,
        Tick(net::Tick<'a>) = TICK,
        StringCmd(net::StringCmd<'a>) = STRING_CMD,
        SetConVar(net::SetConVar<'a>) = SET_CON_VAR,
        SignonState(net::SignonStateMessage<'a>) = SIGNON_STATE,
        SpawnGroupLoad(net::SpawnGroupLoad<'a>) = SPAWN_GROUP_LOAD,
        SpawnGroupManifestUpdate(net::SpawnGroupManifestUpdate<'a>) = SPAWN_GROUP_MANIFEST_UPDATE,
        SpawnGroupSetCreationTick(net::SpawnGroupSetCreationTick) = SPAWN_GROUP_SET_CREATION_TICK,
        SpawnGroupUnload(net::SpawnGroupUnload) = SPAWN_GROUP_UNLOAD,
        SpawnGroupLoadCompleted(net::SpawnGroupLoadCompleted) = SPAWN_GROUP_LOAD_COMPLETED,
        DebugOverlay(net::DebugOverlay<'a>) = DEBUG_OVERLAY,
    }
    group svc_messages {
        ServerInfo(net::ServerInfo<'a>) = SERVER_INFO,
        FlattenedSerializer(net::FlattenedSerializer<'a>) = FLATTENED_SERIALIZER,
        ClassInfo(net::ClassInfo<'a>) = CLASS_INFO,
        SetPause(net::SetPause) = SET_PAUSE,
        CreateStringTable(net::CreateStringTable<'a>) = CREATE_STRING_TABLE,
        UpdateStringTable(net::UpdateStringTable<'a>) = UPDATE_STRING_TABLE,
        VoiceInit(net::VoiceInit<'a>) = VOICE_INIT,
        VoiceData(net::VoiceData<'a>) = VOICE_DATA,
        Print(net::Print<'a>) = PRINT,
        Sounds(net::Sounds<'a>) = SOUNDS,
        SetView(net::SetView) = SET_VIEW,
        ClearAllStringTables(net::ClearAllStringTables<'a>) = CLEAR_ALL_STRING_TABLES,
        CmdKeyValues(net::CmdKeyValues<'a>) = CMD_KEY_VALUES,
        BspDecal(net::BspDecal<'a>) = BSP_DECAL,
        SplitScreen(net::SplitScreen) = SPLIT_SCREEN,
        PacketEntities(net::PacketEntities<'a>) = PACKET_ENTITIES,
        Prefetch(net::Prefetch) = PREFETCH,
        Menu(net::Menu<'a>) = MENU,
        GetCvarValue(net::GetCvarValue<'a>) = GET_CVAR_VALUE,
        StopSound(net::StopSound) = STOP_SOUND,
        PeerList(net::PeerList<'a>) = PEER_LIST,
        PacketReliable(net::PacketReliable) = PACKET_RELIABLE,
        HltvStatus(net::HltvStatus<'a>) = HLTV_STATUS,
        ServerSteamId(net::ServerSteamId) = SERVER_STEAM_ID,
        FullFrameSplit(net::FullFrameSplit<'a>) = FULL_FRAME_SPLIT,
        RconServerDetails(net::RconServerDetails<'a>) = RCON_SERVER_DETAILS,
        UserMessage(net::UserMessage<'a>) = USER_MESSAGE,
        BroadcastCommand(net::BroadcastCommand<'a>) = BROADCAST_COMMAND,
        HltvFixupOperatorStatus(net::HltvFixupOperatorStatus<'a>) = HLTV_FIXUP_OPERATOR_STATUS,
        UserCommands(net::UserCommands<'a>) = USER_CMDS | USER_CMD_KEYFRAME,
        NextMsgPredicted(net::NextMsgPredicted) = NEXT_MSG_PREDICTED,
        EncryptedData(net::EncryptedData<'a>) = ENCRYPTED_DATA,
    }
    group base_game_events {
        VDebugGameSessionId(net::VDebugGameSessionId<'a>) = V_DEBUG_GAME_SESSION_ID_EVENT,
        PlaceDecal(net::PlaceDecal<'a>) = PLACE_DECAL_EVENT,
        ClearWorldDecals(net::ClearWorldDecals) = CLEAR_WORLD_DECALS_EVENT,
        ClearEntityDecals(net::ClearEntityDecals) = CLEAR_ENTITY_DECALS_EVENT,
        ClearDecalsForEntity(net::ClearDecalsForEntity) = CLEAR_DECALS_FOR_ENTITY_EVENT,
        GameEventList(net::GameEventList<'a>) = SOURCE1_LEGACY_GAME_EVENT_LIST,
        Source1LegacyListenEvents(net::Source1LegacyListenEvents<'a>) = SOURCE1_LEGACY_LISTEN_EVENTS,
        GameEvent(net::GameEvent<'a>) = SOURCE1_LEGACY_GAME_EVENT,
        ClothStiffenAnimEvent(net::ClothStiffenAnimEvent) = CLOTH_STIFFEN_ANIM_EVENT,
        ClothEffectAnimEvent(net::ClothEffectAnimEvent<'a>) = CLOTH_EFFECT_ANIM_EVENT,
        SoundEventStart(sound::SoundEventStart<'a>) = SOS_START_SOUND_EVENT,
        SoundEventStop(sound::SoundEventStop) = SOS_STOP_SOUND_EVENT,
        SoundEventStopHash(sound::SoundEventStopHash) = SOS_STOP_SOUND_EVENT_HASH,
        SoundEventParams(sound::SoundEventParams<'a>) = SOS_SET_SOUND_EVENT_PARAMS,
        SoundEventStackFields(sound::SoundEventStackFields<'a>) = SOS_SET_LIBRARY_STACK_FIELDS,
    }
    group base_user_messages {
        AchievementEvent(user::AchievementEvent) = ACHIEVEMENT_EVENT,
        CurrentTimescale(user::CurrentTimescale) = CURRENT_TIMESCALE,
        DesiredTimescale(user::DesiredTimescale) = DESIRED_TIMESCALE,
        Fade(user::Fade) = FADE,
        GameTitle(user::GameTitle) = GAME_TITLE,
        HudMsg(user::HudMsg<'a>) = HUD_MSG,
        HudText(user::HudText<'a>) = HUD_TEXT,
        ColoredText(user::ColoredText<'a>) = COLORED_TEXT,
        RequestState(user::RequestState) = REQUEST_STATE,
        ResetHud(user::ResetHud) = RESET_HUD,
        Rumble(user::Rumble) = RUMBLE,
        SayText(user::SayText<'a>) = SAY_TEXT,
        SayText2(user::SayText2<'a>) = SAY_TEXT2,
        SayTextChannel(user::SayTextChannel<'a>) = SAY_TEXT_CHANNEL,
        Shake(user::Shake<'a>) = SHAKE,
        ShakeDir(user::ShakeDir<'a>) = SHAKE_DIR,
        WaterShake(user::WaterShake) = WATER_SHAKE,
        TextMsg(user::TextMsg<'a>) = TEXT_MSG,
        ScreenTilt(user::ScreenTilt<'a>) = SCREEN_TILT,
        VoiceMask(user::VoiceMask<'a>) = VOICE_MASK,
        SendAudio(user::SendAudio<'a>) = SEND_AUDIO,
        ItemPickup(user::ItemPickup<'a>) = ITEM_PICKUP,
        AmmoDenied(user::AmmoDenied) = AMMO_DENIED,
        ShowMenu(user::ShowMenu<'a>) = SHOW_MENU,
        CreditsMsg(user::CreditsMsg) = CREDITS_MSG,
        CloseCaptionPlaceholder(user::CloseCaptionPlaceholder<'a>) = CLOSE_CAPTION_PLACEHOLDER,
        CameraTransition(user::CameraTransition<'a>) = CAMERA_TRANSITION,
        AudioParameter(user::AudioParameter) = AUDIO_PARAMETER,
        BaseHudError(user::BaseHudError) = HUD_ERROR,
        CustomGameEvent(user::CustomGameEvent<'a>) = CUSTOM_GAME_EVENT,
        AnimStateGraphState(user::AnimStateGraphState<'a>) = ANIM_GRAPH_UPDATE,
        HapticsManagerPulse(user::HapticsManagerPulse) = HAPTICS_MANAGER_PULSE,
        HapticsManagerEffect(user::HapticsManagerEffect) = HAPTICS_MANAGER_EFFECT,
        UpdateCssClasses(user::UpdateCssClasses<'a>) = UPDATE_CSS_CLASSES,
        ServerFrameTime(user::ServerFrameTime) = SERVER_FRAME_TIME,
        LagCompensationError(user::LagCompensationError) = LAG_COMPENSATION_ERROR,
        RequestDllStatus(user::RequestDllStatus<'a>) = REQUEST_DLL_STATUS,
        RequestUtilAction(user::RequestUtilAction) = REQUEST_UTIL_ACTION,
        UtilActionResponse(user::UtilActionResponse<'a>) = UTIL_ACTION_RESPONSE,
        DllStatusResponse(user::DllStatusResponse<'a>) = DLL_STATUS_RESPONSE,
        RequestInventory(user::RequestInventory) = REQUEST_INVENTORY,
        InventoryResponse(user::InventoryResponse<'a>) = INVENTORY_RESPONSE,
        RequestDiagnostic(user::RequestDiagnostic<'a>) = REQUEST_DIAGNOSTIC,
        DiagnosticResponse(user::DiagnosticResponse<'a>) = DIAGNOSTIC_RESPONSE,
        ExtraUserData(user::ExtraUserData<'a>) = EXTRA_USER_DATA,
        NotifyResponseFound(user::NotifyResponseFound<'a>) = NOTIFY_RESPONSE_FOUND,
        PlayResponseConditional(user::PlayResponseConditional<'a>) = PLAY_RESPONSE_CONDITIONAL,
        UsageReport(user::UsageReport<'a>) = USAGE_REPORT,
        RemoteServerCommand(user::RemoteServerCommand<'a>) = REMOTE_SERVER_COMMAND,
        RemoteServerResponse(user::RemoteServerResponse<'a>) = REMOTE_SERVER_RESPONSE,
    }
    group base_entity_messages {
        PlayJingle(user::PlayJingle<'a>) = PLAY_JINGLE,
        ScreenOverlay(user::ScreenOverlay<'a>) = SCREEN_OVERLAY,
        PropagateForce(user::PropagateForce<'a>) = PROPAGATE_FORCE,
        DoSpark(user::DoSpark<'a>) = DO_SPARK,
        EntityFixAngle(user::EntityFixAngle<'a>) = FIX_ANGLE,
    }
    group te_messages {
        EffectDispatch(te::EffectDispatch<'a>) = EFFECT_DISPATCH,
        TeArmorRicochet(te::ArmorRicochet<'a>) = ARMOR_RICOCHET,
        TeBeamEntPoint(te::BeamEntPoint<'a>) = BEAM_ENT_POINT,
        TeBeamEnts(te::BeamEnts<'a>) = BEAM_ENTS,
        TeBeamPoints(te::BeamPoints<'a>) = BEAM_POINTS,
        TeBeamRing(te::BeamRing<'a>) = BEAM_RING,
        TeBubbles(te::Bubbles<'a>) = BUBBLES,
        TeBubbleTrail(te::BubbleTrail<'a>) = BUBBLE_TRAIL,
        TeDecal(te::Decal<'a>) = DECAL,
        TeWorldDecal(te::WorldDecal<'a>) = WORLD_DECAL,
        TeEnergySplash(te::EnergySplash<'a>) = ENERGY_SPLASH,
        TeFizz(te::Fizz) = FIZZ,
        TeShatterSurface(te::ShatterSurface<'a>) = SHATTER_SURFACE,
        TeGlowSprite(te::GlowSprite<'a>) = GLOW_SPRITE,
        TeImpact(te::Impact<'a>) = IMPACT,
        TeMuzzleFlash(te::MuzzleFlash<'a>) = MUZZLE_FLASH,
        TeBloodStream(te::BloodStream<'a>) = BLOOD_STREAM,
        TeExplosion(te::Explosion<'a>) = EXPLOSION,
        TeDust(te::Dust<'a>) = DUST,
        TeLargeFunnel(te::LargeFunnel<'a>) = LARGE_FUNNEL,
        TeSparks(te::Sparks<'a>) = SPARKS,
        TePhysicsProp(te::PhysicsProp<'a>) = PHYSICS_PROP,
        TeSmoke(te::Smoke<'a>) = SMOKE,
    }
    group dota_user_messages {
        SpectatorUnitOrders(dota::SpectatorUnitOrders<'a>) = SPECTATOR_PLAYER_UNIT_ORDERS,
        OverheadEvent(dota::OverheadEvent) = OVERHEAD_EVENT,
        BloodImpact(dota::BloodImpact) = TE_DOTA_BLOOD_IMPACT,
        ChatEvent(dota::ChatEvent) = CHAT_EVENT,
        SharedCooldown(dota::SharedCooldown<'a>) = SHARED_COOLDOWN,
        LocationPing(dota::LocationPing<'a>) = LOCATION_PING,
        MapLine(dota::MapLine<'a>) = MAP_LINE,
        SpectatorPlayerClick(dota::SpectatorPlayerClick) = SPECTATOR_PLAYER_CLICK,
        ItemAlert(dota::ItemAlert<'a>) = ITEM_ALERT,
        ChatWheel(dota::ChatWheel) = CHAT_WHEEL,
        AbilityPing(dota::AbilityPing) = ABILITY_PING,
        WillPurchaseAlert(dota::WillPurchaseAlert) = WILL_PURCHASE_ALERT,
        BuyBackStateAlert(dota::BuyBackStateAlert) = BUY_BACK_STATE_ALERT,
        GlyphAlert(dota::GlyphAlert) = GLYPH_ALERT,
        ItemSold(dota::ItemSold) = ITEM_SOLD,
        RadarAlert(dota::RadarAlert) = RADAR_ALERT,
        FoundNeutralItem(dota::FoundNeutralItem) = FOUND_NEUTRAL_ITEM,
        ChatMessage(dota::ChatMessage<'a>) = CHAT_MESSAGE,
        CombatLogEntry(dota::CombatLogEntry<'a>) = COMBAT_LOG_DATA_HLTV | COMBAT_LOG_DATA,
        CombatLogBulkData(dota::CombatLogBulkData<'a>) = COMBAT_LOG_BULK_DATA,
        UnitEvent(dota::UnitEvent<'a>) = UNIT_EVENT,
        MinimapEvent(dota::MinimapEvent) = MINIMAP_EVENT,
        GamerulesStateChanged(dota::GamerulesStateChanged) = GAMERULES_STATE_CHANGED,
        SendRoshanPopup(dota::SendRoshanPopup) = SEND_ROSHAN_POPUP,
        AbilitySteal(dota::AbilitySteal) = ABILITY_STEAL,
        CourierKilledAlert(dota::CourierKilledAlert<'a>) = COURIER_KILLED_ALERT,
        ProjectionAbility(dota::ProjectionAbility<'a>) = PROJECTION_ABILITY,
        ProjectionEvent(dota::ProjectionEvent) = PROJECTION_EVENT,
        SelectPenaltyGold(dota::SelectPenaltyGold) = SELECT_PENALTY_GOLD,
        TeamCaptainChanged(dota::TeamCaptainChanged) = TEAM_CAPTAIN_CHANGED,
        HeroRelicProgress(dota::HeroRelicProgress) = HERO_RELIC_PROGRESS,
        DamageReport(dota::DamageReport) = DAMAGE_REPORT,
        SalutePlayer(dota::SalutePlayer<'a>) = SALUTE_PLAYER,
        TipAlert(dota::TipAlert<'a>) = TIP_ALERT,
        MarsArenaOfBloodAttack(dota::MarsArenaOfBloodAttack) = MARS_ARENA_OF_BLOOD_ATTACK,
        HighFiveLeftHanging(dota::HighFiveLeftHanging) = HIGH_FIVE_LEFT_HANGING,
        HighFiveCompleted(dota::HighFiveCompleted) = HIGH_FIVE_COMPLETED,
        OutpostCaptured(dota::OutpostCaptured) = OUTPOST_CAPTURED,
        OutpostGrantedXp(dota::OutpostGrantedXp) = OUTPOST_GRANTED_XP,
        GuildChallengeProgress(dota::GuildChallengeProgress<'a>) = GUILD_CHALLENGE_PROGRESS,
        MutedPlayers(dota::MutedPlayers<'a>) = MUTED_PLAYERS,
        KillEffect(dota::KillEffect) = KILL_EFFECT,
        NevermoreRequiem(dota::NevermoreRequiem<'a>) = NEVERMORE_REQUIEM,
        GlobalLightColor(dota::GlobalLightColor) = GLOBAL_LIGHT_COLOR,
        GlobalLightDirection(dota::GlobalLightDirection<'a>) = GLOBAL_LIGHT_DIRECTION,
        BotChat(dota::BotChat<'a>) = BOT_CHAT,
        MatchMetadata(match_data::MatchMetadataFile<'a>) = MATCH_METADATA,
        MatchDetails(match_data::MatchDetails<'a>) = MATCH_DETAILS,
        AiDebugLine(dota::AiDebugLine<'a>) = AI_DEBUG_LINE,
        CombatHeroPositions(dota::CombatHeroPositions<'a>) = COMBAT_HERO_POSITIONS,
        InvalidCommand(dota::InvalidCommand<'a>) = INVALID_COMMAND,
        MiniKillCamInfo(dota::MiniKillCamInfo<'a>) = MINI_KILL_CAM_INFO,
        MinimapDebugPoint(dota::MinimapDebugPoint<'a>) = MINIMAP_DEBUG_POINT,
        SetNextAutobuyItem(dota::SetNextAutobuyItem<'a>) = SET_NEXT_AUTOBUY_ITEM,
        TutorialTipInfo(dota::TutorialTipInfo<'a>) = TUTORIAL_TIP_INFO,
        HudError(dota::HudError) = HUD_ERROR,
        ItemPurchased(dota::ItemPurchased) = ITEM_PURCHASED,
        Ping(dota::Ping) = PING,
        ItemFound(dota::ItemFound) = ITEM_FOUND,
        SwapVerify(dota::SwapVerify) = SWAP_VERIFY,
        WorldLine(dota::WorldLine<'a>) = WORLD_LINE,
        HalloweenDrops(dota::HalloweenDrops<'a>) = HALLOWEEN_DROPS,
        ReceivedXmasGift(dota::ReceivedXmasGift<'a>) = RECEIVED_XMAS_GIFT,
        UpdateSharedContent(dota::UpdateSharedContent) = UPDATE_SHARED_CONTENT,
        TutorialRequestExp(dota::TutorialRequestExp) = TUTORIAL_REQUEST_EXP,
        TutorialPingMinimap(dota::TutorialPingMinimap) = TUTORIAL_PING_MINIMAP,
        ShowSurvey(dota::ShowSurvey<'a>) = SHOW_SURVEY,
        TutorialFade(dota::TutorialFade) = TUTORIAL_FADE,
        AddQuestLogEntry(dota::AddQuestLogEntry<'a>) = ADD_QUEST_LOG_ENTRY,
        SendStatPopup(dota::SendStatPopup<'a>) = SEND_STAT_POPUP,
        TutorialFinish(dota::TutorialFinish<'a>) = TUTORIAL_FINISH,
        SendGenericToolTip(dota::SendGenericToolTip<'a>) = SEND_GENERIC_TOOL_TIP,
        SendFinalGold(dota::SendFinalGold<'a>) = SEND_FINAL_GOLD,
        CustomMsg(dota::CustomMsg<'a>) = CUSTOM_MSG,
        CoachHudPing(dota::CoachHudPing<'a>) = COACH_HUD_PING,
        ClientLoadGridNav(dota::ClientLoadGridNav) = CLIENT_LOAD_GRID_NAV,
        ShowGenericPopup(dota::ShowGenericPopup<'a>) = SHOW_GENERIC_POPUP,
        VoteStart(dota::VoteStart<'a>) = VOTE_START,
        VoteUpdate(dota::VoteUpdate<'a>) = VOTE_UPDATE,
        VoteEnd(dota::VoteEnd) = VOTE_END,
        BoosterState(dota::BoosterState<'a>) = BOOSTER_STATE,
        TutorialMinimapPosition(dota::TutorialMinimapPosition) = TUTORIAL_MINIMAP_POSITION,
        EnemyItemAlert(dota::EnemyItemAlert) = ENEMY_ITEM_ALERT,
        StatsMatchDetails(dota::StatsMatchDetails<'a>) = STATS_MATCH_DETAILS,
        MiniTaunt(dota::MiniTaunt) = MINI_TAUNT,
        SpeechBubble(dota::SpeechBubble) = SPEECH_BUBBLE,
        CustomHeaderMessage(dota::CustomHeaderMessage<'a>) = CUSTOM_HEADER_MESSAGE,
        QuickBuyAlert(dota::QuickBuyAlert) = QUICK_BUY_ALERT,
        CombatAnalyzerStats(dota::CombatAnalyzerStats<'a>) = STATS_HERO_DETAILS,
        ModifierAlert(dota::ModifierAlert<'a>) = MODIFIER_ALERT,
        HpManaAlert(dota::HpManaAlert) = HP_MANA_ALERT,
        BeastChat(dota::BeastChat<'a>) = BEAST_CHAT,
        CustomHudElementCreate(dota::CustomHudElementCreate<'a>) = CUSTOM_HUD_ELEMENT_CREATE,
        CustomHudElementModify(dota::CustomHudElementModify<'a>) = CUSTOM_HUD_ELEMENT_MODIFY,
        CustomHudElementDestroy(dota::CustomHudElementDestroy<'a>) = CUSTOM_HUD_ELEMENT_DESTROY,
        CompendiumState(dota::CompendiumState<'a>) = COMPENDIUM_STATE,
        XpAlert(dota::XpAlert) = XP_ALERT,
        UpdateQuestProgress(dota::UpdateQuestProgress) = UPDATE_QUEST_PROGRESS,
        QuestStatus(dota::QuestStatus) = QUEST_STATUS,
        SuggestHeroPick(dota::SuggestHeroPick) = SUGGEST_HERO_PICK,
        SuggestHeroRole(dota::SuggestHeroRole<'a>) = SUGGEST_HERO_ROLE,
        KillcamDamageTaken(dota::KillcamDamageTaken<'a>) = KILLCAM_DAMAGE_TAKEN,
        RollDiceResult(dota::RollDiceResult) = ROLL_DICE_RESULT,
        FlipCoinResult(dota::FlipCoinResult) = FLIP_COIN_RESULT,
        RequestItemSuggestions(dota::RequestItemSuggestions) = REQUEST_ITEM_SUGGESTIONS,
        SendRoshanSpectatorPhase(dota::SendRoshanSpectatorPhase) = SEND_ROSHAN_SPECTATOR_PHASE,
        ChatWheelCooldown(dota::ChatWheelCooldown) = CHAT_WHEEL_COOLDOWN,
        DismissAllStatPopups(dota::DismissAllStatPopups<'a>) = DISMISS_ALL_STAT_POPUPS,
        AbilityDraftRequestAbility(dota::AbilityDraftRequestAbility) = ABILITY_DRAFT_REQUEST_ABILITY,
        ReplaceQueryUnit(dota::ReplaceQueryUnit) = REPLACE_QUERY_UNIT,
        EmptyTeleportAlert(dota::EmptyTeleportAlert) = EMPTY_TELEPORT_ALERT,
        EsArcanaCombo(dota::EsArcanaCombo) = ES_ARCANA_COMBO,
        EsArcanaComboSummary(dota::EsArcanaComboSummary) = ES_ARCANA_COMBO_SUMMARY,
        ShovelUnearth(dota::ShovelUnearth<'a>) = SHOVEL_UNEARTH,
        AllStarEvent(dota::AllStarEvent<'a>) = ALL_STAR_EVENT,
        TalentTreeAlert(dota::TalentTreeAlert) = TALENT_TREE_ALERT,
        QueuedOrderRemoved(dota::QueuedOrderRemoved<'a>) = QUEUED_ORDER_REMOVED,
        DebugChallenge(dota::DebugChallenge) = DEBUG_CHALLENGE,
        OmArcanaCombo(dota::OmArcanaCombo) = OM_ARCANA_COMBO,
        MoveCameraToUnit(dota::MoveCameraToUnit) = MOVE_CAMERA_TO_UNIT,
        PauseMinigameData(dota::PauseMinigameData<'a>) = PAUSE_MINIGAME_DATA,
        VersusScenePlayerBehaviorMsg(dota::VersusScenePlayerBehaviorMsg<'a>) = VERSUS_SCENE_PLAYER_BEHAVIOR,
        QopArcanaSummary(dota::QopArcanaSummary) = QO_P_ARCANA_SUMMARY,
        HotPotatoCreated(dota::HotPotatoCreated) = HOT_POTATO_CREATED,
        HotPotatoExploded(dota::HotPotatoExploded) = HOT_POTATO_EXPLODED,
        WkArcanaProgress(dota::WkArcanaProgress) = WK_ARCANA_PROGRESS,
        WrArcanaProgress(dota::WrArcanaProgress) = WR_ARCANA_PROGRESS,
        WrArcanaSummary(dota::WrArcanaSummary) = WR_ARCANA_SUMMARY,
        EmptyItemSlotAlert(dota::EmptyItemSlotAlert) = EMPTY_ITEM_SLOT_ALERT,
        AghsStatusAlert(dota::AghsStatusAlert) = AGHS_STATUS_ALERT,
        PingConfirmation(dota::PingConfirmation<'a>) = PING_CONFIRMATION,
        ContextualTip(dota::ContextualTip<'a>) = CONTEXTUAL_TIP,
        NeutralCampAlert(dota::NeutralCampAlert) = NEUTRAL_CAMP_ALERT,
        RockPaperScissorsStarted(dota::RockPaperScissorsStarted) = ROCK_PAPER_SCISSORS_STARTED,
        RockPaperScissorsFinished(dota::RockPaperScissorsFinished) = ROCK_PAPER_SCISSORS_FINISHED,
        DuelOpponentKilled(dota::DuelOpponentKilled) = DUEL_OPPONENT_KILLED,
        DuelAccepted(dota::DuelAccepted) = DUEL_ACCEPTED,
        DuelRequested(dota::DuelRequested) = DUEL_REQUESTED,
        MuertaAssignedTargetKilled(dota::MuertaAssignedTargetKilled) = MUERTA_RELEASE_EVENT_ASSIGNED_TARGET_KILLED,
        PlayerDraftSuggestPick(dota::PlayerDraftSuggestPick) = PLAYER_DRAFT_SUGGEST_PICK,
        PlayerDraftPick(dota::PlayerDraftPick) = PLAYER_DRAFT_PICK,
        GiftPlayer(dota::GiftPlayer) = GIFT_PLAYER,
        FacetPing(dota::FacetPing) = FACET_PING,
        InnatePing(dota::InnatePing) = INNATE_PING,
        RoshanTimer(dota::RoshanTimer) = ROSHAN_TIMER,
        NeutralCraftAvailable(dota::NeutralCraftAvailable) = NEUTRAL_CRAFT_AVAILABLE,
        TimerAlert(dota::TimerAlert) = TIMER_ALERT,
        MadstoneAlert(dota::MadstoneAlert) = MADSTONE_ALERT,
        CourierLeftFountainAlert(dota::CourierLeftFountainAlert) = COURIER_LEFT_FOUNTAIN_ALERT,
        MonsterHunterInvestigationsAvailable(dota::MonsterHunterInvestigationsAvailable<'a>) = MONSTER_HUNTER_INVESTIGATIONS_AVAILABLE,
        MonsterHunterInvestigationGameState(dota::MonsterHunterInvestigationGameState<'a>) = MONSTER_HUNTER_INVESTIGATION_GAME_STATE,
        MonsterHunterHuntAlert(dota::MonsterHunterHuntAlert) = MONSTER_HUNTER_HUNT_ALERT,
        TormentorTimer(dota::TormentorTimer) = TORMENTOR_TIMER,
        GiveItem(dota::GiveItem) = GIVE_ITEM,
        TidehunterArcanaProgressRavages(dota::TidehunterArcanaProgressRavages) = TIDEHUNTER_ARCANA_PROGRESS_RAVAGES,
        TidehunterArcanaProgressFish(dota::TidehunterArcanaProgressFish) = TIDEHUNTER_ARCANA_PROGRESS_FISH,
    }
    custom {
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
        /// A particle system change (`UM_ParticleManager` or `DOTA_UM_ParticleManager`).
        ParticleManager(particles::ParticleManager<'a>),
    }
    decode(payload) {
        kinds::base_user_messages::PARTICLE_MANAGER
        | kinds::dota_user_messages::PARTICLE_MANAGER => {
            Self::ParticleManager(particles::ParticleManager::decode(payload)?)
        }
        kinds::dota_user_messages::TE_PROJECTILE => {
            Self::TrackingProjectile(dota::TrackingProjectile::Entity(
                dota::Projectile::decode(payload)?,
            ))
        }
        kinds::dota_user_messages::TE_PROJECTILE_LOC => {
            Self::TrackingProjectile(dota::TrackingProjectile::Location(
                dota::ProjectileLoc::decode(payload)?,
            ))
        }
        kinds::dota_user_messages::TE_DESTROY_PROJECTILE => Self::DestroyTrackingProjectile {
            handle: dota::DestroyTrackingProjectile::decode(payload)?.handle,
        },
        kinds::dota_user_messages::DODGE_TRACKING_PROJECTILES => {
            let dota::DodgeTrackingProjectiles {
                entindex,
                attacks_only,
            } = dota::DodgeTrackingProjectiles::decode(payload)?;
            Self::DodgeTrackingProjectiles {
                entindex,
                attacks_only,
            }
        }
        kinds::dota_user_messages::CREATE_LINEAR_PROJECTILE => {
            Self::LinearProjectile(dota::LinearProjectile::Create(
                dota::CreateLinearProjectile::decode(payload)?,
            ))
        }
        kinds::dota_user_messages::DESTROY_LINEAR_PROJECTILE => {
            Self::LinearProjectile(dota::LinearProjectile::Destroy(
                dota::DestroyLinearProjectile::decode(payload)?,
            ))
        }
        kinds::dota_user_messages::UPDATE_LINEAR_PROJECTILE_CP_DATA => {
            Self::LinearProjectile(dota::LinearProjectile::UpdateCpData(
                dota::UpdateLinearProjectileCpData::decode(payload)?,
            ))
        }
        kinds::dota_user_messages::TE_UNIT_ANIMATION => {
            Self::UnitAnimation(dota::UnitAnimation::Start(
                dota::UnitAnimationStart::decode(payload)?,
            ))
        }
        kinds::dota_user_messages::TE_UNIT_ANIMATION_END => {
            Self::UnitAnimation(dota::UnitAnimation::End(
                dota::UnitAnimationEnd::decode(payload)?,
            ))
        }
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
