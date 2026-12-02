//! The string tables of a game: named lists of keys with optional binary values that the server
//! creates, updates and clears while the match runs, and snapshots in the demo's own frame.
//! [`StringTables`] is the state machine a sequential reader feeds with those messages.
//!
//! The entries of a message are packed in a bit stream: an incremental index, an optional key
//! that may reuse the start of one of the last 32 keys, and an optional value of fixed or
//! variable size, which a flag of the table may mark as Snappy-compressed.
//!
//! A table keeps the entries in index order and never removes one. After an error a message may
//! be half applied: the state is to be dropped, not read on.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::bits::BitReader;
use crate::error::Fault;
use crate::limits::Limits;
use crate::message::demo::StringTablesSnapshot;
use crate::message::match_data::EconItem;
use crate::message::net::{CreateStringTable, PlayerInfo, UpdateStringTable};
use crate::message::{DemoMessage, Message, MessageError};
use crate::snappy;

/// The longest key a message can carry, as the game limits it.
pub const MAX_KEY_BYTES: usize = 512;
/// The longest table name accepted when creating or applying a string table.
pub const MAX_TABLE_NAME_BYTES: usize = 256;
/// How many keys back an entry can reuse the start of.
const KEY_HISTORY_SIZE: usize = 32;
const KEY_HISTORY_BITS: u32 = 5;
/// The bit of a table's flags that says values of variable size may be compressed.
const COMPRESSED_VALUES_FLAG: i32 = 1;
/// The bits of a value's size field when the table does not use varint bit counts.
const VALUE_SIZE_BITS: u32 = 17;
/// What an entry costs besides its key and value, for [`Limits::max_string_tables_bytes`].
const ENTRY_OVERHEAD_BYTES: usize = 64;

/// Why a string table message could not be applied: which table, which entry of the message and
/// bit of its data, and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct StringTableError {
    /// The table: its name in quotes, or `id N` when the message names it by id and it does not exist.
    pub table: String,
    /// The index of the entry in the message, from 0, when the fault is in one.
    pub entry: Option<usize>,
    /// The bit of the message's data where the entry starts.
    pub bit: Option<u64>,
    /// What is wrong.
    pub fault: Fault,
}

impl std::fmt::Display for StringTableError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "string table {}", self.table)?;
        if let (Some(entry), Some(bit)) = (self.entry, self.bit) {
            write!(formatter, ", entry {entry} at bit {bit}")?;
        }
        write!(formatter, ": {}", self.fault)
    }
}

impl std::error::Error for StringTableError {}

impl StringTableError {
    fn new(table: impl Into<String>, fault: Fault) -> Self {
        Self {
            table: table.into(),
            entry: None,
            bit: None,
            fault,
        }
    }
}

/// An entry of a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    /// The index in the table.
    pub index: usize,
    /// The key: bytes, usually ASCII.
    pub key: &'a [u8],
    /// The value, if the entry has one.
    pub value: Option<&'a [u8]>,
}

#[derive(Clone, Debug)]
struct Stored {
    key: Box<[u8]>,
    value: Option<Box<[u8]>>,
    revision: u64,
}

impl Stored {
    fn cost(&self) -> usize {
        ENTRY_OVERHEAD_BYTES + self.key.len() + self.value.as_ref().map_or(0, |value| value.len())
    }
}

/// One string table.
#[derive(Clone, Debug)]
pub struct Table {
    name: Box<str>,
    user_data_fixed_size: bool,
    user_data_size: i32,
    user_data_size_bits: i32,
    flags: i32,
    varint_bit_counts: bool,
    entries: Vec<Stored>,
    first_index_of: HashMap<Box<[u8]>, usize>,
}

impl Table {
    /// The table's name, like `instancebaseline`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether every value has the same size.
    #[must_use]
    pub fn user_data_fixed_size(&self) -> bool {
        self.user_data_fixed_size
    }

    /// The size of a fixed-size value in bytes, as the table was created with.
    #[must_use]
    pub fn user_data_size(&self) -> i32 {
        self.user_data_size
    }

    /// The size of a fixed-size value in bits, as the table was created with.
    #[must_use]
    pub fn user_data_size_bits(&self) -> i32 {
        self.user_data_size_bits
    }

    /// The flags the table was created with.
    #[must_use]
    pub fn flags(&self) -> i32 {
        self.flags
    }

    /// Whether the size of a variable-size value is a ubitvar (otherwise 17 bits).
    #[must_use]
    pub fn uses_varint_bit_counts(&self) -> bool {
        self.varint_bit_counts
    }

