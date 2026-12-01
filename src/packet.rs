use std::borrow::Cow;

use crate::bits::BitReader;
use crate::error::{Error, Fault, Result};
use crate::limits::Limits;
use crate::protobuf::bytes_field;

/// The field of the packet message that holds the bit stream of net messages.
const PACKET_DATA_FIELD: u32 = 3;
/// The field of the full-packet message that holds the packet.
const FULL_PACKET_PACKET_FIELD: u32 = 2;

/// One net message of a packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetMessage<'a> {
    /// The message type id.
    pub kind: u32,
    /// The message, a protobuf message. The bit stream does not align messages to bytes:
    /// borrowed when this one happens to start on a byte boundary, copied otherwise.
    pub payload: Cow<'a, [u8]>,
}

/// The net messages in the payload of a packet frame ([`FrameKind::Packet`] or
/// [`FrameKind::SignonPacket`]) under [`Limits::DEFAULT`].
///
/// [`FrameKind::Packet`]: crate::FrameKind::Packet
/// [`FrameKind::SignonPacket`]: crate::FrameKind::SignonPacket
#[must_use]
pub fn packet_messages(payload: &[u8]) -> PacketMessages<'_> {
    PacketMessages::new(payload, Limits::DEFAULT)
}

/// The net messages in the payload of a [`FrameKind::FullPacket`] frame, which holds a packet
/// as one of its fields, under [`Limits::DEFAULT`].
///
/// [`FrameKind::FullPacket`]: crate::FrameKind::FullPacket
#[must_use]
pub fn full_packet_messages(payload: &[u8]) -> PacketMessages<'_> {
    PacketMessages::in_full_packet(payload, Limits::DEFAULT)
}

/// The net messages of a packet, in order. Ends after the first error.
#[derive(Clone, Debug)]
pub struct PacketMessages<'a> {
    state: State<'a>,
    limits: Limits,
    index: usize,
}

#[derive(Clone, Debug)]
enum State<'a> {
    Reading(BitReader<'a>),
    /// An error not yet returned.
    Failed(Error),
    Done,
}

impl<'a> PacketMessages<'a> {
    /// The messages of the packet `payload`, under `limits`.
    #[must_use]
    pub fn new(payload: &'a [u8], limits: Limits) -> Self {
        Self::start(payload, limits)
    }

    /// The messages of the packet in the full packet `payload`, under `limits`.
    #[must_use]
    pub fn in_full_packet(payload: &'a [u8], limits: Limits) -> Self {
        let packet = match nested(payload, FULL_PACKET_PACKET_FIELD, &limits) {
            Ok(packet) => packet,
            Err(error) => return Self::failed(error, limits),
        };
        Self::start(packet, limits)
    }

    /// The messages of a bit stream: the `data` field of a packet that is already decoded.
    /// Enforces `limits.max_decompressed_bytes`, `limits.max_payload_bytes`, and
    /// `limits.max_net_messages`.
    #[must_use]
    pub fn of_bit_stream(data: &'a [u8], limits: Limits) -> Self {
        if let Err(error) = check_packet_len(data.len(), &limits) {
            return Self::failed(error, limits);
        }
        Self {
            state: State::Reading(BitReader::new(data)),
            limits,
            index: 0,
        }
    }

    fn start(packet: &'a [u8], limits: Limits) -> Self {
        match nested(packet, PACKET_DATA_FIELD, &limits) {
            Ok(data) => Self::of_bit_stream(data, limits),
            Err(error) => Self::failed(error, limits),
        }
    }

    fn failed(error: Error, limits: Limits) -> Self {
        Self {
            state: State::Failed(error),
            limits,
            index: 0,
        }
    }
}

fn check_packet_len(len: usize, limits: &Limits) -> Result<()> {
    if len > limits.max_decompressed_bytes {
        return Err(Error::Packet {
            offset: 0,
            fault: Fault::PayloadTooLarge {
                size: len as u64,
                limit: limits.max_decompressed_bytes as u64,
            },
        });
    }
    Ok(())
}

/// The field `number` of `message`, empty when it has none.
fn nested<'a>(message: &'a [u8], number: u32, limits: &Limits) -> Result<&'a [u8]> {
    check_packet_len(message.len(), limits)?;
    bytes_field(message, number)
        .map(Option::unwrap_or_default)
        .map_err(|(offset, fault)| Error::Packet { offset, fault })
}

fn read_message<'a>(
    reader: &mut BitReader<'a>,
    limits: &Limits,
) -> std::result::Result<NetMessage<'a>, Fault> {
    let kind = reader.read_ubitvar()?;
    let size = reader.read_varint32()?;
    let size = usize::try_from(size).unwrap_or(usize::MAX);
    if size > limits.max_payload_bytes {
        return Err(Fault::PayloadTooLarge {
            size: size as u64,
            limit: limits.max_payload_bytes as u64,
        });
    }
    let payload = reader.read_bytes(size)?;
    Ok(NetMessage { kind, payload })
}

impl<'a> Iterator for PacketMessages<'a> {
    type Item = Result<NetMessage<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        let State::Reading(reader) = &mut self.state else {
            return match std::mem::replace(&mut self.state, State::Done) {
                State::Failed(error) => Some(Err(error)),
                _ => None,
            };
        };
        // The stream ends with up to 7 bits of padding; a message takes more than that.
        if reader.bits_left() < 8 {
            self.state = State::Done;
            return None;
        }
        let bit = reader.position();
        let index = self.index;
        self.index += 1;
        let result = if index >= self.limits.max_net_messages {
            Err(Fault::TooManyNetMessages {
                limit: self.limits.max_net_messages as u64,
            })
        } else {
            read_message(reader, &self.limits)
        };
        match result {
            Ok(message) => Some(Ok(message)),
            Err(fault) => {
                self.state = State::Done;
                Some(Err(Error::NetMessage { index, bit, fault }))
            }
        }
    }
}

impl std::iter::FusedIterator for PacketMessages<'_> {}
