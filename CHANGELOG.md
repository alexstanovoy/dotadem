# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate follows
[Semantic Versioning](https://semver.org/).

## [0.1.0] - Unreleased

### Added

- The demo container: file header, frame iterator, bounded Snappy decompression of compressed
  payloads, the net messages inside packets, and configurable limits on all of it.
- Decoders for the messages of demo frames and packets (`message`): file header and info, sync
  tick, send tables, class info, string tables, packets, full packets, spawn groups, net tick,
  server info, class info, string table creation and updates, packet entities headers, game
  event list and event shells and the user-message wrapper. `Frame::decode`,
  `NetMessage::decode`.
- The message kinds as constants (`kinds`) and the vendored protocol definitions (`proto/`,
  `definitions`), checked against each other by a test.
- The `dump` example.
- `StringTables`: the string table state machine (creation with Snappy-compressed data,
  incremental updates with key history, fixed and variable size values, per-entry compression,
  clearing, snapshots), with limits on tables, entries, value sizes and total bytes.
- The `stringtables` stage of the `dump` example.
- `Serializers`: the `CSVCMsg_FlattenedSerializer` message resolved into an immutable layout of
  serializers and fields (values, fixed arrays, vectors, nested serializers, pointers and
  polymorphic pointers) with a decoder per field, type names parsed the way the game's tools
  split them, and lookup of a field by path, by dotted name and back. `Classes`: the class
  table with the bits of a class id. Limits on symbols, fields, serializers and classes.
- Field decoders (`Decoder`, `Value`, `decode_field`): booleans, fixed-width and varint integers,
  strings, binary blocks, unscaled, quantized (with the game's range adjustment and all flags)
  and coordinate floats, vectors, normal vectors, angles and pointers.
- Field paths: the 40 ops, their Huffman code built at compile time, and `read_field_paths`.
- The `serializers` stage of the `dump` example.
- `Entities`: the entity tracker. Applies `net_Tick` and `svc_PacketEntities` messages: creates entities
  from the `instancebaseline` entries of their classes (parsed once, read again when the entry
  changes), updates them, lets them leave and enter, deletes them, keeps the baselines the server
  asks for, applies deltas in the order of their ticks, and raises `Created`, `Updated`,
  `Deleted`, `Entered` and `Left` events with the changed paths. Values are read by path or by
  dotted name, typed (`Entity::i32`, `f32`, `str`, `vector3`, `handle_at`, ...). `Handle`. A limit
  on the values all entities hold (`Limits::max_entity_values`) and on waiting deltas.
- `TickClock`: the numbering of ticks of a sequential reader, and which ticks end before a frame.
- `BitReader::read_truncated_varint32`, `read_truncated_signed_varint32`, `read_truncated_varint64`.
- The `entities` and `entityprops` stages of the `dump` example.
- Typed Source 2 game events (`game_events`): completed `GameEventDescriptor` and `GameEvent`
  key decoders (`key_t` in `gameevents.proto`), added bounded atomic `GameEvents` descriptor
  registry and `DecodedGameEvent` typed accessors (`str`, `i32`, `f32`, `bool`, `u64`), with
  `Limits::max_game_event_descriptors`, `max_game_event_keys`, and `max_game_events_bytes`.
- Dota 2 combat log decoding (`combat_log`): vendored `dota_shared_enums.proto`, added
  `kinds::combat_log` (`DOTA_COMBATLOG_TYPES`) and `CombatLogKind`, full `CombatLogEntry`
  (`CMsgDOTACombatLogEntry`) and `CombatLogBulkData` (`CDOTAUserMsg_CombatLogBulkData`) decoders
  covering `DOTA_UM_CombatLogDataHLTV` (554), `DOTA_UM_CombatLogBulkData` (470), and
  `DOTA_UM_CombatLogData` (468), `CombatLogNames` string-table resolver, and
  `Limits::max_combat_log_entries_per_message` / `max_combat_log_assist_players`.
- The `combatlog` and `gameevents` stages of the `dump` example, plus `combat_log` and
  `game_events` fuzz targets.

### Changed

- Field values that are varints are read the way the game reads them: at most 5 bytes (10 for
  64 bits), the last ends the number, and the bits above the width are dropped. Fields of a
  64-bit alias type this crate does not know (`MatchID_t`) arrive with their high bits dropped
  instead of failing the whole update.

- The decoders of the string table snapshot are named `StringTablesSnapshot`, `SnapshotTable`
  and `SnapshotItem`.
