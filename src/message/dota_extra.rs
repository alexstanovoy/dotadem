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
    WorldLineData<'a> = "CDOTAMsg_WorldLine" {
        x: i32 = 1,
        y: i32 = 2,
        z: i32 = 3,
        initial: bool = 4,
        end: bool = 5,
    }

    StatPopupData<'a> = "CDOTAMsg_SendStatPopup" {
        style: StatPopupType = 1,
        duration: f32 = 5,
        use_html: bool = 6,
        movie_name: &'a str = 7,
        rep stat_strings: &'a str = 2,
        rep stat_images: i32 = 3 packed,
        rep stat_image_types: i32 = 4 packed,
    }

    DismissAllStatPopupsData<'a> = "CDOTAMsg_DismissAllStatPopups" { time_delay: f32 = 1 }
    CoachHudPingData<'a> = "CDOTAMsg_CoachHUDPing" { x: u32 = 1, y: u32 = 2, tgtpath: &'a str = 3 }

    UnitOrderData<'a> = "CDOTAMsg_UnitOrder" {
        order_type: UnitOrder = 2,
        target_index: i32 = 4,
        ability_index: i32 = 5,
        sequence_number: i32 = 8,
        flags: u32 = 9,
        rep units: i32 = 3 packed,
        msg position: Vector = 6,
    }

    VersusSceneActivityInfo<'a> = "VersusScene_PlayActivity.ActivityInfo" {
        activity: &'a str = 1,
        disable_auto_kill: bool = 2,
        force_looping: bool = 3,
    }

    VersusScenePlayActivity<'a> = "VersusScene_PlayActivity" {
        playback_rate: f32 = 2,
        msgs activities: VersusSceneActivityInfo = 1,
    }

    VersusSceneChatWheel<'a> = "VersusScene_ChatWheel" {
        chat_message_id: u32 = 1,
        emoticon_id: u32 = 2,
    }

    VersusScenePlaybackRate<'a> = "VersusScene_PlaybackRate" { rate: f32 = 1 }
}

messages! { DOTA_SHARED_EXTRA in "dota_shared_enums.proto";
    MonsterHunterMaterialQuantity<'a> = "CMsgMonsterHunterMaterialQuantity" {}

    MonsterHunterInvestigation<'a> = "CMsgMonsterHunterInvestigation" {
        hero_id: i32 = 1,
        persona_id: i32 = 2,
        success_state: bool = 5,
        msg match_rewards: MonsterHunterMaterialQuantity = 3,
        msg hunt_rewards: MonsterHunterMaterialQuantity = 4,
    }

    MonsterHunterHuntedBy<'a> = "CMsgMonsterHunterInvestigationGameState.HuntedBy" {
        hero_id: i32 = 1,
        persona_id: i32 = 2,
        success_state: bool = 4,
        msg hunt_rewards: MonsterHunterMaterialQuantity = 3,
    }

    MonsterHunterInvestigationGameStateData<'a> = "CMsgMonsterHunterInvestigationGameState" {
        msg selected_investigation: MonsterHunterInvestigation = 1,
        msgs hunted_by: MonsterHunterHuntedBy = 2,
    }
}

