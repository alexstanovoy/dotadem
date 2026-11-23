//! Bounded registry and typed decoder for Source 2 legacy game events
//! (`GE_Source1LegacyGameEventList` and `GE_Source1LegacyGameEvent`).
//!
//! A replay sends a [`GameEventList`] message declaring each
//! event's numeric `eventid`, name, and ordered key definitions, followed by
//! [`GameEvent`] messages carrying positional key values.
//! [`GameEvents`] stores the descriptors under [`Limits`] and decodes events into typed
//! key-value lookups without panicking on missing descriptors or mismatched key counts/types.

use std::collections::HashMap;

use crate::limits::Limits;
use crate::message::net::{GameEvent, GameEventKey, GameEventList};
use crate::message::{Message, MessageError};

/// Fixed accounting cost per stored descriptor for [`Limits::max_game_events_bytes`].
const DESCRIPTOR_OVERHEAD_BYTES: usize = 64;
/// Fixed accounting cost per stored key definition for [`Limits::max_game_events_bytes`].
const KEY_OVERHEAD_BYTES: usize = 32;

/// Why a game event list or game event could not be applied or decoded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GameEventError {
    /// A protobuf message or nested key/descriptor was malformed.
    #[error("game event protobuf error: {0}")]
    Message(#[from] MessageError),
    /// A configured [`Limits`] bound was exceeded.
    #[error("{what} exceed the limit of {limit}")]
    Limit {
        /// What exceeded the limit.
        what: &'static str,
        /// The configured limit.
        limit: usize,
    },
    /// A descriptor or event message omitted its `eventid`.
    #[error("game event is missing eventid")]
    MissingEventId,
    /// A game event referenced an `eventid` not present in the registry.
    #[error("unknown game event id {eventid}")]
    UnknownEvent {
        /// The unrecognized event id.
        eventid: i32,
    },
}

/// One key definition in a registered [`Descriptor`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DescriptorKey {
    /// The Source engine key type tag (`1` = string, `2` = float, `3` = long, `4` = short,
    /// `5` = byte, `6` = bool, `7` = uint64).
    pub key_type: i32,
    /// The key's name.
    pub name: Box<str>,
}

/// A registered game event descriptor from `GE_Source1LegacyGameEventList`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Descriptor {
    /// Numeric event id referenced by `GE_Source1LegacyGameEvent`.
    pub event_id: i32,
    /// Event name (e.g. `"dota_combatlog"` or `"server_cvar"`).
    pub name: Box<str>,
    /// Ordered key definitions matching the positional `keys` in `GameEvent`.
    pub keys: Box<[DescriptorKey]>,
}

/// A decoded value of one key in a [`DecodedGameEvent`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum GameEventValue<'a> {
    /// Key type 1 (`val_string`).
    String(&'a str),
    /// Key type 2 (`val_float`).
    Float(f32),
    /// Key type 3 (`val_long`).
    Long(i32),
    /// Key type 4 (`val_short`).
    Short(i32),
    /// Key type 5 (`val_byte`).
    Byte(i32),
    /// Key type 6 (`val_bool`).
    Bool(bool),
    /// Key type 7 (`val_uint64`).
    U64(u64),
    /// Key whose value field was omitted or whose type tag was unrecognized with no value present.
    Empty,
}

/// One named key-value pair of a [`DecodedGameEvent`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameEventField<'a> {
    /// The key's name from the descriptor, or `""` if the event carried more keys than its descriptor.
    pub name: &'a str,
    /// The decoded value.
    pub value: GameEventValue<'a>,
}

/// A `GE_Source1LegacyGameEvent` resolved against its [`Descriptor`].
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedGameEvent<'a> {
    event_id: i32,
    name: &'a str,
    server_tick: Option<i32>,
    fields: Vec<GameEventField<'a>>,
}

impl<'a> DecodedGameEvent<'a> {
    /// The numeric event id.
    #[must_use]
    pub fn event_id(&self) -> i32 {
        self.event_id
    }

