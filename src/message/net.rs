//! The net messages of packets.

pub use crate::kinds::{signon_states::SignonState, voice_data_formats::VoiceDataFormat};

use super::{Fixed32, Fixed64, Sint32};

messages! { NETWORK_BASE_TYPES in "networkbasetypes.proto";
    /// `net_Tick`: the server tick the packet belongs to.
    Tick<'a> = "CNETMsg_Tick" {
        optional {
            tick: u32 = 1,
            host_computationtime: u32 = 4,
            host_computationtime_std_deviation: u32 = 5,
            legacy_host_loss: u32 = 7,
            host_unfiltered_frametime: u32 = 8,
            hltv_replay_flags: u32 = 9,
            expected_long_tick: u32 = 10,
            expected_long_tick_reason: &'a str = 11,
            host_frame_dropped_pct_x10: u32 = 12,
            host_frame_irregular_arrival_pct_x10: u32 = 13,
        }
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

    /// A single console variable key-value pair inside `net_SetConVar`.
    CVar<'a> = "CMsg_CVars.CVar" {
        optional {
            name: &'a str = 1,
            value: &'a str = 2,
        }
    }

    /// A list of console variables inside `net_SetConVar`.
    CVars<'a> = "CMsg_CVars" {
        messages { cvars: CVar = 1 }
    }

    /// `net_SetConVar`: console variables replicated by the server.
    SetConVar<'a> = "CNETMsg_SetConVar" {
        message { convars: CVars = 1 }
    }

    /// `net_SignonState`: connection and map-load progression state.
    SignonStateMessage<'a> = "CNETMsg_SignonState" {
        optional {
            signon_state: SignonState = 1,
            spawn_count: u32 = 2,
            num_server_players: u32 = 3,
            map_name: &'a str = 5,
            addons: &'a str = 6,
        }
        repeated { players_networkids: &'a str = 4 }
    }

    /// `net_SpawnGroup_Load`: loads a map/world spawn group.
    SpawnGroupLoad<'a> = "CNETMsg_SpawnGroup_Load" {
        optional {
            worldname: &'a str = 1,
            entitylumpname: &'a str = 2,
            entityfiltername: &'a str = 3,
            spawngrouphandle: u32 = 4,
            spawngroupownerhandle: u32 = 5,
            spawngroupmanifest: &'a [u8] = 8,
            flags: u32 = 9,
            tickcount: i32 = 10,
            manifestincomplete: bool = 11,
            localnamefixup: &'a str = 12,
            parentnamefixup: &'a str = 13,
            manifestloadpriority: i32 = 14,
            worldgroupid: u32 = 15,
            creationsequence: u32 = 16,
            savegamefilename: &'a str = 17,
            spawngroupparenthandle: u32 = 18,
            leveltransition: bool = 19,
            worldgroupname: &'a str = 20,
        }
        message {
            world_offset_pos: Vector = 6,
            world_offset_angle: QAngle = 7,
        }
    }

    /// `net_SpawnGroup_ManifestUpdate`: incremental spawn group manifest chunk.
    SpawnGroupManifestUpdate<'a> = "CNETMsg_SpawnGroup_ManifestUpdate" {
        optional {
            spawngrouphandle: u32 = 1,
            spawngroupmanifest: &'a [u8] = 2,
            manifestincomplete: bool = 3,
        }
    }

    /// `net_SpawnGroup_SetCreationTick`: records the creation tick of a spawn group.
    SpawnGroupSetCreationTick = "CNETMsg_SpawnGroup_SetCreationTick" {
        optional {
            spawngrouphandle: u32 = 1,
            tickcount: i32 = 2,
            creationsequence: u32 = 3,
        }
    }

    /// `net_SpawnGroup_Unload`: unloads a spawn group.
    SpawnGroupUnload = "CNETMsg_SpawnGroup_Unload" {
        optional {
            spawngrouphandle: u32 = 1,
            flags: u32 = 2,
            tickcount: i32 = 3,
        }
    }

    /// `net_SpawnGroup_LoadCompleted`: signals a spawn group finished loading.
    SpawnGroupLoadCompleted = "CNETMsg_SpawnGroup_LoadCompleted" {
        optional { spawngrouphandle: u32 = 1 }
    }

    /// Named quantized float encoder alias in `CSVCMsg_GameSessionConfiguration`.
    QuantizedFloatEncoderAlias<'a> = "QuantizedFloatEncoderAlias_t" {
        optional {
            name: &'a str = 1,
            bit_count: i32 = 2,
            encode_flags: i32 = 3,
            min_value: f32 = 4,
            max_value: f32 = 5,
            validate: bool = 6,
        }
    }

    /// Game session configuration nested inside `svc_ServerInfo`.
    GameSessionConfiguration<'a> = "CSVCMsg_GameSessionConfiguration" {
        optional {
            is_multiplayer: bool = 1,
            is_loadsavegame: bool = 2,
            is_background_map: bool = 3,
            is_headless: bool = 4,
            min_client_limit: u32 = 5,
            max_client_limit: u32 = 6,
            max_clients: u32 = 7,
            tick_interval: u32 as Fixed32 = 8,
            hostname: &'a str = 9,
            savegamename: &'a str = 10,
            s1_mapname: &'a str = 11,
            gamemode: &'a str = 12,
            server_ip_address: &'a str = 13,
            data: &'a [u8] = 14,
            is_localonly: bool = 15,
            is_transition: bool = 16,
            previouslevel: &'a str = 17,
            landmarkname: &'a str = 18,
            no_steam_server: bool = 19,
            max_coord: f32 = 21,
        }
        messages { quantized_float_encoder_aliases: QuantizedFloatEncoderAlias = 20 }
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
            c_os: i32 = 6,
            max_clients: i32 = 10,
            max_classes: i32 = 11,
            player_slot: i32 = 12,
            tick_interval: f32 = 13,
            game_dir: &'a str = 14,
            map_name: &'a str = 15,
            sky_name: &'a str = 16,
            host_name: &'a str = 17,
            addon_name: &'a str = 18,
            game_session_manifest: &'a [u8] = 20,
        }
        message { game_session_config: GameSessionConfiguration = 19 }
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

    /// Non-transmitted entity headers carried by `CSVCMsg_PacketEntities`.
    NonTransmittedEntities<'a> = "CSVCMsg_PacketEntities.non_transmitted_entities_t" {
        optional {
            header_count: i32 = 1,
            data: &'a [u8] = 2,
        }
    }

    /// Out-of-PVS entity updates carried by `CSVCMsg_PacketEntities`.
    OutOfPvsEntityUpdates<'a> = "CSVCMsg_PacketEntities.outofpvs_entity_updates_t" {
        optional {
            count: i32 = 1,
            data: &'a [u8] = 2,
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
            last_cmd_number_recv_delta: i32 as Sint32 = 17,
            cq_starved_command_ticks: u32 = 20,
            cq_discarded_command_ticks: u32 = 21,
        }
        message {
            non_transmitted_entities: NonTransmittedEntities = 19,
            outofpvs_entity_updates: OutOfPvsEntityUpdates = 23,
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

    /// `svc_SetPause`: toggles server pause state.
    SetPause = "CSVCMsg_SetPause" {
        optional { paused: bool = 1 }
    }

    /// `svc_VoiceInit`: initializes voice codec parameters.
    VoiceInit<'a> = "CSVCMsg_VoiceInit" {
        optional {
            quality: i32 = 1,
            codec: &'a str = 2,
            version: i32 = 3,
        }
    }

    /// Encoded voice audio payload nested inside `svc_VoiceData`.
    VoiceAudio<'a> = "CMsgVoiceAudio" {
        optional {
            format: VoiceDataFormat = 1,
            voice_data: &'a [u8] = 2,
            sequence_bytes: i32 = 3,
            section_number: u32 = 4,
            sample_rate: u32 = 5,
            uncompressed_sample_offset: u32 = 6,
            num_packets: u32 = 7,
            voice_level: f32 = 9,
        }
        repeated { packet_offsets: u32 = 8 packed }
    }

    /// `svc_VoiceData`: broadcaster or player voice audio packet.
    VoiceData<'a> = "CSVCMsg_VoiceData" {
        optional {
            client_deprecated: i32 = 2,
            proximity: bool = 3,
            xuid: u64 as Fixed64 = 4,
            audible_mask: i32 = 5,
            tick: u32 = 6,
            passthrough: i32 = 7,
            entity: i32 = 8,
            caster: bool = 9,
        }
        message { audio: VoiceAudio = 1 }
    }

    /// `svc_HLTVStatus`: SourceTV relay spectator and proxy counts.
    HltvStatus<'a> = "CSVCMsg_HLTVStatus" {
        optional {
            master: &'a str = 1,
            clients: i32 = 2,
            slots: i32 = 3,
            proxies: i32 = 4,
        }
    }
}