    /// How many entries the table has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the table has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The entry at `index`.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<Entry<'_>> {
        let stored = self.entries.get(index)?;
        Some(Entry {
            index,
            key: &stored.key,
            value: stored.value.as_deref(),
        })
    }

    /// The key of the entry at `index` as UTF-8, if the entry exists and its key is valid UTF-8.
    #[must_use]
    pub fn key_str(&self, index: usize) -> Option<&str> {
        std::str::from_utf8(self.get(index)?.key).ok()
    }

    /// The entries in index order.
    pub fn entries(&self) -> impl ExactSizeIterator<Item = Entry<'_>> {
        self.entries
            .iter()
            .enumerate()
            .map(|(index, stored)| Entry {
                index,
                key: &stored.key,
                value: stored.value.as_deref(),
            })
    }

    /// The index of the first entry with `key`.
    #[must_use]
    pub fn index_of(&self, key: &[u8]) -> Option<usize> {
        self.first_index_of.get(key).copied()
    }

    /// The value of the first entry with `key`, if it has one.
    #[must_use]
    pub fn value_of(&self, key: &[u8]) -> Option<&[u8]> {
        self.get(self.index_of(key)?)?.value
    }

    /// The value and monotonic revision of the entry at `index`.
    pub(crate) fn value_and_revision(&self, index: usize) -> Option<(Option<&[u8]>, u64)> {
        let stored = self.entries.get(index)?;
        Some((stored.value.as_deref(), stored.revision))
    }
}

/// The string tables of one match, by creation order (the id an update names) and by name.
#[derive(Clone, Debug)]
pub struct StringTables {
    tables: Vec<Table>,
    limits: Limits,
    stored_bytes: usize,
    generation: u64,
    revision: u64,
}

impl Default for StringTables {
    fn default() -> Self {
        Self::new(Limits::DEFAULT)
    }
}

impl StringTables {
    /// No tables, under `limits`.
    #[must_use]
    pub fn new(limits: Limits) -> Self {
        Self {
            tables: Vec::new(),
            limits,
            stored_bytes: 0,
            generation: 0,
            revision: 0,
        }
    }

    /// Monotonic counter incremented on every [`clear`](Self::clear), so caches keyed on table
    /// entries can invalidate cleanly.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// How many tables exist.
    #[must_use]
    pub fn len(&self) -> usize {
        self.tables.len()
    }

