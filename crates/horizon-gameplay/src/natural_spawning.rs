//! Horizon `NaturalSpawner` category policy, copied piece by piece
//! and harmonized to Bedrock: `MobCategory`
//! (`mobs/spawn_selection.rs`), vanilla `SpawnLimits`
//! (`horizon-mod-vocab` world types), `SpawnTicks`
//! (`game/mobs/natural_spawning.rs`) and the despawn distances
//! (`mobs/spawn_tuning.rs` / `horizon-server-files`
//! `mob_spawning.rs`).
//!
//! Bedrock status (unrun, not PASS, not phone-proven): this is
//! the single owner of the category caps, the cap scaling
//! (`limit * spawnable_chunks / 289`, Horizon's exact formula —
//! the former local `.max(base)` floor in `src/entities.rs` is
//! deleted), the per-category pass interval and the hard/soft
//! despawn distances. `src/entities.rs` maps its Bedrock
//! categories onto these and delegates; no local table remains.
//! `SpawnTicks::due` drives the attempt walk's per-category
//! cadence (the former local `tick % 100` gate for passive/
//! water is deleted, and the empty-world daytime passive
//! boost no longer bypasses it): monsters/water every pass,
//! creatures every 400 ticks. The soft (no-despawn) distance
//! is likewise single-owned here: the local `> 32.0` random-
//! despawn threshold in `src/entities.rs` is deleted, and cap
//! counting ranges over each category's hard despawn
//! distance (water-ambient 64), not a local fixed 128. Surfaces with no Bedrock production
//! caller are compile-demoted (private when used inside
//! this module, `#[cfg(test)]` when only tests/parity use
//! them); a real caller must re-promote them in its wiring
//! change. Module-only helpers/constants/fields are private
//! (no crate caller outside this file; verified by grep).
//!
//! Honest limits, not fabricated: the Bedrock mob table has no
//! Ambient/Axolotls/UndergroundWaterCreature split yet, so those
//! categories exist here with Horizon's vanilla limits but no
//! Bedrock mob is counted under them until the species table
//! carries the split.
//!
//! The Horizon `spawnForChunk` walk is now in this module
//! (`SpawnState` with per-player local caps and spawn-potential
//! charges, `filtered_categories`, `spawn_for_chunk`,
//! `spawn_category_for_chunk`, `spawn_category_for_position`,
//! copied control flow and draw order from Horizon
//! `mobs/spawn_selection.rs`). Its leaf reads go through the
//! [`NaturalLevel`] seam because the biome spawn-entry bundle,
//! structure overrides and species table do not live in this
//! crate yet: the integrator's Bedrock impl must answer
//! `mobs_at` (fortress bounds, structure override, then biome
//! list), `mob_type`, `spawn_position_ok` (placement + spawn
//! rules + collision) and `position_ok` (rules + obstruction
//! against the group's spawned boxes) for real, never stubbed
//! true. NOT live yet: no production caller runs the walk —
//! the local attempt walk in `src/entities.rs` still spawns
//! until the integrator wires this in and deletes it, and
//! nothing here is phone-proven.

use horizon_core::random::RandomSource;
use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// FxHash-style hasher for the players-near cache, whose keys
/// are chunk coordinates: the default SipHash is needlessly
/// expensive for a pair of small integers hashed once per
/// counted mob and once per local-cap check, every tick. The
/// rotate-xor-multiply mix spreads sequential chunk grids
/// (a player's 17x17 square) across buckets; the keys come
/// from mob/player positions, not from an attacker choosing
/// hash inputs, so SipHash's DoS resistance buys nothing here.
#[derive(Default)]
struct ChunkHasher {
    hash: u64,
}

impl ChunkHasher {
    fn add(&mut self, value: u64) {
        self.hash = (self.hash.rotate_left(5) ^ value)
            .wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for ChunkHasher {
    fn finish(&self) -> u64 {
        self.hash
    }
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.add(u64::from(byte));
        }
    }
    fn write_i32(&mut self, value: i32) {
        self.add(u64::from(value as u32));
    }
    fn write_i64(&mut self, value: i64) {
        self.add(value as u64);
    }
}

/// The cache key of chunk `(cx, cz)`: both coordinates packed
/// bijectively into one `i64`, so hashing a key is a single
/// hasher mix. The former `(i32, i32)` tuple key hashed as
/// two `write_i32` mixes (rotate-xor-multiply each) on every
/// cache lookup — every counted mob in a chunk the memo had
/// switched away from, and every cache miss.
fn chunk_key(cx: i32, cz: i32) -> i64 {
    (i64::from(cx) << 32) | i64::from(cz as u32)
}

/// Each chunk asked about: its close-for-spawning players.
type PlayersNear =
    HashMap<i64, Vec<usize>, BuildHasherDefault<ChunkHasher>>;

/// `MobCategory` (Horizon `spawn_selection::Category`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Monster,
    Creature,
    Ambient,
    Axolotls,
    UndergroundWaterCreature,
    WaterCreature,
    WaterAmbient,
    Misc,
}

impl Category {
    #[cfg(test)]
    #[allow(dead_code)]
    const ALL: [Self; 8] = [
        Self::Monster,
        Self::Creature,
        Self::Ambient,
        Self::Axolotls,
        Self::UndergroundWaterCreature,
        Self::WaterCreature,
        Self::WaterAmbient,
        Self::Misc,
    ];
    /// `NaturalSpawner.SPAWNING_CATEGORIES`: all but MISC, in
    /// enum order.
    const SPAWNING: [Self; 7] = [
        Self::Monster,
        Self::Creature,
        Self::Ambient,
        Self::Axolotls,
        Self::UndergroundWaterCreature,
        Self::WaterCreature,
        Self::WaterAmbient,
    ];
    #[cfg(test)]
    #[allow(dead_code)]
    fn name(self) -> &'static str {
        match self {
            Self::Monster => "monster",
            Self::Creature => "creature",
            Self::Ambient => "ambient",
            Self::Axolotls => "axolotls",
            Self::UndergroundWaterCreature => "underground_water_creature",
            Self::WaterCreature => "water_creature",
            Self::WaterAmbient => "water_ambient",
            Self::Misc => "misc",
        }
    }
    #[cfg(test)]
    #[allow(dead_code)]
    fn from_name(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|c| c.name() == name)
            .unwrap_or(Self::Misc)
    }
    fn index(self) -> usize {
        self as usize
    }
    /// `getMaxInstancesPerChunk` under a level's `limits`;
    /// MISC's is -1, as it never spawns.
    #[inline]
    pub fn max(self, limits: &SpawnLimits) -> i64 {
        i64::from(match self {
            Self::Monster => limits.monster,
            Self::Creature => limits.creature,
            Self::Ambient => limits.ambient,
            Self::Axolotls => limits.axolotls,
            Self::UndergroundWaterCreature => limits.underground_water_creature,
            Self::WaterCreature => limits.water_creature,
            Self::WaterAmbient => limits.water_ambient,
            Self::Misc => return -1,
        })
    }
    fn friendly(self) -> bool {
        self != Self::Monster
    }
    fn persistent(self) -> bool {
        matches!(self, Self::Creature | Self::Misc)
    }
    /// `MobCategory.getDespawnDistance`.
    #[inline]
    pub fn despawn_distance(self) -> i32 {
        despawn_hard_distance(self == Self::WaterAmbient)
    }
    /// `MobCategory.getNoDespawnDistance`: random despawn
    /// only starts beyond this (32 for every category).
    #[inline]
    pub fn no_despawn_distance(self) -> i32 {
        despawn_soft_distance(self == Self::WaterAmbient)
    }
}

/// Per-category natural spawn limits (Horizon `SpawnLimits`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpawnLimits {
    monster: u32,
    creature: u32,
    ambient: u32,
    axolotls: u32,
    underground_water_creature: u32,
    water_creature: u32,
    water_ambient: u32,
}

impl SpawnLimits {
    /// Vanilla's limits, which every level starts with.
    pub const VANILLA: Self = Self {
        monster: 70,
        creature: 10,
        ambient: 15,
        axolotls: 5,
        underground_water_creature: 5,
        water_creature: 5,
        water_ambient: 20,
    };
    /// Sets one category's limit and returns true. `Misc` has
    /// no limit: it is refused (false, nothing changes).
    #[cfg(test)]
    #[allow(dead_code)]
    fn set(&mut self, category: Category, limit: u32) -> bool {
        let slot = match category {
            Category::Monster => &mut self.monster,
            Category::Creature => &mut self.creature,
            Category::Ambient => &mut self.ambient,
            Category::Axolotls => &mut self.axolotls,
            Category::UndergroundWaterCreature => {
                &mut self.underground_water_creature
            }
            Category::WaterCreature => &mut self.water_creature,
            Category::WaterAmbient => &mut self.water_ambient,
            Category::Misc => return false,
        };
        *slot = limit;
        true
    }
}

impl Default for SpawnLimits {
    fn default() -> Self {
        Self::VANILLA
    }
}

/// The chunks of a player's 17x17 square.
const SQUARE: usize = 289;

/// Vanilla's global cap for `category` over `spawnable_chunks`
/// (`limit * chunks / 289`, rounded down — Horizon's
/// `SpawnState` cap; 144 chunks hold 70 * 144 / 289 = 34
/// monsters, not the full 70).
#[inline]
pub fn cap_scaled(category: Category, limits: &SpawnLimits,
                  spawnable_chunks: usize) -> i64 {
    let max = category.max(limits);
    if max == 0 {
        return 0;
    }
    // Fast path, exact: `max` is Misc's -1 or a u32 limit.
    // Misc truncates toward zero, so its cap is
    // `-(chunks / 289)` at any chunk count, and that
    // magnitude fits an i64 (`u64::MAX / 289 < 2^56`). With
    // at most `u32::MAX` chunks a u32 limit's product fits
    // a u64 (`(2^32 - 1)^2 < 2^64`) and the scaled cap fits
    // an i64, so the division by the constant 289 is a
    // multiply-high. The former code divided in i128 on
    // every call — a software libcall (`__divti3`) on this
    // per-category, per-spawn-pass gate — for a result the
    // u64 arithmetic answers identically.
    if let Ok(chunks) = u64::try_from(spawnable_chunks) {
        if max < 0 {
            return -((chunks / SQUARE as u64) as i64);
        }
        if chunks <= u64::from(u32::MAX) {
            return (max as u64 * chunks / SQUARE as u64) as i64;
        }
    }
    // i128 intermediate for the remaining huge inputs: a
    // large configured limit times a large chunk count must
    // saturate, not overflow-panic (debug) or wrap to a
    // negative cap (release).
    let scaled = i128::from(max)
        * spawnable_chunks as i128 / SQUARE as i128;
    scaled.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

/// Ticks between one category's natural spawn passes (Paper's
/// `ticks-per-spawn`). Vanilla: monsters every tick, creatures
/// every 400 ticks, the rest every tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpawnTicks {
    monster: u32,
    creature: u32,
    ambient: u32,
    axolotls: u32,
    underground_water_creature: u32,
    water_creature: u32,
    water_ambient: u32,
}

impl Default for SpawnTicks {
    fn default() -> Self {
        Self {
            monster: 1,
            creature: 400,
            ambient: 1,
            axolotls: 1,
            underground_water_creature: 1,
            water_creature: 1,
            water_ambient: 1,
        }
    }
}

impl SpawnTicks {
    /// The ticks between `category`'s passes. `Misc` never
    /// spawns naturally: 1.
    #[inline]
    pub fn of(&self, category: Category) -> u32 {
        match category {
            Category::Monster => self.monster,
            Category::Creature => self.creature,
            Category::Ambient => self.ambient,
            Category::Axolotls => self.axolotls,
            Category::UndergroundWaterCreature => {
                self.underground_water_creature
            }
            Category::WaterCreature => self.water_creature,
            Category::WaterAmbient => self.water_ambient,
            Category::Misc => 1,
        }
    }
    /// Whether `category`'s pass is due on `tick`: every
    /// `of(category)` ticks, aligned to tick 0 (vanilla
    /// `ticks-per-spawn`). The attempt walk in
    /// `src/entities.rs` gates each category on this.
    #[inline]
    pub fn due(&self, tick: u64, category: Category) -> bool {
        // Misc never spawns naturally, so its pass is never due
        // (`of` still reports Horizon's 1). A zero interval is
        // Paper/Horizon `ticks-per-spawn: 0`: the category is
        // disabled, never due (and no divide-by-zero panic).
        if category == Category::Misc {
            return false;
        }
        // Interval 1 (vanilla's default for every category
        // but creatures) is due every tick: answering it
        // directly skips a runtime u64 modulo — a division
        // instruction — on this per-category, per-tick gate.
        match self.of(category) {
            0 => false,
            1 => true,
            interval => tick % u64::from(interval) == 0,
        }
    }
    /// Sets one category's ticks and returns true. `Misc` is
    /// refused (false). 0 is accepted for a spawning category:
    /// Paper/Horizon `ticks-per-spawn: 0` disables that
    /// category's natural spawning outright.
    #[cfg(test)]
    fn set(&mut self, category: Category, ticks: u32) -> bool {
        let slot = match category {
            Category::Monster => &mut self.monster,
            Category::Creature => &mut self.creature,
            Category::Ambient => &mut self.ambient,
            Category::Axolotls => &mut self.axolotls,
            Category::UndergroundWaterCreature => {
                &mut self.underground_water_creature
            }
            Category::WaterCreature => &mut self.water_creature,
            Category::WaterAmbient => &mut self.water_ambient,
            Category::Misc => return false,
        };
        *slot = ticks;
        true
    }
}

/// Vanilla hard despawn distance (`MobCategory.getDespawnDistance`).
const VANILLA_DESPAWN_HARD: u32 = 128;
/// Vanilla hard despawn distance for `water_ambient`.
const VANILLA_WATER_AMBIENT_DESPAWN_HARD: u32 = 64;
/// Vanilla soft despawn distance (`getNoDespawnDistance`).
const VANILLA_DESPAWN_SOFT: u32 = 32;

/// Effective hard despawn distance in blocks: vanilla's 128
/// (64 for `water_ambient`), shrunk to `configured` when set
/// lower. Never expands `water_ambient` past vanilla's 64.
fn despawn_hard_distance_configured(water_ambient: bool,
                                        configured: Option<u32>) -> i32 {
    let vanilla = if water_ambient {
        VANILLA_WATER_AMBIENT_DESPAWN_HARD
    } else {
        VANILLA_DESPAWN_HARD
    };
    let effective = match configured.filter(|&v| v > 0) {
        Some(hard) => vanilla.min(hard),
        None => vanilla,
    };
    effective as i32
}

/// Vanilla hard despawn distance in blocks.
fn despawn_hard_distance(water_ambient: bool) -> i32 {
    despawn_hard_distance_configured(water_ambient, None)
}

/// Effective soft despawn distance in blocks: vanilla's 32 or
/// `configured` when set, never exceeding the hard distance.
fn despawn_soft_distance_configured(water_ambient: bool,
                                        configured: Option<u32>,
                                        hard_configured: Option<u32>)
    -> i32
{
    let hard = despawn_hard_distance_configured(water_ambient,
                                                hard_configured);
    // Clamp in u32 before casting: a configured value above
    // i32::MAX would wrap negative as i32 and win the min.
    let configured = configured.filter(|&v| v > 0)
        .unwrap_or(VANILLA_DESPAWN_SOFT)
        .min(hard as u32);
    configured as i32
}

/// Vanilla soft despawn distance in blocks.
fn despawn_soft_distance(water_ambient: bool) -> i32 {
    despawn_soft_distance_configured(water_ambient, None, None)
}

/// One `SpawnerData` of a biome/structure spawn list
/// (`mobsAt`): the type, its weight and its group-size count
/// provider (constant, or uniform `min..=max`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnEntry {
    pub entity: String,
    pub weight: i32,
    pub min: u32,
    pub max: u32,
    pub constant: bool,
}

/// A biome's `spawn_costs` entry for a type: the charge it adds
/// to the spawn potential and the energy budget a new spawn's
/// potential change must stay within.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnCost {
    pub charge: f64,
    pub energy_budget: f64,
}

