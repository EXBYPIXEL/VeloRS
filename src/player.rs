//! Per-session player state (Python `Session` game fields) plus the
//! server-side movement physics (`physics_step`).
//!
//! A `Player` lives on the dedicated tick thread; its RakNet
//! `Connection` lives in a per-session tokio task. The two talk over
//! bounded flume queues: game packets in, [`Outbound`] batches out.

use crate::commands::EntityRef;
use crate::entities::{move_with_collision, BlockAccess, PlayerView};
use crate::inventory::gameplay as gm;
use crate::inventory::{damage_profile, Inventory, SlotRef};
use crate::packets::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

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
    /// Highest feet-Y since leaving the ground (peak-Y fall
    /// tracking; landing damage = peak - landing Y). This is the
    /// authoritative tracker: it is fed by `physics_step`, by
    /// `observe_authoritative_position` (accepted client position)
    /// and by `tick_survival`, so no single packet path can eat a
    /// fall the way the old silent `fall_distance = 0.0` resets did.
    pub fall_peak_y: Option<f32>,
    /// True while airborne for fall purposes (peak is live).
    pub fall_airborne: bool,
    /// Air supply in ticks, 300 max (15 s). Drowning damage at
    /// -20 (2 HP, reset to 0), refill +4/tick while breathing.
    pub air_ticks: i32,
    /// Fractional air debt so Respiration drains deterministically
    /// at 1/(level+1) per tick instead of a random roll.
    pub air_debt: f32,
    pub head_was_in_water: bool,
    /// Powder-snow freeze ticks (damage from 140, thaw -2/tick).
    pub freeze_ticks: i32,
    /// Hurt i-frames: ticks left + raw amount of the hit that
    /// opened the window (only the excess of a bigger hit lands).
    pub hurt_invuln_ticks: i32,
    pub last_hurt_amount: f64,
    /// Per-cause environment damage cooldowns (lava/cactus/...).
    pub env_cooldowns: HashMap<&'static str, i32>,
    /// Starvation timer, separate from `regen_timer` (sharing one
    /// timer let a full-health timer carry into an instant starve).
    pub starve_timer: i32,
    pub peaceful_timer: i32,
    /// Fast saturation-regen timer (10-tick cadence at full
    /// hunger with saturation), separate from the 80-tick
    /// hunger>=18 regen timer.
    pub saturation_regen_timer: i32,
    /// Last position charged for sprint/swim exhaustion distance.
    pub last_exhaustion_pos: Option<Vec3>,
    /// Weaker-but-longer effects hidden behind a stronger active
    /// one (vanilla merge); promoted when the active one expires.
    pub hidden_effects: HashMap<String, (i32, i64)>,
    /// When the shield was raised (5-tick / 250 ms raise delay).
    pub blocking_since: Option<Instant>,
    /// Which hand holds the raised shield.
    pub blocking_hand: Option<ShieldHand>,
    /// Sleeping state (bed rules in `tick_survival`/helpers).
    pub sleeping: bool,
    pub sleep_ticks: i32,
    pub bed_position: Option<BlockPos>,
    /// Ticks since last entering a bed / dying (phantom insomnia;
    /// phantoms may spawn from 72000 = 3 in-game days).
    pub time_since_rest_ticks: u64,
    /// Survival ticks run (effect cadence phase).
    pub vitals_tick: u64,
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
    /// 072 dimension-change stagger plan (packets::
    /// DimensionChangeStep): next step, its earliest time, the
    /// ChangeDimension instant (heavy-step spacing anchor) and
    /// the (dimension, position, respawn) target.
    pub dim_step: Option<crate::packets::DimensionChangeStep>,
    pub dim_next_at: Option<Instant>,
    pub dim_started_at: Option<Instant>,
    pub dim_target: Option<(i32, Vec3, bool)>,
    /// Elytra gliding (chest elytra + jump while airborne).
    pub gliding: bool,
    pub swimming: bool,
    pub crawling: bool,
    /// Bundle contents (per-player approximation: ItemStack has no
    /// NBT yet, so one bundle inventory per player; see notes).
    pub bundle_contents: Vec<ItemStack>,
    /// 072-wave2-A: sculk-shrieker warning level (W29), per player.
    pub shrieker_warning: crate::redstone::ShriekerWarning,
    /// 072-wave2-A: recipe-unlock set (W92). `recipes` above stays
    /// for command/selector compat; integrator mirrors unlocks
    /// into it (see PARALLEL_NOTES 072-wave2-A).
    pub recipe_unlocks: crate::crafting::RecipeUnlocks,
    /// Set when the tick thread should drop this session.
    pub drop_reason: Option<String>,
}

/// What `Player::apply_gamemode` cleaned up, so server.rs can send
/// the matching packets (dismount link, container close, metadata).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GamemodeTransition {
    pub from: i32,
    pub to: i32,
    pub was_riding: bool,
    pub was_sleeping: bool,
    pub was_blocking: bool,
    pub was_eating: bool,
    pub was_burning: bool,
    pub had_break_target: bool,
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
            fall_peak_y: None,
            fall_airborne: false,
            air_ticks: MAX_AIR_TICKS,
            air_debt: 0.0,
            head_was_in_water: false,
            freeze_ticks: 0,
            hurt_invuln_ticks: 0,
            last_hurt_amount: 0.0,
            env_cooldowns: HashMap::new(),
            starve_timer: 0,
            peaceful_timer: 0,
            saturation_regen_timer: 0,
            last_exhaustion_pos: None,
            hidden_effects: HashMap::new(),
            blocking_since: None,
            blocking_hand: None,
            sleeping: false,
            sleep_ticks: 0,
            bed_position: None,
            time_since_rest_ticks: 0,
            vitals_tick: 0,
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
            dim_step: None,
            dim_next_at: None,
            dim_started_at: None,
            dim_target: None,
            gliding: false,
            swimming: false,
            crawling: false,
            bundle_contents: Vec::new(),
            shrieker_warning: crate::redstone::ShriekerWarning::new(),
            recipe_unlocks: crate::crafting::RecipeUnlocks::new(),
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

    // -- 072 gamemode guards (gameplay::gamemode_rules is truth) --
    pub fn rules(&self) -> gm::GamemodeRules {
        gm::gamemode_rules(self.state.gamemode)
    }
    pub fn is_spectator(&self) -> bool {
        gm::is_spectator(self.state.gamemode)
    }
    pub fn is_creative(&self) -> bool {
        gm::is_creative(self.state.gamemode)
    }
    /// Melee a mob / vehicle / frame (the EXBY spectator bug).
    pub fn can_attack_mob(&self) -> bool {
        gm::can_attack_mob(self.state.gamemode, self.dead)
    }
    pub fn can_interact_block(&self) -> bool {
        gm::can_interact_block(self.state.gamemode, self.dead)
    }
    pub fn can_interact_entity(&self) -> bool {
        gm::can_interact_entity(self.state.gamemode, self.dead)
    }
    pub fn can_use_item(&self) -> bool {
        gm::can_use_item(self.state.gamemode, self.dead)
    }
    pub fn can_pickup_item(&self) -> bool {
        gm::can_pickup_item(self.state.gamemode, self.dead)
    }
    pub fn can_take_damage(&self, cause: &str) -> bool {
        !self.dead && gm::can_take_damage_cause(self.state.gamemode, cause)
    }

    /// Central gamemode switch (server::set_gamemode hook).
    /// Vanilla transition cleanup the old inline switch missed:
    /// spectator/creative extinguish + refill air, spectator wakes,
    /// stops eating/blocking/bow-draw, drops any block-break in
    /// progress and cannot stay riding (server sends the dismount
    /// link + closes any open container when `was_riding` /
    /// mode==3); survival/adventure lose flight; spectator flight
    /// is forced on; creative keeps its current flight toggle.
    /// Health/hunger/inventory are untouched (vanilla).
    pub fn apply_gamemode(&mut self, mode: i32) -> GamemodeTransition {
        let to = gm::normalize_gamemode(mode);
        let mut t = GamemodeTransition {
            from: self.state.gamemode,
            to,
            was_riding: self.riding.is_some(),
            was_sleeping: self.sleeping,
            was_blocking: self.blocking,
            was_eating: self.eating.is_some(),
            was_burning: self.fire_ticks > 0,
            had_break_target: self.break_target.is_some(),
        };
        self.state.gamemode = to;
        self.inv.gamemode = to;
        self.gamemode_set = true;
        let rules = self.rules();
        self.state.flying = if rules.forced_fly {
            true
        } else if rules.can_fly {
            self.state.flying
        } else {
            false
        };
        self.reset_fall_tracking();
        if !rules.takes_damage {
            self.extinguish();
            self.air_ticks = MAX_AIR_TICKS;
            self.air_debt = 0.0;
            self.freeze_ticks = 0;
        }
        if !rules.interact_block {
            // Spectator: no half-finished interactions survive.
            self.wake_up();
            self.clear_blocking();
            self.eating = None;
            self.bow_draw_tick = None;
            self.break_target = None;
            self.break_progress = 0.0;
            self.break_speed = 0.0;
            self.gliding = false;
            if t.was_riding {
                self.riding = None;
                self.vehicle_input = (0.0, 0.0);
            }
        }
        if !rules.break_block {
            // Adventure/spectator: cancel survival mining progress.
            self.break_target = None;
            self.break_progress = 0.0;
            self.break_speed = 0.0;
        }
        t.was_burning = t.was_burning && self.fire_ticks == 0;
        t
    }

    /// Mirror the authoritative inventory + effects into the
    /// packet-builder state. Call before building packets from `state`.
    pub fn sync_state(&mut self) {
        // 072-animations pose sync into PlayerState metadata.
        self.state.using_item = self.eating.is_some()
            || self.bow_draw_tick.is_some() || self.blocking;
        self.state.blocking = self.blocking;
        self.state.sleeping = self.sleeping;
        self.state.bed_position = if self.sleeping {
            self.bed_position
        } else {
            None
        };
        self.state.gliding = self.gliding;
        self.state.swimming = self.swimming;
        self.state.crawling = self.crawling;
        self.state.on_fire = self.fire_ticks > 0;
        self.state.riding = self.riding.is_some();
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
        if ticks <= 0 || !self.can_take_damage("in_fire")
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
        if self.is_spectator() {
            return false; // noclip: never grounded (072)
        }
        // Python on_ground_at: AABB shifted down 0.01 collides.
        aabb_collides(world, self.dimension, pos.0 as f64,
                      pos.1 as f64 - 0.01, pos.2 as f64,
                      crate::entities::PLAYER_HEIGHT,
                      crate::entities::PLAYER_WIDTH)
    }

    pub fn aabb_collides_at(&self, world: &dyn BlockAccess, pos: Vec3) -> bool {
        if self.is_spectator() {
            // 072: spectator passes through blocks; without this the
            // auth-input path rejected every noclip client position
            // and snapped the spectator back to the predicted spot.
            return false;
        }
        aabb_collides(world, self.dimension, pos.0 as f64, pos.1 as f64,
                      pos.2 as f64, crate::entities::PLAYER_HEIGHT,
                      crate::entities::PLAYER_WIDTH)
    }

}