    /// Whether no table exists.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tables.is_empty()
    }

    /// The table with `id`: the number of tables created before it since the last clearing.
    #[must_use]
    pub fn get(&self, id: usize) -> Option<&Table> {
        self.tables.get(id)
    }

    /// The table called `name`.
    #[must_use]
    pub fn by_name(&self, name: &str) -> Option<&Table> {
        self.tables.iter().find(|table| &*table.name == name)
    }

    /// The tables in id order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Table> {
        self.tables.iter()
    }

    /// The value of the `instancebaseline` entry of class `class_id`: a serialized default state.
    #[must_use]
    pub fn instance_baseline(&self, class_id: u32) -> Option<&[u8]> {
        self.by_name("instancebaseline")?
            .value_of(class_id.to_string().as_bytes())
    }

    /// The UTF-8 key of entry `index` in the table named `table`.
    #[must_use]
    pub fn key_str(&self, table: &str, index: usize) -> Option<&str> {
        self.by_name(table)?.key_str(index)
    }

    /// Resolves an entity name index against the `"EntityNames"` string table.
    #[must_use]
    pub fn entity_name(&self, index: usize) -> Option<&str> {
        self.key_str("EntityNames", index)
    }

    /// Resolves a unit name index against the `"UnitNames"` string table.
    #[must_use]
    pub fn unit_name(&self, index: usize) -> Option<&str> {
        self.key_str("UnitNames", index)
    }

    /// Resolves a modifier name index against the `"ModifierNames"` string table.
    #[must_use]
    pub fn modifier_name(&self, index: usize) -> Option<&str> {
        self.key_str("ModifierNames", index)
    }

    /// Resolves a shared cooldown name index against the `"CooldownNames"` string table.
    #[must_use]
    pub fn cooldown_name(&self, index: usize) -> Option<&str> {
        self.key_str("CooldownNames", index)
    }

    fn decode_entry<'a, T>(
        &'a self,
        table: &str,
        index: usize,
        decode: fn(&'a [u8]) -> Result<T, MessageError>,
    ) -> Option<Result<T, MessageError>> {
        let bytes = self
            .by_name(table)?
            .get(index)?
            .value
            .filter(|b| !b.is_empty())?;
        Some(decode(bytes))
    }

    fn decode_entries<'a, T: 'a>(
        &'a self,
        table: &str,
        decode: fn(&'a [u8]) -> Result<T, MessageError>,
    ) -> impl Iterator<Item = (usize, Result<T, MessageError>)> + 'a {
        self.by_name(table)
            .into_iter()
            .flat_map(Table::entries)
            .filter_map(move |entry| {
                let bytes = entry.value.filter(|b| !b.is_empty())?;
                Some((entry.index, decode(bytes)))
            })
    }

    /// Decodes a `"userinfo"` string-table slot as [`PlayerInfo`] (`CMsgPlayerInfo`).
    /// Returns `None` if the table or slot is absent or carries no payload bytes.
    pub fn player_info(&self, index: usize) -> Option<Result<PlayerInfo<'_>, MessageError>> {
        self.decode_entry("userinfo", index, PlayerInfo::decode)
    }

    /// Iterates non-empty `"userinfo"` entries as `(slot_index, Result<PlayerInfo, MessageError>)`.
    pub fn player_infos(
        &self,
    ) -> impl Iterator<Item = (usize, Result<PlayerInfo<'_>, MessageError>)> + '_ {
        self.decode_entries("userinfo", PlayerInfo::decode)
    }

    /// Decodes an `"EconItems"` string-table slot as [`EconItem`] (`CSOEconItem`).
    /// Returns `None` if the table or slot is absent or carries no payload bytes.
    pub fn econ_item(&self, index: usize) -> Option<Result<EconItem<'_>, MessageError>> {
        self.decode_entry("EconItems", index, EconItem::decode)
    }

    /// Iterates non-empty `"EconItems"` entries as `(slot_index, Result<EconItem, MessageError>)`.
    pub fn econ_items(
        &self,
    ) -> impl Iterator<Item = (usize, Result<EconItem<'_>, MessageError>)> + '_ {
        self.decode_entries("EconItems", EconItem::decode)
    }

    /// Reads the server's query port (`"QueryPort"`) from the `"server_query_info"` string table,
    /// when present as a 4-byte little-endian unsigned integer.
    #[must_use]
    pub fn query_port(&self) -> Option<u32> {
        let value = self.by_name("server_query_info")?.value_of(b"QueryPort")?;
        let bytes: [u8; 4] = value.try_into().ok()?;
        Some(u32::from_le_bytes(bytes))
    }

    /// Drops every table (`svc_ClearAllStringTables`); the next one created has id 0.
    pub fn clear(&mut self) {
        self.tables.clear();
        self.stored_bytes = 0;
        self.generation = self.generation.wrapping_add(1);
    }

    /// Applies a decoded frame: a string table snapshot is applied, any other frame is not
    /// about string tables and gives `false`.
    ///
    /// # Errors
    ///
    /// As [`StringTables::apply_snapshot`].
    pub fn apply_frame(
        &mut self,
        frame: &DemoMessage<'_>,
        on_entry: impl FnMut(&Table, usize),
    ) -> Result<bool, StringTableError> {
        let DemoMessage::StringTables(snapshot) = frame else {
            return Ok(false);
        };
        self.apply_snapshot(snapshot, on_entry)?;
        Ok(true)
    }

    /// Replaces the contents of every existing table named in `snapshot` (`DEM_StringTables` or
    /// `DEM_FullPacket.string_table`) with the snapshot's entries, supporting both forward and
    /// backward seeks where a table may shrink or rename entries. Tables named by `snapshot` that
    /// do not exist in `self` are skipped, and existing tables not named by `snapshot` are kept.
    ///
    /// Staged before committing: on error, all tables, byte accounting, and generation remain
    /// unchanged. On success, increments the table generation so downstream baseline caches
    /// invalidate, then calls `on_entry` for every entry of every replaced table in snapshot
    /// order.
    ///
    /// # Errors
    ///
    /// When the snapshot protobuf is malformed or any table name, key, value, entry count, or
    /// aggregate byte count exceeds [`Limits`].
    pub fn replace_snapshot(
        &mut self,
        snapshot: &StringTablesSnapshot<'_>,
        mut on_entry: impl FnMut(&Table, usize),
    ) -> Result<(), StringTableError> {
        struct StagedTable {
            entries: Vec<Stored>,
            first_index_of: HashMap<Box<[u8]>, usize>,
            cost: usize,
        }

        let mut staged: Vec<Option<StagedTable>> = std::iter::repeat_with(|| None)
            .take(self.tables.len())
            .collect();
        let mut order: Vec<usize> = Vec::new();
        let mut next_stored_bytes = self.stored_bytes;
        let mut next_revision = self.revision;
        let value_limit = self.limits.max_string_table_value_bytes;
        let entry_limit = self.limits.max_string_table_entries;
        let total_limit = self.limits.max_string_tables_bytes;

        for snapshot_table in snapshot.tables() {
            let snapshot_table = snapshot_table.map_err(snapshot_error)?;
            let name = snapshot_table.table_name.unwrap_or_default();
            check_table_name(name)?;
            let Some(id) = self.tables.iter().position(|table| &*table.name == name) else {
                continue;
            };
            let table_label = format!("{:?}", self.tables[id].name);
            let fail = |fault| StringTableError::new(table_label.clone(), fault);

            let prev_cost = match &staged[id] {
                Some(prev) => prev.cost,
                None => self.tables[id].entries.iter().map(Stored::cost).sum(),
            };
            let base_bytes = next_stored_bytes - prev_cost;
            let mut entries = Vec::new();
            let mut first_index_of = HashMap::new();
            let mut table_cost = 0usize;

            for item in snapshot_table.items() {
                let item = item.map_err(snapshot_error)?;
                if entries.len() >= entry_limit {
                    return Err(fail(limit_err("entries in a table", entry_limit)));
                }
                let key = item.str.unwrap_or_default();
                let data = item.data.unwrap_or_default();
                check_item_bounds(key, Some(data), value_limit).map_err(fail)?;
                let item_cost = entry_cost(key.len(), data.len(), total_limit).map_err(fail)?;
                table_cost = table_cost
                    .checked_add(item_cost)
                    .filter(|&cost| {
                        base_bytes
                            .checked_add(cost)
                            .is_some_and(|t| t <= total_limit)
                    })
                    .ok_or_else(|| fail(limit_err("bytes in all string tables", total_limit)))?;

                next_revision = next_revision.wrapping_add(1);
                let index = entries.len();
                let key_box: Box<[u8]> = key.into();
                first_index_of.entry(key_box.clone()).or_insert(index);
                entries.push(Stored {
                    key: key_box,
                    value: Some(data.into()),
                    revision: next_revision,
                });
            }

            next_stored_bytes = base_bytes + table_cost;
            if staged[id].is_none() {
                order.push(id);
            }
            staged[id] = Some(StagedTable {
                entries,
                first_index_of,
                cost: table_cost,
            });
        }

        if !order.is_empty() {
            for &id in &order {
                let replacement = staged[id].take().expect("staged table exists");
                self.tables[id].entries = replacement.entries;
                self.tables[id].first_index_of = replacement.first_index_of;
            }
            self.stored_bytes = next_stored_bytes;
            self.revision = next_revision;
            self.generation = self.generation.wrapping_add(1);
            for id in order {
                for index in 0..self.tables[id].entries.len() {
                    on_entry(&self.tables[id], index);
                }
            }
        }
        Ok(())
    }

    /// Applies a decoded net message if it is about string tables (creation, update, clearing),
    /// and gives `false` for any other.
    ///
    /// # Errors
    ///
    /// As the method of the message.
    pub fn apply_message(
        &mut self,
        message: &Message<'_>,
        on_entry: impl FnMut(&Table, usize),
    ) -> Result<bool, StringTableError> {
        match message {
            Message::CreateStringTable(create) => self.create(create, on_entry)?,
            Message::UpdateStringTable(update) => self.update(update, on_entry)?,
            Message::ClearAllStringTables(_) => self.clear(),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Creates the table `message` describes, as the next id, with the entries it brings.
    /// `on_entry` is called with the table and the index of every entry, in message order, as it
    /// is stored.
    ///
    /// # Errors
    ///
    /// When the table exists or one of the limits is exceeded, the data is not Snappy or does
    /// not have the size the message declares, or an entry is malformed. The table is not
    /// created then.
    pub fn create(
        &mut self,
        message: &CreateStringTable<'_>,
        mut on_entry: impl FnMut(&Table, usize),
    ) -> Result<(), StringTableError> {
        let name = message.name.unwrap_or_default();
        check_table_name(name)?;
        let fail = |fault| StringTableError::new(format_table_name(name), fault);
        let next_bytes = self
            .stored_bytes
            .checked_add(name.len())
            .filter(|&total| total <= self.limits.max_string_tables_bytes)
            .ok_or_else(|| {
                fail(limit_err(
                    "bytes in all string tables",
                    self.limits.max_string_tables_bytes,
                ))
            })?;
        let (table, data, count) = self.prepare(message).map_err(fail)?;
        let prev_revision = self.revision;
        self.stored_bytes = next_bytes;
        self.tables.push(table);
        let id = self.tables.len() - 1;
        let mut written = Vec::with_capacity(count.min(data.len().saturating_mul(3)));
        let result = self.decode(id, &data, count, |_, index| written.push(index));
        if result.is_err() {
            let table = self.tables.pop().expect("the table was pushed above");
            let entry_bytes: usize = table.entries.iter().map(Stored::cost).sum();
            self.stored_bytes -= table.name.len() + entry_bytes;
            self.revision = prev_revision;
            return result;
        }
        let table = &self.tables[id];
        for index in written {
            on_entry(table, index);
        }
        Ok(())
    }

    /// The new table, its data decompressed and its entry count, after the checks that need no
    /// entry.
    fn prepare<'m>(
        &self,
        message: &CreateStringTable<'m>,
    ) -> Result<(Table, Cow<'m, [u8]>, usize), Fault> {
        let name = message.name.unwrap_or_default();
        if self.tables.len() >= self.limits.max_string_tables {
            return Err(limit_err("string tables", self.limits.max_string_tables));
        }
        if self.by_name(name).is_some() {
            return Err(Fault::StringTableDuplicate { name: name.into() });
        }
        let count = self.count(message.num_entries, "num_entries")?;
        let fixed = message.user_data_fixed_size.unwrap_or(false);
        let size_bits = message.user_data_size_bits.unwrap_or(0);
        if fixed && size_bits < 0 {
            return Err(Fault::StringTableNegative {
                what: "user_data_size_bits",
                value: size_bits,
            });
        }
        let stored = message.string_data.unwrap_or_default();
        let data = if message.data_compressed.unwrap_or(false) {
            let data = snappy::decompress(stored, self.limits.max_decompressed_bytes)?;
            let declared = message.uncompressed_size;
            if declared.is_some_and(|declared| usize::try_from(declared) != Ok(data.len())) {
                return Err(Fault::StringTableSize {
                    declared: declared.unwrap_or_default(),
                    actual: data.len(),
                });
            }
            Cow::Owned(data)
        } else {
            Cow::Borrowed(stored)
        };
        let table = Table {
            name: name.into(),
            user_data_fixed_size: fixed,
            user_data_size: message.user_data_size.unwrap_or(0),
            user_data_size_bits: size_bits,
            flags: message.flags.unwrap_or(0),
            varint_bit_counts: message.using_varint_bitcounts.unwrap_or(false),
            entries: Vec::new(),
            first_index_of: HashMap::new(),
        };
        Ok((table, data, count))
    }

    /// A count from a message: not negative and within the entry limit.
    fn count(&self, value: Option<i32>, what: &'static str) -> Result<usize, Fault> {
        let value = value.unwrap_or(0);
        let count =
            usize::try_from(value).map_err(|_| Fault::StringTableNegative { what, value })?;
        if count > self.limits.max_string_table_entries {
            return Err(limit_err(
                "entries in a message",
                self.limits.max_string_table_entries,
            ));
        }
        Ok(count)
    }

    /// Applies the changes `message` brings to the table it names by id. `on_entry` is called
    /// with the table and the index of every entry, in message order, as it is stored.
    ///
    /// # Errors
    ///
    /// When no table has the id, a limit is exceeded or an entry is malformed. Entries before the
    /// malformed one stay applied.
    pub fn update(
        &mut self,
        message: &UpdateStringTable<'_>,
        on_entry: impl FnMut(&Table, usize),
    ) -> Result<(), StringTableError> {
        let sent = message.table_id.unwrap_or(0);
        let Some(id) = usize::try_from(sent)
            .ok()
            .filter(|&id| id < self.tables.len())
        else {
            return Err(StringTableError::new(
                format!("id {sent}"),
                Fault::StringTableUnknown {
                    id: sent,
                    tables: self.tables.len(),
                },
            ));
        };
        let count = self
            .count(message.num_changed_entries, "num_changed_entries")
            .map_err(|fault| StringTableError::new(format!("{:?}", self.tables[id].name), fault))?;
        self.decode(id, message.string_data.unwrap_or_default(), count, on_entry)
    }

    /// Applies a snapshot of the tables (`DEM_StringTables`) to the tables of the same name:
    /// every item replaces the stored value (clearing it to `None` when `item.data` is absent so
    /// removed entries never leave stale data behind), entries the table lacks are appended, and
    /// tables it names that do not exist are skipped. Staged before committing: on error, all
    /// tables and byte accounting remain unchanged. On success, `on_entry` is called for every
    /// entry of every table it covered, in table and index order.
    ///
    /// # Errors
    ///
    /// When the snapshot of a table has fewer entries than the table, names an entry under
    /// another key than the table has it, or a limit is exceeded.
    pub fn apply_snapshot(
        &mut self,
        snapshot: &StringTablesSnapshot<'_>,
        mut on_entry: impl FnMut(&Table, usize),
    ) -> Result<(), StringTableError> {
        struct StagedValue {
            data: Option<Box<[u8]>>,
            revision: u64,
        }
        struct StagedMerge {
            replacements: HashMap<usize, StagedValue>,
            appends: Vec<Stored>,
        }

        let mut staged: Vec<Option<StagedMerge>> = std::iter::repeat_with(|| None)
            .take(self.tables.len())
            .collect();
        let mut order: Vec<usize> = Vec::new();
        let mut next_stored_bytes = self.stored_bytes;
        let mut next_revision = self.revision;
        let value_limit = self.limits.max_string_table_value_bytes;
        let entry_limit = self.limits.max_string_table_entries;
        let total_limit = self.limits.max_string_tables_bytes;

        for snapshot_table in snapshot.tables() {
            let snapshot_table = snapshot_table.map_err(snapshot_error)?;
            let name = snapshot_table.table_name.unwrap_or_default();
            check_table_name(name)?;
            let Some(id) = self.tables.iter().position(|table| &*table.name == name) else {
                continue;
            };
            let table_label = format!("{:?}", self.tables[id].name);
            let fail = |fault| StringTableError::new(table_label.clone(), fault);
            let base_entries = &self.tables[id].entries;
            let base_len = base_entries.len();
            let is_first = staged[id].is_none();
            let entry_stage = staged[id].get_or_insert_with(|| StagedMerge {
                replacements: HashMap::new(),
                appends: Vec::new(),
            });
            let existing = base_len + entry_stage.appends.len();
            let mut seen = 0usize;

            for item in snapshot_table.items() {
                let item = item.map_err(snapshot_error)?;
                let key = item.str.unwrap_or_default();
                check_item_bounds(key, item.data, value_limit).map_err(fail)?;
                if seen < base_len {
                    let kept = &base_entries[seen].key;
                    if key != &**kept {
                        return Err(fail(Fault::StringTableKey {
                            index: seen,
                            sent: String::from_utf8_lossy(key).into_owned(),
                            kept: String::from_utf8_lossy(kept).into_owned(),
                        }));
                    }
                    match item.data {
                        Some(data) => {
                            let prev_len = entry_stage
                                .replacements
                                .get(&seen)
                                .map(|staged| staged.data.as_ref().map_or(0, |b| b.len()))
                                .unwrap_or_else(|| {
                                    base_entries[seen].value.as_ref().map_or(0, |v| v.len())
                                });
                            next_stored_bytes = (next_stored_bytes - prev_len)
                                .checked_add(data.len())
                                .filter(|&total| total <= total_limit)
                                .ok_or_else(|| {
                                    fail(limit_err("bytes in all string tables", total_limit))
                                })?;
                            next_revision = next_revision.wrapping_add(1);
                            entry_stage.replacements.insert(
                                seen,
                                StagedValue {
                                    data: Some(data.into()),
                                    revision: next_revision,
                                },
                            );
                        }
                        None => {
                            let prev_len = match entry_stage.replacements.get(&seen) {
                                Some(StagedValue {
                                    data: Some(bytes), ..
                                }) => Some(bytes.len()),
                                Some(StagedValue { data: None, .. }) => None,
                                None => base_entries[seen].value.as_ref().map(|v| v.len()),
                            };
                            if let Some(prev_len) = prev_len {
                                next_stored_bytes -= prev_len;
                                next_revision = next_revision.wrapping_add(1);
                                entry_stage.replacements.insert(
                                    seen,
                                    StagedValue {
                                        data: None,
                                        revision: next_revision,
                                    },
                                );
                            }
                        }
                    }
                } else if seen < existing {
                    let slot = &mut entry_stage.appends[seen - base_len];
                    if key != &*slot.key {
                        return Err(fail(Fault::StringTableKey {
                            index: seen,
                            sent: String::from_utf8_lossy(key).into_owned(),
                            kept: String::from_utf8_lossy(&slot.key).into_owned(),
                        }));
                    }
                    match item.data {
                        Some(data) => {
                            let prev_len = slot.value.as_ref().map_or(0, |v| v.len());
                            next_stored_bytes = (next_stored_bytes - prev_len)
                                .checked_add(data.len())
                                .filter(|&total| total <= total_limit)
                                .ok_or_else(|| {
                                    fail(limit_err("bytes in all string tables", total_limit))
                                })?;
                            next_revision = next_revision.wrapping_add(1);
                            slot.value = Some(data.into());
                            slot.revision = next_revision;
                        }
                        None => {
                            if let Some(prev) = slot.value.take() {
                                next_stored_bytes -= prev.len();
                                next_revision = next_revision.wrapping_add(1);
                                slot.revision = next_revision;
                            }
                        }
                    }
                } else {
                    if seen >= entry_limit {
                        return Err(fail(limit_err("entries in a table", entry_limit)));
                    }
                    // A new entry of a snapshot always has a value, empty when the item has none.
                    let data = item.data.unwrap_or_default();
                    let cost = entry_cost(key.len(), data.len(), total_limit).map_err(fail)?;
                    next_stored_bytes = next_stored_bytes
                        .checked_add(cost)
                        .filter(|&total| total <= total_limit)
                        .ok_or_else(|| {
                            fail(limit_err("bytes in all string tables", total_limit))
                        })?;
                    next_revision = next_revision.wrapping_add(1);
                    entry_stage.appends.push(Stored {
                        key: key.into(),
                        value: Some(data.into()),
                        revision: next_revision,
                    });
                }
                seen += 1;
            }
            if seen < existing {
                return Err(fail(Fault::StringTableSnapshot {
                    snapshot: seen,
                    entries: existing,
                }));
            }
            if is_first {
                order.push(id);
            }
        }

        for (id, stage_opt) in staged.into_iter().enumerate() {
            let Some(stage) = stage_opt else {
                continue;
            };
            let table = &mut self.tables[id];
            for (index, StagedValue { data, revision }) in stage.replacements {
                let entry = &mut table.entries[index];
                entry.value = data;
                entry.revision = revision;
            }
            for stored in stage.appends {
                let index = table.entries.len();
                table
                    .first_index_of
                    .entry(stored.key.clone())
                    .or_insert(index);
                table.entries.push(stored);
            }
        }
        self.stored_bytes = next_stored_bytes;
        self.revision = next_revision;
        for id in order {
            for index in 0..self.tables[id].entries.len() {
                on_entry(&self.tables[id], index);
            }
        }
        Ok(())
    }

    /// Decodes `count` entries of `data` into table `id`.
    fn decode(
        &mut self,
        id: usize,
        data: &[u8],
        count: usize,
        mut on_entry: impl FnMut(&Table, usize),
    ) -> Result<(), StringTableError> {
        let mut store = Store::new(self, id);
        let mut decoder = EntryDecoder::new(data);
        for entry in 0..count {
            let bit = decoder.reader.position();
            let index = decoder
                .read(&mut store, entry)
                .map_err(|fault| StringTableError {
                    table: format!("{:?}", store.table.name),
                    entry: Some(entry),
                    bit: Some(bit),
                    fault,
                })?;
            on_entry(store.table, index);
        }
        Ok(())
    }
}

fn limit_err(what: &'static str, limit: usize) -> Fault {
    Fault::StringTableLimit {
        what,
        limit: limit as u64,
    }
}

fn check_item_bounds(key: &[u8], data: Option<&[u8]>, value_limit: usize) -> Result<(), Fault> {
    if key.len() > MAX_KEY_BYTES {
        return Err(limit_err("bytes in a key", MAX_KEY_BYTES));
    }
    if data.is_some_and(|d| d.len() > value_limit) {
        return Err(limit_err("bytes in a value", value_limit));
    }
    Ok(())
}

fn entry_cost(key_len: usize, value_len: usize, total_limit: usize) -> Result<usize, Fault> {
    ENTRY_OVERHEAD_BYTES
        .checked_add(key_len)
        .and_then(|n| n.checked_add(value_len))
        .ok_or_else(|| limit_err("bytes in all string tables", total_limit))
}

fn check_table_name(name: &str) -> Result<(), StringTableError> {
    if name.len() > MAX_TABLE_NAME_BYTES {
        return Err(StringTableError::new(
            format_table_name(name),
            limit_err("bytes in a table name", MAX_TABLE_NAME_BYTES),
        ));
    }
    Ok(())
}

fn format_table_name(name: &str) -> String {
    if name.len() <= MAX_TABLE_NAME_BYTES {
        return format!("{name:?}");
    }
    let mut end = 64.min(name.len());
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!("{:?}...", &name[..end])
}

fn snapshot_error(error: MessageError) -> StringTableError {
    StringTableError::new(
        format!("snapshot, {} at byte {}", error.message, error.offset),
        error.fault,
    )
}

/// A table being changed, with the books of the memory all tables use.
struct Store<'a> {
    table: &'a mut Table,
    stored_bytes: &'a mut usize,
    revision: &'a mut u64,
    limits: &'a Limits,
}

