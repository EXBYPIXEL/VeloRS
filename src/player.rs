//! Per-session player state (Python `Session` game fields) plus the
//! server-side movement physics (`physics_step`).
//!
//! A `Player` lives on the dedicated tick thread; its RakNet
//! `Connection` lives in a per-session tokio task. The two talk over
//! bounded flume queues: game packets in, [`Outbound`] batches out.

use crate::commands::EntityRef;
use crate::entities::{move_with_collision, BlockAccess, PlayerView};
use crate::inventory::Inventory;
use crate::packets::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::SocketAddr;
use std::time::Instant;

/// Messages from the tick thread to a session task.
#[derive(Debug)]
pub enum Outbound {
    /// One Bedrock batch (list of game packets, ids included).
    Batch(Vec<Vec<u8>>),
    /// Turn batch compression on/off (after NetworkSettings is sent).
    SetCompression(bool),
    /// Flush everything queued before this, then close the session.
    Close,
}

/// Login/spawn lifecycle (Python `session.state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerStateKind {
    Raknet,
    Login,
    Packs,
    Spawn,
    Play,
}

pub struct Player {
    pub addr: SocketAddr,
    pub outbound: flume::Sender<Outbound>,
    /// Packet-builder view (username/uuid/position/vitals/...).
    pub state: PlayerState,
    /// Authoritative inventory (mirrored into `state` on demand).
    pub inv: Inventory,
    pub phase: PlayerStateKind,
    pub dimension: i32,
    pub dimension_positions: HashMap<i32, Vec3>,
    pub portal_ticks: i32,
    pub portal_cooldown: i32,
    pub loading_screen_id: u32,
    pub dimension_change_pending: bool,
    pub fall_distance: f32,
    pub last_fall_damage: i32,
    pub last_auth_tick: u64,
    pub last_auth_time: Option<Instant>,
    pub force_move_sync: bool,
    pub initialized: bool,
    pub spawned: bool,
    pub chunks_sent: bool,
    pub chunk_queue: VecDeque<(i32, i32)>,
    pub sent_chunks: HashSet<(i32, i32)>,
    pub chunk_radius: i32,
    pub last_chunk_centre: Option<(i32, i32)>,
    pub gamemode_set: bool,
    pub dead: bool,
    pub spawnpoint: Option<Vec3>,
    pub spawnpoint_dimension: i32,
    /// effect name -> (amplifier, ticks left)
    pub effects: HashMap<String, (i32, i64)>,
    pub tags: HashSet<String>,
    pub team: Option<String>,
    pub advancements: HashSet<String>,
    pub recipes: HashSet<String>,
    pub attr_modifiers: HashMap<String, String>,
    pub trigger_enabled: HashSet<String>,
    pub last_activity: Instant,
    pub spectating: Option<String>,
    pub riding: Option<i64>,
    /// Remaining burn ticks (Fire Aspect / lava / fire block).
    /// Vanilla: 1 damage per 20 ticks while > 0, extinguished by
    /// water, rain, or fire resistance. Ticked in server.rs
    /// `tick_player_fire`; the on-fire metadata flag (bit 0) is
    /// broadcast on transitions.
    pub fire_ticks: i64,
    /// Last vehicle steering input from PlayerAuthInput:
    /// (forward -1..1, strafe -1..1). Boat/minecart physics in
    /// server.rs reads this while `riding` is set.
    pub vehicle_input: (f32, f32),
    /// Enchanting-table seed (vanilla rerolls after each enchant
    /// and when the input item changes); drives the deterministic
    /// option generation in server.rs.
    pub enchant_seed: i64,
    pub display_name: Option<String>,
    // inventory window handshake
    pub current_window_id: Option<u8>,
    pub current_window_type: i32,
    pub pending_close_window_id: Option<u8>,
    pub pending_open_inventory: bool,
    pub next_window_id: u8,
    // block breaking
    pub break_target: Option<BlockPos>,
    pub break_face: i64,
    pub break_progress: f64,
    pub break_speed: f64,
    pub break_fx_ticks: i32,
    pub break_block_name: Option<String>,
    pub break_block_runtime: Option<i32>,
    pub last_attacked_block: Option<BlockPos>,
    pub last_use_item: Option<((i64, BlockPos, (i64, i64, i64)), Instant)>,
    // functional items
    pub eating: Option<(String, u64)>,
    /// Shield raised (use-item with shield held/offhand).
    pub blocking: bool,
    /// Tick until which shield is disabled (axe hit, vanilla 100t).
    pub shield_disabled_until: u64,
    pub bow_draw_tick: Option<u64>,
    pub fishing: Option<i64>,
    pub regen_timer: i32,
    // broadcast bookkeeping
    pub last_broadcast_pos: Option<Vec3>,
    pub last_broadcast_rot: Option<(f32, f32)>,
    /// Mob runtime ids this client currently sees (AddActor sent).
    pub seen_mobs: HashSet<i64>,
    /// Absorption hearts pool (golden apple / totem / effect);
    /// damage eats this before health (items::damage_through_absorption).
    pub absorption: f64,
    /// Staggered heavy join packets (black-screen fix, testE):
    /// step 0..4 = AvailableCommands, CreativeContent, PlayerList,
    /// CraftingData; None = all sent / not spawned yet.
    pub join_step: Option<u8>,
    pub join_next_at: Option<Instant>,
    /// Elytra gliding (chest elytra + jump while airborne).
    pub gliding: bool,
    /// Bundle contents (per-player approximation: ItemStack has no
    /// NBT yet, so one bundle inventory per player; see notes).
    pub bundle_contents: Vec<ItemStack>,
    /// Set when the tick thread should drop this session.
    pub drop_reason: Option<String>,
}