    /// The event's name (from the event message if present, otherwise from its descriptor).
    #[must_use]
    pub fn name(&self) -> &'a str {
        self.name
    }

    /// The server tick recorded on the event, if present.
    #[must_use]
    pub fn server_tick(&self) -> Option<i32> {
        self.server_tick
    }

    /// All decoded key-value pairs in wire order.
    #[must_use]
    pub fn fields(&self) -> &[GameEventField<'a>] {
        &self.fields
    }

    /// Iterates over `(name, value)` pairs in wire order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&'a str, GameEventValue<'a>)> + '_ {
        self.fields.iter().map(|field| (field.name, field.value))
    }

    /// Looks up the first field with `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<GameEventValue<'a>> {
        self.fields
            .iter()
            .find(|field| field.name == name)
            .map(|field| field.value)
    }

    /// Looks up a string field by `name`.
    #[must_use]
    pub fn str(&self, name: &str) -> Option<&'a str> {
        match self.get(name)? {
            GameEventValue::String(value) => Some(value),
            _ => None,
        }
    }

    /// Looks up an integer field (`Long`, `Short`, or `Byte`) by `name`.
    #[must_use]
    pub fn i32(&self, name: &str) -> Option<i32> {
        match self.get(name)? {
            GameEventValue::Long(value)
            | GameEventValue::Short(value)
            | GameEventValue::Byte(value) => Some(value),
            _ => None,
        }
    }

    /// Looks up a float field by `name`.
    #[must_use]
    pub fn f32(&self, name: &str) -> Option<f32> {
        match self.get(name)? {
            GameEventValue::Float(value) => Some(value),
            _ => None,
        }
    }

    /// Looks up a boolean field by `name`.
    #[must_use]
    pub fn bool(&self, name: &str) -> Option<bool> {
        match self.get(name)? {
            GameEventValue::Bool(value) => Some(value),
            _ => None,
        }
    }

    /// Looks up a `u64` field by `name`.
    #[must_use]
    pub fn u64(&self, name: &str) -> Option<u64> {
        match self.get(name)? {
            GameEventValue::U64(value) => Some(value),
            _ => None,
        }
    }
}

/// Registry of game event descriptors learned from `GE_Source1LegacyGameEventList`.
///
/// Applying a list is atomic: if any descriptor is malformed or exceeds [`Limits`], the registry
/// keeps its previous contents unchanged.
#[derive(Clone, Debug)]
pub struct GameEvents {
    descriptors: HashMap<i32, Descriptor>,
    limits: Limits,
    stored_bytes: usize,
}

impl Default for GameEvents {
    fn default() -> Self {
        Self::new(Limits::DEFAULT)
    }
}

impl GameEvents {
    /// An empty registry governed by `limits`.
    #[must_use]
    pub fn new(limits: Limits) -> Self {
        Self {
            descriptors: HashMap::new(),
            limits,
            stored_bytes: 0,
        }
    }

    /// Number of registered event descriptors.
    #[must_use]
    pub fn len(&self) -> usize {
        self.descriptors.len()
    }

