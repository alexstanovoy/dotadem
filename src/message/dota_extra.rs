//! Additional Dota 2 user messages (`dota_commonmessages.proto`, `dota_shared_enums.proto`,
//! `dota_usermessages.proto`), re-exported from [`super::dota`].

pub use crate::kinds::{
    give_item_statuses::GiveItemStatus, hero_stat_types::HeroStatType,
    hunt_alert_types::HuntAlertType, hunt_status_types::HuntStatusType,
    madstone_alert_types::MadstoneAlertType, position_categories::PositionCategory,
    roshan_phases::RoshanPhase, stat_popup_types::StatPopupType, timer_alert_types::TimerAlertType,
    versus_scene_behaviors::VersusScenePlayerBehavior,
};

use super::net::{Vector, Vector2D};
use super::{Message, MessageError};
use crate::kinds::dota_user_messages as kinds;
use crate::kinds::unit_orders::UnitOrder;

messages! { DOTA_COMMON_EXTRA in "dota_commonmessages.proto";
    /// `CDOTAMsg_WorldLine`.
    WorldLineData<'a> = "CDOTAMsg_WorldLine" {
        optional {
            x: i32 = 1,
            y: i32 = 2,
            z: i32 = 3,
            initial: bool = 4,
            end: bool = 5,
        }
    }

    /// `CDOTAMsg_SendStatPopup`.
    StatPopupData<'a> = "CDOTAMsg_SendStatPopup" {
        optional {
            style: StatPopupType = 1,
            duration: f32 = 5,
            use_html: bool = 6,
            movie_name: &'a str = 7,
        }
        repeated {
            stat_strings: &'a str = 2,
            stat_images: i32 = 3 packed,
            stat_image_types: i32 = 4 packed,
        }
    }

    /// `CDOTAMsg_DismissAllStatPopups`.
    DismissAllStatPopupsData<'a> = "CDOTAMsg_DismissAllStatPopups" {
        optional {
            time_delay: f32 = 1,
        }
    }

    /// `CDOTAMsg_CoachHUDPing`.
    CoachHudPingData<'a> = "CDOTAMsg_CoachHUDPing" {
        optional {
            x: u32 = 1,
            y: u32 = 2,
            tgtpath: &'a str = 3,
        }
    }

    /// `CDOTAMsg_UnitOrder`.
    UnitOrderData<'a> = "CDOTAMsg_UnitOrder" {
        optional {
            order_type: UnitOrder = 2,
            target_index: i32 = 4,
            ability_index: i32 = 5,
            sequence_number: i32 = 8,
            flags: u32 = 9,
        }
        repeated {
            units: i32 = 3 packed,
        }
        message {
            position: Vector = 6,
        }
    }

    /// `VersusScene_PlayActivity.ActivityInfo`.
    VersusSceneActivityInfo<'a> = "VersusScene_PlayActivity.ActivityInfo" {
        optional {
            activity: &'a str = 1,
            disable_auto_kill: bool = 2,
            force_looping: bool = 3,
        }
    }

    /// `VersusScene_PlayActivity`.
    VersusScenePlayActivity<'a> = "VersusScene_PlayActivity" {
        optional {
            playback_rate: f32 = 2,
        }
        messages {
            activities: VersusSceneActivityInfo = 1,
        }
    }

    /// `VersusScene_ChatWheel`.
    VersusSceneChatWheel<'a> = "VersusScene_ChatWheel" {
        optional {
            chat_message_id: u32 = 1,
            emoticon_id: u32 = 2,
        }
    }

    /// `VersusScene_PlaybackRate`.
    VersusScenePlaybackRate<'a> = "VersusScene_PlaybackRate" {
        optional {
            rate: f32 = 1,
        }
    }

}

messages! { DOTA_SHARED_EXTRA in "dota_shared_enums.proto";
    /// `CMsgMonsterHunterMaterialQuantity`.
    MonsterHunterMaterialQuantity<'a> = "CMsgMonsterHunterMaterialQuantity" {}

    /// `CMsgMonsterHunterInvestigation`.
    MonsterHunterInvestigation<'a> = "CMsgMonsterHunterInvestigation" {
        optional {
            hero_id: i32 = 1,
            persona_id: i32 = 2,
            success_state: bool = 5,
        }
        message {
            match_rewards: MonsterHunterMaterialQuantity = 3,
            hunt_rewards: MonsterHunterMaterialQuantity = 4,
        }
    }

    /// `CMsgMonsterHunterInvestigationGameState.HuntedBy`.
    MonsterHunterHuntedBy<'a> = "CMsgMonsterHunterInvestigationGameState.HuntedBy" {
        optional {
            hero_id: i32 = 1,
            persona_id: i32 = 2,
            success_state: bool = 4,
        }
        message {
            hunt_rewards: MonsterHunterMaterialQuantity = 3,
        }
    }

    /// `CMsgMonsterHunterInvestigationGameState`.
    MonsterHunterInvestigationGameStateData<'a> = "CMsgMonsterHunterInvestigationGameState" {
        message {
            selected_investigation: MonsterHunterInvestigation = 1,
        }
        messages {
            hunted_by: MonsterHunterHuntedBy = 2,
        }
    }

}

