//! The post-login spawn sequence and in-world packet handling.
//!
//! Spawn order per pmmp `NetworkSession::onServerLoginSuccess` →
//! `beginSpawnSequence` and observed BDS behavior: after the resource-pack
//! phase, the server sends StartGame with its registries, the biome list,
//! creative content, and the chunks around spawn, then
//! `PlayStatus(PlayerSpawn)`; the client answers
//! `SetLocalPlayerAsInitialized`. Once in-world, block breaking and placement
//! arrive as `PlayerAction`/`InventoryTransaction(UseItem)` (the legacy,
//! non-server-auth breaking flow, matching our StartGame settings) and are
//! answered with `UpdateBlock` — sending the *server's* resulting state also
//! corrects rejected client predictions.

use std::collections::HashSet;

use velors_config::{Difficulty, GameMode, VelorsConfig};
use velors_protocol::packets::{
    self, BiomeDefinitionList, BlockPos, ChunkRadiusUpdated, CreativeContent, GamePacket, GameRule,
    GameRuleValue, InventoryTransaction, LevelChunk, NetworkChunkPublisherUpdate, PacketHeader,
    PlayStatus, PlayerAction, PlayerAuthInput, RequestChunkRadius, SetLocalPlayerAsInitialized,
    SetTime, SignedBlockPos, StartGame, TransactionData, UpdateBlock, Vec3f, player_action,
    update_flags, use_item_action,
};
use velors_registry::{RuntimeId, biome, block};
use velors_world::World;

