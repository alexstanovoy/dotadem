//! Dota 2 combat log decoding and string-table name resolution.
//!
//! Dota 2 replays deliver combat log entries through three user-message kinds:
//!
//! 1. `DOTA_UM_CombatLogDataHLTV` (554) — primary modern path; payload is a single
//!    [`CombatLogEntry`].
//! 2. `DOTA_UM_CombatLogBulkData` (470) — payload is a [`CombatLogBulkData`] carrying repeated
//!    [`CombatLogEntry`] submessages.
//! 3. `DOTA_UM_CombatLogData` (468) — legacy single [`CombatLogEntry`].
//!
//! Use [`decode_net_message`] or [`decode_message`] to handle all three paths uniformly
//! under [`Limits`], and [`CombatLogNames`] to resolve the string-table name indices carried by
//! each entry against `"CombatLogNames"` in [`StringTables`].
//!
//! # Packet-internal ordering with `"CombatLogNames"`
//!
//! Inside a single Source 2 `DEM_Packet`, combat log messages (`DOTA_UM_CombatLogDataHLTV`,
//! `DOTA_UM_CombatLogBulkData`, `DOTA_UM_CombatLogData`) frequently precede
//! `SVC_CreateStringTable` / `SVC_UpdateStringTable` for `"CombatLogNames"`. Resolving name
//! indices immediately as combat log messages arrive drops the first occurrence of every newly
//! registered unit, ability, item, or modifier name.
//!
//! Buffer each packet's combat log messages in a [`CombatLogBuffer`] while applying all string
//! table messages in that packet, then resolve [`CombatLogBuffer::entries`] against
//! [`CombatLogNames::new`] once the packet finishes.

use std::fmt;

use crate::error::Fault;
use crate::kinds::{combat_log, dota_user_messages};
use crate::limits::Limits;
pub use crate::message::dota::{CombatLogBulkData, CombatLogEntry};
use crate::message::{FieldValue, MessageError, Submessages};
use crate::packet::NetMessage;
use crate::protobuf::{self, Value};
use crate::string_tables::{StringTables, Table};

/// The `CombatLogNames` string table name used to resolve combat log name indices.
pub const COMBAT_LOG_NAMES_TABLE: &str = "CombatLogNames";

/// A value of `DOTA_COMBATLOG_TYPES`.
///
/// Wraps the raw `i32` wire value so unknown future combat log kinds decode losslessly.
/// Known constants live in [`crate::kinds::combat_log`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CombatLogKind(pub i32);

impl CombatLogKind {
    /// The raw integer value from the protobuf enum.
    #[must_use]
    pub const fn raw(self) -> i32 {
        self.0
    }

    /// The protobuf enumerator name (e.g. `"DOTA_COMBATLOG_DAMAGE"`), if known.
    #[must_use]
    pub fn name(self) -> Option<&'static str> {
        combat_log::DEFINITION
            .values
            .iter()
            .find(|&&(_, value)| value == self.0)
            .map(|&(name, _)| name)
    }

    /// Short name without the `"DOTA_COMBATLOG_"` prefix, if known.
    #[must_use]
    pub fn short_name(self) -> Option<&'static str> {
        self.name()
            .map(|name| name.strip_prefix("DOTA_COMBATLOG_").unwrap_or(name))
    }
}

impl From<i32> for CombatLogKind {
    fn from(value: i32) -> Self {
        Self(value)
    }
}

impl PartialEq<i32> for CombatLogKind {
    fn eq(&self, other: &i32) -> bool {
        self.0 == *other
    }
}

impl fmt::Display for CombatLogKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.short_name() {
            Some(name) => formatter.write_str(name),
            None => write!(formatter, "UNKNOWN({})", self.0),
        }
    }
}

impl FieldValue<'_> for CombatLogKind {
    const PROTO_TYPE: &'static str = "DOTA_COMBATLOG_TYPES";
    const WIRE_TYPE: u8 = protobuf::VARINT;

    fn from_value(field: u32, value: Value<'_>) -> Result<Self, Fault> {
        // Protobuf enums are signed 32-bit values; negative values are sign-extended to 64 bits
        // on the wire, so `number as i64` preserves valid negative enums (e.g. -1) while
        // rejecting values outside `i32::MIN..=i32::MAX`.
        let number = u64::from_value(field, value)?;
        i32::try_from(number as i64)
            .map(Self)
            .map_err(|_| Fault::VarintOverflow {
                what: Self::PROTO_TYPE,
                bits: 32,
            })
    }
}

