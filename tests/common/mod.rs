//! Shared synthetic wire encoders and assertion helpers for integration tests:
//! protobuf tags/fields, Snappy blocks, bit streams, field-path encodings,
//! flattened serializers, string tables, and entity packets.
#![allow(dead_code, unused_macros, unused_imports)]

use dotadem::message::demo::ClassInfo;
use dotadem::message::net::{CreateStringTable, PacketEntities, Tick};
use dotadem::serializers::{SerializerError, Serializers};
use dotadem::{
    Classes, Entities, EntityError, EventKind, FieldOp, FieldPath, Limits, Message, StringTables,
};

macro_rules! fields {
    ($record:expr, $($field:ident = $value:expr),+ $(,)?) => {{
        let record = &$record;
        $(assert_eq!(record.$field, Some($value), stringify!($field));)+
    }};
}
pub(crate) use fields;

macro_rules! unwrap_pat {
    ($expr:expr, $pat:pat => $out:expr) => {
        match $expr {
            $pat => $out,
            other => panic!("unexpected variant: {other:?}"),
        }
    };
}
pub(crate) use unwrap_pat;

// --- Protobuf wire primitives ---

/// A protobuf varint.
pub fn varint(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while value >= 0x80 {
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
    out
}

/// A varint protobuf field.
pub fn field_varint(number: u32, value: u64) -> Vec<u8> {
    let mut out = varint(u64::from(number) << 3);
    out.extend(varint(value));
    out
}

/// A signed 32-bit varint protobuf field (64-bit sign-extended on wire).
pub fn field_i32(number: u32, value: i32) -> Vec<u8> {
    field_varint(number, i64::from(value) as u64)
}

/// A length-delimited protobuf field.
pub fn field_bytes(number: u32, bytes: &[u8]) -> Vec<u8> {
    let mut out = varint(u64::from(number) << 3 | 2);
    out.extend(varint(bytes.len() as u64));
    out.extend_from_slice(bytes);
    out
}

/// A UTF-8 string protobuf field.
pub fn text(number: u32, value: &str) -> Vec<u8> {
    field_bytes(number, value.as_bytes())
}

/// A fixed32 protobuf field.
pub fn field_fixed32(number: u32, value: u32) -> Vec<u8> {
    let mut out = varint(u64::from(number) << 3 | 5);
    out.extend_from_slice(&value.to_le_bytes());
    out
}

/// A float protobuf field (wire type 5).
pub fn field_f32(number: u32, value: f32) -> Vec<u8> {
    field_fixed32(number, value.to_bits())
}

/// A fixed64 protobuf field (wire type 1).
pub fn field_fixed64(number: u32, value: u64) -> Vec<u8> {
    let mut out = varint(u64::from(number) << 3 | 1);
    out.extend_from_slice(&value.to_le_bytes());
    out
}

/// A sequence of varint protobuf fields.
pub fn varints(fields: &[(u32, u64)]) -> Vec<Vec<u8>> {
    fields
        .iter()
        .map(|&(tag, val)| field_varint(tag, val))
        .collect()
}

/// A message made of the given fields.
pub fn message(fields: &[Vec<u8>]) -> Vec<u8> {
    fields.concat()
}

// --- Snappy & demo container builders ---

/// A raw Snappy block under construction: the preamble, then elements.
pub struct Snappy(Vec<u8>);

impl Snappy {
    pub fn declaring(uncompressed_len: u64) -> Self {
        Self(varint(uncompressed_len))
    }

    pub fn literal(mut self, bytes: &[u8]) -> Self {
        let len = bytes.len() - 1;
        if len < 60 {
            self.0.push((len as u8) << 2);
            self.0.extend_from_slice(bytes);
            self
        } else {
            let extra = (usize::BITS - len.leading_zeros()).div_ceil(8) as usize;
            self.literal_with_length_bytes(bytes, extra)
        }
    }

    pub fn literal_with_length_bytes(mut self, bytes: &[u8], extra: usize) -> Self {
        let len = (bytes.len() - 1) as u32;
        self.0.push((59 + extra as u8) << 2);
        self.0.extend_from_slice(&len.to_le_bytes()[..extra]);
        self.0.extend_from_slice(bytes);
        self
    }

    pub fn copy1(mut self, len: u8, offset: u16) -> Self {
        assert!((4..=11).contains(&len) && offset < 2048);
        self.0
            .push(0b01 | ((len - 4) << 2) | (((offset >> 8) as u8) << 5));
        self.0.push(offset as u8);
        self
    }

    pub fn copy2(mut self, len: u8, offset: u16) -> Self {
        assert!((1..=64).contains(&len));
        self.0.push(0b10 | ((len - 1) << 2));
        self.0.extend_from_slice(&offset.to_le_bytes());
        self
    }

    pub fn copy4(mut self, len: u8, offset: u32) -> Self {
        assert!((1..=64).contains(&len));
        self.0.push(0b11 | ((len - 1) << 2));
        self.0.extend_from_slice(&offset.to_le_bytes());
        self
    }

    pub fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }

    pub fn build(self) -> Vec<u8> {
        self.0
    }
}