impl Player {
    pub fn new(
        addr: SocketAddr,
        runtime_id: i64,
        spawn: Vec3,
        gamemode: i32,
        op: bool,
        view_distance: i32,
        outbound: flume::Sender<Outbound>,
    ) -> Self {
        let mut state = PlayerState::default();
        state.runtime_id = runtime_id;
        state.position = spawn;
        state.gamemode = gamemode;
        state.op = op;
        let inv = Inventory::new(gamemode);
        Player {
            addr,
            outbound,
            state,
            inv,
            phase: PlayerStateKind::Raknet,
            dimension: 0,
            dimension_positions: HashMap::new(),
            portal_ticks: 0,
            portal_cooldown: 0,
            loading_screen_id: 0,
            dimension_change_pending: false,
            fall_distance: 0.0,
            last_fall_damage: 0,
            last_auth_tick: 0,
            last_auth_time: None,
            force_move_sync: false,
            initialized: false,
            spawned: false,
            chunks_sent: false,
            chunk_queue: VecDeque::new(),
            sent_chunks: HashSet::new(),
            chunk_radius: view_distance,
            last_chunk_centre: None,
            gamemode_set: false,
            dead: false,
            spawnpoint: None,
            spawnpoint_dimension: 0,
            effects: HashMap::new(),
            tags: HashSet::new(),
            team: None,
            advancements: HashSet::new(),
            recipes: HashSet::new(),
            attr_modifiers: HashMap::new(),
            trigger_enabled: HashSet::new(),
            last_activity: Instant::now(),
            spectating: None,
            riding: None,
            fire_ticks: 0,
            vehicle_input: (0.0, 0.0),
            enchant_seed: 0,
            display_name: None,
            current_window_id: None,
            current_window_type: WINDOW_TYPE_INVENTORY,
            pending_close_window_id: None,
            pending_open_inventory: false,
            next_window_id: 0,
            break_target: None,
            break_face: 1,
            break_progress: 0.0,
            break_speed: 0.0,
            break_fx_ticks: 0,
            break_block_name: None,
            break_block_runtime: None,
            last_attacked_block: None,
            last_use_item: None,
            eating: None,
            blocking: false,
            shield_disabled_until: 0,
            bow_draw_tick: None,
            fishing: None,
            regen_timer: 0,
            last_broadcast_pos: None,
            last_broadcast_rot: None,
            seen_mobs: HashSet::new(),
            absorption: 0.0,
            join_step: None,
            join_next_at: None,
            gliding: false,
            bundle_contents: Vec::new(),
            drop_reason: None,
        }
    }

    pub fn runtime_id(&self) -> i64 {
        self.state.runtime_id
    }
    pub fn username(&self) -> &str {
        &self.state.username
    }
    pub fn position(&self) -> Vec3 {
        self.state.position
    }
    pub fn gamemode(&self) -> i32 {
        self.state.gamemode
    }

    /// Mirror the authoritative inventory + effects into the
    /// packet-builder state. Call before building packets from `state`.
    pub fn sync_state(&mut self) {
        self.inv.gamemode = self.state.gamemode;
        self.inv.apply_to_player(&mut self.state);
        self.state.effects = self
            .effects
            .iter()
            .map(|(k, (amp, _))| (k.clone(), *amp))
            .collect();
    }

