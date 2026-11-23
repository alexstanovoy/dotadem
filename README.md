# dotadem

Reads Source 2 demo (replay) files: the file header, the frames, their Snappy-compressed
payloads, the net messages inside packets, and the protobuf messages of both. Pure Rust, no
dependencies besides an error-derive macro, no `unsafe`, fuzzed against hostile input.

## What it reads

| Layer | API |
|---|---|
| File header: the `PBDEMS2\0` magic and two offsets | [`Demo::parse`], [`Header`] |
| Frames: command, tick, size, payload; Snappy-compressed payloads are decompressed | [`Demo::frames`], [`Frame`], [`FrameKind`] |
| Net messages in the bit stream of a packet frame: type id and payload | [`packet_messages`], [`full_packet_messages`], [`NetMessage`] |
| The protobuf message in a frame or a net message | [`Frame::decode`], [`NetMessage::decode`], [`DemoMessage`], [`Message`], the decoders in [`message`] |
| String tables: creation, updates, clearing and snapshots applied in order, entries by index, key or class id | [`StringTables`], [`string_tables`] |
| Entity layout: the flattened serializers resolved into classes, fields and a decoder per field; fields by path or by dotted name | [`Serializers`], [`Classes`], [`serializers`] |
| Field paths of an entity update: the 40 ops and their Huffman code | [`read_field_paths`], [`FieldPath`], [`FieldOp`] |
| Entities: the packets applied in order, each entity's values by path or by dotted name, and the events of every packet | [`Entities`], [`Entity`], [`entities`], [`TickClock`] |
| Field values: integers and varints, booleans, strings, floats (unscaled, quantized, coordinates), vectors, angles, handles, pointers | [`Decoder`], [`decode_field`], [`Value`] |
| Dota 2 combat log: `CMsgDOTACombatLogEntry`, `CDOTAUserMsg_CombatLogBulkData`, all delivery paths (`HLTV`, `BulkData`, legacy) and `"CombatLogNames"` string-table resolution | [`combat_log`], [`CombatLogEntry`], [`CombatLogBulkData`], [`CombatLogKind`], [`CombatLogNames`] |
| Typed Source 2 game events: `GameEventList` descriptor registry and typed key-value lookups for `GameEvent` | [`game_events`], [`GameEvents`], [`DecodedGameEvent`], [`GameEventValue`] |
| Message kinds (`EDemoCommands`, `NET_Messages`, `SVC_Messages`, `DOTA_COMBATLOG_TYPES`, the user-message and game-event enumerations) | [`kinds`] |
| Building blocks | [`snappy::decompress`], [`bits::BitReader`], [`protobuf::Fields`] |

A frame's payload and a net message's payload are protobuf messages. The decoders of
[`message`] are written by hand, read only the fields a general reader uses (file header and
info, string table, class and entity packet headers, the flattened serializers, ...), borrow
strings and bytes from the input, and skip unknown fields and kinds. [`StringTables`] is the
state machine that applies the string table messages and decodes their entries. [`Serializers`]
turns the send tables into an immutable layout of every entity class, with the decoder of each
field; [`read_field_paths`] and [`decode_field`] are what an entity update is read with. [`Entities`] applies the packet entities messages: it creates entities from the baselines of their
classes, updates them, lets them leave and deletes them, and raises an [`Event`] for each. What is
decoded further (the game's own messages) is left to the layers above.

```rust,no_run
use dotadem::{Demo, FrameKind, packet_messages};

let bytes = std::fs::read("match.dem")?;
let demo = Demo::parse(&bytes)?;
for frame in demo.frames() {
    let frame = frame?;
    if matches!(frame.kind, FrameKind::Packet | FrameKind::SignonPacket) {
        for message in packet_messages(&frame.payload) {
            let message = message?;
            println!("tick {:?}: message {} of {} bytes", frame.tick, message.kind, message.payload.len());
        }
    }
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

```rust,no_run
use dotadem::{Demo, DemoMessage, Message};

let bytes = std::fs::read("match.dem")?;
let demo = Demo::parse(&bytes)?;
for frame in demo.frames() {
    let frame = frame?;
    if let DemoMessage::Packet(packet) = frame.decode()? {
        for message in packet.messages() {
            if let Message::Tick(tick) = message?.decode()? {
                println!("server tick {:?}", tick.tick);
            }
        }
    }
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

The caller reads the file (and decompresses it, when it was stored compressed): the crate works
on byte slices and does no I/O. Payloads of uncompressed frames are borrowed from the slice,
decompressed ones are owned. A net message is borrowed when it starts on a byte boundary and
copied otherwise, as the bit stream does not align messages.

## Protocol definitions

The message definitions come from Valve's protobuf files as collected by the community
repository [SteamTracking/Protobufs](https://github.com/SteamTracking/Protobufs) (Unlicense). The
files the crate reads from are copied unchanged into `proto/`; `proto/SOURCE.md` pins the commit
and lists them. The crate does not compile them: a test parses their text and checks every
field number, field type and enumeration value the decoders use, so a definition that changes
upstream fails by name when the files are updated.

The `dump` example prints what the crate reads from a file, one line per item: the messages
(`cargo run --release --example dump -- messages match.dem`), the string tables, the entity
layout (`serializers`), the events of the entities (`entities`), their values at the end of
some ticks (`entityprops`), the Dota 2 combat log (`combatlog`) and typed game events
(`gameevents`); its output formats are described in the example.

## Untrusted input

Every input is treated as hostile: reads are range-checked, every loop and allocation is bounded
by [`Limits`] (file size, payload size, decompressed size, frames per file, net messages per
packet, string tables, their entries and the bytes they store, the values entities hold), a Snappy block cannot declare more output than its input can encode, and a malformed
file or message is an [`Error`] or [`MessageError`] that names the frame, byte or bit it was
found at, never a panic. The code has
no `unsafe` (`#![forbid(unsafe_code)]`) and its readers are fuzzed (`fuzz/`, libFuzzer on stable
Rust).

## Minimum Rust version

1.88.

## License

BSD-3-Clause, see the `LICENSE` file.