/// Where a fresh void world puts the player: above the platform at 0,0.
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
    /// Last known player position (updated from `PlayerAuthInput`).
    position: Vec3f,
    /// The chunk the view is currently centered on, if any chunks were streamed.
    center_chunk: Option<(i32, i32)>,
    /// Chunks already sent to this client, so movement only streams new ones.
    sent_chunks: HashSet<(i32, i32)>,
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
            position: Vec3f {
                x: 0.5,
                y: SPAWN_Y,
                z: 0.5,
            },
            center_chunk: None,
            sent_chunks: HashSet::new(),
        }
    }

    /// The initial burst: StartGame, registries, spawn chunks, PlayerSpawn.
    ///
    /// `config` supplies gamemode/difficulty/gamerules; chunks stream from the
    /// world (loaded from storage or generated).
    pub fn initial_packets(&mut self, config: &VelorsConfig, world: &mut World) -> SpawnPackets {
        let mut out = Vec::new();

        let gamemode = protocol_gamemode(config.world.default_gamemode);
        let mut start_game = StartGame::for_world(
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
            world.level_dat().seed().cast_unsigned(),
            config.server.motd.clone(),
            gamerules_from(config),
            !matches!(
                config.physics.server_authoritative_movement,
                velors_config::MovementAuthority::ClientAuth
            ),
        );
        start_game.item_table = item_table();
        out.push(packets::encode(&start_game));

        out.push(packets::encode(&BiomeDefinitionList {
            nbt: biome::definition_list_nbt().to_vec(),
        }));
        out.push(packets::encode(&CreativeContent::default()));
        out.push(packets::encode(&SetTime { time: 6000 }));

        // Publish + stream the spawn area so the client can render immediately.
        out.push(packets::encode(&NetworkChunkPublisherUpdate {
            position: SignedBlockPos {
                x: 0,
                y: SPAWN_BLOCK_Y,
                z: 0,
            },
            radius: u32::try_from(self.view_radius).unwrap_or(4) * 16,
        }));
        // Generate the whole spawn ring in parallel before streaming, so the
        // vanilla generator's per-chunk cost overlaps across worker threads
        // instead of blocking the join one chunk at a time.
        let threads = generation_threads(config);
        let _ = world.preload(0, 0, self.view_radius, threads);
        self.center_chunk = Some((0, 0));
        self.stream_new_chunks(0, 0, &mut out, world);

        out.push(packets::encode(&PlayStatus::PlayerSpawn));
        SpawnPackets(out)
    }

    /// Streams every chunk within the view radius of `(cx, cz)` that has not been
    /// sent yet, recording each so a moving player only ever receives new chunks.
    fn stream_new_chunks(&mut self, cx: i32, cz: i32, out: &mut Vec<Vec<u8>>, world: &mut World) {
        let radius = self.view_radius;
        for x in (cx - radius)..=(cx + radius) {
            for z in (cz - radius)..=(cz + radius) {
                if !self.sent_chunks.insert((x, z)) {
                    continue; // already sent to this client
                }
                // A chunk that fails to load (storage error) is sent as void
                // rather than killing the join.
                let (count, payload) = if let Ok(chunk) = world.chunk(x, z) {
                    (chunk.sent_subchunk_count(), chunk.encode_payload())
                } else {
                    let empty = velors_world::Chunk::empty_overworld(x, z, biome::DEFAULT);
                    (empty.sent_subchunk_count(), empty.encode_payload())
                };
                out.push(packets::encode(&LevelChunk {
                    x,
                    z,
                    dimension: 0,
                    sub_chunk_count: u32::try_from(count).unwrap_or(0),
                    payload,
                }));
            }
        }
    }

    /// Handles a post-login game packet; returns packets to send back.
    ///
    /// Unknown packets are ignored (never fatal), per the robustness rule —
    /// the client sends many gameplay packets later phases will consume.
    pub fn handle_packet(
        &mut self,
        packet: &[u8],
        config: &VelorsConfig,
        world: &mut World,
    ) -> SpawnPackets {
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
                        // Generate the wider ring in parallel, then stream it.
                        let (cx, cz) = self.center_chunk.unwrap_or((0, 0));
                        let _ = world.preload(cx, cz, granted, generation_threads(config));
                        self.stream_new_chunks(cx, cz, &mut out, world);
                    }
                }
            }
            SetLocalPlayerAsInitialized::ID => {
                if SetLocalPlayerAsInitialized::decode_body(&mut cursor).is_ok() {
                    self.initialized = true;
                }
            }
            PlayerAuthInput::ID => {
                if let Ok(input) = PlayerAuthInput::decode_body(&mut cursor) {
                    self.on_move(input.position, config, world, &mut out);
                }
            }
            PlayerAction::ID => {
                if let Ok(action) = PlayerAction::decode_body(&mut cursor) {
                    Self::handle_player_action(&action, world, &mut out);
                }
            }
            InventoryTransaction::ID => {
                if let Ok(transaction) = InventoryTransaction::decode_body(&mut cursor) {
                    Self::handle_transaction(&transaction, world, &mut out);
                }
            }
            _ => {}
        }
        SpawnPackets(out)
    }

    fn handle_player_action(action: &PlayerAction, world: &mut World, out: &mut Vec<Vec<u8>>) {
        match action.action {
            // Both the creative instabreak and the client-side breaking
            // prediction destroy the block server-side in the legacy flow
            // (pmmp `InGamePacketHandler::handlePlayerAction`).
            player_action::CREATIVE_PLAYER_DESTROY_BLOCK | player_action::PREDICT_DESTROY_BLOCK => {
                Self::break_block(action.position, world, out);
            }
            _ => {}
        }
    }

    fn handle_transaction(
        transaction: &InventoryTransaction,
        world: &mut World,
        out: &mut Vec<Vec<u8>>,
    ) {
        let TransactionData::UseItem(use_item) = &transaction.data else {
            return;
        };
        match use_item.action_type {
            use_item_action::BREAK_BLOCK => {
                Self::break_block(use_item.block_position, world, out);
            }
            use_item_action::CLICK_BLOCK => {
                let held_block = use_item.item_in_hand.block_runtime_id;
                if held_block <= 0 {
                    return; // not a block in hand; item use lands in Phase 6
                }
                let target = offset_by_face(use_item.block_position, use_item.face);
                Self::place_block(target, RuntimeId(held_block.cast_unsigned()), world, out);
            }
            _ => {}
        }
    }

    /// Breaks a block, replying with the server's resulting state (air on
    /// success, the still-present block if the position was invalid).
    fn break_block(pos: BlockPos, world: &mut World, out: &mut Vec<Vec<u8>>) {
        let changed = world
            .set_block(pos.x, pos.y, pos.z, block::AIR)
            .unwrap_or(false);
        let shown = if changed {
            block::AIR
        } else {
            match world.block(pos.x, pos.y, pos.z) {
                Ok(Some(current)) => current,
                _ => return, // outside the world; nothing to correct
            }
        };
        out.push(packets::encode(&UpdateBlock {
            position: pos,
            block_runtime_id: shown.0,
            flags: update_flags::NETWORK | update_flags::NEIGHBORS,
            layer: 0,
        }));
    }

    /// Places a block if the target position is currently air, otherwise
    /// re-sends the actual state to roll back the client's prediction.
    fn place_block(target: BlockPos, id: RuntimeId, world: &mut World, out: &mut Vec<Vec<u8>>) {
        // Outside the build range the client rejects the placement itself.
        let Ok(Some(current)) = world.block(target.x, target.y, target.z) else {
            return;
        };
        let shown = if current == block::AIR
            && world
                .set_block(target.x, target.y, target.z, id)
                .unwrap_or(false)
        {
            id
        } else {
            current
        };
        out.push(packets::encode(&UpdateBlock {
            position: target,
            block_runtime_id: shown.0,
            flags: update_flags::NETWORK | update_flags::NEIGHBORS,
            layer: 0,
        }));
    }

    /// Tracks the player's position; when they cross into a new chunk, moves the
    /// chunk-publish center and streams the newly visible chunks so the world
    /// loads as the player walks/flies.
    fn on_move(
        &mut self,
        position: Vec3f,
        config: &VelorsConfig,
        world: &mut World,
        out: &mut Vec<Vec<u8>>,
    ) {
        self.position = position;
        let (cx, cz) = (chunk_of(position.x), chunk_of(position.z));
        if self.center_chunk == Some((cx, cz)) {
            return;
        }
        self.center_chunk = Some((cx, cz));
        out.push(packets::encode(&NetworkChunkPublisherUpdate {
            position: SignedBlockPos {
                x: cx * 16,
                y: SPAWN_BLOCK_Y,
                z: cz * 16,
            },
            radius: u32::try_from(self.view_radius).unwrap_or(4) * 16,
        }));
        let _ = world.preload(cx, cz, self.view_radius, generation_threads(config));
        self.stream_new_chunks(cx, cz, out, world);
    }

    /// The player's last known position.
    pub fn position(&self) -> Vec3f {
        self.position
    }

    /// True once the client reported itself spawned and initialized.
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }
}

