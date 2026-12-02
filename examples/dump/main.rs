//! Prints what the crate reads from a demo file, one line per item.
//!
//! ```sh
//! cargo run --release --example dump -- messages match.dem
//! ```
//!
//! Eight stages: `messages`, `stringtables`, `serializers`, `decoders`, `entities`,
//! `entityprops`, `combatlog` and `gameevents`.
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
//! `serializers` prints the layout of the entities once the send tables and the class info are read:
//! `fieldop <index> <name> <weight> <code>` per field path op (the code's bits in reading order),
//! `class_bits <n>`, then per class by id `class <id> "<network name>" <serializer>/<version>`
//! followed by one line per node of its field tree that stores something, depth first in field
//! order: `<path> "<dotted name>" "<type>" <decoder>`. A path is the field indices joined by `/`.
//! The elements of an array are listed one by one (the name segment is the index in four digits),
//! the element of a vector once, as `*`; the alternatives of a polymorphic pointer follow it, with
//! `@<alternative>` added to the pointer's component. Arrays and nested serializers store nothing
//! and have no line of their own. The decoder is [`Decoder`](dotadem::Decoder)'s `Display`, with
//! the alternatives (`name/version,...`) after a polymorphic pointer.
//!
//! `decoders` runs every distinct decoder of the entity layout (by its description, in order) on a
//! pseudo-random bit stream: 4096 bytes of xorshift64 output (`x ^= x << 13; x ^= x >> 7; x ^= x
//! << 17`, byte = bits 40 to 47 of `x`) seeded with the FNV-1a hash of the description, decoded up
//! to 200 times while fewer than 27000 bits are consumed. A line per value: `<description> <n>
//! <value> <bit position after>`, a value being `b0`/`b1`, `i`, `l` or `f` and the hex of the
//! bits, `v` and the hex of each component joined by commas, or `s` for a string; a read that
//! fails ends the stream there as `<description> <n> error`. Polymorphic pointers and binary
//! blocks are left out.
//!
//! `entities` applies the entity packets and prints one line per effect, in the tick of the packet:
//! `<tick> create|update|delete|enter|leave <index> <serial> <class>`; an update adds the number of
//! paths it changed and the FNV-1a 64-bit hash (hex) of their lines `<path> <value>\n` in the order
//! of the update, the values read from the entity after the packet. A value is rendered as in
//! `decoders`, with `-` for none, `p1` for a pointer that is set, `s` and the quoted text for a
//! string and `x<length>:<hash>` for a binary block.
//!
//! `entityprops` prints, at the end of every 30th tick (synthetic ticks included), the entities
//! a consumer of the match reads: the game rules, the player resource, the team data of both sides,
//! every hero, and the items and abilities the heroes refer to: `<tick> entity <index> <serial>
//! <class> props=<n>`, then `+ <path> <dotted name> <value>` for each value that is new or
//! different from what was printed of that entity (same index and serial) at the last sample
//! and `- <path>` for each that is gone. The first sample of an entity is its whole state.
//!
//! Ticks count the way a streaming reader numbers them, see [`TickClock`].

mod entities;

use std::collections::BTreeMap;
use std::fmt::{Display, Write as _};
use std::io::Write as _;