messages! { DOTA_USER_EXTRA in "dota_usermessages.proto";
    /// `CDOTAUserMsg_AIDebugLine`.
    AiDebugLine<'a> = "CDOTAUserMsg_AIDebugLine" {
        optional {
            message: &'a str = 1,
        }
    }

    /// `CDOTAUserMsg_Ping`.
    Ping = "CDOTAUserMsg_Ping" {
        optional {
            ping: u32 = 2,
            loss: u32 = 3,
        }
    }

    /// `CDOTAUserMsg_SwapVerify`.
    SwapVerify = "CDOTAUserMsg_SwapVerify" {
        optional {
            player_id: i32 = 1,
        }
    }

    /// `CDOTAUserMsg_CombatHeroPositions`.
    CombatHeroPositions<'a> = "CDOTAUserMsg_CombatHeroPositions" {
        optional {
            index: u32 = 1,
            time: i32 = 2,
            health: i32 = 4,
        }
        message {
            world_pos: Vector2D = 3,
        }
    }

    /// `CDOTAUserMsg_MiniKillCamInfo.Attacker.Ability`.
    MiniKillCamAbility<'a> = "CDOTAUserMsg_MiniKillCamInfo.Attacker.Ability" {
        optional {
            ability_id: i32 = 1,
            damage: i32 = 2,
        }
    }

    /// `CDOTAUserMsg_MiniKillCamInfo.Attacker`.
    MiniKillCamAttacker<'a> = "CDOTAUserMsg_MiniKillCamInfo.Attacker" {
        optional {
            attacker: u32 = 1,
            total_damage: i32 = 2,
            attacker_name: &'a str = 4,
        }
        messages {
            abilities: MiniKillCamAbility = 3,
        }
    }

    /// `CDOTAUserMsg_MiniKillCamInfo`.
    MiniKillCamInfo<'a> = "CDOTAUserMsg_MiniKillCamInfo" {
        messages {
            attackers: MiniKillCamAttacker = 1,
        }
    }

    /// `CDOTAUserMsg_PingConfirmation`.
    PingConfirmation<'a> = "CDOTAUserMsg_PingConfirmation" {
        optional {
            player_id_of_original_pinger: i32 = 1,
            entity_index: u32 = 2,
            icon_type: u32 = 3,
        }
        message {
            location: Vector = 4,
        }
    }

    /// `CDOTAUserMsg_EnemyItemAlert`.
    EnemyItemAlert = "CDOTAUserMsg_EnemyItemAlert" {
        optional {
            player_id: i32 = 1,
            target_player_id: i32 = 2,
            item_ability_id: i32 = 3,
            rune_type: i32 = 4,
            entity_id: i32 = 5,
            item_level: i32 = 6,
            primary_charges: i32 = 7,
            secondary_charges: i32 = 8,
        }
    }

    /// `CDOTAUserMsg_ModifierAlert`.
    ModifierAlert<'a> = "CDOTAUserMsg_ModifierAlert" {
        optional {
            player_id: i32 = 1,
            class_name: &'a str = 2,
            stack_count: u32 = 3,
            is_debuff: bool = 4,
            target_entindex: i32 = 5,
            seconds_remaining: f32 = 6,
        }
    }

    /// `CDOTAUserMsg_HPManaAlert`.
    HpManaAlert = "CDOTAUserMsg_HPManaAlert" {
        optional {
            player_id: i32 = 1,
            target_entindex: i32 = 2,
            show_raw_values: bool = 3,
        }
    }

    /// `CDOTAUserMsg_NeutralCampAlert`.
    NeutralCampAlert = "CDOTAUserMsg_NeutralCampAlert" {
        optional {
            player_id: i32 = 1,
            spawner_entindex: i32 = 2,
            unit_entindex: i32 = 3,
            stack_count: i32 = 4,
            camp_type: i32 = 5,
            stack_request: bool = 6,
            stack_intention: bool = 7,
        }
    }

    /// `CDOTAUserMsg_RoshanTimer`.
    RoshanTimer = "CDOTAUserMsg_RoshanTimer" {
        optional {
            player_id: i32 = 1,
            negative: bool = 2,
        }
    }

    /// `CDOTAUserMsg_TormentorTimer`.
    TormentorTimer = "CDOTAUserMsg_TormentorTimer" {
        optional {
            player_id: i32 = 1,
            negative: bool = 2,
        }
    }

    /// `CDOTAUserMsg_EmptyTeleportAlert`.
    EmptyTeleportAlert = "CDOTAUserMsg_EmptyTeleportAlert" {
        optional {
            source_player_id: i32 = 1,
            target_player_id: i32 = 2,
            cooldown_seconds: i32 = 3,
        }
    }

    /// `CDOTAUserMsg_QuickBuyAlert`.
    QuickBuyAlert = "CDOTAUserMsg_QuickBuyAlert" {
        optional {
            player_id: i32 = 1,
            item_ability_id: i32 = 2,
            gold_cost: i32 = 3,
            item_cooldown_seconds: i32 = 4,
            show_buyback: bool = 5,
        }
    }

    /// `CDOTAUserMsg_MinimapDebugPoint`.
    MinimapDebugPoint<'a> = "CDOTAUserMsg_MinimapDebugPoint" {
        optional {
            color: u32 = 2,
            size: i32 = 3,
            duration: f32 = 4,
            index: i32 = 5,
        }
        message {
            location: Vector = 1,
        }
    }

    /// `CDOTAUserMsg_InvalidCommand`.
    InvalidCommand<'a> = "CDOTAUserMsg_InvalidCommand" {
        optional {
            message: &'a str = 1,
            sequence_number: i32 = 2,
        }
    }

    /// `CDOTAUserMsg_HudError`.
    HudError = "CDOTAUserMsg_HudError" {
        optional {
            order_id: i32 = 1,
            sequence_number: i32 = 2,
        }
    }

    /// `CDOTAUserMsg_SetNextAutobuyItem`.
    SetNextAutobuyItem<'a> = "CDOTAUserMsg_SetNextAutobuyItem" {
        optional {
            name: &'a str = 1,
        }
    }

    /// `CDOTAUserMsg_HalloweenDrops`.
    HalloweenDrops<'a> = "CDOTAUserMsg_HalloweenDrops" {
        optional {
            prize_list: u32 = 3,
        }
        repeated {
            item_defs: u32 = 1 packed,
            player_ids: i32 = 2 packed,
        }
    }

    /// `CDOTAUserMsg_CourierLeftFountainAlert`.
    CourierLeftFountainAlert = "CDOTAUserMsg_CourierLeftFountainAlert" {
        optional {
            owning_player_id: i32 = 1,
        }
    }

    /// `CDOTAUserMsg_ItemPurchased`.
    ItemPurchased = "CDOTAUserMsg_ItemPurchased" {
        optional {
            item_ability_id: i32 = 1,
            from_combine: bool = 2,
        }
    }

    /// `CDOTAUserMsg_ItemFound`.
    ItemFound = "CDOTAUserMsg_ItemFound" {
        optional {
            player: i32 = 1,
            quality: i32 = 2,
            rarity: i32 = 3,
            method: i32 = 4,
            itemdef: u32 = 5,
        }
    }

    /// `CDOTAUserMsg_TutorialTipInfo`.
    TutorialTipInfo<'a> = "CDOTAUserMsg_TutorialTipInfo" {
        optional {
            name: &'a str = 1,
            progress: i32 = 2,
        }
    }

    /// `CDOTAUserMsg_TutorialFinish`.
    TutorialFinish<'a> = "CDOTAUserMsg_TutorialFinish" {
        optional {
            heading: &'a str = 1,
            emblem: &'a str = 2,
            body: &'a str = 3,
            success: bool = 4,
        }
    }

    /// `CDOTAUserMsg_TutorialMinimapPosition`.
    TutorialMinimapPosition = "CDOTAUserMsg_TutorialMinimapPosition" {}

    /// `CDOTAUserMsg_SendGenericToolTip`.
    SendGenericToolTip<'a> = "CDOTAUserMsg_SendGenericToolTip" {
        optional {
            title: &'a str = 1,
            text: &'a str = 2,
            entindex: i32 = 3,
            close: bool = 4,
        }
    }

    /// `CDOTAUserMsg_WorldLine`.
    WorldLine<'a> = "CDOTAUserMsg_WorldLine" {
        optional {
            player_id: i32 = 1,
        }
        message {
            worldline: WorldLineData = 2,
        }
    }

    /// `CDOTAUserMsg_ReceivedXmasGift`.
    ReceivedXmasGift<'a> = "CDOTAUserMsg_ReceivedXmasGift" {
        optional {
            player_id: i32 = 1,
            item_name: &'a str = 2,
            inventory_slot: i32 = 3,
        }
    }

    /// `CDOTAUserMsg_ShowSurvey`.
    ShowSurvey<'a> = "CDOTAUserMsg_ShowSurvey" {
        optional {
            survey_id: i32 = 1,
            match_id: u64 = 2,
            response_style: &'a str = 3,
            teammate_hero_id: i32 = 4,
            teammate_name: &'a str = 5,
            teammate_account_id: u32 = 6,
        }
    }

    /// `CDOTAUserMsg_UpdateSharedContent`.
    UpdateSharedContent = "CDOTAUserMsg_UpdateSharedContent" {
        optional {
            slot_type: i32 = 1,
        }
    }

    /// `CDOTAUserMsg_TutorialRequestExp`.
    TutorialRequestExp = "CDOTAUserMsg_TutorialRequestExp" {}

    /// `CDOTAUserMsg_TutorialFade`.
    TutorialFade = "CDOTAUserMsg_TutorialFade" {
        optional {
            tgt_alpha: i32 = 1,
        }
    }

    /// `CDOTAUserMsg_TutorialPingMinimap`.
    TutorialPingMinimap = "CDOTAUserMsg_TutorialPingMinimap" {
        optional {
            player_id: i32 = 1,
            pos_x: f32 = 2,
            pos_y: f32 = 3,
            pos_z: f32 = 4,
            entity_index: i32 = 5,
        }
    }

    /// `CDOTAUserMsg_AddQuestLogEntry`.
    AddQuestLogEntry<'a> = "CDOTAUserMsg_AddQuestLogEntry" {
        optional {
            npc_name: &'a str = 1,
            npc_dialog: &'a str = 2,
        }
    }

    /// `CDOTAUserMsg_SendStatPopup`.
    SendStatPopup<'a> = "CDOTAUserMsg_SendStatPopup" {
        optional {
            player_id: i32 = 1,
        }
        message {
            statpopup: StatPopupData = 2,
        }
    }

    /// `CDOTAUserMsg_DismissAllStatPopups`.
    DismissAllStatPopups<'a> = "CDOTAUserMsg_DismissAllStatPopups" {
        message {
            dismissallmsg: DismissAllStatPopupsData = 1,
        }
    }

    /// `CDOTAUserMsg_SendRoshanSpectatorPhase`.
    SendRoshanSpectatorPhase = "CDOTAUserMsg_SendRoshanSpectatorPhase" {
        optional {
            phase: RoshanPhase = 1,
            phase_start_time: i32 = 2,
            phase_length: i32 = 3,
        }
    }

    /// `CDOTAUserMsg_SendFinalGold`.
    SendFinalGold<'a> = "CDOTAUserMsg_SendFinalGold" {
        repeated {
            reliable_gold: u32 = 1 packed,
            unreliable_gold: u32 = 2 packed,
        }
    }

    /// `CDOTAUserMsg_CustomMsg`.
    CustomMsg<'a> = "CDOTAUserMsg_CustomMsg" {
        optional {
            message: &'a str = 1,
            player_id: i32 = 2,
            value: i32 = 3,
        }
    }

    /// `CDOTAUserMsg_CoachHUDPing`.
    CoachHudPing<'a> = "CDOTAUserMsg_CoachHUDPing" {
        optional {
            player_id: i32 = 1,
        }
        message {
            hud_ping: CoachHudPingData = 2,
        }
    }

    /// `CDOTAUserMsg_ClientLoadGridNav`.
    ClientLoadGridNav = "CDOTAUserMsg_ClientLoadGridNav" {}

    /// `CDOTAUserMsg_ShowGenericPopup`.
    ShowGenericPopup<'a> = "CDOTAUserMsg_ShowGenericPopup" {
        optional {
            header: &'a str = 1,
            body: &'a str = 2,
            param1: &'a str = 3,
            param2: &'a str = 4,
            tint_screen: bool = 5,
            show_no_other_dialogs: bool = 6,
        }
    }

    /// `CDOTAUserMsg_VoteStart`.
    VoteStart<'a> = "CDOTAUserMsg_VoteStart" {
        optional {
            title: &'a str = 1,
            duration: f32 = 2,
            choice_count: i32 = 3,
        }
        repeated {
            choices: &'a str = 4,
        }
    }

    /// `CDOTAUserMsg_VoteUpdate`.
    VoteUpdate<'a> = "CDOTAUserMsg_VoteUpdate" {
        repeated {
            choice_counts: i32 = 1 packed,
        }
    }

    /// `CDOTAUserMsg_VoteEnd`.
    VoteEnd = "CDOTAUserMsg_VoteEnd" {
        optional {
            selected_choice: i32 = 1,
        }
    }

    /// `CDOTAUserMsg_BoosterStatePlayer`.
    BoosterStatePlayer<'a> = "CDOTAUserMsg_BoosterStatePlayer" {
        optional {
            player_id: i32 = 1,
            bonus: f32 = 2,
            event_bonus: f32 = 3,
            bonus_item_id: u32 = 4,
            event_bonus_item_id: u32 = 5,
        }
    }

    /// `CDOTAUserMsg_BoosterState`.
    BoosterState<'a> = "CDOTAUserMsg_BoosterState" {
        messages {
            boosted_players: BoosterStatePlayer = 1,
        }
    }

    /// `CDOTAUserMsg_StatsHeroLookup`.
    StatsHeroLookup<'a> = "CDOTAUserMsg_StatsHeroLookup" {
        optional {
            player_id: i32 = 1,
            hero_id: i32 = 2,
            hero_name: &'a str = 3,
            persona: &'a str = 4,
        }
    }

    /// `CDOTAUserMsg_StatsHeroPositionInfo.PositionPair`.
    StatsHeroPositionPair<'a> = "CDOTAUserMsg_StatsHeroPositionInfo.PositionPair" {
        optional {
            position_category: PositionCategory = 1,
            position_count: u32 = 2,
        }
    }

    /// `CDOTAUserMsg_StatsHeroPositionInfo`.
    StatsHeroPositionInfo<'a> = "CDOTAUserMsg_StatsHeroPositionInfo" {
        optional {
            average_position: f32 = 1,
        }
        messages {
            position_details: StatsHeroPositionPair = 2,
        }
    }

    /// `CDOTAUserMsg_StatsHeroMinuteDetails`.
    StatsHeroMinuteDetails<'a> = "CDOTAUserMsg_StatsHeroMinuteDetails" {
        optional {
            last_hits: u32 = 1,
            hero_kills: u32 = 2,
            hero_damage: u32 = 3,
            tower_damage: u32 = 4,
            total_xp: u32 = 6,
            net_worth: u32 = 7,
            harvested_creep_gold: u32 = 8,
            claimed_farm: u32 = 9,
            wards_placed: u32 = 10,
            runes_collected: u32 = 11,
            tps_used: u32 = 12,
        }
        repeated {
            mana_spent: u32 = 13 packed,
            damage_absorbed: u32 = 14 packed,
            damage_done: u32 = 15 packed,
        }
        message {
            position_info: StatsHeroPositionInfo = 5,
        }
    }

    /// `CDOTAUserMsg_StatsTeamMinuteDetails.LocationPerformance`.
    StatsLocationPerformance<'a> = "CDOTAUserMsg_StatsTeamMinuteDetails.LocationPerformance" {
        optional {
            location_category: u32 = 1,
            stat_type: u32 = 2,
            value: u32 = 3,
        }
    }

    /// `CDOTAUserMsg_StatsTeamMinuteDetails`.
    StatsTeamMinuteDetails<'a> = "CDOTAUserMsg_StatsTeamMinuteDetails" {
        optional {
            tower_kills: u32 = 2,
            barrack_kills: u32 = 3,
            available_lane_creep_gold: u32 = 4,
            balance_kill_value: u32 = 5,
            balance_tower_value: u32 = 6,
            balance_barracks_value: u32 = 7,
            balance_gold_value: u32 = 8,
            balance_xp_value: u32 = 9,
        }
        messages {
            player_stats: StatsHeroMinuteDetails = 1,
            lane_performance: StatsLocationPerformance = 10,
        }
    }

    /// `CDOTAUserMsg_StatsPlayerKillShare`.
    StatsPlayerKillShare<'a> = "CDOTAUserMsg_StatsPlayerKillShare" {
        optional {
            player_id: i32 = 1,
            kill_share_percent: f32 = 2,
            player_loc_x: f32 = 3,
            player_loc_y: f32 = 4,
            health_percent: f32 = 5,
            mana_percent: f32 = 6,
        }
    }

    /// `CDOTAUserMsg_StatsKillDetails`.
    StatsKillDetails<'a> = "CDOTAUserMsg_StatsKillDetails" {
        optional {
            victim_id: i32 = 1,
            damage_to_kill: u32 = 3,
            effective_health: u32 = 4,
            death_time: f32 = 5,
            killer_id: i32 = 6,
        }
        messages {
            kill_shares: StatsPlayerKillShare = 2,
        }
    }

    /// `CDOTAUserMsg_StatsMatchDetails.CDOTAUserMsg_StatsFightTeamDetails`.
    StatsFightTeamDetails<'a> = "CDOTAUserMsg_StatsMatchDetails.CDOTAUserMsg_StatsFightTeamDetails" {
        optional {
            gold_delta: u32 = 3,
            xp_delta: u32 = 4,
        }
        repeated {
            participants: i32 = 1 packed,
            deaths: i32 = 2 packed,
        }
    }

    /// `CDOTAUserMsg_StatsMatchDetails.CDOTAUserMsg_StatsFightDetails`.
    StatsFightDetails<'a> = "CDOTAUserMsg_StatsMatchDetails.CDOTAUserMsg_StatsFightDetails" {
        optional {
            start_time: f32 = 1,
            end_time: f32 = 2,
        }
        message {
            radiant_fight_details: StatsFightTeamDetails = 3,
            dire_fight_details: StatsFightTeamDetails = 4,
        }
    }

    /// `CDOTAUserMsg_StatsMatchDetails`.
    StatsMatchDetails<'a> = "CDOTAUserMsg_StatsMatchDetails" {
        messages {
            hero_lookup: StatsHeroLookup = 1,
            radiant_stats: StatsTeamMinuteDetails = 2,
            dire_stats: StatsTeamMinuteDetails = 3,
            radiant_kills: StatsKillDetails = 4,
            dire_kills: StatsKillDetails = 5,
            fight_details: StatsFightDetails = 6,
        }
    }

    /// `CDOTAUserMsg_MiniTaunt`.
    MiniTaunt = "CDOTAUserMsg_MiniTaunt" {
        optional {
            taunting_player_id: i32 = 1,
        }
    }

    /// `CDOTAUserMsg_SpeechBubble`.
    SpeechBubble = "CDOTAUserMsg_SpeechBubble" {
        optional {
            destroy_all: bool = 1,
        }
    }

    /// `CDOTAUserMsg_CustomHeaderMessage`.
    CustomHeaderMessage<'a> = "CDOTAUserMsg_CustomHeaderMessage" {
        optional {
            player_id: i32 = 1,
            duration: f32 = 2,
            message: &'a str = 3,
            value: i32 = 4,
        }
    }

    /// `CMsgHeroAbilityStat`.
    HeroAbilityStat<'a> = "CMsgHeroAbilityStat" {
        optional {
            stat_type: HeroStatType = 1,
            int_value: i32 = 2,
            float_value: f32 = 3,
        }
    }

    /// `CMsgCombatAnalyzerPlayerStat`.
    CombatAnalyzerPlayerStat<'a> = "CMsgCombatAnalyzerPlayerStat" {
        optional {
            account_id: u32 = 1,
        }
        messages {
            hero_ability_stats: HeroAbilityStat = 2,
        }
    }

    /// `CMsgCombatAnalyzerStats`.
    CombatAnalyzerStats<'a> = "CMsgCombatAnalyzerStats" {
        optional {
            match_id: u64 = 1,
        }
        messages {
            player_stats: CombatAnalyzerPlayerStat = 2,
        }
    }

    /// `CDOTAUserMsg_BeastChat`.
    BeastChat<'a> = "CDOTAUserMsg_BeastChat" {
        optional {
            team: u32 = 1,
            format: &'a str = 2,
            message: &'a str = 3,
            target: &'a str = 4,
        }
    }

    /// `CDOTAUserMsg_CustomHudElement_Create`.
    CustomHudElementCreate<'a> = "CDOTAUserMsg_CustomHudElement_Create" {
        optional {
            element_id: &'a str = 1,
            layout_filename: &'a str = 2,
            data: &'a [u8] = 3,
        }
    }

    /// `CDOTAUserMsg_CustomHudElement_Modify`.
    CustomHudElementModify<'a> = "CDOTAUserMsg_CustomHudElement_Modify" {
        optional {
            element_id: &'a str = 1,
            modify_visible: bool = 2,
            data: &'a [u8] = 3,
        }
    }

    /// `CDOTAUserMsg_CustomHudElement_Destroy`.
    CustomHudElementDestroy<'a> = "CDOTAUserMsg_CustomHudElement_Destroy" {
        optional {
            element_id: &'a str = 1,
        }
    }

    /// `CDOTAUserMsg_CompendiumStatePlayer`.
    CompendiumStatePlayer<'a> = "CDOTAUserMsg_CompendiumStatePlayer" {
        optional {
            player_id: i32 = 1,
            level: u32 = 2,
        }
    }

    /// `CDOTAUserMsg_CompendiumState`.
    CompendiumState<'a> = "CDOTAUserMsg_CompendiumState" {
        messages {
            compendium_players: CompendiumStatePlayer = 1,
        }
    }

    /// `CDOTAUserMsg_XPAlert`.
    XpAlert = "CDOTAUserMsg_XPAlert" {
        optional {
            player_id: i32 = 1,
            target_entindex: i32 = 2,
        }
    }

    /// `CDOTAUserMsg_TalentTreeAlert`.
    TalentTreeAlert = "CDOTAUserMsg_TalentTreeAlert" {
        optional {
            player_id: i32 = 1,
            target_entindex: i32 = 2,
            ability_id: i32 = 3,
            slot: i32 = 4,
            learned: bool = 5,
        }
    }

    /// `CDOTAUserMsg_UpdateQuestProgress`.
    UpdateQuestProgress = "CDOTAUserMsg_UpdateQuestProgress" {}

    /// `CDOTAUserMsg_QuestStatus`.
    QuestStatus = "CDOTAUserMsg_QuestStatus" {
        optional {
            player_id: i32 = 1,
            quest_id: u32 = 2,
            challenge_id: u32 = 3,
            progress: u32 = 4,
            goal: u32 = 5,
            query: u32 = 6,
            fail_gametime: f32 = 7,
            item_ability_id: i32 = 8,
        }
    }

    /// `CDOTAUserMsg_SuggestHeroPick`.
    SuggestHeroPick = "CDOTAUserMsg_SuggestHeroPick" {
        optional {
            player_id: i32 = 1,
            hero_id: i32 = 2,
            ban: bool = 3,
            facet_id: u32 = 4,
        }
    }

    /// `CDOTAUserMsg_SuggestHeroRole`.
    SuggestHeroRole<'a> = "CDOTAUserMsg_SuggestHeroRole" {
        optional {
            player_id: i32 = 1,
            hero_role: &'a str = 2,
        }
    }

    /// `CDOTAUserMsg_KillcamDamageTaken`.
    KillcamDamageTaken<'a> = "CDOTAUserMsg_KillcamDamageTaken" {
        optional {
            player_id: i32 = 1,
            damage_taken: u32 = 2,
            item_type: u32 = 3,
            item_ability_id: i32 = 4,
            hero_name: &'a str = 5,
            damage_color: &'a str = 6,
        }
    }

    /// `CDOTAUserMsg_RollDiceResult`.
    RollDiceResult = "CDOTAUserMsg_RollDiceResult" {
        optional {
            player_id: i32 = 1,
            channel_type: u32 = 2,
            roll_min: u32 = 3,
            roll_max: u32 = 4,
            result: u32 = 5,
        }
    }

    /// `CDOTAUserMsg_FlipCoinResult`.
    FlipCoinResult = "CDOTAUserMsg_FlipCoinResult" {
        optional {
            player_id: i32 = 1,
            channel_type: u32 = 2,
            result: bool = 3,
        }
    }

    /// `CDOTAUserMessage_RequestItemSuggestions`.
    RequestItemSuggestions = "CDOTAUserMessage_RequestItemSuggestions" {
        optional {
            player_id: i32 = 1,
        }
    }

    /// `CDOTAUserMsg_ChatWheelCooldown`.
    ChatWheelCooldown = "CDOTAUserMsg_ChatWheelCooldown" {
        optional {
            message_id: u32 = 1,
            cooldown_remaining: f32 = 2,
        }
    }

    /// `CDOTAUserMsg_AbilityDraftRequestAbility`.
    AbilityDraftRequestAbility = "CDOTAUserMsg_AbilityDraftRequestAbility" {
        optional {
            player_id: i32 = 1,
            requested_ability_id: i32 = 2,
            ctrl_is_down: bool = 3,
            requested_hero_id: i32 = 4,
            requested_facet_key: u64 = 5,
        }
    }

    /// `CDOTAUserMsg_GiftPlayer`.
    GiftPlayer = "CDOTAUserMsg_GiftPlayer" {
        optional {
            source_player_id: i32 = 1,
            target_player_id: i32 = 2,
            gift_item_def_index: u32 = 3,
        }
    }

    /// `CDOTAUserMsg_ReplaceQueryUnit`.
    ReplaceQueryUnit = "CDOTAUserMsg_ReplaceQueryUnit" {
        optional {
            player_id: i32 = 1,
            source_entindex: i32 = 2,
            target_entindex: i32 = 3,
        }
    }

    /// `CDOTAUserMsg_ESArcanaCombo`.
    EsArcanaCombo = "CDOTAUserMsg_ESArcanaCombo" {
        optional {
            ehandle: u32 = 1,
            combo_count: u32 = 2,
            arcana_level: u32 = 3,
        }
    }

    /// `CDOTAUserMsg_ESArcanaComboSummary`.
    EsArcanaComboSummary = "CDOTAUserMsg_ESArcanaComboSummary" {
        optional {
            ehandle: u32 = 1,
            combo_count: u32 = 2,
            damage_amount: u32 = 3,
        }
    }

    /// `CDOTAUserMsg_OMArcanaCombo`.
    OmArcanaCombo = "CDOTAUserMsg_OMArcanaCombo" {
        optional {
            ehandle: u32 = 1,
            multicast_amount: u32 = 2,
            arcana_level: u32 = 3,
            multicast_chance: u32 = 4,
        }
    }

    /// `CDOTAUserMsg_ShovelUnearth`.
    ShovelUnearth<'a> = "CDOTAUserMsg_ShovelUnearth" {
        optional {
            player_id: i32 = 1,
            all_chat: bool = 2,
            locstring: &'a str = 3,
            quantity: u32 = 4,
        }
    }

    /// `CDOTAUserMsg_AllStarEvent.PlayerScore`.
    AllStarPlayerScore<'a> = "CDOTAUserMsg_AllStarEvent.PlayerScore" {
        optional {
            player_id: i32 = 1,
            score_sans_kda: u32 = 2,
        }
    }

    /// `CDOTAUserMsg_AllStarEvent`.
    AllStarEvent<'a> = "CDOTAUserMsg_AllStarEvent" {
        optional {
            source_player_id: i32 = 1,
            target_player_id: i32 = 2,
            point_amount: u32 = 3,
            event_id: u32 = 4,
        }
        messages {
            player_scores: AllStarPlayerScore = 5,
        }
    }

    /// `CDOTAUserMsg_QueuedOrderRemoved`.
    QueuedOrderRemoved<'a> = "CDOTAUserMsg_QueuedOrderRemoved" {
        repeated {
            unit_order_sequence: u32 = 1 packed,
        }
    }

    /// `CDOTAUserMsg_DebugChallenge`.
    DebugChallenge = "CDOTAUserMsg_DebugChallenge" {
        optional {
            challenge_type: u32 = 1,
            challenge_query_id: u32 = 2,
            event_id: u32 = 3,
            instance_id: u32 = 4,
            challenge_var_0: u32 = 5,
            challenge_var_1: u32 = 6,
            challenge_max_rank: u32 = 7,
        }
    }

    /// `CDOTAUserMsg_MoveCameraToUnit`.
    MoveCameraToUnit = "CDOTAUserMsg_MoveCameraToUnit" {
        optional {
            unit_ehandle: u32 = 1,
        }
    }

    /// `CDOTAUserMsg_PauseMinigameData.DataBit`.
    PauseMinigameDataBit<'a> = "CDOTAUserMsg_PauseMinigameData.DataBit" {
        optional {
            index: u32 = 1,
            data: i32 = 2,
            data_extra: i64 = 3,
        }
    }

    /// `CDOTAUserMsg_PauseMinigameData`.
    PauseMinigameData<'a> = "CDOTAUserMsg_PauseMinigameData" {
        messages {
            data_bits: PauseMinigameDataBit = 1,
        }
    }

    /// `CDOTAUserMsg_VersusScene_PlayerBehavior`.
    VersusScenePlayerBehaviorMsg<'a> = "CDOTAUserMsg_VersusScene_PlayerBehavior" {
        optional {
            player_id: i32 = 1,
            behavior: VersusScenePlayerBehavior = 2,
        }
        message {
            play_activity: VersusScenePlayActivity = 3,
            chat_wheel: VersusSceneChatWheel = 4,
            playback_rate: VersusScenePlaybackRate = 5,
        }
    }

    /// `CDOTAUserMsg_QoP_ArcanaSummary`.
    QopArcanaSummary = "CDOTAUserMsg_QoP_ArcanaSummary" {
        optional {
            ehandle: u32 = 1,
            arcana_level: u32 = 2,
            players_hit: u32 = 3,
            players_killed: u32 = 4,
        }
    }

    /// `CDOTAUserMsg_HotPotato_Created`.
    HotPotatoCreated = "CDOTAUserMsg_HotPotato_Created" {
        optional {
            player_id_1: i32 = 1,
            player_id_2: i32 = 2,
        }
    }

    /// `CDOTAUserMsg_HotPotato_Exploded`.
    HotPotatoExploded = "CDOTAUserMsg_HotPotato_Exploded" {
        optional {
            player_id: i32 = 1,
        }
    }

    /// `CDOTAUserMsg_WK_Arcana_Progress`.
    WkArcanaProgress = "CDOTAUserMsg_WK_Arcana_Progress" {
        optional {
            ehandle: u32 = 1,
            arcana_level: u32 = 2,
            hero_id: i32 = 3,
        }
    }

    /// `CDOTAUserMsg_WRArcanaProgress`.
    WrArcanaProgress = "CDOTAUserMsg_WRArcanaProgress" {
        optional {
            ehandle: u32 = 1,
            target_ehandle: u32 = 2,
            arrows_landed: u32 = 3,
            damage_dealt: u32 = 4,
            target_hp: u32 = 5,
            target_max_hp: u32 = 6,
            arcana_level: u32 = 7,
        }
    }

    /// `CDOTAUserMsg_WRArcanaSummary`.
    WrArcanaSummary = "CDOTAUserMsg_WRArcanaSummary" {
        optional {
            ehandle: u32 = 1,
            target_ehandle: u32 = 2,
            arrows_landed: u32 = 3,
            damage_dealt: u32 = 4,
            target_hp: u32 = 5,
            target_max_hp: u32 = 6,
            arcana_level: u32 = 7,
            success: bool = 8,
        }
    }

    /// `CDOTAUserMsg_EmptyItemSlotAlert`.
    EmptyItemSlotAlert = "CDOTAUserMsg_EmptyItemSlotAlert" {
        optional {
            source_player_id: i32 = 1,
            target_player_id: i32 = 2,
            slot_index: i32 = 3,
            cooldown_seconds: i32 = 4,
        }
    }

    /// `CDOTAUserMsg_AghsStatusAlert`.
    AghsStatusAlert = "CDOTAUserMsg_AghsStatusAlert" {
        optional {
            source_player_id: i32 = 1,
            target_player_id: i32 = 2,
            target_entindex: i32 = 3,
            alert_type: u32 = 4,
            has_scepter: bool = 5,
            has_shard: bool = 6,
        }
    }

    /// `CDOTAUserMsg_ContextualTip`.
    ContextualTip<'a> = "CDOTAUserMsg_ContextualTip" {
        optional {
            tip_id: i32 = 1,
            force_annotation: bool = 5,
            variant: i32 = 6,
            int_param: i32 = 7,
            int_param2: i32 = 8,
            float_param: f32 = 9,
            float_param2: f32 = 10,
            string_param: &'a str = 11,
            string_param2: &'a str = 12,
            tip_text_override: &'a str = 13,
            tip_annotation_override: &'a str = 14,
            panorama_snippet: &'a str = 15,
        }
        repeated {
            referenced_abilities: &'a str = 2,
            referenced_units: &'a str = 3,
            panorama_classes: &'a str = 4,
        }
    }

    /// `CDOTAUserMsg_RockPaperScissorsStarted`.
    RockPaperScissorsStarted = "CDOTAUserMsg_RockPaperScissorsStarted" {
        optional {
            player_id_source: i32 = 1,
            player_id_target: i32 = 2,
        }
    }

    /// `CDOTAUserMsg_RockPaperScissorsFinished`.
    RockPaperScissorsFinished = "CDOTAUserMsg_RockPaperScissorsFinished" {
        optional {
            player_id_1: i32 = 1,
            player_id_2: i32 = 2,
            player_1_choice: i32 = 3,
            player_2_choice: i32 = 4,
        }
    }

    /// `CDOTAUserMsg_DuelOpponentKilled`.
    DuelOpponentKilled = "CDOTAUserMsg_DuelOpponentKilled" {
        optional {
            player_id_winner: i32 = 1,
            player_id_loser: i32 = 2,
        }
    }

    /// `CDOTAUserMsg_DuelAccepted`.
    DuelAccepted = "CDOTAUserMsg_DuelAccepted" {
        optional {
            player_id_1: i32 = 1,
            player_id_2: i32 = 2,
        }
    }

    /// `CDOTAUserMsg_DuelRequested`.
    DuelRequested = "CDOTAUserMsg_DuelRequested" {
        optional {
            player_id_requestor: i32 = 1,
        }
    }

    /// `CDOTAUserMsg_MuertaReleaseEvent_AssignedTargetKilled`.
    MuertaAssignedTargetKilled = "CDOTAUserMsg_MuertaReleaseEvent_AssignedTargetKilled" {
        optional {
            player_id_killer: i32 = 1,
            player_id_target: i32 = 2,
            points: i32 = 3,
            points_total: i32 = 4,
            last_hit: bool = 5,
        }
    }

    /// `CDOTAUserMsg_PlayerDraftSuggestPick`.
    PlayerDraftSuggestPick = "CDOTAUserMsg_PlayerDraftSuggestPick" {
        optional {
            player_id: i32 = 1,
            suggestion_player_id: i32 = 2,
        }
    }

    /// `CDOTAUserMsg_PlayerDraftPick`.
    PlayerDraftPick = "CDOTAUserMsg_PlayerDraftPick" {
        optional {
            player_id_captain: i32 = 1,
            player_id_target: i32 = 2,
            team: i32 = 3,
        }
    }

    /// `CDOTAUserMsg_FacetPing`.
    FacetPing = "CDOTAUserMsg_FacetPing" {
        optional {
            player_id: i32 = 1,
            facet_strhash: u32 = 2,
            entity_id: u32 = 3,
            all_chat: bool = 4,
        }
    }

    /// `CDOTAUserMsg_InnatePing`.
    InnatePing = "CDOTAUserMsg_InnatePing" {
        optional {
            player_id: i32 = 1,
            entity_id: u32 = 2,
            all_chat: bool = 3,
        }
    }

    /// `CDOTAUserMsg_NeutralCraftAvailable`.
    NeutralCraftAvailable = "CDOTAUserMsg_NeutralCraftAvailable" {}

    /// `CDOTAUserMsg_TimerAlert`.
    TimerAlert = "CDOTAUserMsg_TimerAlert" {
        optional {
            player_id: i32 = 1,
            timer_alert_type: TimerAlertType = 2,
        }
    }

    /// `CDOTAUserMsg_MadstoneAlert`.
    MadstoneAlert = "CDOTAUserMsg_MadstoneAlert" {
        optional {
            player_id: i32 = 1,
            target_entindex: i32 = 2,
            tier: i32 = 3,
            madstone_alert_type: MadstoneAlertType = 4,
            value: i32 = 5,
        }
    }

    /// `CDOTAUserMsg_MonsterHunter_InvestigationsAvailable`.
    MonsterHunterInvestigationsAvailable<'a> = "CDOTAUserMsg_MonsterHunter_InvestigationsAvailable" {
        messages {
            investigations: MonsterHunterInvestigation = 1,
        }
    }

    /// `CDOTAUserMsg_MonsterHunter_InvestigationGameState`.
    MonsterHunterInvestigationGameState<'a> = "CDOTAUserMsg_MonsterHunter_InvestigationGameState" {
        optional {
            investigations_locked: bool = 2,
        }
        message {
            investigation_game_state: MonsterHunterInvestigationGameStateData = 1,
        }
    }

    /// `CDOTAUserMsg_MonsterHunter_HuntAlert`.
    MonsterHunterHuntAlert = "CDOTAUserMsg_MonsterHunter_HuntAlert" {
        optional {
            player_id: i32 = 1,
            hero_id: i32 = 2,
            hunt_alert_type: HuntAlertType = 3,
            hunt_status_type: HuntStatusType = 4,
            index: i32 = 5,
        }
    }

    /// `CDOTAUserMsg_GiveItem`.
    GiveItem = "CDOTAUserMsg_GiveItem" {
        optional {
            giver_ent_index: u32 = 1,
            receiver_ent_index: u32 = 2,
            item_ent_index: u32 = 3,
            give_status: GiveItemStatus = 4,
            id: u32 = 5,
        }
    }

    /// `CDOTAUserMsg_TidehunterArcanaProgress_Ravages`.
    TidehunterArcanaProgressRavages = "CDOTAUserMsg_TidehunterArcanaProgress_Ravages" {}

    /// `CDOTAUserMsg_TidehunterArcanaProgress_Fish`.
    TidehunterArcanaProgressFish = "CDOTAUserMsg_TidehunterArcanaProgress_Fish" {}

}