/// Why a combat log message or field could not be decoded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CombatLogError {
    /// A protobuf message or nested entry was malformed.
    #[error("combat log protobuf error: {0}")]
    Message(#[from] MessageError),
    /// A configured [`Limits`] bound was exceeded.
    #[error("{what} exceed the limit of {limit}")]
    Limit {
        /// What exceeded the limit.
        what: &'static str,
        /// The configured limit.
        limit: usize,
    },
}

/// Bounded iterator of [`CombatLogEntry`] values yielded by a single net message.
#[derive(Clone, Debug)]
pub struct CombatLogEntries<'a> {
    inner: EntriesInner<'a>,
}

#[derive(Clone, Debug)]
enum EntriesInner<'a> {
    Single {
        payload: Option<&'a [u8]>,
        limit: usize,
    },
    Bulk {
        iter: Submessages<'a, CombatLogEntry<'a>>,
        yielded: usize,
        limit: usize,
        failed: bool,
    },
}

impl<'a> Iterator for CombatLogEntries<'a> {
    type Item = Result<CombatLogEntry<'a>, CombatLogError>;

    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.inner {
            EntriesInner::Single { payload, limit } => {
                let bytes = payload.take()?;
                if *limit == 0 {
                    return Some(Err(CombatLogError::Limit {
                        what: "combat log entries per message",
                        limit: 0,
                    }));
                }
                Some(CombatLogEntry::decode(bytes).map_err(CombatLogError::Message))
            }
            EntriesInner::Bulk {
                iter,
                yielded,
                limit,
                failed,
            } => {
                if *failed {
                    return None;
                }
                if *yielded >= *limit {
                    return match iter.has_next_raw()? {
                        Ok(()) => {
                            *failed = true;
                            Some(Err(CombatLogError::Limit {
                                what: "combat log entries per message",
                                limit: *limit,
                            }))
                        }
                        Err(error) => {
                            *failed = true;
                            Some(Err(CombatLogError::Message(error)))
                        }
                    };
                }
                let next = iter.next()?;
                match next {
                    Ok(entry) => {
                        *yielded += 1;
                        Some(Ok(entry))
                    }
                    Err(error) => {
                        *failed = true;
                        Some(Err(CombatLogError::Message(error)))
                    }
                }
            }
        }
    }
}

impl std::iter::FusedIterator for CombatLogEntries<'_> {}

/// Returns `true` if `kind` is one of the three Dota 2 combat log user-message kinds
/// (`DOTA_UM_CombatLogDataHLTV`, `DOTA_UM_CombatLogBulkData`, or `DOTA_UM_CombatLogData`).
#[must_use]
pub const fn is_combat_log_kind(kind: u32) -> bool {
    matches!(
        kind,
        dota_user_messages::COMBAT_LOG_DATA_HLTV
            | dota_user_messages::COMBAT_LOG_BULK_DATA
            | dota_user_messages::COMBAT_LOG_DATA
    )
}

/// Decodes combat log entries from a raw net message `(kind, payload)` across all three delivery
/// paths, returning `Ok(None)` when `kind` is not a combat log message.
///
/// # Errors
///
/// Returns [`CombatLogError::Message`] when the outer `CombatLogBulkData` wrapper is malformed.
/// Per-entry protobuf errors and bulk entry limits are reported by the returned
/// [`CombatLogEntries`] iterator.
pub fn decode_net_message<'a>(
    kind: u32,
    payload: &'a [u8],
    limits: &Limits,
) -> Result<Option<CombatLogEntries<'a>>, CombatLogError> {
    match kind {
        dota_user_messages::COMBAT_LOG_DATA_HLTV | dota_user_messages::COMBAT_LOG_DATA => {
            Ok(Some(CombatLogEntries {
                inner: EntriesInner::Single {
                    payload: Some(payload),
                    limit: limits.max_combat_log_entries_per_message,
                },
            }))
        }
        dota_user_messages::COMBAT_LOG_BULK_DATA => {
            let bulk = CombatLogBulkData::decode(payload)?;
            Ok(Some(CombatLogEntries {
                inner: EntriesInner::Bulk {
                    iter: bulk.combat_entries(),
                    yielded: 0,
                    limit: limits.max_combat_log_entries_per_message,
                    failed: false,
                },
            }))
        }
        _ => Ok(None),
    }
}

