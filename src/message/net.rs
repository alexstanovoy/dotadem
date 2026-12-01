//! The net messages of packets.

use std::iter::FusedIterator;

use crate::bits::BitReader;
use crate::entities::MAX_ENTITIES;
use crate::error::Fault;
use crate::vbkv::{VbkvError, VbkvReader};

pub use crate::kinds::{
    prefetch_types::PrefetchResourceType, signon_states::SignonState,
    split_screen_types::SplitScreenMessageType, voice_data_formats::VoiceDataFormat,
};

pub use super::te::{EffectData, EffectDispatch};
pub use super::user::{SayText2, SendAudio, VoiceMask};

use super::{Fixed32, Fixed64, Sint32, StringBytes};

messages! { NETWORK_BASE_TYPES in "networkbasetypes.proto";
    /// `net_Tick`: the server tick the packet belongs to.
    Tick<'a> = "CNETMsg_Tick" {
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

    /// A Source 2 vector.
    Vector<'a> = "CMsgVector" {
        x: f32 = 1,
        y: f32 = 2,
        z: f32 = 3,
        w: f32 = 4,
    }

    /// A Source 2 two-dimensional vector.
    Vector2D<'a> = "CMsgVector2D" { x: f32 = 1, y: f32 = 2 }

    /// A Source 2 Euler angle.
    QAngle<'a> = "CMsgQAngle" { x: f32 = 1, y: f32 = 2, z: f32 = 3 }

    /// A Source 2 quaternion.
    Quaternion<'a> = "CMsgQuaternion" {
        x: f32 = 1,
        y: f32 = 2,
        z: f32 = 3,
        w: f32 = 4,
    }

    /// A Source 2 position, scale, and orientation transform (`CMsgTransform`).
    Transform<'a> = "CMsgTransform" {
        scale: f32 = 2,
        msg position: Vector = 1,
        msg orientation: Quaternion = 3,
    }

    /// An RGBA color (`CMsgRGBA`).
    Rgba<'a> = "CMsgRGBA" {
        r: i32 = 1,
        g: i32 = 2,
        b: i32 = 3,
        a: i32 = 4,
    }

    /// Player info entry stored in the `"userinfo"` string table (`CMsgPlayerInfo`).
    PlayerInfo<'a> = "CMsgPlayerInfo" {
        name: &'a [u8] as StringBytes<'a> = 1,
        xuid: u64 as Fixed64 = 2,
        userid: i32 = 3,
        steamid: u64 as Fixed64 = 4,
        fakeplayer: bool = 5,
        ishltv: bool = 6,
        clan_member: bool = 9,
        clan_officer: bool = 10,
    }

    /// Entity target header nested inside `EM_*` entity messages (`CEntityMsg`).
    EntityMsg<'a> = "CEntityMsg" { target_entity: u32 = 1 }

    /// `net_NOP`: no-op padding message.
    Nop = "CNETMsg_NOP" {}

    /// `net_SplitScreenUser`: selects the active split-screen user slot.
    SplitScreenUser = "CNETMsg_SplitScreenUser" { slot: i32 = 1 }

    /// `net_StringCmd`: console command string sent across the net channel.
    StringCmd<'a> = "CNETMsg_StringCmd" {
        command: &'a [u8] as StringBytes<'a> = 1,
        prediction_sync: u32 = 2,
    }

    /// `net_DebugOverlay`: server-driven debug overlay geometry and annotations.
    DebugOverlay<'a> = "CNETMsg_DebugOverlay" {
        etype: i32 = 1,
        rep dimensions: f32 = 4 packed_floats,
        rep times: f32 = 5 packed_floats,
        rep bools: bool = 6 packed,
        rep uint64s: u64 = 7 packed,
        rep strings: &'a str = 8,
        msgs vectors: Vector = 2,
        msgs colors: Rgba = 3,
    }

    /// A single console variable key-value pair inside `net_SetConVar`.
    CVar<'a> = "CMsg_CVars.CVar" { name: &'a str = 1, value: &'a str = 2 }

    /// A list of console variables inside `net_SetConVar`.
    CVars<'a> = "CMsg_CVars" { msgs cvars: CVar = 1 }

    /// `net_SetConVar`: console variables replicated by the server.
    SetConVar<'a> = "CNETMsg_SetConVar" { msg convars: CVars = 1 }

    /// `net_SignonState`: connection and map-load progression state.
    SignonStateMessage<'a> = "CNETMsg_SignonState" {
        signon_state: SignonState = 1,
        spawn_count: u32 = 2,
        num_server_players: u32 = 3,
        map_name: &'a str = 5,
        addons: &'a str = 6,
        rep players_networkids: &'a str = 4,
    }

    /// `net_SpawnGroup_Load`: loads a map/world spawn group.
    SpawnGroupLoad<'a> = "CNETMsg_SpawnGroup_Load" {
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
        msg world_offset_pos: Vector = 6,
        msg world_offset_angle: QAngle = 7,
    }

    /// `net_SpawnGroup_ManifestUpdate`: incremental spawn group manifest chunk.
    SpawnGroupManifestUpdate<'a> = "CNETMsg_SpawnGroup_ManifestUpdate" {
        spawngrouphandle: u32 = 1,
        spawngroupmanifest: &'a [u8] = 2,
        manifestincomplete: bool = 3,
    }

    /// `net_SpawnGroup_SetCreationTick`: records the creation tick of a spawn group.
    SpawnGroupSetCreationTick = "CNETMsg_SpawnGroup_SetCreationTick" {
        spawngrouphandle: u32 = 1,
        tickcount: i32 = 2,
        creationsequence: u32 = 3,
    }

    /// `net_SpawnGroup_Unload`: unloads a spawn group.
    SpawnGroupUnload = "CNETMsg_SpawnGroup_Unload" {
        spawngrouphandle: u32 = 1,
        flags: u32 = 2,
        tickcount: i32 = 3,
    }

    /// `net_SpawnGroup_LoadCompleted`: signals a spawn group finished loading.
    SpawnGroupLoadCompleted = "CNETMsg_SpawnGroup_LoadCompleted" { spawngrouphandle: u32 = 1 }

    /// Named quantized float encoder alias in `CSVCMsg_GameSessionConfiguration`.
    QuantizedFloatEncoderAlias<'a> = "QuantizedFloatEncoderAlias_t" {
        name: &'a str = 1,
        bit_count: i32 = 2,
        encode_flags: i32 = 3,
        min_value: f32 = 4,
        max_value: f32 = 5,
        validate: bool = 6,
    }

    /// Game session configuration nested inside `svc_ServerInfo`.
    GameSessionConfiguration<'a> = "CSVCMsg_GameSessionConfiguration" {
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
        msgs quantized_float_encoder_aliases: QuantizedFloatEncoderAlias = 20,
    }
}

