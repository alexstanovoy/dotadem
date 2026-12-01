//! Dota 2 match metadata (`DOTA_UM_MatchMetadata`), match details (`DOTA_UM_MatchDetails`),
//! and economy item (`CSOEconItem`) messages.

pub use crate::kinds::{
    behavior_score_variances::MatchBehaviorScoreVariance, events::EventId, game_modes::GameMode,
    gc_teams::GcTeam, hero_damage_types::HeroDamageType, kill_types::KillType,
    match_outcomes::MatchOutcome, mmr_boost_types::MmrBoostType, mvp_accolades::MvpAccoladeType,
    replay_states::ReplayState,
};

use super::dota_extra::MonsterHunterMaterialQuantity;
use super::{Fixed32, Fixed64, Sint32, StringBytes};

messages! { BASE_GC_MESSAGES in "base_gcmessages.proto";
    EconItemAttribute<'a> = "CSOEconItemAttribute" {
        def_index: u32 = 1,
        value: u32 = 2,
        value_bytes: &'a [u8] = 3,
    }

    EconItemEquipped<'a> = "CSOEconItemEquipped" { new_class: u32 = 1, new_slot: u32 = 2 }

    EconItem<'a> = "CSOEconItem" {
        id: u64 = 1,
        account_id: u32 = 2,
        inventory: u32 = 3,
        def_index: u32 = 4,
        quantity: u32 = 5,
        level: u32 = 6,
        quality: u32 = 7,
        flags: u32 = 8,
        origin: u32 = 9,
        style: u32 = 15,
        original_id: u64 = 16,
        msg interior_item: EconItem = 13,
        msgs attribute: EconItemAttribute = 12,
        msgs equipped_state: EconItemEquipped = 18,
    }
}

messages! { GCSDK_MESSAGES in "gcsdk_gcmessages.proto";
    ExtraMsgBlock<'a> = "CExtraMsgBlock" {
        msg_type: u32 = 1,
        contents: &'a [u8] = 2,
        msg_key: u64 = 3,
        is_compressed: bool = 4,
    }
}

messages! { OVERWORLD_MESSAGES in "dota_gcmessages_common_overworld.proto";
    OverworldTokenCount<'a> = "CMsgOverworldTokenCount" { token_id: u32 = 1, token_count: u32 = 2 }

    OverworldTokenQuantity<'a> = "CMsgOverworldTokenQuantity" {
        msgs token_counts: OverworldTokenCount = 1,
    }
}

messages! { CRAFTWORKS_MESSAGES in "dota_gcmessages_common_craftworks.proto";
    CraftworksComponentQuantity<'a> = "CMsgCraftworksComponents.ComponentQuantitiesEntry" {
        key: u32 = 1,
        value: u32 = 2,
    }

    CraftworksComponents<'a> = "CMsgCraftworksComponents" {
        msgs component_quantities: CraftworksComponentQuantity = 1,
    }

    CraftworksQuestReward<'a> = "CMsgCraftworksQuestReward" {
        quest_id: u32 = 1,
        stat_value: u32 = 3,
        msg reward_components: CraftworksComponents = 2,
    }
}

messages! { MONSTER_HUNTER_MESSAGES in "dota_gcmessages_common_monster_hunter.proto";
    MonsterHunterHuntReward<'a> = "CMsgMonsterHunterMatchRewards.Player.HuntReward" {
        hero_id: i32 = 1,
        success: bool = 3,
        msg materials: MonsterHunterMaterialQuantity = 2,
    }

    MonsterHunterPlayerRewards<'a> = "CMsgMonsterHunterMatchRewards.Player" {
        player_slot: u32 = 1,
        hunter_duel: bool = 6,
        msg possible_match_reward_materials: MonsterHunterMaterialQuantity = 2,
        msg actual_match_reward_materials: MonsterHunterMaterialQuantity = 3,
        msg hunt_reward: MonsterHunterHuntReward = 4,
        msgs denial_rewards: MonsterHunterHuntReward = 5,
    }
}