pub fn snappy_of(bytes: &[u8]) -> Vec<u8> {
    Snappy::declaring(bytes.len() as u64).literal(bytes).build()
}

pub const COMPRESSED: u32 = 64;
pub const NO_TICK: u32 = u32::MAX;
pub const STOP: u32 = 0;
pub const FILE_INFO: u32 = 2;
pub const PACKET: u32 = 7;
pub const SIGNON_PACKET: u32 = 8;
pub const FULL_PACKET: u32 = 13;

pub fn frame(command: u32, tick: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = varint(command.into());
    out.extend(varint(tick.into()));
    out.extend(varint(payload.len() as u64));
    out.extend_from_slice(payload);
    out
}

pub fn demo_with_offsets(first: u32, second: u32, frames: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"PBDEMS2\0".to_vec();
    out.extend_from_slice(&first.to_le_bytes());
    out.extend_from_slice(&second.to_le_bytes());
    for frame in frames {
        out.extend_from_slice(frame);
    }
    out
}

pub fn demo(frames: &[Vec<u8>]) -> Vec<u8> {
    demo_with_offsets(0, 0, frames)
}

// --- Bit stream writer ---

/// Writes bits the way the net message stream has them: lowest bit first.
#[derive(Default)]
pub struct BitWriter {
    bytes: Vec<u8>,
    bits: usize,
}

impl BitWriter {
    pub fn bits(&mut self, value: u32, count: u32) -> &mut Self {
        for bit in 0..count {
            if self.bits.is_multiple_of(8) {
                self.bytes.push(0);
            }
            if bit < 32 && (value >> bit) & 1 == 1 {
                *self.bytes.last_mut().unwrap() |= 1 << (self.bits % 8);
            }
            self.bits += 1;
        }
        self
    }

    pub fn ubitvar(&mut self, value: u32) -> &mut Self {
        if value < 16 {
            self.bits(value, 6)
        } else if value < 1 << 8 {
            self.bits((value & 15) | 0x10, 6).bits(value >> 4, 4)
        } else if value < 1 << 12 {
            self.bits((value & 15) | 0x20, 6).bits(value >> 4, 8)
        } else {
            assert!(value >> 4 < 1 << 28, "a ubitvar holds at most 32 bits");
            self.bits((value & 15) | 0x30, 6).bits(value >> 4, 28)
        }
    }

    pub fn varint64(&mut self, value: u64) -> &mut Self {
        self.bytes(&varint(value))
    }

    pub fn varint32(&mut self, value: u32) -> &mut Self {
        self.varint64(value.into())
    }

    pub fn signed_varint32(&mut self, value: i32) -> &mut Self {
        self.varint32(((value << 1) ^ (value >> 31)) as u32)
    }

