//! Prints what the crate reads from a demo file, one line per item.
//!
//! ```sh
//! cargo run --release --example dump -- messages match.dem
//! ```
//!
//! Two stages: `messages` and `stringtables`.
//!
//! `messages` prints one line per message, in file order:
//!
//! ```text
//! <tick> <D|E><kind> <size>[ <name>=<value>]...
//! ```
//!
//! `D` is the payload of a frame, `E` a net message embedded in the packet frames
//! (`DEM_Packet` and `DEM_SignonPacket`; the snapshot of a full packet is left out). `size` is
//! the payload's length in bytes. The names are the fields of the decoded messages, in a fixed
//! order, those the message has: integers in decimal, booleans as `true` or `false`, floats as
//! their IEEE bits (`0x3d088889`), strings in quotes with `\xNN` for every byte outside printable
//! ASCII, `<name>_len` for the length of a bytes field and `<name>=<count>` for a repeated one.
//! Players' names and ids are never printed.
//!
//! `stringtables` prints what the string table messages do, in file order, with the ticks of
//! `messages`. A table creation: `<tick> create <id> "<name>" fixed=<bool> size=<n> bits=<n>
//! flags=<n> varint=<bool>`; clearing all tables: `<tick> clear`; every entry stored by a message
//! (a snapshot stores every entry of the tables it covers): `<tick> entry "<table>" <index>
//! "<key>" <value>`. A value is `-` when the entry has none, otherwise `<length>:<hash>`, the
//! FNV-1a 64-bit hash of its bytes in hex. At the end, the tables as they stand: `end table <id>
//! "<name>" entries=<n>` and `end entry <id> <index> "<key>" <value>`. Keys are quoted like strings.
//!
//! Ticks count the way a streaming reader numbers them: the file header is tick -1, the frames up
//! to and including the sync tick are tick 0, and after it a frame that stores another tick than
//! the one before starts a new tick: the stored one, or the previous tick plus one when that is
//! higher.

use std::fmt::{Display, Write as _};
use std::io::Write as _;

use dotadem::message::net;
use dotadem::string_tables::Table;
use dotadem::{Demo, DemoMessage, FrameKind, Message, MessageError, StringTables, packet_messages};

/// The tick a streaming reader assigns to each frame.
struct Clock {
    tick: i64,
    sync_seen: bool,
    header_done: bool,
}

impl Clock {
    fn new() -> Self {
        Self {
            tick: -1,
            sync_seen: false,
            header_done: false,
        }
    }

    /// The tick of a frame of `kind` that the file stores as `stored` (`-1` for no tick).
    fn tick_of(&mut self, kind: FrameKind, stored: i64) -> i64 {
        if !self.header_done {
            self.header_done = true;
            return -1;
        }
        if !self.sync_seen {
            self.tick = self.tick.max(0);
            self.sync_seen = kind == FrameKind::SyncTick;
        } else if stored != self.tick {
            self.tick = (self.tick + 1).max(stored);
        }
        self.tick
    }
}

/// `bytes` in quotes, with `\xNN` for every byte outside printable ASCII and for `"` and `\`.
fn quote(bytes: &[u8]) -> String {
    let mut quoted = String::from("\"");
    for &byte in bytes {
        match byte {
            b'"' | b'\\' => write!(quoted, "\\x{byte:02x}").unwrap(),
            0x20..=0x7e => quoted.push(char::from(byte)),
            _ => write!(quoted, "\\x{byte:02x}").unwrap(),
        }
    }
    quoted.push('"');
    quoted
}

/// One output line under construction.
struct Line(String);

impl Line {
    fn new(tick: i64, tag: &str, size: usize) -> Self {
        Self(format!("{tick} {tag} {size}"))
    }

    fn field(&mut self, name: &str, value: impl Display) {
        write!(self.0, " {name}={value}").unwrap();
    }

    fn number(&mut self, name: &str, value: Option<impl Display>) {
        if let Some(value) = value {
            self.field(name, value);
        }
    }

    fn flag(&mut self, name: &str, value: Option<bool>) {
        self.number(name, value);
    }

    fn float(&mut self, name: &str, value: Option<f32>) {
        if let Some(value) = value {
            self.field(name, format_args!("0x{:08x}", value.to_bits()));
        }
    }

    fn text(&mut self, name: &str, value: Option<&str>) {
        if let Some(value) = value {
            self.field(name, quote(value.as_bytes()));
        }
    }

    fn bytes_len(&mut self, name: &str, value: Option<&[u8]>) {
        if let Some(value) = value {
            self.field(&format!("{name}_len"), value.len());
        }
    }
}