messages! { MATCH_MANAGEMENT_MESSAGES in "dota_gcmessages_common_match_management.proto";
    MatchMatchmakingStats<'a> = "CMsgMatchMatchmakingStats" {
        average_queue_time: u32 = 1,
        maximum_queue_time: u32 = 2,
        behavior_score_variance: MatchBehaviorScoreVariance = 3,
    }

    MvpAccolade<'a> = "CMvpData.MvpDatum.MvpAccolade" {
        kind as "type": MvpAccoladeType = 1,
        detail_value: f32 = 2,
    }

    MvpDatum<'a> = "CMvpData.MvpDatum" { player_slot: u32 = 1, msgs accolades: MvpAccolade = 2 }
    MvpData<'a> = "CMvpData" { msgs mvps: MvpDatum = 1, msgs event_mvps: MvpDatum = 2 }
}

messages! { DOTA_GC_COMMON_MESSAGES in "dota_gcmessages_common.proto";
    TrackedStat<'a> = "CMsgTrackedStat" { tracked_stat_id: u32 = 1, tracked_stat_value: i32 = 2 }

    MatchHeroSelectEvent<'a> = "CMatchHeroSelectEvent" {
        is_pick: bool = 1,
        team: u32 = 2,
        hero_id: i32 = 3,
    }

    MatchPlayerAbilityUpgrade<'a> = "CMatchPlayerAbilityUpgrade" { ability: i32 = 1, time: u32 = 2 }

    MatchAdditionalUnitInventory<'a> = "CMatchAdditionalUnitInventory" {
        unit_name: &'a str = 1,
        rep items: i32 = 2 packed,
    }

    MatchPlayerPermanentBuff<'a> = "CMatchPlayerPermanentBuff" {
        permanent_buff: u32 = 1,
        stack_count: u32 = 2,
        grant_time: u32 = 3,
    }

    MatchPlayerCustomGameData<'a> = "CMsgDOTAMatch.Player.CustomGameData" {
        dota_team: u32 = 1,
        winner: bool = 2,
    }

    MatchHeroDamage<'a> = "CMsgDOTAMatch.Player.HeroDamageReceived" {
        pre_reduction: u32 = 1,
        post_reduction: u32 = 2,
        damage_type: HeroDamageType = 3,
    }

    MatchDetailsPlayer<'a> = "CMsgDOTAMatch.Player" {
        account_id: u32 = 1,
        player_slot: u32 = 2,
        hero_id: i32 = 3,
        item_0: i32 = 4,
        item_1: i32 = 5,
        item_2: i32 = 6,
        item_3: i32 = 7,
        item_4: i32 = 8,
        item_5: i32 = 9,
        item_6: i32 = 59,
        item_7: i32 = 60,
        item_8: i32 = 61,
        item_9: i32 = 76,
        item_10: i32 = 83,
        item_10_lvl: i32 = 84,
        expected_team_contribution: f32 = 10,
        scaled_metric: f32 = 11,
        previous_rank: u32 = 12,
        rank_change: i32 as Sint32 = 13,
        mmr_type: u32 = 74,
        kills: u32 = 14,
        deaths: u32 = 15,
        assists: u32 = 16,
        leaver_status: u32 = 17,
        gold: u32 = 18,
        last_hits: u32 = 19,
        denies: u32 = 20,
        gold_per_min: u32 = 21,
        xp_per_min: u32 = 22,
        gold_spent: u32 = 23,
        hero_damage: u32 = 24,
        tower_damage: u32 = 25,
        hero_healing: u32 = 26,
        disable_duration: u32 = 85,
        level: u32 = 27,
        time_last_seen: u32 = 28,
        player_name: &'a [u8] as StringBytes<'a> = 29,
        support_ability_value: u32 = 30,
        feeding_detected: bool = 32,
        search_rank: u32 = 34,
        search_rank_uncertainty: u32 = 35,
        rank_uncertainty_change: i32 = 36,
        hero_play_count: u32 = 37,
        party_id: u64 as Fixed64 = 38,
        scaled_hero_damage: u32 = 54,
        scaled_tower_damage: u32 = 55,
        scaled_hero_healing: u32 = 56,
        scaled_kills: f32 = 39,
        scaled_deaths: f32 = 40,
        scaled_assists: f32 = 41,
        claimed_farm_gold: u32 = 42,
        support_gold: u32 = 43,
        claimed_denies: u32 = 44,
        claimed_misses: u32 = 45,
        misses: u32 = 46,
        pro_name: &'a [u8] as StringBytes<'a> = 72,
        real_name: &'a [u8] as StringBytes<'a> = 73,
        active_plus_subscription: bool = 51,
        net_worth: u32 = 52,
        bot_difficulty: u32 = 58,
        hero_pick_order: u32 = 63,
        hero_was_randomed: bool = 64,
        hero_was_dota_plus_suggestion: bool = 69,
        seconds_dead: u32 = 70,
        gold_lost_to_death: u32 = 71,
        lane_selection_flags: u32 = 75,
        bounty_runes: u32 = 77,
        outposts_captured: u32 = 78,
        team_number: GcTeam = 80,
        team_slot: u32 = 81,
        selected_facet: u32 = 82,
        msg custom_game_data: MatchPlayerCustomGameData = 50,
        msgs ability_upgrades: MatchPlayerAbilityUpgrade = 47,
        msgs additional_units_inventory: MatchAdditionalUnitInventory = 48,
        msgs permanent_buffs: MatchPlayerPermanentBuff = 57,
        msgs hero_damage_received: MatchHeroDamage = 67,
        msgs hero_damage_dealt: MatchHeroDamage = 79,
    }

    MatchBroadcasterInfo<'a> = "CMsgDOTAMatch.BroadcasterInfo" {
        account_id: u32 = 1,
        name: &'a [u8] as StringBytes<'a> = 2,
    }

    MatchBroadcasterChannel<'a> = "CMsgDOTAMatch.BroadcasterChannel" {
        country_code: &'a str = 1,
        description: &'a str = 2,
        language_code: &'a str = 4,
        msgs broadcaster_infos: MatchBroadcasterInfo = 3,
    }

    MatchCoach<'a> = "CMsgDOTAMatch.Coach" {
        account_id: u32 = 1,
        coach_name: &'a [u8] as StringBytes<'a> = 2,
        coach_rating: u32 = 3,
        coach_team: u32 = 4,
        coach_party_id: u64 = 5,
        is_private_coach: bool = 6,
    }

    MatchCustomGameData<'a> = "CMsgDOTAMatch.CustomGameData" {
        custom_game_id: u64 = 1,
        map_name: &'a str = 2,
    }

    MatchDetails<'a> = "CMsgDOTAMatch" {
        duration: u32 = 3,
        starttime: u32 as Fixed32 = 4,
        match_id: u64 = 6,
        cluster: u32 = 10,
        first_blood_time: u32 = 12,
        replay_salt: u32 as Fixed32 = 13,
        server_ip: u32 as Fixed32 = 14,
        server_port: u32 = 15,
        lobby_type: u32 = 16,
        human_players: u32 = 17,
        average_skill: u32 = 18,
        game_balance: f32 = 19,
        radiant_team_id: u32 = 20,
        dire_team_id: u32 = 21,
        leagueid: u32 = 22,
        radiant_team_name: &'a [u8] as StringBytes<'a> = 23,
        dire_team_name: &'a [u8] as StringBytes<'a> = 24,
        radiant_team_logo: u64 = 25,
        dire_team_logo: u64 = 26,
        radiant_team_logo_url: &'a str = 54,
        dire_team_logo_url: &'a str = 55,
        radiant_team_complete: u32 = 27,
        dire_team_complete: u32 = 28,
        game_mode: GameMode = 31,
        match_seq_num: u64 = 33,
        replay_state: ReplayState = 34,
        radiant_guild_id: u32 = 35,
        dire_guild_id: u32 = 36,
        radiant_team_tag: &'a [u8] as StringBytes<'a> = 37,
        dire_team_tag: &'a [u8] as StringBytes<'a> = 38,
        series_id: u32 = 39,
        series_type: u32 = 40,
        engine: u32 = 44,
        match_flags: u32 = 46,
        private_metadata_key: u32 as Fixed32 = 47,
        radiant_team_score: u32 = 48,
        dire_team_score: u32 = 49,
        match_outcome: MatchOutcome = 50,
        tournament_id: u32 = 51,
        tournament_round: u32 = 52,
        pre_game_duration: u32 = 53,
        rep tower_status: u32 = 8 packed,
        rep barracks_status: u32 = 9 packed,
        msg custom_game_data: MatchCustomGameData = 45,
        msgs players: MatchDetailsPlayer = 5,
        msgs picks_bans: MatchHeroSelectEvent = 32,
        msgs broadcaster_channels: MatchBroadcasterChannel = 43,
        msgs coaches: MatchCoach = 57,
    }
}