messages! { NET_MESSAGES in "netmessages.proto";
    /// `svc_ServerInfo`: what the server is and how its classes and clock are set up.
    ServerInfo<'a> = "CSVCMsg_ServerInfo" {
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
        msg game_session_config: GameSessionConfiguration = 19,
    }

    /// A class of entities by its id.
    ClassEntry<'a> = "CSVCMsg_ClassInfo.class_t" { class_id: i32 = 1, class_name: &'a str = 3 }

    /// `svc_ClassInfo`: the entity classes.
    ClassInfo<'a> = "CSVCMsg_ClassInfo" { create_on_client: bool = 1, msgs classes: ClassEntry = 2 }

    /// `svc_CreateStringTable`: a table and its first rows.
    CreateStringTable<'a> = "CSVCMsg_CreateStringTable" {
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

    /// `svc_UpdateStringTable`: changes to the rows of a table.
    UpdateStringTable<'a> = "CSVCMsg_UpdateStringTable" {
        table_id: i32 = 1,
        num_changed_entries: i32 = 2,
        string_data: &'a [u8] = 3,
    }

    /// `svc_ClearAllStringTables`.
    ClearAllStringTables<'a> = "CSVCMsg_ClearAllStringTables" {
        mapname: &'a str = 1,
        create_tables_skipped: bool = 3,
    }

    /// The baseline an entity takes instead of the one of its class.
    AlternateBaseline<'a> = "CSVCMsg_PacketEntities.alternate_baseline_t" {
        entity_index: i32 = 1,
        baseline_index: i32 = 2,
    }

    /// Non-transmitted entity headers carried by `CSVCMsg_PacketEntities`.
    NonTransmittedEntities<'a> = "CSVCMsg_PacketEntities.non_transmitted_entities_t" {
        header_count: i32 = 1,
        data: &'a [u8] = 2,
    }

    /// Out-of-PVS entity updates carried by `CSVCMsg_PacketEntities`.
    OutOfPvsEntityUpdates<'a> = "CSVCMsg_PacketEntities.outofpvs_entity_updates_t" {
        count: i32 = 1,
        data: &'a [u8] = 2,
    }

    /// `svc_PacketEntities`: the entities that were created, updated or deleted. The entity
    /// data is a bit stream, see the entity stage of the crate.
    PacketEntities<'a> = "CSVCMsg_PacketEntities" {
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
        rep cmd_recv_status: i32 = 22 packed_sint32,
        msg non_transmitted_entities: NonTransmittedEntities = 19,
        msg outofpvs_entity_updates: OutOfPvsEntityUpdates = 23,
        msgs alternate_baselines: AlternateBaseline = 15,
    }

    /// A field's alternative serializer, when the field is a pointer that may point to several.
    PolymorphicType<'a> = "ProtoFlattenedSerializerField_t.polymorphic_field_t" {
        polymorphic_field_serializer_name_sym: i32 = 1,
        polymorphic_field_serializer_version: i32 = 2,
    }

    /// Enum signedness metadata carried by a flattened serializer field.
    ProtoEnumInfo<'a> = "ProtoFlattenedSerializerField_t.proto_enum_info_t" {
        is_signed_enum: bool = 1,
    }

    /// A field of a flattened serializer: its type, name and how it is encoded. Names are
    /// indices into the symbols of the message.
    SerializerFieldEntry<'a> = "ProtoFlattenedSerializerField_t" {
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
        msg var_enum_info: ProtoEnumInfo = 13,
        msgs polymorphic_types: PolymorphicType = 11,
    }

    /// Coordinate and angle bit-width parameters carried by `CSVCMsg_FlattenedSerializer`.
    ProtoCoordSizeParams<'a> = "ProtoCoordSizeParams_t" {
        coord_integer_bits: i32 = 1,
        coord_fractional_bits: i32 = 2,
        coord_integer_bits_mp: i32 = 3,
        coord_fractional_bits_mp: i32 = 4,
        normal_fractional_bits: i32 = 5,
        angle_bits: i32 = 6,
    }

    /// A flattened serializer: a name, a version and the indices of its fields.
    SerializerEntry<'a> = "ProtoFlattenedSerializer_t" {
        serializer_name_sym: i32 = 1,
        serializer_version: i32 = 2,
        rep fields_index: i32 = 3 packed,
    }

    /// `svc_FlattenedSerializer`, also the content of `DEM_SendTables`: the layouts of the
    /// entity classes.
    FlattenedSerializer<'a> = "CSVCMsg_FlattenedSerializer" {
        rep symbols: &'a str = 2,
        msg coord_size_params: ProtoCoordSizeParams = 4,
        msgs serializers: SerializerEntry = 1,
        msgs fields: SerializerFieldEntry = 3,
    }

    /// `svc_UserMessage`: a user message wrapped in a net message. Dota 2 sends its user messages
    /// as net messages of their own kind instead.
    UserMessage<'a> = "CSVCMsg_UserMessage" {
        msg_type: i32 = 1,
        msg_data: &'a [u8] = 2,
        passthrough: i32 = 3,
    }

    /// `svc_SetPause`: toggles server pause state.
    SetPause = "CSVCMsg_SetPause" { paused: bool = 1 }

    /// `svc_VoiceInit`: initializes voice codec parameters.
    VoiceInit<'a> = "CSVCMsg_VoiceInit" { quality: i32 = 1, codec: &'a str = 2, version: i32 = 3 }

    /// Encoded voice audio payload nested inside `svc_VoiceData`.
    VoiceAudio<'a> = "CMsgVoiceAudio" {
        format: VoiceDataFormat = 1,
        voice_data: &'a [u8] = 2,
        sequence_bytes: i32 = 3,
        section_number: u32 = 4,
        sample_rate: u32 = 5,
        uncompressed_sample_offset: u32 = 6,
        num_packets: u32 = 7,
        voice_level: f32 = 9,
        rep packet_offsets: u32 = 8 packed,
    }

    /// `svc_VoiceData`: broadcaster or player voice audio packet.
    VoiceData<'a> = "CSVCMsg_VoiceData" {
        client_deprecated: i32 = 2,
        proximity: bool = 3,
        xuid: u64 as Fixed64 = 4,
        audible_mask: i32 = 5,
        tick: u32 = 6,
        passthrough: i32 = 7,
        entity: i32 = 8,
        caster: bool = 9,
        msg audio: VoiceAudio = 1,
    }

    /// `svc_HLTVStatus`: SourceTV relay spectator and proxy counts.
    HltvStatus<'a> = "CSVCMsg_HLTVStatus" {
        master: &'a str = 1,
        clients: i32 = 2,
        slots: i32 = 3,
        proxies: i32 = 4,
    }

    /// `svc_Print`: prints a server message to the client console.
    Print<'a> = "CSVCMsg_Print" { text: &'a str = 1 }

    /// One sound entry inside `svc_Sounds` (`CSVCMsg_Sounds.sounddata_t`).
    SoundData<'a> = "CSVCMsg_Sounds.sounddata_t" {
        origin_x: i32 as Sint32 = 1,
        origin_y: i32 as Sint32 = 2,
        origin_z: i32 as Sint32 = 3,
        volume: u32 = 4,
        delay_value: f32 = 5,
        sequence_number: i32 = 6,
        entity_index: i32 = 7,
        channel: i32 = 8,
        pitch: i32 = 9,
        flags: i32 = 10,
        sound_num: u32 = 11,
        sound_num_handle: u32 as Fixed32 = 12,
        speaker_entity: i32 = 13,
        random_seed: i32 = 14,
        sound_level: i32 = 15,
        is_sentence: bool = 16,
        is_ambient: bool = 17,
        guid: u32 = 18,
        sound_resource_id: u64 as Fixed64 = 19,
    }

    /// `svc_Sounds`: legacy sound playback batch.
    Sounds<'a> = "CSVCMsg_Sounds" { reliable_sound: bool = 1, msgs sounds: SoundData = 2 }

    /// `svc_Prefetch`: hints the client to prefetch a resource.
    Prefetch = "CSVCMsg_Prefetch" { sound_index: i32 = 1, resource_type: PrefetchResourceType = 2 }

    /// `svc_SetView`: switches the client's view entity.
    SetView = "CSVCMsg_SetView" { entity_index: i32 = 1, slot: i32 = 2 }

    /// `svc_BSPDecal`: places a decal on world BSP geometry.
    BspDecal<'a> = "CSVCMsg_BSPDecal" {
        decal_texture_index: i32 = 2,
        entity_index: i32 = 3,
        model_index: i32 = 4,
        low_priority: bool = 5,
        msg pos: Vector = 1,
    }

    /// `svc_SplitScreen`: adds or removes a split-screen user.
    SplitScreen = "CSVCMsg_SplitScreen" {
        action as "type": SplitScreenMessageType = 1,
        slot: i32 = 2,
        player_index: i32 = 3,
    }

    /// `svc_GetCvarValue`: queries a client convar value.
    GetCvarValue<'a> = "CSVCMsg_GetCvarValue" { cookie: i32 = 1, cvar_name: &'a str = 2 }

    /// `svc_Menu`: displays a server VGUI menu dialog.
    Menu<'a> = "CSVCMsg_Menu" { dialog_type: i32 = 1, menu_key_values: &'a [u8] = 2 }

    /// `svc_CmdKeyValues`: server key-values command payload.
    CmdKeyValues<'a> = "CSVCMsg_CmdKeyValues" { data: &'a [u8] = 1 }

    /// `svc_StopSound`: stops a sound by GUID.
    StopSound = "CSVCMsg_StopSound" { guid: u32 as Fixed32 = 1 }

    /// Local IPC address nested inside `CMsgServerPeer`.
    IpcAddress<'a> = "CMsgIPCAddress" { computer_guid: u64 as Fixed64 = 1, process_id: u32 = 2 }

    /// A peer entry inside `svc_PeerList`.
    ServerPeer<'a> = "CMsgServerPeer" {
        player_slot: i32 = 1,
        steamid: u64 as Fixed64 = 2,
        they_hear_you: bool = 4,
        you_hear_them: bool = 5,
        is_listenserver_host: bool = 6,
        msg ipc: IpcAddress = 3,
    }

    /// `svc_PeerList`: peer voice/connectivity roster.
    PeerList<'a> = "CSVCMsg_PeerList" { msgs peer: ServerPeer = 1 }

    /// `svc_PacketReliable`: reliable packet tracking metadata.
    PacketReliable = "CSVCMsg_PacketReliable" {
        tick: i32 = 1,
        messagessize: i32 = 2,
        state: bool = 3,
    }

    /// `svc_ServerSteamID`: server Steam ID notification.
    ServerSteamId = "CSVCMsg_ServerSteamID" { steam_id: u64 = 1 }

    /// `svc_FullFrameSplit`: one chunk of a split full frame.
    FullFrameSplit<'a> = "CSVCMsg_FullFrameSplit" {
        tick: i32 = 1,
        section: i32 = 2,
        total: i32 = 3,
        data: &'a [u8] = 4,
    }

    /// `svc_RconServerDetails`: RCON server details payload.
    RconServerDetails<'a> = "CSVCMsg_RconServerDetails" {
        token: &'a [u8] = 1,
        details: &'a str = 2,
    }

    /// `svc_Broadcast_Command`: SourceTV broadcast command string.
    BroadcastCommand<'a> = "CSVCMsg_Broadcast_Command" { cmd: &'a str = 1 }

    /// `svc_HltvFixupOperatorStatus`: SourceTV camera operator override status.
    HltvFixupOperatorStatus<'a> = "CSVCMsg_HltvFixupOperatorStatus" {
        mode: u32 = 1,
        override_operator_name: &'a str = 2,
    }

    /// One server-forwarded user command inside `svc_UserCmds`.
    ServerUserCmd<'a> = "CMsgServerUserCmd" {
        data: &'a [u8] = 1,
        cmd_number: i32 = 2,
        player_slot: i32 = 3,
        server_tick_executed: i32 = 4,
        client_tick: i32 = 5,
        delta_data: &'a [u8] = 6,
        delta_processed: bool = 7,
    }

    /// `svc_UserCmds` / `svc_UserCmdKeyframe`: server-forwarded user input commands.
    UserCommands<'a> = "CSVCMsg_UserCommands" { msgs commands: ServerUserCmd = 1 }

    /// `svc_NextMsgPredicted`: marks the next message as predicted for a player slot.
    NextMsgPredicted = "CSVCMsg_NextMsgPredicted" {
        predicted_by_player_slot: i32 = 1,
        message_type_id: u32 = 2,
    }

    /// `svc_EncryptedData`: encrypted message payload.
    EncryptedData<'a> = "CSVCMsg_EncryptedData" { encrypted: &'a [u8] = 1, key_type: i32 = 2 }
}