// ---------------------------------------------------------------------------
// Player survival (0.7.0): fall peak-Y, air/drowning, suffocation,
// void, contact damage, hurt i-frames, exhaustion, hunger/starve,
// effects, shield, sleep. Pure state + events: `tick_survival`
// mutates vitals and returns damage/effect events for server.rs to
// route through `damage_player` (armor/EPF/totem/death stay there).
// ---------------------------------------------------------------------------

pub const MAX_AIR_TICKS: i32 = 300;
pub const FREEZE_DAMAGE_TICKS: i32 = 140;
pub const HURT_INVULN_TICKS: i32 = 10;
pub const SHIELD_RAISE_TICKS: u64 = 5;
pub const SLEEP_SKIP_TICKS: i32 = 101;
pub const INSOMNIA_TICKS: u64 = 72_000;
pub const EXHAUSTION_SPRINT_PER_M: f32 = 0.1;
pub const EXHAUSTION_SWIM_PER_M: f32 = 0.01;
pub const EXHAUSTION_JUMP: f32 = 0.05;
pub const EXHAUSTION_SPRINT_JUMP: f32 = 0.2;
pub const EXHAUSTION_ATTACK: f32 = 0.1;
pub const EXHAUSTION_BREAK_BLOCK: f32 = 0.005;
pub const EXHAUSTION_TAKE_DAMAGE: f32 = 0.1;
pub const EXHAUSTION_HEAL: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShieldHand {
    Main,
    Offhand,
}

/// Gamerule/config gates server.rs passes into `tick_survival`.
#[derive(Clone, Copy, Debug)]
pub struct SurvivalRules {
    pub natural_regeneration: bool,
    pub hunger_enabled: bool,
    pub fall_damage: bool,
    pub drowning_damage: bool,
    pub freeze_damage: bool,
    pub fire_damage: bool,
    pub do_insomnia: bool,
}

