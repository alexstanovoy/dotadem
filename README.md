# dotadem

Reads Source 2 demo (replay) files: the file header, the frames, their Snappy-compressed
payloads, the net messages inside packets, and the protobuf messages of both. Pure Rust, no
dependencies besides an error-derive macro, no `unsafe`, fuzzed against hostile input.

## What it reads

| Layer | API |
|---|---|
| File header: the `PBDEMS2\0` magic and two offsets | [`Demo::parse`], [`DemoReader::new`], [`Header`] |
| Frames: command, tick, size, payload; Snappy-compressed payloads are decompressed (in-memory or streaming, with offset random access and seeking) | [`Demo::frames`], [`Demo::frame_at`], [`DemoReader`], [`Frame`], [`FrameKind`] |
| Net messages in the bit stream of a packet, spawn-groups, or recovery frame | [`packet_messages`], [`full_packet_messages`], [`NetMessage`], [`message::demo::SpawnGroups::messages`], [`message::demo::Recovery::messages`] |
| Protobuf messages in frames and packets: all Source 2 demo frames, `NET_*`, `SVC_*`, `GE_*`, `TE_*`, `UM_*`, `EM_*`, particle manager submessages, sound events, Dota 2 user messages, `MatchMetadata`, and `MatchDetails` | [`Frame::decode`], [`NetMessage::decode`], [`DemoMessage`], [`Message`], [`message`] |
| Embedded binary payloads: non-transmitted entity headers, packed sound parameters, Valve Binary KeyValues (`VBKV`), Source 2 string-token & resource hashes | [`message::net::NonTransmittedEntities::headers`], [`message::sound::PackedParams`], [`vbkv::VbkvReader`], [`string_token`], [`soundevent_hash`], [`resource_id`] |
| String tables: creation, updates, clearing, snapshots, and typed helpers (`userinfo`, `EconItems`, `server_query_info`, `ModifierNames`, `EntityNames`, ...) | [`StringTables`], [`string_tables`] |
| Live Dota 2 modifiers: `"ActiveModifiers"` tracking and snapshot synchronization | [`modifiers`], [`ActiveModifiersTable`], [`ModifierEntry`] |
| Entity layout: the flattened serializers resolved into classes, fields and a decoder per field; fields by path or by dotted name | [`Serializers`], [`Classes`], [`serializers`] |
| Field paths of an entity update: the 40 ops and their Huffman code | [`read_field_paths`], [`FieldPath`], [`FieldOp`] |
| Entities: the packets applied in order (or replaced from `DEM_FullPacket` snapshots), values by path or dotted name, and packet events | [`Entities`], [`Entity`], [`entities`], [`TickClock`] |
| Field values: integers and varints, booleans, strings, floats (unscaled, quantized, coordinates), vectors, angles, handles, pointers | [`Decoder`], [`decode_field`], [`Value`] |
| Dota 2 combat log: `CMsgDOTACombatLogEntry`, `CDOTAUserMsg_CombatLogBulkData`, all delivery paths (`HLTV`, `BulkData`, legacy) and `"CombatLogNames"` string-table resolution | [`combat_log`], [`CombatLogEntry`], [`CombatLogBulkData`], [`CombatLogKind`], [`CombatLogNames`] |
| Typed Source 2 game events: `GameEventList` descriptor registry and typed key-value lookups for `GameEvent` | [`game_events`], [`GameEvents`], [`DecodedGameEvent`], [`GameEventValue`] |
| Message kinds (`EDemoCommands`, `NET_Messages`, `SVC_Messages`, `DOTA_COMBATLOG_TYPES`, the user-message, temporary-entity, and game-event enumerations) | [`kinds`] |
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

[`Demo`] reads from a borrowed byte slice (`&[u8]`) with zero I/O, while [`DemoReader`] streams
frames from any [`std::io::Read`] (and supports offset seeking for `Read + Seek`) with
`O(max_decompressed_bytes)` peak memory. Payloads of uncompressed frames read via [`Demo`] are
borrowed from the slice; decompressed ones are owned. A net message is borrowed when it starts on a
byte boundary and copied otherwise, as the bit stream does not align messages.

## Protocol definitions

The message definitions come from Valve's protobuf files (from
[SteamTracking/Protobufs](https://github.com/SteamTracking/Protobufs) and Dota 2 build 6997
protobuf descriptors; see `proto/SOURCE.md` for per-file provenance). The crate does not compile
them: a test parses their text and checks every field number, field type and enumeration value the
decoders use, so a definition that changes upstream fails by name when the files are updated.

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
