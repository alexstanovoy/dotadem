# Protobuf definitions

The `.proto` files in this directory are Valve's Dota 2 protocol definitions, copied unchanged from
the community repository [SteamTracking/Protobufs](https://github.com/SteamTracking/Protobufs)
(directory `dota2/`, marked Unlicense there).

- Repository: https://github.com/SteamTracking/Protobufs
- Commit: `cf1ec3b2c3290d4b481a594730fb7051406e0398`
- Commit date: 2026-11-18

Files (only the ones the crate reads field numbers and enum values from):

| File | What the crate reads from it |
|---|---|
| `demo.proto` | `EDemoCommands` and the messages of the demo frames |
| `netmessages.proto` | `SVC_Messages`, the `CSVCMsg_*` messages and the flattened serializer messages (`ProtoFlattenedSerializer_t`, `ProtoFlattenedSerializerField_t`) |
| `networkbasetypes.proto` | `NET_Messages` and `CNETMsg_Tick` |
| `gameevents.proto` | `EBaseGameEvents` and the game-event messages |
| `usermessages.proto` | `EBaseUserMessages`, `EBaseEntityMessages` |
| `dota_usermessages.proto` | `EDotaUserMessages` and `CDOTAUserMsg_CombatLogBulkData` |
| `dota_shared_enums.proto` | `DOTA_COMBATLOG_TYPES` and `CMsgDOTACombatLogEntry` |

The crate does not compile these files: its decoders are written by hand, and a test
(`tests/definitions.rs`) parses this text to check every field number, field type and enum value
the code uses. To update the definitions, copy the files from a newer commit, change this note and
run the tests; a renumbered field or value fails them by name.