    /// Whether no descriptors are registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.descriptors.is_empty()
    }

    /// Looks up a descriptor by numeric `eventid`.
    #[must_use]
    pub fn descriptor(&self, event_id: i32) -> Option<&Descriptor> {
        self.descriptors.get(&event_id)
    }

    /// Clears all registered descriptors.
    pub fn clear(&mut self) {
        self.descriptors.clear();
        self.stored_bytes = 0;
    }

    /// Applies `GE_Source1LegacyGameEventList` to this registry, replacing existing descriptors.
    ///
    /// Staged before committing: on error, the previous descriptors remain untouched.
    ///
    /// # Errors
    ///
    /// Returns [`GameEventError`] when a descriptor or key is malformed, misses `eventid`, or
    /// exceeds [`Limits::max_game_event_descriptors`], [`Limits::max_game_event_keys`], or
    /// [`Limits::max_game_events_bytes`].
    pub fn apply_list(&mut self, list: &GameEventList<'_>) -> Result<(), GameEventError> {
        let mut staged: HashMap<i32, Descriptor> = HashMap::new();
        let mut staged_bytes: usize = 0;

        for descriptor in list.descriptors() {
            let descriptor = descriptor?;
            let event_id = descriptor.eventid.ok_or(GameEventError::MissingEventId)?;
            let name = descriptor.name.unwrap_or("");

            if !staged.contains_key(&event_id)
                && staged.len() >= self.limits.max_game_event_descriptors
            {
                return Err(GameEventError::Limit {
                    what: "game event descriptors",
                    limit: self.limits.max_game_event_descriptors,
                });
            }

            // A duplicate eventid overwrites the earlier descriptor in `staged`, reclaiming its
            // byte cost rather than counting twice against `max_game_event_descriptors`.
            let replaced_cost = staged.get(&event_id).map_or(0, descriptor_cost);
            let base_bytes = staged_bytes.saturating_sub(replaced_cost);

            let mut keys = Vec::new();
            let mut entry_bytes = DESCRIPTOR_OVERHEAD_BYTES.saturating_add(name.len());

            for key in descriptor.keys() {
                let key = key?;
                if keys.len() >= self.limits.max_game_event_keys {
                    return Err(GameEventError::Limit {
                        what: "game event keys",
                        limit: self.limits.max_game_event_keys,
                    });
                }
                let key_name = key.name.unwrap_or("");
                entry_bytes = entry_bytes
                    .saturating_add(KEY_OVERHEAD_BYTES)
                    .saturating_add(key_name.len());
                if base_bytes.saturating_add(entry_bytes) > self.limits.max_game_events_bytes {
                    return Err(GameEventError::Limit {
                        what: "game events bytes",
                        limit: self.limits.max_game_events_bytes,
                    });
                }
                keys.push(DescriptorKey {
                    key_type: key.key_type.unwrap_or(0),
                    name: key_name.into(),
                });
            }

            let next_bytes = base_bytes.saturating_add(entry_bytes);
            if next_bytes > self.limits.max_game_events_bytes {
                return Err(GameEventError::Limit {
                    what: "game events bytes",
                    limit: self.limits.max_game_events_bytes,
                });
            }

            staged.insert(
                event_id,
                Descriptor {
                    event_id,
                    name: name.into(),
                    keys: keys.into_boxed_slice(),
                },
            );
            staged_bytes = next_bytes;
        }

        self.descriptors = staged;
        self.stored_bytes = staged_bytes;
        Ok(())
    }

    /// Applies a decoded [`Message`] if it is [`Message::GameEventList`], returning `Ok(true)` if
    /// applied and `Ok(false)` for any other message.
    ///
    /// # Errors
    ///
    /// As [`GameEvents::apply_list`].
    pub fn apply_message(&mut self, message: &Message<'_>) -> Result<bool, GameEventError> {
        let Message::GameEventList(list) = message else {
            return Ok(false);
        };
        self.apply_list(list)?;
        Ok(true)
    }

    /// Decodes a [`GameEvent`] using the descriptor registered for its `eventid`.
    ///
    /// Mismatched key counts (fewer or more keys than the descriptor declares) and mismatched or
    /// unrecognized key types are handled without panicking.
    ///
    /// # Errors
    ///
    /// Returns [`GameEventError`] when `eventid` is missing or unknown, a key is malformed, or
    /// the key count exceeds [`Limits::max_game_event_keys`].
    pub fn decode<'a>(
        &'a self,
        event: &GameEvent<'a>,
    ) -> Result<DecodedGameEvent<'a>, GameEventError> {
        let event_id = event.eventid.ok_or(GameEventError::MissingEventId)?;
        let descriptor = self
            .descriptors
            .get(&event_id)
            .ok_or(GameEventError::UnknownEvent { eventid: event_id })?;

        let mut fields = Vec::new();
        for (index, key) in event.keys().enumerate() {
            if index >= self.limits.max_game_event_keys {
                return Err(GameEventError::Limit {
                    what: "game event keys",
                    limit: self.limits.max_game_event_keys,
                });
            }
            let key = key?;
            let name = descriptor
                .keys
                .get(index)
                .map_or("", |desc_key| desc_key.name.as_ref());
            fields.push(GameEventField {
                name,
                value: decode_key_value(&key),
            });
        }

        Ok(DecodedGameEvent {
            event_id,
            name: event.event_name.unwrap_or(&descriptor.name),
            server_tick: event.server_tick,
            fields,
        })
    }
}

fn descriptor_cost(descriptor: &Descriptor) -> usize {
    let mut bytes = DESCRIPTOR_OVERHEAD_BYTES.saturating_add(descriptor.name.len());
    for key in &descriptor.keys {
        bytes = bytes
            .saturating_add(KEY_OVERHEAD_BYTES)
            .saturating_add(key.name.len());
    }
    bytes
}

fn decode_key_value<'a>(key: &GameEventKey<'a>) -> GameEventValue<'a> {
    match key.key_type {
        Some(1) => key
            .val_string
            .map_or(GameEventValue::Empty, GameEventValue::String),
        Some(2) => key
            .val_float
            .map_or(GameEventValue::Empty, GameEventValue::Float),
        Some(3) => key
            .val_long
            .map_or(GameEventValue::Empty, GameEventValue::Long),
        Some(4) => key
            .val_short
            .map_or(GameEventValue::Empty, GameEventValue::Short),
        Some(5) => key
            .val_byte
            .map_or(GameEventValue::Empty, GameEventValue::Byte),
        Some(6) => key
            .val_bool
            .map_or(GameEventValue::Empty, GameEventValue::Bool),
        Some(7) => key
            .val_uint64
            .map_or(GameEventValue::Empty, GameEventValue::U64),
        _ => fallback_key_value(key),
    }
}

fn fallback_key_value<'a>(key: &GameEventKey<'a>) -> GameEventValue<'a> {
    if let Some(value) = key.val_string {
        GameEventValue::String(value)
    } else if let Some(value) = key.val_float {
        GameEventValue::Float(value)
    } else if let Some(value) = key.val_long {
        GameEventValue::Long(value)
    } else if let Some(value) = key.val_short {
        GameEventValue::Short(value)
    } else if let Some(value) = key.val_byte {
        GameEventValue::Byte(value)
    } else if let Some(value) = key.val_bool {
        GameEventValue::Bool(value)
    } else if let Some(value) = key.val_uint64 {
        GameEventValue::U64(value)
    } else {
        GameEventValue::Empty
    }
}