messages! { GAME_EVENTS in "gameevents.proto";
    /// `GE_VDebugGameSessionIDEvent`: debug game session identifier.
    VDebugGameSessionId<'a> = "CMsgVDebugGameSessionIDEvent" {
        clientid: i32 = 1,
        gamesessionid: &'a str = 2,
    }

    /// `GE_PlaceDecalEvent`: places a decal on world or entity geometry.
    PlaceDecal<'a> = "CMsgPlaceDecalEvent" {
        boneindex: i32 = 4,
        flags: u32 = 5,
        color: u32 as Fixed32 = 6,
        random_seed: i32 = 7,
        decal_group_name: u32 = 8,
        size_override: f32 = 9,
        entityhandle: u32 = 10,
        material_id: u64 = 11,
        sequence_name: u32 = 12,
        triangleindex: i32 = 13,
        msg position: Vector = 1,
        msg normal: Vector = 2,
        msg saxis: Vector = 3,
        msg position_objectspace: Vector = 14,
        msg normal_objectspace: Vector = 15,
    }

    /// `GE_ClearWorldDecalsEvent`: clears world decals matching `flagstoclear`.
    ClearWorldDecals = "CMsgClearWorldDecalsEvent" { flagstoclear: u32 = 1 }

    /// `GE_ClearEntityDecalsEvent`: clears entity decals matching `flagstoclear`.
    ClearEntityDecals = "CMsgClearEntityDecalsEvent" { flagstoclear: u32 = 1 }

    /// `GE_ClearDecalsForEntityEvent`: clears decals on one entity.
    ClearDecalsForEntity = "CMsgClearDecalsForEntityEvent" {
        flagstoclear: u32 = 1,
        entityhandle: u32 = 2,
    }

    /// `GE_Source1LegacyListenEvents`: game-event subscription bitmask for a player slot.
    Source1LegacyListenEvents<'a> = "CMsgSource1LegacyListenEvents" {
        playerslot: i32 = 1,
        rep eventarraybits: u32 = 2 packed,
    }

    /// `GE_ClothStiffenAnimEvent`: cloth stiffening animation event.
    ClothStiffenAnimEvent = "CMsgClothStiffenAnimEvent" {
        source_entity_index: i32 = 1,
        vertex_set_hash: i32 = 2,
        intensity: f32 = 3,
        length: f32 = 4,
        speed_in: f32 = 5,
        speed_out: f32 = 6,
    }

    /// `GE_ClothEffectAnimEvent`: cloth effect animation event.
    ClothEffectAnimEvent<'a> = "CMsgClothEffectAnimEvent" {
        source_entity_index: i32 = 1,
        effect_name_hash: i32 = 2,
        operation: i32 = 3,
        flags: i32 = 4,
        tags: &'a str = 5,
        msg pte: Vector = 6,
    }

    /// A key definition inside a game event descriptor.
    GameEventDescriptorKey<'a> = "CMsgSource1LegacyGameEventList.key_t" {
        key_type as "type": i32 = 1,
        name: &'a str = 2,
    }

    /// A game event's description in the list.
    GameEventDescriptor<'a> = "CMsgSource1LegacyGameEventList.descriptor_t" {
        eventid: i32 = 1,
        name: &'a str = 2,
        msgs keys: GameEventDescriptorKey = 3,
    }

    /// `GE_Source1LegacyGameEventList`: the game events the server sends, by id.
    GameEventList<'a> = "CMsgSource1LegacyGameEventList" {
        msgs descriptors: GameEventDescriptor = 1,
    }

    /// One typed key value inside a game event.
    GameEventKey<'a> = "CMsgSource1LegacyGameEvent.key_t" {
        key_type as "type": i32 = 1,
        val_string: &'a str = 2,
        val_float: f32 = 3,
        val_long: i32 = 4,
        val_short: i32 = 5,
        val_byte: i32 = 6,
        val_bool: bool = 7,
        val_uint64: u64 = 8,
    }

    /// `GE_Source1LegacyGameEvent`: one game event with its positional key values.
    GameEvent<'a> = "CMsgSource1LegacyGameEvent" {
        event_name: &'a str = 1,
        eventid: i32 = 2,
        server_tick: i32 = 4,
        passthrough: i32 = 5,
        msgs keys: GameEventKey = 3,
    }
}