impl<'a> Store<'a> {
    fn new(tables: &'a mut StringTables, id: usize) -> Self {
        Self {
            table: &mut tables.tables[id],
            stored_bytes: &mut tables.stored_bytes,
            revision: &mut tables.revision,
            limits: &tables.limits,
        }
    }

    fn next_revision(&mut self) -> u64 {
        *self.revision = self.revision.wrapping_add(1);
        *self.revision
    }

    /// Checks that the entry `index` has `key` when a key is sent.
    fn check_key(&self, index: usize, key: Option<&[u8]>) -> Result<(), Fault> {
        let kept = &self.table.entries[index].key;
        match key {
            Some(sent) if sent != &**kept => Err(Fault::StringTableKey {
                index,
                sent: String::from_utf8_lossy(sent).into_owned(),
                kept: String::from_utf8_lossy(kept).into_owned(),
            }),
            _ => Ok(()),
        }
    }

    fn charge(&mut self, released: usize, added: usize) -> Result<(), Fault> {
        let total = (*self.stored_bytes - released)
            .checked_add(added)
            .filter(|&total| total <= self.limits.max_string_tables_bytes)
            .ok_or_else(|| {
                limit_err(
                    "bytes in all string tables",
                    self.limits.max_string_tables_bytes,
                )
            })?;
        *self.stored_bytes = total;
        Ok(())
    }