/// The species facts the walk reads for one entity type
/// (Horizon `mob_type` + `max_cluster_size` /
/// `spawns_far_from_player` / `removed_when_far`, harmonized:
/// the Bedrock mob table answers them per type instead of a
/// `Species` enum this crate does not carry).
/// `max_cluster_size` is `Mob.getMaxSpawnClusterSize`: 6 for
/// horse/donkey/mule/llama/trader-llama/skeleton-horse/
/// zombie-horse/camel/camel-husk, 8 for cod/tropical-fish/
/// pufferfish/tadpole/wolf, 5 for salmon, 1 for ghast/
/// happy-ghast/pillager, else 4. `spawns_far_from_player` is
/// `EntityType.canSpawnFarFromPlayer` (creatures, misc,
/// pillagers, shulkers). `tropical_fish` gates the
/// `TropicalFish.isMaxGroupSizeReached` school break.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MobType {
    pub category: Category,
    pub width: f32,
    pub height: f32,
    pub removed_when_far: bool,
    pub spawns_far_from_player: bool,
    pub max_cluster_size: u32,
    pub tropical_fish: bool,
}

/// What the walk reads from a level. Every method is a real
/// leaf of Horizon's `NaturalLevel`; see the module header for
/// what the Bedrock impl must answer.
pub trait NaturalLevel {
    /// The `natural_mob_spawns` spawn cost of a type at a
    /// position, if its biome charges one.
    fn spawn_cost(&self, entity: &str, pos: [i32; 3])
        -> Option<SpawnCost>;
    /// The dimension's minimum build height.
    fn min_y(&self) -> i32;
    /// `getHeight(WORLD_SURFACE, x, z)`.
    fn world_surface_height(&self, x: i32, z: i32) -> i32;
    /// The start block is a redstone conductor (the walk
    /// returns before any attempt).
    fn redstone_conductor(&self, pos: [i32; 3]) -> bool;
    /// The biome at `pos` is tagged
    /// `minecraft:reduce_water_ambient_spawns`.
    fn reduce_water_ambient(&self, pos: [i32; 3]) -> bool;
    /// `NaturalSpawner.mobsAt`: fortress bounds, then the
    /// first structure override holding the position, else the
    /// biome's list for `category`.
    fn mobs_at(&self, category: Category, pos: [i32; 3])
        -> Cow<'_, [SpawnEntry]>;
    /// The entity type's species facts, if the game has it.
    fn mob_type(&self, entity: &str) -> Option<MobType>;
    /// The per-type half of `isValidSpawnPostitionForType`
    /// after the walk's own misc/despawn/list checks:
    /// `isSpawnPositionOk`, `checkSpawnRules` (drawing from
    /// `random` in vanilla order) and `noCollision` of the
    /// type's box at `pos`.
    fn spawn_position_ok<R: RandomSource>(
        &self, random: &mut R, entry: &SpawnEntry,
        kind: MobType, pos: [i32; 3]) -> bool;
    /// `isValidPositionForMob`: spawn rules and
    /// `checkSpawnObstruction` against the boxes already
    /// spawned by this walk (`spawned` centres, with `kind`'s
    /// dimensions) at `pos` facing `yaw`.
    fn position_ok(&self, entity: &str, kind: MobType,
                   pos: [f64; 3], yaw: f32,
                   spawned: &[[f64; 3]]) -> bool;
    /// Where the players `getNearestPlayer(x, y, z, -1, false)`
    /// measures to are: every one that is not a spectator.
    fn nearest_player_positions(&self) -> &[[f64; 3]];
    /// The world spawn point, when it is in this dimension.
    fn respawn(&self) -> Option<[i32; 3]>;
    /// `ServerLevel.canSpawnEntitiesInChunk`.
    fn can_spawn_in_chunk(&self, cx: i32, cz: i32) -> bool;
}

/// An entity counted by `NaturalSpawner.createState`.
#[derive(Clone, Debug)]
pub struct Counted<'a> {
    pub entity: &'a str,
    pub category: Category,
    /// `blockPosition()`.
    pub block: [i32; 3],
    pub is_mob: bool,
    /// `isPersistenceRequired() || requiresCustomPersistence()`.
    pub persistent: bool,
}

/// A player as the spawn caps see it.
#[derive(Clone, Copy, Debug)]
pub struct SpawnPlayer {
    pub position: [f64; 3],
    pub spectator: bool,
}

/// `NaturalSpawner.SpawnState` with its `PotentialCalculator`
/// and `LocalMobCapCalculator`.
#[derive(Clone, Debug)]
pub struct SpawnState {
    spawnable_chunks: i32,
    limits: SpawnLimits,
    counts: [i32; 8],
    charges: Vec<([i32; 3], f64)>,
    /// Every recorded charge is `>= 0` / `<= 0` (a NaN
    /// charge clears both): the sign facts
    /// `energy_within_budget`'s early exit relies on.
    charges_nonnegative: bool,
    charges_nonpositive: bool,
    players: Vec<SpawnPlayer>,
    players_near: PlayersNear,
    /// The last chunk `near_memo` holds the near-player
    /// indices for. `players` never changes after `new`, so
    /// the memo stays valid for the state's whole life; the
    /// chunk key is what keeps a switched memo honest.
    near_memo_chunk: Option<(i32, i32)>,
    /// Near-player indices for `near_memo_chunk`, copied out
    /// of the cache so repeat asks for the same chunk (every
    /// counted mob in it, every category of its spawn pass,
    /// each `after_spawn` in it) skip the hash lookup.
    near_memo: Vec<usize>,
    /// The mobs counted near each player (`playerMobCounts`),
    /// by category.
    player_counts: Vec<[i32; 8]>,
    /// The position and charge of the last `can_spawn`;
    /// `after_spawn` always follows it for the same type and
    /// position. The charge is `None` when the type has no
    /// spawn cost at all — distinct from a cost whose
    /// charge is 0, which vanilla still records.
    last_checked: Option<([i32; 3], Option<f64>)>,
}

impl SpawnState {
    /// `getSpawnableChunkCount` and `getMobCategoryCounts`
    /// (by category index), for the debug overlay's counts.
    pub fn counts(&self) -> (i32, [i32; 8]) {
        (self.spawnable_chunks, self.counts)
    }
    /// `NaturalSpawner.createState`: every mob of a
    /// spawning category adds its biome's spawn charge,
    /// persistent ones included (vanilla records the
    /// charge before its persistence check); only a
    /// non-persistent mob adds its category count, and
    /// only the local caps of the players near it are
    /// gated on its chunk being loaded (vanilla's
    /// `chunkGetter` null check wraps `addMob` alone, not
    /// the charge or the count, so a mob in a non-FULL
    /// border chunk still fills the global cap). Non-mob
    /// entities are not counted at all (vanilla iterates
    /// `Mob` instances only), whatever category they
    /// carry.
    pub fn new<'a, L: NaturalLevel, I>(
        l: &L,
        spawnable_chunks: i32,
        players: Vec<SpawnPlayer>,
        entities: I,
        chunk_loaded: impl Fn(i32, i32) -> bool,
    ) -> Self
    where
        I: IntoIterator,
        I::Item: std::borrow::Borrow<Counted<'a>>,
    {
        let mut state = Self {
            // A chunk count cannot be negative; clamping
            // here (and in `with_others`) keeps the sign
            // invariant `can_spawn_global` relies on: with
            // negative chunks Misc's -1 limit scaled to a
            // positive cap and Misc read as spawnable.
            spawnable_chunks: spawnable_chunks.max(0),
            limits: SpawnLimits::VANILLA,
            counts: [0; 8],
            charges: Vec::new(),
            charges_nonnegative: true,
            charges_nonpositive: true,
            player_counts: vec![[0; 8]; players.len()],
            players,
            players_near: HashMap::default(),
            near_memo_chunk: None,
            near_memo: Vec::new(),
            last_checked: None,
        };
        for e in entities {
            let e: &Counted = std::borrow::Borrow::borrow(&e);
            if !e.is_mob || e.category == Category::Misc {
                continue;
            }
            // The charge is recorded before the persistence
            // check, as in vanilla: a persistent mob (name-
            // tagged, picked up an item, ...) still raises
            // the spawn potential around it, even though it
            // fills neither the global nor the local cap
            // below. Skipping it with the count (the former
            // order) let spawns through beside it that
            // vanilla's budget refuses.
            if let Some(cost) = l.spawn_cost(e.entity, e.block) {
                state.add_charge(e.block, cost.charge);
            }
            if e.persistent {
                continue;
            }
            let [x, _, z] = e.block;
            if chunk_loaded(x >> 4, z >> 4) {
                state.add_local(x >> 4, z >> 4, e.category);
            }
            let count = &mut state.counts[e.category.index()];
            *count = count.saturating_add(1);
        }
        state
    }
    /// The state counting what other parts of the level hold
    /// too: their spawnable chunks and mobs per category.
    pub fn with_others(mut self, chunks: i32,
                       counts: [i32; 8]) -> Self {
        // Negative inputs are not counts other parts of
        // the level can hold: ignoring them (rather than
        // adding them) keeps a bogus negative from
        // erasing this state's own mobs/chunks and
        // reopening a filled cap, or flipping Misc's -1
        // limit to a positive cap (see `new`).
        self.spawnable_chunks = self.spawnable_chunks
            .saturating_add(chunks.max(0));
        for (own, other) in self.counts.iter_mut().zip(counts) {
            *own = own.saturating_add(other.max(0));
        }
        self
    }
    /// The state with the level's own spawn limits in place
    /// of vanilla's.
    pub fn with_limits(mut self, limits: SpawnLimits) -> Self {
        self.limits = limits;
        self
    }
    fn add_charge(&mut self, pos: [i32; 3], charge: f64) {
        // A zero charge is recorded too, as vanilla records
        // it: its term at its own position is 0/0 = NaN,
        // which refuses a later spawn there; dropping it
        // (the former code) let that spawn through. Away
        // from its position the term is 0 and changes
        // nothing, and zero satisfies both sign flags
        // below, so the early exit's sign facts stand.
        // `>=`/`<=`, not sign tests: a NaN charge fails
        // both and clears both flags, so the energy
        // early exit never runs over a NaN term.
        self.charges_nonnegative &= charge >= 0.0;
        self.charges_nonpositive &= charge <= 0.0;
        self.charges.push((pos, charge));
    }
    /// Point `near_memo` at chunk `(cx, cz)`'s near-player
    /// indices, refilling it from the cache only when the
    /// chunk changed. The refill copies the indices (usually
    /// one player) into the reused memo buffer; repeat asks
    /// for the same chunk then cost a tuple compare instead
    /// of a hash lookup — counted mobs sharing a chunk and
    /// a spawn pass asking once per category both repeat.
    fn ensure_near(&mut self, cx: i32, cz: i32) {
        if self.near_memo_chunk != Some((cx, cz)) {
            // Disjoint fields: the cached list is borrowed
            // while the memo buffer is refilled.
            let near = players_near(&self.players,
                                    &mut self.players_near,
                                    cx, cz);
            self.near_memo.clear();
            self.near_memo.extend_from_slice(near);
            self.near_memo_chunk = Some((cx, cz));
        }
    }
    fn add_local(&mut self, cx: i32, cz: i32,
                 category: Category) {
        self.ensure_near(cx, cz);
        // Disjoint fields: the memo list is borrowed while
        // `player_counts` is mutated, so no clone is needed.
        let Self { near_memo, player_counts, .. } = self;
        for &p in near_memo.iter() {
            let count = &mut player_counts[p][category.index()];
            *count = count.saturating_add(1);
        }
    }
    /// `canSpawnForCategoryGlobal`: the count against
    /// `limit * spawnable_chunks / 289`.
    pub fn can_spawn_global(&self, category: Category) -> bool {
        let max = category.max(&self.limits)
            * i64::from(self.spawnable_chunks) / 289;
        i64::from(self.counts[category.index()]) < max
    }
    /// `canSpawnForCategoryLocal`
    /// (`LocalMobCapCalculator.canSpawn`): some player close
    /// to the chunk is under the category's per-player cap.
    pub fn can_spawn_local(&mut self, category: Category,
                           cx: i32, cz: i32) -> bool {
        self.ensure_near(cx, cz);
        local_cap_open(&self.limits, &self.player_counts,
                       category, &self.near_memo)
    }
    /// `getFilteredSpawningCategories`.
    pub fn filtered_categories(&self, spawn_enemies: bool,
                               spawn_persistent: bool)
        -> Vec<Category>
    {
        // One exact allocation: collecting the filter
        // starts from its zero lower size hint and grows
        // the buffer (two allocations) on this per-tick
        // call; at most the seven spawning categories fit.
        let mut filtered =
            Vec::with_capacity(Category::SPAWNING.len());
        filtered.extend(Category::SPAWNING.into_iter()
            .filter(|&c| {
                (spawn_enemies || c.friendly())
                    && (spawn_persistent || !c.persistent())
                    && self.can_spawn_global(c)
            }));
        filtered
    }
    /// `SpawnState.canSpawn`: the spawn potential's energy
    /// change must stay within the type's budget where it has
    /// a spawn cost.
    fn can_spawn<L: NaturalLevel>(&mut self, l: &L,
                                  entity: &str,
                                  pos: [i32; 3]) -> bool {
        match l.spawn_cost(entity, pos) {
            None => {
                self.last_checked = Some((pos, None));
                true
            }
            Some(cost) => {
                self.last_checked =
                    Some((pos, Some(cost.charge)));
                self.energy_within_budget(pos, cost.charge,
                                          cost.energy_budget)
            }
        }
    }
    /// `PotentialCalculator.getPotentialEnergyChange`
    /// against `budget`: whether the energy change stays
    /// within it, vanilla's exact sum and comparison.
    fn energy_within_budget(&self, pos: [i32; 3],
                            charge: f64, budget: f64) -> bool {
        // No zero-charge shortcut: vanilla multiplies the
        // summed change by the charge, and an infinite or
        // NaN change (a recorded charge at this very
        // position) times 0 is NaN, within no budget —
        // answering `0 <= budget` (the former code) let
        // that spawn through. A zero charge therefore
        // runs the full sum below (the early exit never
        // fires for it); only a datapack zero cost pays
        // that scan, the nonzero path is unchanged.
        // Early exit, exact: when every recorded charge
        // shares the new charge's sign (both `>= 0` or both
        // `<= 0`; a NaN on either side makes this false),
        // each term `c / sqrt(dist)` has that sign too, so
        // the partial energy `change * charge` only grows
        // as terms are added — once it passes the budget
        // the full sum passes it too, and the remaining
        // charges' square roots are skipped. Mixed signs
        // can pull the sum back within budget, so they
        // always run the full vanilla sum. A recorded zero
        // charge keeps both sign flags: its term is 0 away
        // from its position and NaN at it, and either way
        // an early refusal already answers as the full
        // sum would (over budget, or NaN within none).
        let early = (charge > 0.0 && self.charges_nonnegative)
            || (charge < 0.0 && self.charges_nonpositive);
        let mut change = 0.0;
        for (p, c) in &self.charges {
            let d = [
                (i64::from(p[0]) - i64::from(pos[0])) as f64,
                (i64::from(p[1]) - i64::from(pos[1])) as f64,
                (i64::from(p[2]) - i64::from(pos[2])) as f64,
            ];
            let dist = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            // Vanilla's exact `charge / sqrt(distSqr)`: at
            // zero distance this is signed infinity, so a
            // negative recorded charge (a datapack spawn
            // cost may carry one) stays negative instead of
            // flipping to +infinity and, times a negative
            // new charge, wrongly passing the budget test.
            change += c / dist.sqrt();
            if early && change * charge > budget {
                return false;
            }
        }
        change * charge <= budget
    }
    /// `SpawnState.afterSpawn`.
    fn after_spawn<L: NaturalLevel>(&mut self, l: &L,
                                    entity: &str,
                                    category: Category,
                                    pos: [i32; 3]) {
        // Only a type with a spawn cost records a charge
        // (a zero charge included); a costless type records
        // none, so its position is not NaN-blocked later.
        // The cached check is one-shot (`take`): it pairs
        // the `can_spawn` immediately before this spawn
        // with it, and must not be replayed by a later
        // `after_spawn` at the same position whose own
        // type may carry a different cost or none at all
        // (the former borrow re-recorded the stale charge,
        // filling the potential budget with a phantom).
        // A position mismatch likewise drops the cache;
        // the fresh query below answers for this spawn.
        let charge = match self.last_checked.take() {
            Some((p, c)) if p == pos => c,
            _ => l.spawn_cost(entity, pos).map(|c| c.charge),
        };
        if let Some(charge) = charge {
            self.add_charge(pos, charge);
        }
        let count = &mut self.counts[category.index()];
        *count = count.saturating_add(1);
        self.add_local(pos[0] >> 4, pos[2] >> 4, category);
    }
}