/// One entry decoded from [`NonTransmittedEntities`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NonTransmittedEntity {
    /// Entity slot index (`0..MAX_ENTITIES`).
    pub entity_index: u32,
    /// `true` when the entity enters or is present in the non-transmitted set; `false` when it
    /// leaves the non-transmitted set.
    pub present: bool,
}

/// Bounded iterator over bit-packed headers inside [`NonTransmittedEntities`]. Ends after the
/// first error.
#[derive(Clone, Debug)]
pub struct NonTransmittedHeaders<'a> {
    reader: BitReader<'a>,
    remaining: usize,
    index: i64,
    error: Option<Fault>,
    failed: bool,
}

impl<'a> NonTransmittedHeaders<'a> {
    fn new(header_count: i32, data: &'a [u8]) -> Self {
        let (remaining, error) = match usize::try_from(header_count) {
            Ok(count) => (count, None),
            Err(_) => (
                0,
                Some(Fault::NegativeCount {
                    what: "header_count",
                    value: header_count,
                }),
            ),
        };
        Self {
            reader: BitReader::new(data),
            remaining,
            index: -1,
            error,
            failed: false,
        }
    }

    fn read_next(&mut self) -> Result<Option<NonTransmittedEntity>, Fault> {
        if let Some(err) = self.error.take() {
            return Err(err);
        }
        if self.remaining == 0 {
            return Ok(None);
        }
        self.remaining -= 1;
        let delta = self.reader.read_ubitvar()?;
        let present = self.reader.read_bit()?;
        self.index += i64::from(delta) + 1;
        if !(0..MAX_ENTITIES as i64).contains(&self.index) {
            return Err(Fault::InvalidEntityIndex { index: self.index });
        }
        Ok(Some(NonTransmittedEntity {
            entity_index: self.index as u32,
            present,
        }))
    }
}