use dotadem::bits::BitReader;
use dotadem::combat_log::{self, CombatLogBuffer, CombatLogEntry, CombatLogNames};
use dotadem::game_events::GameEventValue;
use dotadem::message::net;
use dotadem::serializers::{Field, FieldKind, SerializerId, Serializers};
use dotadem::string_tables::Table;
use dotadem::{
    Classes, Decoder, Demo, DemoMessage, FieldOp, GameEvents, Limits, Message, MessageError,
    PacketMessages, StringTables, TickClock, Value,
};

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
    let limits = demo.limits();
    let mut clock = TickClock::with_limits(limits);
    for frame in demo.frames() {
        let frame = frame?;
        let tick = clock.frame(frame.kind, frame.tick)?.tick;
        let mut line = Line::new(
            tick,
            &format!("D{}", frame.kind.code()),
            frame.payload.len(),
        );
        describe_demo(&mut line, &frame.decode()?)?;
        writeln!(out, "{}", line.0)?;
        if !matches!(
            frame.kind,
            dotadem::FrameKind::Packet | dotadem::FrameKind::SignonPacket
        ) {
            continue;
        }
        for message in PacketMessages::new(&frame.payload, limits) {
            let message = message?;
            let mut line = Line::new(tick, &format!("E{}", message.kind), message.payload.len());
            describe_net(&mut line, &message.decode()?)?;
            writeln!(out, "{}", line.0)?;
        }
    }
    Ok(())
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
    let limits = demo.limits();
    let mut clock = TickClock::with_limits(limits);
    let mut tables = StringTables::new(limits);
    // The lines of one message are written after it is applied: the closure cannot return an error.
    let mut lines = Vec::new();
    for frame in demo.frames() {
        let frame = frame?;
        let tick = clock.frame(frame.kind, frame.tick)?.tick.to_string();
        let frame_message = frame.decode()?;
        tables.apply_frame(&frame_message, |table, index| {
            entry_line(&tick, table, index, &mut lines)
        })?;
        out.write_all(&std::mem::take(&mut lines))?;
        let DemoMessage::Packet(packet) = frame_message else {
            continue;
        };
        for message in packet.messages_with_limits(limits) {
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

/// Deepest nesting of serializers the dump follows.
const MAX_DUMP_DEPTH: usize = 64;

struct SerializerDump<'a> {
    serializers: &'a Serializers,
    out: &'a mut Vec<u8>,
}

impl SerializerDump<'_> {
    fn children(
        &mut self,
        id: SerializerId,
        path: &str,
        name: &str,
        depth: usize,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let serializers = self.serializers;
        for (index, field) in serializers.fields(id).enumerate() {
            let path = if path.is_empty() {
                index.to_string()
            } else {
                format!("{path}/{index}")
            };
            let name = if name.is_empty() {
                field.name().to_owned()
            } else {
                format!("{name}.{}", field.name())
            };
            self.field(field, &path, &name, depth)?;
        }
        Ok(())
    }

    fn field(
        &mut self,
        field: &Field,
        path: &str,
        name: &str,
        depth: usize,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if depth > MAX_DUMP_DEPTH {
            return Err(format!("serializers nest deeper than {MAX_DUMP_DEPTH} levels").into());
        }
        if let Some(decoder) = field.decoder() {
            write!(
                self.out,
                "{path} {} {} {decoder}",
                quote(name.as_bytes()),
                quote(field.field_type().to_string().as_bytes())
            )?;
            if let FieldKind::PolymorphicPointer(types) = field.kind() {
                for (index, &id) in types.iter().enumerate() {
                    let serializer = self.serializers.serializer(id);
                    let separator = if index == 0 { ':' } else { ',' };
                    write!(
                        self.out,
                        "{separator}{}/{}",
                        serializer.name(),
                        serializer.version()
                    )?;
                }
            }
            writeln!(self.out)?;
        }
        match field.kind() {
            FieldKind::Value(_) => {}
            FieldKind::Struct(id) | FieldKind::Pointer(id) => {
                self.children(*id, path, name, depth + 1)?;
            }
            FieldKind::PolymorphicPointer(types) => {
                for (alternative, &id) in types.iter().enumerate() {
                    self.children(id, &format!("{path}@{alternative}"), name, depth + 1)?;
                }
            }
            FieldKind::Array { length, element } => {
                for index in 0..*length {
                    self.field(
                        element,
                        &format!("{path}/{index}"),
                        &format!("{name}.{index:04}"),
                        depth + 1,
                    )?;
                }
            }
            FieldKind::Vector { element } => {
                self.field(
                    element,
                    &format!("{path}/*"),
                    &format!("{name}.*"),
                    depth + 1,
                )?;
            }
            _ => return Err("a kind of field this dump does not know".into()),
        }
        Ok(())
    }
}