/// Decodes combat log entries from a [`NetMessage`] across all three delivery paths, returning
/// `Ok(None)` when the message is not a combat log message.
///
/// # Errors
///
/// As [`decode_net_message`].
pub fn decode_message<'a>(
    message: &'a NetMessage<'a>,
    limits: &Limits,
) -> Result<Option<CombatLogEntries<'a>>, CombatLogError> {
    decode_net_message(message.kind, &message.payload, limits)
}

/// Reads `entry.assist_players()` into a `Vec<i32>` bounded by
/// [`Limits::max_combat_log_assist_players`].
///
/// # Errors
///
/// Returns [`CombatLogError::Limit`] if the entry lists more assist players than allowed, or
/// [`CombatLogError::Message`] if the repeated field is malformed.
pub fn assist_players(
    entry: &CombatLogEntry<'_>,
    limits: &Limits,
) -> Result<Vec<i32>, CombatLogError> {
    let mut players = Vec::new();
    for player in entry.assist_players() {
        if players.len() >= limits.max_combat_log_assist_players {
            return Err(CombatLogError::Limit {
                what: "combat log assist players",
                limit: limits.max_combat_log_assist_players,
            });
        }
        players.push(player?);
    }
    Ok(players)
}

/// Helper for resolving string-table name indices in [`CombatLogEntry`] fields against the
/// `"CombatLogNames"` string table.
#[derive(Clone, Copy, Debug)]
pub struct CombatLogNames<'a> {
    table: Option<&'a Table>,
}

impl<'a> CombatLogNames<'a> {
    /// Looks up the `"CombatLogNames"` string table in `tables`.
    #[must_use]
    pub fn new(tables: &'a StringTables) -> Self {
        Self {
            table: tables.by_name(COMBAT_LOG_NAMES_TABLE),
        }
    }

    /// Resolves an optional string-table index from a [`CombatLogEntry`] field
    /// (`attacker_name`, `target_name`, `inflictor_name`, `damage_source_name`,
    /// `target_source_name`, `modifier_purge_ability`, `modifier_purge_npc`, `modifier_ability`).
    ///
    /// Returns `None` if the table has not been created yet, `index` is `None`, the index is out
    /// of range, or the entry key is not valid UTF-8.
    #[must_use]
    pub fn get(&self, index: Option<u32>) -> Option<&'a str> {
        self.table?.key_str(usize::try_from(index?).ok()?)
    }

    /// Resolves a raw `u32` index against `"CombatLogNames"`.
    #[must_use]
    pub fn get_index(&self, index: u32) -> Option<&'a str> {
        self.get(Some(index))
    }

    /// Number of entries currently in `"CombatLogNames"`, or `0` if the table is absent.
    #[must_use]
    pub fn len(&self) -> usize {
        self.table.map_or(0, Table::len)
    }

    /// Whether `"CombatLogNames"` is absent or empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Reusable per-packet buffer for combat log net messages.
///
/// Inside a `DEM_Packet`, `DOTA_UM_CombatLogDataHLTV` (and other combat log messages) can appear
/// before `SVC_CreateStringTable` / `SVC_UpdateStringTable` updates `"CombatLogNames"`. Push each
/// packet's combat log messages into this buffer while applying string-table messages, then
/// iterate [`entries`](Self::entries) against [`CombatLogNames::new`] once the packet finishes and
/// call [`clear`](Self::clear) before the next packet.
///
/// Reuses its backing storage across packets and is bounded by [`Limits::max_net_messages`] and
/// [`Limits::max_decompressed_bytes`].
#[derive(Clone, Debug)]
pub struct CombatLogBuffer {
    limits: Limits,
    bytes: Vec<u8>,
    messages: Vec<(u32, usize, usize)>,
}