/// `ChunkMap.getPlayersCloseForSpawning`, cached per chunk:
/// none past the natural spawn chunk tracker's range of 8
/// chunks from every player, else the non-spectators within
/// 128 blocks of the chunk's centre. (Horizon indexes players
/// in 8-chunk cells; the direct scan answers identically.)
/// One `entry` lookup answers hit and miss alike: the former
/// `contains_key` + caller-side indexing hashed the chunk
/// twice on every hit (three times on a miss, with the
/// insert) — once per counted mob in `SpawnState::new`, per
/// `after_spawn` and per local-cap check, every tick. The
/// cached list is borrowed, never cloned.
///
/// The tracker-range check is redundant whenever the chunk
/// centre is exact (not saturated): a player 9 chunks away
/// on either axis is at least 136 blocks from the centre
/// (that chunk starts/ends 136 blocks out), so the
/// 128-block distance gate already refuses everyone past
/// the 8-chunk range, and the per-player `floor`/cast/shift
/// and i64 chunk differences on every cache miss are
/// skipped. Only an extreme chunk coordinate, whose centre
/// saturates and can sit beside a player many chunks away,
/// still runs the tracker check.
fn players_near<'a>(players: &[SpawnPlayer],
                    cache: &'a mut PlayersNear,
                    cx: i32, cz: i32) -> &'a [usize] {
    use std::collections::hash_map::Entry;
    match cache.entry(chunk_key(cx, cz)) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => {
            let (x, z) = (f64::from(cx.saturating_mul(16)
                                      .saturating_add(8)),
                          f64::from(cz.saturating_mul(16)
                                      .saturating_add(8)));
            // `cx * 16 + 8` fits an i32 exactly only inside
            // this range; outside it the centre above
            // saturated and no longer implies the tracker
            // range.
            let tracker_needed =
                !(-134_217_728..=134_217_727).contains(&cx)
                    || !(-134_217_728..=134_217_727)
                        .contains(&cz);
            let near: Vec<usize> = players.iter().enumerate()
                .filter(|(_, p)| {
                    // Spectators first: the cheapest check
                    // refuses them before any position math.
                    if p.spectator {
                        return false;
                    }
                    let (dx, dz) =
                        (x - p.position[0], z - p.position[2]);
                    // `!(.. < ..)`, not `.. >= ..`: a NaN
                    // position is refused, as before.
                    if !(dx * dx + dz * dz < 16384.0) {
                        return false;
                    }
                    if !tracker_needed {
                        return true;
                    }
                    let (px, pz) =
                        ((p.position[0].floor() as i32) >> 4,
                         (p.position[2].floor() as i32) >> 4);
                    // i64 differences: an extreme chunk
                    // coordinate (i32::MIN) must read as far
                    // away, not overflow-panic (debug) or
                    // wrap to near (release) in i32
                    // subtraction/abs.
                    (i64::from(px) - i64::from(cx)).abs()
                        .max((i64::from(pz) - i64::from(cz))
                            .abs()) <= 8
                })
                .map(|(i, _)| i)
                .collect();
            entry.insert(near)
        }
    }
}

/// `LocalMobCapCalculator.canSpawn` over an already-found
/// near list: some player close to the chunk is under the
/// category's per-player cap. Split out so `spawn_for_chunk`
/// can answer every category from one cached-list lookup
/// (below) while this stays the single definition of the
/// cap test `can_spawn_local` also uses.
fn local_cap_open(limits: &SpawnLimits,
                  player_counts: &[[i32; 8]],
                  category: Category, near: &[usize]) -> bool {
    let max = category.max(limits);
    near.iter().any(|&p| {
        i64::from(player_counts[p][category.index()]) < max
    })
}

/// `WeightedList.getRandom`, as an index into `list`: the
/// walk keeps the `mobs_at` list itself (a borrowed `Cow`
/// in the common case) plus this index, instead of cloning
/// the picked entry, whose entity `String` allocated on
/// every group pick — up to three per chunk-category pass.
fn weighted_pick_index(list: &[SpawnEntry],
                       random: &mut impl RandomSource)
    -> Option<usize>
{
    let total: i64 = list.iter().map(|e| i64::from(e.weight)).sum();
    if total <= 0 {
        return None;
    }
    // Keep vanilla's exact draw for representable totals.
    // Larger modded lists use one unsigned long modulo the
    // total, a bounded, slightly biased fallback.
    let mut selection = if total <= i64::from(i32::MAX) {
        i64::from(random.next_int_bound(total as i32).ok()?)
    } else {
        ((random.next_long() as u64) % total as u64) as i64
    };
    for (index, e) in list.iter().enumerate() {
        selection -= i64::from(e.weight);
        if selection < 0 {
            return Some(index);
        }
    }
    None
}

/// `WeightedList.getRandom` as the entry itself; the walk
/// picks by index (above), tests read the entry.
#[cfg(test)]
fn weighted_pick<'a>(list: &'a [SpawnEntry],
                     random: &mut impl RandomSource)
    -> Option<&'a SpawnEntry>
{
    weighted_pick_index(list, random).map(|index| &list[index])
}

/// `SpawnerData.count().sample(random)`: a constant draws
/// nothing, and neither does a one-value uniform
/// (`Mth.randomBetweenInclusive` returns `min` undrawn when
/// `min >= max`); drawing `nextInt(1)` there would desync
/// every later draw of the walk.
fn sample_count(entry: &SpawnEntry,
                random: &mut impl RandomSource) -> u32 {
    if entry.constant || entry.max <= entry.min {
        entry.min
    } else {
        // Span in u64: `max - min + 1` over the full u32
        // range is 2^32, which saturating u32 arithmetic
        // understated by one. Keep vanilla's exact draw
        // while the span fits an i32 bound; a wider span
        // (the count fields are u32, so e.g. 0..=u32::MAX
        // is representable here) must not be capped at
        // i32::MAX, which made the whole upper half of
        // the range unreachable. Like `weighted_pick_index`'s
        // large-total fallback, one unsigned long modulo
        // the span covers it (bounded, slightly biased).
        let span = u64::from(entry.max - entry.min) + 1;
        let offset = if span <= i32::MAX as u64 {
            u64::from(random.next_int_bound(span as i32)
                .unwrap_or(0) as u32)
        } else {
            (random.next_long() as u64) % span
        };
        // offset <= max - min, so this lands in min..=max.
        entry.min + offset as u32
    }
}

/// `SpawnerData.equals`: the type and the count provider (the
/// weight is not part of it; a constant and a one-value
/// uniform differ).
fn same_spawner(a: &SpawnEntry, b: &SpawnEntry) -> bool {
    a.entity == b.entity && a.constant == b.constant
        && a.min == b.min && a.max == b.max
}

/// What a spawn pass did, in vanilla's order (for
/// differential tests).
#[derive(Clone, Debug, PartialEq)]
pub enum Event<'a> {
    /// `canSpawnForCategoryLocal` for the chunk.
    Local(Category, bool),
    /// `getRandomPosWithin`'s start.
    Start(Category, [i32; 3]),
    /// An attempt at a position (the nearest player lookup).
    Try(i32, i32),
    /// The type passed `isValidSpawnPostitionForType`; the
    /// spawn state's potential test answered.
    Test(&'a str, [i32; 3], bool),
    /// A mob spawned.
    Spawn(&'a str, [f64; 3], f32),
}

/// A mob the spawner is about to add: the level runs
/// `finalizeSpawn` and adds it.
#[derive(Clone, Debug)]
pub struct SpawnRequest<'a> {
    pub entity: &'a str,
    pub kind: MobType,
    pub position: [f64; 3],
    pub yaw: f32,
    /// Mobs of this group spawned before (the
    /// `SpawnGroupData`'s size).
    pub group_index: u32,
}

/// What adding a [`SpawnRequest`] answered.
#[derive(Clone, Copy, Debug)]
pub struct Spawned {
    /// The group's size limit the new mob's entity parts
    /// answered; `None` leaves `Mob.getMaxSpawnClusterSize`.
    pub cluster_size: Option<u32>,
    /// `TropicalFish.isSchool`.
    pub school: bool,
}

