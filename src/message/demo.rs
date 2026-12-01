//! The messages of demo frames.

use std::iter::FusedIterator;

use crate::error::{Error, Fault, Result};
use crate::message::{Fixed64, MessageError, Repeated, Sint32};
use crate::{Limits, NetMessage, PacketMessages};

messages! { DEMO in "demo.proto";
    /// `DEM_FileHeader`: the first frame, which says what recorded the file.
    FileHeader<'a> = "CDemoFileHeader" {
        optional {
            demo_file_stamp: &'a str = 1,
            patch_version: i32 = 2,
            server_name: &'a str = 3,
            client_name: &'a str = 4,
            map_name: &'a str = 5,
            game_directory: &'a str = 6,
            fullpackets_version: i32 = 7,
            allow_clientside_entities: bool = 8,
            allow_clientside_particles: bool = 9,
            addons: &'a str = 10,
            demo_version_name: &'a str = 11,
            demo_version_guid: &'a str = 12,
            build_num: i32 = 13,
            game: &'a str = 14,
            server_start_tick: i32 = 15,
        }
    }

    /// A player listed in the Dota 2 match summary.
    DotaPlayerInfo<'a> = "CGameInfo.CDotaGameInfo.CPlayerInfo" {
        optional {
            hero_name: &'a str = 1,
            player_name: &'a str = 2,
            is_fake_client: bool = 3,
            steamid: u64 = 4,
            game_team: i32 = 5,
        }
    }

    /// A hero pick or ban in the Dota 2 match summary.
    HeroSelectEvent<'a> = "CGameInfo.CDotaGameInfo.CHeroSelectEvent" {
        optional {
            is_pick: bool = 1,
            team: u32 = 2,
            hero_id: i32 = 3,
        }
    }

    /// The summary of a Dota 2 match.
    DotaGameInfo<'a> = "CGameInfo.CDotaGameInfo" {
        optional {
            match_id: u64 = 1,
            game_mode: i32 = 2,
            game_winner: i32 = 3,
            leagueid: u32 = 5,
            radiant_team_id: u32 = 7,
            dire_team_id: u32 = 8,
            radiant_team_tag: &'a str = 9,
            dire_team_tag: &'a str = 10,
            end_time: u32 = 11,
        }
        messages {
            player_info: DotaPlayerInfo = 4,
            picks_bans: HeroSelectEvent = 6,
        }
    }

    /// Counter-Strike game info inside `CGameInfo`.
    CsGameInfo<'a> = "CGameInfo.CCSGameInfo" {
        repeated { round_start_ticks: i32 = 1 }
    }

    /// The game a recording is of.
    GameInfo<'a> = "CGameInfo" {
        message {
            dota: DotaGameInfo = 4,
            cs: CsGameInfo = 5,
        }
    }

    /// `DEM_FileInfo`: the last frame of a finished recording, with its length and the match.
    FileInfo<'a> = "CDemoFileInfo" {
        optional {
            playback_time: f32 = 1,
            playback_ticks: i32 = 2,
            playback_frames: i32 = 3,
        }
        message { game_info: GameInfo = 4 }
    }

    /// `DEM_Packet` and `DEM_SignonPacket`: net messages in a bit stream, see
    /// [`packet_messages`](crate::packet_messages).
    Packet<'a> = "CDemoPacket" {
        with_limits: limits;
        optional { data: &'a [u8] = 3 }
    }

    /// `DEM_SyncTick`: the point where the recording's ticks start to count.
    SyncTick<'a> = "CDemoSyncTick" {}

    /// `DEM_SendTables`: the entity serializers.
    SendTables<'a> = "CDemoSendTables" {
        optional { data: &'a [u8] = 1 }
    }

    /// A class of entities by its id.
    ClassEntry<'a> = "CDemoClassInfo.class_t" {
        optional {
            class_id: i32 = 1,
            network_name: &'a str = 2,
            table_name: &'a str = 3,
        }
    }

    /// `DEM_ClassInfo`: the entity classes.
    ClassInfo<'a> = "CDemoClassInfo" {
        messages { classes: ClassEntry = 1 }
    }

    /// A row of a string table snapshot.
    SnapshotItem<'a> = "CDemoStringTables.items_t" {
        optional {
            str: &'a str = 1,
            data: &'a [u8] = 2,
        }
    }

    /// A string table of a snapshot.
    SnapshotTable<'a> = "CDemoStringTables.table_t" {
        optional {
            table_name: &'a str = 1,
            table_flags: i32 = 4,
        }
        messages {
            items: SnapshotItem = 2,
            items_clientside: SnapshotItem = 3,
        }
    }

    /// `DEM_StringTables`: a snapshot of all string tables.
    StringTablesSnapshot<'a> = "CDemoStringTables" {
        messages { tables: SnapshotTable = 1 }
    }

    /// `DEM_FullPacket`: a snapshot of the string tables and a packet that brings all entities
    /// up to date.
    FullPacket<'a> = "CDemoFullPacket" {
        with_limits: limits;
        message {
            string_table: StringTablesSnapshot = 1,
            packet: Packet = 2 propagate,
        }
    }

    /// `DEM_Stop`: end-of-playback marker.
    Stop<'a> = "CDemoStop" {}

    /// `DEM_SpawnGroups`: the net messages that load the spawn groups, one bit stream per entry.
    SpawnGroups<'a> = "CDemoSpawnGroups" {
        with_limits: limits;
        repeated { msgs: &'a [u8] = 3 }
    }

    /// Initial spawn group metadata inside `DEM_Recovery`.
    InitialSpawnGroupEntry<'a> = "CDemoRecovery.DemoInitialSpawnGroupEntry" {
        optional {
            spawngrouphandle: u32 = 1,
            was_created: bool = 2,
        }
    }

    /// `DEM_Recovery`: spawn-group recovery metadata emitted during recording.
    Recovery<'a> = "CDemoRecovery" {
        with_limits: limits;
        optional { spawn_group_message: &'a [u8] = 2 }
        message { initial_spawn_group: InitialSpawnGroupEntry = 1 }
    }

    /// `DEM_ConsoleCmd`: a console command recorded in the demo.
    ConsoleCmd<'a> = "CDemoConsoleCmd" {
        optional { cmdstring: &'a str = 1 }
    }

    /// `DEM_CustomData`: custom callback data recorded in the demo.
    CustomData<'a> = "CDemoCustomData" {
        optional {
            callback_index: i32 = 1,
            data: &'a [u8] = 2,
        }
    }

    /// `DEM_CustomDataCallbacks`: names of custom data callbacks.
    CustomDataCallbacks<'a> = "CDemoCustomDataCallbacks" {
        repeated { save_id: &'a str = 1 }
    }

    /// `DEM_UserCmd`: a recorded user input command.
    UserCmd<'a> = "CDemoUserCmd" {
        optional {
            cmd_number: i32 = 1,
            data: &'a [u8] = 2,
        }
    }

    /// `DEM_SaveGame`: an embedded save game snapshot.
    SaveGame<'a> = "CDemoSaveGame" {
        optional {
            data: &'a [u8] = 1,
            steam_id: u64 as Fixed64 = 2,
            signature: u64 as Fixed64 = 3,
            version: i32 = 4,
        }
    }

    /// `DEM_AnimationHeader`: animation stream header for an entity.
    AnimationHeader<'a> = "CDemoAnimationHeader" {
        optional {
            entity_id: i32 as Sint32 = 1,
            tick: i32 = 2,
            data: &'a [u8] = 3,
        }
    }

    /// `DEM_AnimationData`: animation stream chunk for an entity.
    AnimationData<'a> = "CDemoAnimationData" {
        optional {
            entity_id: i32 as Sint32 = 1,
            start_tick: i32 = 2,
            end_tick: i32 = 3,
            data: &'a [u8] = 4,
            data_checksum: i64 = 5,
        }
    }
}