fn describe_demo(line: &mut Line, message: &DemoMessage<'_>) -> Result<(), MessageError> {
    match message {
        DemoMessage::FileHeader(header) => {
            line.text("demo_file_stamp", header.demo_file_stamp);
            line.number("patch_version", header.patch_version);
            line.text("map_name", header.map_name);
            line.text("game_directory", header.game_directory);
            line.number("fullpackets_version", header.fullpackets_version);
            line.number("build_num", header.build_num);
            line.text("game", header.game);
            line.number("server_start_tick", header.server_start_tick);
            line.text("demo_version_name", header.demo_version_name);
        }
        DemoMessage::FileInfo(info) => {
            line.float("playback_time", info.playback_time);
            line.number("playback_ticks", info.playback_ticks);
            line.number("playback_frames", info.playback_frames);
            if let Some(dota) = info
                .game_info()?
                .map(|game| game.dota())
                .transpose()?
                .flatten()
            {
                line.number("match_id", dota.match_id);
                line.number("game_mode", dota.game_mode);
                line.number("game_winner", dota.game_winner);
                line.number("leagueid", dota.leagueid);
                line.number("end_time", dota.end_time);
            }
        }
        DemoMessage::SendTables(tables) => {
            line.field("serializer_len", tables.serializer()?.len());
        }
        DemoMessage::ClassInfo(info) => line.field("classes", info.classes().checked_len()?),
        DemoMessage::StringTables(snapshot) => {
            let (mut items, mut clientside) = (0, 0);
            let mut tables = 0;
            for table in snapshot.tables() {
                let table = table?;
                tables += 1;
                items += table.items().checked_len()?;
                clientside += table.items_clientside().checked_len()?;
            }
            line.field("tables", tables);
            line.field("items", items);
            line.field("items_clientside", clientside);
        }
        DemoMessage::SpawnGroups(groups) => line.field("msgs", groups.msgs().checked_len()?),
        _ => {}
    }
    Ok(())
}

fn describe_net(line: &mut Line, message: &Message<'_>) -> Result<(), MessageError> {
    match message {
        Message::Tick(tick) => line.number("tick", tick.tick),
        Message::ServerInfo(info) => describe_server_info(line, info),
        Message::ClassInfo(info) => {
            line.flag("create_on_client", info.create_on_client);
            line.field("classes", info.classes().checked_len()?);
        }
        Message::CreateStringTable(table) => describe_created_table(line, table),
        Message::UpdateStringTable(table) => {
            line.number("table_id", table.table_id);
            line.number("num_changed_entries", table.num_changed_entries);
            line.bytes_len("string_data", table.string_data);
        }
        Message::ClearAllStringTables(clear) => {
            line.text("mapname", clear.mapname);
            line.flag("create_tables_skipped", clear.create_tables_skipped);
        }
        Message::PacketEntities(entities) => describe_entities(line, entities)?,
        Message::GameEventList(list) => {
            line.field("descriptors", list.descriptors().checked_len()?)
        }
        Message::GameEvent(event) => {
            line.text("event_name", event.event_name);
            line.number("eventid", event.eventid);
        }
        _ => {}
    }
    Ok(())
}

fn describe_server_info(line: &mut Line, info: &net::ServerInfo<'_>) {
    line.number("protocol", info.protocol);
    line.number("server_count", info.server_count);
    line.flag("is_dedicated", info.is_dedicated);
    line.flag("is_hltv", info.is_hltv);
    line.number("max_clients", info.max_clients);
    line.number("max_classes", info.max_classes);
    line.number("player_slot", info.player_slot);
    line.float("tick_interval", info.tick_interval);
    line.text("game_dir", info.game_dir);
    line.text("map_name", info.map_name);
}

fn describe_created_table(line: &mut Line, table: &net::CreateStringTable<'_>) {
    line.text("name", table.name);
    line.number("num_entries", table.num_entries);
    line.flag("user_data_fixed_size", table.user_data_fixed_size);
    line.number("user_data_size", table.user_data_size);
    line.number("user_data_size_bits", table.user_data_size_bits);
    line.number("flags", table.flags);
    line.bytes_len("string_data", table.string_data);
    line.number("uncompressed_size", table.uncompressed_size);
    line.flag("data_compressed", table.data_compressed);
    line.flag("using_varint_bitcounts", table.using_varint_bitcounts);
}

fn describe_entities(
    line: &mut Line,
    entities: &net::PacketEntities<'_>,
) -> Result<(), MessageError> {
    line.number("max_entries", entities.max_entries);
    line.number("updated_entries", entities.updated_entries);
    line.flag("legacy_is_delta", entities.legacy_is_delta);
    line.flag("update_baseline", entities.update_baseline);
    line.number("baseline", entities.baseline);
    line.number("delta_from", entities.delta_from);
    line.bytes_len("entity_data", entities.entity_data);
    line.flag("pending_full_frame", entities.pending_full_frame);
    line.number(
        "active_spawngroup_handle",
        entities.active_spawngroup_handle,
    );
    line.number(
        "max_spawngroup_creationsequence",
        entities.max_spawngroup_creationsequence,
    );
    line.number(
        "last_cmd_number_executed",
        entities.last_cmd_number_executed,
    );
    line.number("server_tick", entities.server_tick);
    line.bytes_len("serialized_entities", entities.serialized_entities);
    line.field(
        "alternate_baselines",
        entities.alternate_baselines().checked_len()?,
    );
    Ok(())
}