    /// Queue one batch to the session task. Bounded queue: if the
    /// client is not draining (stalled), the batch is dropped rather
    /// than blocking the tick thread (Python blocked on the socket).
    pub fn send_batch(&self, packets: Vec<Vec<u8>>) {
        if packets.is_empty() {
            return;
        }
        let _ = self.outbound.try_send(Outbound::Batch(packets));
    }
    pub fn send_packet(&self, packet: Vec<u8>) {
        self.send_batch(vec![packet]);
    }

    pub fn held_name(&self) -> Option<String> {
        self.inv.held_item().map(|s| s.name.clone())
    }

    /// Set the player on fire for at least `ticks` (vanilla
    /// `setOnFire` never shortens an existing burn). Returns true
    /// when this ignited a previously unburning player, so the
    /// caller can broadcast the on-fire metadata flag.
    pub fn ignite(&mut self, ticks: i64) -> bool {
        if ticks <= 0 || self.dead
            || matches!(self.state.gamemode, 1 | 3)
            || self.effects.contains_key("fire_resistance")
        {
            return false;
        }
        let was_burning = self.fire_ticks > 0;
        self.fire_ticks = self.fire_ticks.max(ticks);
        !was_burning
    }

    /// Extinguish (water / rain / fire resistance). Returns true
    /// when the player was burning, for the metadata broadcast.
    pub fn extinguish(&mut self) -> bool {
        let was_burning = self.fire_ticks > 0;
        self.fire_ticks = 0;
        was_burning
    }

    /// Snapshot for mob AI / entity ticking.
    pub fn view(&self) -> PlayerView {
        let mut v = PlayerView::new(
            self.runtime_id(),
            [
                self.state.position.0 as f64,
                self.state.position.1 as f64,
                self.state.position.2 as f64,
            ],
        );
        v.username = self.state.username.clone();
        v.velocity = [
            self.state.velocity.0 as f64,
            self.state.velocity.1 as f64,
            self.state.velocity.2 as f64,
        ];
        v.dimension = self.dimension;
        v.gamemode = self.state.gamemode;
        v.health = self.state.health as f64;
        v.dead = self.dead;
        v.spawned = self.spawned;
        v.held_item = self.held_name();
        v.held_enchants = self.inv.held_enchantments();
        for i in 0..4 {
            v.armor[i] = self.inv.armor[i].as_ref().map(|s| s.name.clone());
        }
        v.yaw = self.state.yaw as f64;
        v.pitch = self.state.pitch as f64;
        v.on_ground = self.state.on_ground;
        v.sprinting = self.state.sprinting;
        v.strength = self
            .effects
            .get("strength")
            .map(|(a, _)| a + 1)
            .unwrap_or(0);
        v.weakness = self
            .effects
            .get("weakness")
            .map(|(a, _)| a + 1)
            .unwrap_or(0);
        v
    }

    /// Snapshot for the command executor.
    pub fn entity_ref(&self) -> EntityRef {
        let mut e = EntityRef::new_player(
            self.runtime_id() as u64,
            self.state.username.clone(),
            self.state.position,
        );
        e.yaw = self.state.yaw;
        e.pitch = self.state.pitch;
        e.dimension = self.dimension;
        e.gamemode = self.state.gamemode;
        e.op = self.state.op;
        e.health = self.state.health;
        e.hunger = self.state.hunger;
        e.xp_total = self.state.xp_total;
        e.selected_slot = self.inv.selected_slot;
        e.inventory = self.inv.inventory.clone();
        e.armor = self.inv.armor.clone();
        e.offhand = self.inv.offhand.clone();
        e.effects = self
            .effects
            .iter()
            .map(|(n, (a, t))| (n.clone(), *a, *t))
            .collect();
        e.tags = self.tags.iter().cloned().collect();
        e.team = self.team.clone();
        e.custom_name = self.display_name.clone();
        e.attributes = self
            .state
            .attr_overrides
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        e.attr_modifiers = self.attr_modifiers.values().cloned().collect();
        e.advancements = self.advancements.iter().cloned().collect();
        e.recipes = self.recipes.iter().cloned().collect();
        e.trigger_enabled = self.trigger_enabled.iter().cloned().collect();
        e.riding = self.riding.map(|r| r as u64);
        e.ip = Some(self.addr.ip().to_string());
        e
    }

    pub fn look_vector(&self) -> (f64, f64, f64) {
        let yaw = (self.state.yaw as f64).to_radians();
        let pitch = (self.state.pitch as f64).to_radians();
        (
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        )
    }

