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
use dotadem::combat_log::{self, CombatLogNames};
use dotadem::game_events::GameEventValue;
use dotadem::message::net;
use dotadem::serializers::{Field, FieldKind, SerializerId, Serializers};
use dotadem::string_tables::Table;
use dotadem::{
    Classes, Decoder, Demo, DemoMessage, FieldOp, GameEvents, Limits, Message, MessageError,
    StringTables, TickClock, Value, packet_messages,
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
    let mut clock = TickClock::new();
    for frame in demo.frames() {
        let frame = frame?;
        let tick = clock.frame(frame.kind, frame.tick).tick;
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
        for message in packet_messages(&frame.payload) {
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
    let mut clock = TickClock::new();
    let mut tables = StringTables::default();
    // The lines of one message are written after it is applied: the closure cannot return an error.
    let mut lines = Vec::new();
    for frame in demo.frames() {
        let frame = frame?;
        let tick = clock.frame(frame.kind, frame.tick).tick.to_string();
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
    let mut max_classes = None;
    let mut serializers = None;
    for frame in demo.frames() {
        let frame = frame?;
        match frame.decode()? {
            DemoMessage::SendTables(tables) => {
                serializers = Some(Serializers::from_bytes(tables.serializer()?)?);
            }
            DemoMessage::ClassInfo(info) => {
                let serializers =
                    serializers.ok_or("the class info comes before the send tables")?;
                let max_classes =
                    max_classes.ok_or("the class info comes before the server info")?;
                let classes = Classes::new(&serializers, &info, max_classes)?;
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

fn combat_log_stage(
    demo: &Demo<'_>,
    out: &mut impl std::io::Write,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut clock = TickClock::new();
    let mut tables = StringTables::default();
    let limits = Limits::DEFAULT;

    for frame in demo.frames() {
        let frame = frame?;
        let tick = clock.frame(frame.kind, frame.tick).tick;
        let frame_message = frame.decode()?;
        tables.apply_frame(&frame_message, |_, _| {})?;
        let DemoMessage::Packet(packet) = frame_message else {
            continue;
        };
        for message in packet.messages() {
            let message = message?;
            if let Some(entries) = combat_log::decode_message(&message, &limits)? {
                let names = CombatLogNames::new(&tables);
                for entry in entries {
                    let entry = entry?;
                    let kind = entry
                        .kind
                        .map_or_else(|| "NONE".to_owned(), |k| k.to_string());
                    write!(out, "{tick} {kind}")?;
                    if let Some(timestamp) = entry.timestamp {
                        write!(out, " time={timestamp:.3}")?;
                    }
                    if let Some(attacker) = names.get(entry.attacker_name) {
                        write!(out, " attacker={}", quote(attacker.as_bytes()))?;
                    }
                    if let Some(target) = names.get(entry.target_name) {
                        write!(out, " target={}", quote(target.as_bytes()))?;
                    }
                    if let Some(inflictor) = names.get(entry.inflictor_name) {
                        write!(out, " inflictor={}", quote(inflictor.as_bytes()))?;
                    }
                    if let Some(value) = entry.value {
                        write!(out, " value={value}")?;
                    }
                    if let Some(health) = entry.health {
                        write!(out, " health={health}")?;
                    }
                    writeln!(out)?;
                }
                continue;
            }
            let decoded = message.decode()?;
            tables.apply_message(&decoded, |_, _| {})?;
        }
    }
    Ok(())
}

fn game_events_stage(
    demo: &Demo<'_>,
    out: &mut impl std::io::Write,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut clock = TickClock::new();
    let mut events = GameEvents::default();

    for frame in demo.frames() {
        let frame = frame?;
        let tick = clock.frame(frame.kind, frame.tick).tick;
        let DemoMessage::Packet(packet) = frame.decode()? else {
            continue;
        };
        for message in packet.messages() {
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
    let mut args = std::env::args().skip(1);
    let (Some(stage), Some(path), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: dump messages|stringtables|serializers|decoders|entities|entityprops|combatlog|gameevents <file.dem>".into());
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
        "combatlog" => combat_log_stage(&demo, &mut out)?,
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
