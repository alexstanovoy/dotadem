//! The net messages of packets.

messages! { NETWORK_BASE_TYPES in "networkbasetypes.proto";
    /// `net_Tick`: the server tick the packet belongs to.
    Tick<'a> = "CNETMsg_Tick" {
        optional { tick: u32 = 1 }
    }

    /// A Source 2 vector.
    Vector<'a> = "CMsgVector" {
        optional { x: f32 = 1, y: f32 = 2, z: f32 = 3, w: f32 = 4 }
    }

    /// A Source 2 two-dimensional vector.
    Vector2D<'a> = "CMsgVector2D" {
        optional { x: f32 = 1, y: f32 = 2 }
    }

    /// A Source 2 Euler angle.
    QAngle<'a> = "CMsgQAngle" {
        optional { x: f32 = 1, y: f32 = 2, z: f32 = 3 }
    }

    /// A Source 2 quaternion.
    Quaternion<'a> = "CMsgQuaternion" {
        optional { x: f32 = 1, y: f32 = 2, z: f32 = 3, w: f32 = 4 }
    }
}

messages! { NET_MESSAGES in "netmessages.proto";
    /// `svc_ServerInfo`: what the server is and how its classes and clock are set up.
    ServerInfo<'a> = "CSVCMsg_ServerInfo" {
        optional {
            protocol: i32 = 1,
            server_count: i32 = 2,
            is_dedicated: bool = 3,
            is_hltv: bool = 4,
            max_clients: i32 = 10,
            max_classes: i32 = 11,
            player_slot: i32 = 12,
            tick_interval: f32 = 13,
            game_dir: &'a str = 14,
            map_name: &'a str = 15,
        }
    }

    /// A class of entities by its id.
    ClassEntry<'a> = "CSVCMsg_ClassInfo.class_t" {
        optional {
            class_id: i32 = 1,
            class_name: &'a str = 3,
        }
    }

    /// `svc_ClassInfo`: the entity classes.
    ClassInfo<'a> = "CSVCMsg_ClassInfo" {
        optional { create_on_client: bool = 1 }
        messages { classes: ClassEntry = 2 }
    }

    /// `svc_CreateStringTable`: a table and its first rows.
    CreateStringTable<'a> = "CSVCMsg_CreateStringTable" {
        optional {
            name: &'a str = 1,
            num_entries: i32 = 2,
            user_data_fixed_size: bool = 3,
            user_data_size: i32 = 4,
            user_data_size_bits: i32 = 5,
            flags: i32 = 6,
            string_data: &'a [u8] = 7,
            uncompressed_size: i32 = 8,
            data_compressed: bool = 9,
            using_varint_bitcounts: bool = 10,
        }
    }

    /// `svc_UpdateStringTable`: changes to the rows of a table.
    UpdateStringTable<'a> = "CSVCMsg_UpdateStringTable" {
        optional {
            table_id: i32 = 1,
            num_changed_entries: i32 = 2,
            string_data: &'a [u8] = 3,
        }
    }

    /// `svc_ClearAllStringTables`.
    ClearAllStringTables<'a> = "CSVCMsg_ClearAllStringTables" {
        optional {
            mapname: &'a str = 1,
            create_tables_skipped: bool = 3,
        }
    }

    /// The baseline an entity takes instead of the one of its class.
    AlternateBaseline<'a> = "CSVCMsg_PacketEntities.alternate_baseline_t" {
        optional {
            entity_index: i32 = 1,
            baseline_index: i32 = 2,
        }
    }

    /// `svc_PacketEntities`: the entities that were created, updated or deleted. The entity
    /// data is a bit stream, see the entity stage of the crate.
    PacketEntities<'a> = "CSVCMsg_PacketEntities" {
        optional {
            max_entries: i32 = 1,
            updated_entries: i32 = 2,
            legacy_is_delta: bool = 3,
            update_baseline: bool = 4,
            baseline: i32 = 5,
            delta_from: i32 = 6,
            entity_data: &'a [u8] = 7,
            pending_full_frame: bool = 8,
            active_spawngroup_handle: u32 = 9,
            max_spawngroup_creationsequence: u32 = 10,
            last_cmd_number_executed: u32 = 11,
            server_tick: u32 = 12,
            serialized_entities: &'a [u8] = 13,
            has_pvs_vis_bits_deprecated: u32 = 16,
        }
        messages { alternate_baselines: AlternateBaseline = 15 }
    }

    /// A field's alternative serializer, when the field is a pointer that may point to several.
    PolymorphicType<'a> = "ProtoFlattenedSerializerField_t.polymorphic_field_t" {
        optional {
            polymorphic_field_serializer_name_sym: i32 = 1,
            polymorphic_field_serializer_version: i32 = 2,
        }
    }

    /// Enum signedness metadata carried by a flattened serializer field.
    ProtoEnumInfo<'a> = "ProtoFlattenedSerializerField_t.proto_enum_info_t" {
        optional {
            is_signed_enum: bool = 1,
        }
    }

    /// A field of a flattened serializer: its type, name and how it is encoded. Names are
    /// indices into the symbols of the message.
    SerializerFieldEntry<'a> = "ProtoFlattenedSerializerField_t" {
        optional {
            var_type_sym: i32 = 1,
            var_name_sym: i32 = 2,
            bit_count: i32 = 3,
            low_value: f32 = 4,
            high_value: f32 = 5,
            encode_flags: i32 = 6,
            field_serializer_name_sym: i32 = 7,
            field_serializer_version: i32 = 8,
            send_node_sym: i32 = 9,
            var_encoder_sym: i32 = 10,
            var_serializer_sym: i32 = 12,
        }
        message { var_enum_info: ProtoEnumInfo = 13 }
        messages { polymorphic_types: PolymorphicType = 11 }
    }

    /// Coordinate and angle bit-width parameters carried by `CSVCMsg_FlattenedSerializer`.
    ProtoCoordSizeParams<'a> = "ProtoCoordSizeParams_t" {
        optional {
            coord_integer_bits: i32 = 1,
            coord_fractional_bits: i32 = 2,
            coord_integer_bits_mp: i32 = 3,
            coord_fractional_bits_mp: i32 = 4,
            normal_fractional_bits: i32 = 5,
            angle_bits: i32 = 6,
        }
    }

    /// A flattened serializer: a name, a version and the indices of its fields.
    SerializerEntry<'a> = "ProtoFlattenedSerializer_t" {
        optional {
            serializer_name_sym: i32 = 1,
            serializer_version: i32 = 2,
        }
        repeated { fields_index: i32 = 3 }
    }

    /// `svc_FlattenedSerializer`, also the content of `DEM_SendTables`: the layouts of the
    /// entity classes.
    FlattenedSerializer<'a> = "CSVCMsg_FlattenedSerializer" {
        repeated { symbols: &'a str = 2 }
        message { coord_size_params: ProtoCoordSizeParams = 4 }
        messages {
            serializers: SerializerEntry = 1,
            fields: SerializerFieldEntry = 3,
        }
    }

    /// `svc_UserMessage`: a user message wrapped in a net message. Dota 2 sends its user messages
    /// as net messages of their own kind instead.
    UserMessage<'a> = "CSVCMsg_UserMessage" {
        optional {
            msg_type: i32 = 1,
            msg_data: &'a [u8] = 2,
            passthrough: i32 = 3,
        }
    }
}