fn dump_classes(
    serializers: &Serializers,
    classes: &Classes,
    out: &mut impl std::io::Write,
) -> Result<(), Box<dyn std::error::Error>> {
    for op in FieldOp::ALL {
        let (code, length) = op.code();
        let bits: String = (0..length)
            .map(|bit| if code >> bit & 1 == 1 { '1' } else { '0' })
            .collect();
        writeln!(
            out,
            "fieldop {} {} {} {bits}",
            op as u8,
            op.name(),
            op.weight()
        )?;
    }
    writeln!(out, "class_bits {}", classes.id_bits())?;
    let mut lines = Vec::new();
    for class in classes.iter() {
        let serializer = serializers.serializer(class.serializer());
        writeln!(
            out,
            "class {} {} {}/{}",
            class.id(),
            quote(class.name().as_bytes()),
            serializer.name(),
            serializer.version()
        )?;
        SerializerDump {
            serializers,
            out: &mut lines,
        }
        .children(class.serializer(), "", "", 0)?;
        out.write_all(&std::mem::take(&mut lines))?;
    }
    Ok(())
}

/// The serializers and classes once the send tables and the class info are read.
fn layout(demo: &Demo<'_>) -> Result<(Serializers, Classes), Box<dyn std::error::Error>> {
    let limits = demo.limits();
    let mut max_classes = None;
    let mut serializers = None;
    for frame in demo.frames() {
        let frame = frame?;
        match frame.decode()? {
            DemoMessage::SendTables(tables) => {
                serializers = Some(Serializers::from_bytes_with_limits(
                    tables.serializer()?,
                    &limits,
                )?);
            }
            DemoMessage::ClassInfo(info) => {
                let serializers =
                    serializers.ok_or("the class info comes before the send tables")?;
                let max_classes =
                    max_classes.ok_or("the class info comes before the server info")?;
                let classes = Classes::with_limits(&serializers, &info, max_classes, &limits)?;
                return Ok((serializers, classes));
            }
            DemoMessage::Packet(packet) => {
                for message in packet.messages() {
                    if let Message::ServerInfo(info) = message?.decode()? {
                        max_classes = info.max_classes;
                    }
                }
            }
            _ => {}
        }
    }
    Err("the file has no class info".into())
}

fn serializer_stage(
    demo: &Demo<'_>,
    out: &mut impl std::io::Write,
) -> Result<(), Box<dyn std::error::Error>> {
    let (serializers, classes) = layout(demo)?;
    dump_classes(&serializers, &classes, out)
}

/// Every decoder below a field, by description.
fn collect_decoders(
    serializers: &Serializers,
    field: &Field,
    found: &mut BTreeMap<String, Decoder>,
    depth: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    if depth > MAX_DUMP_DEPTH {
        return Err(format!("serializers nest deeper than {MAX_DUMP_DEPTH} levels").into());
    }
    if let Some(decoder) = field.decoder() {
        found.insert(decoder.to_string(), decoder);
    }
    let serializer_ids: &[SerializerId] = match field.kind() {
        FieldKind::Value(_) => &[],
        FieldKind::Struct(id) | FieldKind::Pointer(id) => std::slice::from_ref(id),
        FieldKind::PolymorphicPointer(ids) => ids,
        FieldKind::Array { element, .. } | FieldKind::Vector { element } => {
            return collect_decoders(serializers, element, found, depth + 1);
        }
        _ => return Err("a kind of field this dump does not know".into()),
    };
    for &id in serializer_ids {
        for child in serializers.fields(id) {
            collect_decoders(serializers, child, found, depth + 1)?;
        }
    }
    Ok(())
}

fn hex_bits(value: f32) -> String {
    format!("{:08x}", value.to_bits())
}