impl FileHeader<'_> {
    /// The decimal build from a single `dota_vNNNN` component of the game directory.
    /// Both slash styles are accepted. Missing, malformed, or multiple markers give `None`.
    #[must_use]
    pub fn dota_build_version(&self) -> Option<u32> {
        let mut build = None;
        for component in self.game_directory?.split(['/', '\\']) {
            let Some(digits) = component.strip_prefix("dota_v") else {
                continue;
            };
            if build.is_some()
                || digits.is_empty()
                || !digits.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            build = Some(digits.parse().ok()?);
        }
        build
    }
}

impl<'a> Packet<'a> {
    /// The net messages in the packet's data, under this packet's active [`Limits`]
    /// (inherited from [`Frame::decode`](crate::Frame::decode), or [`Limits::DEFAULT`] when
    /// decoded directly).
    #[must_use]
    pub fn messages(&self) -> PacketMessages<'a> {
        self.messages_with_limits(self.limits)
    }

    /// The net messages in the packet's data, under `limits`.
    #[must_use]
    pub fn messages_with_limits(&self, limits: Limits) -> PacketMessages<'a> {
        PacketMessages::of_bit_stream(self.data.unwrap_or_default(), limits)
    }

    /// The [`Limits`] profile attached to this packet.
    #[must_use]
    pub fn limits(&self) -> Limits {
        self.limits
    }
}

