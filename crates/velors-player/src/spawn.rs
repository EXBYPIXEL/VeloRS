//! The post-login spawn sequence: StartGame → registries → chunks → spawn.
//!
//! Order per pmmp `NetworkSession::onServerLoginSuccess`→`beginSpawnSequence`
//! and observed BDS behavior: after the resource-pack phase completes, the
//! server sends StartGame with its registries, the biome list, creative
//! content, and the initial chunks around spawn, then `PlayStatus(PlayerSpawn)`.
//! The client answers `SetLocalPlayerAsInitialized` once it is in the world.
//! `RequestChunkRadius` can arrive at any point after StartGame.

use velors_config::{Difficulty, GameMode, VelorsConfig};
use velors_protocol::packets::{
    self, BiomeDefinitionList, BlockPos, ChunkRadiusUpdated, CreativeContent, GamePacket, GameRule,
    GameRuleValue, LevelChunk, NetworkChunkPublisherUpdate, PacketHeader, PlayStatus,
    RequestChunkRadius, SetLocalPlayerAsInitialized, SetTime, StartGame, Vec3f,
};
use velors_registry::biome;
use velors_world::Chunk;

/// Where a fresh void world puts the player: on top of a platform at 0,0.
const SPAWN_BLOCK_Y: i32 = 66;
#[allow(clippy::cast_precision_loss)] // small integer constant
const SPAWN_Y: f32 = SPAWN_BLOCK_Y as f32;

/// The spawning player's state, produced at login completion and driven by
/// [`SpawnSequence`].
pub struct SpawnSequence {
    /// The player's entity ids (unique + runtime are equal for the first player).
    pub entity_id: i64,
    view_radius: i32,
    initialized: bool,
}

/// Packets to send, produced by spawn-sequence steps.
pub struct SpawnPackets(pub Vec<Vec<u8>>);

impl SpawnSequence {
    /// Starts the spawn sequence for a logged-in player.
    pub fn new(entity_id: i64) -> Self {
        Self {
            entity_id,
            view_radius: 4,
            initialized: false,
        }
    }

    /// The initial burst: StartGame, registries, spawn chunks, PlayerSpawn.
    ///
    /// `config` supplies gamemode/difficulty/gamerules; the world is an empty
    /// void with a platform for the player to stand on (Phase 4 replaces this
    /// with real world storage).
    pub fn initial_packets(&mut self, config: &VelorsConfig) -> SpawnPackets {
        let mut out = Vec::new();

        let gamemode = protocol_gamemode(config.world.default_gamemode);
        let start_game = StartGame::for_world(
            self.entity_id,
            self.entity_id.unsigned_abs(),
            gamemode,
            gamemode,
            protocol_difficulty(config.world.difficulty),
            Vec3f {
                x: 0.5,
                y: SPAWN_Y,
                z: 0.5,
            },
            BlockPos {
                x: 0,
                y: SPAWN_BLOCK_Y,
                z: 0,
            },
            0,
            config.server.motd.clone(),
            gamerules_from(config),
            !matches!(
                config.physics.server_authoritative_movement,
                velors_config::MovementAuthority::ClientAuth
            ),
        );
        out.push(packets::encode(&start_game));

        out.push(packets::encode(&BiomeDefinitionList {
            nbt: biome::definition_list_nbt().to_vec(),
        }));
        out.push(packets::encode(&CreativeContent::default()));
        out.push(packets::encode(&SetTime { time: 6000 }));

        // Publish + stream the spawn area so the client can render immediately.
        out.push(packets::encode(&NetworkChunkPublisherUpdate {
            position: BlockPos {
                x: 0,
                y: SPAWN_BLOCK_Y,
                z: 0,
            },
            radius: u32::try_from(self.view_radius).unwrap_or(4) * 16,
        }));
        self.chunk_packets(&mut out);

        out.push(packets::encode(&PlayStatus::PlayerSpawn));
        SpawnPackets(out)
    }