/// The chunk coordinate that contains a world block X or Z coordinate.
#[allow(clippy::cast_possible_truncation)] // float→int saturates; positions are bounded
fn chunk_of(coord: f32) -> i32 {
    (coord.floor() as i32).div_euclid(16)
}

/// The StartGame item table, mapped from the item registry into the wire type.
fn item_table() -> Vec<velors_protocol::packets::ItemTypeEntry> {
    velors_registry::ItemTable::global()
        .start_game_entries()
        .into_iter()
        .map(|entry| velors_protocol::packets::ItemTypeEntry {
            string_id: entry.string_id,
            numeric_id: entry.numeric_id,
            component_based: entry.component_based,
        })
        .collect()
}

/// Worker-thread count for parallel chunk generation: the configured
/// `[performance] chunk-gen-threads`, or the available parallelism when 0.
fn generation_threads(config: &VelorsConfig) -> usize {
    let configured = config.performance.chunk_gen_threads as usize;
    if configured > 0 {
        configured
    } else {
        std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)
    }
}

/// Steps a position one block along a face (Bedrock face order: 0 down, 1 up,
/// 2 north/-z, 3 south/+z, 4 west/-x, 5 east/+x).
fn offset_by_face(pos: BlockPos, face: i32) -> BlockPos {
    let (dx, dy, dz) = match face {
        0 => (0, -1, 0),
        1 => (0, 1, 0),
        2 => (0, 0, -1),
        3 => (0, 0, 1),
        4 => (-1, 0, 0),
        5 => (1, 0, 0),
        _ => (0, 0, 0),
    };
    BlockPos {
        x: pos.x + dx,
        y: pos.y + dy,
        z: pos.z + dz,
    }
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
    use velors_protocol::packets::{ItemStackWrapper, UseItemData};
    use velors_world::VOID_PLATFORM_Y;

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

    fn world() -> World {
        World::in_memory("spawn-tests", 1)
    }

    #[test]
    fn initial_burst_has_the_spawn_sequence_in_order() {
        let config = VelorsConfig::default();
        let mut world = world();
        let mut spawn = SpawnSequence::new(1);
        let packets = spawn.initial_packets(&config, &mut world);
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
    fn start_game_reflects_config_and_world_seed() {
        let mut config = VelorsConfig::default();
        config.world.default_gamemode = GameMode::Creative;
        config.gamerules.show_coordinates = true;

        let mut world = World::in_memory("seeded", 777);
        let mut spawn = SpawnSequence::new(7);
        let packets = spawn.initial_packets(&config, &mut world);
        let mut cursor = Cursor::new(packets.0[0].as_slice());
        PacketHeader::decode(&mut cursor).unwrap();
        let start_game = StartGame::decode_body(&mut cursor).unwrap();

        assert_eq!(start_game.player_gamemode, 1, "creative");
        assert_eq!(start_game.entity_id, 7);
        assert_eq!(start_game.seed, 777, "seed comes from level.dat");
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
        let mut world = world();
        let mut spawn = SpawnSequence::new(1);
        let _ = spawn.initial_packets(&config, &mut world);

        let request = packets::encode(&RequestChunkRadius {
            chunk_radius: 32,
            max_radius: 32,
        });
        let replies = spawn.handle_packet(&request, &config, &mut world);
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
        let mut world = world();
        let mut spawn = SpawnSequence::new(1);
        assert!(!spawn.is_initialized());
        let signal = packets::encode(&SetLocalPlayerAsInitialized {
            runtime_entity_id: 1,
        });
        let _ = spawn.handle_packet(&signal, &config, &mut world);
        assert!(spawn.is_initialized());
    }

    fn use_item(action_type: u32, position: BlockPos, face: i32, held_block: i32) -> Vec<u8> {
        packets::encode(&InventoryTransaction {
            legacy_request_id: 0,
            actions: Vec::new(),
            data: TransactionData::UseItem(UseItemData {
                action_type,
                trigger_type: 0,
                block_position: position,
                face,
                hotbar_slot: 0,
                item_in_hand: ItemStackWrapper {
                    network_id: i32::from(held_block > 0),
                    count: 1,
                    meta: 0,
                    stack_net_id: None,
                    block_runtime_id: held_block,
                    extra_data: if held_block > 0 {
                        vec![0, 0]
                    } else {
                        Vec::new()
                    },
                },
                player_position: Vec3f {
                    x: 0.5,
                    y: SPAWN_Y,
                    z: 0.5,
                },
                click_position: Vec3f {
                    x: 0.5,
                    y: 1.0,
                    z: 0.5,
                },
                block_runtime_id: 0,
                client_interact_prediction: 0,
            }),
        })
    }

    fn decode_update(packet: &[u8]) -> UpdateBlock {
        let mut cursor = Cursor::new(packet);
        let header = PacketHeader::decode(&mut cursor).unwrap();
        assert_eq!(header.id, UpdateBlock::ID);
        UpdateBlock::decode_body(&mut cursor).unwrap()
    }

    #[test]
    fn breaking_a_platform_block_updates_the_world() {
        let config = VelorsConfig::default();
        let mut world = world();
        let mut spawn = SpawnSequence::new(1);

        let pos = BlockPos {
            x: 3,
            y: VOID_PLATFORM_Y,
            z: 3,
        };
        let replies = spawn.handle_packet(
            &use_item(use_item_action::BREAK_BLOCK, pos, 1, 0),
            &config,
            &mut world,
        );
        let update = decode_update(&replies.0[0]);
        assert_eq!(update.position, pos);
        assert_eq!(update.block_runtime_id, block::AIR.0);
        assert_eq!(
            world.block(3, VOID_PLATFORM_Y, 3).unwrap().unwrap(),
            block::AIR,
            "world changed server-side"
        );
    }

    #[test]
    fn creative_destroy_action_breaks_too() {
        let config = VelorsConfig::default();
        let mut world = world();
        let mut spawn = SpawnSequence::new(1);
        let pos = BlockPos {
            x: 1,
            y: VOID_PLATFORM_Y,
            z: 1,
        };
        let action = packets::encode(&PlayerAction {
            actor_runtime_id: 1,
            action: player_action::CREATIVE_PLAYER_DESTROY_BLOCK,
            position: pos,
            result_position: pos,
            face: 1,
        });
        let replies = spawn.handle_packet(&action, &config, &mut world);
        assert_eq!(decode_update(&replies.0[0]).block_runtime_id, block::AIR.0);
    }

    #[test]
    fn placing_on_the_platform_top_face_places_above() {
        let config = VelorsConfig::default();
        let mut world = world();
        let mut spawn = SpawnSequence::new(1);

        let clicked = BlockPos {
            x: 5,
            y: VOID_PLATFORM_Y,
            z: 5,
        };
        let replies = spawn.handle_packet(
            &use_item(
                use_item_action::CLICK_BLOCK,
                clicked,
                1, // top face -> +y
                block::STONE.0.cast_signed(),
            ),
            &config,
            &mut world,
        );
        let update = decode_update(&replies.0[0]);
        assert_eq!(
            update.position,
            BlockPos {
                x: 5,
                y: VOID_PLATFORM_Y + 1,
                z: 5
            }
        );
        assert_eq!(update.block_runtime_id, block::STONE.0);
        assert_eq!(
            world.block(5, VOID_PLATFORM_Y + 1, 5).unwrap().unwrap(),
            block::STONE
        );
    }

    #[test]
    fn placing_into_an_occupied_spot_rolls_back_the_prediction() {
        let config = VelorsConfig::default();
        let mut world = world();
        let mut spawn = SpawnSequence::new(1);

        // Face 2 (north, -z) of a platform block targets another platform block.
        let clicked = BlockPos {
            x: 8,
            y: VOID_PLATFORM_Y,
            z: 8,
        };
        let replies = spawn.handle_packet(
            &use_item(
                use_item_action::CLICK_BLOCK,
                clicked,
                2,
                block::GRASS_BLOCK.0.cast_signed(),
            ),
            &config,
            &mut world,
        );
        let update = decode_update(&replies.0[0]);
        assert_eq!(
            update.block_runtime_id,
            block::STONE.0,
            "server re-asserts the existing stone"
        );
        assert_eq!(
            world.block(8, VOID_PLATFORM_Y, 7).unwrap().unwrap(),
            block::STONE,
            "nothing changed server-side"
        );
    }

    #[test]
    fn moving_into_new_chunks_streams_them_once() {
        let config = VelorsConfig::default();
        let mut world = world();
        let mut spawn = SpawnSequence::new(1);
        let _ = spawn.initial_packets(&config, &mut world);

        // Walk far along +x into fresh chunks.
        let far = packets::encode(&PlayerAuthInput {
            rotation: velors_protocol::packets::Vec2f { x: 0.0, z: 0.0 },
            position: Vec3f {
                x: 512.0,
                y: SPAWN_Y,
                z: 0.0,
            },
        });
        let replies = spawn.handle_packet(&far, &config, &mut world);
        let ids = decode_ids(&replies);
        assert!(
            ids.contains(&NetworkChunkPublisherUpdate::ID),
            "republishes the view center"
        );
        assert!(
            ids.iter().filter(|&&id| id == LevelChunk::ID).count() > 0,
            "streams the newly visible chunks"
        );
        assert!((spawn.position().x - 512.0).abs() < 1e-6);

        // Staying in the same chunk streams nothing new.
        let same = packets::encode(&PlayerAuthInput {
            rotation: velors_protocol::packets::Vec2f { x: 0.0, z: 0.0 },
            position: Vec3f {
                x: 513.0,
                y: SPAWN_Y,
                z: 1.0,
            },
        });
        let replies = spawn.handle_packet(&same, &config, &mut world);
        assert!(
            replies.0.is_empty(),
            "no new chunks when staying in the same chunk"
        );
    }

    #[test]
    fn unknown_packets_are_ignored() {
        let config = VelorsConfig::default();
        let mut world = world();
        let mut spawn = SpawnSequence::new(1);
        let unknown = packets::encode(&SetTime { time: 0 });
        let replies = spawn.handle_packet(&unknown, &config, &mut world);
        assert!(replies.0.is_empty());
        // Garbage bytes must not panic either.
        let replies =
            spawn.handle_packet(&[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF], &config, &mut world);
        assert!(replies.0.is_empty());
    }
}