    fn replace(&mut self, index: usize, value: Option<&[u8]>) -> Result<(), Fault> {
        let released = self.table.entries[index]
            .value
            .as_ref()
            .map_or(0, |value| value.len());
        let added = value.map_or(0, <[u8]>::len);
        self.charge(released, added)?;
        let revision = self.next_revision();
        let entry = &mut self.table.entries[index];
        entry.value = value.map(Into::into);
        entry.revision = revision;
        Ok(())
    }

    fn add(&mut self, key: &[u8], value: Option<&[u8]>) -> Result<(), Fault> {
        let index = self.table.entries.len();
        if index >= self.limits.max_string_table_entries {
            return Err(limit_err(
                "entries in a table",
                self.limits.max_string_table_entries,
            ));
        }
        let cost = entry_cost(
            key.len(),
            value.map_or(0, <[u8]>::len),
            self.limits.max_string_tables_bytes,
        )?;
        self.charge(0, cost)?;
        let revision = self.next_revision();
        let stored = Stored {
            key: key.into(),
            value: value.map(Into::into),
            revision,
        };
        self.table
            .first_index_of
            .entry(stored.key.clone())
            .or_insert(index);
        self.table.entries.push(stored);
        Ok(())
    }
}

/// Reads the entries of one message: its bit stream, the last keys and the buffers.
struct EntryDecoder<'d> {
    reader: BitReader<'d>,
    /// The index in the table of each of the last 32 entries, by entry number in the message.
    history: [Option<usize>; KEY_HISTORY_SIZE],
    /// The index the last entry had; -1 before the first.
    index: i64,
    key: Vec<u8>,
    value: Vec<u8>,
}