pub(crate) fn decode_message<'a>(
    kind: u32,
    payload: &'a [u8],
) -> Result<Message<'a>, MessageError> {
    Ok(match kind {
        kinds::AI_DEBUG_LINE => Message::AiDebugLine(AiDebugLine::decode(payload)?),
        kinds::COMBAT_HERO_POSITIONS => {
            Message::CombatHeroPositions(CombatHeroPositions::decode(payload)?)
        }
        kinds::INVALID_COMMAND => Message::InvalidCommand(InvalidCommand::decode(payload)?),
        kinds::MINI_KILL_CAM_INFO => Message::MiniKillCamInfo(MiniKillCamInfo::decode(payload)?),
        kinds::MINIMAP_DEBUG_POINT => {
            Message::MinimapDebugPoint(MinimapDebugPoint::decode(payload)?)
        }
        kinds::SET_NEXT_AUTOBUY_ITEM => {
            Message::SetNextAutobuyItem(SetNextAutobuyItem::decode(payload)?)
        }
        kinds::TUTORIAL_TIP_INFO => Message::TutorialTipInfo(TutorialTipInfo::decode(payload)?),
        kinds::HUD_ERROR => Message::HudError(HudError::decode(payload)?),
        kinds::ITEM_PURCHASED => Message::ItemPurchased(ItemPurchased::decode(payload)?),
        kinds::PING => Message::Ping(Ping::decode(payload)?),
        kinds::ITEM_FOUND => Message::ItemFound(ItemFound::decode(payload)?),
        kinds::SWAP_VERIFY => Message::SwapVerify(SwapVerify::decode(payload)?),
        kinds::WORLD_LINE => Message::WorldLine(WorldLine::decode(payload)?),
        kinds::HALLOWEEN_DROPS => Message::HalloweenDrops(HalloweenDrops::decode(payload)?),
        kinds::RECEIVED_XMAS_GIFT => Message::ReceivedXmasGift(ReceivedXmasGift::decode(payload)?),
        kinds::UPDATE_SHARED_CONTENT => {
            Message::UpdateSharedContent(UpdateSharedContent::decode(payload)?)
        }
        kinds::TUTORIAL_REQUEST_EXP => {
            Message::TutorialRequestExp(TutorialRequestExp::decode(payload)?)
        }
        kinds::TUTORIAL_PING_MINIMAP => {
            Message::TutorialPingMinimap(TutorialPingMinimap::decode(payload)?)
        }
        kinds::SHOW_SURVEY => Message::ShowSurvey(ShowSurvey::decode(payload)?),
        kinds::TUTORIAL_FADE => Message::TutorialFade(TutorialFade::decode(payload)?),
        kinds::ADD_QUEST_LOG_ENTRY => Message::AddQuestLogEntry(AddQuestLogEntry::decode(payload)?),
        kinds::SEND_STAT_POPUP => Message::SendStatPopup(SendStatPopup::decode(payload)?),
        kinds::TUTORIAL_FINISH => Message::TutorialFinish(TutorialFinish::decode(payload)?),
        kinds::SEND_GENERIC_TOOL_TIP => {
            Message::SendGenericToolTip(SendGenericToolTip::decode(payload)?)
        }
        kinds::SEND_FINAL_GOLD => Message::SendFinalGold(SendFinalGold::decode(payload)?),
        kinds::CUSTOM_MSG => Message::CustomMsg(CustomMsg::decode(payload)?),
        kinds::COACH_HUD_PING => Message::CoachHudPing(CoachHudPing::decode(payload)?),
        kinds::CLIENT_LOAD_GRID_NAV => {
            Message::ClientLoadGridNav(ClientLoadGridNav::decode(payload)?)
        }
        kinds::SHOW_GENERIC_POPUP => Message::ShowGenericPopup(ShowGenericPopup::decode(payload)?),
        kinds::VOTE_START => Message::VoteStart(VoteStart::decode(payload)?),
        kinds::VOTE_UPDATE => Message::VoteUpdate(VoteUpdate::decode(payload)?),
        kinds::VOTE_END => Message::VoteEnd(VoteEnd::decode(payload)?),
        kinds::BOOSTER_STATE => Message::BoosterState(BoosterState::decode(payload)?),
        kinds::TUTORIAL_MINIMAP_POSITION => {
            Message::TutorialMinimapPosition(TutorialMinimapPosition::decode(payload)?)
        }
        kinds::ENEMY_ITEM_ALERT => Message::EnemyItemAlert(EnemyItemAlert::decode(payload)?),
        kinds::STATS_MATCH_DETAILS => {
            Message::StatsMatchDetails(StatsMatchDetails::decode(payload)?)
        }
        kinds::MINI_TAUNT => Message::MiniTaunt(MiniTaunt::decode(payload)?),
        kinds::SPEECH_BUBBLE => Message::SpeechBubble(SpeechBubble::decode(payload)?),
        kinds::CUSTOM_HEADER_MESSAGE => {
            Message::CustomHeaderMessage(CustomHeaderMessage::decode(payload)?)
        }
        kinds::QUICK_BUY_ALERT => Message::QuickBuyAlert(QuickBuyAlert::decode(payload)?),
        kinds::STATS_HERO_DETAILS => {
            Message::CombatAnalyzerStats(CombatAnalyzerStats::decode(payload)?)
        }
        kinds::MODIFIER_ALERT => Message::ModifierAlert(ModifierAlert::decode(payload)?),
        kinds::HP_MANA_ALERT => Message::HpManaAlert(HpManaAlert::decode(payload)?),
        kinds::BEAST_CHAT => Message::BeastChat(BeastChat::decode(payload)?),
        kinds::CUSTOM_HUD_ELEMENT_CREATE => {
            Message::CustomHudElementCreate(CustomHudElementCreate::decode(payload)?)
        }
        kinds::CUSTOM_HUD_ELEMENT_MODIFY => {
            Message::CustomHudElementModify(CustomHudElementModify::decode(payload)?)
        }
        kinds::CUSTOM_HUD_ELEMENT_DESTROY => {
            Message::CustomHudElementDestroy(CustomHudElementDestroy::decode(payload)?)
        }
        kinds::COMPENDIUM_STATE => Message::CompendiumState(CompendiumState::decode(payload)?),
        kinds::XP_ALERT => Message::XpAlert(XpAlert::decode(payload)?),
        kinds::UPDATE_QUEST_PROGRESS => {
            Message::UpdateQuestProgress(UpdateQuestProgress::decode(payload)?)
        }
        kinds::QUEST_STATUS => Message::QuestStatus(QuestStatus::decode(payload)?),
        kinds::SUGGEST_HERO_PICK => Message::SuggestHeroPick(SuggestHeroPick::decode(payload)?),
        kinds::SUGGEST_HERO_ROLE => Message::SuggestHeroRole(SuggestHeroRole::decode(payload)?),
        kinds::KILLCAM_DAMAGE_TAKEN => {
            Message::KillcamDamageTaken(KillcamDamageTaken::decode(payload)?)
        }
        kinds::ROLL_DICE_RESULT => Message::RollDiceResult(RollDiceResult::decode(payload)?),
        kinds::FLIP_COIN_RESULT => Message::FlipCoinResult(FlipCoinResult::decode(payload)?),
        kinds::REQUEST_ITEM_SUGGESTIONS => {
            Message::RequestItemSuggestions(RequestItemSuggestions::decode(payload)?)
        }
        kinds::SEND_ROSHAN_SPECTATOR_PHASE => {
            Message::SendRoshanSpectatorPhase(SendRoshanSpectatorPhase::decode(payload)?)
        }
        kinds::CHAT_WHEEL_COOLDOWN => {
            Message::ChatWheelCooldown(ChatWheelCooldown::decode(payload)?)
        }
        kinds::DISMISS_ALL_STAT_POPUPS => {
            Message::DismissAllStatPopups(DismissAllStatPopups::decode(payload)?)
        }
        kinds::ABILITY_DRAFT_REQUEST_ABILITY => {
            Message::AbilityDraftRequestAbility(AbilityDraftRequestAbility::decode(payload)?)
        }
        kinds::REPLACE_QUERY_UNIT => Message::ReplaceQueryUnit(ReplaceQueryUnit::decode(payload)?),
        kinds::EMPTY_TELEPORT_ALERT => {
            Message::EmptyTeleportAlert(EmptyTeleportAlert::decode(payload)?)
        }
        kinds::ES_ARCANA_COMBO => Message::EsArcanaCombo(EsArcanaCombo::decode(payload)?),
        kinds::ES_ARCANA_COMBO_SUMMARY => {
            Message::EsArcanaComboSummary(EsArcanaComboSummary::decode(payload)?)
        }
        kinds::SHOVEL_UNEARTH => Message::ShovelUnearth(ShovelUnearth::decode(payload)?),
        kinds::ALL_STAR_EVENT => Message::AllStarEvent(AllStarEvent::decode(payload)?),
        kinds::TALENT_TREE_ALERT => Message::TalentTreeAlert(TalentTreeAlert::decode(payload)?),
        kinds::QUEUED_ORDER_REMOVED => {
            Message::QueuedOrderRemoved(QueuedOrderRemoved::decode(payload)?)
        }
        kinds::DEBUG_CHALLENGE => Message::DebugChallenge(DebugChallenge::decode(payload)?),
        kinds::OM_ARCANA_COMBO => Message::OmArcanaCombo(OmArcanaCombo::decode(payload)?),
        kinds::MOVE_CAMERA_TO_UNIT => Message::MoveCameraToUnit(MoveCameraToUnit::decode(payload)?),
        kinds::PAUSE_MINIGAME_DATA => {
            Message::PauseMinigameData(PauseMinigameData::decode(payload)?)
        }
        kinds::VERSUS_SCENE_PLAYER_BEHAVIOR => {
            Message::VersusScenePlayerBehaviorMsg(VersusScenePlayerBehaviorMsg::decode(payload)?)
        }
        kinds::QO_P_ARCANA_SUMMARY => Message::QopArcanaSummary(QopArcanaSummary::decode(payload)?),
        kinds::HOT_POTATO_CREATED => Message::HotPotatoCreated(HotPotatoCreated::decode(payload)?),
        kinds::HOT_POTATO_EXPLODED => {
            Message::HotPotatoExploded(HotPotatoExploded::decode(payload)?)
        }
        kinds::WK_ARCANA_PROGRESS => Message::WkArcanaProgress(WkArcanaProgress::decode(payload)?),
        kinds::WR_ARCANA_PROGRESS => Message::WrArcanaProgress(WrArcanaProgress::decode(payload)?),
        kinds::WR_ARCANA_SUMMARY => Message::WrArcanaSummary(WrArcanaSummary::decode(payload)?),
        kinds::EMPTY_ITEM_SLOT_ALERT => {
            Message::EmptyItemSlotAlert(EmptyItemSlotAlert::decode(payload)?)
        }
        kinds::AGHS_STATUS_ALERT => Message::AghsStatusAlert(AghsStatusAlert::decode(payload)?),
        kinds::PING_CONFIRMATION => Message::PingConfirmation(PingConfirmation::decode(payload)?),
        kinds::CONTEXTUAL_TIP => Message::ContextualTip(ContextualTip::decode(payload)?),
        kinds::NEUTRAL_CAMP_ALERT => Message::NeutralCampAlert(NeutralCampAlert::decode(payload)?),
        kinds::ROCK_PAPER_SCISSORS_STARTED => {
            Message::RockPaperScissorsStarted(RockPaperScissorsStarted::decode(payload)?)
        }
        kinds::ROCK_PAPER_SCISSORS_FINISHED => {
            Message::RockPaperScissorsFinished(RockPaperScissorsFinished::decode(payload)?)
        }
        kinds::DUEL_OPPONENT_KILLED => {
            Message::DuelOpponentKilled(DuelOpponentKilled::decode(payload)?)
        }
        kinds::DUEL_ACCEPTED => Message::DuelAccepted(DuelAccepted::decode(payload)?),
        kinds::DUEL_REQUESTED => Message::DuelRequested(DuelRequested::decode(payload)?),
        kinds::MUERTA_RELEASE_EVENT_ASSIGNED_TARGET_KILLED => {
            Message::MuertaAssignedTargetKilled(MuertaAssignedTargetKilled::decode(payload)?)
        }
        kinds::PLAYER_DRAFT_SUGGEST_PICK => {
            Message::PlayerDraftSuggestPick(PlayerDraftSuggestPick::decode(payload)?)
        }
        kinds::PLAYER_DRAFT_PICK => Message::PlayerDraftPick(PlayerDraftPick::decode(payload)?),
        kinds::GIFT_PLAYER => Message::GiftPlayer(GiftPlayer::decode(payload)?),
        kinds::FACET_PING => Message::FacetPing(FacetPing::decode(payload)?),
        kinds::INNATE_PING => Message::InnatePing(InnatePing::decode(payload)?),
        kinds::ROSHAN_TIMER => Message::RoshanTimer(RoshanTimer::decode(payload)?),
        kinds::NEUTRAL_CRAFT_AVAILABLE => {
            Message::NeutralCraftAvailable(NeutralCraftAvailable::decode(payload)?)
        }
        kinds::TIMER_ALERT => Message::TimerAlert(TimerAlert::decode(payload)?),
        kinds::MADSTONE_ALERT => Message::MadstoneAlert(MadstoneAlert::decode(payload)?),
        kinds::COURIER_LEFT_FOUNTAIN_ALERT => {
            Message::CourierLeftFountainAlert(CourierLeftFountainAlert::decode(payload)?)
        }
        kinds::MONSTER_HUNTER_INVESTIGATIONS_AVAILABLE => {
            Message::MonsterHunterInvestigationsAvailable(
                MonsterHunterInvestigationsAvailable::decode(payload)?,
            )
        }
        kinds::MONSTER_HUNTER_INVESTIGATION_GAME_STATE => {
            Message::MonsterHunterInvestigationGameState(
                MonsterHunterInvestigationGameState::decode(payload)?,
            )
        }
        kinds::MONSTER_HUNTER_HUNT_ALERT => {
            Message::MonsterHunterHuntAlert(MonsterHunterHuntAlert::decode(payload)?)
        }
        kinds::TORMENTOR_TIMER => Message::TormentorTimer(TormentorTimer::decode(payload)?),
        kinds::GIVE_ITEM => Message::GiveItem(GiveItem::decode(payload)?),
        kinds::TIDEHUNTER_ARCANA_PROGRESS_RAVAGES => Message::TidehunterArcanaProgressRavages(
            TidehunterArcanaProgressRavages::decode(payload)?,
        ),
        kinds::TIDEHUNTER_ARCANA_PROGRESS_FISH => {
            Message::TidehunterArcanaProgressFish(TidehunterArcanaProgressFish::decode(payload)?)
        }
        other => Message::Other(other),
    })
}
