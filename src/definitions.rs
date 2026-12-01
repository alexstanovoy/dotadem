//! What the crate takes from the vendored protocol definitions (`proto/`), as data: every protobuf
//! message the decoders read, with the number and type of each field they use, and every
//! enumeration of message kinds, with all its values. The decoders and the constants of
//! [`kinds`] are generated from these same tables, so a number exists once in the
//! source; the tests compare the tables with the text of the `.proto` files.

use crate::message::{demo, dota, dota_extra, match_data, net, particles, te, user};
use crate::{kinds, modifiers};

/// How a field is declared in the `.proto` file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    /// `optional` or `required`: at most one value is kept, the last.
    Single,
    /// `repeated`.
    Repeated,
}

/// A field a decoder reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldDefinition {
    /// The field's name in the `.proto` file; also the name of the decoder's field or accessor.
    pub name: &'static str,
    /// The field number.
    pub number: u32,
    /// The protobuf type: a scalar (`int32`, `string`, ...) or a message's full name without
    /// the file's package (`CDemoClassInfo.class_t`).
    pub proto_type: &'static str,
    /// Whether the field is repeated.
    pub label: Label,
}

/// A message a decoder reads, with the fields it reads; the other fields are skipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageDefinition {
    /// The `.proto` file that declares the message, as the file is named in `proto/`.
    pub file: &'static str,
    /// The message's name, nested ones joined by dots (`CGameInfo.CDotaGameInfo`).
    pub name: &'static str,
    /// The fields read.
    pub fields: &'static [FieldDefinition],
}

/// An enumeration of message kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnumDefinition {
    /// The `.proto` file that declares the enumeration.
    pub file: &'static str,
    /// The enumeration's name.
    pub name: &'static str,
    /// Every value: name and number.
    pub values: &'static [(&'static str, i32)],
}

/// The messages the decoders read.
pub fn messages() -> impl Iterator<Item = &'static MessageDefinition> {
    [
        demo::DEMO,
        net::NETWORK_BASE_TYPES,
        net::NET_MESSAGES,
        user::BASE_USER_MESSAGES,
        te::TE_MESSAGES,
        net::GAME_EVENTS,
        crate::message::sound::SOUND_EVENTS,
        dota::DOTA_COMMON_MESSAGES,
        dota_extra::DOTA_COMMON_EXTRA,
        dota::DOTA_SHARED_ENUMS,
        dota_extra::DOTA_SHARED_EXTRA,
        dota::DOTA_USER_MESSAGES,
        dota_extra::DOTA_USER_EXTRA,
        match_data::BASE_GC_MESSAGES,
        match_data::GCSDK_MESSAGES,
        match_data::OVERWORLD_MESSAGES,
        match_data::CRAFTWORKS_MESSAGES,
        match_data::MONSTER_HUNTER_MESSAGES,
        match_data::MATCH_MANAGEMENT_MESSAGES,
        match_data::DOTA_GC_COMMON_MESSAGES,
        match_data::MATCH_METADATA_MESSAGES,
        modifiers::DOTA_MODIFIERS,
        particles::USER_MESSAGES,
    ]
    .into_iter()
    .flatten()
    .copied()
}

/// The enumerations of [`kinds`].
pub fn enumerations() -> impl Iterator<Item = &'static EnumDefinition> {
    kinds::DEFINITIONS.iter().copied()
}