messages! { BASE_USER_MESSAGES in "usermessages.proto";
    /// `UM_SayText2`: localized chat line with up to four parameters.
    SayText2<'a> = "CUserMessageSayText2" {
        optional {
            entityindex: i32 = 1,
            chat: bool = 2,
            messagename: &'a str = 3,
            param1: &'a str = 4,
            param2: &'a str = 5,
            param3: &'a str = 6,
            param4: &'a str = 7,
            textallchat: bool = 8,
        }
    }

    /// `UM_VoiceMask`: voice channel enable and mute masks.
    VoiceMask<'a> = "CUserMessageVoiceMask" {
        optional { mod_enable: bool = 3 }
        repeated {
            gamerules_masks: u32 = 1,
            ban_masks: u32 = 2,
        }
    }

    /// `UM_SendAudio`: plays or stops a named audio clip (such as announcer voice lines).
    SendAudio<'a> = "CUserMessageSendAudio" {
        optional {
            soundname: &'a str = 1,
            stop: bool = 2,
        }
    }
}

messages! { TE_MESSAGES in "te.proto";
    /// Effect parameters nested inside `TE_EffectDispatch`.
    EffectData<'a> = "CMsgEffectData" {
        optional {
            entity: u32 as Fixed32 = 5,
            otherentity: u32 as Fixed32 = 6,
            scale: f32 = 7,
            magnitude: f32 = 8,
            radius: f32 = 9,
            surfaceprop: u32 as Fixed32 = 10,
            effectindex: u64 as Fixed64 = 11,
            damagetype: u32 = 12,
            material: u32 = 13,
            hitbox: u32 = 14,
            color: u32 = 15,
            flags: u32 = 16,
            attachmentindex: i32 = 17,
            effectname: u32 = 18,
            attachmentname: u32 = 19,
        }
        message {
            origin: Vector = 1,
            start: Vector = 2,
            normal: Vector = 3,
            angles: QAngle = 4,
        }
    }

    /// `TE_EffectDispatch`: temporary-entity effect dispatch.
    EffectDispatch<'a> = "CMsgTEEffectDispatch" {
        message { effectdata: EffectData = 1 }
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
