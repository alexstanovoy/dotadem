# Protobuf definitions

The `.proto` files in this directory are Valve's Dota 2 protocol definitions, copied unchanged from
the community repository [SteamTracking/Protobufs](https://github.com/SteamTracking/Protobufs)
(directory `dota2/`, marked Unlicense there).

- Repository: https://github.com/SteamTracking/Protobufs
- Commit: `cf1ec3b2c3290d4b481a594730fb7051406e0398`
- Commit date: 2026-11-18
- `dota_modifiers.proto` is from [`cbcae24c23db92d6589236b363fc59928a5925f0`](https://github.com/SteamTracking/Protobufs/blob/cbcae24c23db92d6589236b363fc59928a5925f0/dota2/dota_modifiers.proto)
  (2026-11-18), which adds `optional float effectiveness = 45`. The field was also observed
  as fixed32 in 7.42a recordings from Dota builds 6996 and 6997.
- The Game Coordinator and post-match definition files (`base_gcmessages.proto`,
  `dota_gcmessages_common.proto`, `dota_gcmessages_common_craftworks.proto`,
  `dota_gcmessages_common_match_management.proto`, `dota_gcmessages_common_monster_hunter.proto`,
  `dota_gcmessages_common_overworld.proto`, `dota_match_metadata.proto`, `events.proto`,
  `gcsdk_gcmessages.proto`) are extracted from Dota 2 build 6997 (patch 7.42a) protobuf
  descriptors, which include build-6997 fields such as `wisdom_shrines_taken`, `neutral_items`,
  and `disable_duration`.

Files (only the ones the crate reads field numbers and enum values from):

| File | What the crate reads from it |
|---|---|
| `demo.proto` | `EDemoCommands` and the messages of the demo frames |
| `netmessages.proto` | `SVC_Messages`, the `CSVCMsg_*` messages and the flattened serializer messages (`ProtoFlattenedSerializer_t`, `ProtoFlattenedSerializerField_t`) |
| `networkbasetypes.proto` | `NET_Messages`, `CNETMsg_*`, `CMsgPlayerInfo`, and vector/angle/transform messages |
| `gameevents.proto` | `EBaseGameEvents` and the game-event messages |
| `usermessages.proto` | `EBaseUserMessages`, `EBaseEntityMessages`, base/entity user messages, and particle manager messages and kinds |
| `dota_usermessages.proto` | `EDotaUserMessages`, chat and overhead alert kinds, and Dota 2 user messages |
| `dota_commonmessages.proto` | `dotaunitorder_t`, ping/popup/versus-scene submessages |
| `dota_modifiers.proto` | `CDOTAModifierBuffTableEntry` and `DOTA_MODIFIER_ENTRY_TYPE` |
| `dota_shared_enums.proto` | `DOTA_COMBATLOG_TYPES`, `DOTA_GameMode`, `DOTA_GC_TEAM`, `EMatchOutcome`, and `CMsgDOTACombatLogEntry` |
| `te.proto` | `ETEProtobufIds` and all `CMsgTE*` temporary entity messages |
| `base_gcmessages.proto` | `CSOEconItem`, `CSOEconItemAttribute`, `CSOEconItemEquipped` (`EconItems` string table) |
| `dota_gcmessages_common.proto` | `CMsgDOTAMatch` (`DOTA_UM_MatchDetails`) and its nested player/draft/ability/buff/damage types |
| `dota_gcmessages_common_craftworks.proto` | `CMsgCraftworksQuestReward` and `CMsgCraftworksComponents` |
| `dota_gcmessages_common_match_management.proto` | `CMsgMatchMatchmakingStats`, `CMvpData`, and `EMatchBehaviorScoreVariance` |
| `dota_gcmessages_common_monster_hunter.proto` | `CMsgMonsterHunterMatchRewards.Player` |
| `dota_gcmessages_common_overworld.proto` | `CMsgOverworldTokenQuantity` and `CMsgOverworldTokenCount` |
| `dota_match_metadata.proto` | `CDOTAMatchMetadataFile` (`DOTA_UM_MatchMetadata`) and all nested team/player/timeline/neutral-item types |
| `events.proto` | `EEvent` |
| `gcsdk_gcmessages.proto` | `CExtraMsgBlock` |

The crate does not compile these files: its decoders are written by hand, and a test
(`tests/definitions.rs`) parses this text to check every field number, field type and enum value
the code uses. To update the definitions, copy the files from a newer commit, change this note and
run the tests; a renumbered field or value fails them by name.