impl CombatLogBuffer {
    /// Creates an empty buffer enforcing `limits`.
    #[must_use]
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            bytes: Vec::new(),
            messages: Vec::new(),
        }
    }

    /// Buffers a raw net message `(kind, payload)` if `kind` is a combat log message.
    ///
    /// Returns `Ok(true)` if buffered, or `Ok(false)` if `kind` is not a combat log message.
    ///
    /// # Errors
    ///
    /// Returns [`CombatLogError::Limit`] if buffering would exceed [`Limits::max_net_messages`]
    /// or [`Limits::max_decompressed_bytes`].
    pub fn push_net_message(&mut self, kind: u32, payload: &[u8]) -> Result<bool, CombatLogError> {
        if !is_combat_log_kind(kind) {
            return Ok(false);
        }
        if self.messages.len() >= self.limits.max_net_messages {
            return Err(CombatLogError::Limit {
                what: "buffered combat log messages",
                limit: self.limits.max_net_messages,
            });
        }
        self.bytes
            .len()
            .checked_add(payload.len())
            .filter(|&total| total <= self.limits.max_decompressed_bytes)
            .ok_or(CombatLogError::Limit {
                what: "buffered combat log bytes",
                limit: self.limits.max_decompressed_bytes,
            })?;
        let start = self.bytes.len();
        self.bytes.extend_from_slice(payload);
        self.messages.push((kind, start, self.bytes.len()));
        Ok(true)
    }

    /// Buffers `message` if it is a combat log net message.
    ///
    /// Returns `Ok(true)` if buffered, or `Ok(false)` otherwise.
    ///
    /// # Errors
    ///
    /// As [`push_net_message`](Self::push_net_message).
    pub fn push_message(&mut self, message: &NetMessage<'_>) -> Result<bool, CombatLogError> {
        self.push_net_message(message.kind, &message.payload)
    }

    /// Decodes all buffered combat log entries in arrival order across all three delivery paths.
    #[must_use]
    pub fn entries(&self) -> BufferedCombatLogEntries<'_> {
        BufferedCombatLogEntries {
            buffer: self,
            index: 0,
            current: None,
            failed: false,
        }
    }

    /// Empties the buffer while retaining its allocated capacity for the next packet.
    pub fn clear(&mut self) {
        self.bytes.clear();
        self.messages.clear();
    }

    /// Number of buffered combat log net messages.
    #[must_use]
    pub fn len(&self) -> usize {
        self.messages.len()
    }

    /// Whether the buffer currently holds no messages.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Total payload bytes currently stored in the buffer.
    #[must_use]
    pub fn buffered_bytes(&self) -> usize {
        self.bytes.len()
    }
}

impl Default for CombatLogBuffer {
    fn default() -> Self {
        Self::new(Limits::DEFAULT)
    }
}

/// Iterator over all [`CombatLogEntry`] values stored in a [`CombatLogBuffer`].
#[derive(Clone, Debug)]
pub struct BufferedCombatLogEntries<'a> {
    buffer: &'a CombatLogBuffer,
    index: usize,
    current: Option<CombatLogEntries<'a>>,
    failed: bool,
}

impl<'a> Iterator for BufferedCombatLogEntries<'a> {
    type Item = Result<CombatLogEntry<'a>, CombatLogError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        loop {
            if let Some(entries) = &mut self.current {
                if let Some(item) = entries.next() {
                    if item.is_err() {
                        self.failed = true;
                    }
                    return Some(item);
                }
                self.current = None;
            }
            let &(kind, start, end) = self.buffer.messages.get(self.index)?;
            self.index += 1;
            match decode_net_message(kind, &self.buffer.bytes[start..end], &self.buffer.limits) {
                Ok(Some(entries)) => self.current = Some(entries),
                Ok(None) => {}
                Err(error) => {
                    self.failed = true;
                    return Some(Err(error));
                }
            }
        }
    }
}

impl std::iter::FusedIterator for BufferedCombatLogEntries<'_> {}