messages! { MATCH_METADATA_MESSAGES in "dota_match_metadata.proto";
    MatchMetadataEconItem<'a> = "CDOTAMatchMetadata.EconItem" {
        def_index: u32 = 1,
        quality: u32 = 2,
        style: u32 = 4,
        msgs attribute: EconItemAttribute = 3,
        msgs equipped_state: EconItemEquipped = 5,
    }

    MatchTip<'a> = "CDOTAMatchMetadata.Tip" {
        source_player_slot: u32 = 1,
        target_player_slot: u32 = 2,
        tip_amount: u32 = 3,
        event_id: EventId = 4,
    }

    GuildChallengeIndividualProgress<'a> = "CDOTAMatchMetadata.GuildChallengeProgress.IndividualProgress" {
        progress: u32 = 2,
        player_slot: u32 = 3,
    }

    MatchGuildChallengeProgress<'a> = "CDOTAMatchMetadata.GuildChallengeProgress" {
        guild_id: u32 = 1,
        event_id: EventId = 2,
        challenge_instance_id: u32 = 3,
        challenge_parameter: u32 = 4,
        challenge_timestamp: u32 = 5,
        challenge_progress_at_start: u32 = 6,
        challenge_progress_accumulated: u32 = 7,
        msgs individual_progress: GuildChallengeIndividualProgress = 8,
    }

    MatchPlayerKill<'a> = "CDOTAMatchMetadata.Team.PlayerKill" {
        victim_slot: u32 = 1,
        count: u32 = 2,
    }

    MatchItemPurchase<'a> = "CDOTAMatchMetadata.Team.ItemPurchase" {
        item_id: i32 = 1,
        purchase_time: i32 = 2,
    }

    MatchInventorySnapshot<'a> = "CDOTAMatchMetadata.Team.InventorySnapshot" {
        game_time: i32 = 2,
        kills: u32 = 3,
        deaths: u32 = 4,
        assists: u32 = 5,
        level: u32 = 6,
        neutral_item_id: i32 = 8,
        neutral_enhancement_id: i32 = 9,
        last_hits: u32 = 10,
        denies: u32 = 11,
        flags: u32 = 12,
        rep item_id: i32 = 1 packed,
        rep backpack_item_id: i32 = 7 packed,
    }

    MatchAutoStyleCriteria<'a> = "CDOTAMatchMetadata.Team.AutoStyleCriteria" {
        name_token: u32 = 1,
        value: f32 = 2,
    }

    MatchStrangeGemProgress<'a> = "CDOTAMatchMetadata.Team.StrangeGemProgress" {
        kill_eater_type: u32 = 1,
        gem_item_def_index: u32 = 2,
        required_hero_id: i32 = 3,
        starting_value: u32 = 4,
        ending_value: u32 = 5,
        owner_item_def_index: u32 = 6,
        owner_item_id: u64 = 7,
    }

    MatchVictoryPrediction<'a> = "CDOTAMatchMetadata.Team.VictoryPrediction" {
        item_id: u64 = 1,
        item_def_index: u32 = 2,
        starting_value: u32 = 3,
        is_victory: bool = 4,
    }

    MatchSubChallenge<'a> = "CDOTAMatchMetadata.Team.SubChallenge" {
        slot_id: u32 = 1,
        start_value: u32 = 2,
        end_value: u32 = 3,
        completed: bool = 4,
    }

    MatchCavernChallengeResult<'a> = "CDOTAMatchMetadata.Team.CavernChallengeResult" {
        completed_path_id: u32 = 1,
        claimed_room_id: u32 = 2,
    }

    MatchActionGrant<'a> = "CDOTAMatchMetadata.Team.ActionGrant" {
        action_id: u32 = 1,
        quantity: u32 = 2,
        audit: u32 = 3,
        audit_data: u64 = 5,
    }

    MatchCandyGrant<'a> = "CDOTAMatchMetadata.Team.CandyGrant" { points: u32 = 1, reason: u32 = 2 }

    MatchPeriodicResourceData<'a> = "CDOTAMatchMetadata.Team.PeriodicResourceData" {
        periodic_resource_id: u32 = 1,
        remaining: u32 = 2,
        max: u32 = 3,
    }

    MatchEventData<'a> = "CDOTAMatchMetadata.Team.EventData" {
        event_id: u32 = 1,
        event_points: u32 = 2,
        challenge_instance_id: u32 = 3,
        challenge_quest_id: u32 = 4,
        challenge_quest_challenge_id: u32 = 5,
        challenge_completed: bool = 6,
        challenge_rank_completed: u32 = 7,
        challenge_rank_previously_completed: u32 = 8,
        event_owned: bool = 9,
        wager_winnings: u32 = 11,
        cavern_challenge_active: bool = 12,
        cavern_challenge_winnings: u32 = 13,
        amount_wagered: u32 = 14,
        periodic_point_adjustments: u32 = 16,
        cavern_challenge_plus_shard_winnings: u32 = 18,
        cavern_crawl_map_variant: u32 = 20,
        team_wager_bonus_pct: u32 = 21,
        wager_streak_pct: u32 = 22,
        active_season_id: u32 = 24,
        cavern_crawl_half_credit: bool = 25,
        msgs sub_challenges_with_progress: MatchSubChallenge = 10,
        msgs cavern_challenge_map_results: MatchCavernChallengeResult = 17,
        msgs actions_granted: MatchActionGrant = 19,
        msgs candy_points_granted: MatchCandyGrant = 23,
        msgs periodic_resources: MatchPeriodicResourceData = 26,
        msgs extra_event_messages: ExtraMsgBlock = 27,
    }

    MatchFeaturedGamemodeProgress<'a> = "CDOTAMatchMetadata.Team.FeaturedGamemodeProgress" {
        start_value: u32 = 1,
        end_value: u32 = 2,
        max_value: u32 = 3,
    }

    MatchKillInfo<'a> = "CDOTAMatchMetadata.Team.KillInfo" {
        kill_type: KillType = 1,
        victim_player_slot: u32 = 2,
        time: i32 = 4,
        bounty: i32 = 5,
        rep killer_player_slot: u32 = 3 packed,
    }

    MatchContractProgress<'a> = "CDOTAMatchMetadata.Team.Player.ContractProgress" {
        guild_id: u32 = 1,
        event_id: u32 = 2,
        challenge_instance_id: u32 = 3,
        challenge_parameter: u32 = 4,
        contract_stars: u32 = 5,
        contract_slot: u32 = 6,
        completed: bool = 7,
    }

    MatchOverworldRewards<'a> = "CDOTAMatchMetadata.Team.Player.OverworldRewards" {
        overworld_id: u32 = 1,
        msg tokens: OverworldTokenQuantity = 2,
    }

    MatchNeutralItem<'a> = "CDOTAMatchMetadata.Team.Player.NeutralItem" {
        trinket_id: i32 = 1,
        enchantment_id: i32 = 2,
        tier: i32 = 3,
    }

    MatchMetadataPlayer<'a> = "CDOTAMatchMetadata.Team.Player" {
        player_slot: u32 = 3,
        avg_kills_x16: u32 = 7,
        avg_deaths_x16: u32 = 8,
        avg_assists_x16: u32 = 9,
        avg_gpm_x16: u32 = 10,
        avg_xpm_x16: u32 = 11,
        best_kills_x16: u32 = 12,
        best_assists_x16: u32 = 13,
        best_gpm_x16: u32 = 14,
        best_xpm_x16: u32 = 15,
        win_streak: u32 = 16,
        best_win_streak: u32 = 17,
        fight_score: f32 = 18,
        farm_score: f32 = 19,
        support_score: f32 = 20,
        push_score: f32 = 21,
        avg_stats_calibrated: bool = 25,
        hero_xp: u32 = 31,
        camps_stacked: u32 = 32,
        lane_selection_flags: u32 = 34,
        rampages: u32 = 35,
        triple_kills: u32 = 36,
        aegis_snatched: u32 = 37,
        rapiers_purchased: u32 = 38,
        couriers_killed: u32 = 39,
        net_worth_rank: u32 = 40,
        support_gold_spent: u32 = 41,
        observer_wards_placed: u32 = 42,
        sentry_wards_placed: u32 = 43,
        wards_dewarded: u32 = 44,
        stun_duration: f32 = 45,
        rank_mmr_boost_type: MmrBoostType = 46,
        team_number: GcTeam = 51,
        team_slot: u32 = 52,
        featured_hero_sticker_index: u32 = 54,
        featured_hero_sticker_quality: u32 = 55,
        game_player_id: i32 = 57,
        ad_facet_hero_id: i32 = 61,
        wisdom_shrines_taken: u32 = 63,
        rep ability_upgrades: i32 = 2 packed,
        rep level_up_times: u32 = 22 packed,
        rep graph_net_worth: f32 = 23 packed_floats,
        rep guild_ids: u32 = 49 packed,
        rep graph_hero_damage: f32 = 50 packed_floats,
        msg featured_gamemode_progress: MatchFeaturedGamemodeProgress = 53,
        msg overworld_rewards: MatchOverworldRewards = 59,
        msg monster_hunter_rewards: MonsterHunterPlayerRewards = 62,
        msgs kills: MatchPlayerKill = 5,
        msgs items: MatchItemPurchase = 6,
        msgs inventory_snapshot: MatchInventorySnapshot = 24,
        msgs auto_style_criteria: MatchAutoStyleCriteria = 26,
        msgs event_data: MatchEventData = 29,
        msgs strange_gem_progress: MatchStrangeGemProgress = 30,
        msgs victory_prediction: MatchVictoryPrediction = 33,
        msgs contract_progress: MatchContractProgress = 48,
        msgs equipped_econ_items: MatchMetadataEconItem = 56,
        msgs player_tracked_stats: TrackedStat = 58,
        msgs craftworks_quest_rewards: CraftworksQuestReward = 60,
        msgs neutral_items: MatchNeutralItem = 64,
    }

    MatchMetadataTeam<'a> = "CDOTAMatchMetadata.Team" {
        dota_team: u32 = 1,
        cm_first_pick: bool = 6,
        cm_captain_player_id: i32 = 7,
        cm_penalty: u32 = 10,
        rep graph_experience: f32 = 3 packed_floats,
        rep graph_gold_earned: f32 = 4 packed_floats,
        rep graph_net_worth: f32 = 5 packed_floats,
        msgs players: MatchMetadataPlayer = 2,
        msgs team_tracked_stats: TrackedStat = 11,
        msgs kills: MatchKillInfo = 12,
    }

    MatchMetadata<'a> = "CDOTAMatchMetadata" {
        lobby_id: u64 as Fixed64 = 3,
        report_until_time: u64 as Fixed64 = 4,
        event_game_custom_table: &'a [u8] = 5,
        primary_event_id: u32 = 6,
        custom_post_game_table: &'a [u8] = 11,
        primary_event_id_for_display: u32 = 14,
        msg matchmaking_stats: MatchMatchmakingStats = 8,
        msg mvp_data: MvpData = 9,
        msgs teams: MatchMetadataTeam = 1,
        msgs guild_challenge_progress: MatchGuildChallengeProgress = 10,
        msgs match_tips: MatchTip = 12,
        msgs match_tracked_stats: TrackedStat = 13,
    }

    MatchMetadataFile<'a> = "CDOTAMatchMetadataFile" {
        version: i32 = 1,
        match_id: u64 = 2,
        private_metadata: &'a [u8] = 5,
        msg metadata: MatchMetadata = 3,
    }
}