impl<'d> EntryDecoder<'d> {
    fn new(data: &'d [u8]) -> Self {
        Self {
            reader: BitReader::new(data),
            history: [None; KEY_HISTORY_SIZE],
            index: -1,
            key: Vec::new(),
            value: Vec::new(),
        }
    }

    /// Reads entry number `entry` of the message and stores it; gives its index in the table.
    fn read(&mut self, store: &mut Store<'_>, entry: usize) -> Result<usize, Fault> {
        self.index += if self.reader.read_bit()? {
            1
        } else {
            i64::from(self.reader.read_varint32()?) + 2
        };
        let has_key = self.read_key(store.table, entry)?;
        let has_value = self.read_value(store)?;
        let value = has_value.then_some(self.value.as_slice());
        let entries = store.table.entries.len();
        let index = usize::try_from(self.index).unwrap_or(usize::MAX);
        if index < entries {
            store.check_key(index, has_key.then_some(&self.key[..]))?;
            store.replace(index, value)?;
        } else if index == entries {
            if !has_key {
                return Err(Fault::StringTableNoKey { index });
            }
            store.add(&self.key, value)?;
        } else {
            return Err(Fault::StringTableIndex {
                index: index as u64,
                entries,
            });
        }
        self.history[entry % KEY_HISTORY_SIZE] = Some(index);
        Ok(index)
    }

