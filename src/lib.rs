#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(docsrs, feature(doc_cfg))]

pub mod bits;
mod bytes;
mod demo;
mod error;
pub mod limits;
mod packet;
pub mod protobuf;
pub mod snappy;

pub use demo::{Demo, Frame, FrameKind, Frames, HEADER_BYTES, Header, MAGIC, NO_TICK};
pub use error::{Error, Fault, Result};
pub use limits::Limits;
pub use packet::{NetMessage, PacketMessages, full_packet_messages, packet_messages};