impl Iterator for NonTransmittedHeaders<'_> {
    type Item = Result<NonTransmittedEntity, Fault>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        match self.read_next() {
            Ok(item) => item.map(Ok),
            Err(fault) => {
                self.failed = true;
                Some(Err(fault))
            }
        }
    }
}

impl FusedIterator for NonTransmittedHeaders<'_> {}

impl<'a> NonTransmittedEntities<'a> {
    /// Iterates the bit-packed `(entity_index, present)` headers carried by this message.
    #[must_use]
    pub fn headers(&self) -> NonTransmittedHeaders<'a> {
        NonTransmittedHeaders::new(
            self.header_count.unwrap_or(0),
            self.data.unwrap_or_default(),
        )
    }
}

impl<'a> GameSessionConfiguration<'a> {
    /// Parses the Valve Binary KeyValues (`VBKV`) payload in `data`, if present.
    #[must_use]
    pub fn key_values(&self) -> Option<Result<VbkvReader<'a>, VbkvError>> {
        self.data.map(VbkvReader::new)
    }
}

impl<'a> CmdKeyValues<'a> {
    /// Parses the Valve Binary KeyValues (`VBKV`) payload in `data`, if present.
    #[must_use]
    pub fn key_values(&self) -> Option<Result<VbkvReader<'a>, VbkvError>> {
        self.data.map(VbkvReader::new)
    }
}

impl<'a> Menu<'a> {
    /// Parses the Valve Binary KeyValues (`VBKV`) payload in `menu_key_values`, if present.
    #[must_use]
    pub fn key_values(&self) -> Option<Result<VbkvReader<'a>, VbkvError>> {
        self.menu_key_values.map(VbkvReader::new)
    }
}