    pub fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        for &byte in bytes {
            self.bits(byte.into(), 8);
        }
        self
    }

    pub fn path_count(&mut self, value: u32) -> &mut Self {
        let widths = [2, 4, 10, 17, 31];
        let class = widths
            .iter()
            .position(|&width| u64::from(value) < 1 << width)
            .expect("a count fits 31 bits");
        for _ in 0..class {
            self.bits(0, 1);
        }
        if class < 4 {
            self.bits(1, 1);
        }
        self.bits(value, widths[class])
    }

    pub fn field_op(&mut self, op: FieldOp) -> &mut Self {
        let (code, length) = op.code();
        for bit in 0..length {
            self.bits(((code >> bit) & 1) as u32, 1);
        }
        self
    }

    pub fn write_paths(&mut self, paths: &[&[u16]]) -> &mut Self {
        let mut previous: Vec<i64> = vec![-1];
        for path in paths {
            let path: Vec<i64> = path.iter().map(|&c| i64::from(c)).collect();
            let push = path.len() > previous.len();
            if push {
                self.field_op(FieldOp::PushNAndNonTopographical);
            } else {
                self.field_op(FieldOp::PopNAndNonTopographical)
                    .path_count((previous.len() - path.len()) as u32);
            }
            let shared = path.len().min(previous.len());
            for level in 0..shared {
                let delta = path[level] - previous[level];
                if delta == 0 {
                    self.bits(0, 1);
                } else {
                    let adj = delta - i64::from(push);
                    self.bits(1, 1).varint32(((adj << 1) ^ (adj >> 63)) as u32);
                }
            }
            if push {
                self.ubitvar((path.len() - previous.len()) as u32);
                for &component in &path[previous.len()..] {
                    self.path_count(component as u32);
                }
            }
            previous = path;
        }
        self.field_op(FieldOp::FieldPathEncodeFinish)
    }

    pub fn message(&mut self, kind: u32, payload: &[u8]) -> &mut Self {
        self.ubitvar(kind)
            .varint32(payload.len() as u32)
            .bytes(payload)
    }

    pub fn bit_len(&self) -> usize {
        self.bits
    }

    pub fn finish(&self) -> Vec<u8> {
        self.bytes.clone()
    }
}

pub fn net_stream(messages: &[(u32, &[u8])]) -> Vec<u8> {
    let mut writer = BitWriter::default();
    for (kind, payload) in messages {
        writer.message(*kind, payload);
    }
    writer.finish()
}

pub fn packet_payload(messages: &[(u32, &[u8])]) -> Vec<u8> {
    field_bytes(3, &net_stream(messages))
}

// --- FlattenedSerializer & ClassInfo builders ---

