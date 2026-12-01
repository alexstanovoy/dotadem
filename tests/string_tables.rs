//! The string table state machine on synthetic messages: how entries are packed, what the
//! messages do to the tables and the exact errors of malformed ones.

mod common;

use common::*;
use dotadem::message::demo::StringTablesSnapshot;
use dotadem::message::net::{CreateStringTable, UpdateStringTable};
use dotadem::string_tables::Table;
use dotadem::{Limits, StringTables};

// --- builders ---

/// How an entry's index is written.
#[derive(Clone, Copy)]
enum Index {
    /// One past the last entry: a single set bit.
    Next,
    /// A cleared bit and a varint; the index moves on by it plus 2.
    Skip(u32),
}

#[derive(Clone)]
enum Key {
    None,
    Fresh(&'static str),
    /// The first `len` bytes of the key in history slot `offset`, then `suffix`.
    Reuse {
        offset: u32,
        len: u32,
        suffix: &'static str,
    },
}

#[derive(Clone)]
struct Entry {
    index: Index,
    key: Key,
    /// The bytes of the value, `None` for no value.
    value: Option<Vec<u8>>,
    /// The compression flag written before the size, when the table has the flag.
    compressed: bool,
}

fn entry(key: &'static str, value: &[u8]) -> Entry {
    Entry {
        index: Index::Next,
        key: Key::Fresh(key),
        value: Some(value.to_vec()),
        compressed: false,
    }
}

/// How the table packs values.
#[derive(Clone, Copy, Default)]
struct Packing {
    fixed_bits: Option<u32>,
    varint_bit_counts: bool,
    flags: i32,
}

fn encode(entries: &[Entry], packing: Packing) -> Vec<u8> {
    let mut writer = BitWriter::default();
    for entry in entries {
        match entry.index {
            Index::Next => writer.bits(1, 1),
            Index::Skip(skip) => writer.bits(0, 1).varint32(skip),
        };
        match &entry.key {
            Key::None => writer.bits(0, 1),
            Key::Fresh(key) => writer
                .bits(1, 1)
                .bits(0, 1)
                .bytes(key.as_bytes())
                .bits(0, 8),
            Key::Reuse {
                offset,
                len,
                suffix,
            } => writer
                .bits(1, 1)
                .bits(1, 1)
                .bits(*offset, 5)
                .bits(*len, 5)
                .bytes(suffix.as_bytes())
                .bits(0, 8),
        };
        let Some(value) = &entry.value else {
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

fn create_message(name: &str, count: u64, data: &[u8], packing: Packing) -> Vec<u8> {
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

fn update_message(id: u64, count: u64, data: &[u8]) -> Vec<u8> {
    update_string_table_msg(id, count, data)
}

fn create(
    tables: &mut StringTables,
    name: &str,
    entries: &[Entry],
    packing: Packing,
) -> Result<(), String> {
    let data = encode(entries, packing);
    let bytes = create_message(name, entries.len() as u64, &data, packing);
    let message = CreateStringTable::decode(&bytes).unwrap();
    tables
        .create(&message, |_, _| {})
        .map_err(|error| error.to_string())
}

fn update(
    tables: &mut StringTables,
    id: u64,
    entries: &[Entry],
    packing: Packing,
) -> Result<(), String> {
    let data = encode(entries, packing);
    let bytes = update_message(id, entries.len() as u64, &data);
    let message = UpdateStringTable::decode(&bytes).unwrap();
    tables
        .update(&message, |_, _| {})
        .map_err(|error| error.to_string())
}

fn keys(table: &Table) -> Vec<String> {
    table
        .entries()
        .map(|entry| String::from_utf8(entry.key.to_vec()).unwrap())
        .collect()
}

fn values(table: &Table) -> Vec<Option<Vec<u8>>> {
    table
        .entries()
        .map(|entry| entry.value.map(<[u8]>::to_vec))
        .collect()
}

fn with_entries() -> StringTables {
    let mut tables = StringTables::default();
    create(
        &mut tables,
        "t",
        &[entry("a", b"1"), entry("b", b"2"), entry("c", b"3")],
        Packing::default(),
    )
    .unwrap();
    tables
}

// --- creating and indexes ---

#[test]
fn a_created_table_has_its_entries_in_order_and_the_next_id() {
    let mut tables = StringTables::default();
    create(
        &mut tables,
        "first",
        &[entry("a", b"xy")],
        Packing::default(),
    )
    .unwrap();
    create(
        &mut tables,
        "second",
        &[entry("k", b""), entry("l", b"z")],
        Packing::default(),
    )
    .unwrap();
    assert_eq!(tables.len(), 2);
    assert_eq!(tables.get(1).unwrap().name(), "second");
    assert_eq!(keys(tables.by_name("second").unwrap()), ["k", "l"]);
    assert_eq!(values(tables.get(0).unwrap()), [Some(b"xy".to_vec())]);
    assert_eq!(
        values(tables.get(1).unwrap()),
        [Some(vec![]), Some(b"z".to_vec())]
    );
}

#[test]
fn the_callback_sees_every_stored_entry_in_message_order() {
    let mut tables = StringTables::default();
    let data = encode(&[entry("a", b"1"), entry("b", b"2")], Packing::default());
    let bytes = create_message("t", 2, &data, Packing::default());
    let mut seen = Vec::new();
    tables
        .create(
            &CreateStringTable::decode(&bytes).unwrap(),
            |table, index| {
                seen.push((
                    table.name().to_owned(),
                    index,
                    table.get(index).unwrap().key.to_vec(),
                ));
            },
        )
        .unwrap();
    assert_eq!(
        seen,
        [
            ("t".to_owned(), 0, b"a".to_vec()),
            ("t".to_owned(), 1, b"b".to_vec())
        ]
    );
}

#[test]
fn an_update_can_skip_entries_with_a_delta_index_and_leaves_them_alone() {
    let mut tables = with_entries();
    // Index -1 plus skip 0 plus 2 is 1: the second entry; then the next one is the third.
    let second = Entry {
        index: Index::Skip(0),
        key: Key::None,
        ..entry("", b"B")
    };
    let third = Entry {
        key: Key::None,
        ..entry("", b"C")
    };
    update(&mut tables, 0, &[second, third], Packing::default()).unwrap();
    assert_eq!(
        values(tables.get(0).unwrap()),
        [
            Some(b"1".to_vec()),
            Some(b"B".to_vec()),
            Some(b"C".to_vec())
        ]
    );
}

#[test]
fn an_update_without_a_value_removes_the_value_of_the_entry() {
    let mut tables = with_entries();
    let update_entry = Entry {
        index: Index::Skip(0),
        key: Key::None,
        value: None,
        compressed: false,
    };
    update(&mut tables, 0, &[update_entry], Packing::default()).unwrap();
    assert_eq!(
        values(tables.get(0).unwrap()),
        [Some(b"1".to_vec()), None, Some(b"3".to_vec())]
    );
}

#[test]
fn an_update_appends_new_entries_after_the_last() {
    let mut tables = with_entries();
    // Index -1 plus skip 2 plus 2 is 3, one past the last of the three entries.
    let append = Entry {
        index: Index::Skip(2),
        ..entry("d", b"4")
    };
    update(&mut tables, 0, &[append], Packing::default()).unwrap();
    assert_eq!(keys(tables.get(0).unwrap()), ["a", "b", "c", "d"]);
}

#[test]
fn keys_are_found_by_name_and_the_first_of_equal_keys_wins() {
    let mut tables = StringTables::default();
    create(
        &mut tables,
        "t",
        &[entry("x", b"1"), entry("y", b"2"), entry("x", b"3")],
        Packing::default(),
    )
    .unwrap();
    let table = tables.by_name("t").unwrap();
    assert_eq!(table.index_of(b"x"), Some(0));
    assert_eq!(table.value_of(b"y"), Some(&b"2"[..]));
    assert_eq!(table.index_of(b"missing"), None);
    assert!(tables.by_name("other").is_none());
}

#[test]
fn the_instance_baseline_of_a_class_is_the_value_under_its_decimal_id() {
    let mut tables = StringTables::default();
    create(
        &mut tables,
        "instancebaseline",
        &[entry("7", b"seven"), entry("12", b"twelve")],
        Packing::default(),
    )
    .unwrap();
    assert_eq!(tables.instance_baseline(12), Some(&b"twelve"[..]));
    assert_eq!(tables.instance_baseline(8), None);
}

#[test]
fn clearing_drops_every_table_and_restarts_the_ids() {
    let mut tables = with_entries();
    tables.clear();
    assert!(tables.is_empty());
    create(&mut tables, "again", &[entry("a", b"")], Packing::default()).unwrap();
    assert_eq!(tables.get(0).unwrap().name(), "again");
}

// --- key history ---

#[test]
fn a_key_can_reuse_the_start_of_an_earlier_key_in_the_message() {
    let mut tables = StringTables::default();
    let reuse = Entry {
        key: Key::Reuse {
            offset: 0,
            len: 14,
            suffix: "b",
        },
        ..entry("", b"2")
    };
    create(
        &mut tables,
        "t",
        &[entry("npc_dota_hero_a", b"1"), reuse],
        Packing::default(),
    )
    .unwrap();
    assert_eq!(
        keys(tables.get(0).unwrap()),
        ["npc_dota_hero_a", "npc_dota_hero_b"]
    );
}

#[test]
fn the_history_offset_counts_from_the_oldest_key_once_it_has_wrapped() {
    // Entry i reuses all but the last byte of entry i - 1: slot (i - 1) % 32 while the history is
    // filling, and offset 31 from the entry after the 33rd on, where the offset counts from i.
    let mut entries = vec![entry("key000", b"")];
    for i in 1..70u32 {
        let offset = if i > 32 { 31 } else { i - 1 };
        let suffix: &'static str = Box::leak(format!("{}", i % 10).into_boxed_str());
        entries.push(Entry {
            key: Key::Reuse {
                offset,
                len: 5,
                suffix,
            },
            ..entry("", b"")
        });
    }
    let mut tables = StringTables::default();
    create(&mut tables, "t", &entries, Packing::default()).unwrap();
    let keys = keys(tables.get(0).unwrap());
    assert_eq!(keys.len(), 70);
    assert!(keys.iter().all(|key| key.starts_with("key00")), "{keys:?}");
    assert_eq!(&keys[1], "key001");
    assert_eq!(&keys[69], "key009");
}

#[test]
fn a_history_slot_that_was_not_filled_is_an_error() {
    let mut tables = StringTables::default();
    let reuse = Entry {
        key: Key::Reuse {
            offset: 3,
            len: 1,
            suffix: "",
        },
        ..entry("", b"")
    };
    assert_eq!(
        create(
            &mut tables,
            "t",
            &[entry("a", b""), reuse],
            Packing::default()
        )
        .unwrap_err(),
        "string table \"t\", entry 1 at bit 37: key history slot 3 is empty, only 1 keys were read before it"
    );
    assert!(tables.is_empty());
}

#[test]
fn a_prefix_longer_than_the_historic_key_is_an_error() {
    let mut tables = StringTables::default();
    let reuse = Entry {
        key: Key::Reuse {
            offset: 0,
            len: 9,
            suffix: "x",
        },
        ..entry("", b"")
    };
    assert_eq!(
        create(
            &mut tables,
            "t",
            &[entry("abc", b""), reuse],
            Packing::default()
        )
        .unwrap_err(),
        "string table \"t\", entry 1 at bit 53: key prefix of 9 bytes is longer than the 3 bytes of the key it reuses"
    );
}

// --- values ---

#[test]
fn fixed_size_values_have_the_bits_the_table_declares_and_zero_high_bits() {
    let packing = Packing {
        fixed_bits: Some(2),
        ..Packing::default()
    };
    let mut tables = StringTables::default();
    create(
        &mut tables,
        "genericprecache",
        &[entry("a", &[0b11]), entry("b", &[0b01])],
        packing,
    )
    .unwrap();
    let table = tables.get(0).unwrap();
    assert!(table.user_data_fixed_size());
    assert_eq!(
        (table.user_data_size(), table.user_data_size_bits()),
        (1, 2)
    );
    assert_eq!(values(table), [Some(vec![3]), Some(vec![1])]);
}

#[test]
fn fixed_size_values_of_whole_bytes_are_read_unaligned() {
    let packing = Packing {
        fixed_bits: Some(16),
        ..Packing::default()
    };
    let mut tables = StringTables::default();
    create(
        &mut tables,
        "t",
        &[entry("a", &[1, 2]), entry("b", &[3, 4])],
        packing,
    )
    .unwrap();
    assert_eq!(
        values(tables.get(0).unwrap()),
        [Some(vec![1, 2]), Some(vec![3, 4])]
    );
}

#[test]
fn variable_size_values_use_17_bits_or_a_ubitvar_for_their_length() {
    let long = vec![7u8; 300];
    for varint_bit_counts in [false, true] {
        let packing = Packing {
            varint_bit_counts,
            ..Packing::default()
        };
        let mut tables = StringTables::default();
        create(
            &mut tables,
            "t",
            &[entry("a", &long), entry("b", b"")],
            packing,
        )
        .unwrap();
        assert_eq!(
            values(tables.get(0).unwrap()),
            [Some(long.clone()), Some(vec![])]
        );
        assert_eq!(
            tables.get(0).unwrap().uses_varint_bit_counts(),
            varint_bit_counts
        );
    }
}

#[test]
fn a_value_marked_compressed_is_decompressed_when_the_table_has_the_flag() {
    let packing = Packing {
        flags: 1,
        ..Packing::default()
    };
    let plain = Entry {
        compressed: false,
        ..entry("a", b"plain")
    };
    let packed = Entry {
        compressed: true,
        ..entry("b", &snappy_of(b"packed bytes"))
    };
    let mut tables = StringTables::default();
    create(&mut tables, "instancebaseline", &[plain, packed], packing).unwrap();
    assert_eq!(
        values(tables.get(0).unwrap()),
        [Some(b"plain".to_vec()), Some(b"packed bytes".to_vec())]
    );
    assert_eq!(tables.get(0).unwrap().flags(), 1);
}

#[test]
fn a_compressed_value_that_is_not_snappy_is_an_error() {
    let packing = Packing {
        flags: 1,
        ..Packing::default()
    };
    let bad = Entry {
        compressed: true,
        ..entry("a", &[0x05, 0x00])
    };
    assert_eq!(
        create(&mut StringTables::default(), "t", &[bad], packing).unwrap_err(),
        "string table \"t\", entry 0 at bit 0: snappy literal needs 1 bytes but only 0 are left"
    );
}

#[test]
fn the_data_of_a_table_can_be_compressed_as_a_whole() {
    let data = encode(&[entry("a", b"1"), entry("b", b"2")], Packing::default());
    let packed = snappy_of(&data);
    let bytes = message(&[
        text(1, "t"),
        field_varint(2, 2),
        field_bytes(7, &packed),
        field_varint(8, data.len() as u64),
        field_varint(9, 1),
    ]);
    let mut tables = StringTables::default();
    tables
        .create(&CreateStringTable::decode(&bytes).unwrap(), |_, _| {})
        .unwrap();
    assert_eq!(keys(tables.get(0).unwrap()), ["a", "b"]);
}

#[test]
fn compressed_data_of_another_size_than_declared_is_an_error() {
    let data = encode(&[entry("a", b"1")], Packing::default());
    let bytes = message(&[
        text(1, "t"),
        field_varint(2, 1),
        field_bytes(7, &snappy_of(&data)),
        field_varint(8, data.len() as u64 + 1),
        field_varint(9, 1),
    ]);
    let message = CreateStringTable::decode(&bytes).unwrap();
    assert_eq!(
        StringTables::default()
            .create(&message, |_, _| {})
            .unwrap_err()
            .to_string(),
        format!(
            "string table \"t\": the string data decompresses to {} bytes, the message declares {}",
            data.len(),
            data.len() + 1
        )
    );
}

// --- malformed messages ---

#[test]
fn an_index_past_the_end_of_the_table_is_an_error_naming_it() {
    let skip = Entry {
        index: Index::Skip(1),
        ..entry("a", b"")
    };
    assert_eq!(
        create(
            &mut StringTables::default(),
            "t",
            &[skip],
            Packing::default()
        )
        .unwrap_err(),
        "string table \"t\", entry 0 at bit 0: entry index 2 skips past the 0 entries of the table"
    );
}

#[test]
fn a_new_entry_without_a_key_is_an_error() {
    let keyless = Entry {
        key: Key::None,
        ..entry("", b"")
    };
    assert_eq!(
        create(
            &mut StringTables::default(),
            "t",
            &[keyless],
            Packing::default()
        )
        .unwrap_err(),
        "string table \"t\", entry 0 at bit 0: the new entry 0 has no key"
    );
}

#[test]
fn an_existing_entry_sent_under_another_key_is_an_error() {
    let mut tables = with_entries();
    let renamed = Entry {
        index: Index::Skip(0),
        ..entry("zzz", b"")
    };
    assert_eq!(
        update(&mut tables, 0, &[renamed], Packing::default()).unwrap_err(),
        "string table \"t\", entry 0 at bit 0: entry 1 is sent with key \"zzz\", the table has it as \"b\""
    );
}

#[test]
fn an_update_of_a_table_that_does_not_exist_is_an_error() {
    let mut tables = with_entries();
    assert_eq!(
        update(&mut tables, 4, &[], Packing::default()).unwrap_err(),
        "string table id 4: there is no string table with id 4, only 1 exist"
    );
}

#[test]
fn a_second_table_of_the_same_name_is_an_error() {
    let mut tables = with_entries();
    assert_eq!(
        create(&mut tables, "t", &[], Packing::default()).unwrap_err(),
        "string table \"t\": a string table named \"t\" exists already"
    );
}

#[test]
fn entries_the_data_does_not_hold_are_a_truncation_error_with_the_bit_of_the_entry() {
    let mut data = encode(&[entry("a", b"1")], Packing::default());
    data.truncate(data.len() - 1);
    let bytes = create_message("t", 1, &data, Packing::default());
    let message = CreateStringTable::decode(&bytes).unwrap();
    let error = StringTables::default()
        .create(&message, |_, _| {})
        .unwrap_err();
    assert_eq!(error.entry, Some(0));
    assert!(
        error
            .to_string()
            .starts_with("string table \"t\", entry 0 at bit 0: "),
        "{error}"
    );
    assert!(error.to_string().contains("are left"), "{error}");
}

#[test]
fn a_message_that_counts_more_entries_than_it_holds_is_a_truncation_error() {
    let data = encode(&[entry("a", b"1")], Packing::default());
    let bytes = create_message("t", 2, &data, Packing::default());
    let message = CreateStringTable::decode(&bytes).unwrap();
    let error = StringTables::default()
        .create(&message, |_, _| {})
        .unwrap_err();
    assert_eq!(error.entry, Some(1));
}

#[test]
fn an_entry_with_no_bits_left_is_a_truncation_error_with_exact_counts() {
    let bytes = create_message("t", 1, &[], Packing::default());
    let message = CreateStringTable::decode(&bytes).unwrap();
    assert_eq!(
        StringTables::default()
            .create(&message, |_, _| {})
            .unwrap_err()
            .to_string(),
        "string table \"t\", entry 0 at bit 0: bits needs 1 bits but only 0 are left"
    );
}

#[test]
fn a_failed_update_leaves_the_entries_before_the_bad_one_applied() {
    let mut tables = with_entries();
    let good = Entry {
        index: Index::Skip(0),
        key: Key::None,
        ..entry("", b"B")
    };
    let bad = Entry {
        index: Index::Skip(9),
        ..entry("x", b"")
    };
    assert!(update(&mut tables, 0, &[good, bad], Packing::default()).is_err());
    assert_eq!(values(tables.get(0).unwrap())[1], Some(b"B".to_vec()));
}

#[test]
fn a_key_without_an_end_is_an_error_at_the_limit() {
    let mut writer = BitWriter::default();
    writer.bits(1, 1).bits(1, 1).bits(0, 1).bytes(&[b'k'; 600]);
    let bytes = create_message("t", 1, &writer.finish(), Packing::default());
    let message = CreateStringTable::decode(&bytes).unwrap();
    assert_eq!(
        StringTables::default()
            .create(&message, |_, _| {})
            .unwrap_err()
            .to_string(),
        "string table \"t\", entry 0 at bit 0: bytes in a key exceed the limit of 512"
    );
}

#[test]
fn a_history_prefixed_key_cannot_exceed_max_key_bytes() {
    let mut writer = BitWriter::default();
    // Entry 0: 31-byte key, no value.
    writer
        .bits(1, 1)
        .bits(1, 1)
        .bits(0, 1)
        .bytes(&[b'a'; 31])
        .bits(0, 8)
        .bits(0, 1);
    // Entry 1: reuse 31 bytes from history slot 0, then append 490 bytes + NUL (521 total > 512).
    writer
        .bits(1, 1)
        .bits(1, 1)
        .bits(1, 1)
        .bits(0, 5)
        .bits(31, 5)
        .bytes(&[b'b'; 490])
        .bits(0, 8)
        .bits(0, 1);
    let bytes = create_message("t", 2, &writer.finish(), Packing::default());
    let message = CreateStringTable::decode(&bytes).unwrap();
    let err = StringTables::default()
        .create(&message, |_, _| {})
        .unwrap_err();
    assert_eq!(err.entry, Some(1));
    assert_eq!(
        err.fault,
        dotadem::Fault::StringTableLimit {
            what: "bytes in a key",
            limit: 512,
        }
    );
}

#[test]
fn negative_counts_are_errors() {
    let bytes = message(&[text(1, "t"), field_varint(2, u64::MAX)]);
    let message = CreateStringTable::decode(&bytes).unwrap();
    assert_eq!(
        StringTables::default()
            .create(&message, |_, _| {})
            .unwrap_err()
            .to_string(),
        "string table \"t\": num_entries is -1, a count cannot be negative"
    );
    let mut tables = with_entries();
    let bytes = message_of_update_with_count(0, u64::MAX);
    let error = tables
        .update(&UpdateStringTable::decode(&bytes).unwrap(), |_, _| {})
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "string table \"t\": num_changed_entries is -1, a count cannot be negative"
    );
}

fn message_of_update_with_count(id: u64, count: u64) -> Vec<u8> {
    update_message(id, count, &[])
}

// --- limits ---

#[test]
fn too_many_tables_entries_or_value_bytes_are_errors_naming_the_limit() {
    let limits = Limits {
        max_string_tables: 1,
        max_string_table_entries: 2,
        max_string_table_value_bytes: 4,
        ..Limits::DEFAULT
    };
    let mut tables = StringTables::new(limits);
    create(
        &mut tables,
        "t",
        &[entry("a", b"1234"), entry("b", b"")],
        Packing::default(),
    )
    .unwrap();
    assert_eq!(
        create(&mut tables, "u", &[], Packing::default()).unwrap_err(),
        "string table \"u\": string tables exceed the limit of 1"
    );
    assert_eq!(
        create(
            &mut StringTables::new(limits),
            "t",
            &[entry("a", b"12345")],
            Packing::default()
        )
        .unwrap_err(),
        "string table \"t\", entry 0 at bit 0: bytes in a value exceed the limit of 4"
    );
    assert_eq!(
        create(
            &mut StringTables::new(limits),
            "t",
            &[entry("a", b""), entry("b", b""), entry("c", b"")],
            Packing::default()
        )
        .unwrap_err(),
        "string table \"t\": entries in a message exceed the limit of 2"
    );
    let append = Entry {
        index: Index::Skip(1),
        ..entry("c", b"")
    };
    assert_eq!(
        update(&mut tables, 0, &[append], Packing::default()).unwrap_err(),
        "string table \"t\", entry 0 at bit 0: entries in a table exceed the limit of 2"
    );
}

#[test]
fn the_bytes_all_tables_store_are_limited_and_a_failed_table_gives_its_bytes_back() {
    let limits = Limits {
        max_string_tables_bytes: 300,
        ..Limits::DEFAULT
    };
    let mut tables = StringTables::new(limits);
    create(
        &mut tables,
        "t",
        &[entry("a", &[0; 100])],
        Packing::default(),
    )
    .unwrap();
    let error = create(
        &mut tables,
        "u",
        &[entry("a", &[0; 100])],
        Packing::default(),
    )
    .unwrap_err();
    assert_eq!(
        error,
        "string table \"u\", entry 0 at bit 0: bytes in all string tables exceed the limit of 300"
    );
    // The failed table left nothing behind: a small one still fits.
    create(&mut tables, "v", &[entry("a", b"")], Packing::default()).unwrap();
    assert_eq!(tables.len(), 2);
}

#[test]
fn table_names_are_bounded_and_charged_against_aggregate_budget() {
    let long_name = "n".repeat(4096);
    let err = create(
        &mut StringTables::default(),
        &long_name,
        &[],
        Packing::default(),
    )
    .unwrap_err();
    assert!(err.contains("bytes in a table name"), "{err}");
    assert!(err.len() < 512, "diagnostic must stay bounded: {err}");

    let limits = Limits {
        max_string_tables_bytes: 120,
        ..Limits::DEFAULT
    };
    let mut tables = StringTables::new(limits);
    create(&mut tables, &"a".repeat(80), &[], Packing::default()).unwrap();
    let err = create(&mut tables, &"b".repeat(80), &[], Packing::default()).unwrap_err();
    assert!(
        err.contains("bytes in all string tables exceed the limit of 120"),
        "{err}"
    );
    assert_eq!(tables.len(), 1);
    create(&mut tables, &"c".repeat(40), &[], Packing::default()).unwrap();
    assert_eq!(tables.len(), 2);

    // Oversized table name in a snapshot is rejected with a bounded diagnostic too.
    let snap = string_table_snapshot(&[(&long_name, vec![])]);
    let snap_err = apply(&mut tables, &snap).unwrap_err();
    assert!(snap_err.contains("bytes in a table name"), "{snap_err}");
    assert!(
        snap_err.len() < 512,
        "diagnostic must stay bounded: {snap_err}"
    );
}

// --- snapshots ---

fn apply(tables: &mut StringTables, bytes: &[u8]) -> Result<Vec<(String, usize)>, String> {
    let mut seen = Vec::new();
    let snapshot = StringTablesSnapshot::decode(bytes).unwrap();
    tables
        .apply_snapshot(&snapshot, |table, index| {
            seen.push((table.name().to_owned(), index))
        })
        .map_err(|error| error.to_string())?;
    Ok(seen)
}

#[test]
fn a_snapshot_replaces_values_it_has_appends_entries_and_reports_every_entry() {
    let mut tables = with_entries();
    let bytes = string_table_snapshot(&[(
        "t",
        vec![
            snapshot_item("a", Some(b"A")),
            snapshot_item("b", None),
            snapshot_item("c", Some(b"")),
            snapshot_item("d", None),
        ],
    )]);
    let seen = apply(&mut tables, &bytes).unwrap();
    assert_eq!(seen.len(), 4);
    assert_eq!(seen[3], ("t".to_owned(), 3));
    // "b" had no data in the snapshot and keeps its value; "d" is new and gets an empty one.
    assert_eq!(
        values(tables.get(0).unwrap()),
        [
            Some(b"A".to_vec()),
            Some(b"2".to_vec()),
            Some(vec![]),
            Some(vec![])
        ]
    );
}

#[test]
fn a_snapshot_skips_tables_that_do_not_exist() {
    let mut tables = with_entries();
    let bytes =
        string_table_snapshot(&[("elsewhere", vec![snapshot_item("a", None)]), ("t", vec![])]);
    assert_eq!(
        apply(&mut tables, &bytes),
        Err(
            "string table \"t\": the snapshot has 0 entries, fewer than the 3 the table has".into()
        )
    );
}

#[test]
fn a_snapshot_with_a_different_key_for_an_entry_is_an_error() {
    let mut tables = with_entries();
    let bytes = string_table_snapshot(&[(
        "t",
        vec![snapshot_item("a", None), snapshot_item("x", None)],
    )]);
    assert_eq!(
        apply(&mut tables, &bytes),
        Err("string table \"t\": entry 1 is sent with key \"x\", the table has it as \"b\"".into())
    );
}

#[test]
fn a_malformed_snapshot_is_an_error_naming_its_message() {
    let mut tables = with_entries();
    let bad_table = field_bytes(1, &[0x0a, 0x05]);
    assert_eq!(
        apply(&mut tables, &bad_table),
        Err("string table snapshot, CDemoStringTables.table_t at byte 0: length-delimited field needs 5 bytes but only 0 are left".into())
    );
}

// --- applying decoded messages ---

#[test]
fn apply_message_and_apply_frame_handle_only_string_table_messages() {
    use dotadem::{DemoMessage, Message};
    let mut tables = StringTables::default();
    let data = encode(&[entry("a", b"1")], Packing::default());
    let bytes = create_message("t", 1, &data, Packing::default());
    let created =
        Message::decode(dotadem::kinds::svc_messages::CREATE_STRING_TABLE, &bytes).unwrap();
    assert_eq!(tables.apply_message(&created, |_, _| {}), Ok(true));
    let tick = Message::decode(dotadem::kinds::net_messages::TICK, &[]).unwrap();
    assert_eq!(tables.apply_message(&tick, |_, _| {}), Ok(false));
    let cleared =
        Message::decode(dotadem::kinds::svc_messages::CLEAR_ALL_STRING_TABLES, &[]).unwrap();
    assert_eq!(tables.apply_message(&cleared, |_, _| {}), Ok(true));
    assert!(tables.is_empty());
    let frame = DemoMessage::decode(dotadem::FrameKind::SyncTick, &[]).unwrap();
    assert_eq!(tables.apply_frame(&frame, |_, _| {}), Ok(false));
}

fn modifier_write(entry_type: u64, parent: u32, index: u64, serial: u64) -> Vec<u8> {
    message(&[
        field_varint(1, entry_type),
        field_varint(2, u64::from(parent)),
        field_varint(3, index),
        field_varint(4, serial),
        field_varint(5, 0),
    ])
}

#[test]
fn active_modifiers_apply_in_wire_order_and_resolve_late_names() {
    use dotadem::kinds::modifier_entries::{ACTIVE, REMOVED};
    use dotadem::modifiers::{ActiveModifiersTable, ModifierKey};

    let mut tables = StringTables::default();
    let mut slots = [None; 2];
    let mut live = ActiveModifiersTable::new(&mut slots);
    let parent = 123_456;
    let active = |serial| modifier_write(ACTIVE as u64, parent, 6, serial);
    let removed = |serial| modifier_write(REMOVED as u64, parent, 6, serial);
    let entries = [entry("a", &active(5)), entry("b", &active(9))];
    assert_eq!(
        track_initial_modifiers(&mut tables, &mut live, &entries),
        [(0, Some(5)), (1, Some(9))]
    );
    let instance = live.get(0).unwrap();
    assert_eq!(
        instance.key,
        ModifierKey {
            parent_handle: parent,
            index: 6,
            serial_num: 5
        }
    );
    assert_eq!(instance.name(&tables), None);
    create(
        &mut tables,
        "ModifierNames",
        &[entry("modifier_name", b"")],
        Packing::default(),
    )
    .unwrap();
    assert_eq!(instance.name(&tables), Some(b"modifier_name".as_slice()));

    let writes = [
        [entry("a", &active(7)), entry("b", &removed(9))],
        [entry("a", &removed(8)), entry("b", &active(10))],
        [
            entry("a", &removed(7)),
            entry("b", &modifier_write(30, parent, 6, 10)),
        ],
    ];
    for (entries, expected) in
        writes
            .iter()
            .zip([[Some(7), None], [None, Some(10)], [None, Some(10)]])
    {
        let data = encode(entries, Packing::default());
        let bytes = update_message(0, 2, &data);
        let update = UpdateStringTable::decode(&bytes).unwrap();
        tables
            .update(&update, |table, index| {
                live.observe(table, index).unwrap();
                assert_eq!(
                    live.get(index).map(|instance| instance.key.serial_num),
                    expected[index]
                );
            })
            .unwrap();
    }
    live.clear();
    assert_eq!(live.iter().count(), 0);
}

fn track_initial_modifiers(
    tables: &mut StringTables,
    live: &mut dotadem::modifiers::ActiveModifiersTable<'_>,
    entries: &[Entry],
) -> Vec<(usize, Option<i32>)> {
    let data = encode(entries, Packing::default());
    let bytes = create_message(
        "ActiveModifiers",
        entries.len() as u64,
        &data,
        Packing::default(),
    );
    let create = CreateStringTable::decode(&bytes).unwrap();
    let mut observed = Vec::new();
    tables
        .create(&create, |table, index| {
            let parsed = live.observe(table, index).unwrap().unwrap();
            observed.push((index, parsed.serial_num));
            assert_eq!(
                live.get(index).map(|instance| instance.key.serial_num),
                parsed.serial_num
            );
        })
        .unwrap();
    observed
}

#[test]
fn active_modifiers_reject_malformed_writes_and_out_of_capacity_slots() {
    use dotadem::modifiers::{ActiveModifiersError, ActiveModifiersTable};

    let mut tables = StringTables::default();
    let mut slots = [None; 1];
    let mut live = ActiveModifiersTable::new(&mut slots);
    let active = entry("a", &modifier_write(1, 55, 6, 5));
    create(
        &mut tables,
        "ActiveModifiers",
        &[active, entry("b", &[])],
        Packing::default(),
    )
    .unwrap();
    let table = tables.by_name("ActiveModifiers").unwrap();
    live.observe(table, 0).unwrap();
    let before = live.get(0).unwrap();
    assert!(matches!(
        live.observe(table, 1),
        Err(ActiveModifiersError::Capacity {
            index: 1,
            capacity: 1
        })
    ));

    let mut update_slot = |value: Option<&[u8]>| {
        let mut slot = entry("a", b"");
        slot.value = value.map(<[u8]>::to_vec);
        let data = encode(&[slot], Packing::default());
        let bytes = update_message(0, 1, &data);
        let update = UpdateStringTable::decode(&bytes).unwrap();
        tables
            .update(&update, |table, index| {
                let applied = live.observe(table, index);
                if value.is_some() {
                    assert!(matches!(applied, Err(ActiveModifiersError::Decode(_))));
                    assert_eq!(live.get(0), Some(before));
                } else {
                    assert!(applied.unwrap().is_none());
                    assert_eq!(live.get(0), None);
                }
            })
            .unwrap();
    };
    update_slot(Some(&[0x08]));
    update_slot(None);
}

#[test]
fn replace_snapshot_supports_shrinking_and_renaming_atomically() {
    let mut tables = with_entries();
    assert_eq!(keys(tables.by_name("t").unwrap()), ["a", "b", "c"]);

    // Seek backwards to a snapshot with fewer entries and a different key.
    let smaller = string_table_snapshot(&[
        ("t", vec![snapshot_item("x", Some(b"1"))]),
        ("unknown", vec![snapshot_item("z", Some(b"9"))]),
    ]);
    let snap = StringTablesSnapshot::decode(&smaller).unwrap();
    let mut seen = Vec::new();
    tables
        .replace_snapshot(&snap, |table, index| {
            seen.push((table.name().to_owned(), index));
        })
        .unwrap();
    assert_eq!(seen, [("t".to_owned(), 0)]);
    let table = tables.by_name("t").unwrap();
    assert_eq!(keys(table), ["x"]);
    assert_eq!(values(table), [Some(b"1".to_vec())]);
    assert_eq!(table.index_of(b"a"), None);
    assert_eq!(table.index_of(b"x"), Some(0));

    // Seek forward to more entries.
    let larger = string_table_snapshot(&[(
        "t",
        vec![
            snapshot_item("x", Some(b"10")),
            snapshot_item("y", Some(b"20")),
            snapshot_item("z", None),
        ],
    )]);
    let snap = StringTablesSnapshot::decode(&larger).unwrap();
    tables.replace_snapshot(&snap, |_, _| {}).unwrap();
    let table = tables.by_name("t").unwrap();
    assert_eq!(keys(table), ["x", "y", "z"]);
    assert_eq!(
        values(table),
        [Some(b"10".to_vec()), Some(b"20".to_vec()), Some(Vec::new())]
    );

    // An over-limit replacement fails atomically without altering the existing table.
    let mut tight = StringTables::new(Limits {
        max_string_table_entries: 2,
        ..Limits::DEFAULT
    });
    create(
        &mut tight,
        "t",
        &[entry("a", b"1"), entry("b", b"2")],
        Packing::default(),
    )
    .unwrap();
    let too_big = string_table_snapshot(&[(
        "t",
        vec![
            snapshot_item("x", Some(b"1")),
            snapshot_item("y", Some(b"2")),
            snapshot_item("z", Some(b"3")),
        ],
    )]);
    let snap = StringTablesSnapshot::decode(&too_big).unwrap();
    assert!(tight.replace_snapshot(&snap, |_, _| {}).is_err());
    assert_eq!(keys(tight.by_name("t").unwrap()), ["a", "b"]);
}

#[test]
fn string_table_name_and_modifier_entry_helpers_resolve_entries() {
    let mut tables = StringTables::default();
    create(
        &mut tables,
        "EntityNames",
        &[entry("npc_dota_hero_axe", &[])],
        Packing::default(),
    )
    .unwrap();
    create(
        &mut tables,
        "UnitNames",
        &[entry("npc_dota_creep_goodguys_melee", &[])],
        Packing::default(),
    )
    .unwrap();
    create(
        &mut tables,
        "ModifierNames",
        &[entry("modifier_stunned", &[])],
        Packing::default(),
    )
    .unwrap();
    create(
        &mut tables,
        "CooldownNames",
        &[entry("blink_dagger", &[])],
        Packing::default(),
    )
    .unwrap();

    assert_eq!(tables.entity_name(0), Some("npc_dota_hero_axe"));
    assert_eq!(tables.unit_name(0), Some("npc_dota_creep_goodguys_melee"));
    assert_eq!(tables.modifier_name(0), Some("modifier_stunned"));
    assert_eq!(tables.cooldown_name(0), Some("blink_dagger"));
    assert_eq!(tables.key_str("ModifierNames", 0), Some("modifier_stunned"));
    assert_eq!(tables.entity_name(9), None);

    let mod_bytes = message(&[
        field_varint(1, 1),
        field_varint(2, 100),
        field_varint(3, 2),
        field_varint(4, 7),
        field_varint(5, 0),
        field_varint(10, 200),
        field_varint(11, 300),
        field_varint(43, 42),
        field_fixed32(44, 1.5f32.to_bits()),
    ]);
    let mod_entry = dotadem::ModifierEntry::decode(&mod_bytes).unwrap();
    assert_eq!(
        mod_entry.key(),
        Some(dotadem::ModifierKey {
            parent_handle: 100,
            index: 2,
            serial_num: 7,
        })
    );
    assert_eq!(mod_entry.name_str(&tables), Some("modifier_stunned"));
    assert_eq!(
        mod_entry.parent_handle(),
        Some(dotadem::Handle::from_raw(100))
    );
    assert_eq!(
        mod_entry.caster_handle(),
        Some(dotadem::Handle::from_raw(200))
    );
    assert_eq!(
        mod_entry.ability_handle(),
        Some(dotadem::Handle::from_raw(300))
    );
    assert_eq!(
        mod_entry
            .custom_int_values()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        vec![42]
    );
    assert_eq!(
        mod_entry
            .custom_float_values()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        vec![1.5]
    );
}

#[test]
fn active_modifiers_empty_slice_clears_slot_and_sync_handles_shrinking_snapshots() {
    use dotadem::kinds::modifier_entries::ACTIVE;
    use dotadem::modifiers::{ActiveModifiersError, ActiveModifiersTable};

    let mut tables = StringTables::default();
    let mut slots = [None; 3];
    let mut live = ActiveModifiersTable::new(&mut slots);
    let m0 = modifier_write(ACTIVE as u64, 100, 1, 10);
    let m1 = modifier_write(ACTIVE as u64, 200, 2, 20);
    let m2 = modifier_write(ACTIVE as u64, 300, 3, 30);
    create(
        &mut tables,
        "ActiveModifiers",
        &[entry("0", &m0), entry("1", &m1), entry("2", &m2)],
        Packing::default(),
    )
    .unwrap();
    live.sync(&tables).unwrap();
    assert_eq!(live.iter().count(), 3);

    // A snapshot with fewer entries AND an absent data field (stored as empty slice `Some(&[])`)
    // clears slot 0 (empty slice) and slot 2 (removed by shrink) while keeping slot 1.
    let shrink = string_table_snapshot(&[(
        "ActiveModifiers",
        vec![snapshot_item("0", None), snapshot_item("1", Some(&m1))],
    )]);
    let snap = StringTablesSnapshot::decode(&shrink).unwrap();
    tables.replace_snapshot(&snap, |_, _| {}).unwrap();
    live.sync(&tables).unwrap();
    assert!(live.get(0).is_none());
    assert_eq!(live.get(1).unwrap().key.serial_num, 20);
    assert!(live.get(2).is_none());

    // Direct observe on a slot carrying Some(&[]) also clears the slot.
    let m0_again = modifier_write(ACTIVE as u64, 100, 1, 11);
    let restored = string_table_snapshot(&[(
        "ActiveModifiers",
        vec![
            snapshot_item("0", Some(&m0_again)),
            snapshot_item("1", Some(&m1)),
        ],
    )]);
    tables
        .replace_snapshot(&StringTablesSnapshot::decode(&restored).unwrap(), |t, i| {
            live.observe(t, i).unwrap();
        })
        .unwrap();
    assert_eq!(live.get(0).unwrap().key.serial_num, 11);
    tables
        .replace_snapshot(&snap, |t, i| {
            assert!(live.observe(t, i).unwrap().is_none() || i == 1);
        })
        .unwrap();
    assert!(live.get(0).is_none());

    // Sync is atomic on decode error and capacity overflow.
    let bad =
        string_table_snapshot(&[("ActiveModifiers", vec![snapshot_item("0", Some(&[0x08]))])]);
    tables
        .replace_snapshot(&StringTablesSnapshot::decode(&bad).unwrap(), |_, _| {})
        .unwrap();
    assert!(matches!(
        live.sync(&tables),
        Err(ActiveModifiersError::Decode(_))
    ));
    assert_eq!(live.get(1).unwrap().key.serial_num, 20);

    let too_many = string_table_snapshot(&[(
        "ActiveModifiers",
        vec![
            snapshot_item("0", Some(&m0)),
            snapshot_item("1", Some(&m1)),
            snapshot_item("2", Some(&m2)),
            snapshot_item("3", Some(&m0)),
        ],
    )]);
    tables
        .replace_snapshot(&StringTablesSnapshot::decode(&too_many).unwrap(), |_, _| {})
        .unwrap();
    assert!(matches!(
        live.sync(&tables),
        Err(ActiveModifiersError::Capacity {
            index: 3,
            capacity: 3
        })
    ));
    assert_eq!(live.get(1).unwrap().key.serial_num, 20);
}

#[test]
fn string_table_typed_userinfo_econ_items_and_query_port_helpers() {
    let mut tables = StringTables::default();
    let mut steamid_field = vec![(4u8 << 3) | 1];
    steamid_field.extend_from_slice(&76_561_198_000_000_001u64.to_le_bytes());
    let pi = message(&[
        text(1, "Alice"),
        steamid_field,
        field_varint(3, 7),
        field_varint(5, 0),
    ]);
    create(
        &mut tables,
        "userinfo",
        &[entry("0", &pi), entry("1", &[])],
        Packing::default(),
    )
    .unwrap();
    let alice = tables.player_info(0).unwrap().unwrap();
    assert_eq!(alice.name, Some("Alice"));
    assert_eq!(alice.steamid, Some(76561198000000001));
    assert_eq!(alice.userid, Some(7));
    assert!(tables.player_info(1).is_none());
    assert_eq!(tables.player_infos().count(), 1);

    let econ = message(&[field_varint(1, 555), field_varint(4, 1234)]);
    create(
        &mut tables,
        "EconItems",
        &[entry("0", &econ)],
        Packing::default(),
    )
    .unwrap();
    let item = tables.econ_item(0).unwrap().unwrap();
    assert_eq!(item.id, Some(555));
    assert_eq!(item.def_index, Some(1234));
    assert_eq!(tables.econ_items().count(), 1);

    create(
        &mut tables,
        "server_query_info",
        &[entry("QueryPort", &27015u32.to_le_bytes())],
        Packing::default(),
    )
    .unwrap();
    assert_eq!(tables.query_port(), Some(27015));
}
