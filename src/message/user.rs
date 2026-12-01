//! Base Source 2 user messages and entity messages (`usermessages.proto`).

pub use crate::kinds::{
    remote_server_commands::RemoteServerCommandKind,
    remote_server_results::RemoteServerCommandResult, roll_types::RollType,
};

use super::Fixed32;
use super::net::{EntityMsg, QAngle, Vector};

messages! { BASE_USER_MESSAGES in "usermessages.proto";
    /// `UM_AchievementEvent`: Steam achievement progress notification.
    AchievementEvent = "CUserMessageAchievementEvent" {
        optional {
            achievement: u32 = 1,
            count: i32 = 2,
        }
    }

    /// `UM_CloseCaptionPlaceholder`: placeholder closed caption.
    CloseCaptionPlaceholder<'a> = "CUserMessageCloseCaptionPlaceholder" {
        optional {
            text as "string": &'a str = 1,
            duration: f32 = 2,
            from_player: bool = 3,
            ent_index: i32 = 4,
        }
    }

    /// `UM_CurrentTimescale`: current server timescale.
    CurrentTimescale = "CUserMessageCurrentTimescale" {
        optional { current: f32 = 1 }
    }

    /// `UM_DesiredTimescale`: target timescale ramp.
    DesiredTimescale = "CUserMessageDesiredTimescale" {
        optional {
            desired: f32 = 1,
            acceleration: f32 = 2,
            minblendrate: f32 = 3,
            blenddeltamultiplier: f32 = 4,
        }
    }

    /// `UM_Fade`: screen fade effect.
    Fade = "CUserMessageFade" {
        optional {
            duration: u32 = 1,
            hold_time: u32 = 2,
            flags: u32 = 3,
            color: u32 as Fixed32 = 4,
        }
    }

    /// `UM_Shake`: camera screen shake.
    Shake<'a> = "CUserMessageShake" {
        optional {
            command: u32 = 1,
            amplitude: f32 = 2,
            frequency: f32 = 3,
            duration: f32 = 4,
        }
    }

    /// `UM_ShakeDir`: directional camera shake.
    ShakeDir<'a> = "CUserMessageShakeDir" {
        message {
            shake: Shake = 1,
            direction: Vector = 2,
        }
    }

    /// `UM_WaterShake`: underwater camera shake.
    WaterShake = "CUserMessageWaterShake" {
        optional {
            command: u32 = 1,
            amplitude: f32 = 2,
            frequency: f32 = 3,
            duration: f32 = 4,
        }
    }

    /// `UM_ScreenTilt`: screen tilt effect.
    ScreenTilt<'a> = "CUserMessageScreenTilt" {
        optional {
            command: u32 = 1,
            ease_in_out: bool = 2,
            duration: f32 = 4,
            time: f32 = 5,
        }
        message { angle: Vector = 3 }
    }

    /// `UM_SayText`: plain chat line.
    SayText<'a> = "CUserMessageSayText" {
        optional {
            playerindex: i32 = 1,
            text: &'a str = 2,
            chat: bool = 3,
            textallchat: bool = 4,
        }
    }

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

    /// `UM_HudMsg`: positioned HUD text message.
    HudMsg<'a> = "CUserMessageHudMsg" {
        optional {
            channel: u32 = 1,
            x: f32 = 2,
            y: f32 = 3,
            color1: u32 as Fixed32 = 4,
            color2: u32 as Fixed32 = 5,
            effect: u32 = 6,
            message: &'a str = 11,
        }
    }

    /// `UM_HudText`: simple HUD text message.
    HudText<'a> = "CUserMessageHudText" {
        optional { message: &'a str = 1 }
    }

    /// `UM_TextMsg`: console/chat/center text message with parameters.
    TextMsg<'a> = "CUserMessageTextMsg" {
        optional { dest: u32 = 1 }
        repeated { param: &'a str = 2 }
    }

    /// `UM_GameTitle`: triggers the game title overlay.
    GameTitle = "CUserMessageGameTitle" {}

    /// `UM_ResetHUD`: resets HUD state.
    ResetHud = "CUserMessageResetHUD" {}

    /// `UM_SendAudio`: plays or stops a named audio clip (such as announcer voice lines).
    SendAudio<'a> = "CUserMessageSendAudio" {
        optional {
            soundname: &'a str = 1,
            stop: bool = 2,
        }
    }

    /// `UM_AudioParameter`: sets an audio parameter.
    AudioParameter = "CUserMessageAudioParameter" {
        optional {
            parameter_type: u32 = 1,
            name_hash_code: u32 = 2,
            value: f32 = 3,
            int_value: u32 = 4,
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

    /// `UM_RequestState`: requests state refresh.
    RequestState = "CUserMessageRequestState" {}

    /// `UM_Rumble`: controller rumble effect.
    Rumble = "CUserMessageRumble" {
        optional {
            index: i32 = 1,
            data: i32 = 2,
            flags: i32 = 3,
        }
    }

    /// `UM_SayTextChannel`: channel chat line.
    SayTextChannel<'a> = "CUserMessageSayTextChannel" {
        optional {
            player: i32 = 1,
            channel: i32 = 2,
            text: &'a str = 3,
        }
    }

    /// `UM_ColoredText`: colored HUD/chat text.
    ColoredText<'a> = "CUserMessageColoredText" {
        optional {
            color: u32 = 1,
            text: &'a str = 2,
            reset: bool = 3,
            context_player_slot: i32 = 4,
            context_value: i32 = 5,
            context_team_id: i32 = 6,
        }
    }

    /// `UM_ItemPickup`: item pickup HUD notification.
    ItemPickup<'a> = "CUserMessageItemPickup" {
        optional { itemname: &'a str = 1 }
    }

    /// `UM_AmmoDenied`: ammo pickup denied notification.
    AmmoDenied = "CUserMessageAmmoDenied" {
        optional { ammo_id: u32 = 1 }
    }

    /// `UM_ShowMenu`: displays a legacy menu.
    ShowMenu<'a> = "CUserMessageShowMenu" {
        optional {
            validslots: u32 = 1,
            displaytime: u32 = 2,
            needmore: bool = 3,
            menustring: &'a str = 4,
        }
    }

    /// `UM_CreditsMsg`: credits or outro roll message.
    CreditsMsg = "CUserMessageCreditsMsg" {
        optional {
            rolltype: RollType = 1,
            logo_length: f32 = 2,
        }
    }

    /// `EM_PlayJingle`: entity play-jingle event.
    PlayJingle<'a> = "CEntityMessagePlayJingle" {
        message { entity_msg: EntityMsg = 1 }
    }

    /// `EM_ScreenOverlay`: entity screen overlay toggle.
    ScreenOverlay<'a> = "CEntityMessageScreenOverlay" {
        optional { start_effect: bool = 1 }
        message { entity_msg: EntityMsg = 2 }
    }

    /// `EM_PropagateForce`: entity physics impulse event.
    PropagateForce<'a> = "CEntityMessagePropagateForce" {
        message {
            impulse: Vector = 1,
            entity_msg: EntityMsg = 2,
        }
    }

    /// `EM_DoSpark`: entity spark burst event.
    DoSpark<'a> = "CEntityMessageDoSpark" {
        optional {
            entityindex: i32 = 2,
            radius: f32 = 3,
            color: u32 as Fixed32 = 4,
            beams: u32 = 5,
            thick: f32 = 6,
            duration: f32 = 7,
        }
        message {
            origin: Vector = 1,
            entity_msg: EntityMsg = 8,
        }
    }

    /// `EM_FixAngle`: entity view angle fixup.
    EntityFixAngle<'a> = "CEntityMessageFixAngle" {
        optional { relative: bool = 1 }
        message {
            angle: QAngle = 2,
            entity_msg: EntityMsg = 3,
        }
    }

    /// Data-driven camera transition parameters.
    CameraTransitionDataDriven<'a> = "CUserMessageCameraTransition.Transition_DataDriven" {
        optional {
            filename: &'a str = 1,
            attach_ent_index: i32 = 2,
            duration: f32 = 3,
        }
    }

    /// `UM_CameraTransition`: camera transition trigger.
    CameraTransition<'a> = "CUserMessageCameraTransition" {
        optional {
            camera_type: u32 = 1,
            duration: f32 = 2,
        }
        message { params_data_driven: CameraTransitionDataDriven = 3 }
    }

    /// `UM_HudError`: generic HUD order error.
    BaseHudError = "CUserMsg_HudError" {
        optional { order_id: i32 = 1 }
    }

    /// `UM_CustomGameEvent`: custom game script event payload.
    CustomGameEvent<'a> = "CUserMsg_CustomGameEvent" {
        optional {
            event_name: &'a str = 1,
            data: &'a [u8] = 2,
        }
    }

    /// `UM_HapticsManagerPulse`: controller haptic pulse.
    HapticsManagerPulse = "CUserMessageHapticsManagerPulse" {
        optional {
            hand_id: i32 = 1,
            effect_amplitude: f32 = 2,
            effect_frequency: f32 = 3,
            effect_duration: f32 = 4,
        }
    }

    /// `UM_HapticsManagerEffect`: named haptic effect.
    HapticsManagerEffect = "CUserMessageHapticsManagerEffect" {
        optional {
            hand_id: i32 = 1,
            effect_name_hash_code: u32 = 2,
            effect_scale: f32 = 3,
        }
    }

    /// `UM_AnimGraphUpdate`: entity animation graph state payload.
    AnimStateGraphState<'a> = "CUserMessageAnimStateGraphState" {
        optional {
            entity_index: i32 = 1,
            data: &'a [u8] = 2,
        }
    }

    /// `UM_UpdateCssClasses`: updates CSS classes on a world panel.
    UpdateCssClasses<'a> = "CUserMessageUpdateCssClasses" {
        optional {
            target_world_panel: i32 = 1,
            css_classes: &'a str = 2,
            is_add: bool = 3,
        }
    }

    /// `UM_ServerFrameTime`: server frame duration notification.
    ServerFrameTime = "CUserMessageServerFrameTime" {
        optional { frame_time: f32 = 1 }
    }

    /// `UM_LagCompensationError`: lag compensation error distance.
    LagCompensationError = "CUserMessageLagCompensationError" {
        optional { distance: f32 = 1 }
    }

    /// `UM_RequestDllStatus`: diagnostic DLL status request.
    RequestDllStatus<'a> = "CUserMessageRequestDllStatus" {
        optional {
            dll_action: &'a str = 1,
            full_report: bool = 2,
        }
    }

    /// `UM_RequestUtilAction`: utility action request.
    RequestUtilAction = "CUserMessageRequestUtilAction" {
        optional {
            util1: i32 = 2,
            util2: i32 = 3,
            util3: i32 = 4,
            util4: i32 = 5,
            util5: i32 = 6,
        }
    }

    /// Item detail nested inside `CUserMessage_UtilMsg_Response`.
    UtilItemDetail<'a> = "CUserMessage_UtilMsg_Response.ItemDetail" {
        optional {
            index: i32 = 1,
            hash: i32 = 2,
            crc: i32 = 3,
            name: &'a str = 4,
        }
    }

    /// `UM_UtilActionResponse`: utility action response.
    UtilActionResponse<'a> = "CUserMessage_UtilMsg_Response" {
        optional {
            crc: u32 as Fixed32 = 1,
            item_count: i32 = 2,
            crc2: u32 as Fixed32 = 3,
            item_count2: i32 = 4,
            client_timestamp: i32 = 7,
            platform: i32 = 8,
            itemgroup: i32 = 10,
            total_count: i32 = 11,
            total_count2: i32 = 12,
        }
        repeated {
            crc_part: i32 = 5,
            crc_part2: i32 = 6,
        }
        messages { itemdetails: UtilItemDetail = 9 }
    }

    /// Diagnostic entry inside `CUserMessage_DllStatus`.
    DllDiagnostic<'a> = "CUserMessage_DllStatus.CVDiagnostic" {
        optional {
            id: u32 = 1,
            extended: u32 = 2,
            value: u64 = 3,
            string_value: &'a str = 4,
        }
    }

    /// Loaded module entry inside `CUserMessage_DllStatus`.
    DllModule<'a> = "CUserMessage_DllStatus.CModule" {
        optional {
            base_addr: u64 = 1,
            name: &'a str = 2,
            size: u32 = 3,
            timestamp: u32 = 4,
        }
    }

    /// `UM_DllStatusResponse`: DLL status diagnostic response.
    DllStatusResponse<'a> = "CUserMessage_DllStatus" {
        optional {
            file_report: &'a str = 1,
            command_line: &'a str = 2,
            total_files: u32 = 3,
            process_id: u32 = 4,
            osversion: i32 = 5,
            client_time: u64 = 6,
        }
        messages {
            diagnostics: DllDiagnostic = 7,
            modules: DllModule = 8,
        }
    }

    /// `UM_RequestInventory`: diagnostic inventory request.
    RequestInventory = "CUserMessageRequestInventory" {
        optional {
            inventory: i32 = 1,
            offset: i32 = 2,
            options: i32 = 3,
        }
    }

    /// Inventory detail inside `CUserMessage_Inventory_Response`.
    InventoryDetail<'a> = "CUserMessage_Inventory_Response.InventoryDetail" {
        optional {
            index: i32 = 1,
            primary: i64 = 2,
            offset: i64 = 3,
            first: i64 = 4,
            base: i64 = 5,
            name: &'a str = 6,
            base_name: &'a str = 7,
            base_detail: i32 = 8,
            base_time: i32 = 9,
            base_hash: i32 = 10,
        }
    }

    /// `UM_InventoryResponse`: diagnostic inventory response.
    InventoryResponse<'a> = "CUserMessage_Inventory_Response" {
        optional {
            crc: u32 as Fixed32 = 1,
            item_count: i32 = 2,
            osversion: i32 = 5,
            perf_time: i32 = 6,
            client_timestamp: i32 = 7,
            platform: i32 = 8,
            inv_type: i32 = 11,
            build_version: i32 = 12,
            instance: i32 = 13,
            start_time: i64 = 15,
        }
        messages {
            inventories: InventoryDetail = 9,
            inventories2: InventoryDetail = 10,
            inventories3: InventoryDetail = 14,
        }
    }

    /// Diagnostic entry inside `CUserMessageRequestDiagnostic`.
    RequestDiagnosticEntry<'a> = "CUserMessageRequestDiagnostic.Diagnostic" {
        optional {
            index: i32 = 1,
            offset: i64 = 2,
            param: i32 = 3,
            length: i32 = 4,
            diagnostic_type as "type": i32 = 5,
            base: i64 = 6,
            range: i64 = 7,
            extent: i64 = 8,
            detail: i64 = 9,
            name: &'a str = 10,
            alias: &'a str = 11,
            vardetail: &'a [u8] = 12,
            context: i32 = 13,
        }
    }

    /// `UM_RequestDiagnostic`: diagnostic query request.
    RequestDiagnostic<'a> = "CUserMessageRequestDiagnostic" {
        messages { diagnostics: RequestDiagnosticEntry = 1 }
    }

    /// Diagnostic entry inside `CUserMessage_Diagnostic_Response`.
    DiagnosticResponseEntry<'a> = "CUserMessage_Diagnostic_Response.Diagnostic" {
        optional {
            index: i32 = 1,
            offset: i64 = 2,
            param: i32 = 3,
            length: i32 = 4,
            detail: &'a [u8] = 5,
            base: i64 = 6,
            range: i64 = 7,
            diagnostic_type as "type": i32 = 8,
            name: &'a str = 10,
            alias: &'a str = 11,
            backup: &'a [u8] = 12,
            context: i32 = 13,
            control: i64 = 14,
            augment: i64 = 15,
            placebo: i64 = 16,
        }
    }

    /// `UM_DiagnosticResponse`: diagnostic query response.
    DiagnosticResponse<'a> = "CUserMessage_Diagnostic_Response" {
        optional {
            build_version: i32 = 2,
            instance: i32 = 3,
            start_time: i64 = 4,
            osversion: i32 = 5,
            platform: i32 = 6,
        }
        messages { diagnostics: DiagnosticResponseEntry = 1 }
    }

    /// `UM_ExtraUserData`: supplementary binary user data.
    ExtraUserData<'a> = "CUserMessage_ExtraUserData" {
        optional {
            item: i32 = 1,
            value1: i64 = 2,
            value2: i64 = 3,
        }
        repeated {
            detail1: &'a [u8] = 4,
            detail2: &'a [u8] = 5,
        }
    }

    /// Criteria pair inside `CUserMessage_NotifyResponseFound`.
    ResponseFoundCriteria<'a> = "CUserMessage_NotifyResponseFound.Criteria" {
        optional {
            name_symbol: u32 = 1,
            value: &'a str = 2,
        }
    }

    /// `UM_NotifyResponseFound`: response-system match notification.
    NotifyResponseFound<'a> = "CUserMessage_NotifyResponseFound" {
        optional {
            ent_index: i32 = 1,
            rule_name: &'a str = 2,
            response_value: &'a str = 3,
            response_concept: &'a str = 4,
            speak_result: i32 = 12,
        }
        repeated {
            int_criteria_names: u32 = 6 packed,
            int_criteria_values: i32 = 7 packed,
            float_criteria_names: u32 = 8 packed,
            float_criteria_values: f32 = 9 packed_floats,
            symbol_criteria_names: u32 = 10 packed,
            symbol_criteria_values: u32 = 11 packed,
        }
        messages { criteria: ResponseFoundCriteria = 5 }
    }

    /// `UM_PlayResponseConditional`: conditional response speech trigger.
    PlayResponseConditional<'a> = "CUserMessage_PlayResponseConditional" {
        optional {
            ent_index: i32 = 1,
            response: &'a str = 3,
            pre_delay: f32 = 5,
            mix_priority: i32 = 6,
        }
        repeated { player_slots: i32 = 2 packed }
        message { ent_origin: Vector = 4 }
    }

    /// `UM_UsageReport`: telemetry usage report string.
    UsageReport<'a> = "CUserMessage_UsageReport" {
        optional { usage: &'a str = 1 }
    }

    /// `UM_RemoteServerCommand`: remote server command request.
    RemoteServerCommand<'a> = "CUserMessage_RemoteServerCommand" {
        optional {
            ecommand: RemoteServerCommandKind = 1,
            convar: &'a str = 2,
            value: &'a str = 3,
            command_str: &'a str = 4,
            command_args: &'a str = 5,
        }
    }

    /// `UM_RemoteServerResponse`: remote server command response.
    RemoteServerResponse<'a> = "CUserMessageRemoteServerResponse" {
        optional {
            command_result: RemoteServerCommandResult = 1,
            request: &'a str = 2,
            results: &'a str = 3,
        }
    }
}
