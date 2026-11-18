//! Entity packets on a fixed class table: no input panics, the events and the entities agree with
//! each other, and two readers fed the same bytes end in the same state. The first bytes choose the
//! flags of two packets and the baseline of the first class; the rest is the entity data of the
//! two packets, split in the middle.
#![no_main]

use dotadem::message::demo::ClassInfo;
use dotadem::message::net::{CreateStringTable, PacketEntities};
use dotadem::{Classes, Entities, EventKind, Limits, Message, Serializers, StringTables};
use libfuzzer_sys::fuzz_target;

fn varint(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let low = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(low);
            return out;
        }
        out.push(low | 0x80);
    }
}

fn field_bytes(number: u32, bytes: &[u8]) -> Vec<u8> {
    let mut out = varint(u64::from(number) << 3 | 2);
    out.extend(varint(bytes.len() as u64));
    out.extend_from_slice(bytes);
    out
}

fn field_varint(number: u32, value: u64) -> Vec<u8> {
    let mut out = varint(u64::from(number) << 3);
    out.extend(varint(value));
    out
}

/// A field description: its type and name, and the serializer a pointer or struct names.
fn field(
    symbols: &mut Vec<&'static str>,
    var_type: &'static str,
    name: &'static str,
    serializer: Option<&'static str>,
) -> Vec<u8> {
    let mut symbol = |text: &'static str| {
        let index = symbols
            .iter()
            .position(|&known| known == text)
            .unwrap_or_else(|| {
                symbols.push(text);
                symbols.len() - 1
            });
        index as u64
    };
    let mut parts = field_varint(1, symbol(var_type));
    parts.extend(field_varint(2, symbol(name)));
    if let Some(serializer) = serializer {
        parts.extend(field_varint(7, symbol(serializer)));
        parts.extend(field_varint(8, 0));
    }
    parts
}

fn serializer(symbols: &mut Vec<&'static str>, name: &'static str, fields: &[u64]) -> Vec<u8> {
    let index = symbols
        .iter()
        .position(|&known| known == name)
        .unwrap_or_else(|| {
            symbols.push(name);
            symbols.len() - 1
        });
    let mut parts = field_varint(1, index as u64);
    parts.extend(field_varint(2, 0));
    for &field in fields {
        parts.extend(field_varint(3, field));
    }
    parts
}

/// Two classes: `CThing` with plain values, a vector, a pointer, an array and a handle, and
/// `CStats` that the pointer leads to.
fn layout() -> (Serializers, Classes) {
    let mut symbols = Vec::new();
    let fields = [
        field(&mut symbols, "int32", "m_iKills", None),
        field(&mut symbols, "int32", "m_iDeaths", None),
        field(&mut symbols, "int32", "m_iHealth", None),
        field(&mut symbols, "float32", "m_flMana", None),
        field(&mut symbols, "CUtlString", "m_szName", None),
        field(&mut symbols, "CUtlVector< uint32 >", "m_vecValues", None),
        field(&mut symbols, "CStats*", "m_pStats", Some("CStats")),
        field(&mut symbols, "uint8[3]", "m_arr", None),
        field(&mut symbols, "CHandle< CThing >", "m_hOwner", None),
        field(&mut symbols, "Vector", "m_vecOrigin", None),
    ];
    let stats = serializer(&mut symbols, "CStats", &[0, 1]);
    let thing = serializer(&mut symbols, "CThing", &[2, 3, 4, 5, 6, 7, 8, 9]);
    let mut message = Vec::new();
    message.extend(field_bytes(1, &stats));
    message.extend(field_bytes(1, &thing));
    for symbol in &symbols {
        message.extend(field_bytes(2, symbol.as_bytes()));
    }
    for field in &fields {
        message.extend(field_bytes(3, field));
    }
    let serializers = Serializers::from_bytes(&message).expect("the layout is valid");
    let info = [
        field_bytes(1, &[field_varint(1, 0), field_bytes(2, b"CThing")].concat()),
        field_bytes(1, &[field_varint(1, 1), field_bytes(2, b"CStats")].concat()),
    ]
    .concat();
    let classes = Classes::new(&serializers, &ClassInfo::decode(&info).expect("valid"), 2)
        .expect("the classes are valid");
    (serializers, classes)
}