    pub fn on_ground_at(&self, world: &dyn BlockAccess, pos: Vec3) -> bool {
        // Python on_ground_at: AABB shifted down 0.01 collides.
        aabb_collides(world, self.dimension, pos.0 as f64,
                      pos.1 as f64 - 0.01, pos.2 as f64,
                      crate::entities::PLAYER_HEIGHT,
                      crate::entities::PLAYER_WIDTH)
    }

    pub fn aabb_collides_at(&self, world: &dyn BlockAccess, pos: Vec3) -> bool {
        aabb_collides(world, self.dimension, pos.0 as f64, pos.1 as f64,
                      pos.2 as f64, crate::entities::PLAYER_HEIGHT,
                      crate::entities::PLAYER_WIDTH)
    }

}

// ---------------------------------------------------------------------------
// Movement physics (Python physics_step, 8321-8429)
// ---------------------------------------------------------------------------

pub const WALK_SPEED: f64 = 4.317;
pub const SPRINT_SPEED: f64 = WALK_SPEED * 1.3;
pub const SNEAK_SPEED: f64 = WALK_SPEED * 0.3;
pub const FLY_SPEED: f64 = 10.89;
pub const SPRINT_FLY_SPEED: f64 = FLY_SPEED * 2.0;
pub const GROUND_FRICTION: f64 = 0.6;
pub const SNEAK_HEIGHT: f64 = 1.5;
pub const MAX_MOVE_PER_PACKET: f64 = 15.0;