    /// Streams the void chunks around spawn within the current radius.
    fn chunk_packets(&self, out: &mut Vec<Vec<u8>>) {
        let radius = self.view_radius;
        for x in -radius..=radius {
            for z in -radius..=radius {
                let mut chunk = Chunk::empty_overworld(x, z, biome::DEFAULT);
                if x == 0 && z == 0 {
                    chunk.set_subchunk(spawn_platform_section(), spawn_platform());
                }
                out.push(packets::encode(&LevelChunk {
                    x,
                    z,
                    dimension: 0,
                    sub_chunk_count: u32::try_from(chunk.sent_subchunk_count()).unwrap_or(0),
                    payload: chunk.encode_payload(),
                }));
            }
        }
    }

    /// Handles a post-login game packet; returns packets to send back.
    ///
    /// Unknown packets are ignored (never fatal), per the robustness rule —
    /// the client sends many gameplay packets Phase 3 does not yet consume.
    pub fn handle_packet(&mut self, packet: &[u8], config: &VelorsConfig) -> SpawnPackets {
        let mut cursor = std::io::Cursor::new(packet);
        let Ok(header) = PacketHeader::decode(&mut cursor) else {
            return SpawnPackets(Vec::new());
        };

        let mut out = Vec::new();
        match header.id {
            RequestChunkRadius::ID => {
                if let Ok(request) = RequestChunkRadius::decode_body(&mut cursor) {
                    let granted = request
                        .chunk_radius
                        .clamp(1, i32::from(config.server.view_distance));
                    let previous = self.view_radius;
                    self.view_radius = granted;
                    out.push(packets::encode(&ChunkRadiusUpdated {
                        chunk_radius: granted,
                    }));
                    if granted > previous {
                        // Stream the newly visible ring of chunks.
                        self.chunk_packets(&mut out);
                    }
                }
            }
            SetLocalPlayerAsInitialized::ID => {
                if SetLocalPlayerAsInitialized::decode_body(&mut cursor).is_ok() {
                    self.initialized = true;
                }
            }
            _ => {}
        }
        SpawnPackets(out)
    }

    /// True once the client reported itself spawned and initialized.
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }
}

/// Section index of the spawn platform (world y 64 → section (64+64)/16 = 8).
fn spawn_platform_section() -> usize {
    8
}

/// A subchunk with a stone platform at its bottom layer (world y 64).
fn spawn_platform() -> velors_world::SubChunk {
    use velors_world::Section;
    let mut blocks = Section::uniform(velors_registry::block::AIR.0);
    for x in 0..16 {
        for z in 0..16 {
            blocks.set(x, 0, z, velors_registry::block::STONE.0);
        }
    }
    velors_world::SubChunk { blocks }
}

fn protocol_gamemode(mode: GameMode) -> i32 {
    match mode {
        GameMode::Survival => 0,
        GameMode::Creative => 1,
        GameMode::Adventure => 2,
        GameMode::Spectator => 6,
    }
}

fn protocol_difficulty(difficulty: Difficulty) -> i32 {
    match difficulty {
        Difficulty::Peaceful => 0,
        Difficulty::Easy => 1,
        Difficulty::Normal => 2,
        Difficulty::Hard => 3,
    }
}