impl<'a> SendTables<'a> {
    /// The bytes of the `CSVCMsg_FlattenedSerializer` the message holds: its data is that
    /// message behind a varint length. Bytes after it are ignored.
    ///
    /// # Errors
    ///
    /// When the message has no data, the length is malformed or longer than the data.
    pub fn serializer(&self) -> Result<&'a [u8], MessageError> {
        let name = <Self as crate::message::Decode>::NAME;
        let data = self.data.unwrap_or_default();
        let mut cursor = crate::bytes::Cursor::new(data);
        let at = |fault: Fault| MessageError::new(name, 0, fault);
        let len = cursor.varint32("serializer length").map_err(at)?;
        let len = usize::try_from(len).unwrap_or(usize::MAX);
        cursor
            .take("serializer", len)
            .map_err(|fault| MessageError::new(name, cursor.pos(), fault))
    }
}

/// Flattened iterator over the net messages embedded in [`SpawnGroups::msgs`]. Ends after the
/// first error.
#[derive(Clone, Debug)]
pub struct SpawnGroupMessages<'a> {
    chunks: Repeated<'a, &'a [u8]>,
    current: Option<PacketMessages<'a>>,
    limits: Limits,
    failed: bool,
}

impl<'a> Iterator for SpawnGroupMessages<'a> {
    type Item = Result<NetMessage<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        loop {
            if let Some(current) = &mut self.current {
                if let Some(item) = current.next() {
                    if item.is_err() {
                        self.failed = true;
                    }
                    return Some(item);
                }
                self.current = None;
            }
            match self.chunks.next()? {
                Ok(chunk) => {
                    self.current = Some(PacketMessages::of_bit_stream(chunk, self.limits));
                }
                Err(err) => {
                    self.failed = true;
                    return Some(Err(Error::Packet {
                        offset: err.offset,
                        fault: err.fault,
                    }));
                }
            }
        }
    }
}

impl FusedIterator for SpawnGroupMessages<'_> {}

impl<'a> SpawnGroups<'a> {
    /// Iterates the embedded spawn-group net messages (`net_SpawnGroup_Load`,
    /// `net_SpawnGroup_ManifestUpdate`, `net_SpawnGroup_SetCreationTick`, etc.) across all entries
    /// of `msgs`, under this frame's active [`Limits`].
    #[must_use]
    pub fn messages(&self) -> SpawnGroupMessages<'a> {
        self.messages_with_limits(self.limits)
    }

    /// As [`Self::messages`], under `limits`.
    #[must_use]
    pub fn messages_with_limits(&self, limits: Limits) -> SpawnGroupMessages<'a> {
        SpawnGroupMessages {
            chunks: self.msgs(),
            current: None,
            limits,
            failed: false,
        }
    }

    /// The [`Limits`] profile attached to this spawn-groups frame.
    #[must_use]
    pub fn limits(&self) -> Limits {
        self.limits
    }
}

impl<'a> Recovery<'a> {
    /// Iterates the embedded spawn-group net messages in `spawn_group_message`, under this frame's
    /// active [`Limits`].
    #[must_use]
    pub fn messages(&self) -> PacketMessages<'a> {
        self.messages_with_limits(self.limits)
    }

    /// As [`Self::messages`], under `limits`.
    #[must_use]
    pub fn messages_with_limits(&self, limits: Limits) -> PacketMessages<'a> {
        PacketMessages::of_bit_stream(self.spawn_group_message.unwrap_or_default(), limits)
    }

    /// The [`Limits`] profile attached to this recovery frame.
    #[must_use]
    pub fn limits(&self) -> Limits {
        self.limits
    }
}