messages! { DOTA_USER_EXTRA in "dota_usermessages.proto";
    AiDebugLine<'a> = "CDOTAUserMsg_AIDebugLine" { message: &'a str = 1 }
    Ping = "CDOTAUserMsg_Ping" { ping: u32 = 2, loss: u32 = 3 }
    SwapVerify = "CDOTAUserMsg_SwapVerify" { player_id: i32 = 1 }

    CombatHeroPositions<'a> = "CDOTAUserMsg_CombatHeroPositions" {
        index: u32 = 1,
        time: i32 = 2,
        health: i32 = 4,
        msg world_pos: Vector2D = 3,
    }

    MiniKillCamAbility<'a> = "CDOTAUserMsg_MiniKillCamInfo.Attacker.Ability" {
        ability_id: i32 = 1,
        damage: i32 = 2,
    }

    MiniKillCamAttacker<'a> = "CDOTAUserMsg_MiniKillCamInfo.Attacker" {
        attacker: u32 = 1,
        total_damage: i32 = 2,
        attacker_name: &'a str = 4,
        msgs abilities: MiniKillCamAbility = 3,
    }

    MiniKillCamInfo<'a> = "CDOTAUserMsg_MiniKillCamInfo" { msgs attackers: MiniKillCamAttacker = 1 }

    PingConfirmation<'a> = "CDOTAUserMsg_PingConfirmation" {
        player_id_of_original_pinger: i32 = 1,
        entity_index: u32 = 2,
        icon_type: u32 = 3,
        msg location: Vector = 4,
    }

    EnemyItemAlert = "CDOTAUserMsg_EnemyItemAlert" {
        player_id: i32 = 1,
        target_player_id: i32 = 2,
        item_ability_id: i32 = 3,
        rune_type: i32 = 4,
        entity_id: i32 = 5,
        item_level: i32 = 6,
        primary_charges: i32 = 7,
        secondary_charges: i32 = 8,
    }

    ModifierAlert<'a> = "CDOTAUserMsg_ModifierAlert" {
        player_id: i32 = 1,
        class_name: &'a str = 2,
        stack_count: u32 = 3,
        is_debuff: bool = 4,
        target_entindex: i32 = 5,
        seconds_remaining: f32 = 6,
    }

    HpManaAlert = "CDOTAUserMsg_HPManaAlert" {
        player_id: i32 = 1,
        target_entindex: i32 = 2,
        show_raw_values: bool = 3,
    }

    NeutralCampAlert = "CDOTAUserMsg_NeutralCampAlert" {
        player_id: i32 = 1,
        spawner_entindex: i32 = 2,
        unit_entindex: i32 = 3,
        stack_count: i32 = 4,
        camp_type: i32 = 5,
        stack_request: bool = 6,
        stack_intention: bool = 7,
    }

    RoshanTimer = "CDOTAUserMsg_RoshanTimer" { player_id: i32 = 1, negative: bool = 2 }
    TormentorTimer = "CDOTAUserMsg_TormentorTimer" { player_id: i32 = 1, negative: bool = 2 }

    EmptyTeleportAlert = "CDOTAUserMsg_EmptyTeleportAlert" {
        source_player_id: i32 = 1,
        target_player_id: i32 = 2,
        cooldown_seconds: i32 = 3,
    }

    QuickBuyAlert = "CDOTAUserMsg_QuickBuyAlert" {
        player_id: i32 = 1,
        item_ability_id: i32 = 2,
        gold_cost: i32 = 3,
        item_cooldown_seconds: i32 = 4,
        show_buyback: bool = 5,
    }

    MinimapDebugPoint<'a> = "CDOTAUserMsg_MinimapDebugPoint" {
        color: u32 = 2,
        size: i32 = 3,
        duration: f32 = 4,
        index: i32 = 5,
        msg location: Vector = 1,
    }

    InvalidCommand<'a> = "CDOTAUserMsg_InvalidCommand" {
        message: &'a str = 1,
        sequence_number: i32 = 2,
    }

    HudError = "CDOTAUserMsg_HudError" { order_id: i32 = 1, sequence_number: i32 = 2 }
    SetNextAutobuyItem<'a> = "CDOTAUserMsg_SetNextAutobuyItem" { name: &'a str = 1 }

    HalloweenDrops<'a> = "CDOTAUserMsg_HalloweenDrops" {
        prize_list: u32 = 3,
        rep item_defs: u32 = 1 packed,
        rep player_ids: i32 = 2 packed,
    }

    CourierLeftFountainAlert = "CDOTAUserMsg_CourierLeftFountainAlert" { owning_player_id: i32 = 1 }

    ItemPurchased = "CDOTAUserMsg_ItemPurchased" {
        item_ability_id: i32 = 1,
        from_combine: bool = 2,
    }

    ItemFound = "CDOTAUserMsg_ItemFound" {
        player: i32 = 1,
        quality: i32 = 2,
        rarity: i32 = 3,
        method: i32 = 4,
        itemdef: u32 = 5,
    }

    TutorialTipInfo<'a> = "CDOTAUserMsg_TutorialTipInfo" { name: &'a str = 1, progress: i32 = 2 }

    TutorialFinish<'a> = "CDOTAUserMsg_TutorialFinish" {
        heading: &'a str = 1,
        emblem: &'a str = 2,
        body: &'a str = 3,
        success: bool = 4,
    }

    TutorialMinimapPosition = "CDOTAUserMsg_TutorialMinimapPosition" {}

    SendGenericToolTip<'a> = "CDOTAUserMsg_SendGenericToolTip" {
        title: &'a str = 1,
        text: &'a str = 2,
        entindex: i32 = 3,
        close: bool = 4,
    }

    WorldLine<'a> = "CDOTAUserMsg_WorldLine" {
        player_id: i32 = 1,
        msg worldline: WorldLineData = 2,
    }

    ReceivedXmasGift<'a> = "CDOTAUserMsg_ReceivedXmasGift" {
        player_id: i32 = 1,
        item_name: &'a str = 2,
        inventory_slot: i32 = 3,
    }

    ShowSurvey<'a> = "CDOTAUserMsg_ShowSurvey" {
        survey_id: i32 = 1,
        match_id: u64 = 2,
        response_style: &'a str = 3,
        teammate_hero_id: i32 = 4,
        teammate_name: &'a str = 5,
        teammate_account_id: u32 = 6,
    }

    UpdateSharedContent = "CDOTAUserMsg_UpdateSharedContent" { slot_type: i32 = 1 }
    TutorialRequestExp = "CDOTAUserMsg_TutorialRequestExp" {}
    TutorialFade = "CDOTAUserMsg_TutorialFade" { tgt_alpha: i32 = 1 }

    TutorialPingMinimap = "CDOTAUserMsg_TutorialPingMinimap" {
        player_id: i32 = 1,
        pos_x: f32 = 2,
        pos_y: f32 = 3,
        pos_z: f32 = 4,
        entity_index: i32 = 5,
    }

    AddQuestLogEntry<'a> = "CDOTAUserMsg_AddQuestLogEntry" {
        npc_name: &'a str = 1,
        npc_dialog: &'a str = 2,
    }

    SendStatPopup<'a> = "CDOTAUserMsg_SendStatPopup" {
        player_id: i32 = 1,
        msg statpopup: StatPopupData = 2,
    }

    DismissAllStatPopups<'a> = "CDOTAUserMsg_DismissAllStatPopups" {
        msg dismissallmsg: DismissAllStatPopupsData = 1,
    }

    SendRoshanSpectatorPhase = "CDOTAUserMsg_SendRoshanSpectatorPhase" {
        phase: RoshanPhase = 1,
        phase_start_time: i32 = 2,
        phase_length: i32 = 3,
    }

    SendFinalGold<'a> = "CDOTAUserMsg_SendFinalGold" {
        rep reliable_gold: u32 = 1 packed,
        rep unreliable_gold: u32 = 2 packed,
    }

    CustomMsg<'a> = "CDOTAUserMsg_CustomMsg" {
        message: &'a str = 1,
        player_id: i32 = 2,
        value: i32 = 3,
    }

    CoachHudPing<'a> = "CDOTAUserMsg_CoachHUDPing" {
        player_id: i32 = 1,
        msg hud_ping: CoachHudPingData = 2,
    }

    ClientLoadGridNav = "CDOTAUserMsg_ClientLoadGridNav" {}

    ShowGenericPopup<'a> = "CDOTAUserMsg_ShowGenericPopup" {
        header: &'a str = 1,
        body: &'a str = 2,
        param1: &'a str = 3,
        param2: &'a str = 4,
        tint_screen: bool = 5,
        show_no_other_dialogs: bool = 6,
    }

    VoteStart<'a> = "CDOTAUserMsg_VoteStart" {
        title: &'a str = 1,
        duration: f32 = 2,
        choice_count: i32 = 3,
        rep choices: &'a str = 4,
    }

    VoteUpdate<'a> = "CDOTAUserMsg_VoteUpdate" { rep choice_counts: i32 = 1 packed }
    VoteEnd = "CDOTAUserMsg_VoteEnd" { selected_choice: i32 = 1 }

    BoosterStatePlayer<'a> = "CDOTAUserMsg_BoosterStatePlayer" {
        player_id: i32 = 1,
        bonus: f32 = 2,
        event_bonus: f32 = 3,
        bonus_item_id: u32 = 4,
        event_bonus_item_id: u32 = 5,
    }

    BoosterState<'a> = "CDOTAUserMsg_BoosterState" { msgs boosted_players: BoosterStatePlayer = 1 }

    StatsHeroLookup<'a> = "CDOTAUserMsg_StatsHeroLookup" {
        player_id: i32 = 1,
        hero_id: i32 = 2,
        hero_name: &'a str = 3,
        persona: &'a str = 4,
    }

    StatsHeroPositionPair<'a> = "CDOTAUserMsg_StatsHeroPositionInfo.PositionPair" {
        position_category: PositionCategory = 1,
        position_count: u32 = 2,
    }

    StatsHeroPositionInfo<'a> = "CDOTAUserMsg_StatsHeroPositionInfo" {
        average_position: f32 = 1,
        msgs position_details: StatsHeroPositionPair = 2,
    }

    StatsHeroMinuteDetails<'a> = "CDOTAUserMsg_StatsHeroMinuteDetails" {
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
        rep mana_spent: u32 = 13 packed,
        rep damage_absorbed: u32 = 14 packed,
        rep damage_done: u32 = 15 packed,
        msg position_info: StatsHeroPositionInfo = 5,
    }

    StatsLocationPerformance<'a> = "CDOTAUserMsg_StatsTeamMinuteDetails.LocationPerformance" {
        location_category: u32 = 1,
        stat_type: u32 = 2,
        value: u32 = 3,
    }

    StatsTeamMinuteDetails<'a> = "CDOTAUserMsg_StatsTeamMinuteDetails" {
        tower_kills: u32 = 2,
        barrack_kills: u32 = 3,
        available_lane_creep_gold: u32 = 4,
        balance_kill_value: u32 = 5,
        balance_tower_value: u32 = 6,
        balance_barracks_value: u32 = 7,
        balance_gold_value: u32 = 8,
        balance_xp_value: u32 = 9,
        msgs player_stats: StatsHeroMinuteDetails = 1,
        msgs lane_performance: StatsLocationPerformance = 10,
    }

    StatsPlayerKillShare<'a> = "CDOTAUserMsg_StatsPlayerKillShare" {
        player_id: i32 = 1,
        kill_share_percent: f32 = 2,
        player_loc_x: f32 = 3,
        player_loc_y: f32 = 4,
        health_percent: f32 = 5,
        mana_percent: f32 = 6,
    }

    StatsKillDetails<'a> = "CDOTAUserMsg_StatsKillDetails" {
        victim_id: i32 = 1,
        damage_to_kill: u32 = 3,
        effective_health: u32 = 4,
        death_time: f32 = 5,
        killer_id: i32 = 6,
        msgs kill_shares: StatsPlayerKillShare = 2,
    }

    StatsFightTeamDetails<'a> = "CDOTAUserMsg_StatsMatchDetails.CDOTAUserMsg_StatsFightTeamDetails" {
        gold_delta: u32 = 3,
        xp_delta: u32 = 4,
        rep participants: i32 = 1 packed,
        rep deaths: i32 = 2 packed,
    }

    StatsFightDetails<'a> = "CDOTAUserMsg_StatsMatchDetails.CDOTAUserMsg_StatsFightDetails" {
        start_time: f32 = 1,
        end_time: f32 = 2,
        msg radiant_fight_details: StatsFightTeamDetails = 3,
        msg dire_fight_details: StatsFightTeamDetails = 4,
    }

    StatsMatchDetails<'a> = "CDOTAUserMsg_StatsMatchDetails" {
        msgs hero_lookup: StatsHeroLookup = 1,
        msgs radiant_stats: StatsTeamMinuteDetails = 2,
        msgs dire_stats: StatsTeamMinuteDetails = 3,
        msgs radiant_kills: StatsKillDetails = 4,
        msgs dire_kills: StatsKillDetails = 5,
        msgs fight_details: StatsFightDetails = 6,
    }

    MiniTaunt = "CDOTAUserMsg_MiniTaunt" { taunting_player_id: i32 = 1 }
    SpeechBubble = "CDOTAUserMsg_SpeechBubble" { destroy_all: bool = 1 }

    CustomHeaderMessage<'a> = "CDOTAUserMsg_CustomHeaderMessage" {
        player_id: i32 = 1,
        duration: f32 = 2,
        message: &'a str = 3,
        value: i32 = 4,
    }

    HeroAbilityStat<'a> = "CMsgHeroAbilityStat" {
        stat_type: HeroStatType = 1,
        int_value: i32 = 2,
        float_value: f32 = 3,
    }

    CombatAnalyzerPlayerStat<'a> = "CMsgCombatAnalyzerPlayerStat" {
        account_id: u32 = 1,
        msgs hero_ability_stats: HeroAbilityStat = 2,
    }

    CombatAnalyzerStats<'a> = "CMsgCombatAnalyzerStats" {
        match_id: u64 = 1,
        msgs player_stats: CombatAnalyzerPlayerStat = 2,
    }

    BeastChat<'a> = "CDOTAUserMsg_BeastChat" {
        team: u32 = 1,
        format: &'a str = 2,
        message: &'a str = 3,
        target: &'a str = 4,
    }

    CustomHudElementCreate<'a> = "CDOTAUserMsg_CustomHudElement_Create" {
        element_id: &'a str = 1,
        layout_filename: &'a str = 2,
        data: &'a [u8] = 3,
    }

    CustomHudElementModify<'a> = "CDOTAUserMsg_CustomHudElement_Modify" {
        element_id: &'a str = 1,
        modify_visible: bool = 2,
        data: &'a [u8] = 3,
    }

    CustomHudElementDestroy<'a> = "CDOTAUserMsg_CustomHudElement_Destroy" {
        element_id: &'a str = 1,
    }

    CompendiumStatePlayer<'a> = "CDOTAUserMsg_CompendiumStatePlayer" {
        player_id: i32 = 1,
        level: u32 = 2,
    }

    CompendiumState<'a> = "CDOTAUserMsg_CompendiumState" {
        msgs compendium_players: CompendiumStatePlayer = 1,
    }

    XpAlert = "CDOTAUserMsg_XPAlert" { player_id: i32 = 1, target_entindex: i32 = 2 }

    TalentTreeAlert = "CDOTAUserMsg_TalentTreeAlert" {
        player_id: i32 = 1,
        target_entindex: i32 = 2,
        ability_id: i32 = 3,
        slot: i32 = 4,
        learned: bool = 5,
    }

    UpdateQuestProgress = "CDOTAUserMsg_UpdateQuestProgress" {}

    QuestStatus = "CDOTAUserMsg_QuestStatus" {
        player_id: i32 = 1,
        quest_id: u32 = 2,
        challenge_id: u32 = 3,
        progress: u32 = 4,
        goal: u32 = 5,
        query: u32 = 6,
        fail_gametime: f32 = 7,
        item_ability_id: i32 = 8,
    }

    SuggestHeroPick = "CDOTAUserMsg_SuggestHeroPick" {
        player_id: i32 = 1,
        hero_id: i32 = 2,
        ban: bool = 3,
        facet_id: u32 = 4,
    }

    SuggestHeroRole<'a> = "CDOTAUserMsg_SuggestHeroRole" {
        player_id: i32 = 1,
        hero_role: &'a str = 2,
    }

    KillcamDamageTaken<'a> = "CDOTAUserMsg_KillcamDamageTaken" {
        player_id: i32 = 1,
        damage_taken: u32 = 2,
        item_type: u32 = 3,
        item_ability_id: i32 = 4,
        hero_name: &'a str = 5,
        damage_color: &'a str = 6,
    }

    RollDiceResult = "CDOTAUserMsg_RollDiceResult" {
        player_id: i32 = 1,
        channel_type: u32 = 2,
        roll_min: u32 = 3,
        roll_max: u32 = 4,
        result: u32 = 5,
    }

    FlipCoinResult = "CDOTAUserMsg_FlipCoinResult" {
        player_id: i32 = 1,
        channel_type: u32 = 2,
        result: bool = 3,
    }

    RequestItemSuggestions = "CDOTAUserMessage_RequestItemSuggestions" { player_id: i32 = 1 }

    ChatWheelCooldown = "CDOTAUserMsg_ChatWheelCooldown" {
        message_id: u32 = 1,
        cooldown_remaining: f32 = 2,
    }

    AbilityDraftRequestAbility = "CDOTAUserMsg_AbilityDraftRequestAbility" {
        player_id: i32 = 1,
        requested_ability_id: i32 = 2,
        ctrl_is_down: bool = 3,
        requested_hero_id: i32 = 4,
        requested_facet_key: u64 = 5,
    }

    GiftPlayer = "CDOTAUserMsg_GiftPlayer" {
        source_player_id: i32 = 1,
        target_player_id: i32 = 2,
        gift_item_def_index: u32 = 3,
    }

    ReplaceQueryUnit = "CDOTAUserMsg_ReplaceQueryUnit" {
        player_id: i32 = 1,
        source_entindex: i32 = 2,
        target_entindex: i32 = 3,
    }

    EsArcanaCombo = "CDOTAUserMsg_ESArcanaCombo" {
        ehandle: u32 = 1,
        combo_count: u32 = 2,
        arcana_level: u32 = 3,
    }

    EsArcanaComboSummary = "CDOTAUserMsg_ESArcanaComboSummary" {
        ehandle: u32 = 1,
        combo_count: u32 = 2,
        damage_amount: u32 = 3,
    }

    OmArcanaCombo = "CDOTAUserMsg_OMArcanaCombo" {
        ehandle: u32 = 1,
        multicast_amount: u32 = 2,
        arcana_level: u32 = 3,
        multicast_chance: u32 = 4,
    }

    ShovelUnearth<'a> = "CDOTAUserMsg_ShovelUnearth" {
        player_id: i32 = 1,
        all_chat: bool = 2,
        locstring: &'a str = 3,
        quantity: u32 = 4,
    }

    AllStarPlayerScore<'a> = "CDOTAUserMsg_AllStarEvent.PlayerScore" {
        player_id: i32 = 1,
        score_sans_kda: u32 = 2,
    }

    AllStarEvent<'a> = "CDOTAUserMsg_AllStarEvent" {
        source_player_id: i32 = 1,
        target_player_id: i32 = 2,
        point_amount: u32 = 3,
        event_id: u32 = 4,
        msgs player_scores: AllStarPlayerScore = 5,
    }

    QueuedOrderRemoved<'a> = "CDOTAUserMsg_QueuedOrderRemoved" {
        rep unit_order_sequence: u32 = 1 packed,
    }

    DebugChallenge = "CDOTAUserMsg_DebugChallenge" {
        challenge_type: u32 = 1,
        challenge_query_id: u32 = 2,
        event_id: u32 = 3,
        instance_id: u32 = 4,
        challenge_var_0: u32 = 5,
        challenge_var_1: u32 = 6,
        challenge_max_rank: u32 = 7,
    }

    MoveCameraToUnit = "CDOTAUserMsg_MoveCameraToUnit" { unit_ehandle: u32 = 1 }

    PauseMinigameDataBit<'a> = "CDOTAUserMsg_PauseMinigameData.DataBit" {
        index: u32 = 1,
        data: i32 = 2,
        data_extra: i64 = 3,
    }

    PauseMinigameData<'a> = "CDOTAUserMsg_PauseMinigameData" {
        msgs data_bits: PauseMinigameDataBit = 1,
    }

    VersusScenePlayerBehaviorMsg<'a> = "CDOTAUserMsg_VersusScene_PlayerBehavior" {
        player_id: i32 = 1,
        behavior: VersusScenePlayerBehavior = 2,
        msg play_activity: VersusScenePlayActivity = 3,
        msg chat_wheel: VersusSceneChatWheel = 4,
        msg playback_rate: VersusScenePlaybackRate = 5,
    }

    QopArcanaSummary = "CDOTAUserMsg_QoP_ArcanaSummary" {
        ehandle: u32 = 1,
        arcana_level: u32 = 2,
        players_hit: u32 = 3,
        players_killed: u32 = 4,
    }

    HotPotatoCreated = "CDOTAUserMsg_HotPotato_Created" {
        player_id_1: i32 = 1,
        player_id_2: i32 = 2,
    }

    HotPotatoExploded = "CDOTAUserMsg_HotPotato_Exploded" { player_id: i32 = 1 }

    WkArcanaProgress = "CDOTAUserMsg_WK_Arcana_Progress" {
        ehandle: u32 = 1,
        arcana_level: u32 = 2,
        hero_id: i32 = 3,
    }

    WrArcanaProgress = "CDOTAUserMsg_WRArcanaProgress" {
        ehandle: u32 = 1,
        target_ehandle: u32 = 2,
        arrows_landed: u32 = 3,
        damage_dealt: u32 = 4,
        target_hp: u32 = 5,
        target_max_hp: u32 = 6,
        arcana_level: u32 = 7,
    }

    WrArcanaSummary = "CDOTAUserMsg_WRArcanaSummary" {
        ehandle: u32 = 1,
        target_ehandle: u32 = 2,
        arrows_landed: u32 = 3,
        damage_dealt: u32 = 4,
        target_hp: u32 = 5,
        target_max_hp: u32 = 6,
        arcana_level: u32 = 7,
        success: bool = 8,
    }

    EmptyItemSlotAlert = "CDOTAUserMsg_EmptyItemSlotAlert" {
        source_player_id: i32 = 1,
        target_player_id: i32 = 2,
        slot_index: i32 = 3,
        cooldown_seconds: i32 = 4,
    }

    AghsStatusAlert = "CDOTAUserMsg_AghsStatusAlert" {
        source_player_id: i32 = 1,
        target_player_id: i32 = 2,
        target_entindex: i32 = 3,
        alert_type: u32 = 4,
        has_scepter: bool = 5,
        has_shard: bool = 6,
    }

    ContextualTip<'a> = "CDOTAUserMsg_ContextualTip" {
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
        rep referenced_abilities: &'a str = 2,
        rep referenced_units: &'a str = 3,
        rep panorama_classes: &'a str = 4,
    }

    RockPaperScissorsStarted = "CDOTAUserMsg_RockPaperScissorsStarted" {
        player_id_source: i32 = 1,
        player_id_target: i32 = 2,
    }

    RockPaperScissorsFinished = "CDOTAUserMsg_RockPaperScissorsFinished" {
        player_id_1: i32 = 1,
        player_id_2: i32 = 2,
        player_1_choice: i32 = 3,
        player_2_choice: i32 = 4,
    }

    DuelOpponentKilled = "CDOTAUserMsg_DuelOpponentKilled" {
        player_id_winner: i32 = 1,
        player_id_loser: i32 = 2,
    }

    DuelAccepted = "CDOTAUserMsg_DuelAccepted" { player_id_1: i32 = 1, player_id_2: i32 = 2 }
    DuelRequested = "CDOTAUserMsg_DuelRequested" { player_id_requestor: i32 = 1 }

    MuertaAssignedTargetKilled = "CDOTAUserMsg_MuertaReleaseEvent_AssignedTargetKilled" {
        player_id_killer: i32 = 1,
        player_id_target: i32 = 2,
        points: i32 = 3,
        points_total: i32 = 4,
        last_hit: bool = 5,
    }

    PlayerDraftSuggestPick = "CDOTAUserMsg_PlayerDraftSuggestPick" {
        player_id: i32 = 1,
        suggestion_player_id: i32 = 2,
    }

    PlayerDraftPick = "CDOTAUserMsg_PlayerDraftPick" {
        player_id_captain: i32 = 1,
        player_id_target: i32 = 2,
        team: i32 = 3,
    }

    FacetPing = "CDOTAUserMsg_FacetPing" {
        player_id: i32 = 1,
        facet_strhash: u32 = 2,
        entity_id: u32 = 3,
        all_chat: bool = 4,
    }

    InnatePing = "CDOTAUserMsg_InnatePing" {
        player_id: i32 = 1,
        entity_id: u32 = 2,
        all_chat: bool = 3,
    }

    NeutralCraftAvailable = "CDOTAUserMsg_NeutralCraftAvailable" {}

    TimerAlert = "CDOTAUserMsg_TimerAlert" {
        player_id: i32 = 1,
        timer_alert_type: TimerAlertType = 2,
    }

    MadstoneAlert = "CDOTAUserMsg_MadstoneAlert" {
        player_id: i32 = 1,
        target_entindex: i32 = 2,
        tier: i32 = 3,
        madstone_alert_type: MadstoneAlertType = 4,
        value: i32 = 5,
    }

    MonsterHunterInvestigationsAvailable<'a> = "CDOTAUserMsg_MonsterHunter_InvestigationsAvailable" {
        msgs investigations: MonsterHunterInvestigation = 1,
    }

    MonsterHunterInvestigationGameState<'a> = "CDOTAUserMsg_MonsterHunter_InvestigationGameState" {
        investigations_locked: bool = 2,
        msg investigation_game_state: MonsterHunterInvestigationGameStateData = 1,
    }

    MonsterHunterHuntAlert = "CDOTAUserMsg_MonsterHunter_HuntAlert" {
        player_id: i32 = 1,
        hero_id: i32 = 2,
        hunt_alert_type: HuntAlertType = 3,
        hunt_status_type: HuntStatusType = 4,
        index: i32 = 5,
    }

    GiveItem = "CDOTAUserMsg_GiveItem" {
        giver_ent_index: u32 = 1,
        receiver_ent_index: u32 = 2,
        item_ent_index: u32 = 3,
        give_status: GiveItemStatus = 4,
        id: u32 = 5,
    }

    TidehunterArcanaProgressRavages = "CDOTAUserMsg_TidehunterArcanaProgress_Ravages" {}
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