    /// Reads the key into `self.key`; gives whether the entry has one.
    fn read_key(&mut self, table: &Table, entry: usize) -> Result<bool, Fault> {
        self.key.clear();
        if !self.reader.read_bit()? {
            return Ok(false);
        }
        if self.reader.read_bit()? {
            // The offset counts from the oldest key once the history has wrapped round.
            let base = if entry > KEY_HISTORY_SIZE { entry } else { 0 };
            let offset = self.reader.read_bits(KEY_HISTORY_BITS)? as usize;
            let len = self.reader.read_bits(KEY_HISTORY_BITS)? as usize;
            let slot = (base + offset) % KEY_HISTORY_SIZE;
            let Some(earlier) = self.history[slot] else {
                return Err(Fault::StringTableHistory {
                    slot,
                    filled: entry,
                });
            };
            let earlier = &table.entries[earlier].key;
            let prefix = earlier.get(..len).ok_or(Fault::StringTablePrefix {
                len,
                available: earlier.len(),
            })?;
            self.key.extend_from_slice(prefix);
        }
        let remaining = MAX_KEY_BYTES.saturating_sub(self.key.len());
        if !self.reader.read_terminated(&mut self.key, remaining)? {
            return Err(limit_err("bytes in a key", MAX_KEY_BYTES));
        }
        Ok(true)
    }

    /// Reads the value into `self.value`; gives whether the entry has one.
    fn read_value(&mut self, store: &Store<'_>) -> Result<bool, Fault> {
        if !self.reader.read_bit()? {
            return Ok(false);
        }
        let table = &store.table;
        let mut compressed = false;
        let bits = if table.user_data_fixed_size {
            u64::from(table.user_data_size_bits.unsigned_abs())
        } else {
            if table.flags & COMPRESSED_VALUES_FLAG != 0 {
                compressed = self.reader.read_bit()?;
            }
            let bytes = if table.varint_bit_counts {
                self.reader.read_ubitvar()?
            } else {
                self.reader.read_bits(VALUE_SIZE_BITS)?
            };
            u64::from(bytes) * 8
        };
        let limit = store.limits.max_string_table_value_bytes;
        if bits.div_ceil(8) > limit as u64 {
            return Err(limit_err("bytes in a value", limit));
        }
        self.value.clear();
        self.reader.read_bits_into(bits, &mut self.value)?;
        if compressed {
            self.value = snappy::decompress(&self.value, limit)?;
        }
        Ok(true)
    }
}
