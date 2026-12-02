//! What reading may take. Every loop and every allocation of this crate is bounded by one of
//! these, so no input makes a reader run forever or reserve memory a real file never needs.

macro_rules! define_limits {
    ($(
        $(#[$const_meta:meta])*
        $const_name:ident : $ty:ty = $val:expr;
        $(#[$field_meta:meta])*
        $field_name:ident,
    )+) => {
        $(
            $(#[$const_meta])*
            pub const $const_name: $ty = $val;
        )+

        /// The bounds one reading runs under; [`Limits::DEFAULT`] holds the constants of this
        /// module. Lower a field to read untrusted files with less memory, or use small values in
        /// a test.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct Limits {
            $(
                $(#[$field_meta])*
                pub $field_name: $ty,
            )+
        }

        impl Limits {
            /// The limits of this module's constants.
            pub const DEFAULT: Self = Self {
                $($field_name: $const_name,)+
            };
        }
    };
}

define_limits! {
    /// Largest file [`Demo::parse`](crate::Demo::parse) accepts. A long match is a few hundred
    /// MiB once its payloads are decompressed; offsets in the file header are 32-bit anyway.
    MAX_FILE_BYTES: usize = 1 << 30;
    /// Largest file, in bytes.
    max_file_bytes,

    /// Largest payload a frame stores (compressed, when it is compressed).
    MAX_PAYLOAD_BYTES: usize = 64 << 20;
    /// Largest payload a frame stores, in bytes.
    max_payload_bytes,

    /// Largest payload a frame decompresses to; also the largest packet read.
    MAX_DECOMPRESSED_BYTES: usize = 64 << 20;
    /// Largest payload a frame decompresses to, in bytes.
    max_decompressed_bytes,

    /// Most frames one file iterates. A frame takes at least 3 bytes, so the file size bounds
    /// this too; real matches have a few hundred thousand.
    MAX_FRAMES: u64 = 1 << 24;
    /// Most frames in one file.
    max_frames,

    /// Most net messages one packet iterates. A message takes at least 14 bits, so the packet size
    /// bounds this too; real packets have a few thousand at the most.
    MAX_NET_MESSAGES: usize = 1 << 20;
    /// Most net messages in one packet.
    max_net_messages,

    /// Largest single forward tick jump [`TickClock`](crate::TickClock) accepts.
    /// Real replays advance by 2 ticks per snapshot at 30 Hz; 65,536 ticks (~36 min) allows long
    /// pauses while preventing a single jump from fabricating billions of synthetic ticks.
    MAX_TICK_JUMP: u32 = 1 << 16;
    /// Largest single forward tick jump [`TickClock`](crate::TickClock) accepts.
    max_tick_jump,

    /// Most string tables alive at once. Real matches have a few dozen.
    MAX_STRING_TABLES: usize = 256;
    /// Most string tables alive at once.
    max_string_tables,

    /// Most entries one string table holds, and most one message changes. Real tables have up to a
    /// few thousand.
    MAX_STRING_TABLE_ENTRIES: usize = 1 << 17;
    /// Most entries in one string table, and in one message that changes it.
    max_string_table_entries,

    /// Largest value of one string table entry, decompressed. A real one is a few kilobytes.
    MAX_STRING_TABLE_VALUE_BYTES: usize = 1 << 20;
    /// Largest decompressed value of a string table entry, in bytes.
    max_string_table_value_bytes,

    /// Most bytes all string tables store together (keys, values and a fixed cost per entry).
    MAX_STRING_TABLES_BYTES: usize = 256 << 20;
    /// Most bytes all string tables store together.
    max_string_tables_bytes,

    /// Most symbols a flattened serializer message holds. Real ones have a few thousand.
    MAX_SYMBOLS: usize = 1 << 16;
    /// Most symbols in a flattened serializer message.
    max_symbols,

    /// Longest symbol (a name or a type), in bytes. Real ones have under a hundred.
    MAX_SYMBOL_BYTES: usize = 256;
    /// Longest symbol in a flattened serializer message, in bytes.
    max_symbol_bytes,

    /// Most serializers a flattened serializer message holds. Real ones have a few thousand.
    MAX_SERIALIZERS: usize = 1 << 14;
    /// Most serializers in a flattened serializer message.
    max_serializers,

    /// Most fields a flattened serializer message holds. Real ones have some ten thousand.
    MAX_SERIALIZER_FIELDS: usize = 1 << 17;
    /// Most fields in a flattened serializer message.
    max_serializer_fields,

    /// Most fields all serializers of a message list together (a field is listed by every
    /// serializer that has it). Real ones have some hundred thousand.
    MAX_FIELD_LISTINGS: usize = 1 << 22;
    /// Most fields the serializers of a flattened serializer message list together.
    max_field_listings,

    /// Most alternative serializers one polymorphic pointer has.
    MAX_POLYMORPHIC_TYPES: usize = 256;
    /// Most alternative serializers of one polymorphic pointer.
    max_polymorphic_types,

    /// Most classes a class table holds, and the greatest class id plus one.
    MAX_CLASSES: usize = 1 << 16;
    /// Most classes in a class table; class ids are below it.
    max_classes,

    /// Most values all entity states of a match store together: the entities, their baselines and
    /// the parsed class baselines. A value takes some 40 bytes, so the limit is a couple of
    /// hundred megabytes. Real matches store up to a few hundred thousand.
    MAX_ENTITY_VALUES: usize = 1 << 22;
    /// Most values all entity states store together.
    max_entity_values,

    /// Most bytes all entity states of a match store together (keys, values and payload bytes).
    MAX_ENTITY_BYTES: usize = 256 << 20;
    /// Most bytes all entity states store together.
    max_entity_bytes,

    /// Longest string field [`Entities`](crate::Entities) accepts, in bytes (excluding NUL).
    /// Source 2 strings are usually short, while long descriptions or chat strings can exceed 512
    /// bytes.
    MAX_ENTITY_STRING_BYTES: usize = 4096;
    /// Longest string field an entity stores, in bytes.
    max_entity_string_bytes,

    /// Most packet entities messages held back until the update they are a delta from has been
    /// read.
    MAX_DEFERRED_PACKETS: usize = 20;
    /// Most packet entities messages held back at once.
    max_deferred_packets,

    /// Most bytes held by deferred packet entities messages at once.
    MAX_DEFERRED_BYTES: usize = 64 << 20;
    /// Most bytes held by deferred packet entities messages at once.
    max_deferred_bytes,

    /// Most game event descriptors registered in one [`GameEvents`](crate::GameEvents) registry.
    MAX_GAME_EVENT_DESCRIPTORS: usize = 1024;
    /// Most game event descriptors registered in one [`GameEvents`](crate::GameEvents) registry.
    max_game_event_descriptors,

    /// Most keys one game event descriptor or game event message may carry.
    MAX_GAME_EVENT_KEYS: usize = 64;
    /// Most keys one game event descriptor or game event message may carry.
    max_game_event_keys,

    /// Most bytes a [`GameEvents`](crate::GameEvents) registry stores for descriptor and key
    /// names.
    MAX_GAME_EVENTS_BYTES: usize = 1 << 20;
    /// Most bytes a [`GameEvents`](crate::GameEvents) registry stores for names and metadata.
    max_game_events_bytes,

    /// Most combat log entries one `CDOTAUserMsg_CombatLogBulkData` message may carry.
    MAX_COMBAT_LOG_ENTRIES_PER_MESSAGE: usize = 4096;
    /// Most combat log entries one `CDOTAUserMsg_CombatLogBulkData` message may carry.
    max_combat_log_entries_per_message,

    /// Most assist player ids one `CMsgDOTACombatLogEntry` may carry.
    MAX_COMBAT_LOG_ASSIST_PLAYERS: usize = 32;
    /// Most assist player ids one `CMsgDOTACombatLogEntry` may carry.
    max_combat_log_assist_players,
}

const _: () = assert!(MAX_PAYLOAD_BYTES <= MAX_FILE_BYTES);
const _: () = assert!(MAX_DECOMPRESSED_BYTES <= MAX_FILE_BYTES);
const _: () = assert!(MAX_PAYLOAD_BYTES <= u32::MAX as usize);
const _: () = assert!(MAX_STRING_TABLE_VALUE_BYTES <= MAX_STRING_TABLES_BYTES);
const _: () = assert!(MAX_DECOMPRESSED_BYTES <= MAX_DEFERRED_BYTES);
const _: () = assert!(MAX_ENTITY_STRING_BYTES <= MAX_ENTITY_BYTES);

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}