/// Maps `[gamerules]` config onto the StartGame gamerule list (vanilla names).
fn gamerules_from(config: &VelorsConfig) -> Vec<GameRule> {
    let rules = &config.gamerules;
    let bool_rule = |name: &str, value: bool| GameRule {
        name: name.into(),
        editable: false,
        value: GameRuleValue::Bool(value),
    };
    vec![
        bool_rule("dodaylightcycle", rules.do_daylight_cycle),
        bool_rule("doweathercycle", rules.do_weather_cycle),
        bool_rule("domobloot", rules.do_mob_loot),
        bool_rule("dotiledrops", rules.do_tile_drops),
        bool_rule("keepinventory", rules.keep_inventory),
        bool_rule("pvp", rules.pvp),
        bool_rule("showcoordinates", rules.show_coordinates),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn decode_ids(packets: &SpawnPackets) -> Vec<u32> {
        packets
            .0
            .iter()
            .map(|p| {
                PacketHeader::decode(&mut Cursor::new(p.as_slice()))
                    .unwrap()
                    .id
            })
            .collect()
    }

    #[test]
    fn initial_burst_has_the_spawn_sequence_in_order() {
        let config = VelorsConfig::default();
        let mut spawn = SpawnSequence::new(1);
        let packets = spawn.initial_packets(&config);
        let ids = decode_ids(&packets);

        assert_eq!(ids[0], StartGame::ID, "StartGame first");
        assert_eq!(ids[1], BiomeDefinitionList::ID);
        assert_eq!(ids[2], CreativeContent::ID);
        assert_eq!(ids[3], SetTime::ID);
        assert_eq!(ids[4], NetworkChunkPublisherUpdate::ID);
        // 9x9 chunks for radius 4.
        let chunk_count = ids.iter().filter(|&&id| id == LevelChunk::ID).count();
        assert_eq!(chunk_count, 81);
        assert_eq!(*ids.last().unwrap(), PlayStatus::ID, "PlayerSpawn last");
    }

    #[test]
    fn start_game_reflects_config() {
        let mut config = VelorsConfig::default();
        config.world.default_gamemode = GameMode::Creative;
        config.gamerules.show_coordinates = true;

        let mut spawn = SpawnSequence::new(7);
        let packets = spawn.initial_packets(&config);
        let mut cursor = Cursor::new(packets.0[0].as_slice());
        PacketHeader::decode(&mut cursor).unwrap();
        let start_game = StartGame::decode_body(&mut cursor).unwrap();

        assert_eq!(start_game.player_gamemode, 1, "creative");
        assert_eq!(start_game.entity_id, 7);
        let coords = start_game
            .gamerules
            .iter()
            .find(|r| r.name == "showcoordinates")
            .unwrap();
        assert_eq!(coords.value, GameRuleValue::Bool(true));
    }

    #[test]
    fn chunk_radius_request_is_clamped_and_acknowledged() {
        let mut config = VelorsConfig::default();
        config.server.view_distance = 8;
        let mut spawn = SpawnSequence::new(1);
        let _ = spawn.initial_packets(&config);

        let request = packets::encode(&RequestChunkRadius {
            chunk_radius: 32,
            max_radius: 32,
        });
        let replies = spawn.handle_packet(&request, &config);
        let ids = decode_ids(&replies);
        assert_eq!(ids[0], ChunkRadiusUpdated::ID);

        let mut cursor = Cursor::new(replies.0[0].as_slice());
        PacketHeader::decode(&mut cursor).unwrap();
        let updated = ChunkRadiusUpdated::decode_body(&mut cursor).unwrap();
        assert_eq!(updated.chunk_radius, 8, "clamped to server view distance");
        assert!(
            ids.iter().filter(|&&id| id == LevelChunk::ID).count() > 81,
            "wider ring streamed"
        );
    }

    #[test]
    fn initialized_flag_tracks_the_client_signal() {
        let config = VelorsConfig::default();
        let mut spawn = SpawnSequence::new(1);
        assert!(!spawn.is_initialized());
        let signal = packets::encode(&SetLocalPlayerAsInitialized {
            runtime_entity_id: 1,
        });
        let _ = spawn.handle_packet(&signal, &config);
        assert!(spawn.is_initialized());
    }

    #[test]
    fn unknown_packets_are_ignored() {
        let config = VelorsConfig::default();
        let mut spawn = SpawnSequence::new(1);
        // A packet id we don't handle post-login (Disconnect id 5 as a stand-in).
        let unknown = packets::encode(&SetTime { time: 0 });
        let replies = spawn.handle_packet(&unknown, &config);
        assert!(replies.0.is_empty());
        // Garbage bytes must not panic either.
        let replies = spawn.handle_packet(&[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF], &config);
        assert!(replies.0.is_empty());
    }
}
