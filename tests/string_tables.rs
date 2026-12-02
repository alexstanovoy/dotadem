//! The string table state machine on synthetic messages: how entries are packed, what the
//! messages do to the tables and the exact errors of malformed ones.

mod common;

use common::{
    StEntry as Entry, StIndex as Index, StKey as Key, StPacking as Packing,
    create_st_msg as create_message, encode_st_entries as encode, st_entry as entry,
    update_string_table_msg as update_message, *,
};
use dotadem::kinds::modifier_entries::{ACTIVE, REMOVED};
use dotadem::kinds::{net_messages, svc_messages};
use dotadem::message::demo::StringTablesSnapshot;
use dotadem::message::net::{CreateStringTable, UpdateStringTable};
use dotadem::modifiers::{ActiveModifiersError, ActiveModifiersTable, ModifierKey};
use dotadem::string_tables::Table;
use dotadem::{
    DemoMessage, Fault, FrameKind, Handle, Limits, Message, ModifierEntry, StringTables,
};

fn create(
    tables: &mut StringTables,
    name: &str,
    entries: &[Entry<'_>],
    packing: Packing,
) -> Result<(), String> {
    let data = encode(entries, packing);
    let bytes = create_message(name, entries.len() as u64, &data, packing);
    tables
        .create(&CreateStringTable::decode(&bytes).unwrap(), |_, _| {})
        .map_err(|e| e.to_string())
}

fn create_def(tables: &mut StringTables, name: &str, entries: &[Entry<'_>]) -> Result<(), String> {
    create(tables, name, entries, Packing::default())
}

fn update(
    tables: &mut StringTables,
    id: u64,
    entries: &[Entry<'_>],
    packing: Packing,
) -> Result<(), String> {
    let data = encode(entries, packing);
    let bytes = update_message(id, entries.len() as u64, &data);
    tables
        .update(&UpdateStringTable::decode(&bytes).unwrap(), |_, _| {})
        .map_err(|e| e.to_string())
}

fn update_def(tables: &mut StringTables, id: u64, entries: &[Entry<'_>]) -> Result<(), String> {
    update(tables, id, entries, Packing::default())
}

fn keys(table: &Table) -> Vec<String> {
    table
        .entries()
        .map(|e| String::from_utf8(e.key.to_vec()).unwrap())
        .collect()
}

fn values(table: &Table) -> Vec<Option<Vec<u8>>> {
    table
        .entries()
        .map(|e| e.value.map(<[u8]>::to_vec))
        .collect()
}

fn with_entries() -> StringTables {
    let mut tables = StringTables::default();
    create_def(
        &mut tables,
        "t",
        &[entry("a", b"1"), entry("b", b"2"), entry("c", b"3")],
    )
    .unwrap();
    tables
}

fn apply_snap(tables: &mut StringTables, bytes: &[u8]) -> Result<Vec<(String, usize)>, String> {
    let mut seen = Vec::new();
    let snapshot = StringTablesSnapshot::decode(bytes).unwrap();
    let handled = tables
        .apply_frame(
            &dotadem::DemoMessage::StringTables(snapshot),
            |table, index| {
                seen.push((table.name().to_owned(), index));
            },
        )
        .map_err(|e| e.to_string())?;
    assert!(handled);
    Ok(seen)
}

fn modifier_write(entry_type: u64, parent: u32, index: u64, serial: u64) -> Vec<u8> {
    message(&varints(&[
        (1, entry_type),
        (2, u64::from(parent)),
        (3, index),
        (4, serial),
        (5, 0),
    ]))
}

// --- creating, indexes, lookups, and clearing ---

#[test]
fn tables_create_update_lookup_baseline_and_clear() {
    let mut tables = StringTables::default();
    create_def(&mut tables, "first", &[entry("a", b"xy")]).unwrap();
    create_def(&mut tables, "second", &[entry("k", b""), entry("l", b"z")]).unwrap();
    assert_eq!(tables.len(), 2);
    assert!(!tables.is_empty());
    assert!(StringTables::default().is_empty());
    assert!(!tables.get(0).unwrap().is_empty());
    let mut empty_table = StringTables::default();
    create_def(&mut empty_table, "t", &[]).unwrap();
    assert!(empty_table.get(0).unwrap().is_empty());
    assert_eq!(tables.get(0).unwrap().len(), 1);
    assert_eq!(
        tables.iter().map(Table::name).collect::<Vec<_>>(),
        ["first", "second"]
    );
    assert_eq!(tables.get(1).unwrap().name(), "second");
    assert_eq!(keys(tables.by_name("second").unwrap()), ["k", "l"]);
    assert_eq!(values(tables.get(0).unwrap()), [Some(b"xy".to_vec())]);
    assert_eq!(
        values(tables.get(1).unwrap()),
        [Some(vec![]), Some(b"z".to_vec())]
    );

    // Callback sees every stored entry in message order.
    let mut cb_tables = StringTables::default();
    let data = encode(&[entry("a", b"1"), entry("b", b"2")], Packing::default());
    let bytes = create_message("t", 2, &data, Packing::default());
    let mut seen = Vec::new();
    cb_tables
        .create(&CreateStringTable::decode(&bytes).unwrap(), |table, idx| {
            seen.push((
                table.name().to_owned(),
                idx,
                table.get(idx).unwrap().key.to_vec(),
            ));
        })
        .unwrap();
    assert_eq!(
        seen,
        [
            ("t".to_owned(), 0, b"a".to_vec()),
            ("t".to_owned(), 1, b"b".to_vec())
        ]
    );

    // Skip index, update value, remove value, append after last.
    let mut t = with_entries();
    let second = Entry {
        index: Index::Skip(0),
        key: Key::None,
        ..entry("", b"B")
    };
    let third = Entry {
        key: Key::None,
        ..entry("", b"C")
    };
    update_def(&mut t, 0, &[second, third]).unwrap();
    assert_eq!(
        values(t.get(0).unwrap()),
        [
            Some(b"1".to_vec()),
            Some(b"B".to_vec()),
            Some(b"C".to_vec())
        ]
    );
    let drop_val = Entry {
        index: Index::Skip(0),
        key: Key::None,
        value: None,
        compressed: false,
    };
    update_def(&mut t, 0, &[drop_val]).unwrap();
    assert_eq!(
        values(t.get(0).unwrap()),
        [Some(b"1".to_vec()), None, Some(b"C".to_vec())]
    );
    let append = Entry {
        index: Index::Skip(2),
        ..entry("d", b"4")
    };
    update_def(&mut t, 0, &[append]).unwrap();
    assert_eq!(keys(t.get(0).unwrap()), ["a", "b", "c", "d"]);

    // First of duplicate keys wins; instance_baseline looks up decimal id; clear restarts ids.
    let mut dup = StringTables::default();
    create_def(
        &mut dup,
        "t",
        &[entry("x", b"1"), entry("y", b"2"), entry("x", b"3")],
    )
    .unwrap();
    let table = dup.by_name("t").unwrap();
    assert_eq!(table.index_of(b"x"), Some(0));
    assert_eq!(table.value_of(b"y"), Some(&b"2"[..]));
    assert_eq!(table.index_of(b"missing"), None);
    assert!(dup.by_name("other").is_none());

    let mut bl = StringTables::default();
    create_def(
        &mut bl,
        "instancebaseline",
        &[entry("7", b"seven"), entry("12", b"twelve")],
    )
    .unwrap();
    assert_eq!(bl.instance_baseline(12), Some(&b"twelve"[..]));
    assert_eq!(bl.instance_baseline(8), None);

    bl.clear();
    assert!(bl.is_empty());
    create_def(&mut bl, "again", &[entry("a", b"")]).unwrap();
    assert_eq!(bl.get(0).unwrap().name(), "again");
}

// --- key history ---

#[test]
fn key_history_reuses_prefixes_wraps_at_32_and_rejects_bad_references() {
    let mut tables = StringTables::default();
    let reuse = Entry {
        key: Key::Reuse {
            offset: 0,
            len: 14,
            suffix: "b",
        },
        ..entry("", b"2")
    };
    create_def(&mut tables, "t", &[entry("npc_dota_hero_a", b"1"), reuse]).unwrap();
    assert_eq!(
        keys(tables.get(0).unwrap()),
        ["npc_dota_hero_a", "npc_dota_hero_b"]
    );

    // History wraps after 32 entries: offset counts from oldest key once wrapped.
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    let mut entries = vec![entry("key000", b"")];
    for i in 1..70u32 {
        entries.push(Entry {
            key: Key::Reuse {
                offset: if i > 32 { 31 } else { i - 1 },
                len: 5,
                suffix: DIGITS[(i % 10) as usize],
            },
            ..entry("", b"")
        });
    }
    let mut wrapped = StringTables::default();
    create_def(&mut wrapped, "t", &entries).unwrap();
    let wrapped_keys = keys(wrapped.get(0).unwrap());
    assert_eq!(wrapped_keys.len(), 70);
    assert!(
        wrapped_keys.iter().all(|k| k.starts_with("key00")),
        "{wrapped_keys:?}"
    );
    assert_eq!(
        (wrapped_keys[1].as_str(), wrapped_keys[69].as_str()),
        ("key001", "key009")
    );

    let unique: Vec<_> = (0..33).map(|index| format!("{index:02}-old")).collect();
    let mut entries: Vec<_> = unique.iter().map(|key| entry(key, b"")).collect();
    entries.push(Entry {
        key: Key::Reuse {
            offset: 0,
            len: 2,
            suffix: "-reused",
        },
        ..entry("", b"")
    });
    create_def(&mut wrapped, "distinct", &entries).unwrap();
    assert_eq!(
        wrapped.by_name("distinct").unwrap().key_str(33),
        Some("01-reused")
    );

    // Unfilled slot & prefix longer than historic key are errors.
    let mut bad_slot = StringTables::default();
    let unfilled = Entry {
        key: Key::Reuse {
            offset: 3,
            len: 1,
            suffix: "",
        },
        ..entry("", b"")
    };
    assert_eq!(
        create_def(&mut bad_slot, "t", &[entry("a", b""), unfilled]).unwrap_err(),
        "string table \"t\", entry 1 at bit 37: key history slot 3 is empty, only 1 keys were read before it"
    );
    assert!(bad_slot.is_empty());

    let too_long = Entry {
        key: Key::Reuse {
            offset: 0,
            len: 9,
            suffix: "x",
        },
        ..entry("", b"")
    };
    assert_eq!(
        create_def(
            &mut StringTables::default(),
            "t",
            &[entry("abc", b""), too_long]
        )
        .unwrap_err(),
        "string table \"t\", entry 1 at bit 53: key prefix of 9 bytes is longer than the 3 bytes of the key it reuses"
    );
}

// --- values & compression ---

#[test]
fn fixed_size_variable_size_and_compressed_values_decode_and_reject_corrupt_snappy() {
    // Fixed-size sub-byte values zero high bits
    let sub_byte = Packing {
        fixed_bits: Some(2),
        ..Packing::default()
    };
    let mut tables = StringTables::default();
    create(
        &mut tables,
        "genericprecache",
        &[entry("a", &[0b11]), entry("b", &[0b01])],
        sub_byte,
    )
    .unwrap();
    let table = tables.get(0).unwrap();
    assert!(table.user_data_fixed_size());
    assert_eq!(
        (table.user_data_size(), table.user_data_size_bits()),
        (1, 2)
    );
    assert_eq!(values(table), [Some(vec![3]), Some(vec![1])]);
    assert_eq!(table.flags(), 0);

    // Fixed-size multi-byte values read unaligned
    let whole_bytes = Packing {
        fixed_bits: Some(16),
        ..Packing::default()
    };
    let mut aligned = StringTables::default();
    create(
        &mut aligned,
        "t",
        &[entry("a", &[1, 2]), entry("b", &[3, 4])],
        whole_bytes,
    )
    .unwrap();
    assert_eq!(
        values(aligned.get(0).unwrap()),
        [Some(vec![1, 2]), Some(vec![3, 4])]
    );

    // Variable-size 17-bit and ubitvar lengths
    let long = vec![7u8; 300];
    for varint_bit_counts in [false, true] {
        let packing = Packing {
            varint_bit_counts,
            ..Packing::default()
        };
        let mut t = StringTables::default();
        create(&mut t, "t", &[entry("a", &long), entry("b", b"")], packing).unwrap();
        assert_eq!(
            values(t.get(0).unwrap()),
            [Some(long.clone()), Some(vec![])]
        );
        assert_eq!(
            t.get(0).unwrap().uses_varint_bit_counts(),
            varint_bit_counts
        );
    }

    // Per-entry Snappy compression (flags & 1)
    let flagged = Packing {
        flags: 1,
        ..Packing::default()
    };
    let packed_val = snappy_of(b"packed bytes");
    let plain = Entry {
        compressed: false,
        ..entry("a", b"plain")
    };
    let packed = Entry {
        compressed: true,
        ..entry("b", &packed_val)
    };
    let mut comp = StringTables::default();
    create(&mut comp, "instancebaseline", &[plain, packed], flagged).unwrap();
    assert_eq!(
        values(comp.get(0).unwrap()),
        [Some(b"plain".to_vec()), Some(b"packed bytes".to_vec())]
    );
    assert_eq!(comp.get(0).unwrap().flags(), 1);
    assert!(!comp.get(0).unwrap().user_data_fixed_size());
    assert_eq!(aligned.get(0).unwrap().user_data_size(), 2);

    let bad = Entry {
        compressed: true,
        ..entry("a", &[0x05, 0x00])
    };
    assert_eq!(
        create(&mut StringTables::default(), "t", &[bad], flagged).unwrap_err(),
        "string table \"t\", entry 0 at bit 0: snappy literal needs 1 bytes but only 0 are left"
    );

    // Whole-table compression + declared size mismatch
    let data = encode(&[entry("a", b"1"), entry("b", b"2")], Packing::default());
    let packed_table = snappy_of(&data);
    let ok_msg = message(&[
        text(1, "t"),
        field_varint(2, 2),
        field_bytes(7, &packed_table),
        field_varint(8, data.len() as u64),
        field_varint(9, 1),
    ]);
    let mut whole = StringTables::default();
    whole
        .create(&CreateStringTable::decode(&ok_msg).unwrap(), |_, _| {})
        .unwrap();
    assert_eq!(keys(whole.get(0).unwrap()), ["a", "b"]);

    let one = encode(&[entry("a", b"1")], Packing::default());
    let bad_size = message(&[
        text(1, "t"),
        field_varint(2, 1),
        field_bytes(7, &snappy_of(&one)),
        field_varint(8, one.len() as u64 + 1),
        field_varint(9, 1),
    ]);
    assert_eq!(
        StringTables::default()
            .create(&CreateStringTable::decode(&bad_size).unwrap(), |_, _| {})
            .unwrap_err()
            .to_string(),
        format!(
            "string table \"t\": the string data decompresses to {} bytes, the message declares {}",
            one.len(),
            one.len() + 1
        )
    );
}

// --- malformed messages & limits ---

#[test]
fn malformed_entries_truncation_key_limits_and_negative_counts_report_exact_errors() {
    let skip = Entry {
        index: Index::Skip(1),
        ..entry("a", b"")
    };
    assert_eq!(
        create_def(&mut StringTables::default(), "t", &[skip]).unwrap_err(),
        "string table \"t\", entry 0 at bit 0: entry index 2 skips past the 0 entries of the table"
    );

    let keyless = Entry {
        key: Key::None,
        ..entry("", b"")
    };
    assert_eq!(
        create_def(&mut StringTables::default(), "t", &[keyless]).unwrap_err(),
        "string table \"t\", entry 0 at bit 0: the new entry 0 has no key"
    );

    let mut tables = with_entries();
    let renamed = Entry {
        index: Index::Skip(0),
        ..entry("zzz", b"")
    };
    assert_eq!(
        update_def(&mut tables, 0, &[renamed]).unwrap_err(),
        "string table \"t\", entry 0 at bit 0: entry 1 is sent with key \"zzz\", the table has it as \"b\""
    );
    assert_eq!(
        update_def(&mut tables, 4, &[]).unwrap_err(),
        "string table id 4: there is no string table with id 4, only 1 exist"
    );
    assert_eq!(
        create_def(&mut tables, "t", &[]).unwrap_err(),
        "string table \"t\": a string table named \"t\" exists already"
    );

    // Truncated data, overcounted entries, empty data
    let mut trunc = encode(&[entry("a", b"1")], Packing::default());
    trunc.truncate(trunc.len() - 1);
    let err = StringTables::default()
        .create(
            &CreateStringTable::decode(&create_message("t", 1, &trunc, Packing::default()))
                .unwrap(),
            |_, _| {},
        )
        .unwrap_err();
    assert_eq!(err.entry, Some(0));
    assert!(
        err.to_string()
            .starts_with("string table \"t\", entry 0 at bit 0: "),
        "{err}"
    );
    assert!(err.to_string().contains("are left"), "{err}");

    let one = encode(&[entry("a", b"1")], Packing::default());
    let overcount = StringTables::default()
        .create(
            &CreateStringTable::decode(&create_message("t", 2, &one, Packing::default())).unwrap(),
            |_, _| {},
        )
        .unwrap_err();
    assert_eq!(overcount.entry, Some(1));

    let empty = create_message("t", 1, &[], Packing::default());
    assert_eq!(
        StringTables::default()
            .create(&CreateStringTable::decode(&empty).unwrap(), |_, _| {})
            .unwrap_err()
            .to_string(),
        "string table \"t\", entry 0 at bit 0: bits needs 1 bits but only 0 are left"
    );

    // Partial update applies prefix before error
    let good = Entry {
        index: Index::Skip(0),
        key: Key::None,
        ..entry("", b"B")
    };
    let bad = Entry {
        index: Index::Skip(9),
        ..entry("x", b"")
    };
    assert!(update_def(&mut tables, 0, &[good.clone(), bad]).is_err());
    assert_eq!(values(tables.get(0).unwrap())[1], Some(b"B".to_vec()));

    // Unterminated key & history-prefixed key exceeding MAX_KEY_BYTES (512)
    let mut unterminated = BitWriter::default();
    unterminated
        .bits(1, 1)
        .bits(1, 1)
        .bits(0, 1)
        .bytes(&[b'k'; 600]);
    let bytes = create_message("t", 1, &unterminated.finish(), Packing::default());
    assert_eq!(
        StringTables::default()
            .create(&CreateStringTable::decode(&bytes).unwrap(), |_, _| {})
            .unwrap_err()
            .to_string(),
        "string table \"t\", entry 0 at bit 0: bytes in a key exceed the limit of 512"
    );

    let mut prefixed = BitWriter::default();
    prefixed
        .bits(1, 1)
        .bits(1, 1)
        .bits(0, 1)
        .bytes(&[b'a'; 31])
        .bits(0, 8)
        .bits(0, 1);
    prefixed
        .bits(1, 1)
        .bits(1, 1)
        .bits(1, 1)
        .bits(0, 5)
        .bits(31, 5)
        .bytes(&[b'b'; 490])
        .bits(0, 8)
        .bits(0, 1);
    let bytes = create_message("t", 2, &prefixed.finish(), Packing::default());
    let err = StringTables::default()
        .create(&CreateStringTable::decode(&bytes).unwrap(), |_, _| {})
        .unwrap_err();
    assert_eq!(err.entry, Some(1));
    assert_eq!(
        err.fault,
        Fault::StringTableLimit {
            what: "bytes in a key",
            limit: 512,
        }
    );

    // Negative counts
    let neg_create = message(&[text(1, "t"), field_varint(2, u64::MAX)]);
    assert_eq!(
        StringTables::default()
            .create(&CreateStringTable::decode(&neg_create).unwrap(), |_, _| {})
            .unwrap_err()
            .to_string(),
        "string table \"t\": num_entries is -1, a count cannot be negative"
    );
    let neg_update = update_message(0, u64::MAX, &[]);
    assert_eq!(
        tables
            .update(&UpdateStringTable::decode(&neg_update).unwrap(), |_, _| {})
            .unwrap_err()
            .to_string(),
        "string table \"t\": num_changed_entries is -1, a count cannot be negative"
    );
}

#[test]
fn limits_bound_tables_entries_values_names_and_total_bytes() {
    let limits = Limits {
        max_string_tables: 1,
        max_string_table_entries: 2,
        max_string_table_value_bytes: 4,
        ..Limits::DEFAULT
    };
    let mut tables = StringTables::new(limits);
    create_def(&mut tables, "t", &[entry("a", b"1234"), entry("b", b"")]).unwrap();
    assert_eq!(
        create_def(&mut tables, "u", &[]).unwrap_err(),
        "string table \"u\": string tables exceed the limit of 1"
    );
    assert_eq!(
        create_def(&mut StringTables::new(limits), "t", &[entry("a", b"12345")]).unwrap_err(),
        "string table \"t\", entry 0 at bit 0: bytes in a value exceed the limit of 4"
    );
    assert_eq!(
        create_def(
            &mut StringTables::new(limits),
            "t",
            &[entry("a", b""), entry("b", b""), entry("c", b"")],
        )
        .unwrap_err(),
        "string table \"t\": entries in a message exceed the limit of 2"
    );
    let append = Entry {
        index: Index::Skip(1),
        ..entry("c", b"")
    };
    assert_eq!(
        update_def(&mut tables, 0, &[append]).unwrap_err(),
        "string table \"t\", entry 0 at bit 0: entries in a table exceed the limit of 2"
    );

    // Aggregate bytes refunded on failed create
    let mut budgeted = StringTables::new(Limits {
        max_string_tables_bytes: 300,
        ..Limits::DEFAULT
    });
    create_def(&mut budgeted, "t", &[entry("a", &[0; 100])]).unwrap();
    assert_eq!(
        create_def(&mut budgeted, "u", &[entry("a", &[0; 100])]).unwrap_err(),
        "string table \"u\", entry 0 at bit 0: bytes in all string tables exceed the limit of 300"
    );
    create_def(&mut budgeted, "v", &[entry("a", b"")]).unwrap();
    assert_eq!(budgeted.len(), 2);

    // Table names bounded and charged against aggregate budget
    let long_name = "n".repeat(4096);
    let err = create_def(&mut StringTables::default(), &long_name, &[]).unwrap_err();
    assert!(
        err.contains("bytes in a table name") && err.len() < 512,
        "{err}"
    );

    let mut named = StringTables::new(Limits {
        max_string_tables_bytes: 120,
        ..Limits::DEFAULT
    });
    create_def(&mut named, &"a".repeat(80), &[]).unwrap();
    let err = create_def(&mut named, &"b".repeat(80), &[]).unwrap_err();
    assert!(
        err.contains("bytes in all string tables exceed the limit of 120"),
        "{err}"
    );
    assert_eq!(named.len(), 1);
    create_def(&mut named, &"c".repeat(40), &[]).unwrap();
    assert_eq!(named.len(), 2);

    let snap_err =
        apply_snap(&mut named, &string_table_snapshot(&[(&long_name, vec![])])).unwrap_err();
    assert!(
        snap_err.contains("bytes in a table name") && snap_err.len() < 512,
        "{snap_err}"
    );
}

// --- snapshots & message dispatch ---

#[test]
fn snapshots_merge_replace_and_report_errors() {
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
    let seen = apply_snap(&mut tables, &bytes).unwrap();
    assert_eq!((seen.len(), seen[3].clone()), (4, ("t".to_owned(), 3)));
    assert_eq!(
        values(tables.get(0).unwrap()),
        [Some(b"A".to_vec()), None, Some(vec![]), Some(vec![])]
    );

    // Snapshot errors: shrink, mismatched key, malformed inner protobuf
    let mut err_tables = with_entries();
    assert_eq!(
        apply_snap(
            &mut err_tables,
            &string_table_snapshot(&[("elsewhere", vec![snapshot_item("a", None)]), ("t", vec![])]),
        ),
        Err(
            "string table \"t\": the snapshot has 0 entries, fewer than the 3 the table has".into()
        )
    );
    assert_eq!(
        apply_snap(
            &mut err_tables,
            &string_table_snapshot(&[(
                "t",
                vec![snapshot_item("a", None), snapshot_item("x", None)]
            )]),
        ),
        Err("string table \"t\": entry 1 is sent with key \"x\", the table has it as \"b\"".into())
    );
    assert_eq!(
        apply_snap(&mut err_tables, &field_bytes(1, &[0x0a, 0x05])),
        Err("string table snapshot, CDemoStringTables.table_t at byte 0: length-delimited field needs 5 bytes but only 0 are left".into())
    );

    // apply_message & apply_frame filter non-string-table messages
    let mut dispatched = StringTables::default();
    let data = encode(&[entry("a", b"1")], Packing::default());
    let create_bytes = create_message("t", 1, &data, Packing::default());
    let created = Message::decode(svc_messages::CREATE_STRING_TABLE, &create_bytes).unwrap();
    assert_eq!(dispatched.apply_message(&created, |_, _| {}), Ok(true));
    assert_eq!(
        dispatched.apply_message(
            &Message::decode(net_messages::TICK, &[]).unwrap(),
            |_, _| {}
        ),
        Ok(false)
    );
    assert_eq!(
        dispatched.apply_message(
            &Message::decode(svc_messages::CLEAR_ALL_STRING_TABLES, &[]).unwrap(),
            |_, _| {},
        ),
        Ok(true)
    );
    assert!(dispatched.is_empty());
    assert_eq!(
        dispatched.apply_frame(
            &DemoMessage::decode(FrameKind::SyncTick, &[]).unwrap(),
            |_, _| {}
        ),
        Ok(false)
    );

    // replace_snapshot shrinks, renames, grows, and fails atomically on limit
    let mut rep = with_entries();
    let smaller = string_table_snapshot(&[
        ("t", vec![snapshot_item("x", Some(b"1"))]),
        ("unknown", vec![snapshot_item("z", Some(b"9"))]),
    ]);
    let mut seen = Vec::new();
    rep.replace_snapshot(&StringTablesSnapshot::decode(&smaller).unwrap(), |t, i| {
        seen.push((t.name().to_owned(), i));
    })
    .unwrap();
    assert_eq!(seen, [("t".to_owned(), 0)]);
    let table = rep.by_name("t").unwrap();
    assert_eq!(
        (keys(table), values(table)),
        (vec!["x".to_owned()], vec![Some(b"1".to_vec())])
    );
    assert_eq!(
        (table.index_of(b"a"), table.index_of(b"x")),
        (None, Some(0))
    );

    let larger = string_table_snapshot(&[(
        "t",
        vec![
            snapshot_item("x", Some(b"10")),
            snapshot_item("y", Some(b"20")),
            snapshot_item("z", None),
        ],
    )]);
    rep.replace_snapshot(&StringTablesSnapshot::decode(&larger).unwrap(), |_, _| {})
        .unwrap();
    let table = rep.by_name("t").unwrap();
    assert_eq!(keys(table), ["x", "y", "z"]);
    assert_eq!(
        values(table),
        [Some(b"10".to_vec()), Some(b"20".to_vec()), Some(Vec::new())]
    );

    let mut tight = StringTables::new(Limits {
        max_string_table_entries: 2,
        ..Limits::DEFAULT
    });
    create_def(&mut tight, "t", &[entry("a", b"1"), entry("b", b"2")]).unwrap();
    assert!(
        tight
            .replace_snapshot(&StringTablesSnapshot::decode(&larger).unwrap(), |_, _| {})
            .is_err()
    );
    assert_eq!(keys(tight.by_name("t").unwrap()), ["a", "b"]);
}

// --- modifiers & typed helpers ---

#[test]
fn active_modifiers_apply_in_wire_order_resolve_names_and_enforce_errors() {
    let mut tables = StringTables::default();
    let mut slots = [None; 2];
    let mut live = ActiveModifiersTable::new(&mut slots);
    let parent = 123_456;
    let active = |serial| modifier_write(ACTIVE as u64, parent, 6, serial);
    let removed = |serial| modifier_write(REMOVED as u64, parent, 6, serial);
    let (a5, a9) = (active(5), active(9));
    let data = encode(&[entry("a", &a5), entry("b", &a9)], Packing::default());
    let create_bytes = create_message("ActiveModifiers", 2, &data, Packing::default());
    let mut observed = Vec::new();
    tables
        .create(
            &CreateStringTable::decode(&create_bytes).unwrap(),
            |t, idx| {
                let parsed = live.observe(t, idx).unwrap().unwrap();
                observed.push((idx, parsed.serial_num));
                assert_eq!(live.get(idx).map(|i| i.key.serial_num), parsed.serial_num);
            },
        )
        .unwrap();
    assert_eq!(observed, [(0, Some(5)), (1, Some(9))]);

    let instance = live.get(0).unwrap();
    assert_eq!(
        instance.key,
        ModifierKey {
            parent_handle: parent,
            index: 6,
            serial_num: 5,
        }
    );
    assert_eq!(instance.name(&tables), None);
    assert_eq!(instance.name_str(&tables), None);
    create_def(&mut tables, "ModifierNames", &[entry("modifier_name", b"")]).unwrap();
    assert_eq!(instance.name(&tables), Some(b"modifier_name".as_slice()));
    assert_eq!(instance.name_str(&tables), Some("modifier_name"));

    let steps = [
        (active(7), removed(9), [Some(7), None]),
        (removed(8), active(10), [None, Some(10)]),
        (
            removed(7),
            modifier_write(30, parent, 6, 10),
            [None, Some(10)],
        ),
    ];
    for (v0, v1, expected) in &steps {
        let data = encode(&[entry("a", v0), entry("b", v1)], Packing::default());
        let upd_bytes = update_message(0, 2, &data);
        let upd = UpdateStringTable::decode(&upd_bytes).unwrap();
        tables
            .update(&upd, |table, idx| {
                live.observe(table, idx).unwrap();
                assert_eq!(live.get(idx).map(|i| i.key.serial_num), expected[idx]);
            })
            .unwrap();
    }
    live.clear();
    assert_eq!(live.iter().count(), 0);

    // Capacity overflow, malformed write, and None-value clear
    let mut cap_tables = StringTables::default();
    let mut cap_slots = [None; 1];
    let mut cap_live = ActiveModifiersTable::new(&mut cap_slots);
    let m0 = modifier_write(1, 55, 6, 5);
    create_def(
        &mut cap_tables,
        "ActiveModifiers",
        &[entry("a", &m0), entry("b", &[])],
    )
    .unwrap();
    let table = cap_tables.by_name("ActiveModifiers").unwrap();
    cap_live.observe(table, 0).unwrap();
    let before = cap_live.get(0).unwrap();
    assert!(matches!(
        cap_live.observe(table, 1),
        Err(ActiveModifiersError::Capacity {
            index: 1,
            capacity: 1
        })
    ));

    for val in [Some(&[0x08u8][..]), None] {
        let mut slot = entry("a", b"");
        slot.value = val;
        let data = encode(&[slot], Packing::default());
        let upd_bytes = update_message(0, 1, &data);
        let upd = UpdateStringTable::decode(&upd_bytes).unwrap();
        cap_tables
            .update(&upd, |table, idx| {
                let applied = cap_live.observe(table, idx);
                if val.is_some() {
                    assert!(matches!(applied, Err(ActiveModifiersError::Decode(_))));
                    assert_eq!(cap_live.get(0), Some(before));
                } else {
                    assert!(applied.unwrap().is_none());
                    assert_eq!(cap_live.get(0), None);
                }
            })
            .unwrap();
    }
}

#[test]
fn active_modifiers_empty_slice_clears_slot_and_sync_handles_shrinking_snapshots() {
    let mut tables = StringTables::default();
    let mut slots = [None; 3];
    let mut live = ActiveModifiersTable::new(&mut slots);
    let m0 = modifier_write(ACTIVE as u64, 100, 1, 10);
    let m1 = modifier_write(ACTIVE as u64, 200, 2, 20);
    let m2 = modifier_write(ACTIVE as u64, 300, 3, 30);
    create_def(
        &mut tables,
        "ActiveModifiers",
        &[entry("0", &m0), entry("1", &m1), entry("2", &m2)],
    )
    .unwrap();
    live.sync(&tables).unwrap();
    assert_eq!(live.iter().count(), 3);

    let shrink = string_table_snapshot(&[(
        "ActiveModifiers",
        vec![snapshot_item("0", None), snapshot_item("1", Some(&m1))],
    )]);
    let snap = StringTablesSnapshot::decode(&shrink).unwrap();
    tables.replace_snapshot(&snap, |_, _| {}).unwrap();
    live.sync(&tables).unwrap();
    assert!(live.get(0).is_none() && live.get(2).is_none());
    assert_eq!(live.get(1).unwrap().key.serial_num, 20);

    // Direct observe on Some(&[]) clears slot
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

    // Atomic sync on decode error and capacity overflow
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
fn string_table_name_modifier_userinfo_econ_and_query_port_helpers() {
    let mut tables = StringTables::default();
    for (table, key) in [
        ("EntityNames", "npc_dota_hero_axe"),
        ("UnitNames", "npc_dota_creep_goodguys_melee"),
        ("ModifierNames", "modifier_stunned"),
        ("CooldownNames", "blink_dagger"),
    ] {
        create_def(&mut tables, table, &[entry(key, &[])]).unwrap();
    }
    assert_eq!(tables.entity_name(0), Some("npc_dota_hero_axe"));
    assert_eq!(tables.unit_name(0), Some("npc_dota_creep_goodguys_melee"));
    assert_eq!(tables.modifier_name(0), Some("modifier_stunned"));
    assert_eq!(tables.cooldown_name(0), Some("blink_dagger"));
    assert_eq!(tables.key_str("ModifierNames", 0), Some("modifier_stunned"));
    assert_eq!(tables.entity_name(9), None);

    let mut mod_parts = varints(&[
        (1, 1),
        (2, 100),
        (3, 2),
        (4, 7),
        (5, 0),
        (10, 200),
        (11, 300),
        (43, 42),
    ]);
    mod_parts.push(field_f32(44, 1.5));
    let mod_bytes = message(&mod_parts);
    let mod_entry = ModifierEntry::decode(&mod_bytes).unwrap();
    assert_eq!(
        mod_entry.key(),
        Some(ModifierKey {
            parent_handle: 100,
            index: 2,
            serial_num: 7,
        })
    );
    assert_eq!(mod_entry.name_str(&tables), Some("modifier_stunned"));
    assert_eq!(mod_entry.parent_handle(), Some(Handle::from_raw(100)));
    assert_eq!(mod_entry.caster_handle(), Some(Handle::from_raw(200)));
    assert_eq!(mod_entry.ability_handle(), Some(Handle::from_raw(300)));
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

    // userinfo, EconItems, server_query_info
    let pi = message(&[
        text(1, "Alice"),
        field_fixed64(4, 76_561_198_000_000_001),
        field_varint(3, 7),
        field_varint(5, 0),
    ]);
    create_def(&mut tables, "userinfo", &[entry("0", &pi), entry("1", &[])]).unwrap();
    let alice = tables.player_info(0).unwrap().unwrap();
    fields!(
        alice,
        name = b"Alice".as_slice(),
        steamid = 76_561_198_000_000_001,
        userid = 7
    );
    assert!(tables.player_info(1).is_none());
    assert_eq!(tables.player_infos().count(), 1);

    let econ = message(&varints(&[(1, 555), (4, 1234)]));
    create_def(&mut tables, "EconItems", &[entry("0", &econ)]).unwrap();
    let item = tables.econ_item(0).unwrap().unwrap();
    fields!(item, id = 555, def_index = 1234);
    assert_eq!(tables.econ_items().count(), 1);

    create_def(
        &mut tables,
        "server_query_info",
        &[entry("QueryPort", &27015u32.to_le_bytes())],
    )
    .unwrap();
    assert_eq!(tables.query_port(), Some(27015));
}

#[test]
fn d5_string_table_delta_accepts_exact_max_key_bytes_key() {
    let key_512 = "k".repeat(dotadem::string_tables::MAX_KEY_BYTES);
    let mut tables = StringTables::default();
    create_def(&mut tables, "t", &[entry(&key_512, b"val")]).unwrap();
    assert_eq!(
        tables.by_name("t").unwrap().get(0).unwrap().key,
        key_512.as_bytes()
    );
}

#[test]
fn p3_string_table_create_and_apply_snapshot_are_atomic_on_error() {
    // (1) StringTables::create must NOT fire `on_entry` for earlier entries when a later entry fails.
    let mut tables = StringTables::default();
    let good = entry("a", b"1");
    let bad = Entry {
        index: Index::Skip(5),
        ..entry("bad", b"2")
    };
    let data = encode(&[good.clone(), bad], Packing::default());
    let msg_bytes = create_message("t", 2, &data, Packing::default());
    let mut callbacks = 0usize;
    assert!(
        tables
            .create(&CreateStringTable::decode(&msg_bytes).unwrap(), |_, _| {
                callbacks += 1;
            })
            .is_err()
    );
    assert_eq!(
        callbacks, 0,
        "rolled-back create must not invoke on_entry callbacks"
    );
    assert!(tables.is_empty());

    // (2) StringTables::apply_snapshot must leave table state unchanged if a later entry fails
    // (e.g. snapshot has fewer entries than existing, or mismatched key on entry 1).
    let mut snap_tables = with_entries();
    let bad_snap = string_table_snapshot(&[(
        "t",
        vec![
            snapshot_item("a", Some(b"MUTATED")),
            snapshot_item("WRONG", Some(b"X")),
        ],
    )]);
    assert!(apply_snap(&mut snap_tables, &bad_snap).is_err());
    assert_eq!(
        values(snap_tables.by_name("t").unwrap()),
        [
            Some(b"1".to_vec()),
            Some(b"2".to_vec()),
            Some(b"3".to_vec())
        ],
        "failed apply_snapshot must not partially mutate entry 0"
    );

    let short_snap = string_table_snapshot(&[("t", vec![snapshot_item("a", Some(b"MUTATED"))])]);
    assert!(apply_snap(&mut snap_tables, &short_snap).is_err());
    assert_eq!(
        values(snap_tables.by_name("t").unwrap()),
        [
            Some(b"1".to_vec()),
            Some(b"2".to_vec()),
            Some(b"3".to_vec())
        ],
        "short apply_snapshot must not partially mutate entry 0"
    );

    // (3) Repeated table sections inside one snapshot update both existing and appended entries
    // in O(1), honor total byte limits, and emit callbacks once per final entry.
    let repeated_snap = string_table_snapshot(&[
        (
            "t",
            vec![
                snapshot_item("a", Some(b"A1")),
                snapshot_item("b", Some(b"B1")),
                snapshot_item("c", Some(b"C1")),
                snapshot_item("d", Some(b"D1")),
            ],
        ),
        (
            "t",
            vec![
                snapshot_item("a", Some(b"A2")),
                snapshot_item("b", None),
                snapshot_item("c", Some(b"C2")),
                snapshot_item("d", Some(b"D2")),
            ],
        ),
    ]);
    let mut seen_indices = Vec::new();
    let decoded = StringTablesSnapshot::decode(&repeated_snap).unwrap();
    snap_tables
        .apply_snapshot(&decoded, |_, idx| seen_indices.push(idx))
        .unwrap();
    assert_eq!(
        values(snap_tables.by_name("t").unwrap()),
        [
            Some(b"A2".to_vec()),
            None,
            Some(b"C2".to_vec()),
            Some(b"D2".to_vec()),
        ]
    );
    assert_eq!(seen_indices, vec![0, 1, 2, 3]);
}

#[test]
fn r2_p1_4_apply_snapshot_clears_existing_value_and_modifier_on_none_data() {
    let mut tables = StringTables::default();
    let mut slots = [None; 4];
    let mut live = ActiveModifiersTable::new(&mut slots);
    let m0 = modifier_write(ACTIVE as u64, 100, 1, 10);
    let m1 = modifier_write(ACTIVE as u64, 200, 2, 20);
    create_def(
        &mut tables,
        "ActiveModifiers",
        &[entry("0", &m0), entry("1", &m1)],
    )
    .unwrap();
    live.sync(&tables).unwrap();
    assert_eq!(live.get(0).map(|m| m.key.serial_num), Some(10));
    assert_eq!(live.get(1).map(|m| m.key.serial_num), Some(20));

    // Mid-match DEM_StringTables snapshot where slot 0 has absent `data` (None).
    let snap_bytes = string_table_snapshot(&[(
        "ActiveModifiers",
        vec![snapshot_item("0", None), snapshot_item("1", Some(&m1))],
    )]);
    let snap = StringTablesSnapshot::decode(&snap_bytes).unwrap();
    tables
        .apply_snapshot(&snap, |table, idx| {
            live.observe(table, idx).unwrap();
        })
        .unwrap();

    assert_eq!(
        tables
            .by_name("ActiveModifiers")
            .unwrap()
            .get(0)
            .unwrap()
            .value,
        None,
        "apply_snapshot with data=None must clear existing value instead of keeping zombie data"
    );
    assert_eq!(
        live.get(0),
        None,
        "zombie modifier must be cleared when snapshot omits entry data"
    );
    assert_eq!(live.get(1).map(|m| m.key.serial_num), Some(20));

    // Byte reclamation & atomic rollback: clearing a large value reclaims budget, while a failing
    // later item leaves earlier entries untouched.
    let mut tight = StringTables::new(Limits {
        max_string_tables_bytes: 256,
        ..Limits::DEFAULT
    });
    let payload_a = vec![b'A'; 100];
    let payload_b = vec![b'B'; 100];
    create_def(&mut tight, "t", &[entry("0", &payload_a), entry("1", b"")]).unwrap();
    let bad_snap = string_table_snapshot(&[(
        "t",
        vec![snapshot_item("0", None), snapshot_item("WRONG", None)],
    )]);
    assert!(apply_snap(&mut tight, &bad_snap).is_err());
    assert_eq!(
        tight.by_name("t").unwrap().get(0).unwrap().value,
        Some(payload_a.as_slice()),
        "failed apply_snapshot must not clear earlier entry"
    );
    let reclaim_snap = string_table_snapshot(&[(
        "t",
        vec![
            snapshot_item("0", None),
            snapshot_item("1", Some(&payload_b)),
        ],
    )]);
    apply_snap(&mut tight, &reclaim_snap).unwrap();
    assert_eq!(tight.by_name("t").unwrap().get(0).unwrap().value, None);
    assert_eq!(
        tight.by_name("t").unwrap().get(1).unwrap().value,
        Some(payload_b.as_slice())
    );

    // Duplicate table in a single snapshot cycling Some -> None -> Some -> None keeps byte
    // accounting exact across both existing and appended entries.
    let payload_c = vec![b'C'; 20];
    let cycle_snap = string_table_snapshot(&[
        (
            "t",
            vec![
                snapshot_item("0", Some(&payload_c)),
                snapshot_item("1", None),
                snapshot_item("2", Some(&payload_c)),
            ],
        ),
        (
            "t",
            vec![
                snapshot_item("0", None),
                snapshot_item("1", Some(&payload_c)),
                snapshot_item("2", None),
            ],
        ),
        (
            "t",
            vec![
                snapshot_item("0", None),
                snapshot_item("1", None),
                snapshot_item("2", Some(&payload_c)),
            ],
        ),
    ]);
    apply_snap(&mut tight, &cycle_snap).unwrap();
    assert_eq!(
        values(tight.by_name("t").unwrap()),
        [None, None, Some(payload_c)]
    );
}

#[test]
fn r2_p2_7_active_modifiers_handles_slot_4215_and_enforces_limit() {
    let mut tables = StringTables::default();
    let m_last = modifier_write(ACTIVE as u64, 900, 3, 4215);
    let mut entries = Vec::with_capacity(4216);
    for _ in 0..4215usize {
        entries.push(entry("", b""));
    }
    entries.push(entry("4215", &m_last));
    create_def(&mut tables, "ActiveModifiers", &entries).unwrap();
    let table = tables.by_name("ActiveModifiers").unwrap();

    // Dynamic storage under Limits::DEFAULT handles 103-min match slot 4215 cleanly.
    let mut live = ActiveModifiersTable::with_limits(Limits::DEFAULT);
    live.observe(table, 4215).unwrap();
    assert_eq!(live.get(4215).map(|m| m.key.serial_num), Some(4215));
    assert_eq!(live.iter().count(), 1);

    // sync() rebuilds across >4096 slots cleanly.
    let mut synced = ActiveModifiersTable::owned();
    synced.sync(&tables).unwrap();
    assert_eq!(synced.get(4215).map(|m| m.key.serial_num), Some(4215));

    // Tight Limits::max_string_table_entries is strictly enforced and atomic.
    let mut tight = ActiveModifiersTable::with_limits(Limits {
        max_string_table_entries: 4096,
        ..Limits::DEFAULT
    });
    assert!(matches!(
        tight.observe(table, 4215),
        Err(ActiveModifiersError::Capacity {
            index: 4215,
            capacity: 4096
        })
    ));
    assert!(matches!(
        tight.sync(&tables),
        Err(ActiveModifiersError::Capacity {
            index: 4096,
            capacity: 4096
        })
    ));
}

#[test]
fn replacement_reclaims_exact_old_cost_and_commits_last_snapshot_for_a_table() {
    let limits = Limits {
        max_string_tables_bytes: 73,
        ..Limits::DEFAULT
    };
    let mut tables = StringTables::new(limits);
    create_def(&mut tables, "t", &[entry("ab", b"123456")]).unwrap();

    let replacement = string_table_snapshot(&[
        ("t", vec![snapshot_item("a", Some(b"w"))]),
        ("t", vec![snapshot_item("xyz", Some(b"12345"))]),
    ]);
    let mut writes = Vec::new();
    tables
        .replace_snapshot(
            &StringTablesSnapshot::decode(&replacement).unwrap(),
            |table, index| {
                writes.push((index, table.key_str(index).unwrap().to_owned()));
            },
        )
        .unwrap();
    assert_eq!(writes, [(0, "xyz".to_owned())]);
    assert_eq!(
        tables.get(0).unwrap().value_of(b"xyz"),
        Some(b"12345".as_slice())
    );
    assert_eq!(tables.get(0).unwrap().index_of(b"ab"), None);

    let over = string_table_snapshot(&[("t", vec![snapshot_item("xyz", Some(b"123456"))])]);
    let error = tables
        .replace_snapshot(&StringTablesSnapshot::decode(&over).unwrap(), |_, _| {
            panic!("failed snapshot must not notify entry listeners");
        })
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "string table \"t\": bytes in all string tables exceed the limit of 73"
    );
    assert_eq!(
        tables.get(0).unwrap().value_of(b"xyz"),
        Some(b"12345".as_slice())
    );
}

#[test]
fn fixed_zero_bit_values_are_present_and_table_id_at_count_is_rejected() {
    let packing = Packing {
        fixed_bits: Some(0),
        ..Packing::default()
    };
    let mut tables = StringTables::default();
    create(&mut tables, "t", &[entry("a", b"")], packing).unwrap();
    let table = tables.get(0).unwrap();
    assert!(table.user_data_fixed_size());
    assert_eq!(table.user_data_size_bits(), 0);
    assert_eq!(table.get(0).unwrap().value, Some(b"".as_slice()));

    assert_eq!(
        update_def(&mut tables, 1, &[]).unwrap_err(),
        "string table id 1: there is no string table with id 1, only 1 exist"
    );
}

#[test]
fn rejected_create_refunds_bytes_before_retrying_at_the_exact_limit() {
    let mut tables = StringTables::new(Limits {
        max_string_tables_bytes: 74,
        ..Limits::DEFAULT
    });
    let good = entry("ab", b"1234567");
    let bad = Entry {
        index: Index::Skip(3),
        ..entry("unused", b"")
    };
    assert!(create_def(&mut tables, "t", &[good.clone(), bad]).is_err());
    assert!(tables.is_empty());

    create_def(&mut tables, "t", &[good]).unwrap();
    update_def(&mut tables, 0, &[entry("ab", b"abcdefg")]).unwrap();
    assert_eq!(
        tables.get(0).unwrap().value_of(b"ab"),
        Some(b"abcdefg".as_slice())
    );
}

#[test]
fn merged_snapshot_uses_exact_replacement_and_removal_byte_costs() {
    let mut tables = StringTables::new(Limits {
        max_string_tables_bytes: 75,
        ..Limits::DEFAULT
    });
    create_def(&mut tables, "t", &[entry("ab", b"12345678")]).unwrap();
    let replaced = string_table_snapshot(&[("t", vec![snapshot_item("ab", Some(b"abcdefgh"))])]);
    assert_eq!(
        apply_snap(&mut tables, &replaced).unwrap(),
        [("t".to_owned(), 0)]
    );

    let cleared = string_table_snapshot(&[("t", vec![snapshot_item("ab", None)])]);
    assert_eq!(
        apply_snap(&mut tables, &cleared).unwrap(),
        [("t".to_owned(), 0)]
    );
    assert_eq!(tables.get(0).unwrap().get(0).unwrap().value, None);
    assert_eq!(
        create_def(&mut tables, "overflow!", &[]).unwrap_err(),
        "string table \"overflow!\": bytes in all string tables exceed the limit of 75"
    );
    create_def(&mut tables, "exactfit", &[]).unwrap();
}

#[test]
fn snapshots_and_names_accept_exact_bounds_and_overlong_utf8_has_valid_context() {
    let mut tables = StringTables::new(Limits {
        max_string_table_value_bytes: 4,
        ..Limits::DEFAULT
    });
    let name = "n".repeat(dotadem::string_tables::MAX_TABLE_NAME_BYTES);
    let key = "k".repeat(dotadem::string_tables::MAX_KEY_BYTES);
    create_def(&mut tables, &name, &[]).unwrap();
    let snapshot = string_table_snapshot(&[(&name, vec![snapshot_item(&key, Some(b"abcd"))])]);
    assert_eq!(
        apply_snap(&mut tables, &snapshot).unwrap(),
        [(name.clone(), 0)]
    );
    assert_eq!(
        tables.by_name(&name).unwrap().value_of(key.as_bytes()),
        Some(b"abcd".as_slice())
    );

    let prefix = "a".repeat(63);
    let overlong = format!("{prefix}€{}", "b".repeat(200));
    let error = create_def(&mut tables, &overlong, &[]).unwrap_err();
    assert!(
        error.starts_with(&format!("string table \"{prefix}\"...: ")),
        "{error}"
    );
    assert!(
        error.ends_with("bytes in a table name exceed the limit of 256"),
        "{error}"
    );
}

#[test]
fn repeated_merge_refunds_payload_of_an_entry_appended_earlier_in_the_snapshot() {
    let mut tables = StringTables::new(Limits {
        max_string_tables_bytes: 75,
        ..Limits::DEFAULT
    });
    create_def(&mut tables, "t", &[]).unwrap();
    let snapshot = string_table_snapshot(&[
        ("t", vec![snapshot_item("ab", Some(b"12345678"))]),
        ("t", vec![snapshot_item("ab", Some(b"abcdefgh"))]),
        ("t", vec![snapshot_item("ab", None)]),
    ]);
    assert_eq!(
        apply_snap(&mut tables, &snapshot).unwrap(),
        [("t".to_owned(), 0)]
    );
    assert_eq!(tables.get(0).unwrap().get(0).unwrap().value, None);
    create_def(&mut tables, "exactfit", &[]).unwrap();
}

#[test]
fn replacement_budget_includes_other_tables_and_the_replaced_table_name() {
    let mut tables = StringTables::new(Limits {
        max_string_tables_bytes: 80,
        ..Limits::DEFAULT
    });
    create_def(&mut tables, "source", &[entry("ab", b"123456")]).unwrap();
    create_def(&mut tables, "xx", &[]).unwrap();

    let over = string_table_snapshot(&[("source", vec![snapshot_item("xyz", Some(b"123456"))])]);
    let error = tables
        .replace_snapshot(&StringTablesSnapshot::decode(&over).unwrap(), |_, _| {
            panic!("failed replacement must not notify observers");
        })
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "string table \"source\": bytes in all string tables exceed the limit of 80"
    );
    assert_eq!(
        tables.get(0).unwrap().value_of(b"ab"),
        Some(b"123456".as_slice())
    );
    assert_eq!(tables.get(1).unwrap().name(), "xx");
}