messages! { GAME_EVENTS in "gameevents.proto";
    /// A key definition inside a game event descriptor.
    GameEventDescriptorKey<'a> = "CMsgSource1LegacyGameEventList.key_t" {
        optional {
            key_type as "type": i32 = 1,
            name: &'a str = 2,
        }
    }

    /// A game event's description in the list.
    GameEventDescriptor<'a> = "CMsgSource1LegacyGameEventList.descriptor_t" {
        optional {
            eventid: i32 = 1,
            name: &'a str = 2,
        }
        messages { keys: GameEventDescriptorKey = 3 }
    }

    /// `GE_Source1LegacyGameEventList`: the game events the server sends, by id.
    GameEventList<'a> = "CMsgSource1LegacyGameEventList" {
        messages { descriptors: GameEventDescriptor = 1 }
    }

    /// One typed key value inside a game event.
    GameEventKey<'a> = "CMsgSource1LegacyGameEvent.key_t" {
        optional {
            key_type as "type": i32 = 1,
            val_string: &'a str = 2,
            val_float: f32 = 3,
            val_long: i32 = 4,
            val_short: i32 = 5,
            val_byte: i32 = 6,
            val_bool: bool = 7,
            val_uint64: u64 = 8,
        }
    }

    /// `GE_Source1LegacyGameEvent`: one game event with its positional key values.
    GameEvent<'a> = "CMsgSource1LegacyGameEvent" {
        optional {
            event_name: &'a str = 1,
            eventid: i32 = 2,
            server_tick: i32 = 4,
            passthrough: i32 = 5,
        }
        messages { keys: GameEventKey = 3 }
    }
}
