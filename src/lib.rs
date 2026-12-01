#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[macro_use]
mod macros;

pub mod bits;
mod bytes;
pub mod combat_log;
pub mod decoder;
pub mod definitions;
mod demo;
pub mod entities;
mod error;
pub mod field_ops;
pub mod field_path;
pub mod field_type;
pub mod game_events;
pub mod kinds;
pub mod limits;
pub mod message;
pub mod modifiers;
pub mod name_hash;
mod packet;
pub mod protobuf;
pub mod quantized;
pub mod serializers;
pub mod snappy;
pub mod string_tables;
pub mod ticks;
pub mod vbkv;

pub use combat_log::{
    BufferedCombatLogEntries, CombatLogBuffer, CombatLogBulkData, CombatLogEntries, CombatLogEntry,
    CombatLogError, CombatLogKind, CombatLogNames,
};
pub use decoder::{Decoder, Value, decode_field};
pub use demo::{Demo, DemoReader, Frame, FrameKind, Frames, HEADER_BYTES, Header, MAGIC, NO_TICK};
pub use entities::{Entities, Entity, EntityError, EntityFault, Event, EventKind, Handle};
pub use error::{Error, Fault, Result};
pub use field_ops::FieldOp;
pub use field_path::{FieldPath, read_field_paths};
pub use game_events::{
    DecodedGameEvent, Descriptor as GameEventDescriptor, DescriptorKey as GameEventDescriptorKey,
    GameEventError, GameEventField, GameEventValue, GameEvents,
};
pub use limits::Limits;
pub use message::{DemoMessage, Message, MessageError};
pub use modifiers::{
    ActiveModifiersError, ActiveModifiersTable, ModifierEntry, ModifierEntryType, ModifierInstance,
    ModifierKey,
};
pub use name_hash::{resource_id, soundevent_hash, string_token};
pub use packet::{NetMessage, PacketMessages, full_packet_messages, packet_messages};
pub use serializers::{Classes, Serializers};
pub use string_tables::{StringTableError, StringTables};
pub use ticks::{FrameTick, TickClock, TickEnd, TickEnds, TickError};
pub use vbkv::{KeyValueEvent, VbkvError, VbkvReader};