#[derive(Clone, Default)]
pub struct Spec {
    pub var_type: &'static str,
    pub name: &'static str,
    pub bit_count: Option<i32>,
    pub low: Option<f32>,
    pub high: Option<f32>,
    pub flags: Option<i32>,
    pub encoder: Option<&'static str>,
    pub var_serializer: Option<&'static str>,
    pub serializer: Option<(&'static str, i32)>,
    pub alternatives: Vec<(&'static str, i32)>,
}

impl Spec {
    pub fn bits(mut self, n: i32) -> Self {
        self.bit_count = Some(n);
        self
    }
    pub fn range(mut self, low: f32, high: f32) -> Self {
        self.low = Some(low);
        self.high = Some(high);
        self
    }
    pub fn flags(mut self, flags: i32) -> Self {
        self.flags = Some(flags);
        self
    }
    pub fn encoder(mut self, enc: &'static str) -> Self {
        self.encoder = Some(enc);
        self
    }
    pub fn var_ser(mut self, ser: &'static str) -> Self {
        self.var_serializer = Some(ser);
        self
    }
    pub fn alt(mut self, name: &'static str, version: i32) -> Self {
        self.alternatives.push((name, version));
        self
    }
}

pub fn value(var_type: &'static str, name: &'static str) -> Spec {
    Spec {
        var_type,
        name,
        ..Spec::default()
    }
}

pub fn naming(var_type: &'static str, name: &'static str, serializer: &'static str) -> Spec {
    Spec {
        serializer: Some((serializer, 0)),
        ..value(var_type, name)
    }
}

#[derive(Default)]
pub struct SerializerBuilder {
    pub symbols: Vec<&'static str>,
    pub fields: Vec<Vec<u8>>,
    pub serializers: Vec<Vec<u8>>,
}

impl SerializerBuilder {
    pub fn symbol(&mut self, text: &'static str) -> u64 {
        self.symbols
            .iter()
            .position(|&known| known == text)
            .unwrap_or_else(|| {
                self.symbols.push(text);
                self.symbols.len() - 1
            }) as u64
    }

    pub fn field(&mut self, spec: Spec) -> usize {
        let mut parts = vec![
            field_varint(1, self.symbol(spec.var_type)),
            field_varint(2, self.symbol(spec.name)),
        ];
        if let Some(bits) = spec.bit_count {
            parts.push(field_i32(3, bits));
        }
        if let Some(low) = spec.low {
            parts.push(field_f32(4, low));
        }
        if let Some(high) = spec.high {
            parts.push(field_f32(5, high));
        }
        if let Some(flags) = spec.flags {
            parts.push(field_i32(6, flags));
        }
        if let Some((name, version)) = spec.serializer {
            parts.push(field_varint(7, self.symbol(name)));
            parts.push(field_i32(8, version));
        }
        if let Some(encoder) = spec.encoder {
            parts.push(field_varint(10, self.symbol(encoder)));
        }
        if let Some(var_serializer) = spec.var_serializer {
            parts.push(field_varint(12, self.symbol(var_serializer)));
        }
        for (name, version) in spec.alternatives {
            let sub = message(&[field_varint(1, self.symbol(name)), field_i32(2, version)]);
            parts.push(field_bytes(11, &sub));
        }
        self.fields.push(message(&parts));
        self.fields.len() - 1
    }

    pub fn serializer(&mut self, name: &'static str, fields: Vec<Spec>) -> usize {
        let indices: Vec<usize> = fields.into_iter().map(|spec| self.field(spec)).collect();
        self.listing(name, 0, &indices)
    }

    pub fn listing(&mut self, name: &'static str, version: i32, indices: &[usize]) -> usize {
        let mut parts = vec![field_varint(1, self.symbol(name)), field_i32(2, version)];
        parts.extend(indices.iter().map(|&index| field_varint(3, index as u64)));
        self.serializers.push(message(&parts));
        self.serializers.len() - 1
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut parts = Vec::new();
        parts.extend(self.serializers.iter().map(|b| field_bytes(1, b)));
        parts.extend(self.symbols.iter().map(|s| text(2, s)));
        parts.extend(self.fields.iter().map(|b| field_bytes(3, b)));
        message(&parts)
    }

    pub fn build(&self) -> Serializers {
        Serializers::from_bytes(&self.bytes()).expect("the message is valid")
    }

    pub fn error(&self) -> SerializerError {
        Serializers::from_bytes(&self.bytes()).expect_err("the message is malformed")
    }
}

pub fn try_classes_for(
    serializers: &Serializers,
    entries: &[(i32, &str)],
    max_classes: i32,
) -> Result<Classes, SerializerError> {
    let fields: Vec<Vec<u8>> = entries
        .iter()
        .map(|&(id, name)| field_bytes(1, &message(&[field_i32(1, id), text(2, name)])))
        .collect();
    let info = message(&fields);
    Classes::new(serializers, &ClassInfo::decode(&info).unwrap(), max_classes)
}

pub fn classes_for(serializers: &Serializers, entries: &[(i32, &str)]) -> Classes {
    try_classes_for(serializers, entries, entries.len() as i32).unwrap()
}

// --- String-table wire helpers ---

#[derive(Clone, Copy)]
pub enum StIndex {
    Next,
    Skip(u32),
}

#[derive(Clone)]
pub enum StKey<'a> {
    None,
    Fresh(&'a str),
    Reuse {
        offset: u32,
        len: u32,
        suffix: &'a str,
    },
}

#[derive(Clone)]
pub struct StEntry<'a> {
    pub index: StIndex,
    pub key: StKey<'a>,
    pub value: Option<&'a [u8]>,
    pub compressed: bool,
}

pub fn st_entry<'a>(key: &'a str, value: &'a [u8]) -> StEntry<'a> {
    StEntry {
        index: StIndex::Next,
        key: StKey::Fresh(key),
        value: Some(value),
        compressed: false,
    }
}

#[derive(Clone, Copy, Default)]
pub struct StPacking {
    pub fixed_bits: Option<u32>,
    pub varint_bit_counts: bool,
    pub flags: i32,
}

pub fn encode_st_entries(entries: &[StEntry<'_>], packing: StPacking) -> Vec<u8> {
    let mut writer = BitWriter::default();
    for entry in entries {
        match entry.index {
            StIndex::Next => writer.bits(1, 1),
            StIndex::Skip(skip) => writer.bits(0, 1).varint32(skip),
        };
        match entry.key {
            StKey::None => writer.bits(0, 1),
            StKey::Fresh(key) => writer
                .bits(1, 1)
                .bits(0, 1)
                .bytes(key.as_bytes())
                .bits(0, 8),
            StKey::Reuse {
                offset,
                len,
                suffix,
            } => writer
                .bits(1, 1)
                .bits(1, 1)
                .bits(offset, 5)
                .bits(len, 5)
                .bytes(suffix.as_bytes())
                .bits(0, 8),
        };
        let Some(value) = entry.value else {
            writer.bits(0, 1);
            continue;
        };
        writer.bits(1, 1);
        if let Some(bits) = packing.fixed_bits {
            for bit in 0..bits {
                writer.bits(u32::from((value[(bit / 8) as usize] >> (bit % 8)) & 1), 1);
            }
            continue;
        }
        if packing.flags & 1 != 0 {
            writer.bits(u32::from(entry.compressed), 1);
        }
        if packing.varint_bit_counts {
            writer.ubitvar(value.len() as u32);
        } else {
            writer.bits(value.len() as u32, 17);
        }
        writer.bytes(value);
    }
    writer.finish()
}

pub fn create_st_msg(name: &str, count: u64, data: &[u8], packing: StPacking) -> Vec<u8> {
    let mut fields = vec![text(1, name), field_varint(2, count), field_bytes(7, data)];
    if let Some(bits) = packing.fixed_bits {
        fields.push(field_varint(3, 1));
        fields.push(field_varint(4, u64::from(bits.div_ceil(8))));
        fields.push(field_varint(5, u64::from(bits)));
    }
    if packing.flags != 0 {
        fields.push(field_varint(6, packing.flags as u64));
    }
    if packing.varint_bit_counts {
        fields.push(field_varint(10, 1));
    }
    message(&fields)
}

pub fn update_string_table_msg(id: u64, count: u64, data: &[u8]) -> Vec<u8> {
    message(&[
        field_varint(1, id),
        field_varint(2, count),
        field_bytes(3, data),
    ])
}

pub fn create_baseline_table(
    tables: &mut StringTables,
    entries: &[(u32, Vec<u8>)],
    varint_bit_counts: bool,
) {
    let keys: Vec<String> = entries.iter().map(|(id, _)| id.to_string()).collect();
    let st_entries: Vec<StEntry<'_>> = keys
        .iter()
        .zip(entries)
        .map(|(k, (_, v))| st_entry(k, v))
        .collect();
    let packing = StPacking {
        varint_bit_counts,
        ..StPacking::default()
    };
    let data = encode_st_entries(&st_entries, packing);
    let bytes = create_st_msg("instancebaseline", entries.len() as u64, &data, packing);
    tables
        .create(&CreateStringTable::decode(&bytes).unwrap(), |_, _| {})
        .unwrap();
}

pub fn snapshot_item_bytes(key: &[u8], data: Option<&[u8]>) -> Vec<u8> {
    let mut fields = vec![field_bytes(1, key)];
    if let Some(data) = data {
        fields.push(field_bytes(2, data));
    }
    field_bytes(2, &message(&fields))
}

pub fn snapshot_item(key: &str, data: Option<&[u8]>) -> Vec<u8> {
    snapshot_item_bytes(key.as_bytes(), data)
}

pub fn string_table_snapshot(tables: &[(&str, Vec<Vec<u8>>)]) -> Vec<u8> {
    let encoded: Vec<_> = tables
        .iter()
        .map(|(name, items)| {
            let mut parts = vec![text(1, name)];
            parts.extend(items.iter().cloned());
            field_bytes(1, &message(&parts))
        })
        .collect();
    message(&encoded)
}

// --- Entity update & packet harness ---

#[derive(Clone, Copy)]
pub enum Val<'a> {
    Signed(i32),
    Unsigned(u32),
    Float(f32),
    Text(&'a str),
    Flag(bool),
    Alt(Option<u32>),
    Blob(&'a [u8]),
}

pub fn write_value(writer: &mut BitWriter, value: Val<'_>) {
    match value {
        Val::Signed(n) => writer.signed_varint32(n),
        Val::Unsigned(n) => writer.varint32(n),
        Val::Float(n) => writer.bits(n.to_bits(), 32),
        Val::Text(t) => writer.bytes(t.as_bytes()).bits(0, 8),
        Val::Flag(set) => writer.bits(u32::from(set), 1),
        Val::Alt(None) => writer.bits(0, 1),
        Val::Alt(Some(alt)) => writer.bits(1, 1).ubitvar(alt),
        Val::Blob(b) => writer.varint32(b.len() as u32).bytes(b),
    };
}

pub fn write_update(writer: &mut BitWriter, entries: &[(&[u16], Val<'_>)]) {
    let paths: Vec<&[u16]> = entries.iter().map(|&(path, _)| path).collect();
    writer.write_paths(&paths);
    for &(_, value) in entries {
        write_value(writer, value);
    }
}

pub fn update_bytes(entries: &[(&[u16], Val<'_>)]) -> Vec<u8> {
    let mut writer = BitWriter::default();
    write_update(&mut writer, entries);
    writer.finish()
}

#[derive(Clone, Copy)]
pub enum EntityEntry<'a> {
    Create {
        class: u32,
        serial: u32,
        values: &'a [(&'a [u16], Val<'a>)],
    },
    Update {
        visibility: u32,
        values: &'a [(&'a [u16], Val<'a>)],
    },
    Leave,
    Delete,
}

impl<'a> EntityEntry<'a> {
    pub fn create(class: u32, serial: u32, values: &'a [(&'a [u16], Val<'a>)]) -> Self {
        Self::Create {
            class,
            serial,
            values,
        }
    }
    pub fn update(values: &'a [(&'a [u16], Val<'a>)]) -> Self {
        Self::Update {
            visibility: 0b10,
            values,
        }
    }
    pub fn update_vis(visibility: u32, values: &'a [(&'a [u16], Val<'a>)]) -> Self {
        Self::Update { visibility, values }
    }
}

pub fn encode_entity_data(
    entries: &[(u32, EntityEntry<'_>)],
    deletions: &[u32],
    id_bits: u32,
    spawn_group: u32,
    pvs_bits: bool,
) -> Vec<u8> {
    let mut writer = BitWriter::default();
    let mut previous: i64 = -1;
    for &(index, entry) in entries {
        writer.ubitvar((i64::from(index) - previous - 1) as u32);
        previous = i64::from(index);
        match entry {
            EntityEntry::Create {
                class,
                serial,
                values,
            } => {
                writer
                    .bits(2, 2)
                    .bits(class, id_bits)
                    .bits(serial, 17)
                    .varint32(spawn_group);
                write_update(&mut writer, values);
            }
            EntityEntry::Update { visibility, values } => {
                writer.bits(0, 2);
                if pvs_bits {
                    writer.bits(visibility, 2);
                }
                if !pvs_bits || visibility & 1 == 0 {
                    write_update(&mut writer, values);
                }
            }
            EntityEntry::Leave => {
                writer.bits(1, 2);
            }
            EntityEntry::Delete => {
                writer.bits(3, 2);
            }
        }
    }
    if !deletions.is_empty() {
        writer.ubitvar(deletions.len() as u32);
        let mut previous: i64 = -1;
        for &index in deletions {
            writer.ubitvar((i64::from(index) - previous) as u32);
            previous = i64::from(index);
        }
    }
    writer.finish()
}

pub fn fp(components: &[u16]) -> FieldPath {
    FieldPath::new(components).unwrap()
}

#[derive(Clone, Default)]
pub struct PacketBuilder {
    pub delta_from: Option<i32>,
    pub update_baseline: bool,
    pub baseline: i32,
    pub pvs_bits: bool,
    pub updated_entries: Option<i32>,
    pub server_tick: Option<u32>,
    pub alternate_baselines: Vec<(i32, i32)>,
    pub id_bits: u32,
    pub spawn_group: u32,
}

impl PacketBuilder {
    pub fn new(id_bits: u32, spawn_group: u32) -> Self {
        Self {
            id_bits,
            spawn_group,
            ..Self::default()
        }
    }

    pub fn delta(id_bits: u32, spawn_group: u32, from: i32) -> Self {
        Self {
            delta_from: Some(from),
            ..Self::new(id_bits, spawn_group)
        }
    }

    pub fn bytes(&self, entries: &[(u32, EntityEntry<'_>)], deletions: &[u32]) -> Vec<u8> {
        let data = encode_entity_data(
            entries,
            deletions,
            self.id_bits,
            self.spawn_group,
            self.pvs_bits,
        );
        self.bytes_of(entries.len() as i32, data)
    }

    pub fn bytes_of(&self, updated: i32, data: Vec<u8>) -> Vec<u8> {
        let mut fields = vec![
            field_i32(2, self.updated_entries.unwrap_or(updated)),
            field_varint(3, u64::from(self.delta_from.is_some())),
            field_varint(4, u64::from(self.update_baseline)),
            field_i32(5, self.baseline),
        ];
        if let Some(from) = self.delta_from {
            fields.push(field_i32(6, from));
        }
        fields.push(field_bytes(7, &data));
        if let Some(tick) = self.server_tick {
            fields.push(field_varint(12, u64::from(tick)));
        }
        if self.pvs_bits {
            fields.push(field_varint(16, 1));
        }
        for &(entity, baseline) in &self.alternate_baselines {
            let sub = message(&[field_i32(1, entity), field_i32(2, baseline)]);
            fields.push(field_bytes(15, &sub));
        }
        message(&fields)
    }
}

pub struct EntityWorld {
    pub tables: StringTables,
    pub entities: Entities,
    pub id_bits: u32,
    pub spawn_group: u32,
}

impl EntityWorld {
    pub fn new(
        serializers: Serializers,
        classes: Classes,
        limits: Limits,
        spawn_group: u32,
    ) -> Self {
        let id_bits = classes.id_bits();
        Self {
            tables: StringTables::new(limits),
            entities: Entities::with_limits(serializers, classes, limits),
            id_bits,
            spawn_group,
        }
    }

    pub fn packet(&self) -> PacketBuilder {
        PacketBuilder::new(self.id_bits, self.spawn_group)
    }

    pub fn delta_packet(&self, from: i32) -> PacketBuilder {
        PacketBuilder::delta(self.id_bits, self.spawn_group, from)
    }

    pub fn set_tick(&mut self, tick: u32) {
        let bytes = field_varint(1, u64::from(tick));
        let msg = Message::Tick(Tick::decode(&bytes).unwrap());
        assert!(self.entities.apply_message(&msg, &self.tables).unwrap());
    }

    pub fn apply(&mut self, packet: &[u8]) -> Result<(), String> {
        let msg = Message::PacketEntities(PacketEntities::decode(packet).unwrap());
        self.entities
            .apply_message(&msg, &self.tables)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    pub fn apply_snapshot(&mut self, packet: &[u8]) -> Result<(), EntityError> {
        self.entities
            .apply_snapshot(&PacketEntities::decode(packet).unwrap(), &self.tables)
    }

    pub fn apply_entries(
        &mut self,
        delta_from: Option<i32>,
        entries: &[(u32, EntityEntry<'_>)],
    ) -> Result<(), String> {
        let mut pkt = self.packet();
        pkt.delta_from = delta_from;
        self.apply(&pkt.bytes(entries, &[]))
    }

    pub fn events(&self) -> Vec<(EventKind, u32, u32)> {
        self.entities
            .events()
            .iter()
            .map(|event| (event.kind, event.index, event.serial))
            .collect()
    }

    pub fn changed(&self) -> Vec<Vec<FieldPath>> {
        self.entities
            .events()
            .iter()
            .filter(|event| event.kind == EventKind::Updated)
            .map(|event| self.entities.changed_paths(event).to_vec())
            .collect()
    }
}
