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
  `StringTables::{key_str, entity_name, unit_name, modifier_name, cooldown_name, player_info, player_infos, econ_item, econ_items, query_port}`,
  `ModifierEntry::{key, name, name_str, parent_handle, caster_handle, ability_handle}`,
  `ModifierInstance::name_str`, `ActiveModifiersTable::sync`, crate-root modifier re-exports,
  and `FusedIterator` for `Frames`, `PacketMessages`, `Fields`, `Repeated`, `PackedVarints`,
  `PackedSint32`, `PackedFloats`, `Submessages`, `CombatLogEntries`, `BufferedCombatLogEntries`,
  and `TickEnds`.
- Complete protobuf coverage for remaining Source 2 and Dota 2 messages: all remaining `demo.proto`
  frames (`ConsoleCmd`, `CustomData`, `CustomDataCallbacks`, `UserCmd`, `SaveGame`,
  `AnimationData`, `AnimationHeader`, `CGameInfo.cs`), remaining `NET_Messages` (`Nop`,
  `SplitScreenUser`, `StringCmd`, `DebugOverlay`, `PlayerInfo`, `Rgba`, `Transform`), remaining
  `SVC_Messages` (`FlattenedSerializer`, `Print`, `Sounds`, `SetView`, `CmdKeyValues`, `BspDecal`,
  `SplitScreen`, `Prefetch`, `Menu`, `GetCvarValue`, `StopSound`, `PeerList`, `PacketReliable`,
  `ServerSteamId`, `FullFrameSplit`, `RconServerDetails`, `BroadcastCommand`,
  `HltvFixupOperatorStatus`, `UserCommands`, `NextMsgPredicted`, `EncryptedData`, and
  `PacketEntities::cmd_recv_status`), remaining `EBaseGameEvents`, all 23 `ETEProtobufIds`
  temporary entities (`message::te`), all remaining `EBaseUserMessages` and `EBaseEntityMessages`
  (`message::user`), all remaining `CUserMsg_ParticleManager` submessages, all remaining
  `EDotaUserMessages` (including `WorldLine`, `RollDiceResult`, `FlipCoinResult`, Arcana
  progress/combo/summary messages, `InnatePing`, `MonsterHunter*`, and `CombatAnalyzerStats`),
  post-match `DOTA_UM_MatchMetadata` (`CDOTAMatchMetadataFile`), `DOTA_UM_MatchDetails`
  (`CMsgDOTAMatch`), and `CSOEconItem` (`message::match_data`), plus build-6997 enum additions
  (`CHAT_MESSAGE_HORN_OF_BATTLE_USED = 128`, `UM_EntitySpawnGroupChanged = 171`,
  `GE_MoveWorldDecalsEvent = 215`, `GAME_PARTICLE_MANAGER_EVENT_SET_CONTROL_POINT_CLIENT_SNAPSHOT = 42`).
- Embedded binary payload decoders and random-access/streaming helpers:
  `SpawnGroups::messages`, `Recovery::messages`, `NonTransmittedEntities::headers`,
  `name_hash::string_token` (`CUtlStringToken` MurmurHash2), `sound::PackedParams` and
  `SoundEventStart::{params, position}`, bounded Valve Binary KeyValues (`vbkv::VbkvReader`)
  wired onto `GameSessionConfiguration`, `CmdKeyValues`, and `Menu`, plus `Demo::{frame_at, file_info_frame, secondary_frame}` and `DemoReader::{position, frame_index, seek_to_offset}` with reusable compressed-frame scratch buffering.

### Fixed

- Stop `Repeated::next` and `Submessages::next` permanently after the first element error (matching
  their documented contract and `PackedVarints`).
- Reject finite `(min, max)` bounds in `Quantized::new` whose adjusted span overflows single
  precision (which previously allowed `+inf` bounds and `NaN` range multipliers under combined
  rounding and integer-exact flags).
- Preserve and update `Entity::spawn_group_handle` when recreating an existing entity with the same
  class and serial.
- Avoid advancing `Entities::server_tick` when a future-tick delta packet is deferred; advance it
  when the deferred packet is drained and committed.
- Treat empty byte slices (`Some(&[])`, as emitted by `StringTables::replace_snapshot` for absent
  snapshot data) as clearing the slot in `ActiveModifiersTable::observe`.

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
