//! What reading may take. Every loop and every allocation of this crate is bounded by one of
//! these, so no input makes a reader run forever or reserve memory a real file never needs.

/// Largest file [`Demo::parse`](crate::Demo::parse) accepts. A long match is a few hundred
/// MiB once its payloads are decompressed; offsets in the file header are 32-bit anyway.
pub const MAX_FILE_BYTES: usize = 1 << 30;
/// Largest payload a frame stores (compressed, when it is compressed).
pub const MAX_PAYLOAD_BYTES: usize = 64 << 20;
/// Largest payload a frame decompresses to; also the largest packet read.
pub const MAX_DECOMPRESSED_BYTES: usize = 64 << 20;
/// Most frames one file iterates. A frame takes at least 3 bytes, so the file size bounds
/// this too; real matches have a few hundred thousand.
pub const MAX_FRAMES: u64 = 1 << 24;
/// Most net messages one packet iterates. A message takes at least 14 bits, so the packet size
/// bounds this too; real packets have a few thousand at the most.
pub const MAX_NET_MESSAGES: usize = 1 << 20;
/// Largest single forward tick jump [`TickClock`](crate::TickClock) accepts.
/// Real replays advance by 2 ticks per snapshot at 30 Hz; 65,536 ticks (~36 min) allows long
/// pauses while preventing a single jump from fabricating billions of synthetic ticks.
pub const MAX_TICK_JUMP: u32 = 1 << 16;

/// Most string tables alive at once. Real matches have a few dozen.
pub const MAX_STRING_TABLES: usize = 256;
/// Most entries one string table holds, and most one message changes. Real tables have up to a
/// few thousand.
pub const MAX_STRING_TABLE_ENTRIES: usize = 1 << 17;
/// Largest value of one string table entry, decompressed. A real one is a few kilobytes.
pub const MAX_STRING_TABLE_VALUE_BYTES: usize = 1 << 20;
/// Most bytes all string tables store together (keys, values and a fixed cost per entry).
pub const MAX_STRING_TABLES_BYTES: usize = 256 << 20;

/// Most symbols a flattened serializer message holds. Real ones have a few thousand.
pub const MAX_SYMBOLS: usize = 1 << 16;
/// Longest symbol (a name or a type), in bytes. Real ones have under a hundred.
pub const MAX_SYMBOL_BYTES: usize = 256;
/// Most serializers a flattened serializer message holds. Real ones have a few thousand.
pub const MAX_SERIALIZERS: usize = 1 << 14;
/// Most fields a flattened serializer message holds. Real ones have some ten thousand.
pub const MAX_SERIALIZER_FIELDS: usize = 1 << 17;
/// Most fields all serializers of a message list together (a field is listed by every serializer
/// that has it). Real ones have some hundred thousand.
pub const MAX_FIELD_LISTINGS: usize = 1 << 22;
/// Most alternative serializers one polymorphic pointer has.
pub const MAX_POLYMORPHIC_TYPES: usize = 256;
/// Most classes a class table holds, and the greatest class id plus one.
pub const MAX_CLASSES: usize = 1 << 16;

/// Most values all entity states of a match store together: the entities, their baselines and
/// the parsed class baselines. A value takes some 40 bytes, so the limit is a couple of hundred
/// megabytes. Real matches store up to a few hundred thousand.
pub const MAX_ENTITY_VALUES: usize = 1 << 22;
/// Most bytes all entity states of a match store together (keys, values and payload bytes).
pub const MAX_ENTITY_BYTES: usize = 256 << 20;
/// Most packet entities messages held back until the update they are a delta from has been read.
pub const MAX_DEFERRED_PACKETS: usize = 20;
/// Most bytes held by deferred packet entities messages at once.
pub const MAX_DEFERRED_BYTES: usize = 64 << 20;

/// Most game event descriptors registered in one [`GameEvents`](crate::GameEvents) registry.
pub const MAX_GAME_EVENT_DESCRIPTORS: usize = 1024;
/// Most keys one game event descriptor or game event message may carry.
pub const MAX_GAME_EVENT_KEYS: usize = 64;
/// Most bytes a [`GameEvents`](crate::GameEvents) registry stores for descriptor and key names.
pub const MAX_GAME_EVENTS_BYTES: usize = 1 << 20;

/// Most combat log entries one `CDOTAUserMsg_CombatLogBulkData` message may carry.
pub const MAX_COMBAT_LOG_ENTRIES_PER_MESSAGE: usize = 4096;
/// Most assist player ids one `CMsgDOTACombatLogEntry` may carry.
pub const MAX_COMBAT_LOG_ASSIST_PLAYERS: usize = 32;

const _: () = assert!(MAX_PAYLOAD_BYTES <= MAX_FILE_BYTES);
const _: () = assert!(MAX_DECOMPRESSED_BYTES <= MAX_FILE_BYTES);
const _: () = assert!(MAX_PAYLOAD_BYTES <= u32::MAX as usize);