/// `NaturalSpawner.spawnForChunk` for the categories already
/// filtered.
#[allow(clippy::too_many_arguments)]
pub fn spawn_for_chunk<L: NaturalLevel, R: RandomSource>(
    l: &L,
    random: &mut R,
    state: &mut SpawnState,
    categories: &[Category],
    chunk: (i32, i32),
    spawn: &mut dyn FnMut(&L, &SpawnRequest, &mut R)
        -> Option<Spawned>,
    trace: &mut dyn FnMut(Event<'_>),
) {
    if categories.is_empty() {
        return;
    }
    // The near-player indices come from the state's memo,
    // not a hash lookup per category: the former loop
    // re-hashed the same chunk for every filtered category
    // (up to seven hash lookups per spawnable chunk per
    // tick), and its stack-buffer hoist fell back to that
    // per-category lookup past eight near players. The memo
    // is re-ensured at each category's turn because a walk
    // whose wander crosses a chunk border switches it via
    // `after_spawn`; re-ensuring is a tuple compare when it
    // still points here. Only the indices are memoized:
    // each category's cap is still read from the live
    // `player_counts` at its own turn, exactly as vanilla
    // checks it, so a spawn under an earlier (or duplicate)
    // category that fills a later category's local cap is
    // still seen.
    for &category in categories {
        state.ensure_near(chunk.0, chunk.1);
        let local = local_cap_open(
            &state.limits, &state.player_counts, category,
            &state.near_memo);
        trace(Event::Local(category, local));
        if local {
            spawn_category_for_chunk(l, random, state, category,
                                     chunk, spawn, trace);
        }
    }
}

/// `NaturalSpawner.spawnCategoryForChunk`:
/// `getRandomPosWithin` (a column of the chunk, a height up
/// to one above the world surface).
pub fn spawn_category_for_chunk<L: NaturalLevel,
                                R: RandomSource>(
    l: &L,
    random: &mut R,
    state: &mut SpawnState,
    category: Category,
    chunk: (i32, i32),
    spawn: &mut dyn FnMut(&L, &SpawnRequest, &mut R)
        -> Option<Spawned>,
    trace: &mut dyn FnMut(Event<'_>),
) {
    let x = chunk.0.saturating_mul(16).saturating_add(
        random.next_int_bound(16).unwrap_or(0));
    let z = chunk.1.saturating_mul(16).saturating_add(
        random.next_int_bound(16).unwrap_or(0));
    let top = l.world_surface_height(x, z);
    let min = l.min_y();
    // `Mth.randomBetweenInclusive(random, minY, height + 1)`:
    // the inclusive range runs one above the world-surface
    // height, so the bound is `top + 1 - min + 1`. The former
    // `top - min + 1` never drew that topmost layer (and in an
    // empty column, where height == minY, it always drew minY
    // and the `y > min` gate below refused every pass).
    let bound = top.saturating_sub(min).saturating_add(2);
    // `Mth.randomBetweenInclusive` returns `min` undrawn when
    // `min >= height + 1` (bound <= 1, an empty column):
    // drawing `nextInt(1)` there would desync every later
    // draw of the walk from vanilla.
    let y = if bound <= 1 {
        min
    } else {
        min.saturating_add(
            random.next_int_bound(bound).unwrap_or(0))
    };
    trace(Event::Start(category, [x, y, z]));
    if y > min {
        spawn_category_for_position(l, random, state, category,
                                    chunk, [x, y, z], spawn,
                                    trace);
    }
}

/// `getNearestPlayer(x, y, z, -1, false)`'s squared distance;
/// `None` when no player can be measured to. (Horizon
/// measures only players that can be within 128 blocks of the
/// start and reads the rest as infinitely far, which every
/// check answers as the real distance; the direct scan is
/// exact past the exclusion below.)
///
/// Early exit, exact for the only caller: the walk first
/// asks `right_distance`, which refuses any distance that is
/// not past the 24-block exclusion (`> 576.0`), and reads
/// the exact value only for attempts past it. So a player
/// already inside the exclusion settles the attempt and the
/// remaining players are not measured; the value returned
/// then is that player's distance (some value `<= 576.0`),
/// not necessarily the minimum. Past the exclusion the scan
/// runs to the end and returns the exact minimum up to the
/// largest despawn cap (`128^2 = 16384.0`, the only other
/// threshold the caller compares against, beside
/// water-ambient's `64^2`): a player whose x-distance alone
/// already exceeds that cap cannot be the minimum at or
/// under it, so it contributes `INFINITY` instead of its
/// exact distance and its `dy * dy + dz * dz` is skipped —
/// on a many-player level most players are that far from
/// most attempts. The returned value is therefore the exact
/// minimum whenever that minimum is `<= 16384.0`, and some
/// value `> 16384.0` exactly when the true minimum is, which
/// every caller comparison answers identically. NaN
/// handling is the full scan's: a NaN `dy`/`dz` is never
/// capped away (its exact distance is NaN), `f64::min`
/// ignores a NaN player beside a real one and answers NaN
/// when every player is NaN, which `right_distance`
/// refuses.
fn nearest_distance_sqr<L: NaturalLevel>(l: &L, x: f64,
                                         y: f64, z: f64)
    -> Option<f64>
{
    let mut nearest: Option<f64> = None;
    for p in l.nearest_player_positions() {
        let (dx, dy, dz) = (p[0] - x, p[1] - y, p[2] - z);
        let dx_sqr = dx * dx;
        let distance = if dx_sqr > 16384.0
            && !dy.is_nan() && !dz.is_nan()
        {
            f64::INFINITY
        } else {
            dx_sqr + dy * dy + dz * dz
        };
        if distance <= 576.0 {
            return Some(distance);
        }
        nearest = Some(match nearest {
            None => distance,
            Some(best) => best.min(distance),
        });
    }
    nearest
}

/// `isRightDistanceToPlayerAndSpawnPoint`.
fn right_distance<L: NaturalLevel>(l: &L, chunk: (i32, i32),
                                   pos: [i32; 3],
                                   distance: f64) -> bool {
    // `!(distance > 576.0)`, not `distance <= 576.0`: a NaN
    // nearest-player distance (a NaN player position from
    // the seam) answers false to both `<= 576.0` here and
    // `> despawn^2` in the later checks, so it slipped
    // through every distance gate and spawned with no real
    // player in the 24..128 band. NaN is not past the
    // 24-block exclusion, so it is refused here.
    if !(distance > 576.0) {
        return false;
    }
    if let Some(r) = l.respawn() {
        // Vanilla measures the candidate point
        // (x + 0.5, y, z + 0.5) to the shared spawn block's
        // corner (r_x, r_y, r_z), the same point the player
        // distance above is measured to. Centre-to-centre
        // x/z with a centre-to-bottom y (the former formula)
        // shifted the exclusion half a block on every axis.
        let d = [
            f64::from(pos[0]) + 0.5 - f64::from(r[0]),
            f64::from(pos[1]) - f64::from(r[1]),
            f64::from(pos[2]) + 0.5 - f64::from(r[2]),
        ];
        if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < 24.0 * 24.0 {
            return false;
        }
    }
    let (cx, cz) = (pos[0] >> 4, pos[2] >> 4);
    (cx, cz) == chunk || l.can_spawn_in_chunk(cx, cz)
}

/// `isValidSpawnPostitionForType`'s walk-owned checks (misc,
/// despawn distance, still listed where it was not picked)
/// over the level's placement/rules/collision half.
/// `listed`: the position is where the entry was picked from
/// `mobsAt`.
#[allow(clippy::too_many_arguments)]
fn valid_position_for_type<L: NaturalLevel, R: RandomSource>(
    l: &L,
    random: &mut R,
    category: Category,
    entry: &SpawnEntry,
    kind: MobType,
    listed: bool,
    pos: [i32; 3],
    distance: f64,
) -> bool {
    if kind.category == Category::Misc {
        return false;
    }
    let despawn =
        f64::from(kind.category.despawn_distance().pow(2));
    if !kind.spawns_far_from_player && distance > despawn {
        return false;
    }
    // `canSpawnMobAt` comes first in vanilla: an entry no
    // longer listed at this position is refused before
    // `checkSpawnRules` (inside `spawn_position_ok`) draws
    // from `random`; checking the list after the seam would
    // consume those draws for a refused position and desync
    // every later draw of the walk from vanilla.
    if !listed && !l.mobs_at(category, pos).iter()
        .any(|e| same_spawner(e, entry))
    {
        return false;
    }
    l.spawn_position_ok(random, entry, kind, pos)
}

/// `NaturalSpawner.spawnCategoryForPosition` with the spawn
/// state's `canSpawn` and `afterSpawn`: three groups, each
/// wandering from the start for up to its sampled count of
/// attempts.
#[allow(clippy::too_many_arguments)]
pub fn spawn_category_for_position<L: NaturalLevel,
                                   R: RandomSource>(
    l: &L,
    random: &mut R,
    state: &mut SpawnState,
    category: Category,
    chunk: (i32, i32),
    start: [i32; 3],
    spawn: &mut dyn FnMut(&L, &SpawnRequest, &mut R)
        -> Option<Spawned>,
    trace: &mut dyn FnMut(Event<'_>),
) {
    let [x0, y, z0] = start;
    if l.redstone_conductor(start) {
        return;
    }
    let mut spawned: Vec<[f64; 3]> = Vec::new();
    let mut cluster = 0u32;
    'groups: for _ in 0..3 {
        let (mut x, mut z) = (x0, z0);
        // The group's picked list, the entry's index in it,
        // its type and where it was picked. Keeping the list
        // (borrowed `Cow` in the common case) instead of a
        // cloned entry saves the entity `String` allocation
        // per group; the entry cannot change under the walk
        // while the shared level borrow is outstanding, and
        // an owned `Cow` is the same snapshot a clone was.
        let mut current = None;
        let mut group_index = 0u32;
        // u32, not i32: a sampled count above i32::MAX (the
        // entry's count fields are u32) must not wrap to a
        // negative attempt limit that ends the group after
        // its first attempt.
        let mut max = (random.next_float() * 4.0).ceil() as u32;
        let mut ll = 0u32;
        while ll < max {
            ll += 1;
            x = x.saturating_add(
                random.next_int_bound(6).unwrap_or(0)
                    - random.next_int_bound(6).unwrap_or(0));
            z = z.saturating_add(
                random.next_int_bound(6).unwrap_or(0)
                    - random.next_int_bound(6).unwrap_or(0));
            let (xx, zz) = (f64::from(x) + 0.5,
                            f64::from(z) + 0.5);
            trace(Event::Try(x, z));
            let Some(distance) = nearest_distance_sqr(
                l, xx, f64::from(y), zz) else {
                continue;
            };
            if !right_distance(l, chunk, [x, y, z], distance) {
                continue;
            }
            if current.is_none() {
                // Vanilla's reduce-water-ambient roll skips
                // only this attempt (`continue`): the group
                // keeps wandering and rolls again at the next
                // position, still under its initial attempt
                // limit. Folding the skip into the empty-list
                // `None` below (the former code) broke out of
                // the whole group on the first reduced
                // attempt, so a group got one 2% roll instead
                // of one per attempt.
                if category == Category::WaterAmbient
                    && l.reduce_water_ambient([x, y, z])
                    && random.next_float() < 0.98
                {
                    continue;
                }
                let list = l.mobs_at(category, [x, y, z]);
                let Some(index) =
                    weighted_pick_index(&list, random)
                else {
                    break;
                };
                max = sample_count(&list[index], random);
                let kind = l.mob_type(&list[index].entity);
                current = Some((list, index, kind, [x, y, z]));
            }
            let (list, index, kind, picked_at) =
                current.as_ref().expect("picked above");
            let entry = &list[*index];
            // The list the entry was picked from holds it
            // where it was picked.
            let listed = *picked_at == [x, y, z];
            let valid = kind.is_some_and(|kind| {
                valid_position_for_type(l, random, category,
                                        entry, kind, listed,
                                        [x, y, z], distance)
            });
            let Some(kind) = kind.filter(|_| valid) else {
                continue;
            };
            let passed = state.can_spawn(l, &entry.entity,
                                         [x, y, z]);
            trace(Event::Test(&entry.entity, [x, y, z], passed));
            if !passed {
                continue;
            }
            let yaw = random.next_float() * 360.0;
            let despawn = f64::from(
                kind.category.despawn_distance().pow(2));
            let far = distance > despawn && kind.removed_when_far;
            if far || !l.position_ok(&entry.entity, kind,
                                     [xx, f64::from(y), zz],
                                     yaw, &spawned) {
                continue;
            }
            let request = SpawnRequest {
                entity: &entry.entity,
                kind,
                position: [xx, f64::from(y), zz],
                yaw,
                group_index,
            };
            let Some(result) = spawn(l, &request, random) else {
                continue;
            };
            group_index += 1;
            spawned.push(request.position);
            cluster += 1;
            state.after_spawn(l, &entry.entity, kind.category,
                              [x, y, z]);
            trace(Event::Spawn(&entry.entity,
                               [xx, f64::from(y), zz], yaw));
            if cluster >= result.cluster_size
                .unwrap_or(kind.max_cluster_size) {
                break 'groups;
            }
            // TropicalFish.isMaxGroupSizeReached.
            if kind.tropical_fish && !result.school {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_limits_cap_as_vanilla_does() {
        let v = SpawnLimits::VANILLA;
        assert_eq!(cap_scaled(Category::Monster, &v, 289), 70);
        assert_eq!(cap_scaled(Category::Monster, &v, 144), 34);
        assert_eq!(cap_scaled(Category::Creature, &v, 289), 10);
        assert_eq!(cap_scaled(Category::WaterAmbient, &v, 289), 20);
        assert_eq!(Category::Misc.max(&v), -1);
    }

    #[test]
    fn spawn_ticks_default_to_vanilla_and_set_one_category() {
        let mut ticks = SpawnTicks::default();
        assert_eq!(ticks.of(Category::Monster), 1);
        assert_eq!(ticks.of(Category::Creature), 400);
        assert!(ticks.set(Category::Ambient, 20));
        assert_eq!(ticks.of(Category::Ambient), 20);
        assert_eq!(ticks.of(Category::Creature), 400);
        assert!(!ticks.set(Category::Misc, 5));
        assert!(!ticks.set(Category::Misc, 0));
        // ticks-per-spawn 0 disables the category (Paper/Horizon),
        // it is not refused.
        assert!(ticks.set(Category::Monster, 0));
        assert_eq!(ticks.of(Category::Monster), 0);
        assert!(!ticks.due(0, Category::Monster));
        assert!(!ticks.due(1, Category::Monster));
        assert!(!ticks.due(400, Category::Monster));
    }

    #[test]
    fn spawn_ticks_due_gates_each_category() {
        let ticks = SpawnTicks::default();
        assert!(ticks.due(0, Category::Monster));
        assert!(ticks.due(7, Category::Monster));
        assert!(ticks.due(7, Category::WaterCreature));
        assert!(ticks.due(400, Category::Creature));
        assert!(!ticks.due(100, Category::Creature));
        assert!(!ticks.due(399, Category::Creature));
    }

    #[test]
    fn despawn_distances_are_vanilla_and_only_shrink() {
        assert_eq!(despawn_hard_distance(false), 128);
        assert_eq!(despawn_hard_distance(true), 64);
        assert_eq!(despawn_soft_distance(false), 32);
        assert_eq!(despawn_hard_distance_configured(true, Some(200)), 64);
        assert_eq!(despawn_hard_distance_configured(false, Some(90)), 90);
        assert_eq!(
            despawn_soft_distance_configured(false, Some(200), None), 128);
        assert_eq!(
            despawn_soft_distance_configured(false, Some(u32::MAX), None),
            128);
        assert_eq!(
            despawn_soft_distance_configured(true, Some(u32::MAX), None),
            64);
    }

    #[test]
    fn cap_scaled_saturates_and_misc_never_due() {
        let v = SpawnLimits::VANILLA;
        // Vanilla's 70 over `usize::MAX` chunks still fits
        // an i64 after the /289, so the exact scaled cap is
        // answered, not a saturated i64::MAX (the former
        // expectation); only a maxed limit overflows i64
        // and clamps.
        assert_eq!(cap_scaled(Category::Monster, &v, usize::MAX),
                   (70i128 * usize::MAX as i128 / 289) as i64);
        if cfg!(target_pointer_width = "64") {
            let mut maxed = v;
            assert!(maxed.set(Category::Monster, u32::MAX));
            assert_eq!(
                cap_scaled(Category::Monster, &maxed,
                           usize::MAX),
                i64::MAX);
        }
        assert_eq!(cap_scaled(Category::Misc, &v, 289), -1);
        assert_eq!(cap_scaled(Category::Misc, &v, 144), 0);
        assert_eq!(cap_scaled(Category::Monster, &v, 0), 0);
        let ticks = SpawnTicks::default();
        assert!(!ticks.due(0, Category::Misc));
        assert!(!ticks.due(400, Category::Misc));
    }

    #[test]
    fn cap_scaled_fast_path_matches_the_i128_formula() {
        // Regression for the u64 fast path replacing the
        // per-call i128 division: every limit/chunk pair —
        // the fast path, its `u32::MAX`-chunk boundary, the
        // i128 fallback past it, Misc's truncating -1 and a
        // zero limit over a huge chunk count — must answer
        // exactly the clamped i128 formula it replaced.
        let mut chunks: Vec<usize> = vec![
            0, 1, 144, 288, 289, 290, 578,
            u32::MAX as usize - 1, u32::MAX as usize,
        ];
        if cfg!(target_pointer_width = "64") {
            chunks.push(u32::MAX as usize + 1);
            chunks.push(usize::MAX);
        }
        for limit in [0, 1, 70, u32::MAX] {
            let mut limits = SpawnLimits::VANILLA;
            assert!(limits.set(Category::Monster, limit));
            for &count in &chunks {
                let want = (i128::from(limit)
                    * count as i128 / 289)
                    .clamp(i128::from(i64::MIN),
                           i128::from(i64::MAX)) as i64;
                assert_eq!(
                    cap_scaled(Category::Monster, &limits,
                               count),
                    want, "limit {limit}, chunks {count}");
                let want_misc = (-(count as i128) / 289)
                    .clamp(i128::from(i64::MIN),
                           i128::from(i64::MAX)) as i64;
                assert_eq!(
                    cap_scaled(Category::Misc, &limits, count),
                    want_misc, "misc, chunks {count}");
            }
        }
    }

    #[test]
    fn every_category_has_its_vanilla_limit_and_cap() {
        let v = SpawnLimits::VANILLA;
        // (category, vanilla limit, cap over 144 chunks:
        // limit * 144 / 289 rounded down)
        let table = [
            (Category::Monster, 70, 34),
            (Category::Creature, 10, 4),
            (Category::Ambient, 15, 7),
            (Category::Axolotls, 5, 2),
            (Category::UndergroundWaterCreature, 5, 2),
            (Category::WaterCreature, 5, 2),
            (Category::WaterAmbient, 20, 9),
        ];
        for (category, limit, cap144) in table {
            assert_eq!(category.max(&v), limit, "{category:?}");
            assert_eq!(cap_scaled(category, &v, 289), limit);
            assert_eq!(cap_scaled(category, &v, 144), cap144);
            assert_eq!(cap_scaled(category, &v, 0), 0);
            // Two full player squares double the cap exactly.
            assert_eq!(cap_scaled(category, &v, 578), limit * 2);
        }
        // Misc never spawns: -1 per square, truncating to 0
        // below one square, -2 over two.
        assert_eq!(cap_scaled(Category::Misc, &v, 578), -2);
    }

    #[test]
    fn category_table_matches_horizon() {
        assert_eq!(Category::ALL.len(), 8);
        assert_eq!(Category::SPAWNING.len(), 7);
        assert!(!Category::SPAWNING.contains(&Category::Misc));
        for category in Category::ALL {
            assert_eq!(Category::from_name(category.name()), category);
            // Only monsters are unfriendly; only creatures and
            // misc are persistent (never despawn by distance).
            assert_eq!(category.friendly(),
                       category != Category::Monster);
            assert_eq!(category.persistent(), matches!(
                category, Category::Creature | Category::Misc));
            // Hard despawn 128 (64 water-ambient), soft 32 for
            // every category, misc included.
            let hard = if category == Category::WaterAmbient {
                64
            } else {
                128
            };
            assert_eq!(category.despawn_distance(), hard);
            assert_eq!(category.no_despawn_distance(), 32);
        }
        assert_eq!(Category::from_name("no_such_category"),
                   Category::Misc);
        assert_eq!(Category::from_name(""), Category::Misc);
    }

    #[test]
    fn spawn_limits_set_one_category_and_refuse_misc() {
        let mut limits = SpawnLimits::default();
        assert_eq!(limits, SpawnLimits::VANILLA);
        for category in Category::SPAWNING {
            assert!(limits.set(category, 3), "{category:?}");
            assert_eq!(category.max(&limits), 3);
            assert_eq!(cap_scaled(category, &limits, 289), 3);
        }
        // A zero limit disables the category outright.
        assert!(limits.set(Category::Monster, 0));
        assert_eq!(cap_scaled(Category::Monster, &limits, 289), 0);
        assert!(!limits.set(Category::Misc, 99));
        assert_eq!(Category::Misc.max(&limits), -1);
    }

    #[test]
    fn spawn_ticks_cover_every_category() {
        let mut ticks = SpawnTicks::default();
        for category in Category::ALL {
            let want = if category == Category::Creature {
                400
            } else {
                1
            };
            assert_eq!(ticks.of(category), want, "{category:?}");
            assert_eq!(ticks.due(0, category),
                       category != Category::Misc);
            assert_eq!(ticks.due(1, category),
                       !matches!(category,
                                 Category::Creature | Category::Misc));
        }
        // A custom interval is due exactly on its multiples.
        assert!(ticks.set(Category::Ambient, 20));
        assert!(ticks.due(20, Category::Ambient));
        assert!(ticks.due(40, Category::Ambient));
        assert!(!ticks.due(21, Category::Ambient));
        assert!(!ticks.due(39, Category::Ambient));
        // 0 disables a category: never due, even on what would
        // have been its multiples. Refusals (Misc) leave the
        // previous interval untouched.
        assert!(ticks.set(Category::Creature, 0));
        assert_eq!(ticks.of(Category::Creature), 0);
        assert!(!ticks.due(0, Category::Creature));
        assert!(!ticks.due(400, Category::Creature));
        assert!(!ticks.due(800, Category::Creature));
        assert!(!ticks.set(Category::Misc, 20));
        assert_eq!(ticks.of(Category::Misc), 1);
        assert!(!ticks.due(20, Category::Misc));
    }

    #[test]
    fn despawn_configured_edges_only_shrink() {
        // Soft distance is 32 for water-ambient too.
        assert_eq!(despawn_soft_distance(true), 32);
        // A zero configured value means "unset", not instant
        // despawn at the player's feet.
        assert_eq!(despawn_hard_distance_configured(false, Some(0)),
                   128);
        assert_eq!(despawn_hard_distance_configured(true, Some(0)),
                   64);
        assert_eq!(
            despawn_soft_distance_configured(false, Some(0), None),
            32);
        // Configured soft shrinks, and never exceeds a shrunken
        // hard distance.
        assert_eq!(
            despawn_soft_distance_configured(false, Some(16), None),
            16);
        assert_eq!(
            despawn_soft_distance_configured(false, None, Some(16)),
            16);
        assert_eq!(
            despawn_soft_distance_configured(true, Some(48),
                                             Some(40)),
            40);
        // Configured hard above vanilla never expands, for any
        // category.
        assert_eq!(
            despawn_hard_distance_configured(false, Some(u32::MAX)),
            128);
    }
    // ---- spawnForChunk walk ----

    struct FakeLevel {
        entries: Vec<SpawnEntry>,
        players: Vec<[f64; 3]>,
        kind: MobType,
        cost: Option<SpawnCost>,
        valid: bool,
        surface: i32,
        position_checks: std::cell::Cell<u32>,
        unlisted_elsewhere: bool,
        reduce_water: bool,
        respawn: Option<[i32; 3]>,
    }

    impl FakeLevel {
        fn zombie() -> Self {
            Self {
                entries: vec![SpawnEntry {
                    entity: "minecraft:zombie".into(),
                    weight: 1,
                    min: 1,
                    max: 1,
                    constant: true,
                }],
                // 32 blocks east of the [8, 64, 8] start:
                // past the 24-block exclusion, inside despawn.
                players: vec![[40.0, 64.0, 8.0]],
                kind: MobType {
                    category: Category::Monster,
                    width: 0.6,
                    height: 1.95,
                    removed_when_far: true,
                    spawns_far_from_player: false,
                    max_cluster_size: 4,
                    tropical_fish: false,
                },
                cost: None,
                valid: true,
                surface: 64,
                position_checks: std::cell::Cell::new(0),
                unlisted_elsewhere: false,
                reduce_water: false,
                respawn: None,
            }
        }
    }

    impl NaturalLevel for FakeLevel {
        fn spawn_cost(&self, _: &str, _: [i32; 3])
            -> Option<SpawnCost> { self.cost }
        fn min_y(&self) -> i32 { -64 }
        fn world_surface_height(&self, _: i32, _: i32) -> i32 {
            self.surface
        }
        fn redstone_conductor(&self, _: [i32; 3]) -> bool { false }
        fn reduce_water_ambient(&self, _: [i32; 3]) -> bool {
            self.reduce_water
        }
        fn mobs_at(&self, _: Category, pos: [i32; 3])
            -> Cow<'_, [SpawnEntry]> {
            if self.unlisted_elsewhere && pos != [8, 64, 8] {
                Cow::Borrowed(&[])
            } else {
                Cow::Borrowed(&self.entries)
            }
        }
        fn mob_type(&self, _: &str) -> Option<MobType> {
            Some(self.kind)
        }
        fn spawn_position_ok<R: RandomSource>(
            &self, _: &mut R, _: &SpawnEntry, _: MobType,
            _: [i32; 3]) -> bool {
            self.position_checks
                .set(self.position_checks.get() + 1);
            self.valid
        }
        fn position_ok(&self, _: &str, _: MobType,
                       _: [f64; 3], _: f32,
                       _: &[[f64; 3]]) -> bool { self.valid }
        fn nearest_player_positions(&self) -> &[[f64; 3]] {
            &self.players
        }
        fn respawn(&self) -> Option<[i32; 3]> { self.respawn }
        fn can_spawn_in_chunk(&self, _: i32, _: i32) -> bool {
            true
        }
    }

    fn walk_state(level: &FakeLevel) -> SpawnState {
        SpawnState::new(
            level, 289,
            vec![SpawnPlayer {
                position: [40.0, 64.0, 8.0],
                spectator: false,
            }],
            Vec::<Counted>::new(),
            |_, _| true,
        )
    }

    #[test]
    fn filtered_categories_and_local_cap_follow_vanilla() {
        let level = FakeLevel::zombie();
        // 70 counted monsters fill both the global cap over
        // one square (70 * 289 / 289) and the near player's
        // local cap; a persistent mob and a misc entity are
        // not counted at all.
        let mut counted: Vec<Counted> = (0..70).map(|_| Counted {
            entity: "minecraft:zombie",
            category: Category::Monster,
            block: [8, 64, 8],
            is_mob: true,
            persistent: false,
        }).collect();
        counted.push(Counted {
            entity: "minecraft:zombie",
            category: Category::Monster,
            block: [8, 64, 8],
            is_mob: true,
            persistent: true,
        });
        counted.push(Counted {
            entity: "minecraft:item",
            category: Category::Misc,
            block: [8, 64, 8],
            is_mob: false,
            persistent: false,
        });
        let mut state = SpawnState::new(
            &level, 289,
            vec![SpawnPlayer {
                position: [8.0, 64.0, 8.0],
                spectator: false,
            }],
            &counted,
            |_, _| true,
        );
        assert_eq!(state.counts().1[Category::Monster.index()], 70);
        assert!(!state.can_spawn_global(Category::Monster));
        assert!(state.can_spawn_global(Category::Creature));
        assert!(!state.can_spawn_local(Category::Monster, 0, 0));
        assert!(state.can_spawn_local(Category::Creature, 0, 0));
        // Full monsters drop out; peaceful drops them anyway;
        // no-persistent drops creatures.
        let all = state.filtered_categories(true, true);
        assert!(!all.contains(&Category::Monster));
        assert!(all.contains(&Category::Creature));
        let peaceful = state.filtered_categories(false, true);
        assert!(peaceful.iter().all(|c| c.friendly()));
        let no_persistent = state.filtered_categories(true, false);
        assert!(!no_persistent.contains(&Category::Creature));
        // A spectator alone near the chunk opens no local cap,
        // and neither does a player past 128 blocks of the
        // chunk centre.
        let mut spectator = SpawnState::new(
            &level, 289,
            vec![SpawnPlayer {
                position: [8.0, 64.0, 8.0],
                spectator: true,
            }],
            Vec::<Counted>::new(),
            |_, _| true,
        );
        assert!(!spectator.can_spawn_local(Category::Monster, 0, 0));
        let mut far = SpawnState::new(
            &level, 289,
            vec![SpawnPlayer {
                position: [200.0, 64.0, 8.0],
                spectator: false,
            }],
            Vec::<Counted>::new(),
            |_, _| true,
        );
        assert!(!far.can_spawn_local(Category::Monster, 0, 0));
    }

    #[test]
    fn negative_chunks_or_counts_never_open_a_cap() {
        // Regression: a negative spawnable-chunk count
        // scaled Misc's -1 limit to a positive cap, so
        // `can_spawn_global(Misc)` answered true, and a
        // negative `with_others` count erased counted
        // mobs and reopened a filled cap. Chunk/mob
        // counts cannot be negative; bogus negatives are
        // clamped/ignored, never subtracted.
        let level = FakeLevel::zombie();
        let state = SpawnState::new(
            &level, -289, Vec::new(),
            Vec::<Counted>::new(), |_, _| true);
        assert_eq!(state.counts().0, 0);
        assert!(!state.can_spawn_global(Category::Misc));
        assert!(!state.can_spawn_global(Category::Monster));
        assert!(state.filtered_categories(true, true).is_empty());
        let filled = walk_state(&level)
            .with_others(0, [70, 0, 0, 0, 0, 0, 0, 0]);
        assert!(!filled.can_spawn_global(Category::Monster));
        let still = filled.with_others(
            -1000, [-70, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(still.counts().0, 289);
        assert_eq!(
            still.counts().1[Category::Monster.index()], 70);
        assert!(!still.can_spawn_global(Category::Monster));
        assert!(!still.can_spawn_global(Category::Misc));
    }

    #[test]
    fn spawn_potential_charges_gate_and_accumulate() {
        let mut level = FakeLevel::zombie();
        level.cost = Some(SpawnCost {
            charge: 1.0,
            energy_budget: 0.5,
        });
        let counted = [Counted {
            entity: "minecraft:zombie",
            category: Category::Monster,
            block: [0, 64, 0],
            is_mob: true,
            persistent: false,
        }];
        let mut state = SpawnState::new(
            &level, 289,
            vec![SpawnPlayer {
                position: [8.0, 64.0, 8.0],
                spectator: false,
            }],
            &counted,
            |_, _| true,
        );
        // One block away: energy 1 * 1/1 = 1 > budget 0.5.
        assert!(!state.can_spawn(&level, "minecraft:zombie",
                                 [1, 64, 0]));
        // Four blocks away: 1/4 = 0.25 <= 0.5, and afterSpawn
        // charges it and counts it globally and locally.
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [4, 64, 0]));
        state.after_spawn(&level, "minecraft:zombie",
                          Category::Monster, [4, 64, 0]);
        assert_eq!(state.counts().1[Category::Monster.index()], 2);
        // The new charge now blocks its own position outright
        // (zero distance is infinite energy).
        assert!(!state.can_spawn(&level, "minecraft:zombie",
                                 [4, 64, 0]));
        // No cost, no gate.
        level.cost = None;
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [4, 64, 0]));
    }

    #[test]
    fn spawn_for_chunk_walk_spawns_groups_and_counts_them() {
        use horizon_core::random::LegacyRandom;
        let level = FakeLevel::zombie();
        let mut state = walk_state(&level);
        let mut random = LegacyRandom::new(42);
        let mut spawned: Vec<(String, u32)> = Vec::new();
        let mut events: Vec<String> = Vec::new();
        spawn_category_for_position(
            &level, &mut random, &mut state, Category::Monster,
            (0, 0), [8, 64, 8],
            &mut |_, req, _| {
                spawned.push((req.entity.to_owned(),
                              req.group_index));
                Some(Spawned { cluster_size: None, school: false })
            },
            &mut |e| events.push(format!("{e:?}")),
        );
        // Three groups, sampled count 1 each: at most one
        // spawn per group, group_index restarting at 0, every
        // spawn counted in the state.
        assert!(!spawned.is_empty(), "{events:?}");
        assert!(spawned.len() <= 3, "{spawned:?}");
        assert!(spawned.iter().all(|(name, group)| {
            name == "minecraft:zombie" && *group == 0
        }));
        assert_eq!(
            state.counts().1[Category::Monster.index()],
            spawned.len() as i32);
        assert_eq!(
            events.iter().filter(|e| e.starts_with("Spawn")).count(),
            spawned.len());
        assert!(events.iter().all(|e| {
            !e.starts_with("Test") || e.ends_with("true)")
        }), "{events:?}");
    }

    #[test]
    fn walk_cluster_limit_and_too_close_player_stop_spawns() {
        use horizon_core::random::LegacyRandom;
        // Cluster size 1 ends the whole walk at the first
        // spawn, however many groups remain.
        let mut level = FakeLevel::zombie();
        level.kind.max_cluster_size = 1;
        let mut state = walk_state(&level);
        let mut spawned = 0;
        spawn_category_for_position(
            &level, &mut LegacyRandom::new(42), &mut state,
            Category::Monster, (0, 0), [8, 64, 8],
            &mut |_, _, _| {
                spawned += 1;
                Some(Spawned { cluster_size: None, school: false })
            },
            &mut |_| {},
        );
        assert_eq!(spawned, 1);
        // A player inside the 24-block exclusion: every
        // attempt is tried and refused before any pick.
        let mut close = FakeLevel::zombie();
        close.players = vec![[10.0, 64.0, 8.0]];
        let mut state = walk_state(&close);
        let mut spawned = 0;
        let mut tries = 0;
        spawn_category_for_position(
            &close, &mut LegacyRandom::new(42), &mut state,
            Category::Monster, (0, 0), [8, 64, 8],
            &mut |_, _, _| {
                spawned += 1;
                Some(Spawned { cluster_size: None, school: false })
            },
            &mut |e| {
                if matches!(e, Event::Try(..)) {
                    tries += 1;
                }
            },
        );
        assert_eq!(spawned, 0);
        assert!(tries > 0);
        assert_eq!(state.counts().1[Category::Monster.index()], 0);
    }

    #[test]
    fn spawn_for_chunk_gates_on_the_local_cap() {
        use horizon_core::random::LegacyRandom;
        let level = FakeLevel::zombie();
        // No player close to chunk (0, 0): the local cap
        // refuses and no category walk (no Start) runs.
        let mut state = SpawnState::new(
            &level, 289,
            vec![SpawnPlayer {
                position: [400.0, 64.0, 8.0],
                spectator: false,
            }],
            Vec::<Counted>::new(),
            |_, _| true,
        );
        let mut events: Vec<String> = Vec::new();
        spawn_for_chunk(
            &level, &mut LegacyRandom::new(42), &mut state,
            &[Category::Monster], (0, 0),
            &mut |_, _, _| {
                Some(Spawned { cluster_size: None, school: false })
            },
            &mut |e| events.push(format!("{e:?}")),
        );
        assert_eq!(events, ["Local(Monster, false)"]);
        // Player close: local passes and the category walk
        // starts (Start drawn inside the chunk column).
        let mut state = walk_state(&level);
        let mut events: Vec<String> = Vec::new();
        spawn_for_chunk(
            &level, &mut LegacyRandom::new(42), &mut state,
            &[Category::Monster], (2, 0),
            &mut |_, _, _| {
                Some(Spawned { cluster_size: None, school: false })
            },
            &mut |e| events.push(format!("{e:?}")),
        );
        assert_eq!(events[0], "Local(Monster, true)");
        assert!(events[1].starts_with("Start(Monster, ["),
                "{events:?}");
    }

    #[test]
    fn weighted_pick_and_sample_count_draw_as_vanilla() {
        use horizon_core::random::LegacyRandom;
        let entries = [
            SpawnEntry {
                entity: "a".into(), weight: 0,
                min: 1, max: 1, constant: true,
            },
            SpawnEntry {
                entity: "b".into(), weight: 3,
                min: 2, max: 4, constant: false,
            },
        ];
        let mut random = LegacyRandom::new(7);
        // Weight 0 is never picked.
        for _ in 0..8 {
            assert_eq!(
                weighted_pick(&entries, &mut random)
                    .map(|e| e.entity.as_str()),
                Some("b"));
        }
        assert!(weighted_pick(&[], &mut random).is_none());
        // A constant count draws nothing: the next draw is
        // the fresh stream's first.
        let mut random = LegacyRandom::new(7);
        assert_eq!(sample_count(&entries[0], &mut random), 1);
        assert_eq!(random.next_int(),
                   LegacyRandom::new(7).next_int());
        // A one-value uniform (min == max, not constant) also
        // draws nothing, as Mth.randomBetweenInclusive does.
        let one_value = SpawnEntry {
            entity: "c".into(), weight: 1,
            min: 3, max: 3, constant: false,
        };
        let mut random = LegacyRandom::new(7);
        assert_eq!(sample_count(&one_value, &mut random), 3);
        assert_eq!(random.next_int(),
                   LegacyRandom::new(7).next_int());
        // A uniform count stays in range.
        let mut random = LegacyRandom::new(7);
        for _ in 0..32 {
            assert!((2..=4).contains(
                &sample_count(&entries[1], &mut random)));
        }
        // same_spawner ignores weight, not the count provider.
        let mut other = entries[1].clone();
        other.weight = 99;
        assert!(same_spawner(&entries[1], &other));
        other.constant = true;
        assert!(!same_spawner(&entries[1], &other));
    }

    #[test]
    fn local_cap_extreme_chunk_coords_are_far_not_overflow() {
        let level = FakeLevel::zombie();
        let mut state = walk_state(&level);
        // The near player opens the local cap for its chunk.
        assert!(state.can_spawn_local(Category::Monster, 2, 0));
        // Extreme chunk coordinates are far away: no local
        // cap, and no i32 subtraction/abs overflow on the way.
        assert!(!state.can_spawn_local(Category::Monster,
                                       i32::MIN, 0));
        assert!(!state.can_spawn_local(Category::Monster,
                                       i32::MAX, 0));
        assert!(!state.can_spawn_local(Category::Monster,
                                       0, i32::MIN));
        assert!(!state.can_spawn_local(Category::Monster,
                                       0, i32::MAX));
    }

    #[test]
    fn create_state_counts_mobs_only_not_other_entities() {
        // Vanilla createState iterates Mob instances only: a
        // non-mob entity carrying a spawning category adds
        // neither the global count, the local cap, nor its
        // spawn-potential charge. (Before the fix it added
        // the count and charge, suppressing natural spawns.)
        let mut level = FakeLevel::zombie();
        level.cost = Some(SpawnCost {
            charge: 1.0,
            energy_budget: 0.5,
        });
        let counted = [
            Counted {
                entity: "minecraft:zombie",
                category: Category::Monster,
                block: [0, 64, 0],
                is_mob: false,
                persistent: false,
            },
            Counted {
                entity: "minecraft:cow",
                category: Category::Creature,
                block: [0, 64, 0],
                is_mob: false,
                persistent: true,
            },
        ];
        let mut state = SpawnState::new(
            &level, 289,
            vec![SpawnPlayer {
                position: [8.0, 64.0, 8.0],
                spectator: false,
            }],
            &counted,
            |_, _| true,
        );
        assert_eq!(state.counts().1, [0; 8]);
        assert!(state.can_spawn_global(Category::Monster));
        assert!(state.can_spawn_local(Category::Monster, 0, 0));
        // No charge was recorded at [0, 64, 0], so spawning
        // there is not blocked by infinite potential energy.
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [0, 64, 0]));
    }

    #[test]
    fn random_pos_within_reaches_one_above_world_surface() {
        use horizon_core::random::LegacyRandom;
        // FakeLevel: min_y -64, world-surface height 64, so
        // vanilla's inclusive range is -64..=65. The topmost
        // layer (65) must be drawable and nothing above it;
        // with the former bound the start y capped at 64.
        let level = FakeLevel::zombie();
        let mut state = walk_state(&level);
        let mut highest = i32::MIN;
        for seed in 0..2000 {
            spawn_category_for_chunk(
                &level, &mut LegacyRandom::new(seed), &mut state,
                Category::Monster, (0, 0),
                &mut |_, _, _| {
                    Some(Spawned {
                        cluster_size: None,
                        school: false,
                    })
                },
                &mut |e| {
                    if let Event::Start(_, [_, y, _]) = e {
                        assert!((-64..=65).contains(&y), "{y}");
                        highest = highest.max(y);
                    }
                },
            );
        }
        assert_eq!(highest, 65);
    }

    #[test]
    fn empty_column_start_y_draws_nothing() {
        use horizon_core::random::LegacyRandom;
        // Surface at/below min_y - 1: vanilla's inclusive
        // range min..=height+1 is a single value (or empty),
        // so randomBetweenInclusive returns min_y undrawn and
        // the y > min gate refuses the pass. Only the x/z
        // draws are consumed; a nextInt(1) for y would desync
        // the stream.
        for surface in [-65, -100] {
            let mut level = FakeLevel::zombie();
            level.surface = surface;
            let mut state = walk_state(&level);
            let mut random = LegacyRandom::new(42);
            let mut events: Vec<String> = Vec::new();
            spawn_category_for_chunk(
                &level, &mut random, &mut state,
                Category::Monster, (0, 0),
                &mut |_, _, _| {
                    Some(Spawned {
                        cluster_size: None,
                        school: false,
                    })
                },
                &mut |e| events.push(format!("{e:?}")),
            );
            assert_eq!(events.len(), 1, "{events:?}");
            assert!(events[0].contains(", -64,"), "{events:?}");
            let mut expected = LegacyRandom::new(42);
            let _ = expected.next_int_bound(16);
            let _ = expected.next_int_bound(16);
            assert_eq!(random.next_int(), expected.next_int());
        }
    }

    #[test]
    fn unloaded_chunk_mobs_count_and_charge_but_not_locally() {
        // Vanilla createState: the chunkGetter null check
        // wraps only LocalMobCapCalculator.addMob. A mob in
        // a non-FULL border chunk still adds its category
        // count and its spawn-potential charge; dropping
        // all three (the former `continue`) under-filled
        // the global cap and lost the charge.
        let mut level = FakeLevel::zombie();
        level.cost = Some(SpawnCost {
            charge: 1.0,
            energy_budget: 0.5,
        });
        let counted: Vec<Counted> = (0..70).map(|_| Counted {
            entity: "minecraft:zombie",
            category: Category::Monster,
            block: [0, 64, 0],
            is_mob: true,
            persistent: false,
        }).collect();
        let mut state = SpawnState::new(
            &level, 289,
            vec![SpawnPlayer {
                position: [8.0, 64.0, 8.0],
                spectator: false,
            }],
            &counted,
            |_, _| false,
        );
        // Global cap over one square is full (70 counted)...
        assert_eq!(state.counts().1[Category::Monster.index()], 70);
        assert!(!state.can_spawn_global(Category::Monster));
        // ...but no local cap was charged to the near player.
        assert!(state.can_spawn_local(Category::Monster, 0, 0));
        // The charges were recorded: their own position is
        // blocked outright, 200 blocks away the summed
        // energy 70/200 = 0.35 fits the 0.5 budget.
        assert!(!state.can_spawn(&level, "minecraft:zombie",
                                 [0, 64, 0]));
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [200, 64, 0]));
    }

    #[test]
    fn negative_spawn_charge_keeps_its_sign_at_zero_distance() {
        // Vanilla PotentialCalculator is charge / sqrt(dist):
        // a recorded negative charge at the candidate's own
        // position is -infinity, and times the new spawn's
        // negative charge the energy change is +infinity, so
        // the budget test refuses. The former special case
        // forced +infinity for the recorded charge whatever
        // its sign, flipping the product to -infinity and
        // letting the spawn through.
        let mut level = FakeLevel::zombie();
        level.cost = Some(SpawnCost {
            charge: -1.0,
            energy_budget: 0.5,
        });
        let counted = [Counted {
            entity: "minecraft:zombie",
            category: Category::Monster,
            block: [0, 64, 0],
            is_mob: true,
            persistent: false,
        }];
        let mut state = SpawnState::new(
            &level, 289,
            vec![SpawnPlayer {
                position: [8.0, 64.0, 8.0],
                spectator: false,
            }],
            &counted,
            |_, _| true,
        );
        assert!(!state.can_spawn(&level, "minecraft:zombie",
                                 [0, 64, 0]));
        // Four blocks away the signed formula is unchanged:
        // (-1 / 4) * -1 = 0.25, within the 0.5 budget.
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [4, 64, 0]));
    }

    #[test]
    fn sampled_count_above_i32_max_does_not_end_the_group() {
        use horizon_core::random::LegacyRandom;
        // A constant count of i32::MAX + 1: cast to i32 it
        // wrapped negative and the group ended after its
        // first attempt (one spawn per group, group_index
        // always 0). As u32 the first group keeps attempting
        // until the cluster limit of 4 stops the walk.
        let mut level = FakeLevel::zombie();
        level.entries[0].min = i32::MAX as u32 + 1;
        level.entries[0].max = i32::MAX as u32 + 1;
        let mut state = walk_state(&level);
        let mut groups: Vec<u32> = Vec::new();
        spawn_category_for_position(
            &level, &mut LegacyRandom::new(42), &mut state,
            Category::Monster, (0, 0), [8, 64, 8],
            &mut |_, req, _| {
                groups.push(req.group_index);
                Some(Spawned { cluster_size: None, school: false })
            },
            &mut |_| {},
        );
        assert_eq!(groups, [0, 1, 2, 3]);
        assert_eq!(state.counts().1[Category::Monster.index()], 4);
    }

    #[test]
    fn sample_count_wider_than_i32_reaches_upper_half() {
        use horizon_core::random::LegacyRandom;
        // A uniform count over the full u32 range: the span
        // is 2^32, past any i32 bound. Capping the bound at
        // i32::MAX (the former code) sampled only
        // 0..i32::MAX, so no count above i32::MAX - 1 was
        // ever drawn however wide the entry's range was.
        let wide = SpawnEntry {
            entity: "wide".into(), weight: 1,
            min: 0, max: u32::MAX, constant: false,
        };
        let mut highest = 0u32;
        for seed in 0..64 {
            let drawn =
                sample_count(&wide, &mut LegacyRandom::new(seed));
            highest = highest.max(drawn);
        }
        assert!(highest > i32::MAX as u32, "{highest}");
        // A shifted wide range stays inside min..=max and
        // likewise reaches past its i32-bound ceiling.
        let shifted = SpawnEntry {
            entity: "shifted".into(), weight: 1,
            min: i32::MAX as u32, max: u32::MAX,
            constant: false,
        };
        let mut highest = 0u32;
        for seed in 0..64 {
            let drawn = sample_count(
                &shifted, &mut LegacyRandom::new(seed));
            assert!((shifted.min..=shifted.max).contains(&drawn));
            highest = highest.max(drawn);
        }
        assert!(highest > shifted.min, "{highest}");
    }

    #[test]
    fn unlisted_entry_refused_before_spawn_rules_seam() {
        use horizon_core::random::LegacyRandom;
        // Vanilla `canSpawnMobAt` comes first: an entry picked
        // elsewhere but no longer listed at this position is
        // refused before `checkSpawnRules` draws from the
        // random stream. The former order ran the bundled
        // `spawn_position_ok` seam (placement + rules +
        // collision) first, consuming those draws for a
        // position that was refused anyway.
        let mut level = FakeLevel::zombie();
        level.unlisted_elsewhere = true;
        let entry = level.entries[0].clone();
        let mut random = LegacyRandom::new(42);
        assert!(!valid_position_for_type(
            &level, &mut random, Category::Monster, &entry,
            level.kind, false, [9, 64, 8], 1024.0));
        assert_eq!(level.position_checks.get(), 0);
        assert_eq!(random.next_int(),
                   LegacyRandom::new(42).next_int());
        // Where it was picked (`listed`), the seam runs.
        assert!(valid_position_for_type(
            &level, &mut random, Category::Monster, &entry,
            level.kind, true, [9, 64, 8], 1024.0));
        assert_eq!(level.position_checks.get(), 1);
    }

    #[test]
    fn respawn_exclusion_measures_to_spawn_block_corner() {
        // Vanilla measures the candidate point (x + 0.5, y,
        // z + 0.5) to the shared spawn block's corner
        // (r_x, r_y, r_z), not centre-to-centre: the former
        // formula shifted the 24-block exclusion half a block
        // on every axis, letting spawns 24 blocks west/north
        // of spawn through (24^2 + 0.5^2 > 576) and refusing
        // a spawn exactly 24 blocks above it (23.5^2 < 576).
        let mut level = FakeLevel::zombie();
        level.respawn = Some([0, 64, 0]);
        // Player distance already past the 24-block gate.
        let far = 1024.0;
        assert!(!right_distance(&level, (-2, 0), [-24, 64, 0], far));
        assert!(right_distance(&level, (1, 0), [24, 64, 0], far));
        assert!(!right_distance(&level, (0, -2), [0, 64, -24], far));
        assert!(right_distance(&level, (0, 1), [0, 64, 24], far));
        // Exactly 24 above/below: 576 is not inside 576.
        assert!(right_distance(&level, (0, 0), [0, 88, 0], far));
        assert!(right_distance(&level, (0, 0), [0, 40, 0], far));
        assert!(!right_distance(&level, (0, 0), [0, 87, 0], far));
    }

    #[test]
    fn nan_player_distance_spawns_nothing() {
        use horizon_core::random::LegacyRandom;
        // A NaN nearest-player distance answers false to
        // `distance <= 576.0` and to every later
        // `distance > despawn^2` check, so the former gate
        // let it through and the walk spawned with no real
        // player in the 24..128 band. The gate now requires
        // the distance to be past the exclusion, which NaN
        // is not; finite distances answer as before.
        let mut level = FakeLevel::zombie();
        assert!(!right_distance(&level, (0, 0), [8, 64, 8],
                                f64::NAN));
        assert!(!right_distance(&level, (0, 0), [8, 64, 8],
                                576.0));
        assert!(right_distance(&level, (0, 0), [8, 64, 8],
                               577.0));
        level.players = vec![[f64::NAN, 64.0, 8.0]];
        let mut state = walk_state(&level);
        let mut spawned = 0;
        let mut tries = 0;
        spawn_category_for_position(
            &level, &mut LegacyRandom::new(42), &mut state,
            Category::Monster, (0, 0), [8, 64, 8],
            &mut |_, _, _| {
                spawned += 1;
                Some(Spawned { cluster_size: None, school: false })
            },
            &mut |e| {
                if matches!(e, Event::Try(..)) {
                    tries += 1;
                }
            },
        );
        assert_eq!(spawned, 0);
        assert!(tries > 0);
        assert_eq!(state.counts().1[Category::Monster.index()], 0);
    }

    #[test]
    fn local_cap_cache_hits_stay_per_chunk_and_player() {
        // Regression for borrowing the cached players-near
        // list instead of cloning it per call: interleaved
        // cache hits for two chunks near different players
        // must keep each player's local count separate, and
        // `after_spawn` on the hit path must charge only the
        // player near its chunk.
        let level = FakeLevel::zombie();
        // Player A at chunk (0, 0), player B at chunk
        // (12, 0): each is past the 8-chunk tracker range of
        // the other's chunk, so neither opens its cap.
        let mut counted: Vec<Counted> = (0..70).map(|_| Counted {
            entity: "minecraft:zombie",
            category: Category::Monster,
            block: [8, 64, 8],
            is_mob: true,
            persistent: false,
        }).collect();
        counted.extend((0..69).map(|_| Counted {
            entity: "minecraft:zombie",
            category: Category::Monster,
            block: [200, 64, 8],
            is_mob: true,
            persistent: false,
        }));
        let mut state = SpawnState::new(
            &level, 289,
            vec![
                SpawnPlayer {
                    position: [8.0, 64.0, 8.0],
                    spectator: false,
                },
                SpawnPlayer {
                    position: [200.0, 64.0, 8.0],
                    spectator: false,
                },
            ],
            &counted,
            |_, _| true,
        );
        // A's local monster cap (70) is full, B's (69) is
        // not; repeated interleaved checks are cache hits
        // and must answer identically every time.
        for _ in 0..3 {
            assert!(!state.can_spawn_local(Category::Monster, 0, 0));
            assert!(state.can_spawn_local(Category::Monster, 12, 0));
            assert!(state.can_spawn_local(Category::Creature, 0, 0));
        }
        // One spawn near B fills B's cap too, without
        // touching A's counts or the creature cap.
        state.after_spawn(&level, "minecraft:zombie",
                          Category::Monster, [200, 64, 8]);
        assert!(!state.can_spawn_local(Category::Monster, 12, 0));
        assert!(!state.can_spawn_local(Category::Monster, 0, 0));
        assert!(state.can_spawn_local(Category::Creature, 12, 0));
        assert_eq!(state.counts().1[Category::Monster.index()],
                   140);
    }

    #[test]
    fn players_near_cache_one_entry_per_chunk_any_sign() {
        // Regression for the single-`entry`-lookup cache with
        // the chunk hasher: 139 counted mobs in two chunks
        // (one at negative coordinates) must leave exactly
        // two cache entries however often the chunks are
        // re-asked, each player's local count stays its own,
        // and a far chunk caches its empty list once.
        let level = FakeLevel::zombie();
        let mut counted: Vec<Counted> = (0..70).map(|_| Counted {
            entity: "minecraft:zombie",
            category: Category::Monster,
            block: [8, 64, 8],
            is_mob: true,
            persistent: false,
        }).collect();
        counted.extend((0..69).map(|_| Counted {
            entity: "minecraft:zombie",
            category: Category::Monster,
            block: [-184, 64, 8],
            is_mob: true,
            persistent: false,
        }));
        let mut state = SpawnState::new(
            &level, 289,
            vec![
                SpawnPlayer {
                    position: [8.0, 64.0, 8.0],
                    spectator: false,
                },
                // Chunk (-12, 0), past the 8-chunk tracker
                // range of chunk (0, 0) and vice versa.
                SpawnPlayer {
                    position: [-184.0, 64.0, 8.0],
                    spectator: false,
                },
            ],
            &counted,
            |_, _| true,
        );
        assert_eq!(state.players_near.len(), 2);
        for _ in 0..3 {
            assert!(!state.can_spawn_local(Category::Monster, 0, 0));
            assert!(state.can_spawn_local(Category::Monster,
                                           -12, 0));
        }
        assert_eq!(state.players_near.len(), 2);
        // Filling the negative chunk's cap touches neither
        // the other player nor the cache size.
        state.after_spawn(&level, "minecraft:zombie",
                          Category::Monster, [-184, 64, 8]);
        assert!(!state.can_spawn_local(Category::Monster, -12, 0));
        assert!(state.can_spawn_local(Category::Creature, -12, 0));
        assert_eq!(state.players_near.len(), 2);
        assert_eq!(state.counts().1[Category::Monster.index()],
                   140);
        // A chunk near nobody: no local cap, one empty entry.
        assert!(!state.can_spawn_local(Category::Monster,
                                        100, 100));
        assert!(!state.can_spawn_local(Category::Monster,
                                        100, 100));
        assert_eq!(state.players_near.len(), 3);
        assert!(state.players_near[&chunk_key(100, 100)]
            .is_empty());
    }

    #[test]
    fn players_near_distance_gate_alone_matches_tracker() {
        // Regression for skipping the 8-chunk tracker check
        // when the chunk centre is exact: the 128-block
        // distance gate alone must answer identically to
        // distance-plus-tracker for every position around
        // the chunk, boundaries included (a player 9 chunks
        // out is at least 136 blocks from the centre).
        let offsets = [
            -160.0, -136.5, -136.0, -128.5, -128.0, -127.5,
            -120.0, -8.0, 0.0, 119.5, 120.0, 127.5, 128.0,
            135.5, 136.0, 160.0,
        ];
        for (cx, cz) in [(0, 0), (3, -2), (-5, 4)] {
            let (x, z) = (f64::from(cx * 16 + 8),
                          f64::from(cz * 16 + 8));
            let mut players: Vec<SpawnPlayer> = Vec::new();
            for &dx in &offsets {
                for &dz in &offsets {
                    players.push(SpawnPlayer {
                        position: [x + dx, 64.0, z + dz],
                        spectator: false,
                    });
                }
            }
            // A spectator at the centre, a NaN position and
            // an infinite one are refused either way.
            players.push(SpawnPlayer {
                position: [x, 64.0, z], spectator: true,
            });
            players.push(SpawnPlayer {
                position: [f64::NAN, 64.0, z],
                spectator: false,
            });
            players.push(SpawnPlayer {
                position: [f64::INFINITY, 64.0, z],
                spectator: false,
            });
            let want: Vec<usize> = players.iter().enumerate()
                .filter(|(_, p)| {
                    if p.spectator {
                        return false;
                    }
                    let (px, pz) =
                        ((p.position[0].floor() as i32) >> 4,
                         (p.position[2].floor() as i32) >> 4);
                    if (i64::from(px) - i64::from(cx)).abs()
                        .max((i64::from(pz) - i64::from(cz))
                            .abs()) > 8
                    {
                        return false;
                    }
                    let (dx, dz) =
                        (x - p.position[0], z - p.position[2]);
                    dx * dx + dz * dz < 16384.0
                })
                .map(|(i, _)| i)
                .collect();
            let mut cache = PlayersNear::default();
            assert_eq!(players_near(&players, &mut cache, cx, cz),
                       want.as_slice(), "chunk ({cx}, {cz})");
        }
        // Extreme chunks keep the tracker check: beside the
        // saturated centre of chunk i32::MAX the distance
        // gate passes, but the player is far more than 8
        // chunks away and stays excluded. At the exact-
        // centre boundary, and one chunk past it where the
        // saturated centre is still within tracker range,
        // the player at the centre is included as before.
        let at = |pos: f64| [SpawnPlayer {
            position: [pos, 64.0, 8.0], spectator: false,
        }];
        let mut cache = PlayersNear::default();
        assert!(players_near(&at(f64::from(i32::MAX)),
                             &mut cache, i32::MAX, 0).is_empty());
        assert!(players_near(&at(f64::from(i32::MIN)),
                             &mut cache, i32::MIN, 0).is_empty());
        assert_eq!(players_near(&at(2_147_483_640.0),
                                &mut cache, 134_217_727, 0),
                   [0]);
        assert_eq!(players_near(&at(-2_147_483_640.0),
                                &mut cache, -134_217_728, 0),
                   [0]);
        assert_eq!(players_near(&at(f64::from(i32::MAX)),
                                &mut cache, 134_217_728, 0),
                   [0]);
        assert_eq!(players_near(&at(f64::from(i32::MIN)),
                                &mut cache, -134_217_729, 0),
                   [0]);
    }

    #[test]
    fn reduce_water_ambient_skips_attempt_not_group() {
        use horizon_core::random::LegacyRandom;
        // Vanilla's 98% reduce-water-ambient roll is a
        // `continue`: only that attempt is skipped and the
        // group rolls again at its next wander position
        // under its initial attempt limit. Folding the skip
        // into the empty-list break (the former code) ended
        // each group on its first reduced attempt: seed 0
        // tried exactly once per group (3 tries) and spawned
        // nothing. Retrying, the same seed tries on and a
        // later roll passes, spawning one.
        let mut level = FakeLevel::zombie();
        level.reduce_water = true;
        level.kind.category = Category::WaterAmbient;
        let mut state = walk_state(&level);
        let mut spawned = 0;
        let mut tries = 0;
        spawn_category_for_position(
            &level, &mut LegacyRandom::new(0), &mut state,
            Category::WaterAmbient, (0, 0), [8, 64, 8],
            &mut |_, _, _| {
                spawned += 1;
                Some(Spawned { cluster_size: None, school: false })
            },
            &mut |e| {
                if matches!(e, Event::Try(..)) {
                    tries += 1;
                }
            },
        );
        assert!(tries > 3, "{tries}");
        assert_eq!(spawned, 1);
        assert_eq!(
            state.counts().1[Category::WaterAmbient.index()], 1);
    }

    #[test]
    fn energy_early_exit_matches_full_vanilla_sum() {
        // The budget early exit may only run when every
        // recorded charge shares the new charge's sign
        // (partial energy then only grows). Mixed signs
        // must run the full sum: here the first term alone
        // (1/1) passes the 0.5 budget, but the negative
        // second term (-1/2) pulls the energy back to
        // exactly 0.5, so the spawn is allowed — an
        // unguarded early exit would refuse it.
        let mut level = FakeLevel::zombie();
        level.cost = Some(SpawnCost {
            charge: 1.0,
            energy_budget: 0.5,
        });
        let mut state = walk_state(&level);
        state.add_charge([1, 64, 0], 1.0);
        assert!(state.charges_nonnegative);
        assert!(!state.charges_nonpositive);
        state.add_charge([2, 64, 0], -1.0);
        assert!(!state.charges_nonnegative);
        assert!(!state.charges_nonpositive);
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [0, 64, 0]));
        // Same-sign positives: over budget stays over, and
        // within budget (1/4 + 1/100) stays within.
        let mut state = walk_state(&level);
        state.add_charge([1, 64, 0], 1.0);
        state.add_charge([100, 64, 0], 1.0);
        assert!(!state.can_spawn(&level, "minecraft:zombie",
                                 [0, 64, 0]));
        let mut state = walk_state(&level);
        state.add_charge([4, 64, 0], 1.0);
        state.add_charge([100, 64, 0], 1.0);
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [0, 64, 0]));
        // Same-sign negatives with a negative new charge:
        // (-1/1) * -1 = 1 passes the budget, (-1/4) * -1
        // = 0.25 does not; a later positive term pulling
        // the sum back to -0.5 (energy 0.5) is allowed.
        level.cost = Some(SpawnCost {
            charge: -1.0,
            energy_budget: 0.5,
        });
        let mut state = walk_state(&level);
        state.add_charge([1, 64, 0], -1.0);
        assert!(!state.can_spawn(&level, "minecraft:zombie",
                                 [0, 64, 0]));
        let mut state = walk_state(&level);
        state.add_charge([4, 64, 0], -1.0);
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [0, 64, 0]));
        let mut state = walk_state(&level);
        state.add_charge([1, 64, 0], -1.0);
        state.add_charge([2, 64, 0], 1.0);
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [0, 64, 0]));
        // A NaN recorded charge clears both sign flags and
        // the full sum answers NaN, which no budget allows.
        level.cost = Some(SpawnCost {
            charge: 1.0,
            energy_budget: 0.5,
        });
        let mut state = walk_state(&level);
        state.add_charge([1, 64, 0], f64::NAN);
        assert!(!state.charges_nonnegative);
        assert!(!state.charges_nonpositive);
        assert!(!state.can_spawn(&level, "minecraft:zombie",
                                 [0, 64, 0]));
        // An infinite budget allows even zero-distance
        // infinite energy (inf > inf is false, so the
        // early exit does not fire); a zero charge's
        // energy is 0, within a 0 budget but not a
        // negative one.
        level.cost = Some(SpawnCost {
            charge: 1.0,
            energy_budget: f64::INFINITY,
        });
        let mut state = walk_state(&level);
        state.add_charge([0, 64, 0], 1.0);
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [0, 64, 0]));
        level.cost = Some(SpawnCost {
            charge: 0.0,
            energy_budget: 0.0,
        });
        let mut state = walk_state(&level);
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [0, 64, 0]));
        level.cost = Some(SpawnCost {
            charge: 0.0,
            energy_budget: -1.0,
        });
        assert!(!state.can_spawn(&level, "minecraft:zombie",
                                 [0, 64, 0]));
    }

    #[test]
    fn chunk_hasher_mixes_both_coordinates() {
        // The cache hasher must mix cx and cz (and their
        // order/sign): every chunk of a player's 17x17 square
        // hashes distinctly, so the grid does not collapse
        // into a few buckets. The packed `i64` key hashes in
        // one mix instead of the tuple key's two, so the
        // packing itself must also be bijective — distinct
        // chunks never share a key, swapped or sign-flipped
        // coordinates included, extremes included.
        use std::hash::Hash;
        let mut hashes = std::collections::HashSet::new();
        let mut keys = std::collections::HashSet::new();
        for cx in -8..=8 {
            for cz in -8..=8 {
                assert!(keys.insert(chunk_key(cx, cz)),
                        "({cx}, {cz})");
                let mut hasher = ChunkHasher::default();
                chunk_key(cx, cz).hash(&mut hasher);
                assert!(hashes.insert(hasher.finish()),
                        "({cx}, {cz})");
            }
        }
        assert_eq!(keys.len(), 289);
        assert_eq!(hashes.len(), 289);
        for (a, b) in [
            ((1, 2), (2, 1)),
            ((-1, 0), (0, -1)),
            ((i32::MIN, 0), (0, i32::MIN)),
            ((i32::MAX, -1), (-1, i32::MAX)),
            ((-1, -1), (0, 0)),
        ] {
            assert_ne!(chunk_key(a.0, a.1),
                       chunk_key(b.0, b.1), "{a:?} {b:?}");
        }
    }

    #[test]
    fn hot_gates_keep_exact_answers_without_the_slow_path() {
        // Regression for the two hot-path shortcuts: an
        // interval of 1 answers due directly (no runtime
        // modulo), and the nearest-player scan stops at the
        // first player inside the 24-block exclusion. Both
        // must answer exactly as the slow paths did where
        // the caller reads the value.
        let mut ticks = SpawnTicks::default();
        // Interval 1: due on every tick, however large.
        for tick in [0, 1, 7, 400, u64::MAX] {
            assert!(ticks.due(tick, Category::Monster));
            assert!(ticks.due(tick, Category::WaterAmbient));
        }
        // Interval 0 still disables, a longer interval is
        // still due only on its multiples, Misc never.
        assert!(ticks.set(Category::Monster, 0));
        assert!(!ticks.due(0, Category::Monster));
        assert!(ticks.set(Category::Monster, 20));
        assert!(ticks.due(40, Category::Monster));
        assert!(!ticks.due(41, Category::Monster));
        assert!(!ticks.due(0, Category::Misc));

        let mut level = FakeLevel::zombie();
        // Inside the exclusion the scan may stop early:
        // 10 blocks east (100) is returned although a later
        // player at 5 blocks (25) is nearer — both refuse
        // in right_distance, which is all the caller reads.
        level.players = vec![[18.0, 64.0, 8.0], [13.0, 64.0, 8.0]];
        assert_eq!(
            nearest_distance_sqr(&level, 8.0, 64.0, 8.0),
            Some(100.0));
        assert!(!right_distance(&level, (0, 0), [8, 64, 8],
                                100.0));
        // Past the exclusion the exact minimum is returned,
        // whichever order the players come in.
        level.players = vec![[108.5, 64.0, 8.5], [40.5, 64.0, 8.5]];
        assert_eq!(
            nearest_distance_sqr(&level, 8.5, 64.0, 8.5),
            Some(1024.0));
        level.players.reverse();
        assert_eq!(
            nearest_distance_sqr(&level, 8.5, 64.0, 8.5),
            Some(1024.0));
        // Exactly on the exclusion boundary (24^2) refuses;
        // one block past it is measured exactly.
        level.players = vec![[32.5, 64.0, 8.5]];
        assert_eq!(
            nearest_distance_sqr(&level, 8.5, 64.0, 8.5),
            Some(576.0));
        assert!(!right_distance(&level, (0, 0), [8, 64, 8],
                                576.0));
        level.players = vec![[33.5, 64.0, 8.5]];
        assert_eq!(
            nearest_distance_sqr(&level, 8.5, 64.0, 8.5),
            Some(625.0));
        // NaN handling is the full scan's: ignored beside a
        // real player, NaN (refused) when alone, None when
        // there is no player at all.
        level.players = vec![[f64::NAN, 64.0, 8.5],
                             [40.5, 64.0, 8.5]];
        assert_eq!(
            nearest_distance_sqr(&level, 8.5, 64.0, 8.5),
            Some(1024.0));
        level.players = vec![[40.5, 64.0, 8.5],
                             [f64::NAN, 64.0, 8.5]];
        assert_eq!(
            nearest_distance_sqr(&level, 8.5, 64.0, 8.5),
            Some(1024.0));
        level.players = vec![[f64::NAN, 64.0, 8.5]];
        assert!(nearest_distance_sqr(&level, 8.5, 64.0, 8.5)
            .is_some_and(|d| d.is_nan()));
        level.players = Vec::new();
        assert_eq!(
            nearest_distance_sqr(&level, 8.5, 64.0, 8.5), None);
    }

    #[test]
    fn nearest_scan_caps_far_x_without_hiding_near_or_nan() {
        // Regression for skipping `dy * dy + dz * dz` when
        // the x-distance alone passes the 128-block despawn
        // cap: such a player contributes INFINITY, the exact
        // minimum at or under 16384 is unchanged whichever
        // order players come in, and a NaN coordinate is
        // never capped away into a spawnable infinity.
        let mut level = FakeLevel::zombie();
        // 192 blocks east: capped, past every caller
        // threshold exactly as its true 36864 is.
        level.players = vec![[200.5, 64.0, 8.5]];
        assert_eq!(
            nearest_distance_sqr(&level, 8.5, 64.0, 8.5),
            Some(f64::INFINITY));
        assert!(right_distance(&level, (0, 0), [8, 64, 8],
                               f64::INFINITY));
        // Exactly 128 east is on the cap, not past it: the
        // exact 16384 is returned, uncapped.
        level.players = vec![[136.5, 64.0, 8.5]];
        assert_eq!(
            nearest_distance_sqr(&level, 8.5, 64.0, 8.5),
            Some(16384.0));
        // Far on y alone takes the exact path: 200^2.
        level.players = vec![[8.5, 264.0, 8.5]];
        assert_eq!(
            nearest_distance_sqr(&level, 8.5, 64.0, 8.5),
            Some(40000.0));
        // A capped player never hides a nearer exact one,
        // in either order.
        for players in [
            vec![[200.5, 64.0, 8.5], [40.5, 64.0, 8.5]],
            vec![[40.5, 64.0, 8.5], [200.5, 64.0, 8.5]],
        ] {
            level.players = players;
            assert_eq!(
                nearest_distance_sqr(&level, 8.5, 64.0, 8.5),
                Some(1024.0));
        }
        // Far on x but NaN on y: the exact distance is NaN
        // and stays NaN (refused), not the capped infinity
        // a spawns-far type could otherwise slip through.
        level.players = vec![[200.5, f64::NAN, 8.5]];
        let distance =
            nearest_distance_sqr(&level, 8.5, 64.0, 8.5);
        assert!(distance.is_some_and(|d| d.is_nan()));
        assert!(!right_distance(&level, (0, 0), [8, 64, 8],
                                distance.unwrap()));
        // Beside a real player the NaN is still ignored.
        level.players = vec![[200.5, f64::NAN, 8.5],
                             [40.5, 64.0, 8.5]];
        assert_eq!(
            nearest_distance_sqr(&level, 8.5, 64.0, 8.5),
            Some(1024.0));
    }

    #[test]
    fn group_pick_keeps_list_and_index_not_a_cloned_entry() {
        use horizon_core::random::LegacyRandom;
        // Regression for picking by index into the kept
        // `mobs_at` list instead of cloning the picked
        // entry (an entity `String` allocation per group):
        // the index pick draws exactly as the entry pick
        // did, a zero-weight entry is never the index, and
        // empty / non-positive-total lists pick nothing.
        let entries = [
            SpawnEntry {
                entity: "a".into(), weight: 0,
                min: 1, max: 1, constant: true,
            },
            SpawnEntry {
                entity: "b".into(), weight: 3,
                min: 4, max: 4, constant: true,
            },
        ];
        for seed in 0..16 {
            let mut by_index = LegacyRandom::new(seed);
            assert_eq!(
                weighted_pick_index(&entries, &mut by_index),
                Some(1));
            let mut by_entry = LegacyRandom::new(seed);
            assert_eq!(
                weighted_pick(&entries, &mut by_entry)
                    .map(|e| e.entity.as_str()),
                Some("b"));
            assert_eq!(by_index.next_int(), by_entry.next_int());
        }
        assert_eq!(
            weighted_pick_index(&[], &mut LegacyRandom::new(7)),
            None);
        assert_eq!(
            weighted_pick_index(&entries[..1],
                                &mut LegacyRandom::new(7)),
            None);
        // The walk spawns only the picked entry, across the
        // whole group: the player 64 blocks east can be
        // neither entered (24-block exclusion) nor left
        // (128-block despawn) by the group's wander, so all
        // four sampled attempts spawn "b" and the cluster
        // limit of 4 ends the walk, whatever the draws.
        let mut level = FakeLevel::zombie();
        level.entries = entries.to_vec();
        level.players = vec![[72.0, 64.0, 8.0]];
        let mut state = walk_state(&level);
        let mut spawned: Vec<String> = Vec::new();
        spawn_category_for_position(
            &level, &mut LegacyRandom::new(42), &mut state,
            Category::Monster, (0, 0), [8, 64, 8],
            &mut |_, req, _| {
                spawned.push(req.entity.to_owned());
                Some(Spawned { cluster_size: None, school: false })
            },
            &mut |_| {},
        );
        assert_eq!(spawned, ["b", "b", "b", "b"]);
        assert_eq!(state.counts().1[Category::Monster.index()],
                   4);
    }

    #[test]
    fn zero_spawn_charge_keeps_vanilla_nan_at_zero_distance() {
        // Vanilla's potential sum is `charge / sqrt(dist)`
        // with no zero special case: a recorded zero charge
        // at the candidate's own position is 0/0 = NaN, and
        // a new zero charge against an infinite change
        // (a recorded charge at zero distance) is
        // inf * 0 = NaN; NaN is within no budget. Dropping
        // zero charges and shortcutting a zero new charge
        // to `0 <= budget` (the former code) let both
        // spawns through.
        let mut level = FakeLevel::zombie();
        level.cost = Some(SpawnCost {
            charge: 0.0,
            energy_budget: 0.5,
        });
        let counted = [Counted {
            entity: "minecraft:zombie",
            category: Category::Monster,
            block: [0, 64, 0],
            is_mob: true,
            persistent: false,
        }];
        let mut state = SpawnState::new(
            &level, 289,
            vec![SpawnPlayer {
                position: [8.0, 64.0, 8.0],
                spectator: false,
            }],
            &counted,
            |_, _| true,
        );
        assert!(!state.can_spawn(&level, "minecraft:zombie",
                                 [0, 64, 0]));
        // Away from it the zero term is 0/4 = 0: allowed.
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [4, 64, 0]));
        // Recorded positive charge, new zero charge at its
        // position: inf * 0 = NaN, refused; away, the
        // finite change times zero is 0, allowed.
        level.cost = Some(SpawnCost {
            charge: 1.0,
            energy_budget: 0.5,
        });
        let mut state = SpawnState::new(
            &level, 289,
            vec![SpawnPlayer {
                position: [8.0, 64.0, 8.0],
                spectator: false,
            }],
            &counted,
            |_, _| true,
        );
        level.cost = Some(SpawnCost {
            charge: 0.0,
            energy_budget: 0.5,
        });
        assert!(!state.can_spawn(&level, "minecraft:zombie",
                                 [0, 64, 0]));
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [4, 64, 0]));
        // A zero charge recorded by afterSpawn poisons its
        // own position the same way...
        let mut state = walk_state(&level);
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [0, 64, 0]));
        state.after_spawn(&level, "minecraft:zombie",
                          Category::Monster, [0, 64, 0]);
        assert!(!state.can_spawn(&level, "minecraft:zombie",
                                 [0, 64, 0]));
        // ...but no spawn cost at all records no charge:
        // afterSpawn of a costless type must not leave a
        // zero charge behind to NaN-block its position.
        level.cost = None;
        let mut state = walk_state(&level);
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [0, 64, 0]));
        state.after_spawn(&level, "minecraft:zombie",
                          Category::Monster, [0, 64, 0]);
        level.cost = Some(SpawnCost {
            charge: 1.0,
            energy_budget: 0.5,
        });
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [0, 64, 0]));
    }

    #[test]
    fn after_spawn_consumes_the_cached_check_once() {
        // Regression: the `can_spawn` charge cache was
        // borrowed, not consumed, so a second
        // `after_spawn` at the same position with no
        // preceding `can_spawn` replayed the first
        // spawn's charge even for a costless type,
        // recording a phantom charge in the potential.
        let mut level = FakeLevel::zombie();
        level.cost = Some(SpawnCost {
            charge: 1.0,
            energy_budget: 0.5,
        });
        let mut state = walk_state(&level);
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [0, 64, 0]));
        state.after_spawn(&level, "minecraft:zombie",
                          Category::Monster, [0, 64, 0]);
        assert_eq!(state.charges.len(), 1);
        // Costless second spawn at the same position,
        // no `can_spawn` before it: records nothing.
        level.cost = None;
        state.after_spawn(&level, "minecraft:cow",
                          Category::Creature, [0, 64, 0]);
        assert_eq!(state.charges.len(), 1);
        // Two blocks away the one real charge's energy
        // is 1/2 = 0.5, within budget; the phantom
        // second charge made it 2/2 = 1.0 and refused.
        level.cost = Some(SpawnCost {
            charge: 1.0,
            energy_budget: 0.5,
        });
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [2, 64, 0]));
        // A check cached for one position is likewise
        // dropped by an `after_spawn` elsewhere, not
        // replayed when a later spawn lands on it.
        let mut state = walk_state(&level);
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [0, 64, 0]));
        state.after_spawn(&level, "minecraft:zombie",
                          Category::Monster, [4, 64, 0]);
        assert_eq!(state.charges.len(), 1);
        level.cost = None;
        state.after_spawn(&level, "minecraft:cow",
                          Category::Creature, [0, 64, 0]);
        assert_eq!(state.charges.len(), 1);
    }

    #[test]
    fn spawn_for_chunk_one_near_lookup_keeps_live_local_caps() {
        use horizon_core::random::LegacyRandom;
        // Regression for answering the category loop from
        // the near-player memo (no hash lookup per category):
        // only the near indices are memoized, each category's
        // cap is still read live at its turn. A duplicate
        // category whose cap the first walk fills must
        // refuse the second
        // walk, and so must a later category filled by an
        // earlier walk spawning a mob of its type.
        let mut level = FakeLevel::zombie();
        level.kind.max_cluster_size = 1;
        let player = SpawnPlayer {
            position: [40.0, 64.0, 8.0],
            spectator: false,
        };
        let counted = |n: usize, category: Category| {
            (0..n).map(|_| Counted {
                entity: "minecraft:zombie",
                category,
                block: [8, 64, 8],
                is_mob: true,
                persistent: false,
            }).collect::<Vec<_>>()
        };
        let run = |level: &FakeLevel, state: &mut SpawnState,
                   seed: i64, categories: &[Category]| {
            let mut seq: Vec<String> = Vec::new();
            spawn_for_chunk(
                level, &mut LegacyRandom::new(seed), state,
                categories, (0, 0),
                &mut |_, _, _| {
                    Some(Spawned {
                        cluster_size: None,
                        school: false,
                    })
                },
                &mut |e| match e {
                    Event::Local(_, ok) => {
                        seq.push(format!("Local({ok})"));
                    }
                    Event::Spawn(..) => seq.push("Spawn".into()),
                    _ => {}
                },
            );
            seq
        };
        // 69 counted monsters: one spawn fills the near
        // player's local cap (70), so the duplicate second
        // Monster pass is refused before it walks.
        let mut found = false;
        for seed in 0..256 {
            let mut state = SpawnState::new(
                &level, 289, vec![player],
                &counted(69, Category::Monster), |_, _| true);
            let seq = run(&level, &mut state, seed,
                          &[Category::Monster,
                            Category::Monster]);
            if seq.iter().any(|e| e == "Spawn") {
                assert_eq!(seq,
                           ["Local(true)", "Spawn",
                            "Local(false)"]);
                assert_eq!(state.players_near.len(), 1);
                found = true;
                break;
            }
        }
        assert!(found);
        // Cross-category: the Monster walk spawns a mob
        // whose type is Creature, filling the creature
        // local cap (9 counted + 1 = 10) before its turn.
        level.kind.category = Category::Creature;
        let mut found = false;
        for seed in 0..256 {
            let mut state = SpawnState::new(
                &level, 289, vec![player],
                &counted(9, Category::Creature), |_, _| true);
            let seq = run(&level, &mut state, seed,
                          &[Category::Monster,
                            Category::Creature]);
            if seq.iter().any(|e| e == "Spawn") {
                assert_eq!(seq,
                           ["Local(true)", "Spawn",
                            "Local(false)"]);
                assert_eq!(
                    state.counts().1[Category::Creature.index()],
                    10);
                assert_eq!(
                    state.counts().1[Category::Monster.index()],
                    0);
                found = true;
                break;
            }
        }
        assert!(found);
        // More than eight players near the chunk ride the
        // same memo (the former stack buffer fell back to a
        // per-category lookup there) and answer the same:
        // open with no counted mobs, shut at the full cap.
        level.kind.category = Category::Monster;
        let nine = vec![player; 9];
        let mut state = SpawnState::new(
            &level, 289, nine.clone(),
            Vec::<Counted>::new(), |_, _| true);
        let seq = run(&level, &mut state, 42,
                      &[Category::Monster]);
        assert_eq!(seq.first().map(String::as_str),
                   Some("Local(true)"));
        assert_eq!(state.players_near[&chunk_key(0, 0)].len(),
                   9);
        let mut state = SpawnState::new(
            &level, 289, nine,
            &counted(70, Category::Monster), |_, _| true);
        let seq = run(&level, &mut state, 42,
                      &[Category::Monster]);
        assert_eq!(seq, ["Local(false)"]);
        // No categories: no walk, and the memo ensure must
        // not leave a cache entry behind.
        let mut state = walk_state(&level);
        let seq = run(&level, &mut state, 42, &[]);
        assert!(seq.is_empty());
        assert!(state.players_near.is_empty());
        assert_eq!(state.near_memo_chunk, None);
    }

    #[test]
    fn near_memo_switches_chunks_and_stays_correct() {
        use horizon_core::random::LegacyRandom;
        // Regression for the one-chunk near-player memo:
        // repeat asks for the same chunk skip the hash
        // lookup, but a memo switched by an `after_spawn` in
        // another chunk (a walk wandering over a border)
        // must never answer for the chunk it left. Player A
        // at chunk (0, 0) has a full monster cap (70 counted
        // there); player B at chunk (12, 0) is past the
        // tracker range of A's chunk and starts empty.
        let level = FakeLevel::zombie();
        let counted: Vec<Counted> = (0..70).map(|_| Counted {
            entity: "minecraft:zombie",
            category: Category::Monster,
            block: [8, 64, 8],
            is_mob: true,
            persistent: false,
        }).collect();
        let mut state = SpawnState::new(
            &level, 289,
            vec![
                SpawnPlayer {
                    position: [8.0, 64.0, 8.0],
                    spectator: false,
                },
                SpawnPlayer {
                    position: [200.0, 64.0, 8.0],
                    spectator: false,
                },
            ],
            &counted,
            |_, _| true,
        );
        // Counting 70 mobs in chunk (0, 0) left the memo
        // pointing there, holding only A.
        assert_eq!(state.near_memo_chunk, Some((0, 0)));
        assert_eq!(state.near_memo, [0]);
        assert!(!state.can_spawn_local(Category::Monster, 0, 0));
        assert!(state.can_spawn_local(Category::Creature, 0, 0));
        // A spawn near B switches the memo to B's chunk and
        // charges only B (1 of 70: still open).
        state.after_spawn(&level, "minecraft:zombie",
                          Category::Monster, [200, 64, 8]);
        assert_eq!(state.near_memo_chunk, Some((12, 0)));
        assert_eq!(state.near_memo, [1]);
        assert!(state.can_spawn_local(Category::Monster, 12, 0));
        // Asking A's chunk again re-ensures: A's full cap
        // refuses, where B's stale list would have allowed.
        assert!(!state.can_spawn_local(Category::Monster, 0, 0));
        assert_eq!(state.near_memo_chunk, Some((0, 0)));
        assert_eq!(state.near_memo, [0]);
        assert!(state.can_spawn_local(Category::Creature, 0, 0));
        // Interleaved asks keep answering per chunk, and
        // the cache still holds exactly the two chunks.
        for _ in 0..3 {
            assert!(state.can_spawn_local(Category::Monster,
                                          12, 0));
            assert!(!state.can_spawn_local(Category::Monster,
                                           0, 0));
        }
        assert_eq!(state.players_near.len(), 2);
        // Nine players near one chunk all ride the memo.
        let nine = vec![SpawnPlayer {
            position: [40.0, 64.0, 8.0],
            spectator: false,
        }; 9];
        let mut state = SpawnState::new(
            &level, 289, nine, Vec::<Counted>::new(),
            |_, _| true);
        assert!(state.can_spawn_local(Category::Monster, 0, 0));
        assert_eq!(state.near_memo.len(), 9);
        // No categories: the pass ensures nothing.
        let mut state = walk_state(&level);
        spawn_for_chunk(
            &level, &mut LegacyRandom::new(42), &mut state,
            &[], (0, 0),
            &mut |_, _, _| {
                Some(Spawned {
                    cluster_size: None,
                    school: false,
                })
            },
            &mut |_| {},
        );
        assert_eq!(state.near_memo_chunk, None);
        assert!(state.players_near.is_empty());
    }

    #[test]
    fn persistent_mob_charges_potential_but_fills_no_cap() {
        // Vanilla createState records a mob's spawn-cost
        // charge before its persistence check: a persistent
        // mob raises the spawn potential around it while
        // filling neither the global nor the local cap.
        // Skipping the charge with the count (the former
        // order) let a spawn at its own position through,
        // where the recorded charge's zero-distance energy
        // is infinite and vanilla refuses it.
        let mut level = FakeLevel::zombie();
        level.cost = Some(SpawnCost {
            charge: 1.0,
            energy_budget: 0.5,
        });
        let counted = [Counted {
            entity: "minecraft:zombie",
            category: Category::Monster,
            block: [0, 64, 0],
            is_mob: true,
            persistent: true,
        }];
        let mut state = SpawnState::new(
            &level, 289,
            vec![SpawnPlayer {
                position: [8.0, 64.0, 8.0],
                spectator: false,
            }],
            &counted,
            |_, _| true,
        );
        assert_eq!(state.counts().1, [0; 8]);
        assert!(state.can_spawn_global(Category::Monster));
        assert!(state.can_spawn_local(Category::Monster, 0, 0));
        assert_eq!(state.charges.len(), 1);
        // Its own position is blocked outright; four blocks
        // away the energy is 1/4 = 0.25, within budget.
        assert!(!state.can_spawn(&level, "minecraft:zombie",
                                 [0, 64, 0]));
        assert!(state.can_spawn(&level, "minecraft:zombie",
                                [4, 64, 0]));
    }
}
