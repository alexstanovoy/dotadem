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
- Safe `DEM_FullPacket` seeking APIs: `StringTables::replace_snapshot` (atomic forward/backward
  snapshot replacement with generation invalidation), `Entities::apply_snapshot` (atomic full
  snapshot replacement removing absent entities and clearing stale baselines), and `Entities::clear`.
- Expanded protobuf coverage for Source 2 and Dota 2 messages: `DEM_Stop`, `DEM_Recovery`,
  `CGameInfo.CDotaGameInfo` picks/bans and team tags, `CSVCMsg_FlattenedSerializer` coordinate
  params and `var_serializer_sym`/`send_node_sym`/`var_enum_info`, `CNETMsg_Tick` timing fields,
  `CSVCMsg_ServerInfo` session config/manifest, `CSVCMsg_PacketEntities` non-transmitted and
  out-of-PVS fields, `CUserMsg_ParticleManager` draw/frozen/text submessages, `ModifierEntry`
  custom int/float values, `net_SetConVar`, `net_SignonState`, `net_SpawnGroup_*`, `svc_SetPause`,
  `svc_VoiceInit`, `svc_VoiceData`, `svc_HLTVStatus`, `UM_SayText2`, `UM_VoiceMask`,
  `UM_SendAudio`, `TE_EffectDispatch` (with vendored `te.proto`), `Message::CombatLogEntry`/
  `CombatLogBulkData`, and Dota 2 user messages (`UnitEvent`, `MinimapEvent`,
  `GamerulesStateChanged`, `SendRoshanPopup`, `AbilitySteal`, `CourierKilledAlert`,
  `ProjectionAbility`, `ProjectionEvent`, `SelectPenaltyGold`, `TeamCaptainChanged`,
  `HeroRelicProgress`, `DamageReport`, `SalutePlayer`, `TipAlert`, `MarsArenaOfBloodAttack`,
  `HighFive*`, `Outpost*`, `GuildChallengeProgress`, `MutedPlayers`, `KillEffect`,
  `NevermoreRequiem`, `GlobalLight*`, `BotChat`).
- Additive API helpers: `Entity::zigzag_i32`, `Entity::vector2`, `Entity::vector4`,
  `Value::as_vector2`, `Value::as_vector4`, `Value::as_pointer`, `Table::key_str`,
  `StringTables::{key_str, entity_name, unit_name, modifier_name, cooldown_name}`,
  `ModifierEntry::{key, name, name_str, parent_handle, caster_handle, ability_handle}`,
  `ModifierInstance::name_str`, crate-root modifier re-exports, and `FusedIterator` for `Frames`.

### Fixed

- Honor `ProtoFlattenedSerializerField_t.var_serializer_sym` (`minusone`,
  `simulationTimeSerializer`, `funcRotatingSimulationTimeSerializer`, `animTimeSerializer`) so
  `int32` fields with the `minusone` serializer decode as `Decoder::MinusOne` rather than zigzag.
- Resolve 64-bit bitmask types `ButtonBitMask_t` and `TakeDamageFlags_t` to `Decoder::VarUnsigned64`.
- Enforce `MAX_KEY_BYTES` across the combined history prefix and suffix in string-table key decoding.
- Synchronize `Entities::apply` with `PacketEntities::server_tick` when present so callers need
  not separately forward `net_Tick` messages to avoid deferred-delta exhaustion.
- Remove unreachable `SoundEvent*` variants from `DemoMessage` (sound events are net messages on
  `Message`).

### Changed

- Field values that are varints are read the way the game reads them: at most 5 bytes (10 for
  64 bits), the last ends the number, and the bits above the width are dropped. Fields of a
  64-bit alias type this crate does not know (`MatchID_t`) arrive with their high bits dropped
  instead of failing the whole update.

- The decoders of the string table snapshot are named `StringTablesSnapshot`, `SnapshotTable`
  and `SnapshotItem`.