fn messages(
    demo: &Demo<'_>,
    out: &mut impl std::io::Write,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut clock = Clock::new();
    for frame in demo.frames() {
        let frame = frame?;
        let tick = clock.tick_of(frame.kind, stored_tick(frame.tick));
        let mut line = Line::new(
            tick,
            &format!("D{}", frame.kind.code()),
            frame.payload.len(),
        );
        describe_demo(&mut line, &frame.decode()?)?;
        writeln!(out, "{}", line.0)?;
        if !matches!(frame.kind, FrameKind::Packet | FrameKind::SignonPacket) {
            continue;
        }
        for message in packet_messages(&frame.payload) {
            let message = message?;
            let mut line = Line::new(tick, &format!("E{}", message.kind), message.payload.len());
            describe_net(&mut line, &message.decode()?)?;
            writeln!(out, "{}", line.0)?;
        }
    }
    Ok(())
}

/// The tick as the file stores it, `-1` for none.
fn stored_tick(tick: Option<u32>) -> i64 {
    tick.map_or(-1, |tick| i64::from(tick as i32))
}

/// FNV-1a, 64 bits.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn value_text(value: Option<&[u8]>) -> String {
    value.map_or_else(
        || "-".to_owned(),
        |value| format!("{}:{:016x}", value.len(), fnv1a(value)),
    )
}

fn entry_line(tick: &str, table: &Table, index: usize, out: &mut Vec<u8>) {
    let entry = table.get(index).expect("the entry was stored");
    writeln!(
        out,
        "{tick} entry {} {index} {} {}",
        quote(table.name().as_bytes()),
        quote(entry.key),
        value_text(entry.value)
    )
    .unwrap();
}

fn string_tables(
    demo: &Demo<'_>,
    out: &mut impl std::io::Write,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut clock = Clock::new();
    let mut tables = StringTables::default();
    // The lines of one message are written after it is applied: the closure cannot return an error.
    let mut lines = Vec::new();
    for frame in demo.frames() {
        let frame = frame?;
        let tick = clock
            .tick_of(frame.kind, stored_tick(frame.tick))
            .to_string();
        let frame_message = frame.decode()?;
        tables.apply_frame(&frame_message, |table, index| {
            entry_line(&tick, table, index, &mut lines)
        })?;
        out.write_all(&std::mem::take(&mut lines))?;
        let DemoMessage::Packet(packet) = frame_message else {
            continue;
        };
        for message in packet.messages() {
            let message = message?;
            let message = message.decode()?;
            match &message {
                Message::CreateStringTable(create) => writeln!(
                    lines,
                    "{tick} create {} {} fixed={} size={} bits={} flags={} varint={}",
                    tables.len(),
                    quote(create.name.unwrap_or_default().as_bytes()),
                    create.user_data_fixed_size.unwrap_or(false),
                    create.user_data_size.unwrap_or(0),
                    create.user_data_size_bits.unwrap_or(0),
                    create.flags.unwrap_or(0),
                    create.using_varint_bitcounts.unwrap_or(false)
                )?,
                Message::ClearAllStringTables(_) => writeln!(lines, "{tick} clear")?,
                _ => {}
            }
            tables.apply_message(&message, |table, index| {
                entry_line(&tick, table, index, &mut lines)
            })?;
            out.write_all(&std::mem::take(&mut lines))?;
        }
    }
    for (id, table) in tables.iter().enumerate() {
        writeln!(
            out,
            "end table {id} {} entries={}",
            quote(table.name().as_bytes()),
            table.len()
        )?;
        for entry in table.entries() {
            writeln!(
                out,
                "end entry {id} {} {} {}",
                entry.index,
                quote(entry.key),
                value_text(entry.value)
            )?;
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(stage), Some(path), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: dump messages|stringtables <file.dem>".into());
    };
    let bytes = std::fs::read(&path)?;
    let demo = Demo::parse(&bytes)?;
    let mut out = std::io::BufWriter::with_capacity(1 << 20, std::io::stdout().lock());
    match stage.as_str() {
        "messages" => messages(&demo, &mut out)?,
        "stringtables" => string_tables(&demo, &mut out)?,
        _ => return Err(format!("unknown stage {stage:?}; known: messages, stringtables").into()),
    }
    out.flush()?;
    Ok(())
}