fn canonical(value: &Value) -> String {
    let components = |values: &[f32]| {
        let hex: Vec<String> = values.iter().map(|&value| hex_bits(value)).collect();
        format!("v{}", hex.join(","))
    };
    match value {
        Value::Bool(flag) => format!("b{}", u8::from(*flag)),
        Value::U32(number) => format!("i{number:08x}"),
        Value::I32(number) => format!("i{:08x}", *number as u32),
        Value::U64(number) => format!("l{number:016x}"),
        Value::I64(number) => format!("l{:016x}", *number as u64),
        Value::F32(number) => format!("f{}", hex_bits(*number)),
        Value::Vector2(values) => components(values),
        Value::Vector3(values) => components(values),
        Value::Vector4(values) => components(values),
        Value::Transform(values) => components(values.as_slice()),
        Value::String(_) => "s".to_owned(),
        _ => "-".to_owned(),
    }
}

const STREAM_BYTES: usize = 4096;
const MAX_VALUES: usize = 200;
const STOP_BITS: u64 = 27000;

fn decoder_stage(
    demo: &Demo<'_>,
    out: &mut impl std::io::Write,
) -> Result<(), Box<dyn std::error::Error>> {
    let (serializers, classes) = layout(demo)?;
    let mut found = BTreeMap::new();
    for class in classes.iter() {
        for field in serializers.fields(class.serializer()) {
            collect_decoders(&serializers, field, &mut found, 0)?;
        }
    }
    for (description, decoder) in &found {
        if matches!(decoder, Decoder::PolymorphicPointer { .. } | Decoder::Blob) {
            continue;
        }
        let mut state = fnv1a(description.as_bytes());
        let data: Vec<u8> = (0..STREAM_BYTES)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 40) as u8
            })
            .collect();
        let mut reader = BitReader::new(&data);
        for n in 0..MAX_VALUES {
            if reader.position() >= STOP_BITS {
                break;
            }
            match decoder.decode(&mut reader) {
                Ok(value) => {
                    writeln!(
                        out,
                        "{description} {n} {} {}",
                        canonical(&value),
                        reader.position()
                    )?;
                }
                Err(_) => {
                    writeln!(out, "{description} {n} error")?;
                    break;
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CombatLogFormat {
    Compact,
    Full,
    Jsonl,
}

fn quote_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32).unwrap(),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

trait CombatLogSink {
    fn opt<T: Display>(&mut self, key: &str, value: Option<T>);
    fn f32(&mut self, key: &str, value: Option<f32>);
    fn name(&mut self, key: &str, index: Option<u32>, names: &CombatLogNames<'_>);
    fn assists(&mut self, players: &[i32]);
}

struct KvLine(String);

impl KvLine {
    fn new(tick: i64, kind: &str) -> Self {
        let mut s = String::with_capacity(256);
        write!(s, "{tick} {kind}").unwrap();
        Self(s)
    }

    fn finish(self, out: &mut impl std::io::Write) -> std::io::Result<()> {
        writeln!(out, "{}", self.0)
    }
}

impl CombatLogSink for KvLine {
    fn opt<T: Display>(&mut self, key: &str, value: Option<T>) {
        if let Some(value) = value {
            write!(self.0, " {key}={value}").unwrap();
        }
    }

    fn f32(&mut self, key: &str, value: Option<f32>) {
        if let Some(value) = value {
            write!(self.0, " {key}={value:.3}").unwrap();
        }
    }

    fn name(&mut self, key: &str, index: Option<u32>, names: &CombatLogNames<'_>) {
        let Some(index) = index else {
            return;
        };
        if let Some(name) = names.get_index(index) {
            write!(self.0, " {key}={}", quote(name.as_bytes())).unwrap();
        } else {
            write!(self.0, " {key}=#{index}").unwrap();
        }
    }

    fn assists(&mut self, players: &[i32]) {
        if players.is_empty() {
            return;
        }
        self.0.push_str(" assist_players=[");
        for (i, player) in players.iter().enumerate() {
            if i > 0 {
                self.0.push(',');
            }
            write!(self.0, "{player}").unwrap();
        }
        self.0.push(']');
    }
}

struct JsonLine(String);

impl JsonLine {
    fn new(tick: i64, kind: &str) -> Self {
        let mut s = String::with_capacity(256);
        write!(s, "{{\"tick\":{tick},\"kind\":{}", quote_json(kind)).unwrap();
        Self(s)
    }

    fn finish(mut self, out: &mut impl std::io::Write) -> std::io::Result<()> {
        self.0.push('}');
        writeln!(out, "{}", self.0)
    }
}

impl CombatLogSink for JsonLine {
    fn opt<T: Display>(&mut self, key: &str, value: Option<T>) {
        if let Some(value) = value {
            write!(self.0, ",\"{key}\":{value}").unwrap();
        }
    }

    fn f32(&mut self, key: &str, value: Option<f32>) {
        if let Some(value) = value {
            if value.is_finite() {
                write!(self.0, ",\"{key}\":{value}").unwrap();
            } else {
                write!(self.0, ",\"{key}\":null").unwrap();
            }
        }
    }

    fn name(&mut self, key: &str, index: Option<u32>, names: &CombatLogNames<'_>) {
        let Some(index) = index else {
            return;
        };
        if let Some(name) = names.get_index(index) {
            write!(self.0, ",\"{key}\":{}", quote_json(name)).unwrap();
        } else {
            write!(self.0, ",\"{key}_index\":{index}").unwrap();
        }
    }

    fn assists(&mut self, players: &[i32]) {
        if players.is_empty() {
            return;
        }
        self.0.push_str(",\"assist_players\":[");
        for (i, player) in players.iter().enumerate() {
            if i > 0 {
                self.0.push(',');
            }
            write!(self.0, "{player}").unwrap();
        }
        self.0.push(']');
    }
}

fn write_combat_log_compact(
    out: &mut impl std::io::Write,
    tick: i64,
    kind: &str,
    entry: &CombatLogEntry<'_>,
    names: &CombatLogNames<'_>,
) -> std::io::Result<()> {
    let mut line = KvLine::new(tick, kind);
    line.f32("time", entry.timestamp);
    if let Some(attacker) = names.get(entry.attacker_name) {
        write!(line.0, " attacker={}", quote(attacker.as_bytes())).unwrap();
    }
    if let Some(target) = names.get(entry.target_name) {
        write!(line.0, " target={}", quote(target.as_bytes())).unwrap();
    }
    if let Some(inflictor) = names.get(entry.inflictor_name) {
        write!(line.0, " inflictor={}", quote(inflictor.as_bytes())).unwrap();
    }
    line.opt("value", entry.value);
    line.opt("health", entry.health);
    line.opt("stack_count", entry.stack_count);
    line.f32("modifier_duration", entry.modifier_duration);
    line.finish(out)
}

fn write_combat_log_fields(
    sink: &mut impl CombatLogSink,
    entry: &CombatLogEntry<'_>,
    names: &CombatLogNames<'_>,
    limits: &Limits,
) -> Result<(), Box<dyn std::error::Error>> {
    sink.f32("time", entry.timestamp);
    sink.f32("timestamp_raw", entry.timestamp_raw);
    sink.name("attacker", entry.attacker_name, names);
    sink.name("target", entry.target_name, names);
    sink.name("inflictor", entry.inflictor_name, names);
    sink.name("damage_source", entry.damage_source_name, names);
    sink.name("target_source", entry.target_source_name, names);
    sink.opt("value", entry.value);
    sink.opt("health", entry.health);
    sink.opt("damage_type", entry.damage_type);
    sink.opt("damage_category", entry.damage_category);
    sink.opt("ability_level", entry.ability_level);
    sink.opt("stack_count", entry.stack_count);
    sink.f32("modifier_duration", entry.modifier_duration);
    sink.f32("modifier_elapsed_duration", entry.modifier_elapsed_duration);
    sink.f32("modifier_purged_duration", entry.modifier_purged_duration);
    sink.opt("modifier_purged", entry.modifier_purged);
    sink.name(
        "modifier_purge_ability",
        entry.modifier_purge_ability,
        names,
    );
    sink.name("modifier_purge_npc", entry.modifier_purge_npc, names);
    sink.name("modifier_ability", entry.modifier_ability, names);
    sink.f32("stun_duration", entry.stun_duration);
    sink.f32("slow_duration", entry.slow_duration);
    sink.opt("attacker_has_scepter", entry.attacker_has_scepter);
    sink.opt("is_attacker_hero", entry.is_attacker_hero);
    sink.opt("is_target_hero", entry.is_target_hero);
    sink.opt("is_attacker_illusion", entry.is_attacker_illusion);
    sink.opt("is_target_illusion", entry.is_target_illusion);
    sink.opt("is_target_building", entry.is_target_building);
    sink.opt("target_is_self", entry.target_is_self);
    sink.opt("is_visible_radiant", entry.is_visible_radiant);
    sink.opt("is_visible_dire", entry.is_visible_dire);
    sink.opt("is_ability_toggle_on", entry.is_ability_toggle_on);
    sink.opt("is_ability_toggle_off", entry.is_ability_toggle_off);
    sink.opt("is_ultimate_ability", entry.is_ultimate_ability);
    sink.opt("attacker_team", entry.attacker_team);
    sink.opt("target_team", entry.target_team);
    sink.opt("attacker_hero_level", entry.attacker_hero_level);
    sink.opt("target_hero_level", entry.target_hero_level);
    sink.f32("location_x", entry.location_x);
    sink.f32("location_y", entry.location_y);
    sink.opt("event_location", entry.event_location);
    sink.opt("gold_reason", entry.gold_reason);
    sink.opt("xp_reason", entry.xp_reason);
    sink.opt("last_hits", entry.last_hits);
    sink.opt("obs_wards_placed", entry.obs_wards_placed);
    sink.opt("xpm", entry.xpm);
    sink.opt("gpm", entry.gpm);
    sink.opt("networth", entry.networth);
    sink.opt("building_type", entry.building_type);
    sink.opt("neutral_camp_type", entry.neutral_camp_type);
    sink.opt("neutral_camp_team", entry.neutral_camp_team);
    sink.opt("rune_type", entry.rune_type);
    sink.opt("is_heal_save", entry.is_heal_save);
    sink.opt("heal_from_lifesteal", entry.heal_from_lifesteal);
    sink.opt("heal_from_regen", entry.heal_from_regen);
    sink.f32("regenerated_health", entry.regenerated_health);
    sink.opt("hidden_modifier", entry.hidden_modifier);
    sink.opt("modifier_hidden", entry.modifier_hidden);
    sink.opt("invisibility_modifier", entry.invisibility_modifier);
    sink.opt("silence_modifier", entry.silence_modifier);
    sink.opt("root_modifier", entry.root_modifier);
    sink.opt("aura_modifier", entry.aura_modifier);
    sink.opt("armor_debuff_modifier", entry.armor_debuff_modifier);
    sink.opt(
        "no_physical_damage_modifier",
        entry.no_physical_damage_modifier,
    );
    sink.opt(
        "motion_controller_modifier",
        entry.motion_controller_modifier,
    );
    sink.opt("spell_evaded", entry.spell_evaded);
    sink.opt("spell_generated_attack", entry.spell_generated_attack);
    sink.opt("long_range_kill", entry.long_range_kill);
    sink.opt("total_unit_death_count", entry.total_unit_death_count);
    sink.opt(
        "inflictor_is_stolen_ability",
        entry.inflictor_is_stolen_ability,
    );
    sink.opt("kill_eater_event", entry.kill_eater_event);
    sink.opt("unit_status_label", entry.unit_status_label);
    sink.opt("at_night_time", entry.at_night_time);
    sink.opt("will_reincarnate", entry.will_reincarnate);
    sink.opt("uses_charges", entry.uses_charges);
    sink.opt("tracked_stat_id", entry.tracked_stat_id);
    sink.opt("assist_player0", entry.assist_player0);
    sink.opt("assist_player1", entry.assist_player1);
    sink.opt("assist_player2", entry.assist_player2);
    sink.opt("assist_player3", entry.assist_player3);
    sink.assists(&combat_log::assist_players(entry, limits)?);
    Ok(())
}

fn combat_log_stage(
    demo: &Demo<'_>,
    out: &mut impl std::io::Write,
    format: CombatLogFormat,
) -> Result<(), Box<dyn std::error::Error>> {
    let limits = demo.limits();
    let mut clock = TickClock::with_limits(limits);
    let mut tables = StringTables::new(limits);
    let mut pending = CombatLogBuffer::new(limits);

    for frame in demo.frames() {
        let frame = frame?;
        let tick = clock.frame(frame.kind, frame.tick)?.tick;
        let frame_message = frame.decode()?;
        tables.apply_frame(&frame_message, |_, _| {})?;
        let DemoMessage::Packet(packet) = frame_message else {
            continue;
        };
        pending.clear();
        for message in packet.messages_with_limits(limits) {
            let message = message?;
            if pending.push_message(&message)? {
                continue;
            }
            let decoded = message.decode()?;
            tables.apply_message(&decoded, |_, _| {})?;
        }
        if pending.is_empty() {
            continue;
        }
        // Resolve after all SVC_CreateStringTable / SVC_UpdateStringTable messages in the packet
        // have been applied so first-occurrence CombatLogNames entries are present.
        let names = CombatLogNames::new(&tables);
        for entry in pending.entries() {
            let entry = entry?;
            let kind = entry
                .kind
                .map_or_else(|| "NONE".to_owned(), |k| k.to_string());
            match format {
                CombatLogFormat::Compact => {
                    write_combat_log_compact(out, tick, &kind, &entry, &names)?
                }
                CombatLogFormat::Full => {
                    let mut line = KvLine::new(tick, &kind);
                    write_combat_log_fields(&mut line, &entry, &names, &limits)?;
                    line.finish(out)?;
                }
                CombatLogFormat::Jsonl => {
                    let mut line = JsonLine::new(tick, &kind);
                    write_combat_log_fields(&mut line, &entry, &names, &limits)?;
                    line.finish(out)?;
                }
            }
        }
    }
    Ok(())
}

fn game_events_stage(
    demo: &Demo<'_>,
    out: &mut impl std::io::Write,
) -> Result<(), Box<dyn std::error::Error>> {
    let limits = demo.limits();
    let mut clock = TickClock::with_limits(limits);
    let mut events = GameEvents::new(limits);

    for frame in demo.frames() {
        let frame = frame?;
        let tick = clock.frame(frame.kind, frame.tick)?.tick;
        let DemoMessage::Packet(packet) = frame.decode()? else {
            continue;
        };
        for message in packet.messages_with_limits(limits) {
            let message = message?;
            let decoded = message.decode()?;
            if events.apply_message(&decoded)? {
                continue;
            }
            let Message::GameEvent(raw) = decoded else {
                continue;
            };
            let event = events.decode(&raw)?;
            write!(
                out,
                "{tick} {} id={}",
                quote(event.name().as_bytes()),
                event.event_id()
            )?;
            for (name, value) in event.iter() {
                write!(out, " {name}=")?;
                match value {
                    GameEventValue::String(s) => write!(out, "{}", quote(s.as_bytes()))?,
                    GameEventValue::Float(v) => write!(out, "0x{:08x}", v.to_bits())?,
                    GameEventValue::Long(v)
                    | GameEventValue::Short(v)
                    | GameEventValue::Byte(v) => write!(out, "{v}")?,
                    GameEventValue::Bool(v) => write!(out, "{v}")?,
                    GameEventValue::U64(v) => write!(out, "{v}")?,
                    _ => write!(out, "-")?,
                }
            }
            writeln!(out)?;
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const USAGE: &str = "usage: dump messages|stringtables|serializers|decoders|entities|entityprops|combatlog|gameevents [--full|--jsonl] <file.dem>";
    let mut args = std::env::args().skip(1);
    let Some(stage) = args.next() else {
        return Err(USAGE.into());
    };
    let mut format: Option<CombatLogFormat> = None;
    let mut path = None;
    for arg in args {
        match arg.as_str() {
            "--full" if stage == "combatlog" => {
                if matches!(format, Some(CombatLogFormat::Jsonl)) {
                    return Err("cannot combine --full and --jsonl".into());
                }
                format = Some(CombatLogFormat::Full);
            }
            "--jsonl" if stage == "combatlog" => {
                if matches!(format, Some(CombatLogFormat::Full)) {
                    return Err("cannot combine --full and --jsonl".into());
                }
                format = Some(CombatLogFormat::Jsonl);
            }
            flag if flag.starts_with("--") => return Err(USAGE.into()),
            _ if path.is_none() => path = Some(arg),
            _ => return Err(USAGE.into()),
        }
    }
    let format = format.unwrap_or(CombatLogFormat::Compact);
    let Some(path) = path else {
        return Err(USAGE.into());
    };
    let bytes = std::fs::read(&path)?;
    let demo = Demo::parse(&bytes)?;
    let mut out = std::io::BufWriter::with_capacity(1 << 20, std::io::stdout().lock());
    match stage.as_str() {
        "messages" => messages(&demo, &mut out)?,
        "stringtables" => string_tables(&demo, &mut out)?,
        "serializers" => serializer_stage(&demo, &mut out)?,
        "decoders" => decoder_stage(&demo, &mut out)?,
        "entities" => entities::run(&demo, &mut out, entities::Stage::Events)?,
        "entityprops" => entities::run(&demo, &mut out, entities::Stage::Properties)?,
        "combatlog" => combat_log_stage(&demo, &mut out, format)?,
        "gameevents" => game_events_stage(&demo, &mut out)?,
        _ => {
            return Err(format!(
                "unknown stage {stage:?}; known: messages, stringtables, serializers, decoders, entities, entityprops, combatlog, gameevents"
            )
            .into());
        }
    }
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotadem::combat_log::CombatLogKind;
    use dotadem::kinds::combat_log as cl;

    #[test]
    fn modifier_stack_event_prints_stack_count_and_duration_in_all_formats() {
        let mut entry = CombatLogEntry::decode(&[]).unwrap();
        entry.kind = Some(CombatLogKind(cl::MODIFIER_STACK_EVENT));
        entry.timestamp = Some(120.25);
        entry.value = Some(0);
        entry.stack_count = Some(7);
        entry.modifier_duration = Some(15.0);

        let tables = StringTables::default();
        let names = CombatLogNames::new(&tables);
        let kind = entry.kind.unwrap().to_string();
        assert_eq!(kind, "MODIFIER_STACK_EVENT");

        let mut compact = Vec::new();
        write_combat_log_compact(&mut compact, 3600, &kind, &entry, &names).unwrap();
        let compact = String::from_utf8(compact).unwrap();
        assert_eq!(
            compact,
            "3600 MODIFIER_STACK_EVENT time=120.250 value=0 stack_count=7 modifier_duration=15.000\n"
        );

        let mut full = Vec::new();
        let mut kv = KvLine::new(3600, &kind);
        write_combat_log_fields(&mut kv, &entry, &names, &Limits::DEFAULT).unwrap();
        kv.finish(&mut full).unwrap();
        let full = String::from_utf8(full).unwrap();
        assert!(full.contains("stack_count=7"), "{full}");
        assert!(full.contains("modifier_duration=15.000"), "{full}");

        let mut jsonl = Vec::new();
        let mut jl = JsonLine::new(3600, &kind);
        write_combat_log_fields(&mut jl, &entry, &names, &Limits::DEFAULT).unwrap();
        jl.finish(&mut jsonl).unwrap();
        let jsonl = String::from_utf8(jsonl).unwrap();
        assert!(jsonl.contains("\"stack_count\":7"), "{jsonl}");
        assert!(jsonl.contains("\"modifier_duration\":15"), "{jsonl}");
    }
}
