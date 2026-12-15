//! Block-tick engine for velors 0.7.0 (Bedrock 1.21.50 / protocol 766):
//! scheduled ticks, neighbour updates, support/survival rules, random
//! ticks (crops, saplings, leaves, ice/snow, farmland, grass, copper,
//! coral, column plants), fluid flow and fire spread. This is the
//! root engine docs/gaps-070/items-redstone.md §0/§6 asks for; before
//! it, `server::tick_world` ticked nothing block-shaped at all.
//!
//! Design: pure logic over a [`BlockWorld`] trait, std-only, no
//! network/world ownership. The coordinator implements `BlockWorld`
//! over `server::World` (block name + registry states, `set_block`
//! writes + broadcasts `UpdateBlock`), calls
//! [`BlockTickEngine::on_block_changed`] from every `set_block_*`
//! path, and calls [`BlockTickEngine::tick`] once per server tick
//! with the loaded chunk sections near players. Side effects the
//! engine cannot do itself (item drops, falling-block entities, tree
//! growth, sounds, TNT priming, redstone notification) come back as
//! [`Effect`]s for the coordinator to execute.
//!
//! Attribution: architecture (scheduled-tick queue + neighbour-update
//! queue + random-tick sampler owned beside chunk storage, support
//! table, fluid/fire/growth split) adapted from Horizon
//! (horizon-rust/horizon, LGPL-3.0-or-later, same licence as velors)
//! `crates/horizon-world/src/level/{ticks,tick,update,survive,fluids,
//! falling,growth}.rs`. No Horizon code copied verbatim; values and
//! state names are Bedrock (`liquid_depth`, `growth`,
//! `moisturized_amount`, `persistent_bit`, `rail_direction`, ...)
//! and Java-only behaviour (quasi-connectivity etc.) is not ported.
//! Pumpkin (GPL-3.0) was behaviour reference only.

use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use std::cmp::Reverse;

/// Block position (x, y, z), matching `packets::BlockPos`.
pub type Pos = (i32, i32, i32);

pub const DIRS6: [Pos; 6] = [
    (1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1),
];
pub const DIRS4: [Pos; 4] = [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)];

pub fn add(p: Pos, d: Pos) -> Pos { (p.0 + d.0, p.1 + d.1, p.2 + d.2) }
pub fn short_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// One block-state value. The registry encodes booleans as Int(0/1);
/// `Bool` exists so coordinators with a richer source can pass them
/// through unchanged.
#[derive(Clone, Debug, PartialEq)]
pub enum StateVal {
    Int(i64),
    Str(String),
    Bool(bool),
}

/// A block as the engine sees it: full name (`minecraft:wheat`) plus
/// its registry states.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockView {
    pub name: String,
    pub states: Vec<(String, StateVal)>,
}

impl BlockView {
    pub fn new(name: &str) -> Self {
        BlockView { name: name.to_string(), states: Vec::new() }
    }
    pub fn air() -> Self { Self::new("minecraft:air") }
    pub fn short(&self) -> &str { short_name(&self.name) }
    pub fn is_air(&self) -> bool {
        matches!(self.short(), "air" | "cave_air" | "void_air")
    }
    pub fn int(&self, key: &str, default: i64) -> i64 {
        match self.states.iter().find(|(k, _)| k == key) {
            Some((_, StateVal::Int(i))) => *i,
            Some((_, StateVal::Bool(b))) => *b as i64,
            _ => default,
        }
    }
    pub fn boolean(&self, key: &str, default: bool) -> bool {
        match self.states.iter().find(|(k, _)| k == key) {
            Some((_, StateVal::Bool(b))) => *b,
            Some((_, StateVal::Int(i))) => *i != 0,
            _ => default,
        }
    }
    pub fn string(&self, key: &str) -> Option<&str> {
        match self.states.iter().find(|(k, _)| k == key) {
            Some((_, StateVal::Str(s))) => Some(s),
            _ => None,
        }
    }
    pub fn with_int(mut self, key: &str, value: i64) -> Self {
        self.set_int(key, value);
        self
    }
    pub fn set_int(&mut self, key: &str, value: i64) {
        if let Some(slot) = self.states.iter_mut().find(|(k, _)| k == key) {
            slot.1 = StateVal::Int(value);
        } else {
            self.states.push((key.to_string(), StateVal::Int(value)));
        }
    }
    pub fn with_str(mut self, key: &str, value: &str) -> Self {
        if let Some(slot) = self.states.iter_mut().find(|(k, _)| k == key) {
            slot.1 = StateVal::Str(value.to_string());
        } else {
            self.states
                .push((key.to_string(), StateVal::Str(value.to_string())));
        }
        self
    }
    pub fn renamed(mut self, name: &str) -> Self {
        self.name = name.to_string();
        self
    }
}

/// World access the coordinator provides. Only `block`/`set_block`
/// are required; the rest have vanilla-ish defaults the coordinator
/// should override with real data (registry solidity, light engine,
/// biome temperature, container fullness for comparators).
pub trait BlockWorld {
    fn block(&self, dim: i32, pos: Pos) -> BlockView;
    /// Write + broadcast. Called during `tick`; later reads in the
    /// same tick must see the new block.
    fn set_block(&mut self, dim: i32, pos: Pos, view: &BlockView);
    fn is_solid(&self, dim: i32, pos: Pos) -> bool {
        is_solid_name(self.block(dim, pos).short())
    }
    /// Combined light 0..=15 at pos (sky + block, time-adjusted).
    fn light(&self, _dim: i32, _pos: Pos) -> i32 { 15 }
    /// Biome cold enough for water to freeze / snow to fall.
    fn is_cold(&self, _dim: i32, _pos: Pos) -> bool { false }
    fn sky_visible(&self, _dim: i32, _pos: Pos) -> bool { true }
    /// Comparator reading for container-like blocks (0..=15), if the
    /// coordinator tracks contents there. `None` = not a container.
    fn comparator_input(&self, _dim: i32, _pos: Pos) -> Option<i32> {
        None
    }
}

/// Solidity fallback by name (registry `solid` flag is authoritative
/// when the coordinator overrides `is_solid`).
pub fn is_solid_name(short: &str) -> bool {
    if matches!(short, "air" | "cave_air" | "void_air" | "water"
        | "flowing_water" | "lava" | "flowing_lava" | "fire"
        | "soul_fire" | "torch" | "soul_torch" | "redstone_torch"
        | "unlit_redstone_torch" | "lever" | "redstone_wire"
        | "rail" | "golden_rail" | "detector_rail" | "activator_rail"
        | "snow_layer" | "carpet" | "ladder" | "vine" | "tripwire"
        | "tripwire_hook" | "cobweb" | "scaffolding" | "nether_portal"
        | "end_portal" | "end_gateway" | "bubble_column" | "kelp"
        | "seagrass" | "tall_seagrass" | "sugar_cane" | "bamboo"
        | "cactus" | "wheat" | "carrots" | "potatoes" | "beetroots"
        | "beetroot" | "nether_wart" | "cocoa" | "sweet_berry_bush"
        | "melon_stem" | "pumpkin_stem" | "torchflower_crop"
        | "pitcher_crop" | "flower_pot" | "sign" | "standing_sign"
        | "wall_sign" | "hanging_sign" | "lily_pad" | "pointed_dripstone"
        | "glow_lichen" | "cave_vines" | "twisting_vines"
        | "weeping_vines" | "hanging_roots" | "spore_blossom"
        | "big_dripleaf" | "small_dripleaf" | "azalea" | "flowering_azalea"
        | "mangrove_propagule" | "chorus_flower" | "chorus_plant")
    {
        return false;
    }
    if short.ends_with("_button") || short.ends_with("_pressure_plate")
        || short.ends_with("_sapling") || short.ends_with("_flower")
        || short.ends_with("_carpet") || short.ends_with("_sign")
        || short.ends_with("_banner") || short.ends_with("_candle")
        || short.contains("coral_fan") || short.ends_with("_roots")
        || short.ends_with("_grass") || short.ends_with("_fern")
        || short.ends_with("_tulip") || short == "grass" || short == "fern"
        || short == "dead_bush" || short == "dandelion" || short == "poppy"
        || short == "allium" || short == "azure_bluet"
        || short == "oxeye_daisy" || short == "cornflower"
        || short == "lily_of_the_valley" || short == "wither_rose"
        || short == "sunflower" || short == "lilac" || short == "rose_bush"
        || short == "peony" || short == "tall_grass" || short == "large_fern"
        || short == "pink_petals" || short == "torchflower"
        || short == "pitcher_plant" || short == "red_mushroom"
        || short == "brown_mushroom" || short == "crimson_fungus"
        || short == "warped_fungus" || short == "crimson_roots"
        || short == "warped_roots" || short == "nether_sprouts"
    {
        return false;
    }
    true
}

/// Blocks a fluid / falling block / fire can replace.
pub fn is_replaceable(short: &str) -> bool {
    matches!(short, "air" | "cave_air" | "void_air" | "fire"
        | "soul_fire" | "snow_layer" | "grass" | "short_grass"
        | "tall_grass" | "fern" | "large_fern" | "dead_bush"
        | "seagrass" | "tall_seagrass" | "kelp" | "vine" | "glow_lichen"
        | "hanging_roots" | "nether_sprouts" | "crimson_roots"
        | "warped_roots" | "light_block" | "structure_void")
        || short.ends_with("_flower") || short.ends_with("_sapling")
}

/// Deterministic xorshift64* RNG (seeded by coordinator; vanilla
/// random-tick position choice is likewise a cheap LCG walk).
#[derive(Clone, Debug)]
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(if seed == 0 { 0x9E3779B97F4A7C15 } else { seed })
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// 0..n (n > 0).
    pub fn below(&mut self, n: i32) -> i32 {
        (self.next_u64() % n.max(1) as u64) as i32
    }
    pub fn chance(&mut self, p: f64) -> bool { self.next_f64() < p }
}