impl Default for SurvivalRules {
    fn default() -> Self {
        Self {
            natural_regeneration: true,
            hunger_enabled: true,
            fall_damage: true,
            drowning_damage: true,
            freeze_damage: true,
            fire_damage: true,
            do_insomnia: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SurvivalEvent {
    /// Route through `damage_player(amount, cause)`; ignite first
    /// when `ignite_ticks > 0` (lava/fire/campfire).
    Damage { amount: f64, cause: &'static str, ignite_ticks: i64 },
    /// An effect was granted internally (turtle helmet, wither
    /// rose): send the MobEffect packet.
    EffectGranted { name: &'static str, amplifier: i32, ticks: i64 },
    /// Effect expired; `promoted` is a hidden weaker effect that
    /// took its place (send remove + add packets accordingly).
    EffectExpired {
        name: String,
        promoted: Option<(i32, i64)>,
    },
    /// Sleeping >= 101 ticks: server checks the sleeping
    /// percentage and skips the night when it is met.
    SleepReady,
}

#[derive(Clone, Debug, Default)]
pub struct SurvivalTick {
    pub events: Vec<SurvivalEvent>,
    /// Health/hunger/saturation/exhaustion/sprinting changed:
    /// send SetHealth + UpdateAttributes.
    pub vitals_changed: bool,
    /// Air supply changed (bubbles): send the air attribute /
    /// metadata the client build expects.
    pub air_changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EffectOutcome {
    Applied,
    Extended,
    ReplacedStronger,
    StoredHidden,
    KeptExisting,
    Removed,
    /// Instant Health healed this much (already applied).
    InstantHeal(f32),
    /// Instant Damage: server routes this through damage_player
    /// with cause "magic".
    InstantDamage(f64),
}

fn short_block(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

pub fn is_water_block(name: &str) -> bool {
    matches!(short_block(name), "water" | "flowing_water" | "bubble_column")
}
pub fn is_lava_block(name: &str) -> bool {
    matches!(short_block(name), "lava" | "flowing_lava")
}

/// Blocks that reset fall distance on contact (no fall damage).
pub fn is_fall_reset_block(name: &str) -> bool {
    matches!(
        short_block(name),
        "water" | "flowing_water" | "bubble_column" | "lava"
            | "flowing_lava" | "cobweb" | "scaffolding" | "powder_snow"
            | "sweet_berry_bush" | "ladder" | "vine" | "cave_vines"
            | "cave_vines_body_with_berries"
            | "cave_vines_head_with_berries" | "twisting_vines"
            | "weeping_vines" | "slime_block"
    )
}

/// Raw fall damage before armor/EPF: `ceil(dist - 3 - jump_boost)`,
/// hay/honey keep 20%, bed halves the distance, slow falling and
/// fall-reset landings negate. Sneaking on slime still negates
/// (it only cancels the bounce).
pub fn fall_damage_amount(
    fall_distance: f32,
    landing_block: Option<&str>,
    jump_boost_level: i32,
    slow_falling: bool,
    _sneaking: bool,
) -> i32 {
    if slow_falling || fall_distance <= 0.0 {
        return 0;
    }
    let landing = landing_block.map(short_block).unwrap_or("");
    if is_fall_reset_block(landing) {
        return 0;
    }
    let mut dist = fall_distance as f64;
    let mut multiplier = 1.0;
    let mut safe = 3.0;
    match landing {
        "hay_block" | "honey_block" => multiplier = 0.2,
        "bed" => dist *= 0.5,
        // Stalagmite: twice the damage and no 3-block safe fall
        // (vanilla pointed dripstone fall).
        "pointed_dripstone" => {
            multiplier = 2.0;
            safe = 0.0;
        }
        _ => {}
    }
    let raw = (dist - safe - jump_boost_level.max(0) as f64) * multiplier;
    if raw <= 0.0 {
        0
    } else {
        // Epsilon: an exact 4.0-block fall must deal 1, not 2 from
        // float dust on the peak/landing Y values.
        (raw - 1e-4).ceil() as i32
    }
}

/// Health floor starvation stops at, by difficulty
/// (0 peaceful, 1 easy, 2 normal, 3 hard).
pub fn starvation_floor(difficulty: i32) -> f32 {
    match difficulty {
        1 => 10.0,
        2 => 1.0,
        _ => 0.0,
    }
}

/// Y below which void damage ticks (64 below the dimension floor:
/// overworld floor -64, nether/end floor 0).
pub fn dimension_void_y(dimension: i32) -> f32 {
    if dimension == 0 { -128.0 } else { -64.0 }
}

/// Full opaque cubes suffocate (plus slime); partial/transparent
/// blocks do not. Name-based approximation of the vanilla
/// `suffocating` block property.
pub fn is_suffocating_block(name: &str) -> bool {
    let s = short_block(name);
    if s == "slime_block" {
        return true;
    }
    if matches!(
        s,
        "air" | "cave_air" | "void_air" | "water" | "flowing_water"
            | "lava" | "flowing_lava" | "fire" | "soul_fire"
            | "bubble_column" | "powder_snow" | "cobweb" | "scaffolding"
            | "honey_block" | "glass" | "tinted_glass" | "ice"
            | "frosted_ice" | "barrier" | "light_block" | "bed"
            | "chest" | "trapped_chest" | "ender_chest" | "barrel"
            | "cake" | "cactus" | "sweet_berry_bush" | "wither_rose"
    ) {
        return false;
    }
    !s.ends_with("_slab")
        && !s.ends_with("_stairs")
        && !s.ends_with("_fence")
        && !s.ends_with("_fence_gate")
        && !s.ends_with("_wall")
        && !s.ends_with("_door")
        && !s.ends_with("_trapdoor")
        && !s.ends_with("_pane")
        && !s.ends_with("_leaves")
        && !s.ends_with("_glass")
        && !s.ends_with("_bed")
        && !s.ends_with("_sign")
        && !s.ends_with("_banner")
        && !s.ends_with("_carpet")
        && !s.ends_with("_rail")
        && !s.contains("torch")
        && !s.contains("lantern")
        && !s.contains("bars")
        && !s.contains("chain")
}

/// Sleep window: night (12541..=23458) or thunder at any time.
pub fn can_sleep_at_time(time_of_day: i32, thunder: bool) -> bool {
    thunder || (12541..=23458).contains(&time_of_day.rem_euclid(24000))
}

/// Sleepers needed to skip the night under
/// `playersSleepingPercentage` (0..=100, default 100): the
/// percentage of eligible (overworld, non-spectator) players,
/// rounded up, never fewer than one.
pub fn required_sleepers(eligible: usize, percentage: i32) -> usize {
    if eligible == 0 {
        return 0;
    }
    let pct = percentage.clamp(0, 100) as usize;
    ((eligible * pct).div_ceil(100)).max(1).min(eligible)
}

/// Monsters block sleep within 8 blocks horizontally and 5
/// vertically of the bed.
pub fn monster_blocks_sleep(bed: BlockPos, mob: [f64; 3]) -> bool {
    let dx = (mob[0] - (bed.0 as f64 + 0.5)).abs();
    let dz = (mob[2] - (bed.2 as f64 + 0.5)).abs();
    let dy = (mob[1] - bed.1 as f64).abs();
    dx <= 8.0 && dz <= 8.0 && dy <= 5.0
}

/// Phantom insomnia: after 3 days (72000 ticks) without rest,
/// vanilla spawn attempts succeed with probability
/// `(time_since_rest - 72000) / time_since_rest`. 0 before that.
pub fn phantom_spawn_chance(time_since_rest_ticks: u64) -> f64 {
    if time_since_rest_ticks < INSOMNIA_TICKS {
        return 0.0;
    }
    let t = time_since_rest_ticks as f64;
    ((t - INSOMNIA_TICKS as f64) / t).clamp(0.0, 1.0)
}

/// XP dropped on death: `level * 7`, capped at 100, unless
/// keepInventory.
pub fn death_xp_drop(level: i32, keep_inventory: bool) -> i32 {
    if keep_inventory || level <= 0 {
        0
    } else {
        (level * 7).min(100)
    }
}

/// Candidate wake positions around a bed (feet cell), vanilla
/// preference order: sides, diagonals, then on top of the bed.
/// Coordinator picks the first unobstructed (feet+head clear,
/// floor solid or the bed itself).
pub fn sleep_wake_candidates(bed: BlockPos) -> Vec<BlockPos> {
    let (x, y, z) = bed;
    vec![
        (x + 1, y, z), (x - 1, y, z), (x, y, z + 1), (x, y, z - 1),
        (x + 1, y, z + 1), (x + 1, y, z - 1),
        (x - 1, y, z + 1), (x - 1, y, z - 1),
        (x, y + 1, z),
    ]
}

/// First unobstructed wake candidate, or `None` when every side
/// is blocked (coordinator then wakes on the bed, as vanilla).
pub fn sleep_wake_position(
    bed: BlockPos,
    blocked: &dyn Fn(BlockPos) -> bool,
) -> Option<BlockPos> {
    sleep_wake_candidates(bed).into_iter().find(|p| !blocked(*p))
}

impl Player {
    pub fn effect_level(&self, name: &str) -> i32 {
        self.effects.get(name).map(|(a, _)| a + 1).unwrap_or(0)
    }
    pub fn has_effect(&self, name: &str) -> bool {
        self.effects.contains_key(name)
    }
    pub fn max_health(&self) -> f32 {
        self.state.attr_overrides.get("max_health").copied().unwrap_or(20.0)
            + 4.0 * self.effect_level("health_boost") as f32
    }
    /// Heal up to max health; returns the amount actually healed.
    pub fn heal(&mut self, amount: f32) -> f32 {
        if amount <= 0.0 || self.dead {
            return 0.0;
        }
        let before = self.state.health;
        self.state.health = (before + amount).min(self.max_health());
        self.state.health - before
    }
    fn clamp_health_to_max(&mut self) {
        let max = self.max_health();
        if self.state.health > max {
            self.state.health = max;
        }
    }

    /// Vanilla effect merge: stronger replaces (weaker-but-longer
    /// goes hidden), equal amplifier extends, weaker-but-longer is
    /// stored hidden and promoted on expiry. Instant health/damage
    /// apply immediately instead of being stored.
    pub fn apply_effect(
        &mut self,
        name: &str,
        amplifier: i32,
        ticks: i64,
    ) -> EffectOutcome {
        let amplifier = amplifier.max(0);
        match name {
            "instant_health" => {
                return EffectOutcome::InstantHeal(
                    self.heal(4.0 * (amplifier + 1) as f32));
            }
            "instant_damage" => {
                return EffectOutcome::InstantDamage(
                    6.0 * (amplifier + 1) as f64);
            }
            _ => {}
        }
        if ticks <= 0 {
            return if self.remove_effect(name).is_some() {
                EffectOutcome::Removed
            } else {
                EffectOutcome::KeptExisting
            };
        }
        let grant_absorption = |p: &mut Player| {
            if name == "absorption" {
                p.absorption = crate::inventory::items::grant_absorption(
                    p.absorption, amplifier);
            }
        };
        match self.effects.get(name).copied() {
            None => {
                self.effects.insert(name.to_string(), (amplifier, ticks));
                grant_absorption(self);
                EffectOutcome::Applied
            }
            Some((cur_amp, cur_ticks)) if amplifier > cur_amp => {
                if cur_ticks > ticks {
                    self.hidden_effects
                        .insert(name.to_string(), (cur_amp, cur_ticks));
                } else {
                    self.hidden_effects.remove(name);
                }
                self.effects.insert(name.to_string(), (amplifier, ticks));
                grant_absorption(self);
                EffectOutcome::ReplacedStronger
            }
            Some((cur_amp, cur_ticks)) if amplifier == cur_amp => {
                grant_absorption(self);
                if ticks > cur_ticks {
                    self.effects.insert(name.to_string(), (amplifier, ticks));
                    EffectOutcome::Extended
                } else {
                    EffectOutcome::KeptExisting
                }
            }
            Some((_, cur_ticks)) => {
                if ticks > cur_ticks {
                    let hidden = self.hidden_effects.get(name).copied();
                    if hidden.map(|(_, t)| ticks > t).unwrap_or(true) {
                        self.hidden_effects
                            .insert(name.to_string(), (amplifier, ticks));
                    }
                    EffectOutcome::StoredHidden
                } else {
                    EffectOutcome::KeptExisting
                }
            }
        }
    }

    /// Remove an effect, promoting any hidden weaker one.
    /// Returns (removed, promoted).
    pub fn remove_effect(
        &mut self,
        name: &str,
    ) -> Option<((i32, i64), Option<(i32, i64)>)> {
        let removed = self.effects.remove(name)?;
        let promoted = self.hidden_effects.remove(name);
        if let Some((amp, ticks)) = promoted {
            self.effects.insert(name.to_string(), (amp, ticks));
            if name == "absorption" {
                self.absorption = crate::inventory::items::grant_absorption(
                    self.absorption, amp);
            }
        } else if name == "absorption" {
            self.absorption = 0.0;
        }
        if name == "health_boost" {
            self.clamp_health_to_max();
        }
        Some((removed, promoted))
    }

    /// Clear every effect (milk). Returns the names that were
    /// active, so the server can send MobEffect-remove packets.
    pub fn clear_effects(&mut self) -> Vec<String> {
        let names: Vec<String> = self.effects.keys().cloned().collect();
        self.effects.clear();
        self.hidden_effects.clear();
        self.absorption = 0.0;
        self.clamp_health_to_max();
        names
    }

    /// Add exhaustion (survival/adventure only).
    pub fn add_exhaustion(&mut self, amount: f32) {
        if self.rules().hunger_drains && amount > 0.0 {
            self.state.exhaustion += amount;
        }
    }
    pub fn note_jump(&mut self, sprinting: bool) {
        self.add_exhaustion(if sprinting {
            EXHAUSTION_SPRINT_JUMP
        } else {
            EXHAUSTION_JUMP
        });
    }
    pub fn note_attack_landed(&mut self) {
        self.add_exhaustion(EXHAUSTION_ATTACK);
    }
    pub fn note_block_broken(&mut self) {
        self.add_exhaustion(EXHAUSTION_BREAK_BLOCK);
    }
    /// Taking armor-reducible damage costs 0.1 exhaustion.
    pub fn note_damage_taken(&mut self, cause: &str) {
        if damage_profile(cause).exhaustion_applies {
            self.add_exhaustion(EXHAUSTION_TAKE_DAMAGE);
        }
    }

    /// Vanilla sprint gate: hunger above 6, not blind, not blocking.
    pub fn can_sprint(&self) -> bool {
        !self.rules().hunger_drains
            || (self.state.hunger > 6.0
                && !self.has_effect("blindness")
                && !self.blocking)
    }
    pub fn effective_sprinting(&self) -> bool {
        self.state.sprinting && self.can_sprint()
    }

    /// Raise/lower the shield, recording hand + raise time.
    pub fn set_blocking(&mut self, hand: ShieldHand) {
        if !self.blocking || self.blocking_hand != Some(hand) {
            self.blocking_since = Some(Instant::now());
        }
        self.blocking = true;
        self.blocking_hand = Some(hand);
    }
    pub fn clear_blocking(&mut self) {
        self.blocking = false;
        self.blocking_since = None;
        self.blocking_hand = None;
    }
    /// Shield is up, the 5-tick raise delay passed, and the shield
    /// is still in the recorded hand. Direct `blocking = true`
    /// assignment (old server code) counts as already raised.
    pub fn shield_ready(&self) -> bool {
        if !self.blocking {
            return false;
        }
        if let Some(since) = self.blocking_since {
            if since.elapsed()
                < Duration::from_millis(SHIELD_RAISE_TICKS * 50)
            {
                return false;
            }
        }
        self.shield_slot().is_some()
    }
    pub fn shield_slot(&self) -> Option<SlotRef> {
        match self.blocking_hand {
            Some(ShieldHand::Main) => {
                let slot = SlotRef::Inventory(self.selected_slot());
                (self.inv.get_ref(slot).map(|s| s.name.as_str())
                    == Some("minecraft:shield"))
                .then_some(slot)
            }
            Some(ShieldHand::Offhand) => {
                (self.inv.offhand.first().and_then(|s| s.as_ref())
                    .map(|s| s.name.as_str()) == Some("minecraft:shield"))
                .then_some(SlotRef::Offhand)
            }
            None => self.inv.shield_slot(),
        }
    }
    fn selected_slot(&self) -> usize {
        self.inv.selected_slot % 9
    }
    /// Some(shield slot) when this attack is blocked: blockable
    /// cause, shield ready, attacker in the frontal 180-degree arc
    /// (unknown attacker position counts as frontal, e.g. an
    /// explosion centre the caller did not pass), not piercing.
    pub fn shield_blocks_attack(
        &self,
        cause: &str,
        attacker_pos: Option<[f64; 3]>,
        piercing: bool,
    ) -> Option<SlotRef> {
        if !self.rules().takes_damage
            || piercing || !damage_profile(cause).shield_blockable {
            return None;
        }
        let slot = self.shield_slot()?;
        if !self.shield_ready() {
            return None;
        }
        if let Some(from) = attacker_pos {
            let look = self.look_vector();
            let dx = from[0] - self.state.position.0 as f64;
            let dz = from[2] - self.state.position.2 as f64;
            let len = (dx * dx + dz * dz).sqrt();
            if len > 1e-6 && (look.0 * dx + look.2 * dz) / len < 0.0 {
                return None; // behind the shield arc
            }
        }
        Some(slot)
    }

    /// Hurt i-frames: within 10 ticks of a hit, only the excess of
    /// a strictly bigger raw hit lands. Returns the raw amount to
    /// feed into armor reduction (0 = fully absorbed by i-frames).
    /// Void/starve bypass and do not open a window.
    pub fn hurt_frame_filter(&mut self, amount: f64, cause: &str) -> f64 {
        if amount <= 0.0 {
            return 0.0;
        }
        if !damage_profile(cause).hurt_frames_apply {
            return amount;
        }
        if self.hurt_invuln_ticks > 0 {
            if amount <= self.last_hurt_amount {
                return 0.0;
            }
            let excess = amount - self.last_hurt_amount;
            self.last_hurt_amount = amount;
            self.hurt_invuln_ticks = HURT_INVULN_TICKS;
            excess
        } else {
            self.last_hurt_amount = amount;
            self.hurt_invuln_ticks = HURT_INVULN_TICKS;
            amount
        }
    }

    pub fn reset_fall_tracking(&mut self) {
        self.fall_peak_y = None;
        self.fall_airborne = false;
        self.fall_distance = 0.0;
    }
    /// Teleport/dimension change/respawn: no fall, no exhaustion
    /// distance charge across the jump, shield and sleep cleared.
    pub fn note_teleport(&mut self) {
        self.reset_fall_tracking();
        self.last_exhaustion_pos = None;
        self.clear_blocking();
        self.wake_up();
    }

    /// Feed one authoritative position sample (accepted client
    /// position, legacy MovePlayer, idle physics, or the survival
    /// tick). Tracks peak-Y while airborne; on the grounded
    /// transition queues landing damage into `last_fall_damage`
    /// and returns the amount queued by this sample.
    pub fn observe_authoritative_position(
        &mut self,
        world: &dyn BlockAccess,
        pos: Vec3,
        on_ground: bool,
    ) -> i32 {
        if self.dead
            || matches!(self.state.gamemode, 1 | 3)
            || self.state.flying
            || self.gliding
            || self.riding.is_some()
            || self.has_effect("slow_falling")
            || self.has_effect("levitation")
        {
            self.reset_fall_tracking();
            return 0;
        }
        let feet = (
            pos.0.floor() as i32,
            pos.1.floor() as i32,
            pos.2.floor() as i32,
        );
        let feet_block = world.block_name(feet.0, feet.1, feet.2, self.dimension);
        let head_block =
            world.block_name(feet.0, feet.1 + 1, feet.2, self.dimension);
        if is_fall_reset_block(&feet_block) || is_fall_reset_block(&head_block)
        {
            // Water/cobweb/ladder/...: fall distance resets here.
            self.fall_peak_y = Some(pos.1);
            self.fall_airborne = !on_ground;
            self.fall_distance = 0.0;
            return 0;
        }
        if on_ground {
            let mut queued = 0;
            if self.fall_airborne {
                if let Some(peak) = self.fall_peak_y {
                    let dist = peak - pos.1;
                    let below = world.block_name(
                        feet.0, feet.1 - 1, feet.2, self.dimension);
                    // Landing surface is the block below the feet,
                    // or the feet cell itself for beds/hay slabs
                    // the player ends up standing in.
                    let landing = if matches!(
                        short_block(&below),
                        "hay_block" | "honey_block" | "bed" | "slime_block"
                        | "pointed_dripstone"
                    ) {
                        below.as_ref()
                    } else if matches!(
                        short_block(&feet_block),
                        "hay_block" | "honey_block" | "bed" | "slime_block"
                        | "pointed_dripstone"
                    ) {
                        feet_block.as_ref()
                    } else {
                        below.as_ref()
                    };
                    queued = fall_damage_amount(
                        dist,
                        Some(landing),
                        self.effect_level("jump_boost"),
                        false,
                        self.state.sneaking,
                    );
                    if queued > 0 {
                        self.last_fall_damage += queued;
                    }
                }
            }
            self.fall_peak_y = Some(pos.1);
            self.fall_airborne = false;
            self.fall_distance = 0.0;
            queued
        } else {
            let peak = self.fall_peak_y.unwrap_or(pos.1).max(pos.1);
            self.fall_peak_y = Some(peak);
            self.fall_airborne = true;
            self.fall_distance = (peak - pos.1).max(0.0);
            0
        }
    }

    /// Enter a bed: sleeping state + insomnia reset. Spawnpoint
    /// setting stays with the server (bed validation there).
    pub fn begin_sleep(&mut self, bed: BlockPos) {
        if !self.rules().can_sleep {
            return; // spectator cannot use a bed (072)
        }
        self.sleeping = true;
        self.sleep_ticks = 0;
        self.bed_position = Some(bed);
        self.time_since_rest_ticks = 0;
        self.clear_blocking();
    }
    /// Leave the bed (damage, morning, teleport, death).
    /// Returns true when the player was sleeping.
    pub fn wake_up(&mut self) -> bool {
        let was = self.sleeping;
        self.sleeping = false;
        self.sleep_ticks = 0;
        self.bed_position = None;
        was
    }

    /// Mining-speed multiplier from haste/fatigue/aqua affinity
    /// for the block-break path (base tool speed is the caller's).
    pub fn mining_speed_multiplier(
        &self,
        head_in_water: bool,
        on_ground: bool,
    ) -> f64 {
        let mut mult = 1.0 + 0.2 * self.effect_level("haste") as f64;
        let fatigue = self.effect_level("mining_fatigue");
        if fatigue > 0 {
            mult *= 0.3f64.powi(fatigue.min(4));
        }
        if head_in_water
            && self.inv.armor_enchant_level(0, "aqua_affinity") == 0
        {
            mult /= 5.0;
        }
        if !on_ground {
            mult /= 5.0;
        }
        mult
    }

    /// Critical-hit conditions beyond falling: not sprinting,
    /// blind, slow-falling, levitating, swimming or climbing
    /// (caller reports the medium).
    pub fn can_critical_hit(&self, in_water_or_climbing: bool) -> bool {
        !self.state.on_ground
            && self.state.velocity.1 < 0.0
            && !self.state.sprinting
            && !in_water_or_climbing
            && !self.has_effect("blindness")
            && !self.has_effect("slow_falling")
            && !self.has_effect("levitation")
            && self.riding.is_none()
    }

    /// Knockback resistance: netherite pieces 0.1 each plus any
    /// attribute override, clamped 0..1.
    pub fn knockback_resistance(&self) -> f64 {
        let pieces = self.inv.armor.iter().flatten()
            .filter(|s| s.name.contains("netherite_"))
            .count() as f64;
        let attr = self.state.attr_overrides
            .get("knockback_resistance").copied().unwrap_or(0.0) as f64;
        (pieces * 0.1 + attr).clamp(0.0, 1.0)
    }

    /// Death cleanup that does not depend on drops/respawn:
    /// wake, unblock, stop burning/falling, reset insomnia.
    pub fn on_death(&mut self) {
        self.wake_up();
        self.clear_blocking();
        self.reset_fall_tracking();
        self.fire_ticks = 0;
        self.time_since_rest_ticks = 0;
        self.hurt_invuln_ticks = 0;
        self.last_hurt_amount = 0.0;
    }

    /// Full survival reset for respawn. Returns cleared effect
    /// names for MobEffect-remove packets. XP/inventory handling
    /// (keepInventory, death drops) stays with the server.
    pub fn reset_survival_on_respawn(&mut self) -> Vec<String> {
        let cleared = self.clear_effects();
        self.state.health = self.max_health();
        self.state.hunger = 20.0;
        self.state.saturation = 5.0;
        self.state.exhaustion = 0.0;
        self.state.velocity = (0.0, 0.0, 0.0);
        self.absorption = 0.0;
        self.air_ticks = MAX_AIR_TICKS;
        self.air_debt = 0.0;
        self.freeze_ticks = 0;
        self.fire_ticks = 0;
        self.regen_timer = 0;
        self.starve_timer = 0;
        self.hurt_invuln_ticks = 0;
        self.last_hurt_amount = 0.0;
        self.env_cooldowns.clear();
        self.dead = false;
        self.note_teleport();
        cleared
    }

    fn env_ready(&mut self, cause: &'static str, interval: i32) -> bool {
        if self.env_cooldowns.get(cause).copied().unwrap_or(0) > 0 {
            return false;
        }
        self.env_cooldowns.insert(cause, interval);
        true
    }

    fn tick_effects_survival(&mut self, tick: &mut SurvivalTick) {
        let names: Vec<String> = self.effects.keys().cloned().collect();
        for name in names {
            let (amplifier, expired) = {
                let Some((amp, remaining)) = self.effects.get_mut(&name)
                else {
                    continue;
                };
                let amp = *amp;
                let mut expired = false;
                if *remaining > 0 {
                    *remaining -= 1;
                    expired = *remaining <= 0;
                }
                (amp, expired)
            };
            if expired {
                if let Some((_, promoted)) = self.remove_effect(&name) {
                    tick.events.push(SurvivalEvent::EffectExpired {
                        name: name.clone(),
                        promoted,
                    });
                    tick.vitals_changed = true;
                }
                continue;
            }
            if self.dead || matches!(self.state.gamemode, 1 | 3) {
                continue;
            }
            let level = amplifier + 1;
            let due = |interval: u64| {
                interval > 0 && self.vitals_tick % interval == 0
            };
            match name.as_str() {
                "regeneration" => {
                    if due((50u64 >> amplifier.min(6)).max(1))
                        && self.state.health > 0.0
                        && self.heal(1.0) > 0.0
                    {
                        tick.vitals_changed = true;
                    }
                }
                "poison" => {
                    if due((25u64 >> amplifier.min(6)).max(1))
                        && self.state.health > 1.0
                    {
                        self.state.health =
                            (self.state.health - 1.0).max(1.0);
                        tick.vitals_changed = true;
                    }
                }
                "fatal_poison" => {
                    if due((25u64 >> amplifier.min(6)).max(1)) {
                        tick.events.push(SurvivalEvent::Damage {
                            amount: 1.0,
                            cause: "fatal_poison",
                            ignite_ticks: 0,
                        });
                    }
                }
                "wither" => {
                    if due((40u64 >> amplifier.min(6)).max(1)) {
                        tick.events.push(SurvivalEvent::Damage {
                            amount: 1.0,
                            cause: "wither",
                            ignite_ticks: 0,
                        });
                    }
                }
                "hunger" => {
                    self.state.exhaustion += 0.005 * level as f32;
                }
                "saturation" => {
                    if due(20) {
                        self.state.hunger =
                            (self.state.hunger + level as f32).min(20.0);
                        self.state.saturation = (self.state.saturation
                            + 2.0 * level as f32)
                            .min(self.state.hunger);
                        tick.vitals_changed = true;
                    }
                }
                "levitation" => {
                    self.state.velocity.1 = 0.05 * level as f32;
                    self.reset_fall_tracking();
                }
                _ => {}
            }
        }
    }

    /// One survival tick. Call once per server tick per spawned
    /// player, replacing `tick_vitals` + `tick_effects`; contact /
    /// drowning / suffocation / void / freeze / fall damage come
    /// back as events for `damage_player`. Fire burn ticks stay in
    /// the server fire path (ignite events feed it).
    pub fn tick_survival(
        &mut self,
        world: &dyn BlockAccess,
        difficulty: i32,
        rules: SurvivalRules,
    ) -> SurvivalTick {
        let mut tick = SurvivalTick::default();
        self.vitals_tick += 1;
        if self.hurt_invuln_ticks > 0 {
            self.hurt_invuln_ticks -= 1;
            if self.hurt_invuln_ticks == 0 {
                self.last_hurt_amount = 0.0;
            }
        }
        for cd in self.env_cooldowns.values_mut() {
            *cd = (*cd - 1).max(0);
        }
        if !self.spawned {
            return tick;
        }
        // Sleep / insomnia bookkeeping runs in every gamemode.
        if self.sleeping {
            self.sleep_ticks += 1;
            self.time_since_rest_ticks = 0;
            if self.sleep_ticks >= SLEEP_SKIP_TICKS {
                tick.events.push(SurvivalEvent::SleepReady);
            }
        } else if rules.do_insomnia {
            self.time_since_rest_ticks += 1;
        }
        self.tick_effects_survival(&mut tick);
        if self.dead {
            return tick;
        }
        if !self.rules().takes_damage {
            // Creative/spectator: no hunger/fall/fire/drown, air
            // stays full — but the void still kills (vanilla).
            // The old early return here meant creative/spectator
            // could fall forever below the world.
            if self.air_ticks != MAX_AIR_TICKS {
                self.air_ticks = MAX_AIR_TICKS;
                tick.air_changed = true;
            }
            self.freeze_ticks = 0;
            self.reset_fall_tracking();
            if self.state.position.1 < dimension_void_y(self.dimension)
                && self.env_ready("void", 10)
            {
                tick.events.push(SurvivalEvent::Damage {
                    amount: 4.0,
                    cause: "void",
                    ignite_ticks: 0,
                });
            }
            return tick;
        }

        let pos = self.state.position;
        let feet = (
            pos.0.floor() as i32,
            pos.1.floor() as i32,
            pos.2.floor() as i32,
        );
        let dim = self.dimension;
        let block = |x: i32, y: i32, z: i32| world.block_name(x, y, z, dim);
        let feet_block = block(feet.0, feet.1, feet.2);
        let head_block = block(feet.0, feet.1 + 1, feet.2);
        let below_block = block(feet.0, feet.1 - 1, feet.2);
        let eye_y = pos.1 + EYE_HEIGHT;
        let eye_cell = (feet.0, eye_y.floor() as i32, feet.2);
        let eye_block = block(eye_cell.0, eye_cell.1, eye_cell.2);
        let head_in_water = is_water_block(&eye_block);
        let head_in_lava = is_lava_block(&eye_block);
        let body_in_water =
            is_water_block(&feet_block) || is_water_block(&head_block);
        let body_in_lava =
            is_lava_block(&feet_block) || is_lava_block(&head_block);
        let fire_resistant = self.has_effect("fire_resistance");

        // Fall: authoritative-position sample (catches idle and
        // client-landing paths physics_step missed). Queued fall
        // damage from physics_step is drained here too, so the
        // idle path can no longer drop it.
        self.observe_authoritative_position(world, pos, self.state.on_ground);
        let fall = std::mem::take(&mut self.last_fall_damage);
        if fall > 0 && rules.fall_damage {
            tick.events.push(SurvivalEvent::Damage {
                amount: fall as f64,
                cause: "fall",
                ignite_ticks: 0,
            });
        }

        // Turtle helmet: 10 s Water Breathing on entering water.
        if head_in_water && !self.head_was_in_water
            && self.inv.wearing_turtle_helmet()
            && !self.has_effect("water_breathing")
            && !self.has_effect("conduit_power")
        {
            self.apply_effect("water_breathing", 0, 200);
            tick.events.push(SurvivalEvent::EffectGranted {
                name: "water_breathing",
                amplifier: 0,
                ticks: 200,
            });
        }
        self.head_was_in_water = head_in_water;

        // Air / drowning / suffocation. Bedrock: Water Breathing
        // also prevents suffocation; the oxygen bar drains in
        // water, lava and suffocating blocks alike.
        let suffocating = is_suffocating_block(&eye_block)
            && world.is_solid(eye_cell.0, eye_cell.1, eye_cell.2, dim);
        let can_breathe = self.has_effect("water_breathing")
            || self.has_effect("conduit_power");
        let air_before = self.air_ticks;
        if can_breathe || (!head_in_water && !head_in_lava && !suffocating) {
            self.air_ticks = (self.air_ticks + 4).min(MAX_AIR_TICKS);
            self.air_debt = 0.0;
        } else {
            let respiration = self.inv.respiration_level().max(0);
            self.air_debt += 1.0 / (respiration + 1) as f32;
            while self.air_debt >= 1.0 {
                self.air_debt -= 1.0;
                self.air_ticks -= 1;
            }
            if suffocating && self.env_ready("suffocation", 10) {
                tick.events.push(SurvivalEvent::Damage {
                    amount: 1.0,
                    cause: "suffocation",
                    ignite_ticks: 0,
                });
            }
            if self.air_ticks <= -20 {
                self.air_ticks = 0;
                if (head_in_water || head_in_lava) && rules.drowning_damage {
                    tick.events.push(SurvivalEvent::Damage {
                        amount: 2.0,
                        cause: "drown",
                        ignite_ticks: 0,
                    });
                }
            }
            if !rules.drowning_damage {
                self.air_ticks = self.air_ticks.max(0);
            }
        }
        tick.air_changed = self.air_ticks != air_before;

        // Void.
        if pos.1 < dimension_void_y(dim) && self.env_ready("void", 10) {
            tick.events.push(SurvivalEvent::Damage {
                amount: 4.0,
                cause: "void",
                ignite_ticks: 0,
            });
        }

        // Contact damage (10-tick cadence each; hurt i-frames in
        // damage_player keep overlaps vanilla).
        if rules.fire_damage && !fire_resistant {
            if body_in_lava && self.env_ready("lava", 10) {
                tick.events.push(SurvivalEvent::Damage {
                    amount: 4.0,
                    cause: "lava",
                    ignite_ticks: 300,
                });
            } else if matches!(short_block(&feet_block), "fire" | "soul_fire")
                || matches!(short_block(&head_block), "fire" | "soul_fire")
            {
                if self.env_ready("fire", 10) {
                    tick.events.push(SurvivalEvent::Damage {
                        amount: 1.0,
                        cause: "in_fire",
                        ignite_ticks: 160,
                    });
                }
            }
            let campfire = [feet_block.as_ref(), below_block.as_ref()]
                .iter()
                .find_map(|b| match short_block(b) {
                    "campfire" => Some(1.0),
                    "soul_campfire" => Some(2.0),
                    _ => None,
                });
            if let Some(amount) = campfire {
                let cause = if amount > 1.0 { "soul_campfire" } else { "campfire" };
                if self.env_ready(cause, 10) {
                    tick.events.push(SurvivalEvent::Damage {
                        amount,
                        cause,
                        // Bedrock campfires keep burning after exit.
                        ignite_ticks: 160,
                    });
                }
            }
            if short_block(&below_block) == "magma_block"
                && self.state.on_ground
                && !self.state.sneaking
                && self.inv.armor_enchant_level(3, "frost_walker") == 0
                && self.env_ready("magma", 10)
            {
                tick.events.push(SurvivalEvent::Damage {
                    amount: 1.0,
                    cause: "magma",
                    ignite_ticks: 0,
                });
            }
        }
        // Cactus: AABB overlap with the inset cactus box.
        let mut cactus_touch = false;
        'cactus: for dy in 0..2 {
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let (cx, cy, cz) = (feet.0 + dx, feet.1 + dy, feet.2 + dz);
                    if short_block(&block(cx, cy, cz)) != "cactus" {
                        continue;
                    }
                    let inset = 0.0625f32;
                    let half = crate::entities::PLAYER_WIDTH as f32 / 2.0;
                    if pos.0 + half > cx as f32 + inset
                        && pos.0 - half < cx as f32 + 1.0 - inset
                        && pos.2 + half > cz as f32 + inset
                        && pos.2 - half < cz as f32 + 1.0 - inset
                        && pos.1 + crate::entities::PLAYER_HEIGHT as f32
                            > cy as f32
                        && pos.1 < cy as f32 + 1.0
                    {
                        cactus_touch = true;
                        break 'cactus;
                    }
                }
            }
        }
        if cactus_touch && self.env_ready("cactus", 10) {
            tick.events.push(SurvivalEvent::Damage {
                amount: 1.0,
                cause: "cactus",
                ignite_ticks: 0,
            });
        }
        // Sweet berry bush hurts while moving through it; wither
        // rose inflicts Wither I (2 s, refreshed on the cadence).
        let moved = self.last_exhaustion_pos
            .map(|p| {
                let dx = pos.0 - p.0;
                let dz = pos.2 - p.2;
                (dx * dx + dz * dz).sqrt()
            })
            .unwrap_or(0.0);
        let in_berry = matches!(short_block(&feet_block), "sweet_berry_bush")
            || matches!(short_block(&head_block), "sweet_berry_bush");
        if in_berry && moved > 0.001 && self.env_ready("sweet_berry_bush", 10)
        {
            tick.events.push(SurvivalEvent::Damage {
                amount: 1.0,
                cause: "sweet_berry_bush",
                ignite_ticks: 0,
            });
        }
        let in_wither_rose = matches!(short_block(&feet_block), "wither_rose")
            || matches!(short_block(&head_block), "wither_rose");
        if in_wither_rose && self.env_ready("wither_rose", 10) {
            self.apply_effect("wither", 0, 40);
            tick.events.push(SurvivalEvent::EffectGranted {
                name: "wither",
                amplifier: 0,
                ticks: 40,
            });
        }

        // Powder-snow freeze (leather boots prevent it).
        let in_powder_snow =
            matches!(short_block(&feet_block), "powder_snow")
                || matches!(short_block(&head_block), "powder_snow");
        if in_powder_snow && !self.inv.wearing_leather_boots() {
            self.freeze_ticks = (self.freeze_ticks + 1).min(300);
            if self.freeze_ticks >= FREEZE_DAMAGE_TICKS
                && rules.freeze_damage
                && self.env_ready("freeze", 40)
            {
                tick.events.push(SurvivalEvent::Damage {
                    amount: 1.0,
                    cause: "freeze",
                    ignite_ticks: 0,
                });
            }
        } else {
            self.freeze_ticks = (self.freeze_ticks - 2).max(0);
        }

        // Exhaustion by distance: sprint 0.1/m on ground, swim
        // 0.01/m in water. Teleport-sized jumps are not charged.
        if let Some(prev) = self.last_exhaustion_pos {
            let dx = pos.0 - prev.0;
            let dz = pos.2 - prev.2;
            let dist = (dx * dx + dz * dz).sqrt();
            if dist <= 2.0 && difficulty > 0 {
                if body_in_water {
                    self.add_exhaustion(EXHAUSTION_SWIM_PER_M * dist);
                } else if self.effective_sprinting() && self.state.on_ground {
                    self.add_exhaustion(EXHAUSTION_SPRINT_PER_M * dist);
                }
            }
        }
        self.last_exhaustion_pos = Some(pos);

        // Hunger / regeneration / starvation. Adventure drains
        // like survival; peaceful refills and heals instead.
        if rules.hunger_enabled && matches!(self.state.gamemode, 0 | 2) {
            if difficulty <= 0 {
                self.state.exhaustion = 0.0;
                self.peaceful_timer += 1;
                if self.peaceful_timer >= 10 {
                    self.peaceful_timer = 0;
                    if self.state.hunger < 20.0 {
                        self.state.hunger =
                            (self.state.hunger + 1.0).min(20.0);
                        self.state.saturation = (self.state.saturation + 1.0)
                            .min(self.state.hunger);
                        tick.vitals_changed = true;
                    }
                    if rules.natural_regeneration && self.heal(1.0) > 0.0 {
                        tick.vitals_changed = true;
                    }
                }
                self.regen_timer = 0;
                self.starve_timer = 0;
            } else {
                while self.state.exhaustion >= 4.0 {
                    self.state.exhaustion -= 4.0;
                    if self.state.saturation > 0.0 {
                        self.state.saturation =
                            (self.state.saturation - 1.0).max(0.0);
                    } else if self.state.hunger > 0.0 {
                        self.state.hunger =
                            (self.state.hunger - 1.0).max(0.0);
                    }
                    tick.vitals_changed = true;
                }
                // Bedrock regen (072-wiki): no Java saturation
                // fast-regen; slow 80-tick regen at hunger >= 18.
                if self.state.hunger >= 18.0
                    && self.state.health < self.max_health()
                    && rules.natural_regeneration
                {
                    self.regen_timer += 1;
                    if self.regen_timer >= 80 {
                        self.regen_timer = 0;
                        if self.heal(1.0) > 0.0 {
                            self.state.exhaustion += EXHAUSTION_HEAL;
                            tick.vitals_changed = true;
                        }
                    }
                } else {
                    self.regen_timer = 0;
                }
                if self.state.hunger <= 0.0 {
                    self.starve_timer += 1;
                    if self.starve_timer >= 80 {
                        self.starve_timer = 0;
                        let floor = starvation_floor(difficulty);
                        if self.state.health > floor {
                            tick.events.push(SurvivalEvent::Damage {
                                // Clamp: starvation never drops
                                // health below the difficulty floor.
                                amount: ((self.state.health - floor)
                                    .min(1.0)) as f64,
                                cause: "starve",
                                ignite_ticks: 0,
                            });
                        }
                    }
                } else {
                    self.starve_timer = 0;
                }
            }
            // Sprint gate: force-stop at hunger <= 6 / blindness.
            if self.state.sprinting && !self.can_sprint() {
                self.state.sprinting = false;
                tick.vitals_changed = true;
            }
        }
        tick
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
        // 072: honour flight only where the gamemode allows it
        // (a stale flying=true must not let survival/adventure fly).
        let flying = gm::flight_allowed(self.state.gamemode, self.state.flying);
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
            self.reset_fall_tracking();
        } else {
            let sprinting = self.effective_sprinting();
            let mut speed = if self.state.sneaking || self.blocking {
                // Blocking slows to a sneaking pace (Bedrock sneak-
                // block); sprint is gated by hunger/blindness.
                SNEAK_SPEED
            } else if sprinting {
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
                if sprinting {
                    vx += forward.0 * 0.2;
                    vz += forward.1 * 0.2;
                }
                self.note_jump(sprinting);
                self.state.on_ground = false;
            }
        }

        let height = if self.state.sneaking {
            SNEAK_HEIGHT
        } else {
            crate::entities::PLAYER_HEIGHT
        };
        let pos = self.state.position;
        if self.is_spectator() {
            // 072 noclip: integrate velocity with NO block collision
            // (creative flight still collides, below). Previously
            // spectator physics collided like survival, so the
            // server prediction fought the noclip client.
            let new_pos = (
                pos.0 + vx as f32,
                pos.1 + vy as f32,
                pos.2 + vz as f32,
            );
            self.state.position = new_pos;
            self.state.on_ground = false;
            self.state.velocity = (vx as f32, vy as f32, vz as f32);
            self.reset_fall_tracking();
            return self.state.position;
        }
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
        // Peak-Y fall tracking on every landing path. The old
        // else-branch silently zeroed fall_distance when the step
        // ended within 0.01 of the surface, eating the fall.
        let grounded = result.hit_down
            || (!result.hit_up && vy <= 0.0
                && self.on_ground_at(world, new_pos));
        self.state.on_ground = grounded;
        if grounded || result.hit_up {
            vy = 0.0;
        }
        self.observe_authoritative_position(world, new_pos, grounded);
        if !flying {
            vy = if !self.state.on_ground {
                let next = crate::entities::TERMINAL_VELOCITY
                    .max((vy - crate::entities::GRAVITY) * (1.0 - crate::entities::DRAG));
                if self.has_effect("slow_falling") {
                    // Slow Falling terminal velocity 0.125 b/t.
                    next.max(-0.125)
                } else {
                    next
                }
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

#[cfg(test)]
mod survival_tests {
    use super::*;
    use std::borrow::Cow;

    #[derive(Default)]
    struct FakeWorld {
        blocks: HashMap<(i32, i32, i32), String>,
    }
    impl FakeWorld {
        fn set(&mut self, x: i32, y: i32, z: i32, name: &str) {
            self.blocks.insert((x, y, z), name.to_string());
        }
        fn column(&mut self, name: &str) {
            for y in 60..=70 {
                self.set(0, y, 0, name);
            }
        }
    }
    impl BlockAccess for FakeWorld {
        fn block_name(&self, x: i32, y: i32, z: i32, _dim: i32) -> Cow<'_, str> {
            Cow::Owned(
                self.blocks.get(&(x, y, z)).cloned()
                    .unwrap_or_else(|| "minecraft:air".into()),
            )
        }
        fn surface_height(&self, _x: i32, _z: i32, _dim: i32) -> i32 {
            64
        }
    }

    fn player() -> Player {
        let (tx, _rx) = flume::bounded(16);
        let mut p = Player::new(
            "127.0.0.1:19132".parse().unwrap(),
            1,
            (0.5, 64.0, 0.5),
            0,
            false,
            8,
            tx,
        );
        p.spawned = true;
        p.state.on_ground = true;
        p
    }
    fn damages(tick: &SurvivalTick) -> Vec<(f64, &'static str)> {
        tick.events.iter().filter_map(|e| match e {
            SurvivalEvent::Damage { amount, cause, .. } => {
                Some((*amount, *cause))
            }
            _ => None,
        }).collect()
    }

    #[test]
    fn fall_peak_y_damage() {
        let world = FakeWorld::default();
        for (fall, want) in [(3.0, 0), (4.0, 1), (10.0, 7), (23.0, 20)] {
            let mut p = player();
            p.observe_authoritative_position(&world, (0.5, 64.0, 0.5), true);
            p.observe_authoritative_position(&world, (0.5, 64.0, 0.5), false);
            p.observe_authoritative_position(
                &world, (0.5, 64.0 - fall / 2.0, 0.5), false);
            let queued = p.observe_authoritative_position(
                &world, (0.5, 64.0 - fall, 0.5), true);
            assert_eq!(queued, want, "fall {fall}");
            assert_eq!(p.last_fall_damage, want);
            assert!(!p.fall_airborne);
        }
        // Landing modifiers.
        assert_eq!(fall_damage_amount(23.0, Some("minecraft:hay_block"), 0, false, false), 4);
        assert_eq!(fall_damage_amount(23.0, Some("minecraft:water"), 0, false, false), 0);
        assert_eq!(fall_damage_amount(23.0, Some("minecraft:slime_block"), 0, false, true), 0);
        assert_eq!(fall_damage_amount(10.0, Some("minecraft:stone"), 2, false, false), 5);
        assert_eq!(fall_damage_amount(50.0, Some("minecraft:stone"), 0, true, false), 0);
        // Water contact resets the peak mid-fall.
        let mut world = FakeWorld::default();
        world.column("minecraft:water");
        let mut p = player();
        p.observe_authoritative_position(&world, (0.5, 74.0, 0.5), false);
        // Entering water at y=64 resets the 10-block fall so far.
        p.observe_authoritative_position(&world, (0.5, 64.0, 0.5), false);
        assert_eq!(
            p.observe_authoritative_position(&world, (0.5, 63.0, 0.5), true),
            0);
    }

    #[test]
    fn physics_step_idle_fall_queues_damage() {
        // Regression: idle physics (no auth input) landing must
        // queue fall damage, and the near-surface landing step
        // must not silently reset it.
        let mut world = FakeWorld::default();
        for x in -2..=2 {
            for z in -2..=2 {
                world.set(x, 63, z, "minecraft:stone");
            }
        }
        let mut p = player();
        p.state.position = (0.5, 74.0, 0.5);
        p.state.on_ground = false;
        p.observe_authoritative_position(&world, (0.5, 74.0, 0.5), false);
        for _ in 0..100 {
            p.physics_step(&world, None);
            if p.state.on_ground {
                break;
            }
        }
        assert!(p.state.on_ground, "landed at {:?}", p.state.position);
        // 10-block fall onto stone at y=64: 7 damage.
        assert_eq!(p.last_fall_damage, 7);
        // tick_survival drains the queue as a fall event.
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(7.0, "fall")));
        assert_eq!(p.last_fall_damage, 0);
    }

    #[test]
    fn drowning_air_and_respiration() {
        let mut world = FakeWorld::default();
        world.column("minecraft:water");
        let mut p = player();
        p.state.position = (0.5, 63.5, 0.5);
        p.state.on_ground = false;
        p.air_ticks = -19;
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(2.0, "drown")));
        assert_eq!(p.air_ticks, 0);
        // Refill +4/tick out of water.
        let air = FakeWorld::default();
        p.state.position = (0.5, 64.0, 0.5);
        p.state.on_ground = true;
        p.tick_survival(&air, 2, SurvivalRules::default());
        assert_eq!(p.air_ticks, 4);
        // Respiration III drains at 1/4 rate.
        let helmet = ItemStack::new("minecraft:diamond_helmet", 1, 0);
        p.inv.enchantments.insert(
            helmet.stack_id, vec![("respiration".into(), 3)]);
        p.inv.armor[0] = Some(helmet);
        p.state.position = (0.5, 63.5, 0.5);
        p.state.on_ground = false;
        p.air_ticks = MAX_AIR_TICKS;
        for _ in 0..4 {
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert_eq!(p.air_ticks, MAX_AIR_TICKS - 1);
        // Water Breathing refills instead of draining.
        p.apply_effect("water_breathing", 0, 200);
        p.air_ticks = 100;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.air_ticks, 104);
    }

    #[test]
    fn suffocation_void_and_contact() {
        // Head inside stone: 1 damage on the 10-tick cadence.
        let mut world = FakeWorld::default();
        world.set(0, 65, 0, "minecraft:stone");
        let mut p = player();
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(1.0, "suffocation")));
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!damages(&tick).iter().any(|(_, c)| *c == "suffocation"));
        // Water Breathing prevents suffocation in Bedrock.
        let mut p = player();
        p.apply_effect("water_breathing", 0, 200);
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!damages(&tick).iter().any(|(_, c)| *c == "suffocation"));

        // Void below the end floor.
        let mut p = player();
        p.dimension = 2;
        p.state.position = (0.5, -65.0, 0.5);
        p.state.on_ground = false;
        let tick = p.tick_survival(
            &FakeWorld::default(), 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(4.0, "void")));

        // Lava 4 + ignite 300; magma 1 unless sneaking; campfire
        // 1 / soul 2; cactus 1.
        let mut world = FakeWorld::default();
        world.column("minecraft:lava");
        let mut p = player();
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(tick.events.iter().any(|e| matches!(e,
            SurvivalEvent::Damage { amount: 4.0, cause: "lava",
                ignite_ticks: 300 })));

        let mut world = FakeWorld::default();
        world.set(0, 63, 0, "minecraft:magma_block");
        let mut p = player();
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(1.0, "magma")));
        let mut p = player();
        p.state.sneaking = true;
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!damages(&tick).iter().any(|(_, c)| *c == "magma"));

        let mut world = FakeWorld::default();
        world.set(0, 63, 0, "minecraft:soul_campfire");
        let mut p = player();
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(2.0, "soul_campfire")));

        let mut world = FakeWorld::default();
        world.set(1, 64, 0, "minecraft:cactus");
        let mut p = player();
        p.state.position = (0.85, 64.0, 0.5);
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(1.0, "cactus")));
    }

    #[test]
    fn freeze_after_140_ticks_leather_boots_immune() {
        let mut world = FakeWorld::default();
        world.column("minecraft:powder_snow");
        let mut p = player();
        let mut froze = false;
        for _ in 0..145 {
            let tick = p.tick_survival(&world, 2, SurvivalRules::default());
            froze |= damages(&tick).contains(&(1.0, "freeze"));
        }
        assert!(froze);
        let mut p = player();
        p.inv.armor[3] =
            Some(ItemStack::new("minecraft:leather_boots", 1, 0));
        for _ in 0..145 {
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert_eq!(p.freeze_ticks, 0);
    }

    #[test]
    fn hurt_frames_excess_only() {
        let mut p = player();
        assert_eq!(p.hurt_frame_filter(5.0, "zombie"), 5.0);
        assert_eq!(p.hurt_frame_filter(3.0, "zombie"), 0.0);
        assert_eq!(p.hurt_frame_filter(8.0, "player"), 3.0);
        // Void/starve bypass and do not open a window.
        assert_eq!(p.hurt_frame_filter(4.0, "void"), 4.0);
        assert_eq!(p.hurt_frame_filter(1.0, "starve"), 1.0);
        for _ in 0..HURT_INVULN_TICKS {
            p.tick_survival(
                &FakeWorld::default(), 2, SurvivalRules::default());
        }
        assert_eq!(p.hurt_frame_filter(2.0, "zombie"), 2.0);
    }

    #[test]
    fn exhaustion_rates_and_starve_difficulty() {
        let world = FakeWorld::default();
        let mut p = player();
        p.state.sprinting = true;
        p.state.hunger = 20.0;
        p.state.saturation = 5.0;
        p.state.exhaustion = 0.0;
        // Sprint 10 m in 1 m steps: 0.1/m = 1.0 exhaustion.
        for i in 0..=10 {
            p.state.position = (0.5 + i as f32, 64.0, 0.5);
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert!((p.state.exhaustion - 1.0).abs() < 1e-4,
            "exhaustion {}", p.state.exhaustion);
        // Jump costs.
        let mut p = player();
        p.note_jump(false);
        p.note_jump(true);
        p.note_attack_landed();
        p.note_block_broken();
        assert!((p.state.exhaustion - 0.355).abs() < 1e-4);
        // Sprint gate at hunger 6.
        p.state.hunger = 6.0;
        p.state.sprinting = true;
        assert!(!p.can_sprint());
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!p.state.sprinting);

        // Starvation floors: easy 10, normal 1, hard kills.
        for (difficulty, health, want) in
            [(1, 11.0, true), (1, 10.0, false), (2, 2.0, true),
             (2, 1.0, false), (3, 1.0, true)]
        {
            let mut p = player();
            p.state.hunger = 0.0;
            p.state.saturation = 0.0;
            p.state.health = health;
            let mut starved = false;
            for _ in 0..80 {
                let tick = p.tick_survival(
                    &world, difficulty, SurvivalRules::default());
                starved |= damages(&tick).contains(&(1.0, "starve"));
            }
            assert_eq!(starved, want, "difficulty {difficulty} hp {health}");
        }
        // Adventure drains like survival; peaceful refills.
        let mut p = player();
        p.state.gamemode = 2;
        p.state.exhaustion = 4.0;
        p.state.saturation = 0.0;
        p.state.hunger = 10.0;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.state.hunger, 9.0);
        let mut p = player();
        p.state.hunger = 5.0;
        p.state.health = 10.0;
        for _ in 0..10 {
            p.tick_survival(&world, 0, SurvivalRules::default());
        }
        assert_eq!(p.state.hunger, 6.0);
        assert_eq!(p.state.health, 11.0);
    }

    #[test]
    fn effects_merge_hidden_and_clear() {
        let mut p = player();
        assert_eq!(p.apply_effect("speed", 1, 100), EffectOutcome::Applied);
        // Weaker but longer goes hidden, stronger kept.
        assert_eq!(
            p.apply_effect("speed", 0, 500), EffectOutcome::StoredHidden);
        assert_eq!(p.effect_level("speed"), 2);
        // Expiry promotes the hidden effect.
        p.effects.insert("speed".into(), (1, 1));
        let tick = p.tick_survival(
            &FakeWorld::default(), 2, SurvivalRules::default());
        assert!(tick.events.iter().any(|e| matches!(e,
            SurvivalEvent::EffectExpired { name, promoted: Some((0, _)) }
                if name == "speed")));
        assert_eq!(p.effect_level("speed"), 1);
        // Equal amplifier extends only when longer.
        assert_eq!(p.apply_effect("speed", 0, 10),
            EffectOutcome::KeptExisting);
        assert_eq!(p.apply_effect("speed", 0, 999),
            EffectOutcome::Extended);
        // Instant health/damage, health-boost clamp on clear.
        p.state.health = 10.0;
        assert_eq!(p.apply_effect("instant_health", 0, 1),
            EffectOutcome::InstantHeal(4.0));
        assert_eq!(p.apply_effect("instant_damage", 1, 1),
            EffectOutcome::InstantDamage(12.0));
        p.apply_effect("health_boost", 0, 200);
        p.state.health = 24.0;
        let cleared = p.clear_effects();
        assert!(cleared.contains(&"health_boost".to_string()));
        assert_eq!(p.state.health, 20.0);
        assert_eq!(p.absorption, 0.0);
    }

    #[test]
    fn shield_arc_raise_and_mob_melee() {
        let mut p = player();
        p.inv.offhand[0] =
            Some(ItemStack::new("minecraft:shield", 1, 0));
        p.state.yaw = 0.0; // facing +Z
        p.set_blocking(ShieldHand::Offhand);
        // Raise delay: not ready immediately.
        assert!(p.shield_blocks_attack(
            "zombie", Some([0.5, 64.0, 2.5]), false).is_none());
        p.blocking_since =
            Some(Instant::now() - Duration::from_millis(300));
        // Mob melee cause (short name) blocks from the front...
        assert_eq!(
            p.shield_blocks_attack("zombie", Some([0.5, 64.0, 2.5]), false),
            Some(SlotRef::Offhand));
        assert!(p.shield_blocks_attack(
            "explosion", Some([0.5, 64.0, 2.5]), false).is_some());
        // ...but not from behind, not piercing, not fall/fire.
        assert!(p.shield_blocks_attack(
            "zombie", Some([0.5, 64.0, -2.5]), false).is_none());
        assert!(p.shield_blocks_attack(
            "arrow", Some([0.5, 64.0, 2.5]), true).is_none());
        assert!(p.shield_blocks_attack(
            "fall", Some([0.5, 64.0, 2.5]), false).is_none());
        assert!(p.shield_blocks_attack(
            "lava", Some([0.5, 64.0, 2.5]), false).is_none());
    }

    #[test]
    fn sleep_rules() {
        assert!(can_sleep_at_time(13000, false));
        assert!(!can_sleep_at_time(6000, false));
        assert!(can_sleep_at_time(6000, true));
        assert_eq!(required_sleepers(4, 100), 4);
        assert_eq!(required_sleepers(4, 50), 2);
        assert_eq!(required_sleepers(4, 0), 1);
        assert_eq!(required_sleepers(3, 50), 2);
        assert!(monster_blocks_sleep((0, 64, 0), [8.0, 64.0, 0.5]));
        assert!(!monster_blocks_sleep((0, 64, 0), [20.0, 64.0, 0.5]));
        let mut p = player();
        p.time_since_rest_ticks = 9999;
        p.begin_sleep((0, 64, 0));
        assert_eq!(p.time_since_rest_ticks, 0);
        let mut ready = false;
        for _ in 0..SLEEP_SKIP_TICKS {
            let tick = p.tick_survival(
                &FakeWorld::default(), 2, SurvivalRules::default());
            ready |= tick.events.contains(&SurvivalEvent::SleepReady);
        }
        assert!(ready);
        assert!(p.wake_up());
        assert!(!p.sleeping);
    }


    #[test]
    fn systems_072_player() {
        // Pointed dripstone: double damage, no safe fall.
        assert_eq!(fall_damage_amount(4.0, Some("minecraft:pointed_dripstone"), 0, false, false), 8);
        assert_eq!(fall_damage_amount(4.0, Some("minecraft:stone"), 0, false, false), 1);
        assert_eq!(fall_damage_amount(2.0, Some("minecraft:pointed_dripstone"), 0, false, false), 4);
        // Phantom insomnia + death XP + wake position helpers.
        assert_eq!(phantom_spawn_chance(INSOMNIA_TICKS - 1), 0.0);
        assert!(phantom_spawn_chance(INSOMNIA_TICKS * 2) > 0.49);
        assert_eq!(death_xp_drop(10, false), 70);
        assert_eq!(death_xp_drop(30, false), 100);
        assert_eq!(death_xp_drop(30, true), 0);
        let bed = (10, 64, 10);
        assert_eq!(sleep_wake_position(bed, &|_| false), Some((11, 64, 10)));
        assert_eq!(sleep_wake_position(bed, &|p| p != (10, 65, 10)),
                   Some((10, 65, 10)));
        assert_eq!(sleep_wake_position(bed, &|_| true), None);

        // Bedrock regen (072-wiki): no Java saturation fast
        // regen; slow 80-tick regen at hunger >= 18 heals 1.
        let world = FakeWorld::default();
        let mut p = player();
        p.state.health = 10.0;
        p.state.hunger = 20.0;
        p.state.saturation = 6.0;
        for _ in 0..10 {
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert_eq!(p.state.health, 10.0,
            "no fast regen in 10 ticks, health {}", p.state.health);
        for _ in 0..70 {
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert!(p.state.health > 10.9, "health {}", p.state.health);
        assert!(p.state.exhaustion > 0.0);

        // Starvation never drops health below the easy floor.
        let mut p = player();
        p.state.health = 10.5;
        p.state.hunger = 0.0;
        p.state.saturation = 0.0;
        let mut amounts = Vec::new();
        for _ in 0..80 {
            let tick = p.tick_survival(&world, 1, SurvivalRules::default());
            for (amount, cause) in damages(&tick) {
                if cause == "starve" { amounts.push(amount); }
            }
        }
        assert_eq!(amounts, vec![0.5]);
    }


    #[test]
    fn respawn_resets_survival() {
        let mut p = player();
        p.state.health = 0.0;
        p.state.hunger = 3.0;
        p.state.saturation = 0.0;
        p.state.exhaustion = 3.0;
        p.absorption = 8.0;
        p.air_ticks = 10;
        p.freeze_ticks = 100;
        p.apply_effect("poison", 0, 200);
        p.dead = true;
        let cleared = p.reset_survival_on_respawn();
        assert!(cleared.contains(&"poison".to_string()));
        assert_eq!(p.state.health, 20.0);
        assert_eq!(p.state.hunger, 20.0);
        assert_eq!(p.air_ticks, MAX_AIR_TICKS);
        assert_eq!(p.absorption, 0.0);
        assert!(!p.dead);
    }
}

#[cfg(test)]
mod tests_072_gamemode {
    use super::*;
    use std::borrow::Cow;

    struct SolidWorld;
    impl BlockAccess for SolidWorld {
        fn block_name(&self, _x: i32, _y: i32, _z: i32, _dim: i32)
            -> Cow<'_, str>
        {
            Cow::Owned("minecraft:stone".into())
        }
        fn surface_height(&self, _x: i32, _z: i32, _dim: i32) -> i32 {
            64
        }
        fn is_solid(&self, _x: i32, _y: i32, _z: i32, _dim: i32) -> bool {
            true
        }
    }
    struct AirWorld;
    impl BlockAccess for AirWorld {
        fn block_name(&self, _x: i32, _y: i32, _z: i32, _dim: i32)
            -> Cow<'_, str>
        {
            Cow::Owned("minecraft:air".into())
        }
        fn surface_height(&self, _x: i32, _z: i32, _dim: i32) -> i32 {
            64
        }
    }

    fn player(mode: i32) -> Player {
        let (tx, _rx) = flume::bounded(16);
        let mut p = Player::new(
            "127.0.0.1:19132".parse().unwrap(), 1, (0.5, 64.0, 0.5),
            mode, false, 8, tx);
        p.spawned = true;
        p
    }

    #[test]
    fn spectator_guards_and_noclip_physics() {
        let world = SolidWorld;
        let mut p = player(3);
        assert!(p.is_spectator());
        assert!(!p.can_attack_mob());
        assert!(!p.can_interact_block());
        assert!(!p.can_interact_entity());
        assert!(!p.can_use_item());
        assert!(!p.can_pickup_item());
        assert!(!p.can_take_damage("player"));
        assert!(p.can_take_damage("void"));
        assert_eq!(p.ignite(100), false);
        // Noclip: no collision/ground even inside solid stone, and
        // physics integrates through it instead of snapping back.
        assert!(!p.aabb_collides_at(&world, (0.5, 64.0, 0.5)));
        assert!(!p.on_ground_at(&world, (0.5, 64.0, 0.5)));
        p.state.velocity = (0.5, 0.0, 0.0);
        let pos = p.physics_step(&world, None);
        assert!(pos.0 > 0.5, "spectator moved through stone: {:?}", pos);
        assert!(!p.state.on_ground);
        // Survival in the same stone does collide.
        let s = player(0);
        assert!(s.aabb_collides_at(&world, (0.5, 64.0, 0.5)));
        assert!(s.can_attack_mob() && s.can_pickup_item());
    }

    #[test]
    fn apply_gamemode_cleanup() {
        let mut p = player(0);
        p.fire_ticks = 100;
        p.eating = Some(("minecraft:apple".into(), 999));
        p.sleeping = true;
        p.riding = Some(42);
        p.break_target = Some((1, 64, 1));
        let t = p.apply_gamemode(3);
        assert_eq!((t.from, t.to), (0, 3));
        assert!(t.was_riding && t.was_sleeping && t.was_eating);
        assert!(t.was_burning && t.had_break_target);
        assert!(p.state.flying && p.inv.gamemode == 3);
        assert_eq!(p.fire_ticks, 0);
        assert!(p.eating.is_none() && !p.sleeping && p.riding.is_none());
        assert!(p.break_target.is_none());
        // Back to survival: flight off. Adventure: flight off,
        // mining cancelled. Creative keeps its toggle.
        p.apply_gamemode(0);
        assert!(!p.state.flying);
        p.state.flying = true;
        p.break_target = Some((1, 64, 1));
        p.apply_gamemode(2);
        assert!(!p.state.flying && p.break_target.is_none());
        p.apply_gamemode(1);
        p.state.flying = true;
        p.apply_gamemode(1);
        assert!(p.state.flying);
        // Out-of-range clamps to spectator, never a new mode.
        assert_eq!(p.apply_gamemode(99).to, 3);
    }

    #[test]
    fn void_damages_creative_and_spectator_only() {
        let world = AirWorld;
        for mode in [1, 3] {
            let mut p = player(mode);
            p.state.position = (0.5, -200.0, 0.5);
            let tick = p.tick_survival(
                &world, 2, SurvivalRules::default());
            assert!(tick.events.iter().any(|e| matches!(
                e, SurvivalEvent::Damage { cause: "void", .. })),
                "mode {} must take void damage", mode);
            // ...but no hunger drain up in the air.
            let mut p = player(mode);
            p.state.exhaustion = 8.0;
            p.state.hunger = 10.0;
            p.tick_survival(&world, 2, SurvivalRules::default());
            assert_eq!(p.state.hunger, 10.0);
        }
        // Adventure hunger drains (already covered) + sprint gate.
        let mut p = player(2);
        p.state.hunger = 6.0;
        assert!(!p.can_sprint());
        p.state.hunger = 7.0;
        assert!(p.can_sprint());
        // Spectator cannot start sleeping.
        let mut p = player(3);
        p.begin_sleep((0, 64, 0));
        assert!(!p.sleeping);
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: bubble columns, pose heights, elytra crash, conduit
// breathing (wiki W37/W80, checklist #80/#155). Pure helpers;
// server movement wiring in PARALLEL_NOTES "072-wave2-A".
// ---------------------------------------------------------------------------

/// Bubble-column vertical velocity target: soul sand pushes up,
/// magma block pulls down. Vanilla caps around +-0.7 blocks/tick
/// at the surface exit boost; in-column drag target is lower.
/// Returns the vy the integrator should lerp toward, or None when
/// the block below the column is neither.
pub fn bubble_column_vy(block_below: &str, at_surface: bool) -> Option<f64> {
    match short_block(block_below) {
        "soul_sand" => Some(if at_surface { 1.8 } else { 0.7 }),
        "magma_block" => Some(if at_surface { -0.9 } else { -0.7 }),
        _ => None,
    }
}

/// Player collision height by pose (Bedrock): standing 1.8,
/// sneaking 1.5, swimming/crawling/gliding 0.6, sleeping 0.2.
/// Eye height follows the same table in vanilla metadata.
pub fn pose_height(
    sneaking: bool,
    swimming: bool,
    crawling: bool,
    gliding: bool,
    sleeping: bool,
) -> f64 {
    if sleeping {
        0.2
    } else if swimming || crawling || gliding {
        0.6
    } else if sneaking {
        1.5
    } else {
        1.8
    }
}

/// Elytra crash damage: flying into a wall deals
/// `ceil(speed_blocks_per_tick * 10 - 3)`-style kinetic damage in
/// vanilla terms (damage = velocity magnitude scaled, only above
/// a safe threshold). Returns 0 below the threshold.
pub fn elytra_crash_damage(speed_blocks_per_tick: f64) -> i32 {
    let dmg = speed_blocks_per_tick * 10.0 - 3.0;
    if dmg <= 0.0 {
        0
    } else {
        dmg.ceil() as i32
    }
}

/// Conduit Power breathing: same air rule as Water Breathing
/// (already honoured in tick_survival via `conduit_power`), plus
/// the effect only applies in water or rain within radius.
pub fn conduit_power_applies(
    distance: f64,
    radius: i32,
    in_water_or_rain: bool,
) -> bool {
    radius > 0 && in_water_or_rain && distance <= radius as f64
}

#[cfg(test)]
mod tests_072_wave2_player {
    use super::*;

    #[test]
    fn bubble_pose_crash_conduit() {
        assert_eq!(
            bubble_column_vy("minecraft:soul_sand", false),
            Some(0.7)
        );
        assert_eq!(
            bubble_column_vy("minecraft:soul_sand", true),
            Some(1.8)
        );
        assert_eq!(
            bubble_column_vy("minecraft:magma_block", false),
            Some(-0.7)
        );
        assert_eq!(bubble_column_vy("minecraft:stone", false), None);
        assert_eq!(pose_height(false, false, false, false, false), 1.8);
        assert_eq!(pose_height(true, false, false, false, false), 1.5);
        assert_eq!(pose_height(false, true, false, false, false), 0.6);
        assert_eq!(pose_height(false, false, true, false, false), 0.6);
        assert_eq!(pose_height(false, false, false, false, true), 0.2);
        assert_eq!(elytra_crash_damage(0.2), 0);
        assert_eq!(elytra_crash_damage(1.0), 7);
        assert!(conduit_power_applies(30.0, 32, true));
        assert!(!conduit_power_applies(30.0, 32, false));
        assert!(!conduit_power_applies(40.0, 32, true));
        // New per-player state starts clean.
        let w = crate::redstone::ShriekerWarning::new();
        assert_eq!(w.level, 0);
    }
}
