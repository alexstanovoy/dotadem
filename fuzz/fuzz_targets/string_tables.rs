//! A string table created from fuzzed parameters and data, then updated with more data: no input
//! panics, every entry the callback reports exists, and the limits hold. The first bytes pick
//! the table's parameters, the rest is split into the create and the update data.
#![no_main]

use dotadem::message::net::{CreateStringTable, UpdateStringTable};
use dotadem::{Limits, StringTables};
use libfuzzer_sys::fuzz_target;

fn varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let low = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(low);
            return;
        }
        out.push(low | 0x80);
    }
}

fn field(number: u64, value: u64, out: &mut Vec<u8>) {
    varint(number << 3, out);
    varint(value, out);
}

fn bytes_field(number: u64, bytes: &[u8], out: &mut Vec<u8>) {
    varint(number << 3 | 2, out);
    varint(bytes.len() as u64, out);
    out.extend_from_slice(bytes);
}

fuzz_target!(|data: &[u8]| {
    let [parameters, fixed_bits, entries, changed, split, rest @ ..] = data else {
        return;
    };
    let (created, updated) = rest.split_at(usize::from(*split) % (rest.len() + 1));
    let mut create = Vec::new();
    bytes_field(1, b"fuzzed", &mut create);
    field(2, u64::from(*entries), &mut create);
    field(3, u64::from(parameters & 1), &mut create);
    field(5, u64::from(*fixed_bits), &mut create);
    field(6, u64::from(parameters >> 1 & 1), &mut create);
    field(9, u64::from(parameters >> 2 & 1), &mut create);
    field(10, u64::from(parameters >> 3 & 1), &mut create);
    bytes_field(7, created, &mut create);
    let mut update = Vec::new();
    field(1, 0, &mut update);
    field(2, u64::from(*changed), &mut update);
    bytes_field(3, updated, &mut update);

    let limits = Limits {
        max_string_table_entries: 4096,
        max_string_table_value_bytes: 1 << 16,
        max_string_tables_bytes: 8 << 20,
        ..Limits::DEFAULT
    };
    let mut tables = StringTables::new(limits);
    let check = |table: &dotadem::string_tables::Table, index: usize| {
        let entry = table.get(index).expect("a reported entry exists");
        assert_eq!(entry.index, index);
        assert!(table.index_of(entry.key).is_some_and(|first| first <= index));
    };
    let Ok(message) = CreateStringTable::decode(&create) else {
        return;
    };
    if tables.create(&message, check).is_err() {
        assert!(tables.is_empty(), "a table that failed to create is gone");
        return;
    }
    if let Ok(message) = UpdateStringTable::decode(&update) {
        let _ = tables.update(&message, check);
    }
    for table in tables.iter() {
        assert!(table.len() <= limits.max_string_table_entries);
        assert_eq!(table.entries().len(), table.len());
    }
});