impl Player {
    /// One 20-TPS server physics tick from client input (`None` = idle
    /// gravity/friction step). Mutates position/velocity/on_ground/
    /// fall_distance; returns the new feet position.
    pub fn physics_step(
        &mut self,
        world: &dyn BlockAccess,
        inp: Option<&PlayerAuthInput>,
    ) -> Vec3 {
        let flags = inp.map(|i| i.flags).unwrap_or(0);
        let yaw_rad = (self.state.yaw as f64).to_radians();
        let forward = (-yaw_rad.sin(), yaw_rad.cos()); // yaw 0 = +Z
        let right = (-yaw_rad.cos(), -yaw_rad.sin());
        let f = |bit: u32| auth_flag(flags, bit) as i32 as f64;
        let mut fwd_in = (f(FLAG_UP).max(f(FLAG_UP_LEFT)).max(f(FLAG_UP_RIGHT)))
            - (f(FLAG_DOWN).max(f(FLAG_DOWN_LEFT)).max(f(FLAG_DOWN_RIGHT)));
        let mut strafe_in = (f(FLAG_RIGHT)
            .max(f(FLAG_UP_RIGHT))
            .max(f(FLAG_DOWN_RIGHT)))
            - (f(FLAG_LEFT).max(f(FLAG_UP_LEFT)).max(f(FLAG_DOWN_LEFT)));
        if let Some(inp) = inp {
            if fwd_in == 0.0 && strafe_in == 0.0 {
                let (mvx, mvz) = inp.move_vec;
                fwd_in = mvz as f64;
                strafe_in = -(mvx as f64);
            }
        }
        let mag = (fwd_in * fwd_in + strafe_in * strafe_in).sqrt();
        if mag > 1.0 {
            fwd_in /= mag;
            strafe_in /= mag;
        }
        let dir_x = forward.0 * fwd_in + right.0 * strafe_in;
        let dir_z = forward.1 * fwd_in + right.1 * strafe_in;

        let (mut vx, mut vy, mut vz) = (
            self.state.velocity.0 as f64,
            self.state.velocity.1 as f64,
            self.state.velocity.2 as f64,
        );
        let flying = self.state.flying || self.state.gamemode == 3;
        if flying {
            let speed = if self.state.sprinting {
                SPRINT_FLY_SPEED
            } else {
                FLY_SPEED
            } / 20.0;
            vx += (dir_x * speed - vx) * 0.5;
            vz += (dir_z * speed - vz) * 0.5;
            let want_up = auth_flag(flags, FLAG_WANT_UP)
                || auth_flag(flags, FLAG_ASCEND)
                || auth_flag(flags, FLAG_JUMP_DOWN);
            let want_down = auth_flag(flags, FLAG_WANT_DOWN)
                || auth_flag(flags, FLAG_DESCEND)
                || auth_flag(flags, FLAG_SNEAK_DOWN);
            let target_vy = if want_up {
                FLY_SPEED / 20.0
            } else if want_down {
                -FLY_SPEED / 20.0
            } else {
                0.0
            };
            vy += (target_vy - vy) * 0.5;
            self.fall_distance = 0.0;
        } else {
            let mut speed = if self.state.sneaking {
                SNEAK_SPEED
            } else if self.state.sprinting {
                SPRINT_SPEED
            } else {
                WALK_SPEED
            } / 20.0;
            // /effect speed|slowness + /attribute movement_speed scale
            self.sync_state();
            speed *= movement_attribute_value(&self.state) as f64
                / (MOVEMENT_ATTRIBUTE as f64
                    * if self.state.sprinting {
                        SPRINT_MULTIPLIER as f64
                    } else {
                        1.0
                    });
            let friction = (1.0 - crate::entities::DRAG)
                * if self.state.on_ground {
                    GROUND_FRICTION
                } else {
                    1.0
                };
            let accel = speed * (1.0 - friction);
            vx += dir_x * accel;
            vz += dir_z * accel;
            if auth_flag(flags, FLAG_START_JUMPING) && self.state.on_ground {
                let jump_boost = self
                    .effects
                    .get("jump_boost")
                    .map(|(a, _)| a + 1)
                    .unwrap_or(0);
                vy = crate::entities::JUMP_VELOCITY + 0.1 * jump_boost as f64;
                if self.state.sprinting {
                    vx += forward.0 * 0.2;
                    vz += forward.1 * 0.2;
                }
                self.state.on_ground = false;
            }
        }

        let height = if self.state.sneaking {
            SNEAK_HEIGHT
        } else {
            crate::entities::PLAYER_HEIGHT
        };
        let pos = self.state.position;
        let result = move_with_collision(
            world,
            self.dimension,
            [pos.0 as f64, pos.1 as f64, pos.2 as f64],
            [vx, vy, vz],
            height,
            crate::entities::PLAYER_WIDTH,
            true,
            crate::entities::STEP_HEIGHT,
            false,
        );
        let was_airborne = !self.state.on_ground;
        let new_pos = (
            result.position[0] as f32,
            result.position[1] as f32,
            result.position[2] as f32,
        );
        self.state.position = new_pos;
        if result.hit_x {
            vx = 0.0;
        }
        if result.hit_z {
            vz = 0.0;
        }
        if result.hit_down {
            if was_airborne && self.fall_distance > 0.0 {
                self.last_fall_damage = if matches!(self.state.gamemode, 0 | 2) {
                    ((self.fall_distance - 3.0).ceil() as i32).max(0)
                } else {
                    0
                };
            }
            self.fall_distance = 0.0;
            vy = 0.0;
            self.state.on_ground = true;
        } else if result.hit_up {
            vy = 0.0;
            self.state.on_ground = false;
        } else {
            self.state.on_ground = self.on_ground_at(world, new_pos) && vy <= 0.0;
            if self.state.on_ground {
                vy = 0.0;
                self.fall_distance = 0.0;
            }
        }
        if !flying {
            if vy < 0.0 {
                self.fall_distance += -vy as f32;
            }
            vy = if !self.state.on_ground {
                crate::entities::TERMINAL_VELOCITY
                    .max((vy - crate::entities::GRAVITY) * (1.0 - crate::entities::DRAG))
            } else {
                vy
            };
            let friction = (1.0 - crate::entities::DRAG)
                * if self.state.on_ground {
                    GROUND_FRICTION
                } else {
                    1.0
                };
            vx *= friction;
            vz *= friction;
        }
        self.state.velocity = (vx as f32, vy as f32, vz as f32);
        self.state.position
    }
}

/// Python `_aabb_collides` (feet at x,y,z).
pub fn aabb_collides(world: &dyn BlockAccess, dim: i32, x: f64, y: f64,
                     z: f64, height: f64, width: f64) -> bool {
    let half = width / 2.0;
    for bx in (x - half).floor() as i32..=(x + half).floor() as i32 {
        for by in y.floor() as i32..=(y + height).floor() as i32 {
            for bz in (z - half).floor() as i32..=(z + half).floor() as i32 {
                if world.is_solid(bx, by, bz, dim) {
                    let eps = 0.001;
                    if bx as f64 + 1.0 > x - half + eps
                        && (bx as f64) < x + half - eps
                        && by as f64 + 1.0 > y + eps
                        && (by as f64) < y + height - eps
                        && bz as f64 + 1.0 > z - half + eps
                        && (bz as f64) < z + half - eps
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}