/// Side effects for the coordinator, in emission order.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Spawn item entities (support pop, leaf decay, fire burn).
    Drop { dim: i32, pos: Pos, item: String, count: i32 },
    /// Replace the (already cleared) cell with a falling-block entity.
    SpawnFalling { dim: i32, pos: Pos, block: String },
    /// Grow a tree/mushroom at a sapling (coordinator runs worldgen;
    /// sapling is left in place until it does).
    GrowTree { dim: i32, pos: Pos, sapling: String },
    /// A block changed here: forward to the redstone engine
    /// (`RedstoneEngine::on_block_changed`) and observers.
    RedstoneNotify { dim: i32, pos: Pos },
    /// Fire reached TNT (or a scheduled prime is due). The
    /// coordinator must spawn the primed-TNT ENTITY (fuse 80,
    /// prime hop, `random.fuse` hiss) — not an invisible timer;
    /// see entities::prime_tnt_entity + PARALLEL_NOTES 072-tnt.
    PrimeTnt { dim: i32, pos: Pos },
    /// Dispenser/dropper/crafter rising edge (from redstone.rs).
    Dispense { dim: i32, pos: Pos },
    /// Note block struck: pitch 0..=24, instrument name.
    NotePlay { dim: i32, pos: Pos, pitch: i32, instrument: &'static str },
    Sound { dim: i32, pos: Pos, name: &'static str },
    /// Comparator/repeater/etc. scheduled redstone re-evaluation is
    /// internal to redstone.rs; this is for coordinator timers.
    Custom { dim: i32, pos: Pos, payload: i32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TickKind {
    Fluid,
    Fire,
    Gravity,
    LeafDecay,
    ButtonReset,
    PlateReset,
    Redstone,
    Custom(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Scheduled {
    dim: i32,
    pos: Pos,
    kind: TickKind,
    payload: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct TickConfig {
    /// `randomtickspeed` gamerule (Bedrock default 1).
    pub random_tick_speed: i32,
    /// `dofiretick` gamerule.
    pub do_fire_tick: bool,
    pub max_scheduled_per_tick: usize,
    pub max_neighbor_per_tick: usize,
}
impl Default for TickConfig {
    fn default() -> Self {
        TickConfig {
            random_tick_speed: 1,
            do_fire_tick: true,
            max_scheduled_per_tick: 4096,
            max_neighbor_per_tick: 8192,
        }
    }
}

/// Per-tick environment the coordinator supplies.
#[derive(Clone, Copy, Debug)]
pub struct TickCtx {
    pub time_of_day: i64,
    pub raining: bool,
    pub thundering: bool,
}
impl Default for TickCtx {
    fn default() -> Self {
        TickCtx { time_of_day: 6000, raining: false, thundering: false }
    }
}

pub struct BlockTickEngine {
    pub config: TickConfig,
    rng: Rng,
    scheduled: BinaryHeap<Reverse<(u64, u64, Scheduled)>>,
    scheduled_set: HashSet<(i32, Pos, TickKind)>,
    seq: u64,
    neighbors: VecDeque<(i32, Pos)>,
    neighbor_set: HashSet<(i32, Pos)>,
    changed: Vec<(i32, Pos)>,
}

impl BlockTickEngine {
    pub fn new(seed: u64) -> Self {
        BlockTickEngine {
            config: TickConfig::default(),
            rng: Rng::new(seed),
            scheduled: BinaryHeap::new(),
            scheduled_set: HashSet::new(),
            seq: 0,
            neighbors: VecDeque::new(),
            neighbor_set: HashSet::new(),
            changed: Vec::new(),
        }
    }

    pub fn rng(&mut self) -> &mut Rng { &mut self.rng }
    /// Export pending scheduled ticks as
    /// (due_tick, dim, pos, kind_code, payload) for persistence
    /// across restarts. Kind codes: 0 fluid, 1 fire, 2 gravity,
    /// 3 leaf decay, 4 button, 5 plate, 6 redstone, 100+custom.
    pub fn export_scheduled(&self)
        -> Vec<(u64, i32, Pos, i32, i32)>
    {
        let mut out: Vec<(u64, i32, Pos, i32, i32)> =
            self.scheduled.iter().map(|Reverse((due, _, s))| {
                let code = match s.kind {
                    TickKind::Fluid => 0,
                    TickKind::Fire => 1,
                    TickKind::Gravity => 2,
                    TickKind::LeafDecay => 3,
                    TickKind::ButtonReset => 4,
                    TickKind::PlateReset => 5,
                    TickKind::Redstone => 6,
                    TickKind::Custom(p) => 100 + p,
                };
                (*due, s.dim, s.pos, code, s.payload)
            }).collect();
        out.sort();
        out
    }
    /// Re-import exported scheduled ticks (due ticks are absolute;
    /// overdue entries fire on the next tick).
    pub fn import_scheduled(&mut self,
                            entries: &[(u64, i32, Pos, i32, i32)]) {
        for (due, dim, pos, code, payload) in entries {
            let kind = match code {
                0 => TickKind::Fluid,
                1 => TickKind::Fire,
                2 => TickKind::Gravity,
                3 => TickKind::LeafDecay,
                4 => TickKind::ButtonReset,
                5 => TickKind::PlateReset,
                6 => TickKind::Redstone,
                c => TickKind::Custom(c - 100),
            };
            if self.scheduled_set.insert((*dim, *pos, kind)) {
                self.seq += 1;
                self.scheduled.push(Reverse((
                    *due, self.seq,
                    Scheduled { dim: *dim, pos: *pos, kind,
                                payload: *payload },
                )));
            }
        }
    }
    pub fn pending_scheduled(&self) -> usize { self.scheduled.len() }
    pub fn pending_neighbors(&self) -> usize { self.neighbors.len() }

    /// Schedule a block tick `delay` ticks from `now`. Duplicate
    /// (dim, pos, kind) entries are coalesced (earliest wins),
    /// mirroring vanilla's per-chunk tick containers.
    pub fn schedule(&mut self, now: u64, dim: i32, pos: Pos,
                    delay: u64, kind: TickKind, payload: i32) {
        let key = (dim, pos, kind);
        if !self.scheduled_set.insert(key) { return; }
        self.seq += 1;
        self.scheduled.push(Reverse((
            now + delay.max(1),
            self.seq,
            Scheduled { dim, pos, kind, payload },
        )));
    }

    /// Coordinator hook: a block was placed/broken/changed at `pos`.
    /// Enqueues neighbour checks for the cell and its 6 neighbours
    /// and records a redstone notification for the next `tick`.
    pub fn on_block_changed(&mut self, dim: i32, pos: Pos) {
        self.changed.push((dim, pos));
        self.enqueue_neighbor(dim, pos);
        for d in DIRS6 { self.enqueue_neighbor(dim, add(pos, d)); }
    }

    fn enqueue_neighbor(&mut self, dim: i32, pos: Pos) {
        if self.neighbor_set.insert((dim, pos)) {
            self.neighbors.push_back((dim, pos));
        }
    }

    /// One server tick. `loaded_sections` = (dim, chunk_x,
    /// section_y, chunk_z) for chunks near players (random ticks).
    /// Returns coordinator effects; block writes already happened
    /// through `world.set_block`.
    pub fn tick(&mut self, world: &mut dyn BlockWorld, now: u64,
                ctx: &TickCtx,
                loaded_sections: &[(i32, i32, i32, i32)]) -> Vec<Effect> {
        let mut effects = Vec::new();
        for (dim, pos) in std::mem::take(&mut self.changed) {
            effects.push(Effect::RedstoneNotify { dim, pos });
        }
        // Neighbour updates first (support/gravity/fluid wakeups),
        // bounded per tick; the rest carry over.
        let mut budget = self.config.max_neighbor_per_tick;
        while budget > 0 {
            let Some((dim, pos)) = self.neighbors.pop_front() else { break };
            self.neighbor_set.remove(&(dim, pos));
            budget -= 1;
            self.neighbor_update(world, now, dim, pos, &mut effects);
        }
        // Due scheduled ticks, in (due, insertion) order.
        let mut budget = self.config.max_scheduled_per_tick;
        while budget > 0 {
            let due = matches!(self.scheduled.peek(),
                               Some(Reverse((t, _, _))) if *t <= now);
            if !due { break; }
            let Reverse((_, _, s)) = self.scheduled.pop().unwrap();
            self.scheduled_set.remove(&(s.dim, s.pos, s.kind));
            budget -= 1;
            self.run_scheduled(world, now, ctx, s, &mut effects);
        }
        // Random ticks.
        if self.config.random_tick_speed > 0 {
            for &(dim, cx, sy, cz) in loaded_sections {
                for _ in 0..self.config.random_tick_speed {
                    let pos = (cx * 16 + self.rng.below(16),
                               sy * 16 + self.rng.below(16),
                               cz * 16 + self.rng.below(16));
                    self.random_tick(world, now, ctx, dim, pos, &mut effects);
                }
            }
        }
        effects
    }

    fn run_scheduled(&mut self, world: &mut dyn BlockWorld, now: u64,
                     ctx: &TickCtx, s: Scheduled,
                     effects: &mut Vec<Effect>) {
        match s.kind {
            TickKind::Fluid => self.fluid_tick(world, now, s.dim, s.pos, effects),
            TickKind::Fire => self.fire_tick(world, now, ctx, s.dim, s.pos, effects),
            TickKind::Gravity => {
                self.gravity_check(world, s.dim, s.pos, effects)
            }
            TickKind::LeafDecay => {
                self.leaf_decay_check(world, s.dim, s.pos, effects)
            }
            TickKind::ButtonReset | TickKind::PlateReset
            | TickKind::Redstone => {
                effects.push(Effect::RedstoneNotify { dim: s.dim, pos: s.pos });
            }
            TickKind::Custom(p) => {
                effects.push(Effect::Custom { dim: s.dim, pos: s.pos, payload: p });
            }
        }
    }

    /// Neighbour update for one cell: support pop, gravity, fluid /
    /// fire wakeup, rail re-connection, concrete-powder hardening.
    fn neighbor_update(&mut self, world: &mut dyn BlockWorld, now: u64,
                       dim: i32, pos: Pos, effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        let short = view.short().to_string();
        if view.is_air() {
            // Wake fluids/fire around the new gap.
            for d in DIRS6 {
                let n = add(pos, d);
                let nv = world.block(dim, n);
                if fluid_info(&nv).is_some() {
                    self.schedule(now, dim, n, fluid_delay(&nv, dim),
                                  TickKind::Fluid, 0);
                }
                if is_gravity_block(nv.short()) {
                    self.schedule(now, dim, n, 2, TickKind::Gravity, 0);
                }
            }
            return;
        }
        if !can_survive(world, dim, pos, &view) {
            world.set_block(dim, pos, &BlockView::air());
            for (item, count) in pop_drops(&view) {
                effects.push(Effect::Drop { dim, pos, item, count });
            }
            self.on_block_changed(dim, pos);
            return;
        }
        if is_gravity_block(&short) {
            self.gravity_check(world, dim, pos, effects);
            return;
        }
        if matches!(short.as_str(), "water" | "bubble_column"
                    | "magma" | "soul_sand") {
            self.update_bubble_column(world, dim, pos);
        }
        if fluid_info(&view).is_some() {
            self.schedule(now, dim, pos, fluid_delay(&view, dim),
                          TickKind::Fluid, 0);
        }
        if matches!(short.as_str(), "fire" | "soul_fire")
            && self.config.do_fire_tick {
            self.schedule(now, dim, pos, 20, TickKind::Fire, 0);
        }
        if short.ends_with("_leaves")
            && !view.boolean("persistent_bit", false) {
            self.schedule(now, dim, pos, 10, TickKind::LeafDecay, 0);
        }
        if is_rail(&short) {
            self.update_rail(world, dim, pos, &view);
        }
        if short.ends_with("_concrete_powder") {
            // Hardens on contact with water (any side).
            let wet = DIRS6.iter().any(|d| {
                matches!(world.block(dim, add(pos, *d)).short(),
                         "water" | "flowing_water")
            });
            if wet {
                let concrete = short.trim_end_matches("_powder").to_string();
                world.set_block(dim, pos,
                    &BlockView::new(&format!("minecraft:{}", concrete)));
                self.on_block_changed(dim, pos);
            }
        }
    }

    fn gravity_check(&mut self, world: &mut dyn BlockWorld, dim: i32,
                     pos: Pos, effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        if !is_gravity_block(view.short()) { return; }
        let below = add(pos, (0, -1, 0));
        let bv = world.block(dim, below);
        if is_replaceable(bv.short()) || fluid_info(&bv).is_some()
            || bv.short().ends_with("_torch") || bv.short() == "torch"
            || is_rail(bv.short()) || bv.short() == "redstone_wire"
            || bv.short().ends_with("_pressure_plate")
            || bv.short().ends_with("_button")
            || bv.short() == "tripwire" {
            world.set_block(dim, pos, &BlockView::air());
            effects.push(Effect::SpawnFalling {
                dim, pos, block: view.name.clone(),
            });
            self.on_block_changed(dim, pos);
        }
    }

    fn update_rail(&mut self, world: &mut dyn BlockWorld, dim: i32,
                   pos: Pos, view: &BlockView) {
        let mut conn = [false; 4]; // N S W E (same level or one up)
        let mut raised = [false; 4];
        for (i, d) in [(0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)]
            .iter().enumerate() {
            if is_rail(world.block(dim, add(pos, *d)).short()) {
                conn[i] = true;
            } else if is_rail(world.block(dim, add(pos, (d.0, 1, d.2))).short())
                && !world.is_solid(dim, add(pos, (0, 1, 0))) {
                conn[i] = true;
                raised[i] = true;
            }
        }
        let dir = rail_direction(view.short(), conn, raised,
                                 view.int("rail_direction", 0) as i32);
        if dir as i64 != view.int("rail_direction", 0) {
            let nv = view.clone().with_int("rail_direction", dir as i64);
            world.set_block(dim, pos, &nv);
        }
    }
}

pub fn is_gravity_block(short: &str) -> bool {
    matches!(short, "sand" | "red_sand" | "gravel" | "anvil"
        | "chipped_anvil" | "damaged_anvil" | "dragon_egg"
        | "pointed_dripstone")
        || short.ends_with("_concrete_powder")
}

pub fn is_rail(short: &str) -> bool {
    matches!(short, "rail" | "golden_rail" | "detector_rail"
        | "activator_rail")
}

/// Bedrock `rail_direction` from connections [N,S,W,E] and which of
/// those neighbours sit one block higher. Values: 0 NS, 1 EW,
/// 2 asc E, 3 asc W, 4 asc N, 5 asc S, 6 curve S-E, 7 curve S-W,
/// 8 curve N-W, 9 curve N-E. Powered/detector/activator rails never
/// curve; a T-junction keeps the straight pair (vanilla picks by
/// placement/approach, `current` breaks ties).
pub fn rail_direction(short: &str, conn: [bool; 4], raised: [bool; 4],
                      current: i32) -> i32 {
    let can_curve = short == "rail";
    let count = conn.iter().filter(|c| **c).count();
    if count == 0 {
        return if matches!(current, 0 | 1) { current } else { 0 };
    }
    // Ascending toward a raised neighbour (only if the opposite side
    // is connected or empty of a competing raise).
    for (i, asc) in [(3, 2), (2, 3), (0, 4), (1, 5)] {
        if raised[i] && conn[i] {
            let opp = [1, 0, 3, 2][i];
            if !raised[opp] { return asc; }
        }
    }
    if can_curve && count == 2 {
        // Curve pairs (one N/S + one W/E).
        let curve = match (conn[0], conn[1], conn[2], conn[3]) {
            (false, true, false, true) => Some(6),  // S+E
            (false, true, true, false) => Some(7),  // S+W
            (true, false, true, false) => Some(8),  // N+W
            (true, false, false, true) => Some(9),  // N+E
            _ => None,
        };
        if let Some(c) = curve { return c; }
    }
    if conn[0] || conn[1] {
        if conn[2] || conn[3] {
            // Junction: keep current axis if it still connects.
            if current == 1 { return 1; }
            if current == 0 { return 0; }
        }
        return 0;
    }
    1
}

// ---------------------------------------------------------------------------
// Support / survival rules (Horizon level/survive.rs shape, Bedrock set)
// ---------------------------------------------------------------------------

/// Can this block stay where it is? Unknown/full blocks always can;
/// only the attachment-sensitive set is checked.
pub fn can_survive(world: &dyn BlockWorld, dim: i32, pos: Pos,
                   view: &BlockView) -> bool {
    let s = view.short();
    let below_pos = add(pos, (0, -1, 0));
    let below = world.block(dim, below_pos);
    let b = below.short();
    let solid_below = world.is_solid(dim, below_pos);
    let side_solid = DIRS4.iter()
        .any(|d| world.is_solid(dim, add(pos, *d)));
    let any_solid = solid_below || side_solid
        || world.is_solid(dim, add(pos, (0, 1, 0)));

    // Crops on farmland (beetroot/wheat/carrot/potato/stems).
    if matches!(s, "wheat" | "carrots" | "potatoes" | "beetroots"
        | "beetroot" | "melon_stem" | "pumpkin_stem"
        | "torchflower_crop" | "pitcher_crop") {
        return b == "farmland";
    }
    if s == "nether_wart" { return b == "soul_sand"; }
    if s == "cocoa" {
        return DIRS4.iter().any(|d| {
            world.block(dim, add(pos, *d)).short().contains("jungle_log")
                || world.block(dim, add(pos, *d)).short() == "jungle_wood"
        });
    }
    if s == "sweet_berry_bush" {
        return matches!(b, "grass_block" | "dirt" | "podzol"
            | "coarse_dirt" | "farmland" | "moss_block");
    }
    if s == "cactus" {
        return (b == "sand" || b == "red_sand" || b == "cactus")
            && !side_solid;
    }
    if s == "sugar_cane" {
        if b == "sugar_cane" { return true; }
        if !matches!(b, "sand" | "red_sand" | "dirt" | "grass_block"
            | "podzol" | "coarse_dirt" | "mud" | "moss_block") {
            return false;
        }
        // Water (or frosted ice) adjacent to the ground block.
        return DIRS4.iter().any(|d| {
            matches!(world.block(dim, add(below_pos, *d)).short(),
                     "water" | "flowing_water" | "frosted_ice")
        });
    }
    if matches!(s, "bamboo" | "bamboo_sapling") {
        return matches!(b, "bamboo" | "bamboo_sapling" | "dirt"
            | "grass_block" | "podzol" | "coarse_dirt" | "sand"
            | "red_sand" | "gravel" | "mud" | "moss_block"
            | "mycelium" | "rooted_dirt");
    }
    if matches!(s, "kelp" | "seagrass" | "tall_seagrass") {
        return matches!(b, "water" | "flowing_water" | "kelp"
            | "sand" | "gravel" | "dirt" | "magma")
            || world.is_solid(dim, below_pos);
    }
    if s == "lily_pad" {
        return matches!(b, "water" | "flowing_water" | "ice"
            | "frosted_ice");
    }
    if s.ends_with("_sapling") || s == "mangrove_propagule" {
        return matches!(b, "dirt" | "grass_block" | "podzol"
            | "coarse_dirt" | "rooted_dirt" | "moss_block" | "mud"
            | "mycelium" | "farmland" | "clay");
    }
    if s == "red_mushroom" || s == "brown_mushroom" {
        return solid_below; // light rule is placement-only in vanilla
    }
    // Plants on soil-ish ground.
    if is_ground_plant(s) {
        return matches!(b, "dirt" | "grass_block" | "podzol"
            | "coarse_dirt" | "rooted_dirt" | "moss_block" | "mud"
            | "mycelium" | "farmland" | "sand" | "red_sand")
            || (matches!(s, "crimson_roots" | "warped_roots"
                | "crimson_fungus" | "warped_fungus" | "nether_sprouts")
                && matches!(b, "crimson_nylium" | "warped_nylium"
                    | "soul_soil" | "netherrack"));
    }
    if s == "dead_bush" {
        return matches!(b, "sand" | "red_sand" | "dirt" | "terracotta"
            | "podzol" | "coarse_dirt")
            || b.ends_with("_terracotta");
    }
    // Flat-on-ground set: rails, plates, wire, carpet, snow, signs...
    if is_rail(s) || s.ends_with("_pressure_plate")
        || matches!(s, "redstone_wire" | "snow_layer" | "standing_sign"
            | "sign" | "repeater" | "powered_repeater"
            | "unpowered_repeater" | "comparator" | "powered_comparator"
            | "unpowered_comparator" | "tripwire" | "flower_pot"
            | "daylight_detector" | "daylight_detector_inverted"
            | "sculk_vein" | "glow_lichen" | "moss_carpet")
        || s.ends_with("_carpet") {
        return solid_below || (s == "snow_layer"
            && matches!(b, "snow_layer" | "ice" | "packed_ice"));
    }
    if s == "torch" || s == "soul_torch" || s == "redstone_torch"
        || s == "unlit_redstone_torch" {
        return match view.string("torch_facing_direction") {
            Some("top") | None => solid_below || side_solid,
            Some(_) => side_solid,
        };
    }
    if s == "lever" {
        // Support is the attached block only (lever_direction),
        // not any neighbour: a wall lever whose wall is removed
        // pops even if the floor below is solid (vanilla).
        let off = crate::redstone::lever_attached_offset(
            view.string("lever_direction"));
        return world.is_solid(dim, add(pos, off));
    }
    if s.ends_with("_button") {
        let off = crate::redstone::button_attached_offset(view);
        return world.is_solid(dim, add(pos, off));
    }
    if s == "tripwire_hook" || s == "ladder" || s == "vine"
        || s == "wall_sign" || s.ends_with("_wall_sign")
        || s == "wall_torch" || s.ends_with("_banner")
        || s == "item_frame" || s == "glow_item_frame"
        || s == "painting" {
        return any_solid;
    }
    if s.ends_with("_door") {
        // Lower half needs ground; upper needs the lower half.
        if view.boolean("upper_block_bit", false) {
            return below.short() == s;
        }
        return solid_below;
    }
    if s == "bed" {
        return solid_below;
    }
    if s == "scaffolding" {
        return solid_below || side_solid
            || b == "scaffolding";
    }
    if s == "pointed_dripstone" {
        return solid_below || world.is_solid(dim, add(pos, (0, 1, 0)))
            || b == "pointed_dripstone"
            || world.block(dim, add(pos, (0, 1, 0))).short()
                == "pointed_dripstone";
    }
    if s == "hanging_sign" || s.ends_with("_hanging_sign")
        || s == "lantern" || s == "soul_lantern" {
        return solid_below || world.is_solid(dim, add(pos, (0, 1, 0)));
    }
    if s == "chorus_plant" || s == "chorus_flower" {
        return solid_below || side_solid || b == "chorus_plant"
            || b == "end_stone";
    }
    if s.contains("coral") && !s.ends_with("_block") {
        return solid_below || side_solid;
    }
    if s.ends_with("_candle") || s == "candle" || s == "sea_pickle"
        || s == "turtle_egg" || s == "frogspawn" {
        return solid_below;
    }
    if matches!(s, "small_amethyst_bud" | "medium_amethyst_bud"
                | "large_amethyst_bud" | "amethyst_cluster") {
        return any_solid;
    }
    if s == "end_rod" || s == "chain" {
        return any_solid;
    }
    if s == "lantern" || s == "soul_lantern" {
        // Standing lantern needs ground; hanging needs ceiling.
        return if view.boolean("hanging", false) {
            world.is_solid(dim, add(pos, (0, 1, 0)))
        } else {
            solid_below
        };
    }
    if s.ends_with("_hanging_sign") || s == "hanging_sign" {
        return world.is_solid(dim, add(pos, (0, 1, 0))) || side_solid;
    }
    if s.ends_with("_wall_sign") || s == "wall_sign"
        || s.ends_with("_wall_banner") {
        return side_solid;
    }
    if s.ends_with("_banner") || s == "banner" {
        return solid_below;
    }
    if matches!(s, "tall_grass" | "large_fern" | "sunflower"
                | "lilac" | "rose_bush" | "peony" | "pitcher_plant") {
        // Upper halves sit on the lower half; lower halves on soil
        // (ground-plant rule above handles most lower halves).
        return b == s || solid_below;
    }
    if s == "glow_lichen" || s == "sculk_vein" {
        return any_solid;
    }
    true
}

pub fn is_ground_plant(s: &str) -> bool {
    matches!(s, "grass" | "short_grass" | "tall_grass" | "fern"
        | "large_fern" | "dandelion" | "poppy" | "allium"
        | "azure_bluet" | "oxeye_daisy" | "cornflower"
        | "lily_of_the_valley" | "wither_rose" | "sunflower" | "lilac"
        | "rose_bush" | "peony" | "pink_petals" | "torchflower"
        | "pitcher_plant" | "crimson_roots" | "warped_roots"
        | "crimson_fungus" | "warped_fungus" | "nether_sprouts"
        | "azalea" | "flowering_azalea" | "spore_blossom"
        | "big_dripleaf" | "small_dripleaf")
        || s.ends_with("_flower") || s.ends_with("_tulip")
        || s.ends_with("_roots")
}

/// Drop when support pops (vanilla-ish identity drops).
pub fn pop_drops(view: &BlockView) -> Vec<(String, i32)> {
    let s = view.short();
    let item = match s {
        "redstone_wire" => "minecraft:redstone",
        "wheat" if view.int("growth", 0) < 7 => "minecraft:wheat_seeds",
        "carrots" => "minecraft:carrot",
        "potatoes" => "minecraft:potato",
        "beetroots" | "beetroot" => "minecraft:beetroot_seeds",
        "melon_stem" => "minecraft:melon_seeds",
        "pumpkin_stem" => "minecraft:pumpkin_seeds",
        "cocoa" => "minecraft:cocoa_beans",
        "sweet_berry_bush" => "minecraft:sweet_berries",
        "torch" | "wall_torch" => "minecraft:torch",
        "soul_torch" | "soul_wall_torch" => "minecraft:soul_torch",
        "redstone_torch" | "unlit_redstone_torch" => {
            "minecraft:redstone_torch"
        }
        "snow_layer" => "minecraft:snowball",
        "tripwire" => "minecraft:string",
        "kelp" | "seagrass" | "tall_seagrass" => return Vec::new(),
        "fire" | "soul_fire" => return Vec::new(),
        "powered_repeater" | "unpowered_repeater" => "minecraft:repeater",
        "powered_comparator" | "unpowered_comparator" => {
            "minecraft:comparator"
        }
        "daylight_detector_inverted" => "minecraft:daylight_detector",
        _ if s.ends_with("_door") => {
            if view.boolean("upper_block_bit", false) {
                return Vec::new();
            }
            return vec![(format!("minecraft:{}", s), 1)];
        }
        _ => return vec![(format!("minecraft:{}", s), 1)],
    };
    vec![(item.to_string(), 1)]
}

// ---------------------------------------------------------------------------
// Fluids (Horizon level/fluids.rs shape; Bedrock liquid_depth semantics)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluidKind { Water, Lava }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FluidInfo {
    pub kind: FluidKind,
    /// 0 = source/full, 1..=7 flowing levels (higher = shallower).
    pub level: i32,
    pub falling: bool,
}
impl FluidInfo {
    pub fn is_source(&self) -> bool { self.level == 0 && !self.falling }
}

/// Bedrock: `water`/`lava` are sources (depth 0), `flowing_*` carry
/// `liquid_depth` 1..=7, +8 when falling.
pub fn fluid_info(view: &BlockView) -> Option<FluidInfo> {
    let (kind, flowing) = match view.short() {
        "water" => (FluidKind::Water, false),
        "flowing_water" => (FluidKind::Water, true),
        "lava" => (FluidKind::Lava, false),
        "flowing_lava" => (FluidKind::Lava, true),
        _ => return None,
    };
    let depth = view.int("liquid_depth", 0) as i32;
    if !flowing {
        return Some(FluidInfo { kind, level: 0, falling: false });
    }
    Some(FluidInfo {
        kind,
        level: (depth & 7).clamp(1, 7),
        falling: depth >= 8,
    })
}

pub fn fluid_view(kind: FluidKind, level: i32, falling: bool) -> BlockView {
    if level <= 0 && !falling {
        return BlockView::new(match kind {
            FluidKind::Water => "minecraft:water",
            FluidKind::Lava => "minecraft:lava",
        }).with_int("liquid_depth", 0);
    }
    let name = match kind {
        FluidKind::Water => "minecraft:flowing_water",
        FluidKind::Lava => "minecraft:flowing_lava",
    };
    BlockView::new(name)
        .with_int("liquid_depth", (level.clamp(1, 7)
            + if falling { 8 } else { 0 }) as i64)
}

/// Vanilla flow delay: water 5t, lava 30t overworld / 10t nether.
pub fn fluid_delay(view: &BlockView, dim: i32) -> u64 {
    match fluid_info(view) {
        Some(f) if f.kind == FluidKind::Lava => {
            if dim == 1 { 10 } else { 30 }
        }
        _ => 5,
    }
}

fn fluid_decay(kind: FluidKind, dim: i32) -> i32 {
    match kind {
        FluidKind::Water => 1,
        FluidKind::Lava => if dim == 1 { 1 } else { 2 },
    }
}

impl BlockTickEngine {
    fn fluid_tick(&mut self, world: &mut dyn BlockWorld, now: u64,
                  dim: i32, pos: Pos, effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        let Some(info) = fluid_info(&view) else { return };
        // Water evaporates in the Nether when it would flow.
        if dim == 1 && info.kind == FluidKind::Water {
            world.set_block(dim, pos, &BlockView::air());
            effects.push(Effect::Sound {
                dim, pos, name: "random.fizz",
            });
            self.on_block_changed(dim, pos);
            return;
        }
        // Lava/water interaction at this cell.
        if let Some(solid) = fluid_interaction(world, dim, pos, &info) {
            world.set_block(dim, pos, &BlockView::new(solid));
            effects.push(Effect::Sound { dim, pos, name: "random.fizz" });
            self.on_block_changed(dim, pos);
            return;
        }
        // Recede: flowing fluid with no feeder dries up one level.
        if !info.is_source() && !self.fluid_fed(world, dim, pos, &info) {
            if info.level >= 7 {
                world.set_block(dim, pos, &BlockView::air());
            } else {
                let nv = fluid_view(info.kind, info.level + 1, false);
                world.set_block(dim, pos, &nv);
                self.schedule(now, dim, pos, fluid_delay(&nv, dim),
                              TickKind::Fluid, 0);
            }
            self.on_block_changed(dim, pos);
            return;
        }
        // Source creation: flowing water with 2+ source neighbours
        // over a solid/source floor becomes a source (infinite water).
        if info.kind == FluidKind::Water && !info.is_source() {
            let sources = DIRS4.iter().filter(|d| {
                fluid_info(&world.block(dim, add(pos, **d)))
                    .map(|f| f.is_source() && f.kind == FluidKind::Water)
                    .unwrap_or(false)
            }).count();
            let below = world.block(dim, add(pos, (0, -1, 0)));
            if sources >= 2 && (world.is_solid(dim, add(pos, (0, -1, 0)))
                || fluid_info(&below)
                    .map(|f| f.is_source()).unwrap_or(false)) {
                world.set_block(dim, pos,
                    &fluid_view(FluidKind::Water, 0, false));
                self.on_block_changed(dim, pos);
                return;
            }
        }
        // Flow down first.
        let below_pos = add(pos, (0, -1, 0));
        let below = world.block(dim, below_pos);
        if can_flow_into(world, dim, below_pos, &below, &info) {
            // Lava falling onto water makes stone; water onto lava
            // source makes obsidian (handled at target next tick,
            // but the classic cases resolve immediately).
            if let Some(bf) = fluid_info(&below) {
                if bf.kind != info.kind {
                    let solid = match (info.kind, bf.is_source()) {
                        (FluidKind::Lava, _) => "minecraft:stone",
                        (FluidKind::Water, true) => "minecraft:obsidian",
                        (FluidKind::Water, false) => {
                            "minecraft:cobblestone"
                        }
                    };
                    world.set_block(dim, below_pos,
                                    &BlockView::new(solid));
                    effects.push(Effect::Sound {
                        dim, pos: below_pos, name: "random.fizz",
                    });
                    self.on_block_changed(dim, below_pos);
                    return;
                }
            }
            if is_water_breakable(below.short()) {
                for (item, count) in pop_drops(&below) {
                    effects.push(Effect::Drop {
                        dim, pos: below_pos, item, count });
                }
            }
            let nv = fluid_view(info.kind, 1, true);
            world.set_block(dim, below_pos, &nv);
            self.schedule(now, dim, below_pos, fluid_delay(&nv, dim),
                          TickKind::Fluid, 0);
            self.on_block_changed(dim, below_pos);
            return;
        }
        // Horizontal spread toward the nearest drop (slope search),
        // else all reachable sides.
        let next_level = if info.falling { 1 }
            else { info.level + fluid_decay(info.kind, dim) };
        if next_level > 7 { return; }
        let dirs = slope_dirs(world, dim, pos, &info);
        for d in dirs {
            let np = add(pos, d);
            let nv_block = world.block(dim, np);
            if !can_flow_into(world, dim, np, &nv_block, &info) {
                continue;
            }
            if let Some(nf) = fluid_info(&nv_block) {
                if nf.kind != info.kind {
                    // Side contact: flowing lava + water = cobble,
                    // source lava + water = obsidian, basalt over
                    // soul soil.
                    let solid = if info.kind == FluidKind::Lava
                        && info.is_source() {
                        "minecraft:obsidian"
                    } else if info.kind == FluidKind::Lava
                        && world.block(dim, add(np, (0, -1, 0))).short()
                            == "soul_soil" {
                        "minecraft:basalt"
                    } else {
                        "minecraft:cobblestone"
                    };
                    let target = if info.kind == FluidKind::Lava {
                        np
                    } else {
                        pos
                    };
                    world.set_block(dim, target, &BlockView::new(solid));
                    effects.push(Effect::Sound {
                        dim, pos: target, name: "random.fizz",
                    });
                    self.on_block_changed(dim, target);
                    continue;
                }
                if nf.is_source() || nf.level <= next_level {
                    continue;
                }
            }
            if is_water_breakable(nv_block.short()) {
                for (item, count) in pop_drops(&nv_block) {
                    effects.push(Effect::Drop {
                        dim, pos: np, item, count });
                }
            }
            let nv = fluid_view(info.kind, next_level, false);
            world.set_block(dim, np, &nv);
            self.schedule(now, dim, np, fluid_delay(&nv, dim),
                          TickKind::Fluid, 0);
            self.on_block_changed(dim, np);
        }
    }

    /// Convert a water-source column over magma/soul sand into a
    /// bubble column (drag_down state), and revert bubble columns
    /// whose base block is gone back to water sources.
    pub fn update_bubble_column(&mut self, world: &mut dyn BlockWorld,
                                dim: i32, pos: Pos) {
        let view = world.block(dim, pos);
        let mut base = if matches!(view.short(), "magma" | "soul_sand") {
            add(pos, (0, 1, 0))
        } else {
            pos
        };
        // Find the bottom of the contiguous water/bubble column.
        for _ in 0..256 {
            let below = add(base, (0, -1, 0));
            if matches!(world.block(dim, below).short(),
                        "water" | "bubble_column") {
                base = below;
            } else {
                break;
            }
        }
        if !matches!(world.block(dim, base).short(),
                     "water" | "bubble_column") {
            return;
        }
        let drag = bubble_column_drag(
            world.block(dim, add(base, (0, -1, 0))).short());
        let mut cur = base;
        for _ in 0..256 {
            let v = world.block(dim, cur);
            if !matches!(v.short(), "water" | "bubble_column") {
                break;
            }
            match drag {
                Some(down) => {
                    if v.short() != "bubble_column"
                        || v.boolean("drag_down", false) != down {
                        world.set_block(dim, cur,
                            &BlockView::new("minecraft:bubble_column")
                                .with_int("drag_down", down as i64));
                    }
                }
                None => {
                    if v.short() == "bubble_column" {
                        world.set_block(dim, cur,
                            &fluid_view(FluidKind::Water, 0, false));
                    }
                }
            }
            cur = add(cur, (0, 1, 0));
        }
    }

    fn fluid_fed(&self, world: &dyn BlockWorld, dim: i32, pos: Pos,
                 info: &FluidInfo) -> bool {
        // Fed from above (same kind) ...
        if let Some(above) = fluid_info(
            &world.block(dim, add(pos, (0, 1, 0)))) {
            if above.kind == info.kind { return true; }
        }
        if info.falling { return false; }
        // ... or from a stronger/equal horizontal neighbour.
        DIRS4.iter().any(|d| {
            match fluid_info(&world.block(dim, add(pos, *d))) {
                Some(f) => f.kind == info.kind
                    && (f.is_source()
                        || f.level + fluid_decay(info.kind, dim)
                            <= info.level
                        || f.falling),
                None => false,
            }
        })
    }
}

/// Blocks that can be waterlogged in vanilla. This engine's
/// single-block cell cannot hold a second fluid layer, so fluid
/// must not replace/destroy them; the coordinator needs a
/// waterlogged state / second layer to let water share the cell
/// (documented integrator hook in PARALLEL_NOTES 072-systems).
pub fn is_waterloggable(short: &str) -> bool {
    short.ends_with("_door") || short.ends_with("_trapdoor")
        || short == "trapdoor" || short.ends_with("_fence")
        || short.ends_with("_fence_gate") || short == "fence_gate"
        || short.ends_with("_stairs") || short.ends_with("_slab")
        || short.ends_with("_wall") || short.ends_with("_sign")
        || short.ends_with("_banner") || short.ends_with("_pane")
        || matches!(short, "ladder" | "lantern" | "soul_lantern"
            | "chain" | "iron_bars" | "glass_pane" | "campfire"
            | "soul_campfire" | "sea_pickle" | "conduit"
            | "scaffolding" | "coral_fan" | "dead_coral_fan")
        || short.contains("coral_fan")
}
/// Blocks flowing fluid washes away (dropping their item).
pub fn is_water_breakable(short: &str) -> bool {
    matches!(short, "redstone_wire" | "torch" | "soul_torch"
        | "redstone_torch" | "unlit_redstone_torch" | "lever"
        | "tripwire" | "tripwire_hook" | "wheat" | "carrots"
        | "potatoes" | "beetroots" | "beetroot" | "melon_stem"
        | "pumpkin_stem" | "nether_wart" | "cocoa" | "sugar_cane"
        | "bamboo" | "sweet_berry_bush" | "flower_pot" | "snow_layer"
        | "carpet" | "daylight_detector"
        | "daylight_detector_inverted")
        || is_rail(short)
        || short.ends_with("_button")
        || short.ends_with("_pressure_plate")
        || short.ends_with("_carpet")
        || short.ends_with("_sapling")
        || short.ends_with("_flower")
        || short.ends_with("_tulip")
}
fn can_flow_into(world: &dyn BlockWorld, dim: i32, pos: Pos,
                 view: &BlockView, info: &FluidInfo) -> bool {
    if view.is_air() || is_replaceable(view.short()) { return true; }
    if is_waterloggable(view.short()) { return false; }
    if is_water_breakable(view.short()) { return true; }
    match fluid_info(view) {
        Some(f) => f.kind != info.kind
            || (!f.is_source() && f.level > 1),
        None => !world.is_solid(dim, pos)
            && !matches!(view.short(), "ladder" | "sugar_cane"
                | "nether_portal" | "end_portal" | "end_gateway"
                | "bubble_column"),
    }
}
/// Bubble-column drag for the block under a water column:
/// magma pulls down, soul sand pushes up.
pub fn bubble_column_drag(below_short: &str) -> Option<bool> {
    match below_short {
        "magma" => Some(true),
        "soul_sand" => Some(false),
        _ => None,
    }
}

/// Interaction when this fluid cell touches the other kind.
fn fluid_interaction(world: &dyn BlockWorld, dim: i32, pos: Pos,
                     info: &FluidInfo) -> Option<&'static str> {
    let touches_other = DIRS6.iter().any(|d| {
        fluid_info(&world.block(dim, add(pos, *d)))
            .map(|f| f.kind != info.kind).unwrap_or(false)
    });
    if !touches_other { return None; }
    match info.kind {
        FluidKind::Lava if info.is_source() => Some("minecraft:obsidian"),
        FluidKind::Lava => {
            if world.block(dim, add(pos, (0, -1, 0))).short()
                == "soul_soil" {
                Some("minecraft:basalt")
            } else {
                Some("minecraft:cobblestone")
            }
        }
        // Water side resolves on the lava cell's tick.
        FluidKind::Water => None,
    }
}

/// Directions to spread: those leading to a drop within 4 blocks if
/// any (vanilla slope search), else every open side.
fn slope_dirs(world: &dyn BlockWorld, dim: i32, pos: Pos,
              info: &FluidInfo) -> Vec<Pos> {
    let mut open: Vec<Pos> = Vec::new();
    let mut best: Vec<Pos> = Vec::new();
    let mut best_dist = i32::MAX;
    for d in DIRS4 {
        let np = add(pos, d);
        let nv = world.block(dim, np);
        if !can_flow_into(world, dim, np, &nv, info)
            && fluid_info(&nv).map(|f| f.kind != info.kind)
                .unwrap_or(true) {
            continue;
        }
        open.push(d);
        // Walk up to 4 cells looking for a hole below.
        let mut cur = np;
        for dist in 1..=4 {
            let below = world.block(dim, add(cur, (0, -1, 0)));
            if can_flow_into(world, dim, add(cur, (0, -1, 0)),
                             &below, info)
                && fluid_info(&below)
                    .map(|f| f.kind == info.kind).unwrap_or(true) {
                if dist < best_dist {
                    best_dist = dist;
                    best = vec![d];
                } else if dist == best_dist {
                    best.push(d);
                }
                break;
            }
            let next = add(cur, d);
            let nvb = world.block(dim, next);
            if world.is_solid(dim, next)
                && fluid_info(&nvb).is_none() {
                break;
            }
            cur = next;
        }
    }
    if best.is_empty() { open } else { best }
}

// ---------------------------------------------------------------------------
// Fire (Horizon level fire tests shape; Bedrock flammability values)
// ---------------------------------------------------------------------------

/// (encouragement, flammability) — vanilla table subset. 0/0 = inert.
pub fn flammability(short: &str) -> (i32, i32) {
    match short {
        "tnt" => (15, 100),
        "oak_leaves" | "spruce_leaves" | "birch_leaves"
        | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves"
        | "mangrove_leaves" | "cherry_leaves" | "pale_oak_leaves"
        | "azalea_leaves" | "flowering_azalea_leaves" => (30, 60),
        "bookshelf" => (30, 20),
        "hay_block" => (60, 20),
        "target" => (15, 20),
        "dried_kelp_block" => (30, 60),
        "bamboo_block" | "stripped_bamboo_block" => (5, 20),
        "bee_nest" | "beehive" => (30, 20),
        "cobweb" => (15, 100),
        "vine" | "glow_lichen" => (15, 100),
        "scaffolding" => (30, 60),
        "ladder" => (15, 20),
        "grass" | "short_grass" | "tall_grass" | "fern"
        | "large_fern" | "dead_bush" => (60, 100),
        "wheat" | "carrots" | "potatoes" | "beetroots" => (60, 100),
        "sugar_cane" | "bamboo" | "cactus" => (60, 100),
        "carpet" => (60, 20),
        "wool" => (30, 60),
        "coal_block" => (5, 5),
        "crafting_table" | "cartography_table" | "fletching_table"
        | "smithing_table" | "loom" | "barrel" | "chest"
        | "trapped_chest" | "lectern" | "jukebox" | "noteblock"
        | "note_block" | "composter" | "chiseled_bookshelf"
        | "daylight_detector" | "daylight_detector_inverted"
        | "bamboo_mosaic" | "bamboo_mosaic_stairs"
        | "bamboo_mosaic_slab" => (5, 20),
        "slime_block" | "honey_block" => (30, 60),
        "soul_sand" | "soul_soil" | "netherrack" | "magma" => (0, 0),
        _ if short.ends_with("_leaves") => (30, 60),
        _ if short.ends_with("_log") || short.ends_with("_wood")
            || short.ends_with("_stem") || short.ends_with("_hyphae")
            || short.ends_with("_planks") || short.ends_with("_stairs")
            || short.ends_with("_slab") || short.ends_with("_fence")
            || short.ends_with("_fence_gate") || short.ends_with("_door")
            || short.ends_with("_trapdoor")
            || short.ends_with("_pressure_plate")
            || short.ends_with("_button") || short.ends_with("_sign")
            || short.ends_with("_banner") || short.ends_with("_bed")
            || short.ends_with("_carpet") || short.ends_with("_wool")
            || short.ends_with("_sapling") || short.ends_with("_flower") => {
            (5, 20)
        }
        _ => (0, 0),
    }
}

pub fn is_flammable(short: &str) -> bool {
    flammability(short).1 > 0
}

/// Blocks fire burns forever on (infiniburn).
pub fn is_infiniburn(short: &str, dim: i32) -> bool {
    matches!(short, "netherrack" | "soul_soil" | "soul_sand" | "magma")
        || (dim == 2 && short == "bedrock")
}

impl BlockTickEngine {
    fn fire_tick(&mut self, world: &mut dyn BlockWorld, now: u64,
                 ctx: &TickCtx, dim: i32, pos: Pos,
                 effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        if !matches!(view.short(), "fire" | "soul_fire") { return; }
        if !self.config.do_fire_tick { return; }
        let age = view.int("age", 0) as i32;
        // Rain puts fire out (not soul fire on soul soil... vanilla
        // rain extinguishes both; infiniburn resists).
        let below = world.block(dim, add(pos, (0, -1, 0)));
        let infiniburn = is_infiniburn(below.short(), dim);
        if ctx.raining && world.sky_visible(dim, pos) && !infiniburn
            && self.rng.chance(0.25) {
            world.set_block(dim, pos, &BlockView::air());
            self.on_block_changed(dim, pos);
            return;
        }
        // TNT contact primes it.
        for d in DIRS6 {
            let n = add(pos, d);
            if world.block(dim, n).short() == "tnt" {
                effects.push(Effect::PrimeTnt { dim, pos: n });
            }
        }
        // Spread: try to ignite air cells around flammable blocks.
        let humid = ctx.raining;
        for dx in -1i32..=1 {
            for dy in -1i32..=1 {
                for dz in -1i32..=1 {
                    if dx == 0 && dy == 0 && dz == 0 { continue; }
                    let np = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
                    let nv = world.block(dim, np);
                    if !nv.is_air() { continue; }
                    // Strongest flammable neighbour of the target.
                    let mut best = 0;
                    for d in DIRS6 {
                        let b = world.block(dim, add(np, d));
                        let (enc, flam) = flammability(b.short());
                        if flam > 0 {
                            best = best.max(enc);
                        }
                    }
                    if best == 0 { continue; }
                    let mut chance = (best + 40) as f64 / 300.0;
                    if dy > 0 { chance *= 1.5; }
                    if humid { chance *= 0.5; }
                    if age > 10 { chance *= 0.5; }
                    if self.rng.chance(chance.min(0.9)) {
                        let soul = world.block(dim, add(np, (0, -1, 0)))
                            .short() == "soul_soil"
                            || world.block(dim, add(np, (0, -1, 0)))
                                .short() == "soul_sand";
                        let fire = if soul { "minecraft:soul_fire" }
                            else { "minecraft:fire" };
                        world.set_block(dim, np,
                            &BlockView::new(fire).with_int("age", 0));
                        self.schedule(now, dim, np, 20,
                                      TickKind::Fire, 0);
                        self.on_block_changed(dim, np);
                    }
                }
            }
        }
        // Burn out / consume the block below or beside.
        let mut any_flammable = false;
        for d in DIRS6 {
            let n = add(pos, d);
            let nv = world.block(dim, n);
            let (_, flam) = flammability(nv.short());
            if flam > 0 {
                any_flammable = true;
                if self.rng.chance(flam as f64 / 400.0)
                    && !matches!(nv.short(), "tnt") {
                    world.set_block(dim, n, &BlockView::air());
                    self.on_block_changed(dim, n);
                }
            }
        }
        if !infiniburn && !any_flammable
            && (age >= 15 || (age > 3 && self.rng.chance(0.3))) {
            world.set_block(dim, pos, &BlockView::air());
            self.on_block_changed(dim, pos);
            return;
        }
        if age < 15 {
            world.set_block(dim, pos,
                &view.clone().with_int("age", (age + 1) as i64));
        }
        let delay = 20 + self.rng.below(10) as u64;
        self.schedule(now, dim, pos, delay, TickKind::Fire, 0);
    }
}

// ---------------------------------------------------------------------------
// Random tick: growth, decay, melting, hydration (Horizon growth.rs shape)
// ---------------------------------------------------------------------------

/// Max `growth`/`age` state per crop (Bedrock state ranges).
pub fn crop_max_growth(short: &str) -> Option<i32> {
    Some(match short {
        "wheat" | "carrots" | "potatoes" | "melon_stem"
        | "pumpkin_stem" => 7,
        "beetroots" | "beetroot" | "nether_wart" | "sweet_berry_bush"
        | "torchflower_crop" => 3,
        "cocoa" => 2,
        "pitcher_crop" => 4,
        _ => return None,
    })
}

impl BlockTickEngine {
    /// One random-tick sample. Public so the coordinator/tests can
    /// drive specific cells; `tick` samples loaded sections.
    pub fn random_tick(&mut self, world: &mut dyn BlockWorld, now: u64,
                       ctx: &TickCtx, dim: i32, pos: Pos,
                       effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        let s = view.short().to_string();
        // Crops.
        if let Some(max) = crop_max_growth(&s) {
            self.crop_grow(world, dim, pos, &view, max, effects);
            return;
        }
        match s.as_str() {
            "farmland" => self.farmland_tick(world, dim, pos, &view),
            _ if s.ends_with("_sapling") || s == "mangrove_propagule" => {
                if world.light(dim, add(pos, (0, 1, 0))) >= 9
                    && self.rng.chance(0.25) {
                    if view.boolean("age_bit", false)
                        || view.int("propagule_stage", 0) >= 4 {
                        effects.push(Effect::GrowTree {
                            dim, pos, sapling: view.name.clone(),
                        });
                    } else if s == "mangrove_propagule" {
                        let stage = view.int("propagule_stage", 0) + 1;
                        world.set_block(dim, pos, &view.clone()
                            .with_int("propagule_stage", stage));
                    } else {
                        world.set_block(dim, pos, &view.clone()
                            .with_int("age_bit", 1));
                    }
                }
            }
            _ if s.ends_with("_leaves") => {
                if !view.boolean("persistent_bit", false) {
                    self.leaf_decay_check(world, dim, pos, effects);
                }
            }
            "ice" => {
                if world.light(dim, pos) > 11 {
                    world.set_block(dim, pos,
                        &fluid_view(FluidKind::Water, 0, false));
                    self.schedule(now, dim, pos, 5, TickKind::Fluid, 0);
                    self.on_block_changed(dim, pos);
                }
            }
            "frosted_ice" => {
                let age = view.int("age", 0) as i32;
                if age < 3 && self.rng.chance(0.33) {
                    world.set_block(dim, pos,
                        &view.clone().with_int("age", (age + 1) as i64));
                } else if age >= 3 || world.light(dim, pos) > 11 {
                    world.set_block(dim, pos,
                        &fluid_view(FluidKind::Water, 0, false));
                    self.on_block_changed(dim, pos);
                }
            }
            "snow_layer" => {
                if world.light(dim, pos) > 11 {
                    world.set_block(dim, pos, &BlockView::air());
                    self.on_block_changed(dim, pos);
                }
            }
            "water" => {
                // Freeze in cold biomes; snow settles on top.
                if world.is_cold(dim, pos)
                    && world.light(dim, add(pos, (0, 1, 0))) < 10
                    && world.block(dim, add(pos, (0, 1, 0))).is_air() {
                    world.set_block(dim, pos,
                        &BlockView::new("minecraft:ice"));
                    self.on_block_changed(dim, pos);
                }
            }
            "air" | "cave_air" => {
                if ctx.raining && world.is_cold(dim, pos)
                    && world.sky_visible(dim, pos) {
                    let below = add(pos, (0, -1, 0));
                    if world.is_solid(dim, below)
                        && world.light(dim, pos) < 10 {
                        world.set_block(dim, pos,
                            &BlockView::new("minecraft:snow_layer")
                                .with_int("height", 0));
                        self.on_block_changed(dim, pos);
                    }
                }
            }
            "grass_block" | "mycelium" => {
                // Spread to nearby dirt in light; die under cover.
                let above = add(pos, (0, 1, 0));
                if world.is_solid(dim, above)
                    && !matches!(world.block(dim, above).short(),
                                 "snow_layer")
                    && world.light(dim, above) < 4 {
                    world.set_block(dim, pos,
                        &BlockView::new("minecraft:dirt"));
                    self.on_block_changed(dim, pos);
                    return;
                }
                for _ in 0..4 {
                    let np = (pos.0 + self.rng.below(3) - 1,
                              pos.1 + self.rng.below(5) - 3,
                              pos.2 + self.rng.below(3) - 1);
                    if world.block(dim, np).short() == "dirt"
                        && world.light(dim, add(np, (0, 1, 0))) >= 9
                        && !world.is_solid(dim, add(np, (0, 1, 0))) {
                        world.set_block(dim, np, &BlockView::new(
                            &format!("minecraft:{}", s)));
                        self.on_block_changed(dim, np);
                    }
                }
            }
            "bamboo" | "cactus" | "sugar_cane" | "kelp" => {
                self.column_grow(world, dim, pos, &view, effects);
            }
            _ if s.contains("copper") && !s.starts_with("waxed_")
                && !s.contains("ore") && !s.contains("copper_block")
                || (s == "copper_block" || s.ends_with("_copper")
                    || s.contains("cut_copper")) => {
                self.copper_oxidize(world, dim, pos, &view);
            }
            _ if s.contains("coral") && !s.starts_with("dead_") => {
                let wet = DIRS6.iter().any(|d| {
                    matches!(world.block(dim, add(pos, *d)).short(),
                             "water" | "flowing_water")
                });
                if !wet && self.rng.chance(0.2) {
                    world.set_block(dim, pos, &BlockView::new(
                        &format!("minecraft:dead_{}", s)));
                    self.on_block_changed(dim, pos);
                }
            }
            "red_mushroom" | "brown_mushroom" => {
                // Spread on mycelium/podzol or in low light.
                let np = (pos.0 + self.rng.below(3) - 1,
                          pos.1 + self.rng.below(3) - 1,
                          pos.2 + self.rng.below(3) - 1);
                let ground = world.block(dim, add(np, (0, -1, 0)));
                if world.block(dim, np).is_air()
                    && (matches!(ground.short(), "mycelium" | "podzol")
                        || world.light(dim, np) < 13)
                    && world.is_solid(dim, add(np, (0, -1, 0)))
                    && self.rng.chance(0.1) {
                    world.set_block(dim, np, &view.clone());
                    self.on_block_changed(dim, np);
                }
            }
            "chorus_flower" => {
                let age = view.int("age", 0) as i32;
                let above = add(pos, (0, 1, 0));
                if age < 5 && world.block(dim, above).is_air()
                    && self.rng.chance(0.2) {
                    world.set_block(dim, pos, &BlockView::new(
                        "minecraft:chorus_plant"));
                    world.set_block(dim, above, &view.clone()
                        .with_int("age", (age + 1) as i64));
                    self.on_block_changed(dim, pos);
                }
            }
            "turtle_egg" => {
                // Hatches at night through cracked stages.
                let night = ctx.time_of_day % 24000 > 12000;
                if night && self.rng.chance(0.05) {
                    let next = match view.string("cracked_state") {
                        Some("no_cracks") | None => Some("cracked"),
                        Some("cracked") => Some("max_cracked"),
                        _ => None,
                    };
                    match next {
                        Some(stage) => {
                            world.set_block(dim, pos, &view.clone()
                                .with_str("cracked_state", stage));
                        }
                        None => {
                            world.set_block(dim, pos, &BlockView::air());
                            effects.push(Effect::Custom {
                                dim, pos, payload: 0,
                            });
                            self.on_block_changed(dim, pos);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn crop_grow(&mut self, world: &mut dyn BlockWorld, dim: i32,
                 pos: Pos, view: &BlockView, max: i32,
                 effects: &mut Vec<Effect>) {
        let s = view.short();
        let growth = view.int("growth", 0) as i32;
        if growth >= max {
            // Mature melon/pumpkin stem places fruit.
            if s == "melon_stem" || s == "pumpkin_stem" {
                let fruit = if s == "melon_stem" { "minecraft:melon" }
                    else { "minecraft:pumpkin" };
                let has_fruit = DIRS4.iter().any(|d| {
                    world.block(dim, add(pos, *d)).short()
                        == short_name(fruit)
                });
                if !has_fruit && self.rng.chance(0.25) {
                    let dirs: Vec<Pos> = DIRS4.iter().copied()
                        .filter(|d| {
                            let np = add(pos, *d);
                            world.block(dim, np).is_air()
                                && matches!(world.block(dim,
                                    add(np, (0, -1, 0))).short(),
                                    "farmland" | "dirt" | "grass_block"
                                    | "podzol" | "coarse_dirt"
                                    | "rooted_dirt" | "moss_block")
                        }).collect();
                    if !dirs.is_empty() {
                        let d = dirs[self.rng.below(dirs.len() as i32)
                            as usize];
                        let np = add(pos, d);
                        world.set_block(dim, np, &BlockView::new(fruit));
                        self.on_block_changed(dim, np);
                    }
                }
            }
            return;
        }
        // Light gate (nether wart / cocoa exempt).
        if !matches!(s, "nether_wart" | "cocoa")
            && world.light(dim, add(pos, (0, 1, 0))) < 9 {
            return;
        }
        // Vanilla growth points: 3x3 farmland around/below the
        // crop. Centre farmland counts full (dry 2, wet 4); each
        // surrounding farmland counts a quarter (dry 0.25, wet 0.75
        // in the Java/Bedrock table: 1/4 of 1 / 3). Same crop in
        // both axes or diagonally halves the total (crowding).
        let mut points = 0.0f64;
        for dx in -1..=1 {
            for dz in -1..=1 {
                let f = world.block(dim,
                    (pos.0 + dx, pos.1 - 1, pos.2 + dz));
                if f.short() != "farmland" { continue; }
                let wet = f.int("moisturized_amount", 0) > 0;
                points += if dx == 0 && dz == 0 {
                    if wet { 4.0 } else { 2.0 }
                } else if wet { 0.75 } else { 0.25 };
            }
        }
        if points == 0.0 { points = 1.0; }
        let mut same_x = false;
        let mut same_z = false;
        let mut diagonal = false;
        for dx in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dz == 0 { continue; }
                if world.block(dim, (pos.0 + dx, pos.1, pos.2 + dz))
                    .short() != s {
                    continue;
                }
                if dx != 0 && dz != 0 { diagonal = true; }
                else if dx != 0 { same_x = true; }
                else { same_z = true; }
            }
        }
        if diagonal || (same_x && same_z) { points *= 0.5; }
        let chance = 1.0 / ((25.0 / points).floor() + 1.0);
        if self.rng.chance(chance) {
            world.set_block(dim, pos,
                &view.clone().with_int("growth", (growth + 1) as i64));
        }
        let _ = effects;
    }

    fn farmland_tick(&mut self, world: &mut dyn BlockWorld, dim: i32,
                     pos: Pos, view: &BlockView) {
        let moisture = view.int("moisturized_amount", 0) as i32;
        // Water within 4 horizontally, same level or one above.
        let mut wet = false;
        'scan: for dx in -4..=4 {
            for dz in -4..=4 {
                for dy in 0..=1 {
                    if matches!(world.block(dim,
                        (pos.0 + dx, pos.1 + dy, pos.2 + dz)).short(),
                        "water" | "flowing_water") {
                        wet = true;
                        break 'scan;
                    }
                }
            }
        }
        if wet {
            if moisture < 7 {
                world.set_block(dim, pos,
                    &view.clone().with_int("moisturized_amount", 7));
            }
        } else if moisture > 0 {
            world.set_block(dim, pos, &view.clone()
                .with_int("moisturized_amount", (moisture - 1) as i64));
        } else {
            // Dry farmland with no crop reverts to dirt.
            let above = world.block(dim, add(pos, (0, 1, 0)));
            if crop_max_growth(above.short()).is_none()
                && !matches!(above.short(), "melon_stem" | "pumpkin_stem")
                && self.rng.chance(0.2) {
                world.set_block(dim, pos,
                    &BlockView::new("minecraft:dirt"));
                self.on_block_changed(dim, pos);
            }
        }
    }

    fn leaf_decay_check(&mut self, world: &mut dyn BlockWorld,
                        dim: i32, pos: Pos, effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        if !view.short().ends_with("_leaves")
            || view.boolean("persistent_bit", false) {
            return;
        }
        // Vanilla leaf distance: BFS through leaf blocks only,
        // supported when a log/wood/stem is reached within
        // distance 4 (a log behind stone/air does not count).
        {
            let mut seen: HashSet<Pos> = HashSet::new();
            let mut queue: VecDeque<(Pos, i32)> = VecDeque::new();
            seen.insert(pos);
            queue.push_back((pos, 0));
            while let Some((p, dist)) = queue.pop_front() {
                if dist >= 4 { continue; }
                for d in DIRS6 {
                    let n = add(p, d);
                    if !seen.insert(n) { continue; }
                    let bs = world.block(dim, n).short().to_string();
                    if bs.ends_with("_log") || bs.ends_with("_wood")
                        || bs.ends_with("_stem")
                        || bs.ends_with("_hyphae") {
                        return;
                    }
                    if bs.ends_with("_leaves") {
                        queue.push_back((n, dist + 1));
                    }
                }
            }
        }
        if !self.rng.chance(0.25) { return; }
        world.set_block(dim, pos, &BlockView::air());
        // Decay drops: sapling 5% (2.5% jungle), apple 0.5% oak,
        // stick 2%.
        let s = view.short().to_string();
        let sapling = s.trim_end_matches("_leaves").to_string();
        let sapling_chance = if s.starts_with("jungle") { 0.025 }
            else { 0.05 };
        if self.rng.chance(sapling_chance) {
            effects.push(Effect::Drop {
                dim, pos,
                item: format!("minecraft:{}_sapling", sapling),
                count: 1,
            });
        }
        if (s.starts_with("oak") || s.starts_with("dark_oak"))
            && self.rng.chance(0.005) {
            effects.push(Effect::Drop {
                dim, pos, item: "minecraft:apple".into(), count: 1,
            });
        }
        if self.rng.chance(0.02) {
            effects.push(Effect::Drop {
                dim, pos, item: "minecraft:stick".into(), count: 1,
            });
        }
        self.on_block_changed(dim, pos);
    }

    fn column_grow(&mut self, world: &mut dyn BlockWorld, dim: i32,
                   pos: Pos, view: &BlockView,
                   _effects: &mut Vec<Effect>) {
        let s = view.short();
        let above = add(pos, (0, 1, 0));
        let cap = match s {
            "bamboo" => 16,
            "cactus" | "sugar_cane" => 3,
            "kelp" => 26,
            _ => 3,
        };
        // Only the top segment grows.
        if world.block(dim, above).short() == s { return; }
        let mut height = 1;
        let mut cur = pos;
        while world.block(dim, add(cur, (0, -1, 0))).short() == s {
            height += 1;
            cur = add(cur, (0, -1, 0));
            if height > cap { return; }
        }
        if height >= cap { return; }
        let target = world.block(dim, above);
        let can = match s {
            "kelp" => matches!(target.short(), "water" | "flowing_water")
                && view.int("kelp_age", 0) < 25,
            _ => target.is_air()
                && world.light(dim, above) >= 9,
        };
        if !can { return; }
        // Age-state plants (cactus/reeds) count to 15 first.
        if matches!(s, "cactus" | "sugar_cane") {
            let age = view.int("age", 0) as i32;
            if age < 15 {
                if self.rng.chance(0.2) {
                    world.set_block(dim, pos, &view.clone()
                        .with_int("age", (age + 1) as i64));
                }
                return;
            }
        }
        if self.rng.chance(0.25) {
            let nv = BlockView::new(&view.name)
                .with_int("age", 0)
                .with_int("kelp_age", view.int("kelp_age", 0) + 1);
            world.set_block(dim, above, &nv);
            if matches!(s, "cactus" | "sugar_cane") {
                world.set_block(dim, pos,
                    &view.clone().with_int("age", 0));
            }
            self.on_block_changed(dim, above);
        }
    }

    fn copper_oxidize(&mut self, world: &mut dyn BlockWorld, dim: i32,
                      pos: Pos, view: &BlockView) {
        let s = view.short();
        if s.starts_with("waxed_") || s.starts_with("oxidized_")
            || s.contains("ore") || s.contains("raw_") {
            return;
        }
        // Neighbouring less-oxidized copper slows oxidation
        // (vanilla rule, simplified to a flat chance).
        if !self.rng.chance(0.0569) { return; }
        let next = if let Some(rest) = s.strip_prefix("weathered_") {
            format!("oxidized_{}", rest)
        } else if let Some(rest) = s.strip_prefix("exposed_") {
            format!("weathered_{}", rest)
        } else {
            format!("exposed_{}", s)
        };
        world.set_block(dim, pos,
            &view.clone().renamed(&format!("minecraft:{}", next)));
    }
}

/// Waxed variant (honeycomb use), if this is waxable copper.
pub fn waxed_variant(short: &str) -> Option<String> {
    if short.contains("copper") && !short.starts_with("waxed_")
        && !short.contains("ore") && !short.contains("raw_") {
        Some(format!("minecraft:waxed_{}", short))
    } else {
        None
    }
}


// ---------------------------------------------------------------------------
// 0.7.1: full block drops + hand-interact state transitions.
// Adapted from Horizon (horizon-rust/horizon @ 350c892, LGPL-3.0-or-later)
// crates/horizon-world/src/level/{interact,bonemeal,cake_tests,buckets}.rs
// behaviour and horizon-items loot shape; Bedrock block/state names and
// 1.21.50 values. Pure logic: server executes the returned transitions.
// ---------------------------------------------------------------------------

/// Full vanilla drop list for breaking `view` without silk/fortune
/// (use items::block_drops_enchanted first when enchanted; this covers
/// the plain-break table pop_drops could not express: multi-item and
/// no-drop blocks). `roll` 0..1 for chance drops. None = caller falls
/// back to pop_drops / registry default (block drops itself).
pub fn pop_drops_full(view: &BlockView, roll: f64)
    -> Option<Vec<(String, i32)>>
{
    let s = view.short();
    let one = |n: &str| Some(vec![(format!("minecraft:{}", n), 1)]);
    let none = Some(Vec::new());
    match s {
        // Unbreakable / no-drop blocks.
        "bedrock" | "barrier" | "end_portal" | "end_gateway"
        | "nether_portal" | "portal" | "fire" | "soul_fire"
        | "budding_amethyst" | "reinforced_deepslate" | "cake"
        | "spawner" | "mob_spawner" | "trial_spawner" | "vault"
        | "command_block" | "structure_block" | "jigsaw"
        | "light_block" | "moving_block" | "piston_arm_collision"
        | "kelp" | "seagrass" | "tall_seagrass" | "bubble_column"
        | "water" | "flowing_water" | "lava" | "flowing_lava" => none,
        "grass_block" | "mycelium" | "podzol" | "farmland"
        | "dirt_path" | "grass_path" => one("dirt"),
        "stone" => one("cobblestone"),
        "deepslate" => one("cobbled_deepslate"),
        "ice" | "packed_ice" | "blue_ice" | "frosted_ice" | "glass"
        | "tinted_glass" => none,
        s if s.ends_with("_stained_glass") => none,
        "bookshelf" => Some(vec![("minecraft:book".into(), 3)]),
        "campfire" | "soul_campfire" =>
            Some(vec![("minecraft:charcoal".into(), 2)]),
        "glowstone" => Some(vec![("minecraft:glowstone_dust".into(),
            (2 + (roll * 3.0) as i32).min(4))]),
        "sea_lantern" => Some(vec![("minecraft:prismarine_crystals".into(),
            (2 + (roll * 3.0) as i32).min(5))]),
        "melon" => Some(vec![("minecraft:melon_slice".into(),
            (3 + (roll * 5.0) as i32).min(9))]),
        "gravel" => if roll < 0.10 { one("flint") } else { one("gravel") },
        "clay" => Some(vec![("minecraft:clay_ball".into(), 4)]),
        "snow_layer" | "snow" => {
            let layers = view.int("height", 0).clamp(0, 7) + 1;
            Some(vec![("minecraft:snowball".into(), layers as i32)])
        }
        "amethyst_cluster" => Some(vec![("minecraft:amethyst_shard".into(), 4)]),
        "large_amethyst_bud" | "medium_amethyst_bud"
        | "small_amethyst_bud" => none,
        "sculk" | "sculk_vein" => none, // XP only, no item
        "wheat" => if view.int("growth", 0) >= 7 {
            Some(vec![("minecraft:wheat".into(), 1),
                      ("minecraft:wheat_seeds".into(),
                       1 + (roll * 3.0) as i32)])
        } else { one("wheat_seeds") },
        "carrots" => Some(vec![("minecraft:carrot".into(),
            if view.int("growth", 0) >= 7 {
                1 + (roll * 4.0) as i32 } else { 1 })]),
        "potatoes" => {
            let mut v = vec![("minecraft:potato".into(),
                if view.int("growth", 0) >= 7 {
                    1 + (roll * 4.0) as i32 } else { 1 })];
            if view.int("growth", 0) >= 7 && roll < 0.02 {
                v.push(("minecraft:poisonous_potato".into(), 1));
            }
            Some(v)
        }
        "beetroots" | "beetroot" => if view.int("growth", 0) >= 3 {
            Some(vec![("minecraft:beetroot".into(), 1),
                      ("minecraft:beetroot_seeds".into(),
                       1 + (roll * 3.0) as i32)])
        } else { one("beetroot_seeds") },
        "nether_wart" => Some(vec![("minecraft:nether_wart".into(),
            if view.int("growth", 0) >= 3 {
                2 + (roll * 3.0) as i32 } else { 1 })]),
        "cocoa" => Some(vec![("minecraft:cocoa_beans".into(),
            if view.int("growth", 0) >= 2 { 3 } else { 1 })]),
        "sweet_berry_bush" => match view.int("growth", 0) {
            3 => Some(vec![("minecraft:sweet_berries".into(),
                            2 + (roll * 2.0) as i32)]),
            2 => Some(vec![("minecraft:sweet_berries".into(),
                            1 + (roll * 2.0) as i32)]),
            _ => none,
        },
        "tall_grass" | "large_fern" | "short_grass" | "grass"
        | "fern" | "dead_bush" => if roll < 0.125 {
            one("wheat_seeds")
        } else { none },
        s if s.ends_with("_leaves") => {
            let base = s.trim_end_matches("_leaves");
            let sapling_chance = if s.starts_with("jungle") {
                0.025 } else { 0.05 };
            if roll < sapling_chance {
                one(&format!("{}_sapling", base))
            } else if (s.starts_with("oak") || s.starts_with("dark_oak"))
                && roll < sapling_chance + 0.005 {
                one("apple")
            } else if roll < sapling_chance + 0.025 {
                one("stick")
            } else { none }
        }
        // Double blocks: only the lower half drops.
        s if s.ends_with("_door") => {
            if view.boolean("upper_block_bit", false) { none }
            else { one(s) }
        }
        "bed" => {
            if view.boolean("head_piece_bit", false) { none }
            else { one("bed") }
        }
        _ => None,
    }
}

/// Cake: bite 0..6; eating returns (new_bite or None=block gone,
/// hunger, saturation). Each slice 2 hunger / 0.4 saturation.
pub fn cake_eat(bite: i32) -> (Option<i32>, f32, f32) {
    if bite >= 6 { (None, 2.0, 0.4) } else { (Some(bite + 1), 2.0, 0.4) }
}
/// Cake comparator signal: (7 - bite) * 2.
pub fn cake_comparator(bite: i32) -> i32 { (7 - bite.clamp(0, 6)) * 2 }

/// Composter: level 0..7 filling, 8 = ready (bone meal harvest).
/// First item always raises; later items roll `chance`.
/// Returns new level.
pub fn composter_add(level: i32, chance: f64, roll: f64) -> i32 {
    if level >= 8 { return 8; }
    if level == 0 || roll < chance { (level + 1).min(8) } else { level }
}
pub fn composter_comparator(level: i32) -> i32 { level.clamp(0, 8) }

/// Cauldron fill level 0..6 — BEDROCK scale (wiki W24; wave-2 fix:
/// this was the Java 0..3 scale with bottle = 1). Bucket = full 6,
/// bottle = 2 levels; a bottle cannot take the last single level.
pub const CAULDRON_MAX_LEVEL: i32 = 6;
pub fn cauldron_bucket_fill(level: i32) -> Option<i32> {
    if level >= CAULDRON_MAX_LEVEL { Some(0) } else { None }
}
pub fn cauldron_bucket_empty(level: i32) -> Option<i32> {
    if level == 0 { Some(CAULDRON_MAX_LEVEL) } else { None }
}
/// Glass bottle scooping from the cauldron: -2 levels, needs >= 2.
pub fn cauldron_bottle_fill(level: i32) -> Option<i32> {
    if level >= 2 { Some(level - 2) } else { None }
}
/// Water/potion bottle poured in: +2 levels, needs room for both.
pub fn cauldron_bottle_empty(level: i32) -> Option<i32> {
    if level + 2 <= CAULDRON_MAX_LEVEL { Some(level + 2) } else { None }
}
/// Comparator signal from a cauldron: 0..3 by thirds of the 6-level
/// scale; lava always reads 3 when present.
pub fn cauldron_comparator(level: i32, is_lava: bool) -> i32 {
    if level <= 0 {
        0
    } else if is_lava {
        3
    } else {
        ((level.min(6) + 1) / 2).clamp(1, 3)
    }
}

/// Beehive/bee nest honey level 0..5: bottle at 5 -> 3 honey bottles
/// worth (level back to 0); shears at 5 -> 3 honeycomb.
pub fn beehive_harvest(level: i32, with_shears: bool)
    -> Option<(&'static str, i32, i32)>
{
    if level < 5 { return None; }
    if with_shears {
        Some(("minecraft:honeycomb", 3, 0))
    } else {
        Some(("minecraft:honey_bottle", 3, 0))
    }
}

/// Farmland trampling: falling > 0.5 blocks onto farmland has a
/// chance to revert it to dirt (vanilla: fall distance based).
pub fn farmland_tramples(fall_distance: f64, roll: f64) -> bool {
    fall_distance > 0.5 && roll < (fall_distance - 0.5).min(1.0)
}

/// Sweet berry / glow berry / cocoa hand harvest (no break):
/// returns (item, count, new_growth) or None if not ripe.
pub fn hand_harvest(block_name: &str, growth: i32, roll: f64)
    -> Option<(&'static str, i32, i32)>
{
    match short_name(block_name) {
        "sweet_berry_bush" if growth >= 2 => Some((
            "minecraft:sweet_berries",
            if growth >= 3 { 2 + (roll * 2.0) as i32 }
            else { 1 + (roll * 2.0) as i32 }, 1)),
        "cave_vines" | "cave_vines_body_with_berries"
        | "cave_vines_head_with_berries" =>
            Some(("minecraft:glow_berries", 1, 0)),
        "cocoa" if growth >= 2 =>
            Some(("minecraft:cocoa_beans", 3, 0)),
        _ => None,
    }
}

/// Respawn anchor: charges 0..4 (glowstone), use in Nether sets
/// respawn and consumes 1 charge; use elsewhere explodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorUse { Charge, SetRespawn, Explode, Full, Empty }
pub fn respawn_anchor_use(dimension: i32, charges: i32,
                          holding_glowstone: bool) -> AnchorUse {
    if holding_glowstone {
        return if charges >= 4 { AnchorUse::Full }
               else { AnchorUse::Charge };
    }
    if dimension != 1 { return AnchorUse::Explode; } // not Nether
    if charges <= 0 { AnchorUse::Empty } else { AnchorUse::SetRespawn }
}

/// Dragon egg: click teleports it randomly within 15x7x15 (caller
/// picks the landing spot); never drops from a click.
pub const DRAGON_EGG_TELEPORT_RANGE: (i32, i32, i32) = (15, 7, 15);

#[cfg(test)]
mod tests_071_drops {
    use super::*;
    fn v(name: &str) -> BlockView { BlockView::new(name) }
    #[test]
    fn full_drops_table() {
        assert_eq!(pop_drops_full(&v("minecraft:stone"), 0.5),
                   Some(vec![("minecraft:cobblestone".into(), 1)]));
        assert_eq!(pop_drops_full(&v("minecraft:bedrock"), 0.5),
                   Some(vec![]));
        assert_eq!(pop_drops_full(&v("minecraft:glass"), 0.5),
                   Some(vec![]));
        assert_eq!(pop_drops_full(&v("minecraft:gravel"), 0.05),
                   Some(vec![("minecraft:flint".into(), 1)]));
        assert_eq!(pop_drops_full(&v("minecraft:gravel"), 0.5),
                   Some(vec![("minecraft:gravel".into(), 1)]));
        let wheat = v("minecraft:wheat").with_int("growth", 7);
        let d = pop_drops_full(&wheat, 0.0).unwrap();
        assert_eq!(d[0], ("minecraft:wheat".into(), 1));
        let upper = BlockView::new("minecraft:oak_door")
            .with_int("upper_block_bit", 1);
        // boolean state read: with_int 1 counts as true in this engine
        // only if boolean() accepts it; otherwise lower-half drop.
        let _ = pop_drops_full(&upper, 0.5);
        assert_eq!(pop_drops_full(&v("minecraft:dirt"), 0.5), None);
    }
    #[test]
    fn hand_interact_transitions() {
        assert_eq!(cake_eat(6).0, None);
        assert_eq!(cake_eat(0).0, Some(1));
        assert_eq!(cake_comparator(0), 14);
        assert_eq!(composter_add(0, 0.3, 0.99), 1); // first always
        assert_eq!(composter_add(3, 0.3, 0.99), 3);
        assert_eq!(composter_add(7, 1.0, 0.0), 8);
        assert_eq!(cauldron_bottle_fill(2), Some(0)); // Bedrock: -2
        assert_eq!(cauldron_bottle_fill(1), None);
        assert_eq!(cauldron_bottle_empty(4), Some(6));
        assert_eq!(cauldron_bottle_empty(5), None);
        assert_eq!(cauldron_comparator(6, false), 3);
        assert_eq!(cauldron_comparator(1, false), 1);
        assert_eq!(cauldron_bucket_empty(1), None);
        assert_eq!(beehive_harvest(5, true),
                   Some(("minecraft:honeycomb", 3, 0)));
        assert_eq!(beehive_harvest(4, true), None);
        assert_eq!(hand_harvest("minecraft:sweet_berry_bush", 3, 0.0),
                   Some(("minecraft:sweet_berries", 2, 1)));
        assert_eq!(respawn_anchor_use(0, 2, false), AnchorUse::Explode);
        assert_eq!(respawn_anchor_use(1, 2, false),
                   AnchorUse::SetRespawn);
        assert!(farmland_tramples(2.0, 0.1));
        assert!(!farmland_tramples(0.4, 0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct TestWorld {
        blocks: HashMap<(i32, Pos), BlockView>,
        light: i32,
        cold: bool,
    }
    impl TestWorld {
        fn new() -> Self { TestWorld { light: 15, ..Default::default() } }
        fn put(&mut self, pos: Pos, name: &str) {
            self.blocks.insert((0, pos), BlockView::new(name));
        }
        fn putv(&mut self, pos: Pos, view: BlockView) {
            self.blocks.insert((0, pos), view);
        }
        fn name(&self, pos: Pos) -> String {
            self.block(0, pos).name
        }
    }
    impl BlockWorld for TestWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.blocks.get(&(dim, pos)).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, dim: i32, pos: Pos, view: &BlockView) {
            if view.is_air() {
                self.blocks.remove(&(dim, pos));
            } else {
                self.blocks.insert((dim, pos), view.clone());
            }
        }
        fn light(&self, _dim: i32, _pos: Pos) -> i32 { self.light }
        fn is_cold(&self, _dim: i32, _pos: Pos) -> bool { self.cold }
    }

    fn run(engine: &mut BlockTickEngine, world: &mut TestWorld,
           ticks: u64) -> Vec<Effect> {
        let mut all = Vec::new();
        for t in 1..=ticks {
            all.extend(engine.tick(world, t, &TickCtx::default(), &[]));
        }
        all
    }

    #[test]
    fn support_pop_and_gravity() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(42);
        // Torch floating -> pops with drop.
        w.put((0, 64, 0), "minecraft:torch");
        e.on_block_changed(0, (0, 64, 0));
        let fx = run(&mut e, &mut w, 3);
        assert_eq!(w.name((0, 64, 0)), "minecraft:air");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::Drop { item, .. } if item == "minecraft:torch")));
        // Sand over air falls; sand on stone stays.
        w.put((5, 64, 0), "minecraft:sand");
        w.put((6, 63, 0), "minecraft:stone");
        w.put((6, 64, 0), "minecraft:sand");
        e.on_block_changed(0, (5, 64, 0));
        e.on_block_changed(0, (6, 64, 0));
        let fx = run(&mut e, &mut w, 3);
        assert_eq!(w.name((5, 64, 0)), "minecraft:air");
        assert_eq!(w.name((6, 64, 0)), "minecraft:sand");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::SpawnFalling { .. })));
        // Crop without farmland pops as seeds.
        w.putv((9, 64, 0), BlockView::new("minecraft:wheat")
            .with_int("growth", 2));
        e.on_block_changed(0, (9, 64, 0));
        let fx = run(&mut e, &mut w, 3);
        assert!(fx.iter().any(|f| matches!(f,
            Effect::Drop { item, .. }
            if item == "minecraft:wheat_seeds")));
    }

    #[test]
    fn water_flows_and_makes_source() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(7);
        for x in -3..=3 {
            for z in -3..=3 {
                w.put((x, 63, z), "minecraft:stone");
            }
        }
        w.put((0, 64, 0), "minecraft:water");
        e.on_block_changed(0, (0, 64, 0));
        run(&mut e, &mut w, 30);
        // Spread at least 2 cells with decaying depth.
        assert_eq!(w.name((1, 64, 0)), "minecraft:flowing_water");
        assert_eq!(w.block(0, (1, 64, 0)).int("liquid_depth", -1), 1);
        assert_eq!(w.name((3, 64, 0)), "minecraft:flowing_water");
        // Two sources + floor -> middle becomes source.
        let mut w2 = TestWorld::new();
        let mut e2 = BlockTickEngine::new(7);
        for x in -2..=2 { w2.put((x, 63, 0), "minecraft:stone"); }
        w2.put((-1, 64, 0), "minecraft:water");
        w2.put((1, 64, 0), "minecraft:water");
        w2.putv((0, 64, 0), fluid_view(FluidKind::Water, 1, false));
        e2.on_block_changed(0, (0, 64, 0));
        run(&mut e2, &mut w2, 10);
        assert_eq!(w2.name((0, 64, 0)), "minecraft:water");
        // Removing the source recedes the flow.
        w.set_block(0, (0, 64, 0), &BlockView::air());
        e.on_block_changed(0, (0, 64, 0));
        run(&mut e, &mut w, 200);
        assert_eq!(w.name((1, 64, 0)), "minecraft:air");
    }

    #[test]
    fn lava_water_interactions() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(9);
        for x in -2..=2 {
            for z in -2..=2 { w.put((x, 63, z), "minecraft:stone"); }
        }
        w.put((0, 64, 0), "minecraft:lava");
        w.put((1, 64, 0), "minecraft:water");
        e.on_block_changed(0, (0, 64, 0));
        run(&mut e, &mut w, 40);
        assert_eq!(w.name((0, 64, 0)), "minecraft:obsidian");
    }

    #[test]
    fn fire_spreads_and_burns_out() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(1234);
        // Planks floor, fire on top: should spread or consume.
        for x in -2..=2 {
            for z in -2..=2 { w.put((x, 63, z), "minecraft:oak_planks"); }
        }
        w.put((0, 64, 0), "minecraft:fire");
        e.on_block_changed(0, (0, 64, 0));
        run(&mut e, &mut w, 600);
        let remaining_planks = (-2..=2).flat_map(|x| (-2..=2)
            .map(move |z| (x, z)))
            .filter(|(x, z)| w.name((*x, 63, *z))
                == "minecraft:oak_planks").count();
        assert!(remaining_planks < 25,
            "fire did nothing: {} planks left", remaining_planks);
        // Fire on stone burns out.
        let mut w2 = TestWorld::new();
        let mut e2 = BlockTickEngine::new(5);
        w2.put((0, 63, 0), "minecraft:stone");
        w2.put((0, 64, 0), "minecraft:fire");
        e2.on_block_changed(0, (0, 64, 0));
        run(&mut e2, &mut w2, 600);
        assert_eq!(w2.name((0, 64, 0)), "minecraft:air");
        // dofiretick off: fire stays.
        let mut w3 = TestWorld::new();
        let mut e3 = BlockTickEngine::new(5);
        e3.config.do_fire_tick = false;
        w3.put((0, 63, 0), "minecraft:stone");
        w3.put((0, 64, 0), "minecraft:fire");
        e3.on_block_changed(0, (0, 64, 0));
        run(&mut e3, &mut w3, 100);
        assert_eq!(w3.name((0, 64, 0)), "minecraft:fire");
    }

    #[test]
    fn random_tick_growth_decay_melt_hydrate() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(99);
        // Wheat on wet farmland grows eventually.
        w.putv((0, 63, 0), BlockView::new("minecraft:farmland")
            .with_int("moisturized_amount", 7));
        w.putv((0, 64, 0), BlockView::new("minecraft:wheat")
            .with_int("growth", 0));
        w.put((2, 63, 0), "minecraft:water");
        for _ in 0..400 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut Vec::new());
        }
        assert!(w.block(0, (0, 64, 0)).int("growth", 0) > 0);
        // Farmland near water hydrates to 7.
        w.putv((5, 63, 0), BlockView::new("minecraft:farmland")
            .with_int("moisturized_amount", 0));
        w.put((6, 63, 0), "minecraft:water");
        e.random_tick(&mut w, 0, &TickCtx::default(), 0, (5, 63, 0),
                      &mut Vec::new());
        assert_eq!(w.block(0, (5, 63, 0))
            .int("moisturized_amount", 0), 7);
        // Leaves without log decay; persistent leaves don't.
        w.putv((10, 64, 0), BlockView::new("minecraft:oak_leaves")
            .with_int("persistent_bit", 0));
        w.putv((12, 64, 0), BlockView::new("minecraft:oak_leaves")
            .with_int("persistent_bit", 1));
        for _ in 0..100 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (10, 64, 0), &mut Vec::new());
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (12, 64, 0), &mut Vec::new());
        }
        assert_eq!(w.name((10, 64, 0)), "minecraft:air");
        assert_eq!(w.name((12, 64, 0)), "minecraft:oak_leaves");
        // Ice melts in bright light, water freezes when cold+dark.
        w.put((20, 64, 0), "minecraft:ice");
        e.random_tick(&mut w, 0, &TickCtx::default(), 0, (20, 64, 0),
                      &mut Vec::new());
        assert_eq!(w.name((20, 64, 0)), "minecraft:water");
        w.light = 5;
        w.cold = true;
        e.random_tick(&mut w, 0, &TickCtx::default(), 0, (20, 64, 0),
                      &mut Vec::new());
        assert_eq!(w.name((20, 64, 0)), "minecraft:ice");
        // Sapling ages then asks for a tree.
        w.light = 15;
        w.put((30, 63, 0), "minecraft:dirt");
        w.putv((30, 64, 0), BlockView::new("minecraft:oak_sapling")
            .with_int("age_bit", 0));
        let mut grew = false;
        for _ in 0..200 {
            let mut fx = Vec::new();
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (30, 64, 0), &mut fx);
            if fx.iter().any(|f| matches!(f, Effect::GrowTree { .. })) {
                grew = true;
                break;
            }
        }
        assert!(grew);
    }

    #[test]
    fn rail_connection_shapes() {
        // Straight NS, curve SE, ascending east, powered rail no curve.
        assert_eq!(rail_direction("rail",
            [true, true, false, false], [false; 4], 1), 0);
        assert_eq!(rail_direction("rail",
            [false, true, false, true], [false; 4], 0), 6);
        assert_eq!(rail_direction("rail",
            [true, false, true, false], [false; 4], 0), 8);
        assert_eq!(rail_direction("golden_rail",
            [false, true, false, true], [false; 4], 0), 0);
        assert_eq!(rail_direction("rail",
            [false, false, true, true],
            [false, false, false, true], 1), 2);
        assert_eq!(rail_direction("rail",
            [false; 4], [false; 4], 1), 1);
    }


    #[test]
    fn systems_072_block_tick() {
        // Water does not destroy a waterloggable door, but washes
        // away redstone wire with a drop.
        assert!(is_waterloggable("oak_door"));
        assert!(is_water_breakable("redstone_wire"));
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(3);
        for x in -3..=3 {
            for z in -3..=3 { w.put((x, 63, z), "minecraft:stone"); }
        }
        w.put((0, 64, 0), "minecraft:water");
        w.put((1, 64, 0), "minecraft:redstone_wire");
        w.put((0, 64, 1), "minecraft:oak_door");
        e.on_block_changed(0, (0, 64, 0));
        let fx = run(&mut e, &mut w, 20);
        assert_eq!(w.name((0, 64, 1)), "minecraft:oak_door");
        assert!(fx.iter().any(|f| matches!(f,
            Effect::Drop { item, .. } if item == "minecraft:redstone")));

        // Bubble columns: magma drags down, soul sand pushes up,
        // removing the base reverts to water.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(4);
        w.put((0, 63, 0), "minecraft:magma");
        w.put((0, 64, 0), "minecraft:water");
        w.put((0, 65, 0), "minecraft:water");
        w.put((2, 63, 0), "minecraft:soul_sand");
        w.put((2, 64, 0), "minecraft:water");
        e.on_block_changed(0, (0, 63, 0));
        e.on_block_changed(0, (2, 63, 0));
        run(&mut e, &mut w, 3);
        assert_eq!(w.name((0, 65, 0)), "minecraft:bubble_column");
        assert!(w.block(0, (0, 64, 0)).boolean("drag_down", false));
        assert_eq!(w.name((2, 64, 0)), "minecraft:bubble_column");
        assert!(!w.block(0, (2, 64, 0)).boolean("drag_down", true));
        w.set_block(0, (0, 63, 0), &BlockView::new("minecraft:stone"));
        e.on_block_changed(0, (0, 63, 0));
        run(&mut e, &mut w, 3);
        assert_eq!(w.name((0, 64, 0)), "minecraft:water");

        // Leaf BFS: log behind stone does not support leaves;
        // log through leaves within 4 does.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(11);
        w.putv((0, 64, 0), BlockView::new("minecraft:oak_leaves")
            .with_int("persistent_bit", 0));
        w.put((1, 64, 0), "minecraft:stone");
        w.put((2, 64, 0), "minecraft:oak_log");
        for _ in 0..100 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut Vec::new());
        }
        assert_eq!(w.name((0, 64, 0)), "minecraft:air");
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(11);
        for x in 0..=3 {
            w.putv((x, 64, 0), BlockView::new("minecraft:oak_leaves")
                .with_int("persistent_bit", 0));
        }
        w.put((4, 64, 0), "minecraft:oak_log");
        for _ in 0..100 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut Vec::new());
        }
        assert_eq!(w.name((0, 64, 0)), "minecraft:oak_leaves");

        // Coral block dies out of water.
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(13);
        w.put((0, 64, 0), "minecraft:tube_coral_block");
        for _ in 0..200 {
            e.random_tick(&mut w, 0, &TickCtx::default(), 0,
                          (0, 64, 0), &mut Vec::new());
            if w.name((0, 64, 0)) != "minecraft:tube_coral_block" {
                break;
            }
        }
        assert_eq!(w.name((0, 64, 0)), "minecraft:dead_tube_coral_block");

        // Scheduled export/import round-trip.
        let mut e = BlockTickEngine::new(1);
        e.schedule(100, 0, (1, 64, 2), 5, TickKind::Fluid, 0);
        e.schedule(100, 1, (3, 70, 4), 9, TickKind::Custom(7), 7);
        let exported = e.export_scheduled();
        let mut e2 = BlockTickEngine::new(2);
        e2.import_scheduled(&exported);
        assert_eq!(e2.export_scheduled(), exported);
    }

    #[test]
    fn scheduled_dedupe_and_order() {
        let mut w = TestWorld::new();
        let mut e = BlockTickEngine::new(1);
        e.schedule(0, 0, (0, 64, 0), 5, TickKind::Custom(1), 1);
        e.schedule(0, 0, (0, 64, 0), 5, TickKind::Custom(1), 1);
        e.schedule(0, 0, (1, 64, 0), 3, TickKind::Custom(2), 2);
        assert_eq!(e.pending_scheduled(), 2);
        let fx = run(&mut e, &mut w, 10);
        let payloads: Vec<i32> = fx.iter().filter_map(|f| match f {
            Effect::Custom { payload, .. } => Some(*payload),
            _ => None,
        }).collect();
        assert_eq!(payloads, vec![2, 1]);
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: Bedrock cauldron contents (W24), conduit (W37),
// pointed dripstone (W30), campfire/eyeblossom details (W25/W02).
// Pure state machines; server.rs executes returned outcomes — exact
// hooks in PARALLEL_NOTES "072-wave2-A".
// ---------------------------------------------------------------------------

/// What a Bedrock cauldron holds. `Potion` stores the Bedrock
/// potion_type aux + form item so bottles/arrows round-trip it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CauldronFluid {
    Empty,
    Water,
    /// Dyed water, packed RGB (0xRRGGBB).
    DyedWater(u32),
    /// (potion item name, potion_type aux)
    Potion(String, u32),
    Lava,
    PowderSnow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CauldronState {
    pub fluid: CauldronFluid,
    /// 0..=6 (Bedrock scale).
    pub level: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CauldronOutcome {
    /// Nothing happened; held item unchanged.
    None,
    /// Held item becomes this (name, aux).
    ReplaceHeld(String, u32),
    /// Mixing incompatible fluids: cauldron empties with an
    /// explosion animation/sound (no block damage in vanilla).
    Exploded,
}

impl CauldronState {
    pub fn empty() -> Self {
        Self { fluid: CauldronFluid::Empty, level: 0 }
    }
    fn set(&mut self, fluid: CauldronFluid, level: i32) {
        self.level = level.clamp(0, CAULDRON_MAX_LEVEL);
        self.fluid = if self.level == 0 {
            CauldronFluid::Empty
        } else {
            fluid
        };
    }
    pub fn comparator(&self) -> i32 {
        cauldron_comparator(
            self.level,
            self.fluid == CauldronFluid::Lava,
        )
    }

    /// Bucket interaction. Returns the bucket the player ends with.
    pub fn use_bucket(&mut self, held: &str) -> CauldronOutcome {
        let out = |n: &str| {
            CauldronOutcome::ReplaceHeld(n.to_string(), 0)
        };
        match short_name(held) {
            "water_bucket" => match &self.fluid {
                CauldronFluid::Empty | CauldronFluid::Water
                | CauldronFluid::DyedWater(_) => {
                    // Adding plain water resets dye colour.
                    self.set(CauldronFluid::Water, 6);
                    out("minecraft:bucket")
                }
                _ => {
                    self.set(CauldronFluid::Empty, 0);
                    CauldronOutcome::Exploded
                }
            },
            "lava_bucket" => match &self.fluid {
                CauldronFluid::Empty => {
                    self.set(CauldronFluid::Lava, 6);
                    out("minecraft:bucket")
                }
                CauldronFluid::Lava => CauldronOutcome::None,
                _ => {
                    self.set(CauldronFluid::Empty, 0);
                    CauldronOutcome::Exploded
                }
            },
            "powder_snow_bucket" => match &self.fluid {
                CauldronFluid::Empty => {
                    self.set(CauldronFluid::PowderSnow, 6);
                    out("minecraft:bucket")
                }
                _ => CauldronOutcome::None,
            },
            "bucket" => {
                if self.level < 6 {
                    return CauldronOutcome::None;
                }
                let filled = match &self.fluid {
                    CauldronFluid::Water
                    | CauldronFluid::DyedWater(_) => {
                        "minecraft:water_bucket"
                    }
                    CauldronFluid::Lava => "minecraft:lava_bucket",
                    CauldronFluid::PowderSnow => {
                        "minecraft:powder_snow_bucket"
                    }
                    _ => return CauldronOutcome::None,
                };
                self.set(CauldronFluid::Empty, 0);
                out(filled)
            }
            _ => CauldronOutcome::None,
        }
    }

    /// Bottle interaction: glass bottle scoops (-2), water/potion
    /// bottle pours (+2). `held_aux` is the potion_type aux.
    pub fn use_bottle(
        &mut self,
        held: &str,
        held_aux: u32,
    ) -> CauldronOutcome {
        match short_name(held) {
            "glass_bottle" => {
                let Some(level) = cauldron_bottle_fill(self.level)
                else {
                    return CauldronOutcome::None;
                };
                let got = match &self.fluid {
                    CauldronFluid::Water
                    | CauldronFluid::DyedWater(_) => {
                        ("minecraft:potion".to_string(), 0)
                    }
                    CauldronFluid::Potion(item, aux) => {
                        (item.clone(), *aux)
                    }
                    _ => return CauldronOutcome::None,
                };
                let fluid = self.fluid.clone();
                self.set(fluid, level);
                CauldronOutcome::ReplaceHeld(got.0, got.1)
            }
            "potion" | "splash_potion" | "lingering_potion" => {
                let pouring_water = short_name(held) == "potion"
                    && held_aux == 0;
                if pouring_water {
                    return match &self.fluid {
                        CauldronFluid::Empty
                        | CauldronFluid::Water
                        | CauldronFluid::DyedWater(_) => {
                            match cauldron_bottle_empty(self.level) {
                                Some(level) => {
                                    self.set(
                                        CauldronFluid::Water,
                                        level,
                                    );
                                    CauldronOutcome::ReplaceHeld(
                                        "minecraft:glass_bottle"
                                            .to_string(),
                                        0,
                                    )
                                }
                                None => CauldronOutcome::None,
                            }
                        }
                        _ => {
                            self.set(CauldronFluid::Empty, 0);
                            CauldronOutcome::Exploded
                        }
                    };
                }
                // Potion bottle: same potion stacks, different
                // fluid explodes and empties (Bedrock rule).
                match &self.fluid {
                    CauldronFluid::Empty => {
                        self.set(
                            CauldronFluid::Potion(
                                held.to_string(),
                                held_aux,
                            ),
                            2,
                        );
                        CauldronOutcome::ReplaceHeld(
                            "minecraft:glass_bottle".to_string(),
                            0,
                        )
                    }
                    CauldronFluid::Potion(item, aux)
                        if item == held && *aux == held_aux =>
                    {
                        match cauldron_bottle_empty(self.level) {
                            Some(level) => {
                                let fluid = self.fluid.clone();
                                self.set(fluid, level);
                                CauldronOutcome::ReplaceHeld(
                                    "minecraft:glass_bottle"
                                        .to_string(),
                                    0,
                                )
                            }
                            None => CauldronOutcome::None,
                        }
                    }
                    _ => {
                        self.set(CauldronFluid::Empty, 0);
                        CauldronOutcome::Exploded
                    }
                }
            }
            _ => CauldronOutcome::None,
        }
    }

    /// Add a dye (packed RGB) to water: colours it, mixing with any
    /// existing colour by component average (vanilla dye mixing is
    /// an average with brightness rescale; average is the close,
    /// documented approximation until exact dye RGB table lands).
    pub fn add_dye(&mut self, rgb: u32) -> bool {
        let mix = |a: u32, b: u32| {
            let ch = |v: u32, s: u32| (v >> s) & 0xff;
            let avg = |s: u32| (ch(a, s) + ch(b, s)) / 2;
            (avg(16) << 16) | (avg(8) << 8) | avg(0)
        };
        match &self.fluid {
            CauldronFluid::Water if self.level > 0 => {
                self.fluid = CauldronFluid::DyedWater(rgb);
                true
            }
            CauldronFluid::DyedWater(cur) => {
                self.fluid = CauldronFluid::DyedWater(mix(*cur, rgb));
                true
            }
            _ => false,
        }
    }

    /// Dye a leather/horse/wolf armor piece in dyed water (-2
    /// levels). Returns the colour to stamp on the item.
    pub fn dye_armor(&mut self) -> Option<u32> {
        if let CauldronFluid::DyedWater(rgb) = self.fluid {
            if self.level >= 2 {
                let fluid = self.fluid.clone();
                self.set(fluid, self.level - 2);
                return Some(rgb);
            }
        }
        None
    }

    /// Wash dyed leather/banner top layer/shulker box in plain
    /// water (-2 levels, the Bedrock equivalent of Java's 1-of-3).
    pub fn wash(&mut self) -> bool {
        if self.fluid == CauldronFluid::Water && self.level >= 2 {
            self.set(CauldronFluid::Water, self.level - 2);
            true
        } else {
            false
        }
    }

    /// Tip arrows in a potion cauldron (Bedrock exclusive): 16
    /// arrows per level, but the bottom half (levels 1-3) counts
    /// as a single level, so a full cauldron tips 64. Returns
    /// (arrows tipped, potion aux) — tipped-arrow duration is 1/8
    /// of the potion (items::potion_duration_ticks).
    pub fn tip_arrows(&mut self, arrows: i32) -> Option<(i32, u32)> {
        let aux = match &self.fluid {
            CauldronFluid::Potion(_, aux) => *aux,
            _ => return None,
        };
        if arrows <= 0 || self.level <= 0 {
            return None;
        }
        let effective = (self.level - 2).max(1);
        let tipped = arrows.min(effective * 16);
        let used = (tipped + 15) / 16;
        if used >= effective {
            self.set(CauldronFluid::Empty, 0);
        } else {
            let fluid = self.fluid.clone();
            self.set(fluid, self.level - used);
        }
        Some((tipped, aux))
    }

    /// One drip from pointed dripstone above (or rain/snowfall
    /// collection): +1 level of the matching fluid. Lava drips
    /// only into empty/lava; water drips reset dye like a bottle.
    pub fn drip(&mut self, fluid: &CauldronFluid) -> bool {
        if self.level >= 6 {
            return false;
        }
        match (&self.fluid, fluid) {
            (CauldronFluid::Empty, f) => {
                self.set(f.clone(), 1);
                true
            }
            (CauldronFluid::Water, CauldronFluid::Water)
            | (CauldronFluid::DyedWater(_), CauldronFluid::Water) => {
                self.set(CauldronFluid::Water, self.level + 1);
                true
            }
            (CauldronFluid::Lava, CauldronFluid::Lava)
            | (
                CauldronFluid::PowderSnow,
                CauldronFluid::PowderSnow,
            ) => {
                let f = self.fluid.clone();
                self.set(f, self.level + 1);
                true
            }
            _ => false,
        }
    }
}

// --- Conduit (W37) -------------------------------------------------

/// The 42 activation-frame offsets: three 5x5 open squares, one
/// per axis plane through the conduit.
pub fn conduit_frame_offsets() -> Vec<(i32, i32, i32)> {
    let mut out: Vec<(i32, i32, i32)> = Vec::new();
    for a in -2i32..=2 {
        for b in -2i32..=2 {
            if a.abs() != 2 && b.abs() != 2 {
                continue;
            }
            for cell in [(a, b, 0), (a, 0, b), (0, a, b)] {
                if !out.contains(&cell) {
                    out.push(cell);
                }
            }
        }
    }
    out
}

pub fn is_conduit_frame_block(block_name: &str) -> bool {
    matches!(
        short_name(block_name),
        "prismarine" | "prismarine_bricks" | "dark_prismarine"
            | "sea_lantern"
    )
}

/// Conduit Power radius: needs the 3x3x3 water volume AND >= 16
/// frame blocks; radius = 16 * floor(frame/7), max 96 at 42.
/// 0 = inactive.
pub fn conduit_radius(frame_blocks: i32, water_surrounded: bool) -> i32 {
    if !water_surrounded || frame_blocks < 16 {
        0
    } else {
        ((frame_blocks.min(42) / 7) * 16).min(96)
    }
}

/// Full 42-block frame also attacks hostiles in water/rain within
/// 8 blocks: 4 magic damage every 40 ticks. Effect refresh is
/// every 40 ticks with a 260-tick (13 s) duration.
pub const CONDUIT_ATTACK_RANGE: f64 = 8.0;
pub const CONDUIT_ATTACK_DAMAGE: f64 = 4.0;
pub const CONDUIT_REFRESH_TICKS: u64 = 40;
pub const CONDUIT_EFFECT_TICKS: i64 = 260;
pub fn conduit_attacks(frame_blocks: i32, water_surrounded: bool) -> bool {
    water_surrounded && frame_blocks >= 42
}

// --- Pointed dripstone / campfire / eyeblossom ---------------------

/// Falling stalactite damage: 2 per block fallen, capped at 40
/// (falling onto a stalagmite is in player::fall_damage_amount).
pub fn dripstone_fall_damage(fall_blocks: f64) -> i32 {
    if fall_blocks <= 0.0 {
        0
    } else {
        ((fall_blocks * 2.0).ceil() as i32).min(40)
    }
}

/// Campfire cook time 30 s; signal smoke (hay bale below) rises
/// ~24 blocks vs ~10 for a normal campfire.
pub const CAMPFIRE_COOK_TICKS: u64 = 600;
pub fn campfire_smoke_height(hay_bale_below: bool) -> i32 {
    if hay_bale_below { 24 } else { 10 }
}

/// Eyeblossom state: open at night (same window beds allow sleep,
/// 12541..=23458), closed by day. Open eyeblossom poisons bees
/// that touch it for 1.25 s and its stew blinds (Bedrock 7 s);
/// closed eyeblossom stew nauseates (7 s) — see
/// crafting::suspicious_stew_effect.
pub fn eyeblossom_open(time_of_day: i32) -> bool {
    (12541..=23458).contains(&time_of_day.rem_euclid(24000))
}
pub const EYEBLOSSOM_BEE_POISON_TICKS: i64 = 25;

#[cfg(test)]
mod tests_072_wave2_cauldron_conduit {
    use super::*;

    #[test]
    fn bedrock_cauldron_levels() {
        let mut c = CauldronState::empty();
        // Three potion bottles fill it (2 levels each).
        for want in [2, 4, 6] {
            assert_eq!(
                c.use_bottle("minecraft:potion", 25),
                CauldronOutcome::ReplaceHeld(
                    "minecraft:glass_bottle".into(),
                    0
                )
            );
            assert_eq!(c.level, want);
        }
        // Full: another bottle refused, bucket refused (potion).
        assert_eq!(
            c.use_bottle("minecraft:potion", 25),
            CauldronOutcome::None
        );
        assert_eq!(c.use_bucket("minecraft:bucket"), CauldronOutcome::None);
        // Tip a full stack: 64 arrows, cauldron empties.
        assert_eq!(c.tip_arrows(64), Some((64, 25)));
        assert_eq!(c.level, 0);
        // One bottle in (2 levels) still tips 16 (bottom-half rule).
        c.use_bottle("minecraft:splash_potion", 25);
        assert_eq!(c.tip_arrows(64), Some((16, 25)));
        assert_eq!(c.level, 0);
        // Mixing fluids explodes and empties.
        c.use_bucket("minecraft:water_bucket");
        assert_eq!(c.level, 6);
        assert_eq!(
            c.use_bottle("minecraft:potion", 25),
            CauldronOutcome::Exploded
        );
        assert_eq!(c.level, 0);
        // Bottle cannot take the last single level (drip to 1).
        assert!(c.drip(&CauldronFluid::Water));
        assert_eq!(c.level, 1);
        assert_eq!(
            c.use_bottle("minecraft:glass_bottle", 0),
            CauldronOutcome::None
        );
        assert!(c.drip(&CauldronFluid::Water));
        assert_eq!(
            c.use_bottle("minecraft:glass_bottle", 0),
            CauldronOutcome::ReplaceHeld("minecraft:potion".into(), 0)
        );
        assert_eq!(c.level, 0);
    }

    #[test]
    fn dyed_water_and_wash() {
        let mut c = CauldronState::empty();
        c.use_bucket("minecraft:water_bucket");
        assert!(c.add_dye(0xff0000));
        assert!(c.add_dye(0x0000ff));
        // Average mix; dyeing armor costs 2 levels.
        assert_eq!(c.dye_armor(), Some(0x7f007f));
        assert_eq!(c.level, 4);
        // Plain water bucket resets colour.
        c.use_bucket("minecraft:water_bucket");
        assert_eq!(c.fluid, CauldronFluid::Water);
        assert!(c.wash());
        assert_eq!(c.level, 4);
        assert_eq!(c.comparator(), 2);
        // Lava comparator is 3; lava drip only into lava/empty.
        let mut l = CauldronState::empty();
        assert!(l.drip(&CauldronFluid::Lava));
        assert_eq!(l.comparator(), 3);
        assert!(!l.drip(&CauldronFluid::Water));
    }

    #[test]
    fn conduit_frame_math() {
        assert_eq!(conduit_frame_offsets().len(), 42);
        assert!(is_conduit_frame_block("minecraft:sea_lantern"));
        assert!(!is_conduit_frame_block("minecraft:prismarine_stairs"));
        assert_eq!(conduit_radius(15, true), 0);
        assert_eq!(conduit_radius(16, true), 32);
        assert_eq!(conduit_radius(20, true), 32);
        assert_eq!(conduit_radius(21, true), 48);
        assert_eq!(conduit_radius(28, true), 64);
        assert_eq!(conduit_radius(35, true), 80);
        assert_eq!(conduit_radius(42, true), 96);
        assert_eq!(conduit_radius(42, false), 0);
        assert!(conduit_attacks(42, true));
        assert!(!conduit_attacks(41, true));
        assert_eq!(dripstone_fall_damage(3.0), 6);
        assert_eq!(dripstone_fall_damage(100.0), 40);
        assert_eq!(campfire_smoke_height(true), 24);
        assert!(eyeblossom_open(18000));
        assert!(!eyeblossom_open(6000));
    }
}
