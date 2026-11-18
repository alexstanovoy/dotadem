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

### Changed

- The decoders of the string table snapshot are named `StringTablesSnapshot`, `SnapshotTable`
  and `SnapshotItem`.