const _: () = assert!(MAX_STRING_TABLE_VALUE_BYTES <= MAX_STRING_TABLES_BYTES);
const _: () = assert!(MAX_DECOMPRESSED_BYTES <= MAX_DEFERRED_BYTES);

/// The bounds one reading runs under; [`Limits::DEFAULT`] holds the constants of this module.
/// Lower a field to read untrusted files with less memory, or use small values in a test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Largest file, in bytes.
    pub max_file_bytes: usize,
    /// Largest payload a frame stores, in bytes.
    pub max_payload_bytes: usize,
    /// Largest payload a frame decompresses to, in bytes.
    pub max_decompressed_bytes: usize,
    /// Most frames in one file.
    pub max_frames: u64,
    /// Most net messages in one packet.
    pub max_net_messages: usize,
    /// Largest single forward tick jump [`TickClock`](crate::TickClock) accepts.
    pub max_tick_jump: u32,
    /// Most string tables alive at once.
    pub max_string_tables: usize,
    /// Most entries in one string table, and in one message that changes it.
    pub max_string_table_entries: usize,
    /// Largest decompressed value of a string table entry, in bytes.
    pub max_string_table_value_bytes: usize,
    /// Most bytes all string tables store together.
    pub max_string_tables_bytes: usize,
    /// Most symbols in a flattened serializer message.
    pub max_symbols: usize,
    /// Longest symbol in a flattened serializer message, in bytes.
    pub max_symbol_bytes: usize,
    /// Most serializers in a flattened serializer message.
    pub max_serializers: usize,
    /// Most fields in a flattened serializer message.
    pub max_serializer_fields: usize,
    /// Most fields the serializers of a flattened serializer message list together.
    pub max_field_listings: usize,
    /// Most alternative serializers of one polymorphic pointer.
    pub max_polymorphic_types: usize,
    /// Most classes in a class table; class ids are below it.
    pub max_classes: usize,
    /// Most values all entity states store together.
    pub max_entity_values: usize,
    /// Most bytes all entity states store together.
    pub max_entity_bytes: usize,
    /// Most packet entities messages held back at once.
    pub max_deferred_packets: usize,
    /// Most bytes held by deferred packet entities messages at once.
    pub max_deferred_bytes: usize,
    /// Most game event descriptors registered in one [`GameEvents`](crate::GameEvents) registry.
    pub max_game_event_descriptors: usize,
    /// Most keys one game event descriptor or game event message may carry.
    pub max_game_event_keys: usize,
    /// Most bytes a [`GameEvents`](crate::GameEvents) registry stores for names and metadata.
    pub max_game_events_bytes: usize,
    /// Most combat log entries one `CDOTAUserMsg_CombatLogBulkData` message may carry.
    pub max_combat_log_entries_per_message: usize,
    /// Most assist player ids one `CMsgDOTACombatLogEntry` may carry.
    pub max_combat_log_assist_players: usize,
}

impl Limits {
    /// The limits of this module's constants.
    pub const DEFAULT: Self = Self {
        max_file_bytes: MAX_FILE_BYTES,
        max_payload_bytes: MAX_PAYLOAD_BYTES,
        max_decompressed_bytes: MAX_DECOMPRESSED_BYTES,
        max_frames: MAX_FRAMES,
        max_net_messages: MAX_NET_MESSAGES,
        max_tick_jump: MAX_TICK_JUMP,
        max_string_tables: MAX_STRING_TABLES,
        max_string_table_entries: MAX_STRING_TABLE_ENTRIES,
        max_string_table_value_bytes: MAX_STRING_TABLE_VALUE_BYTES,
        max_string_tables_bytes: MAX_STRING_TABLES_BYTES,
        max_symbols: MAX_SYMBOLS,
        max_symbol_bytes: MAX_SYMBOL_BYTES,
        max_serializers: MAX_SERIALIZERS,
        max_serializer_fields: MAX_SERIALIZER_FIELDS,
        max_field_listings: MAX_FIELD_LISTINGS,
        max_polymorphic_types: MAX_POLYMORPHIC_TYPES,
        max_classes: MAX_CLASSES,
        max_entity_values: MAX_ENTITY_VALUES,
        max_entity_bytes: MAX_ENTITY_BYTES,
        max_deferred_packets: MAX_DEFERRED_PACKETS,
        max_deferred_bytes: MAX_DEFERRED_BYTES,
        max_game_event_descriptors: MAX_GAME_EVENT_DESCRIPTORS,
        max_game_event_keys: MAX_GAME_EVENT_KEYS,
        max_game_events_bytes: MAX_GAME_EVENTS_BYTES,
        max_combat_log_entries_per_message: MAX_COMBAT_LOG_ENTRIES_PER_MESSAGE,
        max_combat_log_assist_players: MAX_COMBAT_LOG_ASSIST_PLAYERS,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}