/// The table of baselines with one entry, for class 0.
fn tables(baseline: &[u8]) -> StringTables {
    let mut data = Vec::new();
    // Entry: next index, a new key "0", a value of `len` bytes (17 bits), lowest bit first.
    let mut bits: Vec<bool> = vec![true, true, false];
    for byte in [b'0', 0] {
        bits.extend((0..8).map(|bit| byte >> bit & 1 == 1));
    }
    bits.push(true);
    bits.extend((0..17).map(|bit| baseline.len() >> bit & 1 == 1));
    for &byte in baseline {
        bits.extend((0..8).map(|bit| byte >> bit & 1 == 1));
    }
    for chunk in bits.chunks(8) {
        data.push(
            chunk
                .iter()
                .enumerate()
                .fold(0u8, |byte, (bit, &set)| byte | u8::from(set) << bit),
        );
    }
    let message = [
        field_bytes(1, b"instancebaseline"),
        field_varint(2, 1),
        field_bytes(7, &data),
    ]
    .concat();
    let mut tables = StringTables::default();
    let create = CreateStringTable::decode(&message).expect("valid");
    tables
        .create(&create, |_, _| {})
        .expect("the table is valid");
    tables
}

fn packet(flags: u8, count: u8, data: &[u8], delta_from: u64) -> Vec<u8> {
    let mut message = field_varint(2, u64::from(count));
    if flags & 1 != 0 {
        message.extend(field_varint(3, 1));
        message.extend(field_varint(6, delta_from));
    }
    if flags & 2 != 0 {
        message.extend(field_varint(4, 1));
    }
    message.extend(field_varint(5, u64::from(flags >> 2 & 1)));
    if flags & 8 != 0 {
        message.extend(field_varint(16, 1));
    }
    message.extend(field_bytes(7, data));
    message
}

fn run(data: &[u8]) -> (Result<(), String>, Vec<(u32, u32, u32)>) {
    let (serializers, classes) = layout();
    let &[flags, counts, baseline_len, ..] = data else {
        return (Ok(()), Vec::new());
    };
    let rest = &data[3..];
    let (baseline, rest) = rest.split_at(usize::from(baseline_len).min(rest.len()));
    let tables = tables(baseline);
    let limits = Limits {
        max_entity_values: 1 << 16,
        ..Limits::DEFAULT
    };
    let mut entities = Entities::with_limits(serializers, classes, limits);
    let (first, second) = rest.split_at(rest.len() / 2);
    let mut result = Ok(());
    for (number, entity_data) in [first, second].into_iter().enumerate() {
        let count = if number == 0 {
            counts & 15
        } else {
            counts >> 4
        };
        let bytes = packet(flags >> (4 * number), count, entity_data, 0);
        let decoded = PacketEntities::decode(&bytes).expect("the packet is valid protobuf");
        // The second packet is read in a later tick so that its delta has a base.
        let tick = [(1, 2), (3, 4)][number];
        for step in tick.0..=tick.1 {
            let tick_message = field_varint(1, step);
            let tick = dotadem::message::net::Tick::decode(&tick_message).expect("valid");
            entities
                .apply_message(&Message::Tick(tick), &tables)
                .expect("a tick message is not an error");
        }
        if let Err(error) = entities.apply(&decoded, &tables) {
            result = Err(error.to_string());
            break;
        }
        let events = entities.events();
        for event in events {
            assert!((event.index as usize) < dotadem::entities::MAX_ENTITIES);
            if event.kind == EventKind::Updated {
                for path in entities.changed_paths(event) {
                    assert!((1..=dotadem::field_path::MAX_DEPTH).contains(&path.depth()));
                }
            }
        }
    }
    let state = entities
        .iter()
        .map(|entity| (entity.index(), entity.serial(), entity.len() as u32))
        .collect();
    (result, state)
}

fuzz_target!(|data: &[u8]| {
    let first = run(data);
    let second = run(data);
    assert_eq!(first, second);
    if let (Ok(()), state) = &first {
        assert!(state.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }
});
