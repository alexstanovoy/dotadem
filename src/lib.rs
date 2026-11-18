#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[macro_use]
mod macros;

pub mod bits;
mod bytes;
pub mod definitions;
mod demo;
mod error;
pub mod kinds;
pub mod limits;
pub mod message;
mod packet;
pub mod protobuf;
pub mod snappy;
pub mod string_tables;

pub use demo::{Demo, Frame, FrameKind, Frames, HEADER_BYTES, Header, MAGIC, NO_TICK};
pub use error::{Error, Fault, Result};
pub use limits::Limits;
pub use message::{DemoMessage, Message, MessageError};
pub use packet::{NetMessage, PacketMessages, full_packet_messages, packet_messages};
pub use string_tables::{StringTableError, StringTables};
