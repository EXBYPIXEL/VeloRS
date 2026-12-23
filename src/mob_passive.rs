//! Passive / neutral mob species behaviours for Bedrock Horizon
//! (lane 3): farm animals, pets/tameables, aquatic/ambient mobs and
//! the neutral animals (bee, wolf, panda, polar bear, goat, llama,
//! dolphin, golems), plus the Horizon-gameplay item behaviours of
//! allay / fox / dolphin / panda and the cat spawner.
//!
//! Provenance / attribution (LGPL-3.0-or-later, see NOTICE.md): the
//! structure, goal priorities, speed modifiers and numeric tables
//! are copied/adapted from Horizon (horizon-rust, read as text) —
//! `crates/horizon-gameplay/src/{allays,foxes,pandas,panda_level,
//! cat_spawner,leads}.rs` and `crates/horizon-client/src/mobs/
//! {farm,animal_panic,breeding,neutral_anger,aquatic,tame,bee,goat,
//! rabbit,turtle,frog,axolotl,bat,dolphin,armadillo,camel,parrot,
//! polar_bear,llama,caravan,sniffer,strider,equine,allay,fox,panda,
//! golem,sheep_dye}.rs` (their `register` goal lists and constants).
//! Horizon is Java-shaped (single-player client world view,
//! `Mob`/`MobWorld` types, Java 26.x data); this module is
//! harmonized to Bedrock 1.21.50 / protocol 766 server use: it is
//! deliberately transport- and entity-free (plain `Vec3`/`BlockPos`,
//! candidate snapshots instead of a world handle, events returned
//! to the caller), species names match `entities.rs` `MOB_DEFS`
//! short names, and post-1.21.50 Horizon species (nautilus, copper
//! golem, happy ghast, sulfur cube …) are excluded. It is an
//! adaptation, not a verbatim transplant; health/damage/size stay
//! in `entities.rs` `MOB_DEFS`, this file owns behaviour only.
//!
//! Out of scope (other lanes): hostile/boss + enderman/piglin/
//! zombified-piglin/spider neutral-hostiles (lane 4), villager /
//! wandering trader / POI / trade / raid (lane 5), goal selector /
//! brain / navigation core (lane 2, `mob_ai.rs`).
//!
//! Lane B Horizon wiring: species behaviour stays adapted (its
//! Horizon originals are in client/gameplay crates that are vendored
//! but not wired, see horizon_adapter.rs); species identity now
//! also exposes the wired `horizon-core` identifier type, so loot /
//! POI / cooldown code keyed by Horizon ids can consume it directly.
//! Every passive species here is spelled identically in Bedrock and
//! Java at 1.21.50, so no rename table is needed (the divergent
//! hostile names live in horizon_adapter::MOB_RENAMES).
//!
//! STATUS — bundle ADOPTED; tick + damage + spawn facade LIVE
//! in `entities` (re-audited 2026-12-16, supervisor
//! `docs/SUPERVISOR_ENTITIES_WAVE3.md` §3/§8; CANDIDATE only —
//! that pass was grep/read, not compile-/QA-/phone-proven):
//! `entities` holds ONE field, `pub passive:
//! PassiveFacadeState` (animal + species + boxed allay,
//! `Deref`/`DerefMut` to [`AnimalState`], `Clone`); the old
//! three separate `Mob` fields (`passive: AnimalState`,
//! `passive_species: PassiveSpeciesState`, boxed
//! `allay: Box<AllayState>`) are deleted, with zero code
//! refs to them outside this file. Live callers in
//! `entities`: `e.passive.tick(..)` every tick for
//! passive/neutral species (outputs consumed there),
//! `e.passive.damage(..)` from `damage_mob`, and natural
//! spawns only — [`passive_spawn_traits`] +
//! `e.passive.apply_spawn_traits(..)`, wool/variant/egg/
//! scute mirrors written alongside (biome climate unknown
//! at that layer, temperate default). Spawn-state seeding
//! is owned here now: `apply_spawn_traits` folds the scute
//! timer, air and sniffer dig cooldown (previously dropped,
//! so a facade-spawned armadillo shed scute / sniffer dug /
//! dolphin needed air on tick one; `entities::Mob::new`
//! seeding masked it on the natural-spawn path), and
//! `child`/`new_baby` seed the same timers/air. Adoption
//! owed in `entities` (not this lane): delete its now-
//! redundant post-`apply_spawn_traits` scute re-set (same
//! value) and, once it trusts the fold, the duplicate
//! air/sniffer/armadillo seeding in `Mob::new`; turtle
//! home still needs a spawn position this file's `spawn`
//! does not take, so it stays caller-seeded. Rabbit
//! avoid is live in the species tick (`AvoidPlayer`
//! reads the player neighbours already fed;
//! `AvoidMonster` is adoption-owed: `entities` must
//! feed `PassiveSpeciesInput::nearest_monster_pos`
//! from its entity scan — default `None` claims no
//! monster flee — and delete any inline rabbit-avoid
//! duplicate in that same diff). Audited and left
//! unwired, honestly: cat morning gift / creeper /
//! phantom radii are sleep- and hostile-path cores
//! (gift fires once on owner wake, the radii are
//! hostiles fleeing the cat — neither is a cat-tick
//! movement), and the ocelot / tadpole / wolf-vs-llama
//! avoid goals carry no range in [`goal_plan`], so
//! wiring them would invent a value.
//! Honest limits still in force: legacy mirror fields on
//! `Mob` (`baby`/`growth`/`in_love`/`love_until`/
//! `breed_cooldown`/`panic_until`/`egg_timer`/`sheared`/
//! `temper`/`sitting`/`has_nectar`) remain, synced in/out
//! at the facade boundary for persistence/metadata/other
//! lanes — single owner holds for the facade state, the
//! mirrors are NOT gone, and new logic on mirrors for
//! facade species would reintroduce dual ownership.
//! Dropped items are not fed to the facade tick
//! (`items: &[]`; fox/allay ground loot stays post-phase);
//! goat ram + bee flower/hive search stay in
//! `mob_specials`; spectator/creative handled via
//! neighbour flags. Interact/breed/leash still have zero
//! production callers, honestly dead library until adopted
//! with their inline duplicates deleted in the same diff
//! (Gate D); the cat path is the exception — live via
//! `server.rs` `Game::tick_cat_spawner` driving the
//! horizon-gameplay core directly (the facade
//! `CatSpawner::tick(..)` + `CatSpawn::facade_state()`
//! here remain the adapter/test surface over that core).
//! BH wave5 caller contract (this file is the single owner
//! of the four decisions; `entities`/server own only the
//! world effects named here, no second decision copy):
//! interact — call it from `interact_mob` for facade
//! species (sync mirrors in/out, consume EVERY event,
//! delete the duplicated feed/shear/milk/tame/sit/collar/
//! lead attach+detach/mount-temper arms there; saddle/
//! chest/ride/name-tag/armour/carpet/brush stay local and
//! run only on `InteractResult::Pass`). Item rule, exact:
//! the caller consumes the held item iff a
//! `ConsumeHeldItem` event is present (creative already
//! suppressed inside), damages it iff `DamageHeldItem`
//! is present (shears), and replaces it on `Milk`/`Stew`/
//! `Bucketed`; `Consumed` alone never implies consume.
//! WARNING: the exhaustive `PassiveEvent` match in the
//! `entities` TICK consumer already has `LeashAttached` /
//! `LeashDetached` / `DamageHeldItem` arms — as `{}` no-ops
//! (tick never emits them). Compile will NOT fail if
//! interact events are routed there; they would silently
//! vanish. The adoption diff must give them real effects
//! in the INTERACT consumer, not reuse the tick match.
//! cat — LIVE in production (2026-12-17, unrun): the server
//! owns ONE `horizon_gameplay::cat_spawner::CatSpawner`
//! (`Game::tick_cat_spawner` in `server.rs`), ticks it every
//! server tick, measures facts AT the candidate (cached
//! chunks, POI claimed beds/village centres, live cats,
//! ground/headroom) and spawns via `Game::spawn_mob`, all
//! decisions from the horizon-gameplay pure core. The
//! two-phase `propose`/`resolve_cat_candidate` here is the
//! same core behind an adapter surface (tests), not a second
//! decision. Hut/full-moon facts are measured live, never
//! fabricated: hut containment via the deterministic
//! `structure_origin("witch_hut", ..)` origins +
//! `cat_spawner::hut_contains`, full moon via
//! `dimensions::moon_phase` + `cat_spawner::is_full_moon_phase`
//! (black roll drawn only under a full moon, variant from
//! `cat_spawner::spawn_variant`).
//! breed — ONE driver only. Live driver: tick
//! `BreedChild`, lower runtime id spawns, child seeded
//! from `PassiveFacadeState::child(..)`, partner cooldown
//! reset post-phase. Alternative driver:
//! `confirm_breed_outcome(..)` on the lower runtime id
//! BEFORE that step's facade tick (partner bundle mutably
//! borrowed), spawning `outcome.child` once and ignoring
//! any tick `BreedChild` for the pair — after a tick
//! breed the parents are cooled down and confirm returns
//! `None`, so the two drivers cannot both spawn.
//! leash — attach/detach decisions live in interact
//! (`leash_holder` input = `leashed_by` as u64; a pending
//! UUID holder is `snap.leashed=true, leash_holder=None`
//! and neither attaches nor detaches). Caller effects:
//! `LeashAttached` = set holder + `velors:leashed` tag +
//! persistent; `LeashDetached` = clear holder + tag and
//! drop one lead. Caller also feeds `snap.angry`
//! (`Mob.angry` / `passive.animal.anger > 0`): an angry
//! wolf refuses the lead inside interact, no event. Persistence stays `leashed_by` +
//! `leashed_by_uuid` + tag until load/save routes through
//! `horizon_gameplay::leads::saved_leash` (the single saved-holder
//! resolver; the lossy duplicate that lived here is
//! deleted). No behaviour here is
//! vanilla-proven or phone-tested; EXBY's phone test is
//! ground truth.
//! Delegation to vendored `horizon-gameplay` where its API
//! is pure: the whole cat-spawn decision (countdown,
//! candidate, chunks, sections, beds, cat counts, Bedrock
//! quota, hut rule, branch, kitten/black rolls) delegates to
//! `horizon_gameplay::cat_spawner` in every build; the local
//! duplicates and the cfg fallback are deleted. The other gameplay entry
//! points (`tick_allays`/`tick_pandas`/
//! `interact_panda`/`panda_sneezed`) take a `MobLevel`
//! this module deliberately does not own, so those stay
//! adapted cores. `tick_foxes`/`tick_dolphins` are the
//! exception: they run direct in `entities`' loot pass
//! over the bridge level in every build (the bridge is
//! not cfg-gated), and this file's facade fox/dolphin
//! pickup arms, the fox item assignment and the local
//! pickup cores were deleted, so
//! `BH_NO_HORIZON_GAMEPLAY=1` no longer changes
//! fox/dolphin pickup (single owner, like piglins).
//! `fox_food` delegates
//! for eating held food ([`fox_candidate_food`])
//! ([`fox_eatable_food`]): the shared Route B catalog is
//! lent by `horizon_adapter::horizon_item_catalog()` (the
//! same lend `entities` assignment uses), unioned (swap
//! candidate, eat-held) or intersected (swap-blocking held
//! fact) with the Bedrock food list, so eligibility never
//! narrows in either path.
//!
//! Bundle form notes (BH wave2 + Gate D, as adopted):
//! [`PassiveFacadeState`] is the ONE-field form of the
//! three states above — single owner, no second holder.
//! `allay` stays `Box<AllayState>` (same `Mob` size/`Clone`
//! as before), `Deref`/`DerefMut` to [`AnimalState`] keeps
//! `e.passive.<animal field/method>` sites working,
//! species/allay are `e.passive.species` /
//! `e.passive.allay`, and the live calls are
//! `e.passive.tick(..)` / `e.passive.damage(..)` — the
//! same underlying functions, so the swap alone changed
//! no behaviour. [`Snapshot::new`]/[`Neighbour::player`]/
//! [`Neighbour::mob`]/[`ItemSnapshot::new`]/
//! [`PassiveTickInput::new`] remove the struct-literal
//! friction. Gate D for any remaining adoption: delete
//! the inline duplicate for an adopted path in the same
//! diff, consume every [`PassiveSpeciesOutput`] field,
//! never run the facade and per-species arms as two
//! drivers, and name a phone check per species.
//! Dead/duplicate items deleted: `passive_saved_leash`
//! and `saved_leash_holder`/`LeashHolder` (zero callers;
//! the latter dropped the pending UUID, duplicating
//! `horizon_gameplay::leads::saved_leash`/`mob_ai::LeashHolder` badly), and
//! the `PANDA_GENE_*` constants (duplicate of the
//! [`panda_gene_id`]/[`PandaGene::from_id`] mapping, which
//! is now the single source). Every remaining top-level
//! constant has a real in-file use (audited); none was
//! zero-use. Earlier dead constants with no modelled
//! state machine stay deleted, values in adjacent
//! comments; the rest are wired (iron-golem repair
//! `Heal`, cat default collar, camel dash cooldown,
//! tadpole baby age, panda child gene).

// ---------------------------------------------------------------------------
// Value types: Horizon's own (horizon-core geometry/position), single
// owner. The local Vec3/BlockPos/Aabb structs that duplicated them
// are deleted; only the passive-specific helper names live on as
// extension traits delegating to the Horizon methods.
// ---------------------------------------------------------------------------

pub use horizon_core::geometry::{Aabb, Vec3};
pub use horizon_core::position::BlockPos;

pub trait Vec3MobExt {
    fn add(self, o: Vec3) -> Vec3;
    fn sub(self, o: Vec3) -> Vec3;
    fn length_sqr(self) -> f64;
    fn dist_sqr(self, o: Vec3) -> f64;
    /// Guarded squared distance (true f64 diffs; Vec3 twin of
    /// the BlockPos trait method, for pos fields now Vec3).
    fn dist_sqr_guarded(self, o: Vec3) -> f64;
    fn dist(self, o: Vec3) -> f64;
    fn block_pos(self) -> BlockPos;
}
impl Vec3MobExt for Vec3 {
    fn add(self, o: Vec3) -> Vec3 { self.add_vector(o) }
    fn sub(self, o: Vec3) -> Vec3 { self.subtract(o) }
    fn length_sqr(self) -> f64 { self.length_squared() }
    fn dist_sqr(self, o: Vec3) -> f64 { self.distance_squared(o) }
    fn dist_sqr_guarded(self, o: Vec3) -> f64 { self.distance_squared(o) }
    fn dist(self, o: Vec3) -> f64 { self.distance(o) }
    fn block_pos(self) -> BlockPos {
        BlockPos::new(
            horizon_core::jmath::floor_i32(self.x),
            horizon_core::jmath::floor_i32(self.y),
            horizon_core::jmath::floor_i32(self.z),
        )
    }
}

pub trait BlockPosMobExt {
    /// Saturating offset: extreme saved coords must not panic
    /// (debug) or wrap to the opposite world edge (release);
    /// Horizon's inherent `offset` wraps, Java style.
    fn offset_saturating(self, dx: i32, dy: i32, dz: i32) -> BlockPos;
    fn manhattan(self, o: BlockPos) -> i32;
    /// Guarded squared distance via true `f64` centre differences:
    /// extreme saved coords stay far apart instead of wrapping to
    /// adjacent. Not named `dist_sqr`: the inherent vanilla
    /// `BlockPos::dist_sqr` (Java wrapping `int` differences) shadows
    /// a same-named trait method at every call site.
    fn dist_sqr_guarded(self, o: BlockPos) -> f64;
}
impl BlockPosMobExt for BlockPos {
    fn offset_saturating(self, dx: i32, dy: i32, dz: i32) -> BlockPos {
        BlockPos::new(
            self.x.saturating_add(dx),
            self.y.saturating_add(dy),
            self.z.saturating_add(dz),
        )
    }
    fn manhattan(self, o: BlockPos) -> i32 {
        // i64 diffs: (i32::MIN - i32::MAX).abs() panics/wraps in
        // i32; the true distance saturates at i32::MAX instead.
        let d = (i64::from(self.x) - i64::from(o.x)).abs()
            + (i64::from(self.y) - i64::from(o.y)).abs()
            + (i64::from(self.z) - i64::from(o.z)).abs();
        d.min(i64::from(i32::MAX)) as i32
    }
    fn dist_sqr_guarded(self, o: BlockPos) -> f64 { self.center().dist_sqr(o.center()) }
}

pub trait AabbMobExt {
    /// Feet-centred box of the given width/height (Horizon
    /// `bounds()` shape).
    fn around(pos: Vec3, width: f64, height: f64) -> Aabb;
    fn inflate_xyz(self, dx: f64, dy: f64, dz: f64) -> Aabb;
}
impl AabbMobExt for Aabb {
    fn around(pos: Vec3, width: f64, height: f64) -> Aabb {
        let r = width / 2.0;
        Aabb::new(
            Vec3::new(pos.x - r, pos.y, pos.z - r),
            Vec3::new(pos.x + r, pos.y + height, pos.z + r),
        )
    }
    fn inflate_xyz(self, dx: f64, dy: f64, dz: f64) -> Aabb {
        self.inflate(Vec3::new(dx, dy, dz))
    }
}

/// Deterministic xorshift64* — vanilla draws from the mob/level
/// random; a seeded value type keeps tests reproducible and avoids
/// a rand dependency. Seed per mob (runtime id ^ world seed).
#[derive(Clone, Copy, Debug)]
pub struct Rng(pub u64);
impl Rng {
    pub fn new(seed: u64) -> Self { Self(seed | 1) }
    pub fn next_u64(&mut self) -> u64 {
        // Zero is xorshift's fixed point: the pub field lets a
        // caller build `Rng(0)` (e.g. from a saved seed) past
        // `new`'s `seed | 1`, and every draw would stay 0 —
        // `next_int` always 0, `chance(p > 0)` always true.
        // Reseed to 1, exactly `Rng::new(0)`; nonzero states
        // (every sequence `new` can produce) are untouched.
        let mut x = if self.0 == 0 { 1 } else { self.0 };
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// `RandomSource.nextInt(bound)`, bound > 0.
    pub fn next_int(&mut self, bound: i32) -> i32 {
        if bound <= 0 { return 0; }
        (self.next_u64() % bound as u64) as i32
    }
    /// `Mth.nextInt(random, min, max)` inclusive both ends.
    pub fn next_int_range(&mut self, min: i32, max: i32) -> i32 {
        if max <= min { return min; }
        // Span in i64/u64: max - min + 1 overflows i32 for wide
        // ranges (up to the full i32 range, span 2^32). One draw,
        // same modulo as next_int for ordinary ranges.
        let span = (i64::from(max) - i64::from(min) + 1) as u64;
        (i64::from(min) + (self.next_u64() % span) as i64) as i32
    }
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn next_f32(&mut self) -> f32 { self.next_f64() as f32 }
    pub fn chance(&mut self, p: f64) -> bool { self.next_f64() < p }
    pub fn boolean(&mut self) -> bool { self.next_u64() & 1 == 1 }
}

// `Goal.reducedTickDelay` lives in ONE place:
// `mob_ai::reduced_tick_delay` (clamped at 0). The duplicate
// that lived here had zero callers and disagreed on negative
// inputs — deleted, do not re-add.

// ---------------------------------------------------------------------------
// Species roster (passive / neutral / water-ambient of MOB_DEFS)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Temperament {
    /// Never attacks (farm animals, pets at rest, ambient).
    Passive,
    /// Attacks only when provoked / defending (bee, wolf, panda…).
    Neutral,
    /// Water creature (squid, dolphin is neutral-swim, fish).
    Water,
    WaterAmbient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Species {
    Pig, Cow, Mooshroom, Sheep, Chicken, Rabbit,
    Horse, Donkey, Mule, SkeletonHorse, ZombieHorse,
    Llama, TraderLlama, Camel, Strider,
    Cat, Ocelot, Wolf, Fox, Parrot, Allay, Bat,
    Bee, Panda, PolarBear, Goat, IronGolem, SnowGolem,
    Frog, Tadpole, Axolotl, Turtle, Sniffer, Armadillo,
    Squid, GlowSquid, Cod, Salmon, TropicalFish, Pufferfish, Dolphin,
}
impl Species {
    pub const ALL: &'static [Species] = &[
        Species::Pig, Species::Cow, Species::Mooshroom, Species::Sheep,
        Species::Chicken, Species::Rabbit, Species::Horse, Species::Donkey,
        Species::Mule, Species::SkeletonHorse, Species::ZombieHorse,
        Species::Llama, Species::TraderLlama, Species::Camel, Species::Strider,
        Species::Cat, Species::Ocelot, Species::Wolf, Species::Fox,
        Species::Parrot, Species::Allay, Species::Bat, Species::Bee,
        Species::Panda, Species::PolarBear, Species::Goat, Species::IronGolem,
        Species::SnowGolem, Species::Frog, Species::Tadpole, Species::Axolotl,
        Species::Turtle, Species::Sniffer, Species::Armadillo, Species::Squid,
        Species::GlowSquid, Species::Cod, Species::Salmon,
        Species::TropicalFish, Species::Pufferfish, Species::Dolphin,
    ];
    /// Short name, identical to `entities.rs` `MOB_DEFS` names.
    pub fn name(self) -> &'static str {
        match self {
            Species::Pig => "pig", Species::Cow => "cow",
            Species::Mooshroom => "mooshroom", Species::Sheep => "sheep",
            Species::Chicken => "chicken", Species::Rabbit => "rabbit",
            Species::Horse => "horse", Species::Donkey => "donkey",
            Species::Mule => "mule", Species::SkeletonHorse => "skeleton_horse",
            Species::ZombieHorse => "zombie_horse", Species::Llama => "llama",
            Species::TraderLlama => "trader_llama", Species::Camel => "camel",
            Species::Strider => "strider", Species::Cat => "cat",
            Species::Ocelot => "ocelot", Species::Wolf => "wolf",
            Species::Fox => "fox", Species::Parrot => "parrot",
            Species::Allay => "allay", Species::Bat => "bat",
            Species::Bee => "bee", Species::Panda => "panda",
            Species::PolarBear => "polar_bear", Species::Goat => "goat",
            Species::IronGolem => "iron_golem", Species::SnowGolem => "snow_golem",
            Species::Frog => "frog", Species::Tadpole => "tadpole",
            Species::Axolotl => "axolotl", Species::Turtle => "turtle",
            Species::Sniffer => "sniffer", Species::Armadillo => "armadillo",
            Species::Squid => "squid", Species::GlowSquid => "glow_squid",
            Species::Cod => "cod", Species::Salmon => "salmon",
            Species::TropicalFish => "tropical_fish",
            Species::Pufferfish => "pufferfish", Species::Dolphin => "dolphin",
        }
    }
    pub fn from_name(name: &str) -> Option<Species> {
        let short = name.rsplit(':').next().unwrap_or(name);
        Species::ALL.iter().copied().find(|s| s.name() == short)
    }
    /// Horizon (Java) entity identifier for this species, direct
    /// `horizon_core::identifier::Identifier` construction.
    pub fn horizon_id(self) -> horizon_core::identifier::Identifier {
        horizon_core::identifier::Identifier::from_parts("minecraft", self.name())
            .expect("species names are valid identifiers")
    }
    pub fn def(self) -> &'static SpeciesDef {
        // O(1) index, not a linear scan: `def()` runs several
        // times per mob per tick (panic speed, breed, tempt /
        // food, follow-parent, baby age) and the scan averaged
        // half the 41-entry table per call. `SPECIES_DEFS` is
        // declared in enum order, so the discriminant is the
        // index; the regression test below pins that alignment
        // for every species, and the debug assert catches a
        // table reorder in dev builds.
        let def = &SPECIES_DEFS[self as usize];
        debug_assert_eq!(def.species, self);
        def
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SpeciesDef {
    pub species: Species,
    pub temperament: Temperament,
    /// Breeding / love food (`Animal.isFood`), Bedrock item ids.
    pub food: &'static [&'static str],
    /// Tempt items when they differ from food (pig: carrot-on-stick
    /// is a separate goal; bee: any flower — see `is_tempt_item`).
    pub tempt: &'static [&'static str],
    /// `PanicGoal` / `AnimalPanic` speed modifier; 0 = no panic goal.
    pub panic_speed: f64,
    /// Brain-panic species (Horizon animal_panic.rs): frog, goat,
    /// allay, camel, armadillo — panic lasts 100..=120 ticks and
    /// re-picks a flee spot instead of ending on arrival.
    pub brain_panic: bool,
    pub baby_age: i32,
    pub breed_cooldown: i32,
    pub can_breed: bool,
    pub tameable: bool,
    pub rideable: bool,
    pub flies: bool,
    pub swims: bool,
    /// Follow-parent speed modifier; 0 = no follow-parent goal.
    pub follow_parent_speed: f64,
    /// Look-at-player range; 0 = none.
    pub look_range: f64,
}

const fn def(
    species: Species, temperament: Temperament,
    food: &'static [&'static str], tempt: &'static [&'static str],
    panic_speed: f64, brain_panic: bool, can_breed: bool,
    tameable: bool, rideable: bool, flies: bool, swims: bool,
    follow_parent_speed: f64, look_range: f64,
) -> SpeciesDef {
    SpeciesDef {
        species, temperament, food, tempt, panic_speed, brain_panic,
        baby_age: -24_000, breed_cooldown: 6_000, can_breed, tameable,
        rideable, flies, swims, follow_parent_speed, look_range,
    }
}
use Species as S;
use Temperament as T;

/// Behaviour table. Panic/follow/look numbers are the Horizon
/// `register` values (farm.rs, tame.rs, aquatic.rs, bee.rs …);
/// food lists match `entities.rs` MOB_DEFS, widened to the full
/// vanilla tag where MOB_DEFS only lists a subset (bee flowers,
/// panda bamboo, frog slime balls are handled in code below).
pub const SPECIES_DEFS: &[SpeciesDef] = &[
    // farm.rs
    def(S::Pig, T::Passive, &["minecraft:carrot", "minecraft:potato", "minecraft:beetroot"],
        &["minecraft:carrot", "minecraft:potato", "minecraft:beetroot"], 1.25, false, true, false, true, false, false, 1.1, 6.0),
    def(S::Cow, T::Passive, &["minecraft:wheat"], &["minecraft:wheat"], 2.0, false, true, false, false, false, false, 1.25, 6.0),
    def(S::Mooshroom, T::Passive, &["minecraft:wheat"], &["minecraft:wheat"], 2.0, false, true, false, false, false, false, 1.25, 6.0),
    def(S::Sheep, T::Passive, &["minecraft:wheat"], &["minecraft:wheat"], 1.25, false, true, false, false, false, false, 1.1, 6.0),
    def(S::Chicken, T::Passive,
        &["minecraft:wheat_seeds", "minecraft:pumpkin_seeds", "minecraft:melon_seeds", "minecraft:beetroot_seeds", "minecraft:torchflower_seeds", "minecraft:pitcher_pod"],
        &["minecraft:wheat_seeds", "minecraft:pumpkin_seeds", "minecraft:melon_seeds", "minecraft:beetroot_seeds", "minecraft:torchflower_seeds", "minecraft:pitcher_pod"],
        1.4, false, true, false, false, false, false, 1.1, 6.0),
    // rabbit.rs: panic 2.2, breed 0.8, tempt 1.0, look 10
    def(S::Rabbit, T::Passive,
        &["minecraft:carrot", "minecraft:golden_carrot", "minecraft:dandelion"],
        &["minecraft:carrot", "minecraft:golden_carrot", "minecraft:dandelion"],
        2.2, false, true, false, false, false, false, 0.0, 10.0),
    // equine.rs: no panic (RunAroundLikeCrazy), tempt 1.25, stroll 0.7
    def(S::Horse, T::Passive,
        &["minecraft:golden_carrot", "minecraft:golden_apple", "minecraft:enchanted_golden_apple"],
        &["minecraft:golden_carrot", "minecraft:golden_apple", "minecraft:apple", "minecraft:hay_block", "minecraft:wheat", "minecraft:sugar"],
        0.0, false, true, true, true, false, false, 1.0, 6.0),
    def(S::Donkey, T::Passive,
        &["minecraft:golden_carrot", "minecraft:golden_apple", "minecraft:enchanted_golden_apple"],
        &["minecraft:golden_carrot", "minecraft:golden_apple", "minecraft:apple", "minecraft:hay_block", "minecraft:wheat", "minecraft:sugar"],
        0.0, false, true, true, true, false, false, 1.0, 6.0),
    def(S::Mule, T::Passive, &[],
        &["minecraft:golden_carrot", "minecraft:golden_apple", "minecraft:apple", "minecraft:hay_block", "minecraft:wheat", "minecraft:sugar"],
        0.0, false, false, true, true, false, false, 0.0, 6.0),
    def(S::SkeletonHorse, T::Passive, &[], &[], 0.0, false, false, true, true, false, false, 0.0, 6.0),
    def(S::ZombieHorse, T::Passive, &[], &[], 0.0, false, false, false, true, false, false, 0.0, 6.0),
    // llama.rs / caravan.rs
    def(S::Llama, T::Neutral, &["minecraft:hay_block"], &["minecraft:hay_block", "minecraft:wheat"],
        1.2, false, true, true, false, false, false, 1.0, 6.0),
    def(S::TraderLlama, T::Neutral, &["minecraft:hay_block"], &["minecraft:hay_block", "minecraft:wheat"],
        1.2, false, true, true, false, false, false, 1.0, 6.0),
    // camel.rs: brain panic 4.0, tempt 2.5, follow 2.5
    def(S::Camel, T::Passive, &["minecraft:cactus"], &["minecraft:cactus"],
        4.0, true, true, false, true, false, false, 2.5, 6.0),
    // strider.rs: panic 1.65, tempt 1.4, look 8
    def(S::Strider, T::Passive, &["minecraft:warped_fungus"], &["minecraft:warped_fungus"],
        1.65, false, true, false, true, false, false, 1.0, 8.0),
    // tame.rs: cat panic 1.5 / breed 0.8 / look 10; wolf beg+look 8
    def(S::Cat, T::Passive, &["minecraft:cod", "minecraft:salmon"],
        &["minecraft:cod", "minecraft:salmon"], 1.5, false, true, true, false, false, false, 0.0, 10.0),
    def(S::Ocelot, T::Passive, &["minecraft:cod", "minecraft:salmon"],
        &["minecraft:cod", "minecraft:salmon"], 0.0, false, true, false, false, false, false, 0.0, 10.0),
    def(S::Wolf, T::Neutral,
        &["minecraft:beef", "minecraft:cooked_beef", "minecraft:porkchop", "minecraft:cooked_porkchop",
          "minecraft:chicken", "minecraft:cooked_chicken", "minecraft:mutton", "minecraft:cooked_mutton",
          "minecraft:rabbit", "minecraft:cooked_rabbit", "minecraft:rotten_flesh"],
        &["minecraft:bone"], 1.5, false, true, true, false, false, false, 0.0, 8.0),
    // fox.rs (food = berries; held-item logic in part 5)
    def(S::Fox, T::Passive, &["minecraft:sweet_berries", "minecraft:glow_berries"],
        &["minecraft:sweet_berries", "minecraft:glow_berries"], 2.2, false, true, false, false, false, false, 1.25, 0.0),
    // parrot.rs: panic 1.25, look 8, no breeding. The
    // `food` list is the Bedrock `minecraft:tameable`
    // tame_items (all six seeds/pods); seeds neither
    // breed nor heal a parrot, and a wild parrot is not
    // tempted/followed by held seeds (no Tempt goal in
    // `goal_plan`), so `tempt` is empty.
    def(S::Parrot, T::Passive,
        &["minecraft:wheat_seeds", "minecraft:melon_seeds", "minecraft:pumpkin_seeds", "minecraft:beetroot_seeds", "minecraft:torchflower_seeds", "minecraft:pitcher_pod"],
        &[],
        1.25, false, false, true, false, true, false, 0.0, 8.0),
    // allay.rs: brain panic 2.5
    def(S::Allay, T::Passive, &[], &[], 2.5, true, false, false, false, true, false, 0.0, 6.0),
    def(S::Bat, T::Passive, &[], &[], 0.0, false, false, false, false, true, false, 0.0, 0.0),
    // bee.rs: attack 1.4, breed 1.0, tempt(flowers) 1.25, follow 1.25
    def(S::Bee, T::Neutral, &[], &[], 0.0, false, true, false, false, true, false, 1.25, 0.0),
    // panda.rs: panic 2.0, tempt 1.0, follow 1.25 (lowest priority)
    def(S::Panda, T::Neutral, &["minecraft:bamboo"], &["minecraft:bamboo"],
        2.0, false, true, false, false, false, false, 1.25, 0.0),
    // polar_bear.rs: melee 1.25, panic 2.0 (cub), follow 1.25
    def(S::PolarBear, T::Neutral, &[], &[], 2.0, false, true, false, false, false, false, 1.25, 6.0),
    // goat.rs: brain panic (animal_brain), ram + long jump
    def(S::Goat, T::Neutral, &["minecraft:wheat"], &["minecraft:wheat"],
        2.0, true, true, false, false, false, false, 0.0, 0.0),
    // golem.rs
    def(S::IronGolem, T::Neutral, &[], &["minecraft:iron_ingot"], 0.0, false, false, false, false, false, false, 0.0, 6.0),
    def(S::SnowGolem, T::Passive, &[], &[], 0.0, false, false, false, false, false, false, 0.0, 6.0),
    // frog.rs: brain panic 2.0, tempt 1.25 unless pregnant
    def(S::Frog, T::Passive, &["minecraft:slime_ball"], &["minecraft:slime_ball"],
        2.0, true, true, false, false, false, true, 0.0, 6.0),
    def(S::Tadpole, T::WaterAmbient, &["minecraft:slime_ball"], &["minecraft:slime_ball"],
        0.0, false, false, false, false, false, true, 0.0, 0.0),
    // axolotl.rs: hunts aquatic prey, play-dead on hurt
    def(S::Axolotl, T::Passive, &["minecraft:tropical_fish_bucket"],
        &["minecraft:tropical_fish_bucket"], 2.0, true, true, false, false, false, true, 0.0, 0.0),
    // turtle.rs: panic 1.2 looking for water (range 7), tempt 1.1
    def(S::Turtle, T::Passive, &["minecraft:seagrass"], &["minecraft:seagrass"],
        1.2, false, true, false, false, false, true, 0.0, 8.0),
    // sniffer.rs: baby age -48000 patched in baby_age()
    def(S::Sniffer, T::Passive, &["minecraft:torchflower_seeds"],
        &["minecraft:torchflower_seeds"], 2.0, true, true, false, false, false, false, 0.0, 0.0),
    // armadillo.rs: environmental brain panic, tempt spider eye
    def(S::Armadillo, T::Passive, &["minecraft:spider_eye"], &["minecraft:spider_eye"],
        2.0, true, true, false, false, false, false, 0.0, 6.0),
    // aquatic.rs: fish panic 1.25 + avoid player 8 (1.6/1.4)
    def(S::Squid, T::Water, &[], &[], 0.0, false, false, false, false, false, true, 0.0, 0.0),
    def(S::GlowSquid, T::Water, &[], &[], 0.0, false, false, false, false, false, true, 0.0, 0.0),
    def(S::Cod, T::WaterAmbient, &[], &[], 1.25, false, false, false, false, false, true, 0.0, 0.0),
    def(S::Salmon, T::WaterAmbient, &[], &[], 1.25, false, false, false, false, false, true, 0.0, 0.0),
    def(S::TropicalFish, T::WaterAmbient, &[], &[], 1.25, false, false, false, false, false, true, 0.0, 0.0),
    def(S::Pufferfish, T::WaterAmbient, &[], &[], 1.25, false, false, false, false, false, true, 0.0, 0.0),
    // aquatic.rs dolphin: swim-with-player 4.0, melee 1.2, look 6
    def(S::Dolphin, T::Neutral, &["minecraft:cod", "minecraft:salmon"],
        &["minecraft:cod", "minecraft:salmon"], 0.0, false, false, false, false, false, true, 0.0, 6.0),
];

impl Species {
    /// Sniffer babies take twice as long (sniffer.rs BABY_START_AGE).
    pub fn baby_age(self) -> i32 {
        match self {
            Species::Sniffer => -48_000,
            Species::Tadpole => -TADPOLE_GROW_TICKS,
            _ => self.def().baby_age,
        }
    }
    pub fn is_food(self, item: &str) -> bool {
        // Bee breed food is any flower; panda also eats bamboo blocks
        // via the same id on Bedrock. Frog: slime ball only.
        if self == Species::Bee { return is_flower(item); }
        self.def().food.contains(&item)
    }
    pub fn is_tempt_item(self, item: &str) -> bool {
        if self == Species::Bee { return is_flower(item); }
        if self == Species::Pig && item == "minecraft:carrot_on_a_stick" { return true; }
        if self == Species::Strider && item == "minecraft:warped_fungus_on_a_stick" { return true; }
        self.def().tempt.contains(&item)
    }
}

/// `#minecraft:flowers` (1.21.50 subset) — bee tempt/breed, bee
/// pollination targets share this list.
pub fn is_flower(item: &str) -> bool {
    matches!(item,
        "minecraft:dandelion" | "minecraft:poppy" | "minecraft:blue_orchid"
        | "minecraft:allium" | "minecraft:azure_bluet" | "minecraft:red_tulip"
        | "minecraft:orange_tulip" | "minecraft:white_tulip" | "minecraft:pink_tulip"
        | "minecraft:oxeye_daisy" | "minecraft:cornflower" | "minecraft:lily_of_the_valley"
        | "minecraft:wither_rose" | "minecraft:torchflower" | "minecraft:pink_petals"
        | "minecraft:sunflower" | "minecraft:lilac" | "minecraft:rose_bush"
        | "minecraft:peony" | "minecraft:flowering_azalea" | "minecraft:spore_blossom"
        | "minecraft:chorus_flower" | "minecraft:open_eyeblossom" | "minecraft:closed_eyeblossom")
}

// ---------------------------------------------------------------------------
// Goal plans: Horizon `register` lists, as data for lane 2's selector
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GoalSpec {
    pub priority: i32,
    pub name: &'static str,
    /// Speed modifier (0 = goal has no speed).
    pub speed: f64,
    /// Range / interval parameter where the goal takes one.
    pub param: f64,
    pub target_goal: bool,
}
const fn g(priority: i32, name: &'static str, speed: f64) -> GoalSpec {
    GoalSpec { priority, name, speed, param: 0.0, target_goal: false }
}
const fn gp(priority: i32, name: &'static str, speed: f64, param: f64) -> GoalSpec {
    GoalSpec { priority, name, speed, param, target_goal: false }
}
const fn tg(priority: i32, name: &'static str) -> GoalSpec {
    GoalSpec { priority, name, speed: 0.0, param: 0.0, target_goal: true }
}

/// The exact Horizon goal/target lists per species (priorities and
/// speed modifiers copied; names are the vanilla goal names the
/// coordinator maps onto lane-2 `Goal` impls / entities.rs AI).
/// Species whose Horizon register lives in animal_brain.rs (goat,
/// sniffer, axolotl, bat, squid, snow golem) get the brain-behaviour
/// names in the same priority spirit, marked in PARALLEL_NOTES.
pub fn goal_plan(species: Species) -> &'static [GoalSpec] {
    match species {
        // farm.rs
        Species::Pig => const { &[
            g(0, "Float", 0.0), g(1, "Panic", 1.25), g(3, "Breed", 1.0),
            g(4, "TemptCarrotOnStick", 1.2), g(4, "Tempt", 1.2),
            g(5, "FollowParent", 1.1), g(6, "StrollAvoidWater", 1.0),
            gp(7, "LookAtPlayer", 0.0, 6.0), g(8, "RandomLookAround", 0.0)] },
        Species::Cow | Species::Mooshroom => const { &[
            g(0, "Float", 0.0), g(1, "Panic", 2.0), g(2, "Breed", 1.0),
            g(3, "Tempt", 1.25), g(4, "FollowParent", 1.25),
            g(5, "StrollAvoidWater", 1.0), gp(6, "LookAtPlayer", 0.0, 6.0),
            g(7, "RandomLookAround", 0.0)] },
        Species::Sheep => const { &[
            g(0, "Float", 0.0), g(1, "Panic", 1.25), g(2, "Breed", 1.0),
            g(3, "Tempt", 1.1), g(4, "FollowParent", 1.1), g(5, "EatBlock", 0.0),
            g(6, "StrollAvoidWater", 1.0), gp(7, "LookAtPlayer", 0.0, 6.0),
            g(8, "RandomLookAround", 0.0)] },
        Species::Chicken => const { &[
            g(0, "Float", 0.0), g(1, "Panic", 1.4), g(2, "Breed", 1.0),
            g(3, "Tempt", 1.0), g(4, "FollowParent", 1.1),
            g(5, "StrollAvoidWater", 1.0), gp(6, "LookAtPlayer", 0.0, 6.0),
            g(7, "RandomLookAround", 0.0) ] },
        // rabbit.rs (evil rabbit adds Melee 1.4 + targets at runtime)
        Species::Rabbit => const { &[
            g(1, "Float", 0.0), g(1, "ClimbOnTopOfPowderSnow", 0.0),
            g(1, "Panic", 2.2), g(2, "Breed", 0.8), g(3, "Tempt", 1.0),
            gp(4, "AvoidPlayer", 2.2, 8.0), gp(4, "AvoidMonster", 2.2, 4.0),
            g(5, "RaidGarden", 0.0), g(6, "StrollAvoidWater", 0.6),
            gp(11, "LookAtPlayer", 0.0, 10.0) ] },
        // equine.rs (horse/donkey/mule; skeleton/zombie horse same
        // minus tempt/breed — coordinator filters by def flags)
        Species::Horse | Species::Donkey | Species::Mule
        | Species::SkeletonHorse | Species::ZombieHorse => const { &[
            g(0, "Float", 0.0), g(1, "RunAroundLikeCrazy", 1.2),
            g(2, "Breed", 1.0), g(3, "Tempt", 1.25), g(4, "FollowParent", 1.0),
            g(6, "StrollAvoidWater", 0.7), gp(7, "LookAtPlayer", 0.0, 6.0),
            g(8, "RandomLookAround", 0.0) ] },
        // llama.rs (+ caravan.rs FollowCaravan 2.1, DefendTrader)
        Species::Llama | Species::TraderLlama => const { &[
            g(0, "Float", 0.0), g(1, "RunAroundLikeCrazy", 1.2),
            g(2, "FollowCaravan", 2.1), gp(3, "SpitRangedAttack", 1.25, 20.0),
            g(3, "Panic", 1.2), g(4, "Breed", 1.0), g(5, "Tempt", 1.25),
            g(6, "FollowParent", 1.0), g(7, "StrollAvoidWater", 0.7),
            gp(8, "LookAtPlayer", 0.0, 6.0), g(9, "RandomLookAround", 0.0),
            tg(1, "HurtByTarget"), tg(1, "DefendTrader"),
            tg(2, "NearestZombie"), tg(2, "NearestIllager") ] },
        // camel.rs
        Species::Camel => const { &[
            g(0, "Float", 0.0), g(1, "AnimalPanic", 4.0), g(2, "Breed", 1.0),
            g(3, "Tempt", 2.5), g(4, "FollowParentWhenStanding", 2.5),
            g(5, "WalkToLookTarget", 0.0), g(5, "Stroll", 2.0),
            g(5, "RandomSitting", 0.0), gp(6, "LookAtPlayer", 0.0, 6.0),
            gp(7, "BrainLookAround", 0.0, 30.0) ] },
        // strider.rs
        Species::Strider => const { &[
            g(1, "Panic", 1.65), g(2, "Breed", 1.0), g(3, "Tempt", 1.4),
            gp(4, "GoToLava", 1.0, 8.0), g(5, "FollowParent", 1.0),
            gp(7, "Stroll", 1.0, 60.0), gp(8, "LookAtPlayer", 0.0, 8.0),
            g(8, "RandomLookAround", 0.0), gp(9, "LookAtStrider", 0.0, 8.0) ] },
        // tame.rs register_cat / register_ocelot / wolf / parrot
        Species::Cat => const { &[
            g(1, "Float", 0.0), g(1, "Panic", 1.5), g(2, "SitWhenOrdered", 0.0),
            g(3, "RelaxOnOwner", 0.0), g(4, "Tempt", 0.6),
            gp(6, "FollowOwner", 1.0, 10.0), gp(7, "SitOnBlock", 0.8, 8.0),
            g(8, "LeapAtTarget", 0.3), g(9, "OcelotAttack", 0.0),
            g(10, "Breed", 0.8), g(11, "Stroll", 0.8),
            gp(12, "LookAtPlayer", 0.0, 10.0), tg(1, "NearestRabbit"),
            tg(1, "NearestTurtleBaby")] },
        Species::Ocelot => const { &[
            g(1, "Float", 0.0), g(3, "Tempt", 0.6), g(4, "AvoidPlayer", 0.8),
            g(7, "LeapAtTarget", 0.3), g(8, "OcelotAttack", 0.0),
            g(9, "Breed", 0.8), g(10, "Stroll", 0.8),
            gp(11, "LookAtPlayer", 0.0, 10.0), tg(1, "NearestChicken")] },
        Species::Wolf => const { &[
            g(1, "Float", 0.0), g(1, "Panic", 1.5), g(2, "SitWhenOrdered", 0.0),
            g(3, "AvoidLlamas", 1.0), g(4, "LeapAtTarget", 0.4),
            g(5, "MeleeAttack", 1.0), gp(6, "FollowOwner", 1.0, 10.0),
            g(7, "Breed", 1.0), g(8, "StrollAvoidWater", 1.0), g(9, "Beg", 0.0),
            gp(10, "LookAtPlayer", 0.0, 8.0), g(10, "RandomLookAround", 0.0),
            tg(1, "OwnerHurtByTarget"), tg(2, "OwnerHurtTarget"),
            tg(3, "HurtByTargetAlert"), tg(4, "NearestSheepRabbitFox"),
            tg(5, "NearestSkeleton"), tg(6, "ResetUniversalAnger")] },
        Species::Fox => const { &[
            g(0, "Float", 0.0), g(0, "ClimbOnTopOfPowderSnow", 0.0),
            g(1, "Faceplant", 0.0), g(2, "Panic", 2.2), g(3, "Breed", 1.0),
            g(4, "Tempt", 1.25), g(5, "StalkPrey", 1.0), g(6, "Pounce", 0.0),
            g(6, "SeekShelter", 1.25), g(7, "Sleep", 0.0),
            g(8, "FollowParent", 1.25), g(9, "StrollThroughVillage", 1.0),
            g(10, "EatBerries", 0.0), g(10, "LeapAtTarget", 0.4),
            g(11, "StrollAvoidWater", 1.0), g(11, "SearchForItems", 1.0),
            g(13, "Perch", 0.0), tg(3, "DefendTrusted"), tg(4, "NearestPrey")] },
        Species::Parrot => const { &[
            g(0, "Panic", 1.25), g(0, "Float", 0.0),
            gp(1, "LookAtPlayer", 0.0, 8.0), g(2, "SitWhenOrdered", 0.0),
            gp(2, "FollowOwner", 1.0, 5.0), g(2, "StrollFly", 1.0),
            g(3, "LandOnOwnersShoulder", 0.0), gp(3, "FollowMob", 1.0, 7.0) ] },
        // allay.rs
        Species::Allay => const { &[
            g(0, "AnimalPanic", 2.5), g(1, "FetchItem", 1.0),
            g(2, "DeliverItem", 1.0), g(3, "StayCloseToLikedPlayer", 1.0),
            g(4, "StrollFly", 1.0), gp(5, "LookAtPlayer", 0.0, 6.0),
            g(6, "RandomLookAround", 0.0)] },
        Species::Bat => const { &[
            g(0, "RestOnCeiling", 0.0), g(1, "FlyRandom", 1.0) ] },
        // bee.rs
        Species::Bee => const { &[
            g(0, "BeeAttack", 1.4), g(1, "EnterHive", 0.0), g(2, "Breed", 1.0),
            g(3, "Tempt", 1.25), g(3, "ValidateHive", 0.0),
            g(3, "ValidateFlower", 0.0), g(4, "Pollinate", 0.0),
            g(5, "FollowParent", 1.25), g(5, "LocateHive", 0.0),
            g(5, "GoToHive", 1.0), g(6, "GoToKnownFlower", 1.0),
            g(7, "GrowCrop", 0.0), g(8, "WanderFly", 1.0), g(9, "Float", 0.0),
            tg(1, "HurtByTargetAlertBee"), tg(2, "BecomeAngryTarget") ] },
        // panda.rs
        Species::Panda => const { &[
            g(0, "Float", 0.0), g(1, "PandaAttack", 1.2), g(2, "Panic", 2.0),
            g(3, "Breed", 1.0), g(4, "Tempt", 1.0), g(5, "AvoidPlayer", 1.0),
            g(7, "SitAndEat", 0.0), g(8, "LieOnBack", 0.0), g(8, "Sneeze", 0.0),
            g(9, "PandaLook", 0.0), g(10, "RandomLookAround", 0.0),
            g(12, "Roll", 0.0), g(13, "FollowParent", 1.25),
            g(14, "StrollAvoidWater", 1.0), tg(1, "HurtByTargetAlert") ] },
        // polar_bear.rs
        Species::PolarBear => const { &[
            g(0, "Float", 0.0), g(1, "MeleeAttack", 1.25), g(1, "Panic", 2.0),
            g(4, "FollowParent", 1.25), g(5, "Stroll", 1.0),
            gp(6, "LookAtPlayer", 0.0, 6.0), g(7, "RandomLookAround", 0.0),
            tg(1, "HurtByTarget"), tg(2, "NearestPlayerIfCubNear"),
            tg(3, "NearestFox"), tg(3, "NearestRabbit") ] },
        // goat.rs + frog long-jump (brain species)
        Species::Goat => const { &[
            g(0, "Float", 0.0), g(1, "AnimalPanic", 2.0), g(2, "RamTarget", 0.0),
            g(2, "LongJump", 0.0), g(3, "Breed", 1.0), g(4, "Tempt", 1.25),
            g(5, "FollowParent", 1.25), g(6, "StrollAvoidWater", 1.0),
            gp(7, "LookAtPlayer", 0.0, 6.0), g(8, "RandomLookAround", 0.0) ] },
        // golem.rs
        Species::IronGolem => const { &[
            g(1, "MeleeAttack", 1.0), g(2, "MoveBackToVillage", 0.6),
            g(4, "StrollThroughVillage", 0.6), g(5, "OfferFlower", 0.0),
            gp(7, "LookAtPlayer", 0.0, 6.0), g(8, "RandomLookAround", 0.0),
            tg(1, "DefendVillage"), tg(2, "HurtByTarget"),
            tg(3, "NearestMonster"), tg(4, "ResetUniversalAnger")] },
        Species::SnowGolem => const { &[
            g(1, "RangedAttackSnowball", 1.25), g(2, "StrollAvoidWater", 1.0),
            gp(3, "LookAtPlayer", 0.0, 6.0), g(4, "RandomLookAround", 0.0),
            tg(1, "NearestMonster") ] },
        // frog.rs
        Species::Frog => const { &[
            g(1, "AnimalPanic", 2.0), g(2, "Breed", 1.0),
            g(2, "ShootTongue", 0.0), g(2, "LaySpawn", 0.0),
            g(3, "TemptUnlessPregnant", 1.25), g(3, "LongJump", 0.0),
            g(4, "Croak", 0.0), g(5, "TryFindLand", 0.0),
            g(6, "StrollSwim", 1.0), gp(7, "LookAtPlayer", 0.0, 6.0),
            g(8, "RandomLookAround", 0.0), tg(1, "NearestSlimeMagma")] },
        Species::Tadpole => const { &[
            g(0, "AvoidPlayer", 1.6), g(1, "StrollSwim", 1.0),
            g(2, "RandomLookAround", 0.0)] },
        Species::Axolotl => const { &[
            g(0, "AnimalPanic", 2.0), g(1, "HuntAquaticPrey", 1.0),
            g(2, "Breed", 1.0), g(3, "Tempt", 1.25), g(4, "StrollSwim", 1.0),
            g(5, "RandomLookAround", 0.0), tg(1, "NearestAquaticPrey") ] },
        // turtle.rs
        Species::Turtle => const { &[
            gp(0, "PanicLookForWater", 1.2, 7.0), g(1, "Breed", 1.0),
            gp(1, "LayEggOnSand", 1.0, 16.0), g(2, "Tempt", 1.1),
            g(3, "FollowParent", 1.0), g(4, "GoHomeBeach", 1.0),
            g(7, "TravelSwim", 1.0), gp(8, "LookAtPlayer", 0.0, 8.0),
            gp(9, "Stroll", 1.0, 100.0)] },
        Species::Sniffer => const { &[
            g(0, "Float", 0.0), g(1, "AnimalPanic", 2.0), g(2, "Breed", 1.0),
            g(3, "Tempt", 1.25), g(4, "SniffAndDig", 0.0),
            g(5, "StrollAvoidWater", 1.0), gp(6, "LookAtPlayer", 0.0, 6.0),
            g(7, "RandomLookAround", 0.0) ] },
        // armadillo.rs
        Species::Armadillo => const { &[
            g(0, "Float", 0.0), g(1, "ArmadilloPanic", 2.0), g(2, "RolledUp", 0.0),
            g(3, "Breed", 1.0), g(4, "Tempt", 1.25), g(4, "BabyFollowAdult", 1.25),
            g(5, "StrollAvoidWater", 1.0), gp(6, "LookAtPlayer", 0.0, 6.0),
            gp(7, "BrainLookAround", 0.0, 30.0) ] },
        // aquatic.rs
        Species::Squid | Species::GlowSquid => const { &[
            g(0, "SquidFlee", 1.0), g(1, "StrollSwim", 1.0),
            g(2, "RandomLookAround", 0.0)] },
        Species::Cod | Species::Salmon | Species::TropicalFish => const { &[
            g(0, "Panic", 1.25), gp(2, "AvoidPlayer", 1.6, 8.0),
            gp(4, "FishSwimSchool", 1.0, 40.0)] },
        Species::Pufferfish => const { &[
            g(0, "Panic", 1.25), g(1, "PufferfishPuff", 0.0),
            gp(2, "AvoidPlayer", 1.6, 8.0), gp(4, "FishSwimSchool", 1.0, 40.0)] },
        Species::Dolphin => const { &[
            g(0, "BreathAir", 0.0), g(0, "TryFindWater", 0.0),
            g(1, "SwimToTreasure", 1.0), g(2, "SwimWithPlayer", 4.0),
            gp(4, "StrollSwim", 1.0, 10.0), g(4, "RandomLookAround", 0.0),
            gp(5, "LookAtPlayer", 0.0, 6.0), gp(5, "JumpOutOfWater", 0.0, 10.0),
            g(6, "MeleeAttack", 1.2), g(7, "MoveToItem", 1.0),
            g(8, "PlayWithItems", 0.0), g(8, "FollowPlayerRidden", 1.0),
            tg(1, "HurtByTarget")] },
    }
}

// ---------------------------------------------------------------------------
// Shared snapshots / events (coordinator feeds these, applies events)
// ---------------------------------------------------------------------------

/// Damage flavour the passive behaviours branch on
/// (`DamageSource` tags: `#panic_causes`, armadillo environmental).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageKind {
    Melee, Projectile, Magic, Fire, Lava, Drowning, Fall, Suffocation,
    Freeze, Starve, Cactus, Lightning, Explosion, Thorns, Void, Other,
}
impl DamageKind {
    /// `causes_panic` (animal_panic.rs `d.causes_panic()`): every
    /// hurt panics except the sources vanilla tags as non-panic
    /// (starve / void / generic kill style damage).
    pub fn causes_panic(self) -> bool {
        !matches!(self, DamageKind::Starve | DamageKind::Void)
    }
    /// Armadillo `#panic_environmental_causes` (armadillo.rs).
    pub fn environmental(self) -> bool {
        matches!(self,
            DamageKind::Fire | DamageKind::Lava | DamageKind::Drowning
            | DamageKind::Suffocation | DamageKind::Freeze | DamageKind::Cactus
            | DamageKind::Lightning | DamageKind::Explosion | DamageKind::Fall)
    }
}

/// One mob as the behaviours see it this tick.
#[derive(Clone, Debug)]
pub struct Snapshot {
    /// `Mob.runtime_id as u64` (ids are positive).
    pub id: u64,
    pub dimension: i32,
    /// Degrees, `Mob.yaw` convention (fox spit direction).
    pub yaw: f64,
    pub species: Species,
    pub pos: Vec3,
    pub velocity: Vec3,
    pub width: f64,
    pub height: f64,
    pub health: f32,
    pub max_health: f32,
    pub age_ticks: i64,
    pub on_ground: bool,
    pub in_water: bool,
    pub in_lava: bool,
    pub fire_ticks: i32,
    pub no_ai: bool,
    pub leashed: bool,
    pub riding: bool,
    pub sitting: bool,
    pub tame: bool,
    pub owner: Option<u64>,
    pub baby: bool,
    /// Last damage (kind, mob age tick it landed) — `HURT_BY` memory
    /// is kept 40 ticks (animal_panic.rs).
    pub last_damage: Option<(DamageKind, i64)>,
    pub last_attacker: Option<u64>,
    pub target: Option<u64>,
    pub nav_done: bool,
    pub day_time: i64,
    pub raining: bool,
    pub thundering: bool,
    pub mob_griefing: bool,
    pub universal_anger: bool,
    /// `NeutralMob.isAngry` this tick (`AnimalState.anger > 0`,
    /// mirrored on `Mob.angry` in `entities`): the caller
    /// feeds it, behaviours only read it. Sole reader today
    /// is the angry-wolf lead refusal in [`can_be_leashed`].
    pub angry: bool,
    pub difficulty_peaceful: bool,
}
impl Snapshot {
    /// Adoption constructor: identity + body from `entities`,
    /// every other field at its calm-adult default; override
    /// fields after construction (`snap.tame = ..`).
    pub fn new(id: u64, species: Species, pos: Vec3,
               width: f64, height: f64, health: f32) -> Self {
        Self {
            id, dimension: 0, yaw: 0.0, species, pos,
            velocity: Vec3::ZERO, width, height,
            health, max_health: health, age_ticks: 0,
            on_ground: true, in_water: false, in_lava: false,
            fire_ticks: 0, no_ai: false, leashed: false,
            riding: false, sitting: false, tame: false,
            owner: None, baby: false, last_damage: None,
            last_attacker: None, target: None, nav_done: true,
            day_time: 0, raining: false, thundering: false,
            mob_griefing: true, universal_anger: false, angry: false,
            difficulty_peaceful: false,
        }
    }
    pub fn bounds(&self) -> Aabb { Aabb::around(self.pos, self.width, self.height) }
    pub fn eye_pos(&self) -> Vec3 {
        Vec3::new(self.pos.x, self.pos.y + self.height * 0.85, self.pos.z)
    }
}

/// A nearby entity (player/mob) as behaviours see it.
#[derive(Clone, Debug)]
pub struct Neighbour {
    pub id: u64,
    pub dimension: i32,
    pub species: Option<Species>,
    pub is_player: bool,
    pub pos: Vec3,
    pub baby: bool,
    pub tame: bool,
    pub owner: Option<u64>,
    pub alive: bool,
    pub holding: Option<String>,
    pub sneaking: bool,
    pub creative_or_spectator: bool,
    pub in_water: bool,
    pub swimming: bool,
    /// Mob neighbours only (`MobSnapshot.in_love`); false for
    /// players. Breeding partner check reads this — the
    /// parallel tick has no partner `AnimalState`.
    pub in_love: bool,
}

impl Neighbour {
    /// Adoption constructor for a player neighbour.
    pub fn player(id: u64, pos: Vec3) -> Self {
        Self {
            id, dimension: 0, species: None, is_player: true, pos,
            baby: false, tame: false, owner: None, alive: true,
            holding: None, sneaking: false,
            creative_or_spectator: false, in_water: false,
            swimming: false, in_love: false,
        }
    }
    /// Adoption constructor for a mob neighbour.
    pub fn mob(id: u64, species: Species, pos: Vec3) -> Self {
        Self { species: Some(species), is_player: false,
               ..Self::player(id, pos) }
    }
}

/// A dropped item entity (allay/fox/dolphin/panda pickup).
#[derive(Clone, Debug)]
pub struct ItemSnapshot {
    /// Caller entity-table index (`ItemEntity` slice index);
    /// [`PassiveEvent::TakeItem`] refers to this, not to the
    /// position in the snapshot slice.
    pub index: usize,
    pub dimension: i32,
    pub item: String,
    pub count: i32,
    pub pos: Vec3,
    pub pickup_delay: i32,
    pub alive: bool,
    pub in_water: bool,
    pub line_of_sight: bool,
}
impl ItemSnapshot {
    /// Adoption constructor: live, settled, visible item.
    pub fn new(index: usize, item: String, count: i32, pos: Vec3) -> Self {
        Self {
            index, dimension: 0, item, count, pos,
            pickup_delay: 0, alive: true, in_water: false,
            line_of_sight: true,
        }
    }
    pub fn bounds(&self) -> Aabb { Aabb::around(self.pos, 0.25, 0.25) }
}

/// What the coordinator must do in the world. Movement intents are
/// `MoveTo` (pathfind at speed modifier); everything else is a
/// discrete effect (sound/particle/item/entity) with vanilla ids.
#[derive(Clone, Debug, PartialEq)]
pub enum PassiveEvent {
    MoveTo { pos: Vec3, speed: f64 },
    StopMoving,
    LookAt { pos: Vec3 },
    Jump,
    Sound { id: &'static str, volume: f32, pitch: f32 },
    Particles { id: &'static str, count: i32 },
    SpawnItem { item: String, count: i32, pos: Vec3, velocity: Vec3, pickup_delay: i32 },
    ConsumeHeldItem,
    SetTarget(Option<u64>),
    LayEgg { pitch: f32 },
    ShearWool { color: u8, count: i32 },
    Milk { item: &'static str },
    /// `flower` is the stored stew flower (canonical id)
    /// when `suspicious`; the caller mints suspicious stew
    /// carrying it (effect resolves via crafting's
    /// `suspicious_stew_effect`), else plain mushroom stew.
    StewFromMooshroom { suspicious: bool, flower: Option<String> },
    /// Partner id is for `BreedComplete` post-phase reset.
    BreedChild { species: Species, partner: u64, variant_from_parent: bool },
    /// Take `count` from dropped item `index` (post-phase:
    /// shrink/kill the `ItemEntity`; first mob wins).
    TakeItem { index: usize, count: i32 },
    /// Fox ate its held food (apply food effects in entities).
    AteHeldItem { item: String },
    LoveHearts,
    Tamed { owner: u64 },
    TameFailed,
    SitToggled { sitting: bool },
    TeleportToOwner { pos: Vec3 },
    Sting { target: u64, poison_ticks: i32 },
    Spit { target: u64 },
    RamHit { target: u64, knockback: f64, damage: f32 },
    /// Frog ate its tongue prey. `None` is the normal live
    /// case: slime / magma cube are hostile-lane mobs, not
    /// passive [`Species`], so the caller has no species to
    /// report for them (requiring one made the tongue arm
    /// unreachable in production).
    TongueEat { target_species: Option<Species> },
    LaySpawnBlock,
    LayTurtleEgg { count: i32 },
    DigUpSeed { item: &'static str },
    ShedScute,
    GrowUp,
    AgeLocked { locked: bool },
    Bucketed { item: &'static str },
    CatGift { item: &'static str },
    DolphinGrace,
    PlayDeadStarted,
    RollState { state: u8 },
    HiveEntered,
    PollinatedCrop { pos: BlockPos },
    AllayDuplicated,
    AngerStarted { target: Option<u64>, ticks: i32 },
    AngerStopped,
    /// Pack alert: anger these neighbours at `target`.
    AlertNeighbours { ids: Vec<u64>, target: u64 },
    SpawnXp { amount: i32 },
    Heal { amount: f32 },
    /// Air exhausted / melting: apply 1 suffocation-style damage.
    Suffocate,
    PoisonTouch { target: u64, damage: f32, poison_ticks: i32 },
    SupportReward { regen_ticks: i32, clear_fatigue: bool },
    SnowTrail { pos: BlockPos },
    OfferFlower,
    ThrowSnowball { target: u64 },
    StartleJump { target: u64, vy: f64 },
    SitOnBlock { pos: BlockPos },
    DashReady,
    Die,
    LeashAttached { player: u64 },
    /// Empty-hand right-click by the leash holder (not the
    /// owner, not rideable): caller clears holder + tag and
    /// drops one lead. Sole detach signal — no `SpawnItem`
    /// lead is emitted alongside it.
    LeashDetached { player: u64 },
    /// Held tool takes 1 durability (shears); creative
    /// already suppressed. Caller maps to its damage-held
    /// effect; never also consume the item for this event.
    DamageHeldItem,
    CollarDyed { color: &'static str },
    MountRejected,
    AllayUse(AllayUse),
    /// Allay held a totem of undying and lethal damage was
    /// negated (held totem already consumed by `passive_damage`);
    /// coordinator applies the totem save effects (health/effects/
    /// particles/sound) instead of death.
    TotemSaved,
}

// ---------------------------------------------------------------------------
// Per-mob animal state (age / love / panic / anger / tempt / follow)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct AnimalState {
    /// `AgeableMob.age`: negative = baby ticks remaining, positive
    /// = breed cooldown remaining.
    pub age: i32,
    pub in_love: i32,
    pub love_cause: Option<u64>,
    pub age_locked: bool,
    pub panicking: bool,
    pub panic_end_age: i64,
    pub panic_target: Option<Vec3>,
    /// Persistent anger countdown + absolute end (neutral_anger.rs).
    pub anger: i32,
    pub anger_end: i64,
    pub angry_at: Option<u64>,
    pub tempt_cooldown: i32,
    pub follow_parent_id: Option<u64>,
    /// FollowOwnerGoal hysteresis latch: set when following
    /// starts beyond start_dist, cleared inside stop_dist
    /// (or owner gone / sitting / spectator), so a pet
    /// already following keeps coming until stop_dist while
    /// an idle pet inside start_dist does not start.
    pub following_owner: bool,
    pub held_item: Option<String>,
    pub held_count: i32,
    /// Fox mouth timer: ticks the held item has been held
    /// (zeroed on pickup, gates food swap + eating).
    pub held_ticks: i32,
    /// Fox: player who bred it (defends them, does not flee).
    pub trusted_player: Option<u64>,
    pub egg_time: i32,
    pub eat_block_timer: i32,
    pub sheared: bool,
    pub wool_color: u8,
    pub variant: u8,
    pub temper: i32,
    pub sitting: bool,
    pub ordered_to_sit: bool,
    /// Brown mooshroom's stored stew flower (canonical id,
    /// see [`mooshroom_stew_flower`]); `None` = bowl gives
    /// plain mushroom stew. Cleared when the stew is taken
    /// or the mooshroom is sheared into a cow. Persistence
    /// is caller-owned like the other facade fields.
    pub stew_flower: Option<String>,
}
impl AnimalState {
    pub fn new_baby(species: Species) -> Self {
        Self { age: species.baby_age(), ..Self::default() }
    }
    pub fn is_baby(&self) -> bool { self.age < 0 }
    pub fn can_breed_now(&self, species: Species) -> bool {
        species.def().can_breed && self.age == 0 && self.in_love > 0
    }
    /// `AgeableMob.aiStep` age tick + love countdown. Returns true
    /// on the tick a baby grows up.
    pub fn tick_age(&mut self) -> bool {
        let was_baby = self.is_baby();
        if self.age < 0 {
            if !self.age_locked { self.age += 1; }
        } else if self.age > 0 {
            self.age -= 1;
        }
        if self.in_love > 0 { self.in_love -= 1; }
        if self.tempt_cooldown > 0 { self.tempt_cooldown -= 1; }
        was_baby && !self.is_baby()
    }
    /// Feeding a baby: age up by 10% of remaining time
    /// (`ageUp((int)(-age/20*0.1F), true)` in pandas.rs interact).
    pub fn feed_baby(&mut self) -> bool {
        if !self.is_baby() || self.age_locked { return false; }
        let seconds = ((self.age.saturating_neg() / 20) as f32 * 0.1) as i32;
        self.age = self.age.saturating_add(seconds.saturating_mul(20)).min(0);
        true
    }
    /// Golden dandelion toggles age lock on babies (1.21.50).
    pub fn toggle_age_lock(&mut self) -> Option<bool> {
        if !self.is_baby() { return None; }
        self.age_locked = !self.age_locked;
        Some(self.age_locked)
    }
    pub fn set_in_love(&mut self, cause: Option<u64>) {
        self.in_love = 600;
        self.love_cause = cause;
    }
    pub fn reset_love(&mut self) {
        self.in_love = 0;
        self.love_cause = None;
    }
    /// After a successful breed both parents cool down 6000 ticks.
    pub fn after_breed(&mut self, species: Species) {
        self.reset_love();
        self.age = species.def().breed_cooldown;
    }
}

/// Breeding partner check (Horizon `BreedGoal::can_use`, goals.rs):
/// same species (horse/donkey and llama/trader-llama cross), both
/// adult, both in love, neither panicking
/// (`getFreePartner`: `!potentialPartner.isPanicking()`), within
/// 8 blocks, line of sight not required. Mule is sterile
/// (def.can_breed = false). On top of that Horizon requires both
/// parents tame for wolf/cat (`Wolf.canMate`/`Cat.canMate`) and
/// `AbstractHorse.canParent` for horse/donkey/llama: tame, not a
/// vehicle/passenger, at full health. The old check had none of
/// these, so two wild wolves/cats or untamed, hurt horses in love
/// bred through both drivers (tick + confirm); feeding still sets
/// love on a wild animal (Horizon `ai/feeding.rs` does not gate
/// love entry on tame), it just cannot find a mate.
/// Bedrock harmonization: camel is NOT tame-gated — Java camels
/// are always tame, Bedrock camels are not tameable at all, so
/// the gate would make camel breeding impossible.
/// Honest limits: `Neighbour` carries no sitting/health/riding/
/// panicking, so the partner-side sitting-wolf refusal and
/// partner full-health/riding/panic gates cannot be checked in
/// [`can_mate_neighbour`]; [`can_mate`] checks partner panic via
/// `b_state`. Turtle `has_egg` and sniffer calm-state live in
/// `PassiveSpeciesState`, not here, so those two Horizon gates
/// stay owed to the species tick.
fn mate_compatible(a: Species, b: Species) -> bool {
    b == a
        || matches!((a, b),
            (Species::Horse, Species::Donkey) | (Species::Donkey, Species::Horse)
            | (Species::Llama, Species::TraderLlama)
            | (Species::TraderLlama, Species::Llama))
}

/// Species whose both parents must be tame to breed.
fn breed_requires_tame(species: Species) -> bool {
    matches!(species,
        Species::Wolf | Species::Cat
        | Species::Horse | Species::Donkey
        | Species::Llama | Species::TraderLlama)
}

/// `AbstractHorse.canParent` self side: tame, not ridden, finite
/// full health (NaN/inf health or a non-positive max is corrupt
/// state, not "full").
fn breed_self_eligible(a: &Snapshot) -> bool {
    if breed_requires_tame(a.species) && !a.tame { return false; }
    if matches!(a.species,
        Species::Horse | Species::Donkey
        | Species::Llama | Species::TraderLlama)
        && (a.riding
            || !a.health.is_finite()
            || !a.max_health.is_finite()
            || a.max_health <= 0.0
            || a.health < a.max_health)
    {
        return false;
    }
    true
}

pub fn can_mate(a: &Snapshot, a_state: &AnimalState, b: &Neighbour, b_state: &AnimalState) -> bool {
    if a.id == b.id || !b.alive || b.baby || b.dimension != a.dimension { return false; }
    let Some(bs) = b.species else { return false };
    mate_compatible(a.species, bs)
        && breed_self_eligible(a)
        && (!breed_requires_tame(bs) || b.tame)
        && !a_state.panicking
        && !b_state.panicking
        && a_state.can_breed_now(a.species)
        && b_state.can_breed_now(bs)
        && a.pos.dist_sqr_guarded(b.pos) <= 64.0
}

/// [`can_mate`] for the parallel tick, where the partner is a
/// read-only snapshot: partner readiness is `Neighbour.in_love`
/// + adult + species can breed (its cooldown/age are not in
/// `MobSnapshot`; a partner in love is by construction off
/// cooldown). This is the form [`tick_passive_decision`] uses.
fn mate_self_ok(a: &Snapshot, a_state: &AnimalState) -> bool {
    breed_self_eligible(a)
        && !a_state.panicking
        && a_state.can_breed_now(a.species)
}

fn mate_neighbour_gate(a: &Snapshot, b: &Neighbour) -> bool {
    a.id != b.id && b.alive && !b.baby && b.in_love
        && b.dimension == a.dimension
        && b.species.is_some_and(|bs| {
            mate_compatible(a.species, bs)
                && (!breed_requires_tame(bs) || b.tame)
                && bs.def().can_breed
        })
}

pub fn can_mate_neighbour(a: &Snapshot, a_state: &AnimalState, b: &Neighbour) -> bool {
    mate_self_ok(a, a_state)
        && mate_neighbour_gate(a, b)
        && a.pos.dist_sqr_guarded(b.pos) <= 64.0
}

/// Speed modifier of a named goal in [`goal_plan`] (e.g.
/// `"Tempt"`, `"Breed"`); `None` = species has no such goal.
pub fn goal_speed(species: Species, name: &str) -> Option<f64> {
    goal_plan(species).iter()
        .find(|g| g.name == name && !g.target_goal)
        .map(|g| g.speed)
}

/// Offspring species (horse+donkey = mule; llama/trader = llama).
pub fn offspring_species(a: Species, b: Species) -> Species {
    match (a, b) {
        (Species::Horse, Species::Donkey) | (Species::Donkey, Species::Horse) => Species::Mule,
        (Species::TraderLlama, Species::Llama)
        | (Species::TraderLlama, Species::TraderLlama) => Species::Llama,
        _ => a,
    }
}

/// breeding.rs: these species draw the child's variant from a parent
/// (plan-1991: rabbit included — a baby rabbit inherits one
/// parent's variant, e.g. Toast 6 / evil 99, instead of rolling
/// the biome table in [`rabbit_variant`]).
pub fn draws_parent_variant(species: Species) -> bool {
    matches!(species,
        Species::Pig | Species::Cow | Species::Chicken | Species::Fox
        | Species::Cat | Species::Wolf | Species::Rabbit)
}
/// breeding.rs: fox XP orb spawns after the child, others before.
pub fn breed_orb_after_child(species: Species) -> bool { species == Species::Fox }
/// Breed XP: 1..=7 orbs worth (`Animal.getBreedOffspring` reward),
/// zero when mob drops are off.
/// Breed XP orb placement (fox: after the child event,
/// everyone else before it) — shared by the tick arm and
/// [`confirm_breed_pair`] so the two drivers cannot drift.
fn push_breed_xp(events: &mut Vec<PassiveEvent>, species: Species,
                 mob_drops: bool, rng: &mut Rng) {
    let xp = breeding_experience(rng, mob_drops);
    if xp > 0 {
        let ev = PassiveEvent::SpawnXp { amount: xp };
        if breed_orb_after_child(species) {
            events.push(ev);
        } else {
            events.insert(0, ev);
        }
    }
}

pub fn breeding_experience(rng: &mut Rng, mob_drops: bool) -> i32 {
    if mob_drops { 1 + rng.next_int(7) } else { 0 }
}

// ---------------------------------------------------------------------------
// Panic (goals PanicGoal + brain AnimalPanic, animal_panic.rs)
// ---------------------------------------------------------------------------

/// Brain panic duration: 100 + nextInt(21) ticks.
pub fn brain_panic_duration(rng: &mut Rng) -> i32 { 100 + rng.next_int(21) }

/// `AnimalPanic.wants_panic`: hurt within 40 ticks by a panic cause
/// (armadillo: environmental only), or already panicking.
pub fn wants_panic(snap: &Snapshot, state: &AnimalState) -> bool {
    if state.panicking { return true; }
    match snap.last_damage {
        Some((kind, at)) => {
            let wanted = if snap.species == Species::Armadillo {
                kind.environmental()
            } else {
                kind.causes_panic()
            };
            // Saturating: a corrupt saved age/damage tick at
            // opposite i64 extremes must read as "long ago",
            // not panic (debug) or wrap into the 40-tick window.
            wanted && (0..=40).contains(&snap.age_ticks.saturating_sub(at))
        }
        None => snap.fire_ticks > 0 && !snap.species.def().brain_panic,
    }
}

pub fn start_panic(snap: &Snapshot, state: &mut AnimalState, rng: &mut Rng) {
    state.panicking = true;
    state.panic_target = None;
    if snap.species.def().brain_panic {
        // Saturating: at a corrupt i64::MAX age the end stays
        // i64::MAX instead of wrapping to a negative end age.
        state.panic_end_age = snap.age_ticks
            .saturating_add(i64::from(brain_panic_duration(rng)));
    }
}

/// Panic tick. Goal-panic ends when the flee spot is reached (or
/// after ~60 ticks with nowhere to go); brain-panic runs its full
/// duration re-picking spots (animal_panic.rs). Burning mobs flee
/// to water first (`lookForWater`, Manhattan range 5, turtle 7).
/// `water_at`/`land_spot` are the coordinator's world queries.
pub fn tick_panic(
    snap: &Snapshot,
    state: &mut AnimalState,
    water_spot: Option<BlockPos>,
    land_spot: Option<Vec3>,
    events: &mut Vec<PassiveEvent>,
) -> bool {
    if !state.panicking { return false; }
    let def = snap.species.def();
    // The i64::MAX arm: a saturated end age (see `start_panic`)
    // can never be passed, so panic would run forever; ending
    // at the last representable tick is the closest finite end.
    if def.brain_panic && (snap.age_ticks > state.panic_end_age
        || (snap.age_ticks == i64::MAX
            && state.panic_end_age == i64::MAX)) {
        state.panicking = false;
        state.panic_target = None;
        return false;
    }
    if snap.nav_done || state.panic_target.is_none() {
        let target = if snap.fire_ticks > 0 {
            water_spot.map(|p| p.bottom_center()).or(land_spot)
        } else {
            land_spot
        };
        // A NaN flee spot (corrupt attacker/land query) must
        // not become a NaN MoveTo / stored panic target:
        // `len < 1e-6` upstream is false for NaN, so the
        // computed away-spot can carry it here.
        let target = target.filter(|pos| {
            pos.x.is_finite() && pos.y.is_finite() && pos.z.is_finite()
        });
        match target {
            Some(pos) => {
                state.panic_target = Some(pos);
                events.push(PassiveEvent::MoveTo { pos, speed: def.panic_speed });
            }
            None if !def.brain_panic => {
                state.panicking = false;
                return false;
            }
            None => {}
        }
    }
    true
}

/// `PanicGoal.lookForWater` / `AnimalPanic.lookForWater`: nearest
/// water block by Manhattan distance in a (range, 1, range) box;
/// a 2-block-wide mob (camel) needs the 2x2 south/east water too.
/// `is_water`/`solid_at_feet` are world queries; a mob inside a
/// solid block sees no water.
pub fn panic_water_pos(
    snap: &Snapshot,
    range: i32,
    solid_at_feet: bool,
    is_water: impl Fn(BlockPos) -> bool,
) -> Option<BlockPos> {
    // Negative range is corrupt (vanilla passes 5, turtle
    // 7); `-range` below panics in debug at i32::MIN.
    if solid_at_feet || range < 0 { return None; }
    // Cap the search box: vanilla never passes more than 7,
    // and an uncapped corrupt range (up to i32::MAX) made
    // this a (2*range+1)^2 scan — a hung tick, not a search.
    // 16 keeps >2x headroom over the vanilla maximum while
    // bounding the work to 33x33 candidate blocks.
    let range = range.min(16);
    let base = snap.pos.block_pos();
    let wide = snap.width.ceil() == 2.0;
    let mut best: Option<(i32, BlockPos)> = None;
    for dx in -range..=range {
        for dz in -range..=range {
            let p = base.offset_saturating(dx, 0, dz);
            // Distance first, water query second: a
            // candidate at `d >= bd` could never replace
            // the current best (strict `<`, first of a tie
            // wins), yet the old order queried `is_water`
            // for every block in the box anyway — in
            // production that query is a linear `contains`
            // over the fed `water_blocks`, paid per burning
            // mob per tick. Pruning on the cheap Manhattan
            // distance first keeps the exact same winner
            // (same scan order, same tie rule, wide 2x2
            // check still only for a would-be winner) and
            // only skips queries whose answer was discarded.
            let d = p.manhattan(base);
            if best.is_some_and(|(bd, _)| d >= bd) { continue; }
            if !is_water(p) { continue; }
            if wide && !(is_water(p.offset_saturating(0, 0, 1)) && is_water(p.offset_saturating(1, 0, 0))
                && is_water(p.offset_saturating(1, 0, 1))) { continue; }
            best = Some((d, p));
        }
    }
    best.map(|(_, p)| p)
}

// ---------------------------------------------------------------------------
// Tempt / follow parent / look (shared goal conditions)
// ---------------------------------------------------------------------------

/// `TemptGoal`: player within 10 blocks holding a tempt item, not
/// already tempted recently; cat/ocelot use the shy variant
/// (speed 0.6, player must be still-ish — `player_moved` gate).
pub fn tempt_target<'a>(
    snap: &Snapshot,
    neighbours: &'a [Neighbour],
    player_moved_fast: bool,
) -> Option<&'a Neighbour> {
    // `nearest_neighbour_gated` adds the alive/same-dimension
    // gate and computes each gated distance once (see its note).
    if matches!(snap.species, Species::Cat | Species::Ocelot)
        && player_moved_fast
    {
        return None;
    }
    nearest_neighbour_gated(
        snap, neighbours,
        |n| n.is_player && !n.creative_or_spectator
            && n.holding.as_deref()
                .is_some_and(|item| snap.species.is_tempt_item(item)),
        |_, d| d <= 100.0,
    ).map(|(n, _)| n)
}

/// Tempt movement: follow at goal speed until 2.5 blocks away,
/// then stop and stare (`TemptGoal` stop distance).
pub fn tempt_move(snap: &Snapshot, target: &Neighbour, speed: f64) -> Option<PassiveEvent> {
    let d = snap.pos.dist_sqr_guarded(target.pos);
    if !d.is_finite() {
        // NaN fell through to LookAt at a NaN position.
        None
    } else if d > 6.25 {
        Some(PassiveEvent::MoveTo { pos: target.pos, speed })
    } else {
        Some(PassiveEvent::LookAt { pos: target.pos })
    }
}

/// `FollowParentGoal`: baby follows nearest adult of its species
/// within 8..16 blocks at the species follow speed.
pub fn follow_parent_target<'a>(
    snap: &Snapshot,
    state: &AnimalState,
    neighbours: &'a [Neighbour],
) -> Option<&'a Neighbour> {
    if !state.is_baby() { return None; }
    nearest_neighbour_gated(
        snap, neighbours,
        |n| !n.baby && n.species == Some(snap.species),
        |_, d| d > 9.0 && d <= 256.0,
    ).map(|(n, _)| n)
}

// ---------------------------------------------------------------------------
// Persistent anger (neutral_anger.rs, adapted)
// ---------------------------------------------------------------------------

/// Species whose anger is `NeutralMob` persistent anger (bee keeps
/// its own; piglin is lane 4).
pub fn persistent_anger(species: Species) -> bool {
    matches!(species,
        Species::Wolf | Species::IronGolem | Species::PolarBear)
}

/// Anger duration: 20..=39 seconds (wolf/polar tame.rs/polar_bear.rs:
/// `400 + nextInt(381)`; bee same range in bee.rs).
pub fn anger_duration(rng: &mut Rng) -> i32 { 400 + rng.next_int(381) }

pub fn start_anger(
    state: &mut AnimalState, target: Option<u64>, game_time: i64, rng: &mut Rng,
) -> PassiveEvent {
    let ticks = anger_duration(rng);
    state.anger = ticks;
    // Saturating: a corrupt i64::MAX game time must not wrap
    // the end negative (`anger_left` would read it as expired
    // while `state.anger` still counts down).
    state.anger_end = game_time.saturating_add(i64::from(ticks));
    state.angry_at = target;
    PassiveEvent::AngerStarted { target, ticks }
}

/// `NeutralMob.stopBeingAngry`.
pub fn stop_anger(state: &mut AnimalState) {
    state.anger = 0;
    state.anger_end = -1;
    state.angry_at = None;
}

/// `anger_left`: anger remaining from the saved absolute end time.
pub fn anger_left(anger_end: i64, game_time: i64) -> i32 {
    if anger_end <= 0 { return 0; }
    anger_end.saturating_sub(game_time)
        .clamp(0, i64::from(i32::MAX)) as i32
}

/// One anger tick: countdown; expiry clears the target. Forgives a
/// dead/creative player target (bee/wolf/polar `forgive_dead_player`).
pub fn tick_anger(
    state: &mut AnimalState,
    target_alive_and_valid: bool,
    events: &mut Vec<PassiveEvent>,
) {
    if state.anger <= 0 { return; }
    if state.angry_at.is_some() && !target_alive_and_valid {
        stop_anger(state);
        events.push(PassiveEvent::AngerStopped);
        events.push(PassiveEvent::SetTarget(None));
        return;
    }
    state.anger -= 1;
    if state.anger <= 0 {
        stop_anger(state);
        events.push(PassiveEvent::AngerStopped);
        events.push(PassiveEvent::SetTarget(None));
    }
}

/// `NeutralMob.isAngryAt(player)` incl. universal-anger rule.
pub fn angry_at_player(state: &AnimalState, player: u64, universal_anger: bool) -> bool {
    state.angry_at == Some(player)
        || (universal_anger && state.anger > 0 && state.angry_at.is_none())
}

/// Hurt-by alert: pack species alert same-species neighbours within
/// range (wolf 16? vanilla alert box 32, bee 16, panda/llama alert
/// own kind). Returns neighbour ids to anger at the attacker.
pub fn alert_neighbours(
    snap: &Snapshot, neighbours: &[Neighbour], _attacker: u64,
) -> Vec<u64> {
    let range = match snap.species {
        Species::Wolf | Species::Bee | Species::Panda | Species::Llama
        | Species::TraderLlama | Species::PolarBear => 32.0,
        _ => return Vec::new(),
    };
    neighbours.iter()
        .filter(|n| n.alive && n.species == Some(snap.species) && n.id != snap.id
            && n.dimension == snap.dimension)
        .filter(|n| snap.pos.dist_sqr_guarded(n.pos) <= range * range)
        .filter(|n| !(snap.species == Species::Wolf && n.tame && n.owner != snap.owner))
        .map(|n| n.id)
        .collect()
}

// ---------------------------------------------------------------------------
// Generic interactions (feed / milk / shear / dye / bucket / lead)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Caller item rule: consume iff `ConsumeHeldItem` is in
/// the events, damage iff `DamageHeldItem` is, replace the
/// held item on `Milk`/`StewFromMooshroom`/`Bucketed`.
/// `Consumed` = interaction handled (stop local arms);
/// `SuccessNoConsume` = handled, held item untouched
/// except a `DamageHeldItem` event; `Pass` = run the
/// local arms (saddle/chest/ride/name-tag/…).
pub enum InteractResult {
    Pass,
    Consumed,
    SuccessNoConsume,
}

/// `Animal.mobInteract` feeding branch + species extras that are
/// not in part 4/5. `held` is the player's item id.
pub fn interact_feed(
    snap: &Snapshot,
    state: &mut AnimalState,
    player: u64,
    held: &str,
    creative: bool,
    events: &mut Vec<PassiveEvent>,
) -> InteractResult {
    // Parrot seeds are tame items only: no baby parrots
    // to grow/age-lock, no love mode, no healing. Without
    // this guard a (caller-mirrored) baby state would let
    // seeds `feed_baby` a species that has no baby form.
    if snap.species == Species::Parrot { return InteractResult::Pass; }
    if held == "minecraft:golden_dandelion" && state.is_baby() {
        if let Some(locked) = state.toggle_age_lock() {
            events.push(PassiveEvent::AgeLocked { locked });
            if !creative { events.push(PassiveEvent::ConsumeHeldItem); }
            return InteractResult::Consumed;
        }
    }
    if !snap.species.is_food(held) { return InteractResult::Pass; }
    if state.is_baby() {
        if state.feed_baby() {
            events.push(PassiveEvent::Particles { id: "minecraft:heart_particle", count: 7 });
            if !creative { events.push(PassiveEvent::ConsumeHeldItem); }
            return InteractResult::Consumed;
        }
        return InteractResult::Pass;
    }
    if state.age == 0 && state.in_love <= 0 && snap.species.def().can_breed {
        state.set_in_love(Some(player));
        events.push(PassiveEvent::LoveHearts);
        if !creative { events.push(PassiveEvent::ConsumeHeldItem); }
        return InteractResult::Consumed;
    }
    InteractResult::Pass
}

/// Small flowers a brown mooshroom accepts for suspicious
/// stew, as the canonical stored id: Horizon's
/// `FLOWER_STEW_EFFECTS` table (the same set crafting's
/// `suspicious_stew_effect` resolves) minus
/// `golden_dandelion`, which is not a Bedrock 1.21.50 item;
/// generic Bedrock `tulip` canonicalises to red tulip, as
/// in crafting. Tall flowers (sunflower, lilac, …) and
/// non-effect flowers (pink petals, flowering azalea) are
/// refused, matching vanilla's small-flower rule.
pub fn mooshroom_stew_flower(item: &str) -> Option<&'static str> {
    // Single flower-set owner: Horizon's table via
    // `flowers::canonical_stew_flower` (generic tulip folds
    // to red there); only the Bedrock-1.21.50 exclusion of
    // post-version `golden_dandelion` stays here. The old
    // hand-listed match duplicating the set is deleted.
    horizon_items::flowers::canonical_stew_flower(item)
        .filter(|f| {
            *f != horizon_items::flowers::STEW_POST_12150_FLOWER
        })
}

/// Cow/mooshroom milk, mooshroom stew, sheep shear/dye, fish bucket,
/// axolotl/tadpole bucket, iron-golem repair, snow-golem shear.
/// Returns Pass when the item does not apply (caller falls through
/// to feed/tame/ride handling).
pub fn interact_special(
    snap: &Snapshot,
    state: &mut AnimalState,
    held: &str,
    held_is_dye_color: Option<u8>,
    creative: bool,
    rng: &mut Rng,
    events: &mut Vec<PassiveEvent>,
) -> InteractResult {
    match (snap.species, held) {
        (Species::Cow, "minecraft:bucket") if !state.is_baby() => {
            events.push(PassiveEvent::Milk { item: "minecraft:milk_bucket" });
            InteractResult::Consumed
        }
        (Species::Mooshroom, "minecraft:bucket") if !state.is_baby() => {
            events.push(PassiveEvent::Milk { item: "minecraft:milk_bucket" });
            InteractResult::Consumed
        }
        (Species::Mooshroom, "minecraft:bowl") if !state.is_baby() => {
            // Suspicious only from a flower actually fed to
            // this brown mooshroom (variant 1) and stored;
            // brown alone used to mint suspicious stew with
            // no flower ever eaten. Taking the stew clears
            // the store, and a corrupt store on a red
            // mooshroom reads plain and is dropped.
            let flower = if state.variant == 1 {
                state.stew_flower.take()
            } else {
                state.stew_flower = None;
                None
            };
            events.push(PassiveEvent::StewFromMooshroom {
                suspicious: flower.is_some(), flower,
            });
            InteractResult::Consumed
        }
        // Feeding a stew flower to an adult brown mooshroom
        // stores it for the next bowl (vanilla: one flower,
        // a second is refused unconsumed; red mooshrooms
        // and babies take no flower here).
        (Species::Mooshroom, _) if state.variant == 1
            && !state.is_baby() && state.stew_flower.is_none()
            && mooshroom_stew_flower(held).is_some() => {
            state.stew_flower =
                mooshroom_stew_flower(held).map(str::to_owned);
            events.push(PassiveEvent::Particles {
                id: "minecraft:effect_particle", count: 4,
            });
            if !creative { events.push(PassiveEvent::ConsumeHeldItem); }
            InteractResult::Consumed
        }
        (Species::Mooshroom, _) if crate::inventory::items::item_can_perform(held, "shears_harvest") && !state.is_baby() => {
            state.stew_flower = None; // cow carries no stew flower
            // Shearing a mooshroom turns it into a cow + 5 mushrooms;
            // coordinator swaps species, we emit the drops.
            for _ in 0..5 {
                events.push(PassiveEvent::SpawnItem {
                    item: if state.variant == 1 { "minecraft:brown_mushroom" } else { "minecraft:red_mushroom" }.into(),
                    count: 1, pos: snap.pos, velocity: Vec3::ZERO, pickup_delay: 0,
                });
            }
            events.push(PassiveEvent::Sound { id: "minecraft:entity.mooshroom.shear", volume: 1.0, pitch: 1.0 });
            if !creative { events.push(PassiveEvent::DamageHeldItem); }
            InteractResult::SuccessNoConsume
        }
        (Species::Sheep, _) if crate::inventory::items::item_can_perform(held, "shears_harvest") && !state.sheared && !state.is_baby() => {
            state.sheared = true;
            let count = 1 + rng.next_int(3);
            events.push(PassiveEvent::ShearWool { color: state.wool_color, count });
            events.push(PassiveEvent::Sound { id: "minecraft:entity.sheep.shear", volume: 1.0, pitch: 1.0 });
            if !creative { events.push(PassiveEvent::DamageHeldItem); }
            InteractResult::SuccessNoConsume
        }
        // Dye colours are 0..=15; a corrupt caller value
        // must not persist (wool_item would read it black,
        // saved_sheep_color would reload it white) or
        // consume the dye.
        (Species::Sheep, _) if held_is_dye_color
            .is_some_and(|c| c < 16) && !state.sheared => {
            let color = held_is_dye_color.unwrap();
            if color == state.wool_color { return InteractResult::Pass; }
            state.wool_color = color;
            if !creative { events.push(PassiveEvent::ConsumeHeldItem); }
            InteractResult::Consumed
        }
        (Species::SnowGolem, _) if crate::inventory::items::item_can_perform(held, "shears_harvest") && state.variant == 0 => {
            state.variant = 1; // pumpkin removed
            events.push(PassiveEvent::SpawnItem {
                item: "minecraft:carved_pumpkin".into(), count: 1,
                pos: snap.pos, velocity: Vec3::ZERO, pickup_delay: 0,
            });
            if !creative { events.push(PassiveEvent::DamageHeldItem); }
            InteractResult::SuccessNoConsume
        }
        (Species::IronGolem, "minecraft:iron_ingot") if snap.health < snap.max_health => {
            events.push(PassiveEvent::Heal {
                amount: IRON_GOLEM_REPAIR.min(snap.max_health - snap.health),
            });
            events.push(PassiveEvent::Particles { id: "minecraft:heart_particle", count: 7 });
            if !creative { events.push(PassiveEvent::ConsumeHeldItem); }
            InteractResult::Consumed
        }
        (Species::Cod | Species::Salmon | Species::TropicalFish
            | Species::Pufferfish | Species::Axolotl | Species::Tadpole,
            "minecraft:water_bucket") => {
            let item = match snap.species {
                Species::Cod => "minecraft:cod_bucket",
                Species::Salmon => "minecraft:salmon_bucket",
                Species::TropicalFish => "minecraft:tropical_fish_bucket",
                Species::Pufferfish => "minecraft:pufferfish_bucket",
                Species::Axolotl => "minecraft:axolotl_bucket",
                _ => "minecraft:tadpole_bucket",
            };
            events.push(PassiveEvent::Bucketed { item });
            InteractResult::Consumed
        }
        _ => InteractResult::Pass,
    }
}
/// Iron ingot repair amount for iron golems.
pub const IRON_GOLEM_REPAIR: f32 = 25.0;

/// Lead attach eligibility (`Mob.canBeLeashed`, Horizon
/// `mobs::leash::can_be_leashed`): passive/neutral animals
/// yes, babies yes, allay YES (sneak-lead; non-sneak lead
/// is its filter item, see `interact_passive`), and so are
/// iron/snow golems, squid/glow squid and dolphin. The
/// only facade species that refuse a lead are bat, panda,
/// turtle, the four fish (cod/salmon/tropical fish/
/// pufferfish) and tadpole. Already-leashed/riding = no,
/// and an angry wolf refuses a lead (Horizon wolf leash
/// rule; `snap.angry` is caller-fed, see [`Snapshot`]).
/// Wolf-only: anger on any other facade species does not
/// block the lead. (Villager/wandering trader also
/// refuse, but they are not facade species.)
pub fn can_be_leashed(snap: &Snapshot) -> bool {
    if snap.leashed || snap.riding { return false; }
    if snap.species == Species::Wolf && snap.angry {
        return false;
    }
    !matches!(snap.species,
        Species::Bat | Species::Panda | Species::Turtle
        | Species::Cod | Species::Salmon | Species::TropicalFish
        | Species::Pufferfish | Species::Tadpole)
}

/// Species whose empty-hand right-click mounts (or opens
/// the mount path) instead of detaching a lead: the
/// horse family + camel + llama/trader-llama (temper-taming,
/// even though llama `SpeciesDef.rideable` is false).
/// Pig/strider are NOT blocked: their mount is saddle-gated
/// (a local `entities` arm, and `Snapshot` carries no
/// saddle state), so an empty-hand holder click on them
/// detaches the lead like any other passive mob — copying
/// `entities::is_rideable` wholesale here made a leashed
/// pig undetachable.
pub fn leash_detach_blocked_by_mount(species: Species) -> bool {
    matches!(species,
        Species::Horse | Species::Donkey | Species::Mule
        | Species::SkeletonHorse | Species::ZombieHorse
        | Species::Camel
        | Species::Llama | Species::TraderLlama)
}

/// Lead detach decision (single owner; `interact_passive`
/// is the only caller path): empty hand, the holder
/// themself, not the pet owner (owner click = sit toggle),
/// not rideable (click = mount). A pending-UUID holder
/// (`holder = None` while `snap.leashed`) never detaches:
/// the saved holder is not this player until
/// `horizon_gameplay::leads::saved_leash` resolves it.
pub fn can_detach_leash(
    snap: &Snapshot, holder: Option<u64>, player: u64, held: &str,
) -> bool {
    held.is_empty()
        && snap.leashed
        && holder == Some(player)
        && snap.owner != Some(player)
        && !leash_detach_blocked_by_mount(snap.species)
}

// Saved-leash holder resolution lives in ONE place:
// `horizon_gameplay::leads::saved_leash` (gameplay leads.rs; preserves the
// pending UUID/knot across saves). The duplicate that used
// to live here collapsed a pending UUID to a unit `Player`
// and had zero callers — deleted. `entities`/persistence
// owe the load/save call; attach eligibility is
// [`can_be_leashed`] above, exercised by [`interact_passive`].

/// Despawn rule for passive animals: named/tame/leashed/persistent
/// never despawn; wild passive animals are persistent in vanilla
/// (they do not despawn), water-ambient fish despawn beyond 64.
pub fn should_despawn(snap: &Snapshot, persistent: bool, nearest_player_dist: f64) -> bool {
    if persistent || snap.tame || snap.leashed { return false; }
    match snap.species.def().temperament {
        Temperament::WaterAmbient => nearest_player_dist > 64.0,
        Temperament::Water => nearest_player_dist > 64.0
            && snap.species != Species::Dolphin,
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Farm specifics (farm.rs, rabbit.rs, sheep_dye.rs)
// ---------------------------------------------------------------------------

/// Chicken egg timer init/reset: 6000 + nextInt(6000) (farm.rs).
pub fn chicken_egg_reset(rng: &mut Rng) -> i32 { 6000 + rng.next_int(6000) }

/// `Chicken.aiStep` egg laying: adult, not a jockey; pitch draw
/// then timer reset (sound only follows an actual drop).
pub fn chicken_egg_tick(
    state: &mut AnimalState, alive: bool, jockey: bool, rng: &mut Rng,
    events: &mut Vec<PassiveEvent>,
) {
    if !alive || state.is_baby() || jockey { return; }
    state.egg_time = state.egg_time.saturating_sub(1);
    if state.egg_time <= 0 {
        let pitch = (rng.next_f32() - rng.next_f32()) * 0.2 + 1.0;
        events.push(PassiveEvent::LayEgg { pitch });
        state.egg_time = chicken_egg_reset(rng);
    }
}

/// Chicken slow-fall: airborne falling velocity *= 0.6 (farm.rs).
pub fn chicken_fall_velocity(velocity_y: f64, on_ground: bool) -> f64 {
    if !on_ground && velocity_y < 0.0 { velocity_y * 0.6 } else { velocity_y }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FlapState {
    pub flap: f32,
    pub flap_o: f32,
    pub flap_speed: f32,
    pub flap_speed_o: f32,
    pub flapping: f32,
}
/// `Chicken.aiStep` wing flap (farm.rs chicken_flap, exact math).
pub fn chicken_flap(f: &mut FlapState, on_ground: bool) {
    f.flap_o = f.flap;
    f.flap_speed_o = f.flap_speed;
    f.flap_speed = (f.flap_speed + if on_ground { -1.0 } else { 4.0 } * 0.3).clamp(0.0, 1.0);
    if !on_ground && f.flapping < 1.0 { f.flapping = 1.0; }
    f.flapping *= 0.9;
    f.flap += f.flapping * 2.0;
}

/// Farm climate variant (farm.rs Climate, biome tags).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Climate {
    #[default]
    Temperate,
    Warm,
    Cold,
}
/// `SheepColorSpawnRules`: weighted 100-list, common colour rolls
/// pink 1/500 (farm.rs sheep_color, exact table).
/// Dye ids: white 0, pink 6, gray 7, light gray 8, brown 12, black 15.
pub fn sheep_color(climate: Climate, rng: &mut Rng) -> u8 {
    let (list, common): ([(u8, i32); 4], u8) = match climate {
        Climate::Temperate => ([(15, 5), (7, 5), (8, 5), (12, 3)], 0),
        Climate::Warm => ([(7, 5), (8, 5), (0, 5), (15, 3)], 12),
        Climate::Cold => ([(8, 5), (7, 5), (0, 5), (12, 3)], 15),
    };
    // Same next_int(100) draw; choice via live48::weighted
    // over the list plus the 82 remainder (common/pink
    // second draw, unchanged).
    let weights = [list[0].1, list[1].1, list[2].1, list[3].1, 82];
    if let Some(at) = crate::live48::weighted::pick_index(
        &weights, rng.next_int(100))
    {
        if at < 4 { return list[at].0; }
    }
    if rng.next_int(500) < 499 { common } else { 6 }
}
/// Saved sheep colour: out-of-range byte reads white, not wrapped.
pub fn saved_sheep_color(value: Option<i64>) -> u8 {
    value
        .filter(|n| (0..16).contains(n))
        .map(|n| n as u8)
        .unwrap_or(0)
}

/// `EatBlockGoal`: sheep eats grass/tall grass, regrows wool.
/// Timer 40 ticks; eating turns grass block to dirt (coordinator
/// applies block change), baby sheep grow faster.
pub fn sheep_eat_block_tick(
    state: &mut AnimalState, block_below: &str, events: &mut Vec<PassiveEvent>,
) -> bool {
    let edible = matches!(block_below, "minecraft:grass_block"
        | "minecraft:short_grass" | "minecraft:tall_grass"
        | "minecraft:fern" | "minecraft:large_fern");
    if state.eat_block_timer > 0 {
        state.eat_block_timer -= 1;
        if state.eat_block_timer == 0 {
            // The block is re-checked at completion, not
            // only at the start 40 ticks earlier: grass
            // broken (or the sheep moved onto stone) mid-eat
            // used to regrow wool, age the baby and report
            // a finished eat of a block that is no longer
            // there. An interrupted eat just ends.
            if !edible { return false; }
            if state.sheared { state.sheared = false; }
            if state.is_baby() { state.age = (state.age + 1200).min(0); }
            events.push(PassiveEvent::Sound {
                id: "minecraft:entity.sheep.ambient", volume: 1.0, pitch: 1.0,
            });
            return true;
        }
        return false;
    }
    if edible {
        state.eat_block_timer = 40;
        return true;
    }
    false
}

/// Wool item id for a dye colour (Bedrock `<color>_wool`).
pub fn wool_item(color: u8) -> &'static str {
    match color {
        0 => "minecraft:white_wool", 1 => "minecraft:orange_wool",
        2 => "minecraft:magenta_wool", 3 => "minecraft:light_blue_wool",
        4 => "minecraft:yellow_wool", 5 => "minecraft:lime_wool",
        6 => "minecraft:pink_wool", 7 => "minecraft:gray_wool",
        8 => "minecraft:light_gray_wool", 9 => "minecraft:cyan_wool",
        10 => "minecraft:purple_wool", 11 => "minecraft:blue_wool",
        12 => "minecraft:brown_wool", 13 => "minecraft:green_wool",
        14 => "minecraft:red_wool", _ => "minecraft:black_wool",
    }
}

/// Rabbit variant (rabbit.rs): evil = 99 (killer bunny),
/// name "Toast" = 6 (see [`rabbit_variant_for_name`]).
pub const RABBIT_EVIL: u8 = 99;
/// Toast rabbit variant: a rabbit named exactly "Toast"
/// (case-sensitive) wears the Toast texture.
pub const RABBIT_TOAST: u8 = 6;
/// Pure name -> variant rule for the entities caller: apply
/// on spawn/rename, e.g.
/// `variant = rabbit_variant_with_name(variant, name.as_deref())`.
/// Only the exact name "Toast" overrides; any other name (or
/// no name) leaves the current variant untouched, so renaming
/// a Toast rabbit away does not re-roll its variant here.
pub fn rabbit_variant_for_name(name: &str) -> Option<u8> {
    (name == "Toast").then_some(RABBIT_TOAST)
}
/// [`rabbit_variant_for_name`] folded over a current variant:
/// "Toast" -> [`RABBIT_TOAST`] (6), otherwise `current`.
pub fn rabbit_variant_with_name(current: u8, name: Option<&str>) -> u8 {
    name.and_then(rabbit_variant_for_name).unwrap_or(current)
}
pub fn rabbit_variant(white_biome: bool, gold_biome: bool, rng: &mut Rng) -> u8 {
    // random_variant: snowy -> white/splotched, desert -> gold,
    // else brown/black/white/salt/pepper/gold weighted.
    if white_biome {
        if rng.next_int(100) < 80 { 1 } else { 5 }
    } else if gold_biome {
        4
    } else {
        // Same next_int(100) draw; weighted choice via
        // live48::weighted (brown/white/black/splotched/
        // salt/gold = 50/10/20/10/9/1).
        const VARIANTS: [u8; 6] = [0, 1, 2, 3, 5, 4];
        crate::live48::weighted::pick_index(
            &[50, 10, 20, 10, 9, 1], rng.next_int(100))
            .map(|at| VARIANTS[at])
            .unwrap_or(4)
    }
}
/// `RaidGardenGoal`: rabbit seeks carrot crops at max age 7,
/// eats one stage (coordinator decrements crop age).
pub fn rabbit_raid_garden(crop: &str, crop_age: i32) -> bool {
    crop == "minecraft:carrots" && crop_age >= 7
}
/// Evil rabbit is hostile: melee 1.4 + player/wolf targets.
pub fn rabbit_is_evil(variant: u8) -> bool { variant == RABBIT_EVIL }
/// Rabbit `AvoidPlayer` / `AvoidMonster` (rabbit.rs, both
/// goal priority 4 — below panic/breed/tempt, above
/// `RaidGarden` at 5): flee a player inside the copied
/// plan range (8 blocks) or a monster inside its plan
/// range (4) at the copied plan speed (2.2). Numbers are
/// read from [`goal_plan`] itself, so the plan stays the
/// single source (same pattern as [`fish_avoid_player_speed`];
/// the unranged avoid goals — ocelot, tadpole, wolf-vs-llama
/// — carry no plan range and stay unwired rather than
/// inventing one). Returns the flee speed modifier, `None`
/// out of range. The evil-rabbit gate is the tick's: an
/// evil rabbit attacks players instead of fleeing them.
pub fn rabbit_avoid_player_speed(dist: f64) -> Option<f64> {
    let spec = goal_plan(Species::Rabbit).iter()
        .find(|g| g.name == "AvoidPlayer")?;
    (dist >= 0.0 && dist < spec.param).then_some(spec.speed)
}
pub fn rabbit_avoid_monster_speed(dist: f64) -> Option<f64> {
    let spec = goal_plan(Species::Rabbit).iter()
        .find(|g| g.name == "AvoidMonster")?;
    (dist >= 0.0 && dist < spec.param).then_some(spec.speed)
}

// ---------------------------------------------------------------------------
// Aquatic (aquatic.rs, dolphin.rs, axolotl.rs, turtle.rs, frog.rs)
// ---------------------------------------------------------------------------

/// Fish schooling (aquatic.rs): cod/tropical school max 8,
/// salmon 5; a fish can be followed while school size < max-1.
pub fn max_school_size(species: Species) -> usize {
    match species {
        Species::Salmon => 5,
        Species::Cod | Species::TropicalFish => 8,
        _ => 0,
    }
}
pub fn can_be_followed(species: Species, school_size: usize) -> bool {
    let max = max_school_size(species);
    max > 0 && school_size < max - 1
}
pub fn is_schooling_fish(species: Species) -> bool { max_school_size(species) > 0 }

/// Fish `AvoidPlayer` (aquatic.rs, goal priority 2 — above
/// schooling at 4, below panic at 0): cod/salmon/tropical/
/// pufferfish flee a player inside the copied plan range
/// (8 blocks) at the copied plan speed (1.6). Numbers are
/// read from [`goal_plan`] itself, so the plan stays the
/// single source; species whose plan carries no ranged
/// `AvoidPlayer` (tadpole's is unranged) never flee here.
/// Returns the flee speed modifier, `None` out of range.
pub fn fish_avoid_player_speed(species: Species, dist: f64) -> Option<f64> {
    if !matches!(species, Species::Cod | Species::Salmon
        | Species::TropicalFish | Species::Pufferfish)
    {
        return None;
    }
    let spec = goal_plan(species).iter()
        .find(|g| g.name == "AvoidPlayer")?;
    (dist >= 0.0 && dist < spec.param).then_some(spec.speed)
}

/// Fish/tadpole air capacity (aquatic.rs); also the spawn
/// seed, see [`initial_air`].
pub const FISH_MAX_AIR: i32 = 300;

/// Air a fresh facade state starts with, per species. The
/// species tick treats `air == 0` as already suffocating /
/// needing breath (dolphin `needs_air` sticks true in water,
/// fish/axolotl suffocate after 20 ticks out of water
/// instead of capacity + 20), so every spawn constructor
/// must seed this — `entities::Mob::new` already does
/// (2400/6000/300); the facade constructors now match it
/// instead of relying on that caller-side seeding.
pub fn initial_air(species: Species) -> i32 {
    match species {
        Species::Dolphin => DOLPHIN_MAX_AIR,
        Species::Axolotl => AXOLOTL_MAX_AIR,
        Species::Cod | Species::Salmon | Species::TropicalFish
        | Species::Pufferfish | Species::Tadpole => FISH_MAX_AIR,
        _ => 0,
    }
}

/// Fish out of water flop + suffocation timer; from-bucket fish
/// and tadpoles do not despawn (aquatic.rs).
pub fn fish_air_tick(air: &mut i32, in_water: bool) -> bool {
    if in_water {
        *air = FISH_MAX_AIR;
        false
    } else {
        *air = air.saturating_sub(1);
        *air <= -20 // damage every 20 ticks past empty (caller resets to 0)
    }
}

/// Pufferfish puff state 0/1/2 by nearest threatening entity
/// distance (aquatic.rs PufferfishPuff): <2 full, <3 half.
pub fn pufferfish_puff(nearest_threat_dist: Option<f64>) -> u8 {
    match nearest_threat_dist {
        Some(d) if (0.0..2.0).contains(&d) => 2,
        Some(d) if (0.0..3.0).contains(&d) => 1,
        _ => 0,
    }
}
/// Touching a puffed pufferfish: poison + damage by puff level.
pub fn pufferfish_touch(puff: u8) -> Option<(f32, i32)> {
    match puff {
        1 => Some((1.0, 60)),
        2 => Some((2.0, 100)),
        _ => None,
    }
}

/// Squid ink: hurt squid squirts ink + darts away; glow squid
/// glows and drops glow ink (aquatic.rs). Cooldown 100 ticks.
pub fn squid_ink(species: Species, cooldown: &mut i32, events: &mut Vec<PassiveEvent>) -> bool {
    if *cooldown > 0 { return false; }
    *cooldown = 100;
    events.push(PassiveEvent::Particles {
        id: if species == Species::GlowSquid {
            "minecraft:glow_ink_particle"
        } else {
            "minecraft:ink_particle"
        },
        count: 30,
    });
    true
}

/// Dolphin air: must breathe every 2400 ticks; moistness out of
/// water 2400 then damage (dolphin/aquatic BreathAir).
pub const DOLPHIN_MAX_AIR: i32 = 2400;
pub fn dolphin_needs_air(air: i32, in_water: bool) -> bool {
    in_water && air < 140
}
/// Dolphin's Grace: swimming player within 9 blocks of a dolphin
/// gets the effect (refreshed while close).
pub fn dolphin_grace_applies(player_swimming: bool, dist_sqr: f64) -> bool {
    player_swimming && (0.0..=81.0).contains(&dist_sqr)
}
/// Fed dolphin leads to treasure: swim-to-treasure only after
/// being fed fish and when it has a treasure target.
pub fn dolphin_treasure_ready(fed: bool, has_treasure: bool, in_water: bool) -> bool {
    fed && has_treasure && in_water
}

// Axolotl (axolotl.rs constants exact)
pub const AXOLOTL_PLAY_DEAD_TICKS: i32 = 200;
pub const AXOLOTL_HUNTING_COOLDOWN: i64 = 2400;
pub const AXOLOTL_MAX_AIR: i32 = 6000;
/// Axolotl prey: aquatic mobs except dolphin/turtle (and other
/// axolotls); hunting cooldown gates re-hunting.
pub fn axolotl_prey_eligible(prey: Species, hunting_cooldown_left: i64) -> bool {
    hunting_cooldown_left <= 0
        && matches!(prey,
            Species::Cod | Species::Salmon | Species::TropicalFish
            | Species::Pufferfish | Species::Squid | Species::GlowSquid
            | Species::Tadpole)
}
/// Hurt axolotl plays dead 200 ticks (regen + invisibility to
/// mobs) when the damage would not kill it outright in water.
pub fn axolotl_play_dead(health_after: f32, in_water: bool, rng: &mut Rng) -> bool {
    health_after > 0.0 && in_water && rng.chance(0.5)
}
/// Axolotl helping a player kill its target grants regeneration
/// and removes mining fatigue (coordinator applies effects).
pub fn axolotl_support_reward() -> (i32, bool) { (2000, true) }

// Turtle (turtle.rs)
#[derive(Clone, Debug, Default)]
pub struct TurtleState {
    pub home: Option<BlockPos>,
    pub has_egg: bool,
    pub travel_pos: Option<BlockPos>,
    pub laying: bool,
}
/// Turtle walk-target value: water preferred, home beach best.
pub fn turtle_walk_value(in_water: bool, is_home: bool, light: f32) -> f32 {
    if is_home { 10.0 } else if in_water { 5.0 + light } else { light }
}
/// Bred turtle is pregnant (`has_egg`), returns home to lay
/// 1..=4 eggs on sand (LayEgg goal, search range 16).
pub fn turtle_lay_egg_count(rng: &mut Rng) -> i32 { 1 + rng.next_int(4) }
pub fn turtle_can_lay(state: &TurtleState, block_below: &str, at_home: bool) -> bool {
    state.has_egg && at_home && block_below == "minecraft:sand"
}
/// Turtle egg hatching: random ticks at night, crack stages 0..2;
/// babies drop scute when growing up (coordinator).
pub fn turtle_egg_hatch_chance(day_time: i64) -> f64 {
    horizon_world::level::bedrock_turtle_egg_hatch_chance(day_time)
}

// Frog / tadpole (frog.rs; unmodelled goal timings deleted
// wave2: croak 60t, tongue timeout 100t, scan 20t,
// long-jump between 100..140t, goat long-jump 600..1200t)
pub const FROG_EATING_DISTANCE: f64 = 1.75;
pub const FROG_DETECTION_DISTANCE: f64 = 10.0;
/// Frog tongue prey: small slime/magma (size 1) within detection;
/// eating a magma cube drops a froglight by frog variant.
pub fn frog_can_eat(prey_is_small_slime_or_magma: bool, dist: f64) -> bool {
    prey_is_small_slime_or_magma && (0.0..=FROG_DETECTION_DISTANCE).contains(&dist)
}
pub fn froglight_for_variant(variant: u8) -> &'static str {
    match variant {
        1 => "minecraft:verdant_froglight", // cold
        2 => "minecraft:pearlescent_froglight", // warm
        _ => "minecraft:ochre_froglight",   // temperate
    }
}
/// Pregnant frog lays frogspawn on water with air above and a
/// solid block below the water (LaySpawn goal).
pub fn frog_can_lay_spawn(pregnant: bool, on_water: bool, air_above: bool) -> bool {
    pregnant && on_water && air_above
}
/// Tadpole grows into a frog after 24000 ticks (faster in warm
/// water is Bedrock-absent; slime-ball feeding speeds 10%).
pub const TADPOLE_GROW_TICKS: i32 = 24_000;
pub fn tadpole_variant_for_biome_temp(temp: f64) -> u8 {
    if temp < 0.15 { 1 } else if temp > 0.9 { 2 } else { 0 }
}

// Bat (bat.rs)
#[derive(Clone, Debug, Default)]
pub struct BatState {
    pub resting: bool,
    pub rest_cooldown: i32,
}
/// Bat rests hanging under a solid block; hurt or a player within
/// 4 blocks wakes it; rests again only after cooldown + ceiling.
pub fn bat_should_wake(state: &BatState, hurt: bool, nearest_player_dist: f64) -> bool {
    state.resting && (hurt || (0.0..4.0).contains(&nearest_player_dist))
}
pub fn bat_can_rest(state: &BatState, solid_above: bool, in_air: bool) -> bool {
    !state.resting && state.rest_cooldown <= 0 && solid_above && in_air
}
/// Random bat flight target jitter (bat.rs server_ai_step):
/// new target every ~30 ticks within a small box, biased down
/// when resting is possible.
pub fn bat_flight_target(pos: Vec3, rng: &mut Rng) -> Vec3 {
    Vec3::new(
        pos.x + (rng.next_f64() - 0.5) * 12.0,
        pos.y + (rng.next_f64() - 0.5) * 6.0,
        pos.z + (rng.next_f64() - 0.5) * 12.0,
    )
}

// ---------------------------------------------------------------------------
// Tameables (tame.rs): wolf / cat / ocelot / parrot / horse-family
// ---------------------------------------------------------------------------

/// Taming chance per attempt: wolf bone 1/3, cat fish 1/3,
/// parrot seed 0.33 — the Bedrock `minecraft:tameable`
/// probability, NOT Java's 1/10 roll (Horizon is
/// Java-shaped; harmonizing to Bedrock 1.21.50 means the
/// Bedrock value wins). Ocelot is trust, not tame (no
/// owner).
pub fn tame_chance(species: Species, item: &str) -> Option<f64> {
    match (species, item) {
        (Species::Wolf, "minecraft:bone") => Some(1.0 / 3.0),
        (Species::Cat, "minecraft:cod" | "minecraft:salmon") => Some(1.0 / 3.0),
        (Species::Parrot, s) if Species::Parrot.is_food(s) => Some(0.33),
        _ => None,
    }
}
pub fn try_tame(
    snap: &Snapshot, player: u64, item: &str, creative: bool,
    rng: &mut Rng, events: &mut Vec<PassiveEvent>,
) -> InteractResult {
    if snap.tame || snap.baby { return InteractResult::Pass; }
    let Some(chance) = tame_chance(snap.species, item) else {
        return InteractResult::Pass;
    };
    if !creative { events.push(PassiveEvent::ConsumeHeldItem); }
    if rng.chance(chance) {
        events.push(PassiveEvent::Tamed { owner: player });
        if snap.species == Species::Cat {
            events.push(PassiveEvent::CollarDyed { color: CAT_DEFAULT_COLLAR });
        }
        if snap.species == Species::Parrot {
            // A newly tamed parrot sits where it was tamed
            // (ordered-to-sit) instead of immediately
            // following / shouldering; the owner stands it
            // up with an empty-hand interact (`toggle_sit`).
            // `interact_passive` mirrors this into the
            // facade state; direct `try_tame` callers apply
            // the event like every other effect.
            events.push(PassiveEvent::SitToggled { sitting: true });
        }
        events.push(PassiveEvent::Particles { id: "minecraft:heart_particle", count: 7 });
    } else {
        events.push(PassiveEvent::TameFailed);
        events.push(PassiveEvent::Particles { id: "minecraft:smoke_particle", count: 7 });
    }
    InteractResult::Consumed
}

/// `FollowOwnerGoal`: start beyond start_dist, stop inside
/// stop_dist, teleport to owner beyond 12 blocks (wolf/cat 10/2,
/// cat stop 5, parrot 5/1 — tame.rs register values).
pub fn follow_owner_params(species: Species) -> (f64, f64) {
    match species {
        Species::Cat => (10.0, 5.0),
        Species::Parrot => (5.0, 1.0),
        _ => (10.0, 2.0),
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FollowOwnerAction {
    Stay,
    Move { speed: f64 },
    Teleport,
}
/// Stateless start decision (`FollowOwnerGoal.canUse`):
/// an idle pet starts only beyond start_dist. The old
/// version also returned Move between stop_dist and
/// start_dist, so an idle tamed wolf/cat 3 blocks from its
/// owner chased it down to stop_dist every tick and
/// start_dist was dead. Continuation until stop_dist is
/// the latch in [`follow_owner_tick_action`].
pub fn follow_owner_action(
    snap: &Snapshot, owner_pos: Vec3, owner_spectator: bool,
) -> FollowOwnerAction {
    let mut latch = false;
    follow_owner_action_latched(snap, &mut latch, owner_pos, owner_spectator)
}

/// Stateful per-tick decision (`canUse` + `canContinueToUse`):
/// starts beyond start_dist, keeps moving until stop_dist,
/// teleports beyond 12; sitting / spectator / corrupt owner
/// position clears the latch and stays.
pub fn follow_owner_tick_action(
    snap: &Snapshot, state: &mut AnimalState,
    owner_pos: Vec3, owner_spectator: bool,
) -> FollowOwnerAction {
    follow_owner_action_latched(
        snap, &mut state.following_owner, owner_pos, owner_spectator)
}

fn follow_owner_action_latched(
    snap: &Snapshot, following: &mut bool,
    owner_pos: Vec3, owner_spectator: bool,
) -> FollowOwnerAction {
    if !snap.tame || snap.sitting || owner_spectator {
        *following = false;
        return FollowOwnerAction::Stay;
    }
    let (start, stop) = follow_owner_params(snap.species);
    let d = snap.pos.dist(owner_pos);
    if !d.is_finite() {
        // NaN fell through to Move, +inf teleported: a corrupt
        // owner position must do neither.
        *following = false;
        FollowOwnerAction::Stay
    } else if d >= 12.0 {
        *following = true;
        FollowOwnerAction::Teleport
    } else if *following {
        if d <= stop {
            *following = false;
            FollowOwnerAction::Stay
        } else {
            FollowOwnerAction::Move { speed: 1.0 }
        }
    } else if d > start {
        *following = true;
        FollowOwnerAction::Move { speed: 1.0 }
    } else {
        FollowOwnerAction::Stay
    }
}

/// Sit toggle on owner right-click (empty hand / non-food).
pub fn toggle_sit(snap: &Snapshot, state: &mut AnimalState, player: u64) -> Option<PassiveEvent> {
    if !snap.tame || snap.owner != Some(player) { return None; }
    // Camel: owner empty-hand sit toggle (entities arm);
    // a ridden camel mounts/dismounts instead.
    if snap.species == Species::Camel && snap.riding {
        return None;
    }
    if !matches!(snap.species,
        Species::Wolf | Species::Cat | Species::Parrot
        | Species::Camel)
    {
        return None;
    }
    state.ordered_to_sit = !state.ordered_to_sit;
    state.sitting = state.ordered_to_sit;
    Some(PassiveEvent::SitToggled { sitting: state.sitting })
}

/// Wolf begging: player within 8 holding meat/bone, wolf not
/// sitting-away; head tilt handled by animation lane.
pub fn wolf_begging(snap: &Snapshot, neighbours: &[Neighbour]) -> bool {
    // Held-item gate first: this runs every tick for every
    // wolf, and the old order computed a squared distance
    // for every player neighbour even when they held
    // nothing (or nothing a wolf begs for).
    snap.species == Species::Wolf && neighbours.iter().any(|n| {
        n.is_player && n.alive && n.dimension == snap.dimension
            && n.holding.as_deref().is_some_and(|i| {
                i == "minecraft:bone" || Species::Wolf.is_food(i)
            })
            && snap.pos.dist_sqr_guarded(n.pos) <= 64.0
    })
}
/// Wild wolf prey (tame.rs NearestSheepRabbitFox + skeleton);
/// tamed wolf only attacks owner targets / hurt-by.
pub fn wolf_prey(snap: &Snapshot, prey: Species) -> bool {
    !snap.tame && matches!(prey, Species::Sheep | Species::Rabbit | Species::Fox)
}
/// Wolf armour (wolf.rs): absorbs damage until durability spent,
/// cracked stages by remaining fraction.
pub fn wolf_armor_stage(durability_frac: f32) -> u8 {
    if durability_frac > 0.66 { 0 } else if durability_frac > 0.33 { 1 }
    else if durability_frac > 0.0 { 2 } else { 3 }
}
/// Cat/ocelot scare radii differ by target in Bedrock 1.21.50:
/// creepers keep 6 blocks away, phantoms keep 16. Use the
/// target-specific helpers; a single combined radius was wrong
/// for creepers and has been removed.
pub fn cat_creeper_avoid_range(species: Species) -> f64 {
    if matches!(species, Species::Cat | Species::Ocelot) { 6.0 } else { 0.0 }
}
pub fn cat_phantom_avoid_range(species: Species) -> f64 {
    if matches!(species, Species::Cat | Species::Ocelot) { 16.0 } else { 0.0 }
}
/// Cat morning gift: slept with owner, cat nearby & not sitting,
/// 70% chance from the gift table (tame.rs CatRelaxOnOwner).
pub const CAT_GIFTS: &[(&str, i32)] = &[
    ("minecraft:rabbit_foot", 1), ("minecraft:rabbit_hide", 1),
    ("minecraft:chicken", 1), ("minecraft:feather", 1),
    ("minecraft:rotten_flesh", 1), ("minecraft:string", 1),
    ("minecraft:phantom_membrane", 1),
];
pub fn cat_gift(rng: &mut Rng) -> Option<&'static str> {
    if !rng.chance(0.7) { return None; }
    // Weighted pick over CAT_GIFTS (all weights 1 today, so this
    // is uniform; the weights must not be silently ignored if
    // the table ever gains unequal ones).
    let total: i32 = CAT_GIFTS.iter().map(|g| g.1.max(0)).sum();
    if total <= 0 { return None; }
    // Same next_int draw; choice via live48::weighted
    // (vendored Horizon WeightedList), last-entry fallback.
    let roll = rng.next_int(total);
    crate::live48::weighted::pick_index_with(
        CAT_GIFTS.len(), |i| CAT_GIFTS[i].1.max(0), roll)
        .map(|at| CAT_GIFTS[at].0)
        .or_else(|| CAT_GIFTS.last().map(|g| g.0))
}
/// Parrot: a cookie is lethal — Bedrock models it as
/// `minecraft:healable` with `force_use: true` (full
/// health does not save it), heal_amount 0 and a
/// `fatal_poison` effect (amplifier 0, duration 1000),
/// filtered to `is_riding != true`, so a shoulder-riding
/// parrot cannot be cookie-fed. The facade has no
/// self-effect event (adding one would break the
/// exhaustive `PassiveEvent` consumer in `entities`), so
/// [`interact_passive`] emits `Die` for the eventual
/// death; the poison timing/particles stay caller-side
/// until that consumer grows an arm. Shoulder riding
/// when the owner walks into it; imitates nearby hostile
/// sounds (parrot.rs table is animation/sound lane —
/// species list kept here).
pub fn parrot_cookie_kills(item: &str) -> bool { item == "minecraft:cookie" }
pub fn parrot_can_shoulder(snap: &Snapshot, owner_on_ground: bool, owner_in_water: bool) -> bool {
    snap.tame && !snap.sitting && owner_on_ground && !owner_in_water
}

// Horse-family temper (equine.rs / llama.rs MAX_TEMPER 30)
pub const HORSE_MAX_TEMPER: i32 = 100;
pub const LLAMA_MAX_TEMPER: i32 = 30;
/// `modifyTemper`: saturating add then clamp 0..=max (a
/// wrapping add turned a near-i32::MAX temper negative and
/// clamped it to 0, the opposite of the intended cap); a
/// failed taming mount adds 5 temper (equine.rs).
pub fn modify_temper(temper: i32, amount: i32, max: i32) -> i32 {
    temper.saturating_add(amount).clamp(0, max.max(0))
}
pub fn mount_tame_roll(temper: i32, max: i32, rng: &mut Rng) -> bool {
    max > 0 && rng.next_int(max) < temper
}
/// Horse jump strength / speed / health ranges (equine finalize):
/// health 15..30, speed 0.1125..0.3375, jump 0.4..1.0 (triangular).
pub fn horse_attribute(rng: &mut Rng, lo: f64, hi: f64) -> f64 {
    let t = (rng.next_f64() + rng.next_f64() + rng.next_f64()) / 3.0;
    lo + t * (hi - lo)
}
/// Llama strength 1..5 (weighted), chest columns = strength*3.
pub fn llama_strength(rng: &mut Rng) -> i32 {
    // Same next_int(100) draw; weighted choice via
    // live48::weighted (54/26/14/5/1).
    crate::live48::weighted::pick_index(
        &[54, 26, 14, 5, 1], rng.next_int(100))
        .map(|at| at as i32 + 1)
        .unwrap_or(5)
}
pub fn llama_inventory_columns(strength: i32) -> i32 { strength.clamp(1, 5) * 3 }
/// Llama variants (llama.rs VARIANTS).
pub const LLAMA_VARIANTS: [&str; 4] = ["creamy", "white", "brown", "gray"];
/// Caravan: follow the llama ahead within limit 8 (caravan.rs),
/// speed 2.1, break off beyond 16 blocks.
pub const CARAVAN_LIMIT: i32 = 8;
pub fn caravan_can_join(chain_length: i32, dist_to_head: f64) -> bool {
    (0..CARAVAN_LIMIT).contains(&chain_length) && (0.0..=16.0).contains(&dist_to_head)
}
/// Llama spit: ranged 20, cooldown 40 ticks, 1 damage, only at
/// its anger target / illagers / wolves that hurt it.
pub const LLAMA_SPIT_COOLDOWN: i32 = 40;
pub fn llama_can_spit(dist: f64, cooldown: i32, has_target: bool) -> bool {
    has_target && cooldown <= 0 && (0.0..=20.0).contains(&dist)
}

// ---------------------------------------------------------------------------
// Bee (bee.rs)
// ---------------------------------------------------------------------------

// (bee roll flag 2 unmodelled, deleted wave2)
pub const BEE_FLAG_HAS_STUNG: u8 = 4;
pub const BEE_FLAG_HAS_NECTAR: u8 = 8;
#[derive(Clone, Debug, Default)]
pub struct BeeState {
    pub flags: u8,
    pub hive: Option<BlockPos>,
    pub flower: Option<BlockPos>,
    pub stay_out_of_hive: i32,
    pub pollinate_ticks: i32,
    pub crops_grown: i32,
    pub anger: i32,
    pub angry_at: Option<u64>,
    pub hive_cooldown: i32,
    pub flower_cooldown: i32,
}
impl BeeState {
    pub fn has_nectar(&self) -> bool { self.flags & BEE_FLAG_HAS_NECTAR != 0 }
    pub fn has_stung(&self) -> bool { self.flags & BEE_FLAG_HAS_STUNG != 0 }
    pub fn set_nectar(&mut self, on: bool) {
        if on { self.flags |= BEE_FLAG_HAS_NECTAR; } else { self.flags &= !BEE_FLAG_HAS_NECTAR; }
    }
    pub fn set_stung(&mut self, on: bool) {
        if on { self.flags |= BEE_FLAG_HAS_STUNG; } else { self.flags &= !BEE_FLAG_HAS_STUNG; }
    }
}
/// Bees stay in hive at night / rain (bee.rs bees_stay_in_hive:
/// day_time in 12542..23460 or raining/thundering).
pub fn bees_stay_in_hive(day_time: i64, raining: bool) -> bool {
    raining || (12542..23460).contains(&day_time.rem_euclid(24000))
}
/// Pollinate: hover at flower 400 ticks, then has nectar; on the
/// way home grows up to 10 crops (GrowCrop goal).
pub const BEE_POLLINATE_TICKS: i32 = 400;
pub const BEE_MAX_CROPS_GROWN: i32 = 10;
pub fn bee_pollinate_tick(state: &mut BeeState, at_flower: bool) -> bool {
    if state.has_nectar() || !at_flower {
        state.pollinate_ticks = 0;
        return false;
    }
    state.pollinate_ticks = state.pollinate_ticks.saturating_add(1);
    if state.pollinate_ticks > BEE_POLLINATE_TICKS {
        state.set_nectar(true);
        state.crops_grown = 0;
        state.pollinate_ticks = 0;
        return true;
    }
    false
}
pub fn bee_grow_crop(state: &mut BeeState, crop_below_growable: bool) -> bool {
    if state.has_nectar() && state.crops_grown < BEE_MAX_CROPS_GROWN && crop_below_growable {
        state.crops_grown += 1;
        true
    } else {
        false
    }
}
/// Enter hive: has nectar or night/rain, hive known, not in
/// stay-out countdown (400 after being forced out, bee.rs).
pub fn bee_can_enter_hive(state: &BeeState, snap: &Snapshot) -> bool {
    state.hive.is_some() && state.stay_out_of_hive <= 0
        && (state.has_nectar() || bees_stay_in_hive(snap.day_time, snap.raining))
}
/// Bee sting: once only, poison by Bedrock difficulty
/// (0 peaceful / 1 easy = 0, 2 normal = 200 ticks, 3 hard =
/// 360), bee then dies after ~50s (has_stung).
pub fn bee_sting_poison_ticks(difficulty: u8) -> i32 {
    match difficulty { 0 | 1 => 0, 2 => 200, _ => 360 }
}
pub fn bee_sting(state: &mut BeeState, target: u64, difficulty: u8, events: &mut Vec<PassiveEvent>) -> bool {
    if state.has_stung() { return false; }
    state.set_stung(true);
    events.push(PassiveEvent::Sting {
        target, poison_ticks: bee_sting_poison_ticks(difficulty),
    });
    true
}
/// Hive/ flower validation cooldowns drawn 20..40 (bee.rs
/// draw_cooldowns next_int(m, 20, 40)).
pub fn bee_validate_cooldown(rng: &mut Rng) -> i32 { rng.next_int_range(20, 40) }

// ---------------------------------------------------------------------------
// Panda (panda.rs + gameplay pandas.rs interact in part 5)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PandaGene {
    Normal, Lazy, Worried, Playful, Brown, Weak, Aggressive,
}
impl PandaGene {
    /// Inverse of [`panda_gene_id`]; `Mob.variant` for pandas.
    pub fn from_id(id: u8) -> PandaGene {
        match id {
            1 => PandaGene::Lazy, 2 => PandaGene::Worried,
            3 => PandaGene::Playful, 4 => PandaGene::Brown,
            5 => PandaGene::Weak, 6 => PandaGene::Aggressive,
            _ => PandaGene::Normal,
        }
    }
    pub fn is_recessive(self) -> bool {
        matches!(self, PandaGene::Brown | PandaGene::Weak)
    }
    /// Expressed gene: recessive only when both genes match.
    pub fn expressed(main: PandaGene, hidden: PandaGene) -> PandaGene {
        if main.is_recessive() && main != hidden {
            if hidden.is_recessive() { PandaGene::Normal } else { hidden }
        } else {
            main
        }
    }
    pub fn random(rng: &mut Rng) -> PandaGene {
        match rng.next_int(16) {
            0 => PandaGene::Lazy, 1 => PandaGene::Worried,
            2 => PandaGene::Playful, 3 => PandaGene::Brown,
            4 => PandaGene::Weak, 5 => PandaGene::Aggressive,
            _ => PandaGene::Normal,
        }
    }
    /// Child gene: one gene from each parent, 1/32 mutation.
    pub fn inherit(a: PandaGene, b: PandaGene, rng: &mut Rng) -> PandaGene {
        if rng.next_int(32) == 0 { return PandaGene::random(rng); }
        if rng.boolean() { a } else { b }
    }
}
/// Panda behaviours by gene: aggressive attacks when hurt and
/// alerts others; worried avoids players/thunder; lazy sleeps;
/// playful rolls; weak sneezes often + low health; brown is coat.
/// Per-tick sneeze chance (Bedrock 1.21.50): babies only — weak
/// babies 1/500, other babies 1/6000, adults never sneeze this way.
/// `gene` is the expressed gene.
pub fn panda_sneeze_chance(gene: PandaGene, baby: bool) -> f64 {
    if !baby {
        0.0
    } else if gene == PandaGene::Weak {
        1.0 / 500.0
    } else {
        1.0 / 6000.0
    }
}
/// Sneeze drops slime ball 1/700 for babies (coordinator roll).
pub fn panda_sneeze_slime(rng: &mut Rng) -> bool { rng.next_int(700) == 0 }
// After-sneeze startle is direct Horizon `pandas::panda_sneezed`
// in the entities tick post-phase; no local duplicate remains.

// ---------------------------------------------------------------------------
// Polar bear / goat / golems / fox trust
// ---------------------------------------------------------------------------

/// Polar bear defends cubs: adult attacks player within 16 when a
/// cub is near; cubs panic instead (polar_bear.rs targets).
pub fn polar_bear_hostile(adult: bool, cub_near: bool, player_dist: f64, angry: bool) -> bool {
    adult && (angry
        || (cub_near && (0.0..=16.0).contains(&player_dist)))
}
// Polar bear stand-up animation is 6 ticks (animation lane).

// Goat (goat.rs constants exact)
pub const GOAT_RAM_INTERVAL: (i32, i32) = (600, 6000);
pub const GOAT_RAM_INTERVAL_SCREAMER: (i32, i32) = (100, 300);
// (goat ram prepare 20t / prepare timeout 160t / ram
// timeout 200t / sense range 16 unmodelled, deleted wave2)
pub const GOAT_MIN_RAM_DISTANCE: i32 = 4;
pub const GOAT_MAX_RAM_DISTANCE: i32 = 7;
pub fn goat_ram_cooldown(screaming: bool, rng: &mut Rng) -> i32 {
    let (lo, hi) = if screaming { GOAT_RAM_INTERVAL_SCREAMER } else { GOAT_RAM_INTERVAL };
    rng.next_int_range(lo, hi)
}
/// Ram target: visible entity 4..7 blocks away (horizontal),
/// goat on ground, cooldown ready.
pub fn goat_can_ram(dist: f64, cooldown: i32, on_ground: bool, line_of_sight: bool) -> bool {
    cooldown <= 0 && on_ground && line_of_sight
        && dist >= GOAT_MIN_RAM_DISTANCE as f64
        && dist <= GOAT_MAX_RAM_DISTANCE as f64 + 1.0
}
/// Ram hit: knockback by screaming, damage small; hitting a log/
/// stone drops a horn (create_horn: screaming = second variant).
pub fn goat_ram_hit(screaming: bool) -> (f64, f32) {
    if screaming { (1.5, 3.0) } else { (1.0, 2.0) }
}
pub fn goat_horn_item(screaming: bool, horns_left: u8) -> Option<&'static str> {
    if horns_left == 0 { return None; }
    let _ = screaming; // variant rides in item components on Bedrock
    Some("minecraft:goat_horn")
}
/// Goat milk bucket like cow.
pub fn goat_milkable(baby: bool) -> bool { !baby }

// Iron / snow golem (golem.rs)
/// Iron golem offers a poppy to a nearby villager/player child
/// when calm; player-created golems never attack players.
pub fn iron_golem_offers_flower(angry: bool, villager_near: bool, rng: &mut Rng) -> bool {
    !angry && villager_near && rng.chance(0.01)
}
pub fn iron_golem_can_attack_player(player_created: bool, angry_at_player: bool) -> bool {
    !player_created && angry_at_player
}
/// Snow golem leaves snow trail on cold-enough blocks, melts
/// (damage) in hot biomes / rain / water, throws snowballs at
/// monsters every 20 ticks within 10 blocks.
pub const SNOW_GOLEM_THROW_COOLDOWN: i32 = 20;
pub fn snow_golem_trail(biome_temp: f64, block_below_air_or_snow: bool) -> bool {
    biome_temp < 0.8 && block_below_air_or_snow
}
pub fn snow_golem_melts(biome_temp: f64, raining_on_it: bool, in_water: bool) -> bool {
    biome_temp > 1.0 || raining_on_it || in_water
}
pub fn snow_golem_can_throw(dist: f64, cooldown: i32) -> bool {
    cooldown <= 0 && (0.0..=10.0).contains(&dist)
}

/// Fox trust: bred fox trusts the breeder (defends them, does not
/// flee); wild fox flees players within 16 unless sneaking-fed
/// trust is absent in vanilla — flee range shrinks when player
/// sneaks / holds berries (fox.rs Avoid goals).
pub fn fox_flee_range(trusted_player: bool, player_sneaking: bool) -> f64 {
    if trusted_player { 0.0 } else if player_sneaking { 8.0 } else { 16.0 }
}
/// Fox sleep: daytime, no threat, shelter/village; pounce on
/// prey in snow/grass from stalk (fox.rs StalkPrey/Pounce).
pub fn fox_can_sleep(day_time: i64, threat_near: bool) -> bool {
    !threat_near && !(12542..23460).contains(&day_time.rem_euclid(24000))
}
pub fn fox_pounce_ready(dist: f64, prey_below_or_same: bool) -> bool {
    (0.0..=4.0).contains(&dist) && prey_below_or_same
}

// ---------------------------------------------------------------------------
// Horizon-gameplay item behaviours (allays.rs / foxes.rs / pandas.rs)
// ---------------------------------------------------------------------------

/// Shared looting gate: `canPickUpLoot && mobGriefing`
/// (allays.rs / foxes.rs / pandas.rs `wants`/`may_grief`).
pub fn pickup_allowed(can_pick_up_loot: bool, mob_griefing: bool, no_ai: bool) -> bool {
    can_pick_up_loot && mob_griefing && !no_ai
}

/// Allay pocket: one stack type, room by stack limit (allays.rs
/// `room` closure; filter item is the held item).
#[derive(Clone, Debug, Default)]
pub struct AllayState {
    pub liked_player: Option<u64>,
    pub liked_noteblock: Option<BlockPos>,
    pub pocket_item: Option<String>,
    pub pocket_count: i32,
    pub pickup_cooldown: i32,
    pub dancing: bool,
    pub duplication_cooldown: i32,
}
/// Allay duplication: amethyst shard while dancing near a
/// jukebox, cooldown 6000 ticks.
pub fn allay_can_duplicate(state: &AllayState, item: &str) -> bool {
    item == "minecraft:amethyst_shard" && state.dancing
        && state.duplication_cooldown <= 0
}

/// Bedrock fox food list for eating held food (see
/// [`fox_candidate_food`]); ground pickup itself is
/// direct Horizon `foxes::tick_foxes` in `entities`.
pub fn fox_is_consumable_food(item: &str) -> bool {
    // Fox.isConsumableFood: food component + consumable. Bedrock
    // harmonization: known edible items list (subset, coordinator
    // may widen from item table).
    matches!(item,
        "minecraft:sweet_berries" | "minecraft:glow_berries" | "minecraft:apple"
        | "minecraft:carrot" | "minecraft:potato" | "minecraft:baked_potato"
        | "minecraft:beef" | "minecraft:cooked_beef" | "minecraft:porkchop"
        | "minecraft:cooked_porkchop" | "minecraft:chicken" | "minecraft:cooked_chicken"
        | "minecraft:mutton" | "minecraft:cooked_mutton" | "minecraft:rabbit"
        | "minecraft:cooked_rabbit" | "minecraft:cod" | "minecraft:cooked_cod"
        | "minecraft:salmon" | "minecraft:cooked_salmon" | "minecraft:bread"
        | "minecraft:cookie" | "minecraft:melon_slice" | "minecraft:chorus_fruit"
        | "minecraft:enchanted_golden_apple" | "minecraft:golden_apple"
        | "minecraft:golden_carrot" | "minecraft:beetroot" | "minecraft:dried_kelp"
        | "minecraft:honey_bottle" | "minecraft:pumpkin_pie" | "minecraft:mushroom_stew"
        | "minecraft:rabbit_stew" | "minecraft:beetroot_soup" | "minecraft:suspicious_stew"
        | "minecraft:rotten_flesh" | "minecraft:spider_eye" | "minecraft:poisonous_potato"
        | "minecraft:pufferfish" | "minecraft:tropical_fish")
}
/// Fox food fact, catalog-wired: the copied
/// `horizon_gameplay::foxes::fox_food` (`Fox.
/// isConsumableFood`: food + consumable components) over
/// the shared Route B catalog lent by
/// `horizon_adapter::horizon_item_catalog()`, unioned
/// with the Bedrock subset list
/// ([`fox_is_consumable_food`]), so eligibility never
/// narrows versus the Bedrock list. This is the same
/// union the `entities` bridge `FoxLevel::fox_food`
/// uses for the direct `tick_foxes` swap take, and
/// [`fox_eatable_food`] shares it for eating held food,
/// so a catalog-only food (e.g. `minecraft:milk_bucket`)
/// taken by swap is also eaten after the hold timer
/// instead of being carried forever. Ungated: the
/// former `BH_NO_HORIZON_GAMEPLAY` Bedrock-list-only
/// fallback and the facade swap-take twin
/// (`fox_held_food` intersection) were deleted with
/// the facade pickup arm. Candidate until EXBY's
/// phone test; no cargo run in this lane.
pub fn fox_candidate_food(item: &str) -> bool {
    horizon_gameplay::foxes::fox_food(
        crate::horizon_adapter::horizon_item_catalog(),
        item)
        || fox_is_consumable_food(item)
}
/// Eat-held food fact: the same union as
/// [`fox_candidate_food`] (catalog `fox_food` OR the
/// Bedrock list), deliberately NOT the catalog alone.
/// Union is what makes the widening safe / no-narrowing:
/// every item the Bedrock list ate before is still
/// eaten even if the catalog lacks it, and catalog-only
/// foods (e.g. `minecraft:milk_bucket`) are eaten too,
/// so a food the direct swap take accepts is never
/// carried forever. Non-foods stay non-foods:
/// `fox_food` requires food + consumable components,
/// so cake / stone / unknown ids are excluded
/// (test-pinned) in every build.
/// Timer and count handling are unchanged
/// ([`FOX_EAT_HELD_TICKS`], clamped decrement); the
/// `AteHeldItem` caller still owns effects/remainder, so
/// no empty bucket/bowl/bottle is returned by this path —
/// the pre-existing limit for stew/honey, now also true
/// of milk, not a vanilla claim.
pub fn fox_eatable_food(item: &str) -> bool {
    fox_candidate_food(item)
}
/// Fox eats held food once the caller has waited
/// [`FOX_EAT_HELD_TICKS`] (see `fox_eat_held_ready` below).
/// Bedrock foxes eat regardless of health — food effects apply
/// (chorus-fruit teleport, stew bowl, …) — so `health_frac` is
/// kept only for signature compatibility and does not gate this.
/// Cake is never eaten (neither the Bedrock list nor the
/// catalog calls it food; see [`fox_eatable_food`], the
/// catalog-or-Bedrock union this check uses, so no
/// previously eaten item stops being eaten).
pub fn fox_eat_held(state: &mut AnimalState, _health_frac: f32) -> Option<String> {
    let held = state.held_item.as_ref()?;
    if fox_eatable_food(held) {
        // Clamp at 0: a restored zero/negative count must not
        // underflow to -1 (saturating_sub only stops at i32::MIN).
        state.held_count = state.held_count.saturating_sub(1).max(0);
        let eaten = held.clone();
        if state.held_count <= 0 { state.held_item = None; }
        Some(eaten)
    } else {
        None
    }
}

// Dolphin pickup is direct Horizon `foxes::tick_dolphins`
// in the `entities` loot pass (whole stack, mouth empty
// only, guaranteed drop); the facade candidate core and
// arm were deleted (single owner in every build).

// Panda ground pickup/food scan is direct Horizon
// `pandas::tick_pandas` in the entities loot pass; the facade
// candidate core and arm were deleted (single owner).
// ---------------------------------------------------------------------------
// Cat spawner (cat_spawner.rs, exact numbers)
// ---------------------------------------------------------------------------

pub const CAT_SPAWN_TICK_DELAY: i32 = horizon_gameplay::cat_spawner::TICK_DELAY;
#[derive(Clone, Debug, Default)]
pub struct CatSpawner {
    pub next_tick: i32,
}
impl CatSpawner {
    /// Counts down; true when a spawn attempt is due (first tick
    /// fires, then every 1200). Delegates to the vendored
    /// `horizon_gameplay::cat_spawner::CatSpawner::due` in every build
    /// (single owner; the local fallback countdown is deleted).
    pub fn due(&mut self) -> bool {
        let mut inner = horizon_gameplay::cat_spawner::CatSpawner {
            next_tick: self.next_tick,
        };
        let due = inner.due();
        self.next_tick = inner.next_tick;
        due
    }

    /// One-call adapter wrapper ([`tick_cat_spawner`]) over
    /// the horizon-gameplay core. Production does not call
    /// this: `server.rs` `Game::tick_cat_spawner` drives the
    /// core directly with facts measured at the candidate.
    /// The scalar village/hut facts here are caller-asserted
    /// for the random candidate area — prefer the two-phase
    /// `propose` + resolve form, or the server path.
    pub fn tick(&mut self, input: &CatSpawnInput,
                rng: &mut Rng) -> Option<CatSpawn> {
        tick_cat_spawner(self, input, rng)
    }

    /// Phase 1 of the cat-spawn caller contract: advance
    /// the countdown (single owner — the server holds ONE
    /// spawner and calls this once per tick) and, when an
    /// attempt is due, propose the candidate position near
    /// a random living player. The countdown is consumed
    /// whether or not a cat spawns (no players = attempt
    /// spent). On `Some(pos)` the caller measures the
    /// world facts AT `pos` and resolves exactly once via
    /// [`resolve_cat_candidate`]; it must not re-propose
    /// or re-roll within the same attempt.
    pub fn propose(&mut self, alive_players: &[Vec3],
                   rng: &mut Rng) -> Option<BlockPos> {
        if !self.due() {
            return None;
        }
        cat_spawn_candidate(rng, alive_players)
    }
}
/// Candidate position: random living player + offset 8..31 on x
/// and z (sign draw each), chunks loaded +-10 required by caller.
/// `None` when there is no player, the player count cannot be
/// drawn from, or the picked player is corrupt/out-of-range:
/// `candidate_pos` collapses those onto its all-`i32::MAX`
/// sentinel, and proposing the sentinel would send the caller
/// to measure world facts at a position that does not exist
/// (the core's own `candidate` refuses it outright; the chunk/
/// quota gates in `resolve_cat_candidate` stay as backstop).
pub fn cat_spawn_candidate(rng: &mut Rng, alive_players: &[Vec3]) -> Option<BlockPos> {
    let bound = i32::try_from(alive_players.len()).ok()?;
    if bound == 0 { return None; }
    let p = *alive_players.get(rng.next_int(bound) as usize)?;
    let offset = |rng: &mut Rng| {
        horizon_gameplay::cat_spawner::candidate_offset(rng.next_int(24), rng.boolean())
    };
    let (x, z) = (offset(rng), offset(rng));
    let pos = horizon_gameplay::cat_spawner::candidate_pos([p.x, p.y, p.z], x, z);
    if pos.iter().any(|&v| v == i32::MAX || v == i32::MIN) {
        return None;
    }
    Some(BlockPos::new(pos[0], pos[1], pos[2]))
}
/// Bedrock 1.21.50 village cat quota: 1 cat per 4 owned (claimed)
/// beds, at most 5. (The Horizon/Java rule — >4 occupied beds
/// and <5 cats within 48 — does not apply in Bedrock and its
/// helper was removed; count beds with [`cat_occupied_beds`].)
pub fn bedrock_village_cat_quota(owned_beds: usize) -> usize {
    horizon_gameplay::cat_spawner::bedrock_village_quota(owned_beds)
}
pub fn bedrock_village_takes_cat(owned_beds: usize, cats: usize) -> bool {
    horizon_gameplay::cat_spawner::bedrock_village_takes_cat(owned_beds, cats)
}
/// Swamp-hut cat: no cat within 16, persistent, black variant.
pub fn hut_takes_cat(cats_within_16: usize) -> bool {
    horizon_gameplay::cat_spawner::hut_takes_cat_count(cats_within_16)
}
pub const CAT_BLACK_VARIANT: u8 = horizon_gameplay::cat_spawner::BLACK_VARIANT;

// ---------------------------------------------------------------------------
// Camel / armadillo / sniffer / strider (camel.rs armadillo.rs
// sniffer.rs strider.rs)
// ---------------------------------------------------------------------------

// (camel sit-down 40t / stand-up 52t pose transitions
// unmodelled, deleted wave2)
pub const CAMEL_DASH_COOLDOWN: i32 = 55;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CamelPose {
    Standing, SittingDown, Sitting, StandingUp,
}
/// Camel refuses to move while sitting/transitioning; dash only
/// when standing, ridden, cooldown ready, on ground.
pub fn camel_can_dash(pose: CamelPose, cooldown: i32, on_ground: bool) -> bool {
    pose == CamelPose::Standing && cooldown <= 0 && on_ground
}
pub fn camel_refuses_to_move(pose: CamelPose) -> bool { pose != CamelPose::Standing }
/// Camel passenger seats: two riders, second behind first.
pub fn camel_seat_offset(index: usize) -> Vec3 {
    if index == 0 { Vec3::new(0.0, 2.275, 0.0) } else { Vec3::new(0.0, 2.275, -0.9) }
}

pub const ARMADILLO_IDLE: u8 = 0;
pub const ARMADILLO_ROLLING: u8 = 1;
pub const ARMADILLO_SCARED: u8 = 2;
// (armadillo unrolling state 3 / ball-up 6000t unmodelled,
// deleted wave2; roll_state only carries idle/rolling/scared)
/// Rolled armadillo takes reduced damage (armadillo.rs
/// reduce_damage: half, min 1? vanilla: damage * 0.5).
pub fn armadillo_reduce_damage(state: u8, amount: f32) -> f32 {
    if state == ARMADILLO_SCARED || state == ARMADILLO_ROLLING {
        amount * 0.5
    } else {
        amount
    }
}
/// Armadillo rolls up when a threat (player/monster sprinting,
/// undead) is within 7, unrolls when clear; sheds scute every
/// 6000..12000 ticks (brush also yields scute).
pub fn armadillo_should_roll(threat_dist: Option<f64>, baby: bool) -> bool {
    !baby && threat_dist.is_some_and(|d| (0.0..=7.0).contains(&d))
}
pub fn armadillo_scute_interval(rng: &mut Rng) -> i32 { 6000 + rng.next_int(6000) }

pub const SNIFFER_IDLING: u8 = 0;
pub const SNIFFER_FEELING_HAPPY: u8 = 1;
// (sniffer scenting 2 / sniffing 3 / searching 4 / rising 6
// intermediate states unmodelled, deleted wave2)
pub const SNIFFER_DIGGING: u8 = 5;
/// Sniffer digs ancient seeds from dirt/grass/mud/moss; explored
/// positions remembered (sniffer.rs is_explored, caller stores).
pub fn sniffer_can_dig(block: &str) -> bool {
    matches!(block,
        "minecraft:dirt" | "minecraft:grass_block" | "minecraft:mud"
        | "minecraft:moss_block" | "minecraft:podzol" | "minecraft:coarse_dirt"
        | "minecraft:rooted_dirt" | "minecraft:muddy_mangrove_roots")
}
pub fn sniffer_seed(rng: &mut Rng) -> &'static str {
    if rng.boolean() { "minecraft:torchflower_seeds" } else { "minecraft:pitcher_pod" }
}
pub fn sniffer_can_mate_state(state: u8) -> bool {
    matches!(state, SNIFFER_IDLING | SNIFFER_FEELING_HAPPY)
}
/// Initial dig cooldown for a fresh sniffer state: the same
/// 600..=2400 roll `entities::Mob::new` seeds today, so a
/// facade-spawned sniffer does not dig on its first tick
/// (the species tick digs whenever `cooldown <= 0` on a
/// diggable block). Post-dig cooldown stays the tick's 2400.
pub fn sniffer_dig_cooldown(rng: &mut Rng) -> i32 {
    600 + rng.next_int(1801)
}

/// Strider: cold/shivering out of lava (speed halved-ish),
/// walks on lava (strider.rs suffocating vy -0.34 unmodelled).
pub fn strider_speed(base: f64, in_lava: bool, ridden_with_fungus: bool) -> f64 {
    if in_lava || ridden_with_fungus { base } else { base * 0.66 }
}
pub fn strider_shivering(in_lava: bool, raining: bool) -> bool {
    !in_lava || raining
}

/// Ambient sound interval draw shared by passive mobs:
/// nextInt(1000) < talkativeness check is caller-side; silence
/// after hurt (sniffer_silence) = 100 ticks.
pub fn ambient_sound_due(rng: &mut Rng, talkativeness: i32) -> bool {
    talkativeness > 0 && rng.next_int(1000) < talkativeness
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------


// ---------------------------------------------------------------------------
// ADOPTION API — the one per-tick entry point for entities
// ---------------------------------------------------------------------------

/// Inputs for one passive/neutral mob tick, built by
/// `entities` from `Mob` / `PlayerView` / `MobSnapshot` /
/// `ItemEntity` / `TickContext` (`age_ticks` = server tick,
/// not mob age). Two-phase item rule: `items = &[]` in the
/// parallel per-mob phase unless `TakeItem` conflicts are
/// resolved post-phase by `ItemSnapshot.index`.
pub struct PassiveTickInput<'a> {
    pub snap: &'a Snapshot,
    /// Players AND mobs, any dimension (filtered inside).
    /// Must include the owner / liked / trusted player and the
    /// anger target when they exist, or follow/anger-expiry
    /// will read them as gone.
    pub neighbours: &'a [Neighbour],
    /// Dropped items, any dimension. Not read by
    /// [`tick_passive_decision`] (ground pickup is the
    /// entities loot pass); carried for the species tick.
    pub items: &'a [ItemSnapshot],
    /// Allay filter item = `Mob.held_item`; `None` for others.
    pub held_filter: Option<&'a str>,
    /// Max stack of the filter item (item table); 64 if unsure.
    pub stack_limit: i32,
    /// Nearest tempt player's recent movement (cat/ocelot shy
    /// tempt). `PlayerView` has no velocity history today —
    /// pass `velocity length > 0.1` as a proxy until it does.
    pub player_moved_fast: bool,
    /// Panic flee-to-water spot (`panic_water_pos` with the
    /// caller's `is_water` world query; range 5, turtle 7).
    pub water_spot: Option<BlockPos>,
    /// Panic flee spot on land (caller's random-land query).
    /// If `None`, the facade flees directly away from the
    /// last attacker neighbour; with neither, goal-panic ends
    /// immediately (brain-panic waits out its duration).
    pub land_spot: Option<Vec3>,
}

impl<'a> PassiveTickInput<'a> {
    /// Adoption constructor: no items, no held filter, calm
    /// player, no panic spots; override fields as needed.
    pub fn new(snap: &'a Snapshot, neighbours: &'a [Neighbour]) -> Self {
        Self {
            snap, neighbours, items: &[], held_filter: None,
            stack_limit: 64, player_moved_fast: false,
            water_spot: None, land_spot: None,
        }
    }
}

/// One tick's decision. Apply `events` always; movement only
/// when `handled` (see [`tick_passive_species`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PassiveTickOutput {
    pub handled: bool,
    /// "panic" | "breed" | "tempt" | "follow_owner" |
    /// "follow_parent" | "flee" | "hunt" | "sit" |
    /// "fetch_item" | "deliver_item" | "stay_close" |
    /// "pick_up" | "eat_held" | "seek_food" | "sit_and_eat" |
    /// "" when not handled. Maps to `entities::Goal` per the
    /// [`tick_passive_species`].
    pub goal: &'static str,
    /// (goal position, speed modifier for `move_toward`).
    pub move_to: Option<(Vec3, f64)>,
    pub look_at: Option<Vec3>,
    pub events: Vec<PassiveEvent>,
}
impl PassiveTickOutput {
    fn finish(goal: &'static str, handled: bool, events: Vec<PassiveEvent>) -> Self {
        let mut move_to = None;
        let mut look_at = None;
        for e in &events {
            match e {
                PassiveEvent::MoveTo { pos, speed } => move_to = Some((*pos, *speed)),
                PassiveEvent::LookAt { pos } => look_at = Some(*pos),
                _ => {}
            }
        }
        Self { handled, goal, move_to, look_at, events }
    }
    fn pass(events: Vec<PassiveEvent>) -> Self { Self::finish("", false, events) }
    fn go(goal: &'static str, pos: Vec3, speed: f64, mut events: Vec<PassiveEvent>) -> Self {
        events.push(PassiveEvent::MoveTo { pos, speed });
        Self::finish(goal, true, events)
    }
    fn stay(goal: &'static str, events: Vec<PassiveEvent>) -> Self {
        Self::finish(goal, true, events)
    }
}

/// Flee spot 8 blocks directly away from `threat`. A threat
/// standing exactly on the mob has no away direction: the
/// old `length().max(1e-6)` clamp scaled a zero vector, so
/// fox/panda flee returned a `MoveTo` to the mob's own
/// position while still claiming the tick (`handled`),
/// blocking breed/tempt/follow behind a flee that never
/// moves — and goal-panic read the same coincidence as
/// "nowhere to go" and ended. Rabbit/fish avoid already
/// fell back to +x; every flee site now shares that rule.
/// A NaN length is not `< 1e-6`, so a corrupt threat
/// position still propagates NaN for `tick_panic`'s
/// finite filter instead of inventing a flee spot.
fn flee_away_pos(pos: Vec3, threat: Vec3) -> Vec3 {
    let away = pos.sub(threat);
    let len = away.length();
    if len < 1e-6 {
        pos.add(Vec3::new(8.0, 0.0, 0.0))
    } else {
        pos.add(away.scale(8.0 / len))
    }
}

/// Per-tick decision core for one passive/neutral mob — the
/// shared arbitration core, called by [`tick_passive_species`]
/// (which is the entry point `entities` should adopt).
/// Arbitration is a documented simplification of [`goal_plan`]
/// priorities, not the vanilla goal selector: age/anger
/// bookkeeping, panic, ordered sit, species item behaviour
/// (allay/fox/panda), breeding, tempt, cat hunt, follow
/// owner, follow parent; otherwise not handled (entities
/// wander/combat/float/look continue). Combat targeting,
/// melee, wandering, swimming/flying physics and block
/// interaction stay in entities.
///
/// Per species (inputs beyond the shared snapshot/neighbours;
/// outputs beyond `move_to`/`events`):
/// - Allay: fetch/deliver/stay-close are direct Horizon
///   `allays::tick_allays` in the entities loot pass; this
///   decision only counts the duplication cooldown down and
///   passes. Regen ([`allay_regen_tick`]), duplication,
///   note-block hearing and liked-player immunity are
///   caller-side (health / interact / vibration / damage
///   paths).
/// - Fox (`state.held_item`/`held_ticks`/`trusted_player`):
///   eat held food after [`FOX_EAT_HELD_TICKS`]
///   (`AteHeldItem`) and flee untrusted players
///   ([`fox_flee_range`]; a player
///   holding berries tempts instead). Prey hunting, pounce,
///   sleep and berry harvest stay caller-side
///   ([`fox_prey_priority`], [`fox_pounce_ready`],
///   [`fox_can_sleep`], [`fox_can_harvest_berries`]).
/// - Panda (`state.variant` = gene id, `items`): baby sneeze
///   roll ([`panda_sneeze_chance`]/[`panda_sneeze_slime`]:
///   sound + slime `SpawnItem`; ground bamboo/cake pickup +
///   food scan/seek is direct Horizon `pandas::tick_pandas`
///   in the entities loot pass).
///   Caller owns the eat timer: consume `held_item` when done
///   eating and the facade un-sits next tick. Breeding
///   interact path is direct Horizon in `entities`;
///   retaliation/worried-avoid
///   are combat-path cores.
/// - Cat: hunt rabbits / baby turtles within 16
///   ([`cat_prey`], speed 1.0 — `goal_plan` gives the attack
///   goal no speed), shy tempt (0.6, `player_moved_fast`
///   gate), ordered sit, follow owner. Sit-on-block, chest
///   blocking, morning gift, collar, fall-damage immunity
///   and the village/hut spawner are block/sleep/container/
///   damage/spawn-path cores, not this tick.
/// - Breeding (all `can_breed` species): partner from
///   `Neighbour.in_love` ([`can_mate_neighbour`], 8 blocks);
///   move at the plan Breed speed, within 2.5 blocks emit
///   `BreedChild` + `LoveHearts` and cool this parent down
///   (partner reset is entities' post-phase). Entering love
///   is the interact path ([`interact_feed`]).
/// - Panic: [`wants_panic`]/[`start_panic`]/[`tick_panic`]
///   at the species panic speed (brain species run
///   100..=120 ticks); burning mobs flee to `water_spot`.
///   Needs `snap.last_damage` or a direct [`start_panic`]
///   from `damage_mob` (header point 1).
/// - Tempt: [`tempt_target`]/[`tempt_move`] at the plan
///   Tempt speed, only for species whose plan has a Tempt
///   goal (wild wolves beg instead — [`wolf_begging`]).
///   Follow-parent (baby, def speed) and follow-owner
///   ([`follow_owner_action`], teleport beyond 12) close the
///   chain. Age/love/anger countdowns run here once adopted
///   — entities must not also decrement its old fields.
pub fn tick_passive_decision(
    input: &PassiveTickInput,
    state: &mut AnimalState,
    allay: Option<&mut AllayState>,
    rng: &mut Rng,
) -> PassiveTickOutput {
    let snap = input.snap;
    // Borrow, never clone: this ran per mob per tick and
    // cloned every same-dimension `Neighbour` (incl. its
    // `holding` String) plus every `ItemSnapshot` (incl. its
    // `item` String) — the items copy was not even read,
    // ground pickup being owned by the entities loot pass.
    // Dimension filtering now happens at each read site
    // below (breed/tempt/follow-parent already filter
    // inside their helpers), so cross-dimension neighbours
    // stay invisible exactly as with the cloned filter.
    let neighbours = input.neighbours;
    let mut events: Vec<PassiveEvent> = Vec::new();

    // Bookkeeping that runs even when nothing else handles.
    if state.tick_age() {
        events.push(PassiveEvent::GrowUp);
    }
    if snap.species == Species::Fox && state.held_item.is_some() {
        state.held_ticks = state.held_ticks.saturating_add(1);
    }
    if state.anger > 0 {
        // Forgive a dead or creative/spectator target
        // (`tick_anger` contract): the merged neighbour flag
        // is the same non-threat signal fish/rabbit/fox use.
        // A mob target carries the flag false, unaffected.
        let valid = state.angry_at.map_or(true, |t| {
            neighbours.iter().any(|n| {
                n.id == t && n.alive && !n.creative_or_spectator
                    && n.dimension == snap.dimension
            })
        });
        tick_anger(state, valid, &mut events);
    }
    if snap.no_ai && snap.species != Species::Allay {
        return PassiveTickOutput::pass(events);
    }

    // Panic outranks everything except bookkeeping.
    if !snap.no_ai && snap.species.def().panic_speed > 0.0 {
        if !state.panicking && wants_panic(snap, state) {
            start_panic(snap, state, rng);
        }
        if state.panicking {
            let land = input.land_spot.or_else(|| {
                let attacker = snap.last_attacker?;
                let n = neighbours.iter().find(|n| {
                    n.id == attacker && n.dimension == snap.dimension
                })?;
                Some(flee_away_pos(snap.pos, n.pos))
            });
            if tick_panic(snap, state, input.water_spot, land, &mut events) {
                return PassiveTickOutput::finish("panic", true, events);
            }
        }
    }

    // Ordered sit (tamed wolf/cat/parrot) holds position.
    if snap.sitting && snap.tame
        && matches!(snap.species, Species::Wolf | Species::Cat | Species::Parrot)
    {
        return PassiveTickOutput::stay("sit", events);
    }

    match snap.species {
        Species::Allay => {
            // Fetch/deliver/stay-close are direct Horizon
            // `allays::tick_allays` in the entities loot pass
            // (single driver); the facade arm was deleted, not
            // fallback-kept. Only the duplication cooldown
            // counts down here, and returning pass keeps the
            // generic breed/tempt/follow-owner chain (which
            // would teleport a liked allay) from claiming it;
            // movement is the loot pass walk target consumed
            // in `mob_ai_inner`.
            if let Some(ast) = allay {
                if ast.duplication_cooldown > 0 {
                    ast.duplication_cooldown -= 1;
                }
            }
            return PassiveTickOutput::pass(events);
        }
        Species::Fox => {
            if fox_eat_held_ready(state.held_item.as_deref(), state.held_ticks) {
                let frac = if snap.max_health > 0.0 {
                    snap.health / snap.max_health
                } else { 1.0 };
                if let Some(item) = fox_eat_held(state, frac) {
                    state.held_ticks = 0;
                    events.push(PassiveEvent::AteHeldItem { item });
                    return PassiveTickOutput::stay("eat_held", events);
                }
            }
            // Fox ground pickup is direct Horizon
            // `foxes::tick_foxes` in the entities loot pass
            // in every build (single driver); the facade
            // pickup arm was deleted, not fallback-kept.
            let threat = nearest_neighbour_gated(
                snap, neighbours,
                |n| n.is_player && !n.creative_or_spectator
                    && !n.holding.as_deref()
                        .is_some_and(|i| Species::Fox.is_tempt_item(i)),
                |n, d| {
                    let trusted = state.trusted_player == Some(n.id);
                    let range = fox_flee_range(trusted, n.sneaking);
                    range > 0.0 && d < range * range
                },
            );
            if let Some((n, _)) = threat {
                let pos = flee_away_pos(snap.pos, n.pos);
                return PassiveTickOutput::go(
                    "flee", pos, snap.species.def().panic_speed, events);
            }
        }
        Species::Panda => {
            if state.sitting && state.held_item.is_none() {
                state.sitting = false;
            }
            if snap.baby && rng.chance(panda_sneeze_chance(
                PandaGene::from_id(state.variant), true))
            {
                events.push(PassiveEvent::Sound {
                    id: "minecraft:entity.panda.sneeze", volume: 1.0, pitch: 1.0,
                });
                if panda_sneeze_slime(rng) {
                    events.push(PassiveEvent::SpawnItem {
                        item: "minecraft:slime_ball".into(), count: 1,
                        pos: snap.pos, velocity: Vec3::new(0.0, 0.2, 0.0),
                        pickup_delay: 10,
                    });
                }
            }
            // Ground pickup + food scan/seek: direct Horizon
            // `pandas::tick_pandas` in the entities loot pass
            // (held/sitting sync back; seek target consumed in
            // `mob_ai_inner` via brain `wanted_item`).
            if state.sitting && state.held_item.is_some() {
                return PassiveTickOutput::stay("sit_and_eat", events);
            }
        }
        _ => {}
    }

    // Breeding: seek partner, complete within 2.5 blocks.
    if state.in_love > 0 && snap.species.def().can_breed
        && mate_self_ok(snap, state)
    {
        // Self eligibility is evaluated once here, not once
        // per neighbour inside `can_mate_neighbour`; the
        // partner gate and the 8-block range are the same
        // split-out halves that function composes.
        let partner = nearest_neighbour_gated(
            snap, neighbours,
            |n| mate_neighbour_gate(snap, n),
            |_, d| d <= 64.0,
        );
        if let Some((partner, partner_dist_sqr)) = partner {
            if partner_dist_sqr <= 6.25 {
                let child = offspring_species(
                    snap.species, partner.species.expect("can_mate_neighbour"));
                events.push(PassiveEvent::BreedChild {
                    species: child,
                    partner: partner.id,
                    variant_from_parent: draws_parent_variant(child),
                });
                events.push(PassiveEvent::LoveHearts);
                state.after_breed(snap.species);
                return PassiveTickOutput::stay("breed", events);
            }
            let speed = goal_speed(snap.species, "Breed").unwrap_or(1.0);
            return PassiveTickOutput::go("breed", partner.pos, speed, events);
        }
    }

    // Tempt (only species whose plan has a Tempt goal).
    if let Some(speed) = goal_speed(snap.species, "Tempt") {
        if let Some(target) = tempt_target(snap, neighbours, input.player_moved_fast) {
            if let Some(ev) = tempt_move(snap, target, speed) {
                events.push(ev);
            }
            return PassiveTickOutput::finish("tempt", true, events);
        }
    }

    // Cat hunt (after tempt/breed, before follow).
    if snap.species == Species::Cat {
        let prey = nearest_neighbour_gated(
            snap, neighbours,
            |n| n.species.is_some_and(|s| cat_prey(s, n.baby)),
            |_, d| d <= 256.0,
        );
        if let Some((prey, _)) = prey {
            return PassiveTickOutput::go("hunt", prey.pos, 1.0, events);
        }
    }

    // Follow owner (tamed), teleport beyond 12. Stateful:
    // start beyond start_dist, continue until stop_dist.
    if snap.tame {
        if let Some(owner) = snap.owner {
            if let Some(o) = neighbours.iter()
                .find(|n| n.id == owner && n.is_player && n.alive
                    && n.dimension == snap.dimension)
            {
                match follow_owner_tick_action(
                    snap, state, o.pos, o.creative_or_spectator)
                {
                    FollowOwnerAction::Teleport => {
                        events.push(PassiveEvent::TeleportToOwner { pos: o.pos });
                        return PassiveTickOutput::stay("follow_owner", events);
                    }
                    FollowOwnerAction::Move { speed } => {
                        return PassiveTickOutput::go(
                            "follow_owner", o.pos, speed, events);
                    }
                    FollowOwnerAction::Stay => {}
                }
            } else {
                // Owner gone/dead: drop the latch so a
                // returning owner inside start_dist does
                // not resume a stale follow.
                state.following_owner = false;
            }
        } else {
            state.following_owner = false;
        }
    } else {
        state.following_owner = false;
    }

    // Follow parent (baby).
    let follow_speed = snap.species.def().follow_parent_speed;
    if follow_speed > 0.0 {
        if let Some(parent) = follow_parent_target(snap, state, neighbours) {
            return PassiveTickOutput::go(
                "follow_parent", parent.pos, follow_speed, events);
        }
    }

    PassiveTickOutput::pass(events)
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_adoption {
    use super::*;

    fn snap(species: Species) -> Snapshot {
        Snapshot {
            id: 1, dimension: 0, yaw: 0.0, species, pos: Vec3::ZERO,
            velocity: Vec3::ZERO, width: 0.9, height: 1.4,
            health: 10.0, max_health: 10.0, age_ticks: 1000,
            on_ground: true, in_water: false, in_lava: false,
            fire_ticks: 0, no_ai: false, leashed: false, riding: false,
            sitting: false, tame: false, owner: None, baby: false,
            last_damage: None, last_attacker: None, target: None,
            nav_done: true, day_time: 1000, raining: false,
            thundering: false, mob_griefing: true,
            universal_anger: false, angry: false, difficulty_peaceful: false,
        }
    }
    fn player(id: u64, pos: Vec3, holding: Option<&str>) -> Neighbour {
        Neighbour {
            id, dimension: 0, species: None, is_player: true, pos,
            baby: false, tame: false, owner: None, alive: true,
            holding: holding.map(str::to_owned), sneaking: false,
            creative_or_spectator: false, in_water: false,
            swimming: false, in_love: false,
        }
    }
    fn mob(id: u64, species: Species, pos: Vec3) -> Neighbour {
        Neighbour {
            id, dimension: 0, species: Some(species), is_player: false,
            pos, baby: false, tame: false, owner: None, alive: true,
            holding: None, sneaking: false, creative_or_spectator: false,
            in_water: false, swimming: false, in_love: false,
        }
    }
    fn item(index: usize, id: &str, pos: Vec3) -> ItemSnapshot {
        ItemSnapshot {
            index, dimension: 0, item: id.into(), count: 3, pos,
            pickup_delay: 0, alive: true, in_water: false,
            line_of_sight: true,
        }
    }
    fn input<'a>(snap: &'a Snapshot, neighbours: &'a [Neighbour],
                 items: &'a [ItemSnapshot]) -> PassiveTickInput<'a> {
        PassiveTickInput {
            snap, neighbours, items, held_filter: None, stack_limit: 64,
            player_moved_fast: false, water_spot: None, land_spot: None,
        }
    }

    #[test]
    fn panic_tempt_breed_arbitration() {
        let mut rng = Rng::new(3);
        // Panic: hurt cow flees away from attacker at plan speed.
        let mut cow = snap(Species::Cow);
        cow.last_damage = Some((DamageKind::Melee, 990));
        cow.last_attacker = Some(9);
        let neighbours = [player(9, Vec3::new(2.0, 0.0, 0.0), None)];
        let mut st = AnimalState::default();
        let out = tick_passive_decision(
            &input(&cow, &neighbours, &[]), &mut st, None, &mut rng);
        assert!(out.handled && out.goal == "panic" && st.panicking);
        let (pos, speed) = out.move_to.expect("panic move");
        assert!(pos.x < 0.0 && speed == 2.0);
        // Tempt: pig follows carrot holder, stops at 2.5.
        let pig = snap(Species::Pig);
        let neighbours = [player(9, Vec3::new(5.0, 0.0, 0.0),
                                 Some("minecraft:carrot"))];
        let mut st = AnimalState::default();
        let out = tick_passive_decision(
            &input(&pig, &neighbours, &[]), &mut st, None, &mut rng);
        assert!(out.handled && out.goal == "tempt" && out.move_to.is_some());
        // Cat shy tempt: fast-moving player does not tempt.
        let cat = snap(Species::Cat);
        let neighbours = [player(9, Vec3::new(5.0, 0.0, 0.0),
                                 Some("minecraft:cod"))];
        let mut inp = input(&cat, &neighbours, &[]);
        inp.player_moved_fast = true;
        let mut st = AnimalState::default();
        let out = tick_passive_decision(&inp, &mut st, None, &mut rng);
        assert!(!out.handled);
        // Breed: in-love cows complete, this parent cools down.
        let cow = snap(Species::Cow);
        let mut partner = mob(2, Species::Cow, Vec3::new(2.0, 0.0, 0.0));
        partner.in_love = true;
        let neighbours = [partner];
        let mut st = AnimalState::default();
        st.set_in_love(Some(9));
        let out = tick_passive_decision(
            &input(&cow, &neighbours, &[]), &mut st, None, &mut rng);
        assert!(out.handled && out.goal == "breed");
        assert!(out.events.iter().any(|e| matches!(e,
            PassiveEvent::BreedChild { partner: 2, .. })));
        assert_eq!(st.age, 6000);
        // Other dimension neighbours are invisible.
        let mut far = mob(2, Species::Cow, Vec3::new(2.0, 0.0, 0.0));
        far.in_love = true;
        far.dimension = -1;
        let neighbours = [far];
        let mut st = AnimalState::default();
        st.set_in_love(Some(9));
        let out = tick_passive_decision(
            &input(&cow, &neighbours, &[]), &mut st, None, &mut rng);
        assert!(!out.handled);
    }

    #[test]
    fn allay_fox_panda_cat_facade() {
        let mut rng = Rng::new(5);
        // Allay fetch/deliver is direct Horizon in the
        // entities loot pass (pinned there); the facade only
        // counts the duplication cooldown down and passes.
        let allay = snap(Species::Allay);
        let mut st = AnimalState::default();
        let mut ast = AllayState {
            duplication_cooldown: 5, ..AllayState::default() };
        let out = tick_passive_decision(
            &input(&allay, &[], &[]), &mut st, Some(&mut ast),
            &mut rng);
        assert!(!out.handled);
        assert_eq!(ast.duplication_cooldown, 4);
        // Fox ground pickup is direct Horizon in the
        // entities loot pass (pinned there); the facade
        // eats held food after the hold timer.
        let fox = snap(Species::Fox);
        let mut st = AnimalState::default();
        st.held_item = Some("minecraft:apple".into());
        st.held_count = 1;
        st.held_ticks = FOX_EAT_HELD_TICKS;
        let out = tick_passive_decision(
            &input(&fox, &[], &[]), &mut st, None, &mut rng);
        assert!(out.handled && out.goal == "eat_held" && st.held_item.is_none());
        // Fox flees an untrusted player, not a berry holder.
        let neighbours = [player(9, Vec3::new(4.0, 0.0, 0.0), None)];
        let mut st = AnimalState::default();
        let out = tick_passive_decision(
            &input(&fox, &neighbours, &[]), &mut st, None, &mut rng);
        assert!(out.handled && out.goal == "flee");
        let neighbours = [player(9, Vec3::new(4.0, 0.0, 0.0),
                                 Some("minecraft:sweet_berries"))];
        let mut st = AnimalState::default();
        let out = tick_passive_decision(
            &input(&fox, &neighbours, &[]), &mut st, None, &mut rng);
        assert!(out.handled && out.goal == "tempt");
        // Panda ground pickup is direct Horizon in the
        // entities loot pass (pinned there); the facade only
        // holds sit-and-eat while bamboo is held.
        let panda = snap(Species::Panda);
        let mut st = AnimalState::default();
        st.sitting = true;
        st.held_item = Some("minecraft:bamboo".into());
        let out = tick_passive_decision(
            &input(&panda, &[], &[]), &mut st, None, &mut rng);
        assert!(out.handled && out.goal == "sit_and_eat" && st.sitting);
        // Cat hunts a rabbit; idle pig passes through to wander.
        let cat = snap(Species::Cat);
        let neighbours = [mob(3, Species::Rabbit, Vec3::new(6.0, 0.0, 0.0))];
        let mut st = AnimalState::default();
        let out = tick_passive_decision(
            &input(&cat, &neighbours, &[]), &mut st, None, &mut rng);
        assert!(out.handled && out.goal == "hunt" && out.move_to.is_some());
        let pig = snap(Species::Pig);
        let mut st = AnimalState::default();
        let out = tick_passive_decision(
            &input(&pig, &[], &[]), &mut st, None, &mut rng);
        assert!(!out.handled && out.events.is_empty());
    }

    #[test]
    fn fox_food_catalog_widened_no_narrowing() {
        // No narrowing: every Bedrock-list food stays a
        // fox food fact (catalog union, every build; the
        // swap take itself is direct Horizon tick_foxes
        // over the same union in entities).
        for food in ["minecraft:sweet_berries",
                     "minecraft:glow_berries",
                     "minecraft:enchanted_golden_apple",
                     "minecraft:honey_bottle",
                     "minecraft:chorus_fruit"] {
            assert!(fox_is_consumable_food(food));
            assert!(fox_candidate_food(food), "{food}");
        }
        // Non-foods stay non-foods.
        for non_food in ["minecraft:stone", "minecraft:cake",
                         "minecraft:does_not_exist"] {
            assert!(!fox_candidate_food(non_food), "{non_food}");
        }
        // Catalog-only food: milk_bucket is food+consumable
        // in the Route B catalog but absent from the Bedrock
        // list, and counts in every build now that the
        // Bedrock-list-only fallback is deleted.
        assert!(!fox_is_consumable_food("minecraft:milk_bucket"));
        assert!(fox_candidate_food("minecraft:milk_bucket"));
    }

    #[test]
    fn fox_eat_held_catalog_widened_no_narrowing() {
        // No narrowing: every Bedrock-list food is still
        // eatable, ready at the timer, and eaten, both cfgs
        // (union, never catalog alone / intersection).
        for food in ["minecraft:apple",
                     "minecraft:sweet_berries",
                     "minecraft:glow_berries",
                     "minecraft:enchanted_golden_apple",
                     "minecraft:honey_bottle",
                     "minecraft:chorus_fruit",
                     "minecraft:mushroom_stew"] {
            assert!(fox_is_consumable_food(food));
            assert!(fox_eatable_food(food), "{food}");
            assert!(!fox_eat_held_ready(
                Some(food), FOX_EAT_HELD_TICKS - 1));
            assert!(fox_eat_held_ready(
                Some(food), FOX_EAT_HELD_TICKS));
            let mut st = AnimalState {
                held_item: Some(food.into()), held_count: 1,
                ..AnimalState::default()
            };
            assert_eq!(fox_eat_held(&mut st, 1.0).as_deref(),
                       Some(food));
            assert!(st.held_item.is_none() && st.held_count == 0);
        }
        // Non-foods never eaten, either cfg, held retained.
        for non_food in ["minecraft:cake", "minecraft:stone",
                         "minecraft:does_not_exist"] {
            assert!(!fox_eatable_food(non_food), "{non_food}");
            assert!(!fox_eat_held_ready(Some(non_food), 10_000));
            let mut st = AnimalState {
                held_item: Some(non_food.into()), held_count: 1,
                ..AnimalState::default()
            };
            assert_eq!(fox_eat_held(&mut st, 1.0), None);
            assert_eq!(st.held_item.as_deref(), Some(non_food));
        }
        assert!(!fox_eat_held_ready(None, 10_000));
        // Catalog-only food: milk_bucket is eaten in
        // every build (catalog union is ungated now).
        assert!(!fox_is_consumable_food("minecraft:milk_bucket"));
        assert!(fox_eatable_food("minecraft:milk_bucket"));
        assert!(!fox_eat_held_ready(
            Some("minecraft:milk_bucket"),
            FOX_EAT_HELD_TICKS - 1));
        assert!(fox_eat_held_ready(
                       Some("minecraft:milk_bucket"),
                       FOX_EAT_HELD_TICKS));
        let mut st = AnimalState {
            held_item: Some("minecraft:milk_bucket".into()),
            held_count: 1, ..AnimalState::default()
        };
        assert_eq!(fox_eat_held(&mut st, 1.0).as_deref(),
                   Some("minecraft:milk_bucket"));
        assert_eq!(st.held_item.as_deref(), None);
        // Ready/eat agree on every sample, and the tick eat
        // branch fires AteHeldItem for the catalog food
        // (no stranded loop).
        for sample in ["minecraft:apple", "minecraft:cake",
                       "minecraft:milk_bucket"] {
            let mut st = AnimalState {
                held_item: Some(sample.into()), held_count: 1,
                ..AnimalState::default()
            };
            assert_eq!(fox_eat_held_ready(
                           Some(sample), FOX_EAT_HELD_TICKS),
                       fox_eat_held(&mut st, 1.0).is_some(),
                       "{sample}");
        }
        let fox = snap(Species::Fox);
        let mut rng = Rng::new(13);
        let mut st = AnimalState::default();
        st.held_item = Some("minecraft:milk_bucket".into());
        st.held_count = 1;
        st.held_ticks = FOX_EAT_HELD_TICKS;
        let out = tick_passive_decision(
            &input(&fox, &[], &[]), &mut st, None, &mut rng);
        assert!(out.handled && out.goal == "eat_held"
                   && out.events.iter().any(|e| matches!(e,
                       PassiveEvent::AteHeldItem { item }
                           if item == "minecraft:milk_bucket")));
        assert_eq!(st.held_item.as_deref(), None);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    fn snap(species: Species) -> Snapshot {
        Snapshot {
            id: 1, dimension: 0, yaw: 0.0, species, pos: Vec3::ZERO, velocity: Vec3::ZERO,
            width: 0.9, height: 1.4, health: 10.0, max_health: 10.0,
            age_ticks: 1000, on_ground: true, in_water: false, in_lava: false,
            fire_ticks: 0, no_ai: false, leashed: false, riding: false,
            sitting: false, tame: false, owner: None, baby: false,
            last_damage: None, last_attacker: None, target: None,
            nav_done: true, day_time: 1000, raining: false, thundering: false,
            mob_griefing: true, universal_anger: false, angry: false,
            difficulty_peaceful: false,
        }
    }
    fn neighbour(id: u64, species: Option<Species>, pos: Vec3) -> Neighbour {
        Neighbour {
            id, dimension: 0, species, is_player: species.is_none(), pos, baby: false,
            tame: false, owner: None, alive: true, holding: None,
            sneaking: false, creative_or_spectator: false, in_water: false,
            swimming: false, in_love: false,
        }
    }
    fn item(index: usize, id: &str, pos: Vec3) -> ItemSnapshot {
        ItemSnapshot {
            index, dimension: 0, item: id.into(), count: 3, pos, pickup_delay: 0,
            alive: true, in_water: false, line_of_sight: true,
        }
    }

    #[test]
    fn roster_complete_and_named_like_mob_defs() {
        assert_eq!(Species::ALL.len(), 41);
        assert_eq!(SPECIES_DEFS.len(), 41);
        for s in Species::ALL {
            assert_eq!(Species::from_name(s.name()), Some(*s));
            assert_eq!(Species::from_name(&format!("minecraft:{}", s.name())), Some(*s));
            assert!(!goal_plan(*s).is_empty(), "{} has goals", s.name());
            let plan = goal_plan(*s);
            assert!(plan.iter().filter(|g| !g.target_goal)
                .collect::<Vec<_>>().windows(2)
                .all(|w| w[0].priority <= w[1].priority + 2),
                "{} goal priorities roughly ascending", s.name());
        }
        assert_eq!(Species::Sniffer.baby_age(), -48_000);
        assert_eq!(Species::Pig.baby_age(), -24_000);
    }

    #[test]
    fn farm_goal_priorities_match_horizon() {
        let pig = goal_plan(Species::Pig);
        assert_eq!((pig[1].name, pig[1].speed), ("Panic", 1.25));
        assert_eq!(goal_plan(Species::Cow)[1].speed, 2.0);
        assert_eq!(goal_plan(Species::Chicken)[1].speed, 1.4);
        assert!(goal_plan(Species::Sheep).iter().any(|g| g.name == "EatBlock"));
        assert!(Species::Pig.is_tempt_item("minecraft:carrot_on_a_stick"));
        assert!(Species::Bee.is_food("minecraft:poppy"));
        assert!(!Species::Bee.is_food("minecraft:wheat"));
    }

    #[test]
    fn love_breed_age_cycle() {
        let mut st = AnimalState::default();
        let mut ev = Vec::new();
        let cow = snap(Species::Cow);
        assert_eq!(interact_feed(&cow, &mut st, 7, "minecraft:wheat", false, &mut ev),
            InteractResult::Consumed);
        assert_eq!(st.in_love, 600);
        let mut partner = AnimalState::default();
        partner.set_in_love(Some(7));
        let n = neighbour(2, Some(Species::Cow), Vec3::new(3.0, 0.0, 0.0));
        assert!(can_mate(&cow, &st, &n, &partner));
        st.after_breed(Species::Cow);
        assert_eq!(st.age, 6000);
        assert!(!can_mate(&cow, &st, &n, &partner));
        assert_eq!(offspring_species(Species::Horse, Species::Donkey), Species::Mule);
        assert!(draws_parent_variant(Species::Fox));
        assert!(breed_orb_after_child(Species::Fox));
        let mut baby = AnimalState::new_baby(Species::Pig);
        assert!(baby.is_baby() && baby.feed_baby() && baby.age > -24_000);
        assert_eq!(baby.toggle_age_lock(), Some(true));
        let age = baby.age;
        baby.tick_age();
        assert_eq!(baby.age, age, "age-locked baby does not grow");
    }

    #[test]
    fn panic_goal_and_brain() {
        let mut s = snap(Species::Cow);
        s.last_damage = Some((DamageKind::Melee, 990));
        let st = AnimalState::default();
        assert!(wants_panic(&s, &st));
        s.last_damage = Some((DamageKind::Melee, 900));
        assert!(!wants_panic(&s, &st), "hurt memory is 40 ticks");
        let mut rng = Rng::new(42);
        let mut frog = snap(Species::Frog);
        frog.last_damage = Some((DamageKind::Fire, 999));
        let mut fst = AnimalState::default();
        assert!(wants_panic(&frog, &fst));
        start_panic(&frog, &mut fst, &mut rng);
        assert!(fst.panic_end_age >= 1100 && fst.panic_end_age <= 1120);
        let mut ev = Vec::new();
        assert!(tick_panic(&frog, &mut fst, None, Some(Vec3::new(5.0, 0.0, 0.0)), &mut ev));
        assert!(matches!(ev[0], PassiveEvent::MoveTo { speed, .. } if speed == 2.0));
        // Armadillo only panics from environmental causes.
        let mut arm = snap(Species::Armadillo);
        arm.last_damage = Some((DamageKind::Melee, 999));
        assert!(!wants_panic(&arm, &AnimalState::default()));
        arm.last_damage = Some((DamageKind::Lava, 999));
        assert!(wants_panic(&arm, &AnimalState::default()));
        // Water search: nearest Manhattan, wide mob needs 2x2.
        let mut cow = snap(Species::Cow);
        cow.pos = Vec3::new(0.5, 64.0, 0.5);
        let water = |p: BlockPos| p == BlockPos::new(2, 64, 0) || p == BlockPos::new(0, 64, 3);
        assert_eq!(panic_water_pos(&cow, 5, false, water), Some(BlockPos::new(2, 64, 0)));
        assert_eq!(panic_water_pos(&cow, 5, true, water), None);
    }

    #[test]
    fn anger_lifecycle() {
        let mut rng = Rng::new(7);
        let mut st = AnimalState::default();
        let ev = start_anger(&mut st, Some(9), 1000, &mut rng);
        assert!(matches!(ev, PassiveEvent::AngerStarted { ticks, .. } if (400..=780).contains(&ticks)));
        assert!(angry_at_player(&st, 9, false));
        assert_eq!(anger_left(st.anger_end, 1000), st.anger);
        let mut ev = Vec::new();
        tick_anger(&mut st, false, &mut ev);
        assert_eq!(st.anger, 0);
        assert!(ev.contains(&PassiveEvent::AngerStopped));
        assert!(persistent_anger(Species::Wolf));
        assert!(!persistent_anger(Species::Bee));
    }

    #[test]
    fn chicken_sheep_rabbit() {
        let mut rng = Rng::new(3);
        let mut st = AnimalState::default();
        st.egg_time = 1;
        let mut ev = Vec::new();
        chicken_egg_tick(&mut st, true, false, &mut rng, &mut ev);
        assert_eq!(ev.len(), 1);
        assert!((6000..12000).contains(&st.egg_time));
        assert_eq!(chicken_fall_velocity(-1.0, false), -0.6);
        let mut flap = FlapState::default();
        chicken_flap(&mut flap, false);
        assert_eq!((flap.flap_speed, flap.flapping), (1.0, 0.9));
        for climate in [Climate::Temperate, Climate::Warm, Climate::Cold] {
            let mut counts = [0; 16];
            let mut r = Rng::new(99);
            for _ in 0..10_000 { counts[sheep_color(climate, &mut r) as usize] += 1; }
            assert!(counts.iter().sum::<i32>() == 10_000);
            assert!(counts[6] < 40, "pink is ~1/500 of the 82% common branch");
        }
        assert_eq!(saved_sheep_color(Some(99)), 0);
        assert_eq!(wool_item(6), "minecraft:pink_wool");
        assert!(rabbit_raid_garden("minecraft:carrots", 7));
        assert!(rabbit_is_evil(99));
        // plan-1991: baby rabbit draws a parent's variant.
        assert!(draws_parent_variant(Species::Rabbit));
        let mut pa = PassiveFacadeState::default();
        pa.animal.variant = RABBIT_TOAST;
        let mut pb = PassiveFacadeState::default();
        pb.animal.variant = 2; // black
        for seed in 0..32 {
            let mut r = Rng::new(seed);
            let kit = PassiveFacadeState::child(
                Species::Rabbit, &pa, &pb, &mut r);
            assert!(kit.animal.is_baby());
            assert!(matches!(kit.animal.variant, RABBIT_TOAST | 2),
                "kit variant {} is neither parent's", kit.animal.variant);
        }
        // Toast name rule: exact "Toast" -> variant 6 only.
        assert_eq!(RABBIT_TOAST, 6);
        assert_eq!(rabbit_variant_for_name("Toast"), Some(6));
        assert_eq!(rabbit_variant_for_name("toast"), None);
        assert_eq!(rabbit_variant_for_name("Toast "), None);
        assert_eq!(rabbit_variant_for_name(""), None);
        assert_eq!(rabbit_variant_with_name(0, Some("Toast")), 6);
        assert_eq!(rabbit_variant_with_name(RABBIT_EVIL, Some("Toast")), 6);
        assert_eq!(rabbit_variant_with_name(3, Some("Bunny")), 3);
        assert_eq!(rabbit_variant_with_name(3, None), 3);
    }

    #[test]
    fn aquatic_rules() {
        assert_eq!(max_school_size(Species::Cod), 8);
        assert_eq!(max_school_size(Species::Salmon), 5);
        assert!(can_be_followed(Species::Cod, 6));
        assert!(!can_be_followed(Species::Cod, 7));
        assert_eq!(pufferfish_puff(Some(1.5)), 2);
        assert_eq!(pufferfish_touch(2), Some((2.0, 100)));
        assert!(dolphin_grace_applies(true, 81.0));
        assert!(!dolphin_grace_applies(false, 1.0));
        assert!(axolotl_prey_eligible(Species::Squid, 0));
        assert!(!axolotl_prey_eligible(Species::Dolphin, 0));
        assert!(!axolotl_prey_eligible(Species::Cod, 10));
        let mut rng = Rng::new(5);
        assert!((1..=4).contains(&turtle_lay_egg_count(&mut rng)));
        assert_eq!(froglight_for_variant(1), "minecraft:verdant_froglight");
        assert!(frog_can_lay_spawn(true, true, true));
        let mut bat = BatState { resting: true, rest_cooldown: 0 };
        assert!(bat_should_wake(&bat, false, 3.0));
        bat.resting = false;
        assert!(bat_can_rest(&bat, true, true));
    }

    #[test]
    fn tame_and_neutral_species() {
        let mut rng = Rng::new(11);
        assert_eq!(tame_chance(Species::Wolf, "minecraft:bone"), Some(1.0 / 3.0));
        // Bedrock tameable probability, not Java's 1/10.
        assert_eq!(tame_chance(Species::Parrot, "minecraft:wheat_seeds"), Some(0.33));
        let mut wolf = snap(Species::Wolf);
        wolf.tame = true;
        wolf.owner = Some(7);
        assert_eq!(follow_owner_action(&wolf, Vec3::new(20.0, 0.0, 0.0), false),
            FollowOwnerAction::Teleport);
        assert_eq!(follow_owner_action(&wolf, Vec3::new(1.0, 0.0, 0.0), false),
            FollowOwnerAction::Stay);
        // Hysteresis: idle wolf (start 10 / stop 2) at 5
        // blocks does not start; once started beyond 10 it
        // keeps coming at 5 and stops inside 2, latch cleared.
        assert_eq!(follow_owner_action(&wolf, Vec3::new(5.0, 0.0, 0.0), false),
            FollowOwnerAction::Stay);
        let mut fst = AnimalState::default();
        assert_eq!(follow_owner_tick_action(
            &wolf, &mut fst, Vec3::new(5.0, 0.0, 0.0), false),
            FollowOwnerAction::Stay);
        assert!(!fst.following_owner);
        assert_eq!(follow_owner_tick_action(
            &wolf, &mut fst, Vec3::new(11.0, 0.0, 0.0), false),
            FollowOwnerAction::Move { speed: 1.0 });
        assert!(fst.following_owner);
        assert_eq!(follow_owner_tick_action(
            &wolf, &mut fst, Vec3::new(5.0, 0.0, 0.0), false),
            FollowOwnerAction::Move { speed: 1.0 });
        assert_eq!(follow_owner_tick_action(
            &wolf, &mut fst, Vec3::new(2.0, 0.0, 0.0), false),
            FollowOwnerAction::Stay);
        assert!(!fst.following_owner);
        // Sitting clears a live latch.
        fst.following_owner = true;
        let mut sitting_wolf = wolf.clone();
        sitting_wolf.sitting = true;
        assert_eq!(follow_owner_tick_action(
            &sitting_wolf, &mut fst, Vec3::new(5.0, 0.0, 0.0), false),
            FollowOwnerAction::Stay);
        assert!(!fst.following_owner);
        assert!(parrot_cookie_kills("minecraft:cookie"));
        assert_eq!(modify_temper(28, 5, LLAMA_MAX_TEMPER), 30);
        assert_eq!(llama_inventory_columns(3), 9);
        assert!(caravan_can_join(7, 10.0) && !caravan_can_join(8, 10.0));
        // Bee
        let mut bee = BeeState::default();
        bee.hive = Some(BlockPos::new(0, 64, 0));
        bee.set_nectar(true);
        let bs = snap(Species::Bee);
        assert!(bee_can_enter_hive(&bee, &bs));
        assert!(bees_stay_in_hive(13000, false));
        assert!(!bees_stay_in_hive(1000, false));
        let mut ev = Vec::new();
        assert!(bee_sting(&mut bee, 9, 2, &mut ev));
        assert!(!bee_sting(&mut bee, 9, 2, &mut ev), "sting is once only");
        assert!(matches!(ev[0], PassiveEvent::Sting { poison_ticks: 200, .. }));
        // Panda genes
        assert_eq!(PandaGene::expressed(PandaGene::Brown, PandaGene::Normal),
            PandaGene::Normal);
        assert_eq!(PandaGene::expressed(PandaGene::Brown, PandaGene::Brown),
            PandaGene::Brown);
        // Goat / golem / polar
        assert!(goat_can_ram(5.0, 0, true, true));
        assert!(!goat_can_ram(3.0, 0, true, true));
        assert!(polar_bear_hostile(true, true, 10.0, false));
        assert!(!polar_bear_hostile(false, true, 10.0, false));
        assert!(snow_golem_melts(1.2, false, false));
        assert!(snow_golem_trail(0.0, true));
        let _ = &mut rng;
    }

    #[test]
    fn gameplay_item_behaviours() {
        // Allay/fox/dolphin/panda pickup is direct Horizon in
        // the entities loot pass; no facade cores remain here.
    }

    #[test]
    fn cat_spawner_and_misc_species() {
        let mut spawner = CatSpawner::default();
        assert!(spawner.due());
        assert!((0..1199).all(|_| !spawner.due()));
        assert!(spawner.due());
        let mut rng = Rng::new(7);
        assert!(cat_spawn_candidate(&mut rng, &[]).is_none());
        let pos = cat_spawn_candidate(&mut rng, &[Vec3::new(100.0, 64.0, 100.0)]).unwrap();
        assert!((8..=31).contains(&(pos.x - 100).abs()));
        assert!(bedrock_village_takes_cat(20, 4) && !bedrock_village_takes_cat(20, 5));
        assert!(hut_takes_cat(0) && !hut_takes_cat(1));
        assert!(camel_can_dash(CamelPose::Standing, 0, true));
        assert!(!camel_can_dash(CamelPose::Sitting, 0, true));
        assert_eq!(armadillo_reduce_damage(ARMADILLO_SCARED, 10.0), 5.0);
        assert!(sniffer_can_dig("minecraft:mud"));
        assert!(strider_shivering(false, false));
        assert!(can_be_leashed(&snap(Species::Pig)));
        assert!(can_be_leashed(&snap(Species::IronGolem)));
        assert!(!can_be_leashed(&snap(Species::Cod)));
        assert!(!should_despawn(&snap(Species::Cow), false, 200.0));
        assert!(should_despawn(&snap(Species::Cod), false, 200.0));
    }

    #[test]
    fn interact_specials() {
        let mut rng = Rng::new(2);
        let mut ev = Vec::new();
        let cow = snap(Species::Cow);
        let mut st = AnimalState::default();
        assert_eq!(interact_special(&cow, &mut st, "minecraft:bucket", None, false, &mut rng, &mut ev),
            InteractResult::Consumed);
        let sheep = snap(Species::Sheep);
        assert_eq!(interact_special(&sheep, &mut st, "minecraft:shears", None, false, &mut rng, &mut ev),
            InteractResult::SuccessNoConsume);
        assert!(st.sheared);
        assert_eq!(interact_special(&sheep, &mut st, "minecraft:shears", None, false, &mut rng, &mut ev),
            InteractResult::Pass, "already sheared");
        let cod = snap(Species::Cod);
        assert_eq!(interact_special(&cod, &mut st, "minecraft:water_bucket", None, false, &mut rng, &mut ev),
            InteractResult::Consumed);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane_b {
    use super::*;
    #[test]
    fn species_horizon_ids() {
        for species in Species::ALL {
            let id = species.horizon_id();
            assert_eq!(id.namespace(), "minecraft");
            assert_eq!(id.path(), species.name());
        }
    }
}

// ---------------------------------------------------------------------------
// BH lane5: Horizon gameplay/client mob logic, direct copy
// harmonized to Bedrock 1.21.50 (LGPL-3.0-or-later, see NOTICE.md).
// Sources read as text from the vendored crates in this repo:
//   crates/horizon-gameplay/src/{allays,foxes,pandas,cat_spawner}.rs
//   crates/horizon-client-lib/src/mobs/mod.rs
//     `allay::{State,considers_item_equal,pickup_reach,
//     noteblock_deposit}`, `fox::{can_hold_item,took_item}`,
//     `panda::{gene/flag constants,can_perform_action,get_up,
//     try_to_sit,hold,held_count}`, `Mob::can_pick_up_loot`.
// The lane3 approximations above were corrected in place where they
// diverged (allay pocket cap 99, pickup reach (1,1,1), sensor
// y-band, fox hold-timer gate); this section adds the decision
// cores that were missing. Item tables arrive as caller-resolved
// facts; branch order and constants are Horizon's.
//
// ENTITIES-LANE WIRING SPEC (exact call sites). The cores defined
// in this section still have zero production callers (dead facade
// and tests only); the adopted cores named in the module STATUS
// were wired by other paths, not by this spec.
// Shared gate for allay/fox/dolphin/panda pickup:
// `pickup_allowed(can_pick_up_loot flag, mobGriefing gamerule,
// no_ai)`; ItemSnapshot.index is the caller's entity-table index
// and is what fox/dolphin candidate functions return (NOT the
// slice position); caller fills pos/count/pickup_delay/alive/
// in_water/line_of_sight per dropped item each tick.
// Allay fetch/deliver: no facade cores remain here. Direct
// Horizon `allays::tick_allays` runs in the `entities` loot
// pass over the bridge level in every build; the local
// search/liked-player/deliver cores and the facade arm that
// duplicated them were deleted (single owner).
// Fox/dolphin pickup: no facade cores remain here. Direct
// Horizon `foxes::tick_foxes` / `tick_dolphins` run in the
// `entities` loot pass over the bridge level in every
// build; the local candidate/pickup cores and facade arms
// that duplicated them were deleted (single owner).
// Panda pickup/interact/sneeze-startle: no facade cores remain
// here. Direct Horizon `pandas::{tick_pandas, interact_panda,
// panda_sneezed}` over `PandaLevel` runs in `entities` (loot
// pass / interact / tick post-phase); the local ground-food,
// interact-decision and startle duplicates were deleted.
// Cat spawner: production is `server.rs`
// `Game::tick_cat_spawner` driving the horizon-gameplay core
// directly (see module header); the wrappers below are the
// adapter/test surface over that same core, not a second
// decision and not the production caller. Shape: candidate
// near a random living overworld player, every chunk in
// `cat_candidate_chunks(pos)` loaded, solid ground +
// clear feet/head (caller block check), then
// `cat_spawn_decision(sections_to_village (single owner
// `custom_spawner::sections_to_village` over POI village
// centres), village_takes, in_hut (deterministic witch-hut
// placement origins + `hut_contains`), hut_takes)` with cats
// counted by `cat_spawner::cats_near_count` (radius 48
// village / 16 hut) and beds from `cat_occupied_beds`.
// BEDROCK DIVERGENCE: village quota in Bedrock 1.21.50 is
// 1 cat per 4 owned beds, max 5 — `bedrock_village_takes_cat`,
// not the Horizon/Java rule (>4 beds, <5 cats, removed).
// Rolls are core-owned: 25% kittens, 50% black under a full
// moon only; only the worldgen swamp-hut cat is forced black
// in Bedrock, spawner cats are not (that is Java) — see
// cat_black_variant / `cat_spawner::spawn_variant`.
// No post-1.21.50 species in this file (no nautilus, copper
// golem, happy ghast, sulfur cube); armadillo/bogged-era and
// pale-garden-era content present here is 1.21.50 or earlier.
// ---------------------------------------------------------------------------







/// Horizon client `panda` flag bits. Gene ids live only
/// in [`panda_gene_id`]/[`PandaGene::from_id`] (the former
/// `PANDA_GENE_*` constants duplicated that mapping).
// (panda sneeze flag 2 unmodelled, deleted wave2)
pub const PANDA_FLAG_ROLL: u8 = 4;
pub const PANDA_FLAG_SIT: u8 = 8;
pub const PANDA_FLAG_ON_BACK: u8 = 16;

pub fn panda_gene_id(gene: PandaGene) -> u8 {
    match gene {
        PandaGene::Normal => 0,
        PandaGene::Lazy => 1,
        PandaGene::Worried => 2,
        PandaGene::Playful => 3,
        PandaGene::Brown => 4,
        PandaGene::Weak => 5,
        PandaGene::Aggressive => 6,
    }
}

/// Gameplay `cat_spawner::attempt` decision, in Horizon's
/// attempt order (`spawnInVillage` first, `spawnInHut` only
/// when the village branch did not take the candidate): a
/// village column (sections to village <= 2) spawns a
/// non-persistent cat when the village takes one; otherwise
/// -- including a hut candidate in a village column whose
/// village does not take it -- a `cats_spawn_in` structure
/// spawns a persistent cat when the hut takes one. Returns
/// persistence.
pub fn cat_spawn_decision(
    sections_to_village: i32,
    village_takes: bool,
    in_hut_structure: bool,
    hut_takes: bool,
) -> Option<bool> {
    horizon_gameplay::cat_spawner::spawn_decision(
        sections_to_village, village_takes, in_hut_structure, hut_takes)
}

/// Black cat variant, Bedrock 1.21.50 semantics: only the cat
/// generated with a swamp hut at worldgen is forced black.
/// Horizon/Java also forces black for spawner/egg cats inside
/// `#minecraft:cats_spawn_as_black` (and its finalizeSpawn checks
/// the world origin by quirk) — neither applies in Bedrock, where
/// spawned cats roll the normal variant table (50% black under a
/// full moon, caller roll). Pass true only for the worldgen hut
/// cat; spawner cats pass false.
pub fn cat_black_variant(worldgen_hut_cat: bool) -> Option<u8> {
    worldgen_hut_cat.then_some(CAT_BLACK_VARIANT)
}

/// Gameplay `cat_spawner::village_takes_cat` bed count: distinct
/// claimed beds with |dx| <= 48, |dz| <= 48 and squared distance
/// <= 48^2 (no separate |dy| pre-check).
pub fn cat_occupied_beds(beds: &[BlockPos], pos: BlockPos) -> usize {
    let beds: Vec<[i32; 3]> = beds.iter().map(|b| [b.x, b.y, b.z]).collect();
    horizon_gameplay::cat_spawner::occupied_beds(&beds, [pos.x, pos.y, pos.z])
}


/// Gameplay `cat_spawner::candidate` loaded check: chunks at
/// pos +- 10 on both axes must all be loaded.
pub fn cat_candidate_chunks(pos: BlockPos) -> Vec<(i32, i32)> {
    horizon_gameplay::cat_spawner::candidate_chunks([pos.x, pos.y, pos.z])
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane5 {
    use super::*;

    fn item(index: usize, id: &str, pos: Vec3) -> ItemSnapshot {
        ItemSnapshot {
            index, dimension: 0,
            item: id.to_owned(),
            count: 1,
            pos,
            pickup_delay: 0,
            alive: true,
            in_water: false,
            line_of_sight: true,
        }
    }

    #[test]
    fn cat_spawner_horizon_decisions() {
        // Village branch first at sections <= 2,
        // non-persistent even inside a hut structure.
        assert_eq!(cat_spawn_decision(2, true, false, false), Some(false));
        assert_eq!(cat_spawn_decision(2, true, true, true), Some(false));
        // Hut fallback: a hut candidate in a village column
        // whose village does not take it still spawns the
        // persistent hut cat (the former section-only branch
        // returned None here).
        assert_eq!(cat_spawn_decision(2, false, true, true), Some(true));
        assert_eq!(cat_spawn_decision(0, false, true, true), Some(true));
        // ...but the fallback still needs the hut fact and
        // the hut rule.
        assert_eq!(cat_spawn_decision(2, false, false, true), None);
        assert_eq!(cat_spawn_decision(2, false, true, false), None);
        // Hut branch outside village range, persistent.
        assert_eq!(cat_spawn_decision(7, false, true, true), Some(true));
        assert_eq!(cat_spawn_decision(7, false, false, true), None);
        // Bedrock: only the worldgen hut cat is forced black.
        assert_eq!(cat_black_variant(false), None);
        assert_eq!(cat_black_variant(true), Some(10));
        // Bedrock quota: 1 per 4 owned beds, max 5 (not Java >4/<5).
        assert_eq!(bedrock_village_cat_quota(3), 0);
        assert_eq!(bedrock_village_cat_quota(8), 2);
        assert_eq!(bedrock_village_cat_quota(40), 5);
        assert!(bedrock_village_takes_cat(8, 1));
        assert!(!bedrock_village_takes_cat(8, 2));
        let pos = BlockPos::new(0, 64, 0);
        let beds = [
            BlockPos::new(1, 64, 1),
            BlockPos::new(1, 64, 1), // duplicate claim counts once
            BlockPos::new(48, 64, 0),
            BlockPos::new(49, 64, 0),
            BlockPos::new(0, 64 + 49, 0),
        ];
        assert_eq!(cat_occupied_beds(&beds, pos), 2);
        // Cat-count box: unit cube at pos inflated (48, 8, 48).
        assert_eq!(horizon_gameplay::cat_spawner::cats_near_count(
            &[[0.5, 73.0, 0.5], [0.5, 73.1, 0.5], [0.5, 56.0, 0.5]],
            [pos.x, pos.y, pos.z], 48.0), 2);
        assert_eq!(cat_candidate_chunks(BlockPos::new(0, 64, 0)).len(), 4);
    }
}

// ---------------------------------------------------------------------------
// Bedrock 1.21.50 rules for allay / fox / panda / cat that the
// Horizon (Java-shaped) cores above do not express. Pure decision
// helpers only: caller owns entity state, timers and packets.
// ---------------------------------------------------------------------------

// --- Allay ---------------------------------------------------------------

/// Allays regenerate 2 HP per second while damaged (20 HP max).
pub const ALLAY_REGEN_PER_SECOND: f32 = 2.0;
/// Duplication cooldown set on BOTH allays after a split: 5 minutes.
pub const ALLAY_DUPLICATION_COOLDOWN_TICKS: i32 = 6_000;
/// A note block is heard (vibration) within 16 blocks and then
/// stays the liked deposit for 30 seconds, refreshed by replays
/// of that same note block.
pub const ALLAY_NOTEBLOCK_HEAR_RANGE: f64 = 16.0;
pub const ALLAY_NOTEBLOCK_LIKED_TICKS: i32 = 600;

/// One tick of allay regeneration; dead allays do not regenerate.
pub fn allay_regen_tick(health: f32, max_health: f32) -> f32 {
    // NaN health slipped both comparisons and f32::min then
    // returned max_health: corrupt health must not regen to full.
    if !health.is_finite() || !max_health.is_finite()
        || health <= 0.0 || health >= max_health
    {
        health
    } else {
        (health + ALLAY_REGEN_PER_SECOND / 20.0).min(max_health)
    }
}

/// Whether a played note block (re)locks the allay's deposit:
/// within hearing range and the vibration not blocked by wool.
/// While already locked, only that same note block refreshes it.
pub fn allay_hears_noteblock(
    dist: f64,
    wool_blocked: bool,
    locked_to_other_noteblock: bool,
) -> bool {
    (0.0..=ALLAY_NOTEBLOCK_HEAR_RANGE).contains(&dist) && !wool_blocked && !locked_to_other_noteblock
}

/// Bedrock interact decision for an allay. Unlike Java, using a
/// lead or a named name tag on an allay GIVES it the item; the
/// player must sneak to leash/name it. Empty hand takes the
/// filter item back. An amethyst shard given to a dancing allay
/// off cooldown duplicates instead of becoming the filter.
/// `GiveItem` while `holding_filter` replaces the filter: the
/// caller must drop the replaced item (the current `entities`
/// caller overwrites it and loses it — known caller gap, not
/// fixed here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllayUse {
    GiveItem,
    TakeFilterBack,
    Duplicate,
    Leash,
    Name,
    Pass,
}
pub fn allay_use_decision(
    state: &AllayState,
    held_item: Option<&str>,
    holding_filter: bool,
    sneaking: bool,
) -> AllayUse {
    match held_item {
        None => {
            if holding_filter {
                AllayUse::TakeFilterBack
            } else {
                AllayUse::Pass
            }
        }
        Some("minecraft:lead") if sneaking => AllayUse::Leash,
        Some("minecraft:name_tag") if sneaking => AllayUse::Name,
        Some(item) if allay_can_duplicate(state, item) => AllayUse::Duplicate,
        Some(_) => AllayUse::GiveItem,
    }
}

// Liked-player immunity: the liked player cannot damage their
// own allay — caller compares attacker id to
// `AllayState.liked_player` in `damage_mob` (identity helper
// removed).

/// An allay holding a totem of undying survives lethal damage at
/// full health and consumes the totem, like other mobs.
pub fn allay_totem_saves(held_item: Option<&str>, lethal: bool) -> bool {
    lethal && held_item == Some("minecraft:totem_of_undying")
}

// --- Fox -----------------------------------------------------------------

/// A fox eats held consumable food after holding it ~30 seconds,
/// whatever its health; cake is carried forever, never eaten.
/// Food fact is [`fox_eatable_food`] (catalog-or-Bedrock
/// union, no narrowing), the exact fact [`fox_eat_held`]
/// re-checks, so ready/eat can never disagree and strand
/// a catalog-only food in the tick's eat branch.
pub const FOX_EAT_HELD_TICKS: i32 = 600;
pub fn fox_eat_held_ready(held_item: Option<&str>, ticks_held: i32) -> bool {
    ticks_held >= FOX_EAT_HELD_TICKS
        && held_item.is_some_and(fox_eatable_food)
}

/// Fox prey (Bedrock): chickens, rabbits, cod, salmon and
/// tropical fish, plus baby turtles only while the turtle is on
/// land. Red foxes prefer land prey, snow foxes prefer fish;
/// both hunt all of them. Lower priority value = preferred.
pub fn fox_prey_priority(
    snowy: bool,
    prey: Species,
    prey_baby: bool,
    prey_on_land: bool,
) -> Option<u8> {
    let land = matches!(prey, Species::Chicken | Species::Rabbit)
        || (prey == Species::Turtle && prey_baby && prey_on_land);
    let fish = matches!(
        prey,
        Species::Cod | Species::Salmon | Species::TropicalFish
    );
    match (land, fish) {
        (true, _) => Some(if snowy { 1 } else { 0 }),
        (_, true) => Some(if snowy { 0 } else { 1 }),
        _ => None,
    }
}

/// A trusting fox attacks a mob/player that hurt its trusted
/// player (it does not join fights the player started), but
/// never the trusted player themself.
pub fn fox_defends_trusted(
    trusts_player: bool,
    attacker_hurt_trusted_player: bool,
    attacker_is_trusted_player: bool,
) -> bool {
    trusts_player && attacker_hurt_trusted_player && !attacker_is_trusted_player
}

/// Even trusting foxes flee wolves and polar bears, unless that
/// predator just hurt the trusted player (then they defend).
pub fn fox_flees_predator(
    predator: Species,
    predator_hurt_trusted_player: bool,
) -> bool {
    matches!(predator, Species::Wolf | Species::PolarBear)
        && !predator_hurt_trusted_player
}

/// Foxes harvest a fully grown sweet berry bush (age 3 in
/// Bedrock) within 16 blocks, dropping whatever they held.
pub fn fox_can_harvest_berries(bush_age: u8, dist: f64) -> bool {
    bush_age >= 3 && (0.0..=16.0).contains(&dist)
}

/// Naturally spawned / spawn-egg foxes have a 20% chance to
/// already hold an item (caller rolls the item table).
pub fn fox_spawn_holds_item(rng: &mut Rng) -> bool {
    rng.chance(0.2)
}

// --- Panda ---------------------------------------------------------------

/// Weak pandas have half health (10) of other pandas (20).
/// `gene` is the expressed gene.
pub fn panda_max_health(gene: PandaGene) -> f32 {
    if gene == PandaGene::Weak { 10.0 } else { 20.0 }
}

/// Retaliation shape: aggressive pandas keep attacking until the
/// target dies or escapes; other adults strike back once and go
/// passive again; on Peaceful pandas never retaliate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PandaRetaliation {
    None,
    Once,
    Continuous,
}
pub fn panda_retaliation(gene: PandaGene, peaceful: bool) -> PandaRetaliation {
    if peaceful {
        PandaRetaliation::None
    } else if gene == PandaGene::Aggressive {
        PandaRetaliation::Continuous
    } else {
        PandaRetaliation::Once
    }
}

/// Worried pandas avoid players and hostile mobs and cover their
/// face in thunderstorms (they will not eat/breed then; the
/// thunder half is in Horizon `panda::can_perform_action`).
pub fn panda_worried_avoids(gene: PandaGene, dist: f64) -> bool {
    gene == PandaGene::Worried && (0.0..=8.0).contains(&dist)
}

// --- Cat -----------------------------------------------------------------

/// Bedrock cat health: 10 wild, 20 once tamed (Java is 10 both).
pub fn cat_max_health(tamed: bool) -> f32 {
    if tamed { 20.0 } else { 10.0 }
}

/// Cats (and ocelots) take no fall damage at all in Bedrock.
pub fn passive_fall_damage(species: Species, amount: f32) -> f32 {
    if matches!(species, Species::Cat | Species::Ocelot) {
        0.0
    } else {
        amount
    }
}

/// Cats hunt rabbits and baby turtles (wild and tamed alike).
pub fn cat_prey(prey: Species, prey_baby: bool) -> bool {
    prey == Species::Rabbit || (prey == Species::Turtle && prey_baby)
}

/// Morning-gift eligibility before the 70% roll in `cat_gift`:
/// tamed, not ordered to sit, owner slept through the night.
pub fn cat_gift_eligible(tamed: bool, sitting: bool, owner_slept: bool) -> bool {
    tamed && !sitting && owner_slept
}

/// Blocks a cat chooses to sit on: beds, chests and LIT furnaces.
/// A cat sitting on a chest prevents opening it.
pub fn cat_sits_on_block(block: &str, furnace_lit: bool) -> bool {
    match block {
        "minecraft:chest" | "minecraft:trapped_chest" => true,
        "minecraft:furnace" | "minecraft:blast_furnace" | "minecraft:smoker" => {
            furnace_lit
        }
        other => other == "minecraft:bed" || other.ends_with("_bed"),
    }
}
// A cat sitting on a chest prevents opening it — caller checks
// the sitting cat's block with `cat_sits_on_block` in the
// container-open path (identity helper removed).

/// Default collar colour on taming, and the dye items that
/// recolour a tamed cat's collar (owner only, caller-checked).
pub const CAT_DEFAULT_COLLAR: &str = "red";
pub fn cat_collar_dye(item: &str) -> Option<&'static str> {
    Some(match item {
        "minecraft:white_dye" => "white",
        "minecraft:orange_dye" => "orange",
        "minecraft:magenta_dye" => "magenta",
        "minecraft:light_blue_dye" => "light_blue",
        "minecraft:yellow_dye" => "yellow",
        "minecraft:lime_dye" => "lime",
        "minecraft:pink_dye" => "pink",
        "minecraft:gray_dye" => "gray",
        "minecraft:light_gray_dye" => "light_gray",
        "minecraft:cyan_dye" => "cyan",
        "minecraft:purple_dye" => "purple",
        "minecraft:blue_dye" => "blue",
        "minecraft:brown_dye" => "brown",
        "minecraft:green_dye" => "green",
        "minecraft:red_dye" => "red",
        "minecraft:black_dye" => "black",
        _ => return None,
    })
}

/// Bedrock village-spawned cats: 25% are kittens, and under a
/// full moon 50% are black (black otherwise only from the
/// swamp-hut worldgen cat, see `cat_black_variant`).
pub fn cat_spawn_is_kitten(rng: &mut Rng) -> bool {
    horizon_gameplay::cat_spawner::is_kitten_roll(rng.next_f64())
}
pub fn cat_spawn_is_black(full_moon: bool, rng: &mut Rng) -> bool {
    // Short-circuit preserved: no draw without a full moon.
    full_moon && horizon_gameplay::cat_spawner::is_black_roll(full_moon, rng.boolean())
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bedrock_allay_fox_panda_cat {
    use super::*;

    #[test]
    fn allay_bedrock_rules() {
        assert!((allay_regen_tick(10.0, 20.0) - 10.1).abs() < 0.001);
        assert_eq!(allay_regen_tick(19.99, 20.0), 20.0);
        assert_eq!(allay_regen_tick(0.0, 20.0), 0.0);
        assert!(allay_hears_noteblock(16.0, false, false));
        assert!(!allay_hears_noteblock(16.1, false, false));
        assert!(!allay_hears_noteblock(4.0, true, false));
        assert!(!allay_hears_noteblock(4.0, false, true));
        // Bedrock lead/name-tag quirk: give unless sneaking.
        let mut st = AllayState::default();
        assert_eq!(
            allay_use_decision(&st, Some("minecraft:lead"), false, false),
            AllayUse::GiveItem
        );
        assert_eq!(
            allay_use_decision(&st, Some("minecraft:lead"), false, true),
            AllayUse::Leash
        );
        assert_eq!(
            allay_use_decision(&st, Some("minecraft:name_tag"), false, true),
            AllayUse::Name
        );
        assert_eq!(allay_use_decision(&st, None, true, false), AllayUse::TakeFilterBack);
        assert_eq!(allay_use_decision(&st, None, false, false), AllayUse::Pass);
        st.dancing = true;
        assert_eq!(
            allay_use_decision(&st, Some("minecraft:amethyst_shard"), false, false),
            AllayUse::Duplicate
        );
        st.duplication_cooldown = ALLAY_DUPLICATION_COOLDOWN_TICKS;
        assert_eq!(
            allay_use_decision(&st, Some("minecraft:amethyst_shard"), false, false),
            AllayUse::GiveItem
        );
        assert!(allay_totem_saves(Some("minecraft:totem_of_undying"), true));
        assert!(!allay_totem_saves(Some("minecraft:totem_of_undying"), false));
    }

    #[test]
    fn fox_bedrock_rules() {
        assert!(!fox_eat_held_ready(Some("minecraft:apple"), 599));
        assert!(fox_eat_held_ready(Some("minecraft:apple"), 600));
        assert!(!fox_eat_held_ready(Some("minecraft:cake"), 10_000));
        assert!(!fox_eat_held_ready(Some("minecraft:stone"), 10_000));
        // Eats at full health too (effects apply).
        let mut st = AnimalState {
            held_item: Some("minecraft:chorus_fruit".into()),
            held_count: 1,
            ..AnimalState::default()
        };
        assert_eq!(fox_eat_held(&mut st, 1.0).as_deref(), Some("minecraft:chorus_fruit"));
        // Prey + variant preference; baby turtle only on land.
        assert_eq!(fox_prey_priority(false, Species::Chicken, false, true), Some(0));
        assert_eq!(fox_prey_priority(false, Species::Cod, false, false), Some(1));
        assert_eq!(fox_prey_priority(true, Species::Cod, false, false), Some(0));
        assert_eq!(fox_prey_priority(true, Species::Rabbit, false, true), Some(1));
        assert_eq!(fox_prey_priority(false, Species::Turtle, true, true), Some(0));
        assert_eq!(fox_prey_priority(false, Species::Turtle, true, false), None);
        assert_eq!(fox_prey_priority(false, Species::Turtle, false, true), None);
        assert_eq!(fox_prey_priority(false, Species::Pig, false, true), None);
        assert!(fox_defends_trusted(true, true, false));
        assert!(!fox_defends_trusted(true, false, false));
        assert!(!fox_defends_trusted(true, true, true));
        assert!(fox_flees_predator(Species::Wolf, false));
        assert!(!fox_flees_predator(Species::Wolf, true));
        assert!(!fox_flees_predator(Species::Chicken, false));
        assert!(fox_can_harvest_berries(3, 16.0));
        assert!(!fox_can_harvest_berries(2, 4.0));
        assert!(!fox_can_harvest_berries(3, 16.1));
    }

    #[test]
    fn panda_bedrock_rules() {
        assert_eq!(panda_max_health(PandaGene::Weak), 10.0);
        assert_eq!(panda_max_health(PandaGene::Brown), 20.0);
        assert_eq!(
            panda_retaliation(PandaGene::Aggressive, false),
            PandaRetaliation::Continuous
        );
        assert_eq!(panda_retaliation(PandaGene::Normal, false), PandaRetaliation::Once);
        assert_eq!(
            panda_retaliation(PandaGene::Aggressive, true),
            PandaRetaliation::None
        );
        // Sneeze: babies only, weak babies far more often.
        assert_eq!(panda_sneeze_chance(PandaGene::Weak, true), 1.0 / 500.0);
        assert_eq!(panda_sneeze_chance(PandaGene::Normal, true), 1.0 / 6000.0);
        assert_eq!(panda_sneeze_chance(PandaGene::Weak, false), 0.0);
        assert!(panda_worried_avoids(PandaGene::Worried, 8.0));
        assert!(!panda_worried_avoids(PandaGene::Normal, 4.0));
    }

    #[test]
    fn cat_bedrock_rules() {
        // Creeper 6 vs phantom 16 (was wrongly 16/16).
        assert_eq!(cat_creeper_avoid_range(Species::Cat), 6.0);
        assert_eq!(cat_phantom_avoid_range(Species::Cat), 16.0);
        assert_eq!(cat_creeper_avoid_range(Species::Wolf), 0.0);
        assert_eq!(cat_max_health(false), 10.0);
        assert_eq!(cat_max_health(true), 20.0);
        assert_eq!(passive_fall_damage(Species::Cat, 40.0), 0.0);
        assert_eq!(passive_fall_damage(Species::Ocelot, 40.0), 0.0);
        assert_eq!(passive_fall_damage(Species::Wolf, 5.0), 5.0);
        assert!(cat_prey(Species::Rabbit, false));
        assert!(cat_prey(Species::Turtle, true));
        assert!(!cat_prey(Species::Turtle, false));
        assert!(cat_gift_eligible(true, false, true));
        assert!(!cat_gift_eligible(true, true, true));
        assert!(!cat_gift_eligible(false, false, true));
        assert!(cat_sits_on_block("minecraft:chest", false));
        assert!(cat_sits_on_block("minecraft:red_bed", false));
        assert!(cat_sits_on_block("minecraft:furnace", true));
        assert!(!cat_sits_on_block("minecraft:furnace", false));
        assert!(!cat_sits_on_block("minecraft:stone", false));
        assert_eq!(cat_collar_dye("minecraft:blue_dye"), Some("blue"));
        assert_eq!(cat_collar_dye("minecraft:cod"), None);
        assert_eq!(CAT_DEFAULT_COLLAR, "red");
        // No black village cats except under a full moon.
        let mut rng = Rng::new(7);
        for _ in 0..64 {
            assert!(!cat_spawn_is_black(false, &mut rng));
        }
        // Spawn traits always carry the variant: None would
        // leave the caller's generic 0..=10 roll in place and
        // black could appear on any night. Default input
        // stays on the normal table, all of it reachable;
        // the worldgen hut cat is forced black; a full moon
        // reaches black but does not force it.
        let mut seen = [false; 10];
        for seed in 0..2_000u64 {
            let v = passive_spawn_traits(
                Species::Cat, &PassiveSpawnInput::default(),
                &mut Rng::new(seed)).variant
                .expect("cat traits carry a variant");
            assert!(v <= 9, "seed {seed}: ordinary cat black");
            seen[v as usize] = true;
        }
        assert!(seen.iter().all(|&v| v), "{seen:?}");
        let hut = PassiveSpawnInput {
            worldgen_hut_cat: true, ..Default::default() };
        assert_eq!(passive_spawn_traits(
            Species::Cat, &hut, &mut Rng::new(1)).variant,
            Some(CAT_BLACK_VARIANT));
        let moon = PassiveSpawnInput {
            full_moon: true, ..Default::default() };
        let mut black = 0;
        for seed in 0..200u64 {
            let v = passive_spawn_traits(
                Species::Cat, &moon, &mut Rng::new(seed))
                .variant.unwrap();
            assert!(v <= CAT_BLACK_VARIANT);
            black += usize::from(v == CAT_BLACK_VARIANT);
        }
        assert!((40..160).contains(&black), "black {black}/200");
    }

    #[test]
    fn adopted_cores_ledger() {
        // Production-adopted cores (module STATUS, 19 live): pin
        // the branches their entities call sites rely on.
        let st = AllayState::default();
        // Non-dancing amethyst and non-sneak name tag are filters.
        assert_eq!(
            allay_use_decision(&st, Some("minecraft:amethyst_shard"), true, false),
            AllayUse::GiveItem
        );
        assert_eq!(
            allay_use_decision(&st, Some("minecraft:name_tag"), false, false),
            AllayUse::GiveItem
        );
        assert_eq!(panda_sneeze_chance(PandaGene::Normal, false), 0.0);
        let mut rng = Rng::new(99);
        let slime = (0..70_000).filter(|_| panda_sneeze_slime(&mut rng)).count();
        assert!((50..=150).contains(&slime), "slime {slime}/70000");
        // Fox food list (pickup gate is direct Horizon).
        assert!(fox_is_consumable_food("minecraft:sweet_berries"));
        assert!(!fox_is_consumable_food("minecraft:cake"));
        assert!(!fox_is_consumable_food("minecraft:milk_bucket"));
        // Eating with a zero/negative count must not underflow.
        let mut fst = AnimalState {
            held_item: Some("minecraft:apple".into()),
            held_count: 0,
            ..AnimalState::default()
        };
        assert_eq!(fox_eat_held(&mut fst, 1.0).as_deref(), Some("minecraft:apple"));
        assert_eq!(fst.held_count, 0);
        assert!(fst.held_item.is_none());
        let mut fst = AnimalState {
            held_item: Some("minecraft:stone".into()),
            held_count: 1,
            ..AnimalState::default()
        };
        assert_eq!(fox_eat_held(&mut fst, 1.0), None);
        assert_eq!(fst.held_item.as_deref(), Some("minecraft:stone"));
        // Cat gift: ~70% and only table items, all reachable.
        let mut rng = Rng::new(12345);
        let mut seen = std::collections::HashSet::new();
        let mut gifts = 0;
        for _ in 0..7_000 {
            if let Some(g) = cat_gift(&mut rng) {
                gifts += 1;
                assert!(CAT_GIFTS.iter().any(|(item, _)| *item == g));
                seen.insert(g);
            }
        }
        assert!((4_550..=5_250).contains(&gifts), "gifts {gifts}/7000");
        assert_eq!(seen.len(), CAT_GIFTS.len());
        assert_eq!(cat_creeper_avoid_range(Species::Ocelot), 6.0);
        assert_eq!(cat_phantom_avoid_range(Species::Ocelot), 16.0);
        assert_eq!(cat_phantom_avoid_range(Species::Wolf), 0.0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_managed_lane_audit {
    use super::*;

    fn snap(species: Species) -> Snapshot {
        Snapshot {
            id: 1, dimension: 0, yaw: 0.0, species, pos: Vec3::ZERO,
            velocity: Vec3::ZERO, width: 0.9, height: 1.4,
            health: 10.0, max_health: 10.0, age_ticks: 1000,
            on_ground: true, in_water: false, in_lava: false,
            fire_ticks: 0, no_ai: false, leashed: false, riding: false,
            sitting: false, tame: false, owner: None, baby: false,
            last_damage: None, last_attacker: None, target: None,
            nav_done: true, day_time: 1000, raining: false,
            thundering: false, mob_griefing: true,
            universal_anger: false, angry: false, difficulty_peaceful: false,
        }
    }
    fn neighbour(id: u64, species: Option<Species>, dimension: i32) -> Neighbour {
        Neighbour {
            id, dimension, species, is_player: species.is_none(),
            pos: Vec3::new(2.0, 0.0, 0.0), baby: false, tame: false,
            owner: None, alive: true,
            holding: Some("minecraft:carrot".into()), sneaking: false,
            creative_or_spectator: false, in_water: false,
            swimming: false, in_love: true,
        }
    }
    fn item(dimension: i32, alive: bool, count: i32) -> ItemSnapshot {
        ItemSnapshot {
            index: 3, dimension, item: "minecraft:apple".into(), count,
            pos: Vec3::ZERO, pickup_delay: 0, alive, in_water: false,
            line_of_sight: true,
        }
    }

    #[test]
    fn cross_dimension_neighbours_and_items_are_invisible() {
        // Raw cores must not rely on the facade's dimension filter:
        // adopting any one of them alone stays correct.
        let pig = snap(Species::Pig);
        let mut st = AnimalState::default();
        st.set_in_love(Some(9));
        let partner = neighbour(2, Some(Species::Pig), -1);
        assert!(!can_mate_neighbour(&pig, &st, &partner));
        assert!(!can_mate(&pig, &st, &partner, &st));
        let holder = neighbour(9, None, 1);
        assert!(tempt_target(&pig, &[holder], false).is_none());
        let mut baby = AnimalState::new_baby(Species::Pig);
        baby.age = -100;
        let mut parent = neighbour(2, Some(Species::Pig), -1);
        parent.pos = Vec3::new(5.0, 0.0, 0.0);
        assert!(follow_parent_target(&pig, &baby, &[parent]).is_none());
        let wolf = snap(Species::Wolf);
        let pack = neighbour(2, Some(Species::Wolf), 1);
        assert!(alert_neighbours(&wolf, &[pack], 9).is_empty());
        let mut beggar = neighbour(9, None, -1);
        beggar.holding = Some("minecraft:bone".into());
        assert!(!wolf_begging(&wolf, &[beggar]));
        // Items: panda scan. (Allay/fox/dolphin pickup is
        // direct Horizon in entities.)
        let panda = snap(Species::Panda);
        let mut bamboo = item(-1, true, 1);
        bamboo.item = "minecraft:bamboo".into();
    }

    #[test]
    fn pure_core_edge_fixes() {
        // Future-dated damage (clock skew / restored state) is not
        // "hurt within 40 ticks" forever.
        let mut cow = snap(Species::Cow);
        cow.last_damage = Some((DamageKind::Melee, 2000));
        assert!(!wants_panic(&cow, &AnimalState::default()));
        cow.last_damage = Some((DamageKind::Melee, 960));
        assert!(wants_panic(&cow, &AnimalState::default()));
        // Saved sheep colour must not wrap 257 -> orange.
        assert_eq!(saved_sheep_color(Some(257)), 0);
        assert_eq!(saved_sheep_color(Some(-1)), 0);
        assert_eq!(saved_sheep_color(Some(15)), 15);
        // Bee poison follows Bedrock difficulty 0..=3.
        assert_eq!(bee_sting_poison_ticks(0), 0);
        assert_eq!(bee_sting_poison_ticks(1), 0);
        assert_eq!(bee_sting_poison_ticks(2), 200);
        assert_eq!(bee_sting_poison_ticks(3), 360);
        // Trader llamas never breed more trader llamas.
        assert_eq!(offspring_species(Species::TraderLlama,
                                      Species::TraderLlama),
                   Species::Llama);
        // Allay regen never strips overheal.
        assert_eq!(allay_regen_tick(25.0, 20.0), 25.0);
        // Negative distances / chain lengths are not "in range".
        assert_eq!(pufferfish_puff(Some(-1.0)), 0);
        assert!(!dolphin_grace_applies(true, -1.0));
        assert!(!caravan_can_join(-1, 4.0));
        assert!(!llama_can_spit(-1.0, 0, true));
        assert!(!armadillo_should_roll(Some(-1.0), false));
        assert!(!fox_can_harvest_berries(3, -1.0));
        assert!(!panda_worried_avoids(PandaGene::Worried, -1.0));
        assert!(!allay_hears_noteblock(-1.0, false, false));
        assert!(!snow_golem_can_throw(-1.0, 0));
        assert!(!frog_can_eat(true, -1.0));
        // Overflow-shaped inputs stay total (no debug panic).
        assert_eq!(modify_temper(5, 5, -1), 0);
        let mut baby = AnimalState { age: i32::MIN, ..AnimalState::default() };
        assert!(baby.feed_baby());
        assert!(!cat_candidate_chunks(
            BlockPos::new(i32::MAX, 64, i32::MIN)).is_empty());
        assert!(cat_sits_on_block("minecraft:bed", false));
    }
}

// ---------------------------------------------------------------------------
// BH114 species tick API — the additive entry points for `entities`
// ---------------------------------------------------------------------------
//
// `tick_passive_decision` above arbitrates panic/breed/tempt/follow
// and the allay/fox/panda/cat item cores. Everything else in this
// file (the remaining species cores) is reached through the entry
// points below, so `entities` adopts ONE call per path instead of
// wiring ~120 pure cores itself:
//
//   per mob tick   -> [`tick_passive_species`]
//   player interact-> [`interact_passive`]
//   damage         -> [`passive_damage`]
//   spawn/finalize -> [`passive_spawn_traits`]
//   natural cats   -> server `Game::tick_cat_spawner` over the
//                     horizon-gameplay core (`CatSpawner::tick`
//                     here is adapter/test surface only)
//   breed confirm  -> [`confirm_breed_pair`] (post-phase partner)
//   leash attach   -> [`can_be_leashed`] via [`interact_passive`]
//   leash load     -> `horizon_gameplay::leads::saved_leash` (single resolver)
//
// `tick_passive_species` + `passive_damage` are called by
// `entities` today through the adopted bundle; the
// rest change no gameplay until `entities` calls them — the
// cores they call are live *through* them, not in production.
// State the caller must persist per mob: one
// [`PassiveFacadeState`] (Gate D one-field form of
// `AnimalState` + `PassiveSpeciesState` + boxed
// `AllayState`). World facts
// the snapshot cannot carry ride in `PassiveSpeciesInput::new`
// defaults; override only what the species needs.

/// Per-mob species state that has no home in [`AnimalState`].
#[derive(Clone, Debug, Default)]
pub struct PassiveSpeciesState {
    pub bee: BeeState,
    pub bat: BatState,
    pub turtle: TurtleState,
    pub flap: FlapState,
    /// Fish/dolphin/axolotl air (fish 300, dolphin 2400, axolotl 6000).
    pub air: i32,
    /// Generic species cooldown (squid ink, llama spit, snowball,
    /// goat ram, camel dash, sniffer dig, axolotl hunt).
    pub cooldown: i32,
    /// Generic species timer (scute shed, play-dead, camel pose).
    pub timer: i32,
    pub roll_state: u8,
    pub school_size: usize,
    pub puff: u8,
    /// Frog/turtle pregnancy (`has_egg` also lives on `turtle`).
    pub pregnant: bool,
    /// Dolphin fed fish (treasure lead).
    pub fed: bool,
    pub panda_flags: u8,
    pub panda_eat: i32,
    /// Camel pose: 0 standing, 1 sitting down, 2 sitting, 3 standing up.
    pub camel_pose: u8,
    pub sniffer_state: u8,
    /// Allay liked-note-block memory TTL (ticks).
    pub noteblock_ttl: i32,
}

/// World facts for one species tick. Build with
/// `PassiveSpeciesInput::new(&base)` and override fields.
pub struct PassiveSpeciesInput<'a> {
    pub base: &'a PassiveTickInput<'a>,
    pub block_below: &'a str,
    pub block_at_feet: &'a str,
    pub solid_above: bool,
    pub solid_at_feet: bool,
    /// Water blocks near the mob (panic flee-to-water search).
    pub water_blocks: &'a [BlockPos],
    pub biome_temp: f64,
    pub light: f32,
    pub difficulty: u8,
    pub mob_drops: bool,
    pub jockey: bool,
    pub persistent: bool,
    pub player_created: bool,
    pub villager_near: bool,
    pub cub_near: bool,
    pub nearest_player_dist: f64,
    pub threat_dist: Option<f64>,
    pub at_flower: bool,
    pub crop_below_growable: bool,
    pub hive_pos: Option<BlockPos>,
    /// Played note block: (pos, distance, wool-blocked, locked to other).
    pub noteblock_played: Option<(BlockPos, f64, bool, bool)>,
    pub dimension_name: &'a str,
    pub liked_block_is_note_block: bool,
    pub owner_uuid: Option<[i32; 4]>,
    pub host_uuid: Option<[i32; 4]>,
    /// Combat target the caller already selected, if any.
    pub target_species: Option<Species>,
    pub target_pos: Option<Vec3>,
    pub target_baby: bool,
    pub target_on_land: bool,
    pub target_small_slime_or_magma: bool,
    /// The tongue prey is specifically a small MAGMA cube:
    /// only magma drops a froglight, a small slime drops
    /// nothing. ADOPTION OWED in `entities`: feed
    /// `short == "magma_cube" && size <= 1` alongside
    /// `target_small_slime_or_magma`; default `false` claims
    /// no froglight (the tongue itself still fires).
    pub target_small_magma: bool,
    pub target_line_of_sight: bool,
    /// Attacker that hurt the trusted player (fox defence), if any.
    pub trusted_hurt_by: Option<u64>,
    pub crop: &'a str,
    pub crop_age: i32,
    pub crop_pos: Option<Vec3>,
    pub berry_bush: Option<(u8, Vec3)>,
    pub treasure_pos: Option<Vec3>,
    pub chain_length: i32,
    pub caravan_head: Option<Vec3>,
    pub school_leader: Option<Vec3>,
    pub owner_on_ground: bool,
    pub wolf_armor_frac: f32,
    pub jump_power: f64,
    pub talkativeness: i32,
    pub ambient_sound: Option<&'static str>,
    pub ram_hit_block: bool,
    pub helped_kill: bool,
    /// Nearest hostile-monster position (rabbit
    /// `AvoidMonster`); monsters are not passive
    /// [`Species`], so they cannot ride `neighbours`.
    /// ADOPTION OWED in `entities`: feed this from the
    /// live tick's entity scan (nearest monster, any
    /// distance — the plan range gates inside) and
    /// delete any inline rabbit-avoid duplicate in the
    /// same diff. Default `None` = no monster flee;
    /// rabbit `AvoidPlayer` needs no new feed, it reads
    /// the player neighbours the tick already gets.
    pub nearest_monster_pos: Option<Vec3>,
}
impl<'a> PassiveSpeciesInput<'a> {
    pub fn new(base: &'a PassiveTickInput<'a>) -> Self {
        Self {
            base, block_below: "minecraft:air", block_at_feet: "minecraft:air",
            solid_above: false, solid_at_feet: false, water_blocks: &[],
            biome_temp: 0.8, light: 15.0, difficulty: 2, mob_drops: true,
            jockey: false, persistent: false, player_created: false,
            villager_near: false, cub_near: false,
            nearest_player_dist: f64::INFINITY, threat_dist: None,
            at_flower: false, crop_below_growable: false, hive_pos: None,
            noteblock_played: None, dimension_name: "minecraft:overworld",
            liked_block_is_note_block: true, owner_uuid: None, host_uuid: None,
            target_species: None, target_pos: None, target_baby: false,
            target_on_land: true, target_small_slime_or_magma: false,
            target_small_magma: false,
            target_line_of_sight: true, trusted_hurt_by: None,
            crop: "", crop_age: 0, crop_pos: None, berry_bush: None,
            treasure_pos: None, chain_length: 0, caravan_head: None,
            school_leader: None, owner_on_ground: true, wolf_armor_frac: 0.0,
            jump_power: 0.42, talkativeness: 0, ambient_sound: None,
            ram_hit_block: false, helped_kill: false,
            nearest_monster_pos: None,
        }
    }
}

/// Species-tick result: the shared decision plus scalar outputs
/// that are not events (physics/despawn/metadata for `entities`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PassiveSpeciesOutput {
    pub decision: PassiveTickOutput,
    /// Chicken slow-fall replacement for `velocity.y`, when airborne.
    pub velocity_y: Option<f64>,
    /// Multiplier on the mob's base speed (strider cold, camel sit).
    pub speed_scale: f64,
    pub despawn: bool,
    pub begging: bool,
    pub grace_player_ids: Vec<u64>,
    pub puff_state: u8,
    pub roll_state: u8,
    pub shivering: bool,
    pub needs_air: bool,
    pub treasure_ready: bool,
    pub can_shoulder: bool,
    pub wolf_armor_stage: u8,
    pub max_health: Option<f32>,
    pub seat_offset: Option<Vec3>,
}

fn nearest_neighbour_gated<'a>(
    snap: &Snapshot,
    neighbours: &'a [Neighbour],
    gate: impl Fn(&Neighbour) -> bool,
    accept: impl Fn(&Neighbour, f64) -> bool,
) -> Option<(&'a Neighbour, f64)> {
    // Single pass, one distance per gated candidate. The
    // ranged call sites used to compute the squared distance
    // inside their predicate to test the range, then
    // `nearest_neighbour` computed the same distance again
    // to rank the candidate. Splitting the cheap gate from
    // the range test preserves the old short-circuit (a
    // neighbour rejected by species/player/item checks gets
    // no distance at all) while ranking reuses the one
    // distance the range test already needed.
    // `<=` on `total_cmp` preserves `Iterator::min_by`
    // semantics exactly: the LAST of equally-near candidates
    // wins, and a NaN distance sorts above every finite one
    // (a corrupt-position neighbour never beats a real one).
    let mut best: Option<(&Neighbour, f64)> = None;
    for n in neighbours {
        if !n.alive || n.dimension != snap.dimension || !gate(n) {
            continue;
        }
        let d = snap.pos.dist_sqr_guarded(n.pos);
        if !accept(n, d) {
            continue;
        }
        if best.is_none_or(|(_, bd)| {
            d.total_cmp(&bd) != std::cmp::Ordering::Greater
        }) {
            best = Some((n, d));
        }
    }
    best
}

fn nearest_neighbour<'a>(
    snap: &Snapshot, neighbours: &'a [Neighbour], pred: impl Fn(&Neighbour) -> bool,
) -> Option<&'a Neighbour> {
    nearest_neighbour_gated(snap, neighbours, pred, |_, _| true)
        .map(|(n, _)| n)
}

/// One passive/neutral mob tick: species bookkeeping that must run
/// every tick, then [`tick_passive_decision`], then species goals
/// when the shared decision did not handle movement. Apply
/// `decision.events` always; move only when `decision.handled`.
pub fn tick_passive_species(
    input: &PassiveSpeciesInput,
    state: &mut AnimalState,
    sp: &mut PassiveSpeciesState,
    mut allay: Option<&mut AllayState>,
    rng: &mut Rng,
) -> PassiveSpeciesOutput {
    let snap = input.base.snap;
    let neighbours = input.base.neighbours;
    let mut events: Vec<PassiveEvent> = Vec::new();
    let mut out = PassiveSpeciesOutput { speed_scale: 1.0, ..Default::default() };

    // --- anger bookkeeping (persistent-anger species + bee) ---
    if state.anger <= 0 && state.anger_end > 0 {
        state.anger = anger_left(state.anger_end, snap.age_ticks);
        if state.anger <= 0 {
            // Restored anger already expired while unloaded
            // (countdown not persisted, end time in the past):
            // `tick_anger` only runs while `anger > 0`, so the
            // stale `angry_at` was never cleared — a bee kept
            // stinging / chasing and an iron golem kept
            // `SetTarget`-ing that player forever, and
            // `angry_at_player` stayed true at anger 0. Expire
            // it exactly like the countdown reaching zero.
            stop_anger(state);
            events.push(PassiveEvent::AngerStopped);
            events.push(PassiveEvent::SetTarget(None));
        }
    }
    // Saturating, as in `wants_panic`: opposite-extreme saved
    // ticks are "long ago", never a panic or a wrapped fresh hit.
    let fresh_hurt = snap.last_damage
        .is_some_and(|(_, at)| {
            (0..=1).contains(&snap.age_ticks.saturating_sub(at))
        });
    // Attacker required: environmental fresh hurt (fall,
    // fire, drowning — `last_attacker = None`) started
    // targetless anger, which `angry_at_player` reads under
    // universal anger as angry at EVERY player, and which
    // also blocked wolf leashing / golem flower offers.
    // Nobody hurt it, so nobody is angered at; the alert
    // below already required an attacker for the same reason.
    if fresh_hurt && state.anger <= 0 && snap.last_attacker.is_some()
        && (persistent_anger(snap.species) || snap.species == Species::Bee)
    {
        let ev = start_anger(state, snap.last_attacker, snap.age_ticks, rng);
        events.push(ev);
        if let Some(attacker) = snap.last_attacker {
            let ids = alert_neighbours(snap, neighbours, attacker);
            if !ids.is_empty() {
                events.push(PassiveEvent::AlertNeighbours { ids, target: attacker });
            }
        }
    }
    if state.anger > 0 {
        if let Some(t) = state.angry_at {
            // Existence only: the target id is already
            // known, so a nearest scan (full pass + a
            // distance for the match) bought nothing.
            // `any` stops at the first live, same-dimension,
            // threatenable copy of that player.
            if neighbours.iter().any(|n| {
                n.id == t && n.alive && n.is_player
                    && !n.creative_or_spectator
                    && n.dimension == snap.dimension
            }) {
                events.push(PassiveEvent::SetTarget(Some(t)));
            }
        }
    }
    if sp.cooldown > 0 { sp.cooldown -= 1; }
    if sp.timer > 0 { sp.timer -= 1; }
    if sp.noteblock_ttl > 0 { sp.noteblock_ttl -= 1; }
    out.despawn = should_despawn(snap, input.persistent, input.nearest_player_dist);
    if let Some(id) = input.ambient_sound {
        if ambient_sound_due(rng, input.talkativeness) {
            events.push(PassiveEvent::Sound { id, volume: 1.0, pitch: 1.0 });
        }
    }

    // --- per-species every-tick cores ---
    match snap.species {
        Species::Chicken => {
            chicken_egg_tick(state, snap.health > 0.0, input.jockey, rng, &mut events);
            chicken_flap(&mut sp.flap, snap.on_ground);
            if !snap.on_ground && snap.velocity.y < 0.0 {
                out.velocity_y = Some(chicken_fall_velocity(snap.velocity.y, false));
            }
        }
        Species::Sheep => {
            sheep_eat_block_tick(state, input.block_below, &mut events);
        }
        Species::Cod | Species::Salmon | Species::TropicalFish
        | Species::Pufferfish | Species::Tadpole => {
            if fish_air_tick(&mut sp.air, snap.in_water) {
                sp.air = 0;
                events.push(PassiveEvent::Suffocate);
            }
            if snap.species == Species::Pufferfish {
                sp.puff = pufferfish_puff(input.threat_dist);
                out.puff_state = sp.puff;
                if let Some((damage, poison)) = pufferfish_touch(sp.puff) {
                    // Touch damage/poison never lands on a
                    // creative/spectator player (merged
                    // non-threat flag; mob neighbours carry
                    // it false and stay touchable).
                    if let Some((n, _)) = nearest_neighbour_gated(
                        snap, neighbours,
                        |n| !n.creative_or_spectator,
                        |_, d| d <= 1.0,
                    ) {
                        events.push(PassiveEvent::PoisonTouch {
                            target: n.id, damage, poison_ticks: poison,
                        });
                    }
                }
            }
        }
        Species::Squid | Species::GlowSquid => {
            if fresh_hurt {
                squid_ink(snap.species, &mut sp.cooldown, &mut events);
            }
        }
        Species::Dolphin => {
            out.needs_air = dolphin_needs_air(sp.air, snap.in_water);
            if snap.in_water {
                // Saturating, like `fish_air_tick`: a restored
                // air of i32::MIN overflowed `air - 1` (debug
                // panic; release wrapped to i32::MAX, so the
                // dolphin read as full of air and never
                // surfaced). Corrupt negative air clamps to 0
                // and `needs_air` stays true.
                sp.air = sp.air.saturating_sub(1).max(0);
            } else {
                sp.air = DOLPHIN_MAX_AIR;
            }
            out.treasure_ready = dolphin_treasure_ready(
                sp.fed, input.treasure_pos.is_some(), snap.in_water);
            // Swimming gate before the distance: passing
            // `dist_sqr_guarded(..)` as an argument evaluated
            // it for every player neighbour every tick, even
            // the non-swimming majority `dolphin_grace_applies`
            // rejects on its first check. Same rule inline
            // (squared distance is never negative; NaN fails
            // `<= 81.0` exactly as the range check did).
            for n in neighbours.iter().filter(|n| {
                n.is_player && n.alive && n.dimension == snap.dimension
                    && n.swimming
                    && snap.pos.dist_sqr_guarded(n.pos) <= 81.0
            }) {
                out.grace_player_ids.push(n.id);
            }
            if !out.grace_player_ids.is_empty() {
                events.push(PassiveEvent::DolphinGrace);
            }
        }
        Species::Axolotl => {
            if snap.in_water {
                sp.air = AXOLOTL_MAX_AIR;
            } else if fish_air_tick(&mut sp.air, false) {
                sp.air = 0;
                events.push(PassiveEvent::Suffocate);
            }
            if fresh_hurt && sp.timer <= 0
                && axolotl_play_dead(snap.health, snap.in_water, rng)
            {
                sp.timer = AXOLOTL_PLAY_DEAD_TICKS;
                events.push(PassiveEvent::PlayDeadStarted);
            }
            if input.helped_kill {
                let (regen, clear_fatigue) = axolotl_support_reward();
                events.push(PassiveEvent::SupportReward { regen_ticks: regen, clear_fatigue });
            }
        }
        Species::Bee => {
            if sp.bee.hive.is_none() { sp.bee.hive = input.hive_pos; }
            if bee_pollinate_tick(&mut sp.bee, input.at_flower) {
                events.push(PassiveEvent::Particles {
                    id: "minecraft:falling_nectar_particle", count: 5,
                });
            }
            if bee_grow_crop(&mut sp.bee, input.crop_below_growable) {
                events.push(PassiveEvent::PollinatedCrop { pos: snap.pos.block_pos() });
            }
            if sp.bee.hive_cooldown <= 0 {
                sp.bee.hive_cooldown = bee_validate_cooldown(rng);
            } else {
                sp.bee.hive_cooldown -= 1;
            }
            if sp.bee.flower_cooldown <= 0 {
                sp.bee.flower_cooldown = bee_validate_cooldown(rng);
            } else {
                sp.bee.flower_cooldown -= 1;
            }
            if sp.bee.stay_out_of_hive > 0 { sp.bee.stay_out_of_hive -= 1; }
            sp.bee.anger = state.anger;
            sp.bee.angry_at = state.angry_at;
        }
        Species::Allay => {
            if snap.health > 0.0 && snap.health < snap.max_health {
                events.push(PassiveEvent::Heal {
                    amount: allay_regen_tick(snap.health, snap.max_health) - snap.health,
                });
            }
            if let Some((pos, dist, wool, other)) = input.noteblock_played {
                if allay_hears_noteblock(dist, wool, other) {
                    if let Some(ast) = allay.as_deref_mut() {
                        ast.liked_noteblock = Some(pos);
                    }
                    sp.noteblock_ttl = ALLAY_NOTEBLOCK_LIKED_TICKS;
                }
            }
            // Stale liked-note-block clearing is owned by
            // `allays::deliver` (it validates dimension, block
            // and ttl at deposit time and clears through
            // apply_back); hearing above only (re)locks it.
        }
        Species::Armadillo => {
            let roll = armadillo_should_roll(input.threat_dist, snap.baby);
            let next = if roll { ARMADILLO_SCARED } else { ARMADILLO_IDLE };
            if next != sp.roll_state {
                sp.roll_state = next;
                events.push(PassiveEvent::RollState { state: next });
            }
            out.roll_state = sp.roll_state;
            if sp.timer <= 0 {
                sp.timer = armadillo_scute_interval(rng);
                events.push(PassiveEvent::ShedScute);
            }
        }
        Species::SnowGolem => {
            if snow_golem_trail(input.biome_temp, input.block_below == "minecraft:air"
                || input.block_below == "minecraft:snow")
            {
                events.push(PassiveEvent::SnowTrail { pos: snap.pos.block_pos() });
            }
            if snow_golem_melts(input.biome_temp, snap.raining, snap.in_water) {
                events.push(PassiveEvent::Suffocate);
            }
        }
        Species::IronGolem => {
            if iron_golem_offers_flower(state.anger > 0, input.villager_near, rng) {
                events.push(PassiveEvent::OfferFlower);
            }
            if let Some(t) = state.angry_at {
                // This core runs BEFORE the shared decision
                // forgives a dead/absent/creative anger
                // target, so it must apply the same validity
                // itself: a dead or unfed target id (or a
                // creative player) gets no `SetTarget` event
                // for the consumer to act on this tick.
                let target = neighbours.iter().find(|n| {
                    n.id == t && n.alive
                        && n.dimension == snap.dimension
                        && !n.creative_or_spectator
                });
                if let Some(target) = target {
                    if !target.is_player
                        || iron_golem_can_attack_player(input.player_created, true)
                    {
                        events.push(PassiveEvent::SetTarget(Some(t)));
                    }
                }
            }
        }
        Species::Strider => {
            out.shivering = strider_shivering(snap.in_lava, snap.raining);
            out.speed_scale = strider_speed(1.0, snap.in_lava, snap.riding);
        }
        Species::Camel => {
            let pose = match sp.camel_pose {
                1 => CamelPose::SittingDown,
                2 => CamelPose::Sitting,
                3 => CamelPose::StandingUp,
                _ => CamelPose::Standing,
            };
            if camel_refuses_to_move(pose) { out.speed_scale = 0.0; }
            out.seat_offset = Some(camel_seat_offset(0));
            if snap.riding && camel_can_dash(pose, sp.cooldown, snap.on_ground) {
                sp.cooldown = CAMEL_DASH_COOLDOWN;
                events.push(PassiveEvent::DashReady);
            }
        }
        Species::Wolf => {
            out.begging = wolf_begging(snap, neighbours);
            out.wolf_armor_stage = wolf_armor_stage(input.wolf_armor_frac);
        }
        Species::Parrot => {
            out.can_shoulder = parrot_can_shoulder(
                snap, input.owner_on_ground, snap.in_water);
        }
        Species::Cat => {
            out.max_health = Some(cat_max_health(snap.tame));
            if snap.sitting && cat_sits_on_block(
                input.block_below, input.block_at_feet == "minecraft:lit_furnace")
            {
                events.push(PassiveEvent::SitOnBlock { pos: snap.pos.block_pos() });
            }
        }
        Species::Panda => {
            out.max_health = Some(panda_max_health(PandaGene::from_id(state.variant)));
        }
        Species::Turtle => {
            if turtle_can_lay(&sp.turtle, input.block_below,
                sp.turtle.home == Some(snap.pos.block_pos()))
            {
                sp.turtle.has_egg = false;
                sp.pregnant = false;
                events.push(PassiveEvent::LayTurtleEgg {
                    count: turtle_lay_egg_count(rng),
                });
            }
        }
        Species::Frog => {
            if frog_can_lay_spawn(sp.pregnant, snap.in_water, !input.solid_above) {
                sp.pregnant = false;
                events.push(PassiveEvent::LaySpawnBlock);
            }
        }
        _ => {}
    }

    // --- shared decision (panic/breed/tempt/follow/item cores) ---
    let water_spot = input.base.water_spot.or_else(|| {
        if snap.fire_ticks > 0 {
            let range = if snap.species == Species::Turtle { 7 } else { 5 };
            panic_water_pos(snap, range, input.solid_at_feet,
                |p| input.water_blocks.contains(&p))
        } else {
            None
        }
    });
    let base = PassiveTickInput {
        snap: input.base.snap,
        neighbours: input.base.neighbours,
        items: input.base.items,
        held_filter: input.base.held_filter,
        stack_limit: input.base.stack_limit,
        player_moved_fast: input.base.player_moved_fast,
        water_spot,
        land_spot: input.base.land_spot,
    };
    let mut decision = tick_passive_decision(&base, state, allay, rng);
    // Breed XP + fox-orb ordering ride with the child event.
    if decision.events.iter().any(|e| matches!(e, PassiveEvent::BreedChild { .. })) {
        push_breed_xp(&mut decision.events, snap.species,
                      input.mob_drops, rng);
        if snap.species == Species::Turtle {
            sp.turtle.has_egg = true;
            sp.pregnant = true;
        }
        if snap.species == Species::Frog {
            sp.pregnant = true;
        }
    }
    // Move, never clone: this merge runs per mob per tick
    // and cloning duplicated every decision event (incl.
    // `SpawnItem` / `AteHeldItem` item Strings and
    // `AlertNeighbours` id Vecs) only to drop the originals.
    // `append` keeps the exact order — species-phase events
    // first, then decision events — with no allocation.
    events.append(&mut decision.events);
    decision.events = events;
    out.decision = decision;
    if out.decision.handled {
        return out;
    }

    // --- species goals when nothing above handled movement ---
    let go = |out: &mut PassiveSpeciesOutput, goal: &'static str,
                  pos: Vec3, speed: f64| {
        out.decision.handled = true;
        out.decision.goal = goal;
        out.decision.move_to = Some((pos, speed));
        out.decision.events.push(PassiveEvent::MoveTo { pos, speed });
    };
    match snap.species {
        Species::Wolf => {
            if let Some((prey, _)) = nearest_neighbour_gated(
                snap, neighbours,
                |n| n.species.is_some_and(|s| wolf_prey(snap, s)),
                |_, d| d <= 256.0,
            ) {
                let pos = prey.pos;
                go(&mut out, "hunt", pos, 1.0);
            } else if out.begging {
                if let Some(p) = nearest_neighbour(snap, neighbours, |n| n.is_player) {
                    out.decision.look_at = Some(p.pos);
                }
            }
        }
        Species::Fox => {
            let snowy = state.variant == 1;
            if let Some((pred, _)) = nearest_neighbour_gated(
                snap, neighbours,
                |n| n.species.is_some_and(|s| fox_flees_predator(
                    s, input.trusted_hurt_by == Some(n.id))),
                |_, d| d <= 256.0,
            ) {
                let pos = flee_away_pos(snap.pos, pred.pos);
                go(&mut out, "flee", pos, snap.species.def().panic_speed);
            } else if let Some(attacker) = input.trusted_hurt_by.filter(|_| {
                fox_defends_trusted(state.trusted_player.is_some(), true,
                    state.trusted_player == input.trusted_hurt_by)
            }) {
                if let Some(n) = nearest_neighbour(snap, neighbours, |n| n.id == attacker) {
                    let pos = n.pos;
                    go(&mut out, "defend", pos, 1.0);
                }
            } else if let Some((prey, prey_dist_sqr)) = {
                // Priority first, then NEAREST of that
                // priority: the old `min_by_key(priority)`
                // ignored distance, so whichever equally
                // preferred prey sat first in the neighbour
                // list won -- a fox ran past a chicken 3
                // blocks away to chase one 12 blocks away
                // listed earlier (wolf/cat/axolotl hunts all
                // take the nearest). Equal priority AND
                // distance keeps the first listed, as
                // `min_by_key` did; the range test stays
                // `<= 256` so a NaN position is excluded,
                // and the one squared distance is reused
                // for the pounce check below.
                let mut best: Option<(u8, f64, &Neighbour)> = None;
                for n in neighbours {
                    if !n.alive || n.dimension != snap.dimension {
                        continue;
                    }
                    let Some(priority) = n.species.and_then(|s| {
                        fox_prey_priority(snowy, s, n.baby, !n.in_water)
                    }) else {
                        continue;
                    };
                    let dist_sqr = snap.pos.dist_sqr_guarded(n.pos);
                    if !(dist_sqr <= 256.0) {
                        continue;
                    }
                    if best.is_none_or(|(best_priority, best_dist_sqr, _)| {
                        priority < best_priority
                            || (priority == best_priority
                                && dist_sqr < best_dist_sqr)
                    }) {
                        best = Some((priority, dist_sqr, n));
                    }
                }
                best.map(|(_, dist_sqr, n)| (n, dist_sqr))
            } {
                let (pos, dist) = (prey.pos, prey_dist_sqr.sqrt());
                if fox_pounce_ready(dist, prey.pos.y <= snap.pos.y) {
                    out.decision.events.push(PassiveEvent::Jump);
                }
                go(&mut out, "hunt", pos, 1.0);
            } else if let Some((age, pos)) = input.berry_bush {
                if fox_can_harvest_berries(age, snap.pos.dist(pos)) {
                    go(&mut out, "harvest", pos, 1.0);
                }
            } else if fox_can_sleep(snap.day_time, input.threat_dist.is_some()) {
                out.decision.handled = true;
                out.decision.goal = "sleep";
            }
        }
        Species::Bee => {
            if let Some(t) = state.angry_at {
                if let Some((n, dist_sqr)) = nearest_neighbour_gated(
                    snap, neighbours,
                    |n| n.id == t && !n.creative_or_spectator,
                    |_, _| true,
                ) {
                    // Reuse the scan's squared distance
                    // instead of recomputing `dist()`.
                    let (pos, dist) = (n.pos, dist_sqr.sqrt());
                    if dist <= 1.5 {
                        bee_sting(&mut sp.bee, t, input.difficulty,
                            &mut out.decision.events);
                        out.decision.handled = true;
                        out.decision.goal = "sting";
                    } else {
                        go(&mut out, "attack", pos, 1.4);
                    }
                }
            } else if bee_can_enter_hive(&sp.bee, snap) {
                if let Some(hive) = sp.bee.hive {
                    go(&mut out, "enter_hive", hive.center(), 1.0);
                    if snap.pos.block_pos() == hive {
                        out.decision.events.push(PassiveEvent::HiveEntered);
                    }
                }
            } else if bees_stay_in_hive(snap.day_time, snap.raining) {
                if let Some(hive) = sp.bee.hive {
                    go(&mut out, "enter_hive", hive.center(), 1.0);
                }
            }
        }
        Species::Goat => {
            if input.ram_hit_block {
                if let Some(horn) = goat_horn_item(state.variant == 1, 2) {
                    out.decision.events.push(PassiveEvent::SpawnItem {
                        item: horn.into(), count: 1, pos: snap.pos,
                        velocity: Vec3::ZERO, pickup_delay: 10,
                    });
                }
            }
            if let (Some(pos), Some(_)) = (input.target_pos, input.target_species) {
                let dist = snap.pos.dist(pos);
                if goat_can_ram(dist, sp.cooldown, snap.on_ground,
                    input.target_line_of_sight)
                {
                    let (knockback, damage) = goat_ram_hit(state.variant == 1);
                    sp.cooldown = goat_ram_cooldown(state.variant == 1, rng);
                    if let Some(t) = snap.target {
                        out.decision.events.push(PassiveEvent::RamHit {
                            target: t, knockback, damage,
                        });
                    }
                    go(&mut out, "ram", pos, 1.0);
                }
            }
        }
        Species::Llama | Species::TraderLlama => {
            if let (Some(pos), Some(t)) = (input.target_pos, snap.target) {
                if llama_can_spit(snap.pos.dist(pos), sp.cooldown, true) {
                    sp.cooldown = LLAMA_SPIT_COOLDOWN;
                    out.decision.events.push(PassiveEvent::Spit { target: t });
                    out.decision.handled = true;
                    out.decision.goal = "spit";
                }
            }
            if !out.decision.handled {
                if let Some(head) = input.caravan_head {
                    if caravan_can_join(input.chain_length, snap.pos.dist(head)) {
                        go(&mut out, "caravan", head, 2.1);
                    }
                }
            }
        }
        Species::PolarBear => {
            // `polar_bear_hostile` is false for a baby, and
            // for a calm adult with no cub near, whatever
            // the nearest player is doing — yet the old arm
            // ran the full nearest-player scan (a distance
            // per player neighbour) every tick to learn
            // that. Gate the scan on the cheap half of the
            // rule; when it runs, the gated range reuses
            // the scan's squared distance instead of a
            // second `dist()` (angry bears keep the old
            // any-distance nearest, NaN position included).
            let angry = state.anger > 0;
            if !snap.baby && (angry || input.cub_near) {
                if let Some((p, _)) = nearest_neighbour_gated(
                    snap, neighbours,
                    |n| n.is_player && !n.creative_or_spectator,
                    |_, d| angry || d <= 256.0,
                ) {
                    let pos = p.pos;
                    out.decision.events.push(PassiveEvent::SetTarget(Some(p.id)));
                    go(&mut out, "attack", pos, 1.25);
                }
            }
        }
        Species::Panda => {
            // Only the worried gene ever flees, but the old
            // arm scanned every neighbour (a distance per
            // player) every tick for every panda and let
            // `panda_worried_avoids` discard it. Gate on
            // the gene first; the 8-block range rides the
            // scan's squared distance, no second `dist()`.
            if PandaGene::from_id(state.variant) == PandaGene::Worried {
                if let Some((p, _)) = nearest_neighbour_gated(
                    snap, neighbours,
                    |n| n.is_player,
                    |_, d| d <= 64.0,
                ) {
                    let pos = flee_away_pos(snap.pos, p.pos);
                    go(&mut out, "flee", pos, 1.0);
                }
            }
        }
        Species::Rabbit => {
            // Plan order: Panic (1) / Breed (2) / Tempt (3)
            // already ran in the shared decision, so a
            // carrot-holding player tempts instead of
            // scaring. AvoidPlayer + AvoidMonster (both 4,
            // player listed first) outrank RaidGarden (5).
            // An evil rabbit attacks players (melee 1.4)
            // instead of fleeing them, and never raids;
            // monster avoidance is plan-unconditional.
            // Creative/spectator never threaten (same rule
            // as fish avoid / fox flee).
            let evil = rabbit_is_evil(state.variant);
            let flee_pos = |threat_pos: Vec3| {
                flee_away_pos(snap.pos, threat_pos)
            };
            if evil {
                // Hostile targeting never selects a
                // creative/spectator player (same merged
                // non-threat flag the avoid arm below and
                // the anger forgiveness read).
                if let Some((p, _)) = nearest_neighbour_gated(
                    snap, neighbours,
                    |n| n.is_player && !n.creative_or_spectator,
                    |_, d| d <= 256.0,
                ) {
                    let pos = p.pos;
                    go(&mut out, "attack", pos, 1.4);
                }
            }
            if !out.decision.handled && !evil {
                if let Some((threat_pos, speed)) =
                    nearest_neighbour_gated(
                        snap, neighbours,
                        |n| n.is_player && !n.creative_or_spectator,
                        |_, _| true,
                    ).and_then(|(p, dist_sqr)| rabbit_avoid_player_speed(
                        dist_sqr.sqrt()).map(|s| (p.pos, s)))
                {
                    go(&mut out, "flee", flee_pos(threat_pos), speed);
                }
            }
            if !out.decision.handled {
                if let Some((threat_pos, speed)) =
                    input.nearest_monster_pos.and_then(|pos|
                        rabbit_avoid_monster_speed(snap.pos.dist(pos))
                            .map(|s| (pos, s)))
                {
                    go(&mut out, "flee", flee_pos(threat_pos), speed);
                }
            }
            if !out.decision.handled && !evil
                && rabbit_raid_garden(input.crop, input.crop_age)
            {
                if let Some(pos) = input.crop_pos {
                    go(&mut out, "raid_garden", pos, 1.0);
                }
            }
        }
        Species::Dolphin => {
            // Dolphin ground pickup is direct Horizon
            // `foxes::tick_dolphins` in the entities loot
            // pass in every build (single driver); the
            // facade pickup arm was deleted.
            if !out.decision.handled && out.treasure_ready {
                if let Some(pos) = input.treasure_pos {
                    go(&mut out, "treasure", pos, 1.0);
                }
            } else if !out.decision.handled && out.needs_air {
                go(&mut out, "breathe",
                    Vec3::new(snap.pos.x, snap.pos.y + 4.0, snap.pos.z), 1.0);
            }
        }
        Species::Axolotl => {
            // Cheap gate before the scan: eligibility
            // requires `cooldown <= 0`, so while the
            // post-kill rest runs (up to 2400 ticks) the
            // old arm iterated every neighbour every tick
            // only for the predicate to refuse each one.
            // The cooldown already counted down at the
            // tick head, so an entry cooldown of 1 still
            // hunts this tick, exactly as before.
            if sp.timer <= 0 && sp.cooldown <= 0 {
                if let Some((prey, _)) = nearest_neighbour_gated(
                    snap, neighbours,
                    |n| n.species.is_some_and(|s| axolotl_prey_eligible(
                        s, i64::from(sp.cooldown))),
                    |_, d| d <= 256.0,
                ) {
                    let pos = prey.pos;
                    // The hunting cooldown is the post-kill
                    // rest, NOT an acquisition cost: starting
                    // it here made `axolotl_prey_eligible`
                    // refuse the same prey next tick, so the
                    // hunt lasted exactly one tick and then
                    // rested 2400 ticks without ever reaching
                    // the prey. No prey-kill signal is fed to
                    // this tick yet (`helped_kill` is never
                    // set by `entities`), so the cooldown
                    // start stays owed to that signal; a
                    // restored/preset cooldown still gates
                    // eligibility above.
                    go(&mut out, "hunt", pos, 1.0);
                }
            }
        }
        Species::Frog => {
            // No `target_species` requirement: tongue prey
            // (small slime / magma cube) is hostile-lane, so
            // `entities` resolves it to `None` here and the
            // old `Some(prey)` gate made the tongue dead in
            // production however the prey flag was fed.
            if let Some(pos) = input.target_pos {
                let dist = snap.pos.dist(pos);
                if frog_can_eat(
                    input.target_small_slime_or_magma
                        || input.target_small_magma, dist)
                {
                    if dist <= FROG_EATING_DISTANCE {
                        out.decision.events.push(PassiveEvent::TongueEat {
                            target_species: input.target_species,
                        });
                        // Froglight only from a magma cube; a
                        // small slime is eaten for nothing.
                        if input.target_small_magma {
                            out.decision.events.push(PassiveEvent::SpawnItem {
                                item: froglight_for_variant(state.variant).into(),
                                count: 1, pos: snap.pos, velocity: Vec3::ZERO,
                                pickup_delay: 10,
                            });
                        }
                        out.decision.handled = true;
                        out.decision.goal = "tongue";
                    } else {
                        go(&mut out, "hunt", pos, 1.0);
                    }
                }
            }
        }
        Species::Turtle => {
            if sp.turtle.has_egg {
                if let Some(home) = sp.turtle.home {
                    // Already home: do not claim movement
                    // toward the same block — the lay-egg
                    // core above owns that tick, and
                    // unhandled lets stroll find sand. Away:
                    // return home. Gate on the block itself,
                    // not `turtle_walk_value(..) < 10.0`: the
                    // non-home score is raw light (up to 15,
                    // more in water), so in daylight it
                    // exceeds the home score of 10 and the
                    // value gate never fired.
                    if snap.pos.block_pos() != home {
                        go(&mut out, "return_home",
                            home.bottom_center(), 1.0);
                    }
                }
            }
        }
        Species::Bat => {
            let hurt = fresh_hurt;
            if bat_should_wake(&sp.bat, hurt, input.nearest_player_dist) {
                sp.bat.resting = false;
                sp.bat.rest_cooldown = 100;
            }
            if bat_can_rest(&sp.bat, input.solid_above, !snap.on_ground) {
                sp.bat.resting = true;
                out.decision.handled = true;
                out.decision.goal = "rest";
            } else if !sp.bat.resting {
                if sp.bat.rest_cooldown > 0 { sp.bat.rest_cooldown -= 1; }
                let pos = bat_flight_target(snap.pos, rng);
                go(&mut out, "fly", pos, 1.0);
            }
        }
        Species::SnowGolem => {
            if let (Some(pos), Some(t)) = (input.target_pos, snap.target) {
                if snow_golem_can_throw(snap.pos.dist(pos), sp.cooldown) {
                    sp.cooldown = SNOW_GOLEM_THROW_COOLDOWN;
                    out.decision.events.push(PassiveEvent::ThrowSnowball { target: t });
                    out.decision.handled = true;
                    out.decision.goal = "throw";
                }
            }
        }
        Species::Cod | Species::Salmon | Species::TropicalFish
        | Species::Pufferfish => {
            // AvoidPlayer (priority 2) outranks schooling
            // (4): a survival/adventure player inside the
            // plan range sends the fish directly away at
            // plan speed. Creative/spectator never threaten
            // (same rule as fox flee / armadillo threat);
            // out of water the flop/air cores own the fish,
            // no land flee. Panic (0) already ran in the
            // shared decision above, so no dual-driving.
            let threat = if snap.in_water {
                nearest_neighbour_gated(
                    snap, neighbours,
                    |n| n.is_player && !n.creative_or_spectator,
                    |_, _| true,
                ).and_then(|(p, dist_sqr)| fish_avoid_player_speed(
                    snap.species, dist_sqr.sqrt())
                    .map(|speed| (p.pos, speed)))
            } else {
                None
            };
            if let Some((threat_pos, speed)) = threat {
                let pos = flee_away_pos(snap.pos, threat_pos);
                go(&mut out, "flee", pos, speed);
            } else if is_schooling_fish(snap.species)
                && can_be_followed(snap.species, sp.school_size)
            {
                // School cap is a real gate, not a nominal
                // call: a full school (size >= max-1) takes
                // no follower.
                if let Some(leader) = input.school_leader {
                    if snap.pos.dist(leader) > 2.0 {
                        go(&mut out, "school", leader, 1.0);
                    }
                }
            }
        }
        Species::Sniffer => {
            if sp.cooldown <= 0 && sniffer_can_dig(input.block_below)
                && sniffer_can_mate_state(sp.sniffer_state)
            {
                sp.cooldown = 2400;
                sp.sniffer_state = SNIFFER_DIGGING;
                out.decision.events.push(PassiveEvent::DigUpSeed {
                    item: sniffer_seed(rng),
                });
                out.decision.handled = true;
                out.decision.goal = "dig";
            }
        }
        _ => {}
    }
    out
}

/// Player-interact inputs for [`interact_passive`].
pub struct PassiveInteractInput<'a> {
    pub snap: &'a Snapshot,
    pub player: u64,
    pub held: &'a str,
    pub creative: bool,
    pub sneaking: bool,
    pub dye_color: Option<u8>,
    /// Current leash holder runtime id (`Mob.leashed_by`
    /// as u64), `None` when unleashed OR when the saved
    /// holder is still a pending UUID (then `snap.leashed`
    /// is true and detach must not fire — see
    /// [`can_detach_leash`]). Caller sets this on every
    /// interact; `::new` defaults to unleashed.
    pub leash_holder: Option<u64>,
}
impl<'a> PassiveInteractInput<'a> {
    pub fn new(snap: &'a Snapshot, player: u64, held: &'a str) -> Self {
        Self {
            snap, player, held, creative: false, sneaking: false,
            dye_color: None,
            leash_holder: None,
        }
    }
}

/// One player right-click on a passive/neutral mob, in
/// branch order: parrot cookie, lead detach, allay use,
/// lead attach, panda decision, goat milk, collar dye
/// (cat + wolf), hurt-pet heal, tame, sit toggle, species
/// specials (milk/shear/dye/bucket/repair), feeding,
/// mount-temper. `entities` applies every event (item
/// rule on [`InteractResult`]) and keeps only the arms
/// with no facade event, run on `Pass`: saddle/chest/
/// ride/name-tag/armour/carpet/brush. Lead attach/detach
/// run before panda/allay-item arms so a (legacy/NBT-)
/// leashed panda can detach — pandas refuse a new lead
/// (`can_be_leashed`) — and a lead click never falls
/// into the panda feed arm; allay keeps priority because
/// non-sneak lead is its filter item (sneak lead = leash,
/// emitted here).
pub fn interact_passive(
    input: &PassiveInteractInput,
    state: &mut AnimalState,
    sp: &mut PassiveSpeciesState,
    allay: Option<&AllayState>,
    rng: &mut Rng,
    events: &mut Vec<PassiveEvent>,
) -> InteractResult {
    let snap = input.snap;
    let held = input.held;
    // Cookie first, ahead of lead/heal/tame/sit: wild or
    // tamed, owner or stranger, full health or hurt
    // (Bedrock `force_use`) it is lethal — except on a
    // shoulder (`is_riding` filter), where the feed does
    // not apply at all and the click falls through.
    if snap.species == Species::Parrot && !snap.riding
        && parrot_cookie_kills(held)
    {
        if !input.creative { events.push(PassiveEvent::ConsumeHeldItem); }
        events.push(PassiveEvent::Die);
        return InteractResult::Consumed;
    }
    // Detach before the allay/panda arms (entities order):
    // a leashed allay/panda must be detachable by its
    // holder; the owner guard keeps owner sit/filter
    // clicks working.
    if can_detach_leash(snap, input.leash_holder, input.player, held) {
        events.push(PassiveEvent::LeashDetached { player: input.player });
        return InteractResult::SuccessNoConsume;
    }
    if snap.species == Species::Allay {
        if let Some(ast) = allay {
            let holding_filter = state.held_item.is_some();
            let use_decision = allay_use_decision(
                ast, (!held.is_empty()).then_some(held),
                holding_filter, input.sneaking);
            return match use_decision {
                // No event on Pass: caller runs local arms
                // (name-tag) and must not see a phantom use.
                AllayUse::Pass | AllayUse::Name => {
                    InteractResult::Pass
                }
                // Sneak-lead: the leash decision is facade-
                // owned like every other species; caller
                // applies LeashAttached + consume. Already
                // leashed (incl. pending holder) = Pass.
                AllayUse::Leash => {
                    if !can_be_leashed(snap) {
                        return InteractResult::Pass;
                    }
                    events.push(PassiveEvent::LeashAttached {
                        player: input.player });
                    if !input.creative {
                        events.push(PassiveEvent::ConsumeHeldItem);
                    }
                    InteractResult::Consumed
                }
                _ => {
                    events.push(PassiveEvent::AllayUse(use_decision));
                    InteractResult::Consumed
                }
            };
        }
    }
    if held == "minecraft:lead" && can_be_leashed(snap) {
        events.push(PassiveEvent::LeashAttached { player: input.player });
        if !input.creative {
            events.push(PassiveEvent::ConsumeHeldItem);
        }
        return InteractResult::Consumed;
    }
    if snap.species == Species::Panda {
        // Panda interact is direct Horizon
        // `pandas::interact_panda` in `entities::interact_mob`;
        // this facade must not re-answer it with generic feed.
        return InteractResult::Pass;
    }
    if snap.species == Species::Goat && held == "minecraft:bucket"
        && goat_milkable(state.is_baby())
    {
        events.push(PassiveEvent::Milk { item: "minecraft:milk_bucket" });
        return InteractResult::Consumed;
    }
    if matches!(snap.species, Species::Cat | Species::Wolf)
        && snap.tame
        && snap.owner == Some(input.player)
    {
        if let Some(color) = cat_collar_dye(held) {
            events.push(PassiveEvent::CollarDyed { color });
            if !input.creative { events.push(PassiveEvent::ConsumeHeldItem); }
            return InteractResult::Consumed;
        }
    }
    // Hurt tamed pet fed by its owner heals before any
    // love/tame reading of the same food (the `interact_mob`
    // owner arm; +4 flat, consumer caps at max health).
    // Full-health feeding falls through to love below.
    // Parrot is deliberately absent: seeds do not heal a
    // parrot (its only Bedrock `healable` item is the
    // lethal cookie above), so owner seeds on a hurt
    // tamed parrot fall through to `Pass`, unconsumed.
    if matches!(snap.species, Species::Wolf | Species::Cat)
        && snap.tame && snap.owner == Some(input.player)
        && snap.health < snap.max_health && snap.species.is_food(held)
    {
        events.push(PassiveEvent::Heal { amount: 4.0 });
        if !input.creative { events.push(PassiveEvent::ConsumeHeldItem); }
        return InteractResult::Consumed;
    }
    let events_before_tame = events.len();
    let tamed = try_tame(snap, input.player, held, input.creative, rng, events);
    if tamed != InteractResult::Pass {
        // Mirror the newly-tamed parrot's ordered sit
        // (the `SitToggled` from `try_tame`) into the
        // facade state, so the next tick's sit arm and
        // `toggle_sit` read the same truth the caller
        // was told. Only this call's events count.
        if snap.species == Species::Parrot
            && events[events_before_tame..].iter().any(|ev| {
                matches!(ev, PassiveEvent::Tamed { .. })
            })
        {
            state.ordered_to_sit = true;
            state.sitting = true;
        }
        return tamed;
    }
    if held.is_empty() {
        if let Some(ev) = toggle_sit(snap, state, input.player) {
            events.push(ev);
            return InteractResult::SuccessNoConsume;
        }
    }
    let special = interact_special(
        snap, state, held, input.dye_color, input.creative, rng, events);
    if special != InteractResult::Pass {
        // ShearWool becomes the concrete wool drop for `entities`.
        for ev in events.iter_mut() {
            let shear = match ev {
                PassiveEvent::ShearWool { color, count } => Some((*color, *count)),
                _ => None,
            };
            if let Some((color, count)) = shear {
                *ev = PassiveEvent::SpawnItem {
                    item: wool_item(color).into(), count, pos: snap.pos,
                    velocity: Vec3::ZERO, pickup_delay: 10,
                };
            }
        }
        return special;
    }
    let fed = interact_feed(snap, state, input.player, held, input.creative, events);
    if fed != InteractResult::Pass {
        return fed;
    }
    // Temper-taming mount attempt (untamed horse family). Gated on the species
    // list, not `def().rideable` (llama/trader-llama are
    // rideable=false in the def table yet temper-tame by
    // riding; the old gate made their arm unreachable).
    // Camel is deliberately absent: Bedrock camels carry
    // `minecraft:is_tamed` from spawn, breed with
    // `require_tame: false`, and have no temper/tameable
    // component (BDS camel.json), so an empty-hand click
    // must `Pass` to the caller's saddle/ride arm instead
    // of rolling temper and emitting Tamed/MountRejected.
    // Caller mounts the player on `Tamed`/`MountRejected`
    // per its ride rules and on `Pass` for already-tame
    // mounts (saddle/ride stay local).
    if held.is_empty() && !snap.tame && !snap.baby
        && !state.is_baby()
        && matches!(snap.species,
            Species::Horse | Species::Donkey | Species::Mule
            | Species::Llama | Species::TraderLlama)
    {
        let max = if matches!(snap.species, Species::Llama | Species::TraderLlama) {
            LLAMA_MAX_TEMPER
        } else {
            HORSE_MAX_TEMPER
        };
        if mount_tame_roll(state.temper, max, rng) {
            events.push(PassiveEvent::Tamed { owner: input.player });
        } else {
            state.temper = modify_temper(state.temper, 5, max);
            events.push(PassiveEvent::MountRejected);
        }
        return InteractResult::SuccessNoConsume;
    }
    InteractResult::Pass
}

/// Damage through the passive rules: returns the amount `entities`
/// should actually apply (cat fall immunity, rolled armadillo,
/// allay totem), and records anger/panic/retaliation side effects.
#[allow(clippy::too_many_arguments)]
pub fn passive_damage(
    snap: &Snapshot,
    state: &mut AnimalState,
    sp: &mut PassiveSpeciesState,
    amount: f32,
    kind: DamageKind,
    attacker: Option<u64>,
    lethal: bool,
    game_time: i64,
    rng: &mut Rng,
    events: &mut Vec<PassiveEvent>,
) -> f32 {
    // NaN slipped `amount <= 0.0` below: it returned NaN
    // for the caller to subtract from health and still
    // started anger/panic/ink (and consumed a held totem
    // when the caller flagged it lethal). Corrupt damage
    // is no damage; +inf stays a lethal amount.
    if amount.is_nan() { return 0.0; }
    // Non-positive damage is no damage, whatever the caller
    // flagged `lethal` (e.g. absorption ate the whole hit on
    // an already-dead allay): it must not consume a held
    // totem. The post-reduction check below still catches
    // fall-immune cats whose positive hit reduces to 0.
    if amount <= 0.0 { return 0.0; }
    if snap.species == Species::Allay
        && allay_totem_saves(state.held_item.as_deref(), lethal)
    {
        state.held_item = None;
        state.held_count = 0;
        events.push(PassiveEvent::TotemSaved);
        return 0.0;
    }
    let mut amount = amount;
    if kind == DamageKind::Fall {
        amount = passive_fall_damage(snap.species, amount);
    }
    if snap.species == Species::Armadillo {
        amount = armadillo_reduce_damage(sp.roll_state, amount);
    }
    if amount <= 0.0 {
        return 0.0;
    }
    if snap.species == Species::Squid || snap.species == Species::GlowSquid {
        squid_ink(snap.species, &mut sp.cooldown, events);
    }
    if snap.species == Species::Axolotl && sp.timer <= 0
        && axolotl_play_dead(snap.health - amount, snap.in_water, rng)
    {
        sp.timer = AXOLOTL_PLAY_DEAD_TICKS;
        events.push(PassiveEvent::PlayDeadStarted);
    }
    // Attacker required, as in the species tick's fresh-hurt
    // arm: environmental damage (`attacker = None`) must not
    // start targetless anger (universal anger then reads it
    // as angry at every player).
    if attacker.is_some()
        && (persistent_anger(snap.species) || snap.species == Species::Bee)
    {
        let ev = start_anger(state, attacker, game_time, rng);
        events.push(ev);
    }
    if let Some(attacker) = attacker {
        // Pack alert needs neighbours: the tick path emits it.
        if snap.species == Species::Panda && !snap.baby {
            match panda_retaliation(
                PandaGene::from_id(state.variant), snap.difficulty_peaceful)
            {
                PandaRetaliation::None => {}
                PandaRetaliation::Once | PandaRetaliation::Continuous => {
                    events.push(PassiveEvent::SetTarget(Some(attacker)));
                }
            }
        }
    }
    // Same species rule as `wants_panic`: an armadillo
    // panics only from environmental causes. The damage
    // path used `causes_panic` alone, so a melee hit set
    // `panicking` here and the tick then fled a hit
    // `wants_panic` says never panics it.
    let panic_wanted = if snap.species == Species::Armadillo {
        kind.environmental()
    } else {
        kind.causes_panic()
    };
    if snap.species.def().panic_speed > 0.0 && panic_wanted {
        start_panic(snap, state, rng);
    }
    amount
}

/// Spawn/finalize inputs for [`passive_spawn_traits`].
#[derive(Clone, Debug, Default)]
pub struct PassiveSpawnInput {
    pub climate: Climate,
    pub white_biome: bool,
    pub gold_biome: bool,
    pub biome_temp: f64,
    pub full_moon: bool,
    pub worldgen_hut_cat: bool,
    pub saved_wool_color: Option<i64>,
    pub tame: bool,
}

/// Variant/attribute rolls `entities` applies at spawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PassiveSpawnTraits {
    pub variant: Option<u8>,
    pub wool_color: Option<u8>,
    pub temper_max: i32,
    pub llama_strength: i32,
    pub inventory_columns: i32,
    pub horse_health: f64,
    pub horse_speed: f64,
    pub horse_jump: f64,
    pub holds_item: bool,
    pub max_health: Option<f32>,
    pub egg_time: i32,
    pub scute_interval: i32,
    /// Spawn air seed ([`initial_air`]); folded by
    /// `apply_spawn_traits`, 0 for non-aquatic species.
    pub air: i32,
    /// Sniffer initial dig cooldown
    /// ([`sniffer_dig_cooldown`]); folded likewise.
    pub dig_cooldown: i32,
    pub baby_age: i32,
    pub turtle_egg_hatch_chance: f64,
}

pub fn passive_spawn_traits(
    species: Species, input: &PassiveSpawnInput, rng: &mut Rng,
) -> PassiveSpawnTraits {
    let mut t = PassiveSpawnTraits {
        baby_age: species.baby_age(),
        air: initial_air(species),
        turtle_egg_hatch_chance: turtle_egg_hatch_chance(0),
        ..Default::default()
    };
    match species {
        Species::Sheep => {
            t.wool_color = Some(match input.saved_wool_color {
                Some(v) => saved_sheep_color(Some(v)),
                None => sheep_color(input.climate, rng),
            });
        }
        Species::Rabbit => {
            t.variant = Some(rabbit_variant(input.white_biome, input.gold_biome, rng));
        }
        Species::Chicken => t.egg_time = chicken_egg_reset(rng),
        Species::Armadillo => t.scute_interval = armadillo_scute_interval(rng),
        Species::Sniffer => t.dig_cooldown = sniffer_dig_cooldown(rng),
        Species::Llama | Species::TraderLlama => {
            t.temper_max = LLAMA_MAX_TEMPER;
            t.llama_strength = llama_strength(rng);
            t.inventory_columns = llama_inventory_columns(t.llama_strength);
            t.variant = Some(rng.next_int(LLAMA_VARIANTS.len() as i32) as u8);
        }
        Species::Horse | Species::Donkey | Species::Mule => {
            t.temper_max = HORSE_MAX_TEMPER;
            t.horse_health = horse_attribute(rng, 15.0, 30.0);
            t.horse_speed = horse_attribute(rng, 0.1125, 0.3375);
            t.horse_jump = horse_attribute(rng, 0.4, 1.0);
        }
        Species::Fox => t.holds_item = fox_spawn_holds_item(rng),
        Species::Panda => {
            let gene = PandaGene::random(rng);
            t.variant = Some(panda_gene_id(gene));
            t.max_health = Some(panda_max_health(gene));
        }
        Species::Cat => {
            t.max_health = Some(cat_max_health(input.tame));
            // Always Some: leaving variant None kept the
            // caller's generic cat roll (0..=10) in place, so
            // a natural cat could roll black (10) on any
            // night, bypassing the full-moon/hut gate. Black
            // only for the worldgen hut cat or a full-moon
            // hit; otherwise the normal 0..=9 table (core
            // `spawn_variant`, same rule as `facade_state`).
            t.variant = Some(
                cat_black_variant(input.worldgen_hut_cat)
                    .unwrap_or_else(|| {
                        horizon_gameplay::cat_spawner::spawn_variant(
                            input.full_moon,
                            input.full_moon && rng.boolean(),
                            rng.next_int(
                                horizon_gameplay::cat_spawner::NORMAL_VARIANT_COUNT))
                    }));
        }
        Species::Tadpole => {
            t.variant = Some(tadpole_variant_for_biome_temp(input.biome_temp));
        }
        Species::Frog => {
            t.variant = Some(tadpole_variant_for_biome_temp(input.biome_temp));
        }
        _ => {}
    }
    t
}

/// Natural cat spawn inputs (server spawn pass).
pub struct CatSpawnInput<'a> {
    pub alive_players: &'a [Vec3],
    pub loaded_chunks: &'a [(i32, i32)],
    pub claimed_beds: &'a [BlockPos],
    pub cat_positions: &'a [Vec3],
    pub sections_to_village: i32,
    pub in_hut_structure: bool,
    pub full_moon: bool,
    pub worldgen_hut_cat: bool,
}

impl<'a> CatSpawnInput<'a> {
    /// Adoption constructor: players only; override the
    /// world facts (chunks/beds/cats/village/hut) per tick.
    /// Defaults take no cat (no beds, not in a hut).
    pub fn new(alive_players: &'a [Vec3]) -> Self {
        Self {
            alive_players, loaded_chunks: &[], claimed_beds: &[],
            cat_positions: &[], sections_to_village: 7,
            in_hut_structure: false, full_moon: false,
            worldgen_hut_cat: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatSpawn {
    pub pos: BlockPos,
    pub persistent: bool,
    pub kitten: bool,
    pub black_variant: Option<u8>,
}

impl CatSpawn {
    /// Bundle + traits for the spawned cat, ready to drop
    /// into `Mob.passive`: kitten age, black variant when
    /// rolled (else the normal 0..=9 variant table — black
    /// 10 is full-moon/hut only, never the normal roll),
    /// untamed max health. The caller still
    /// applies `pos`/`persistent` and consumes the traits.
    pub fn facade_state(&self, rng: &mut Rng)
        -> (PassiveFacadeState, PassiveSpawnTraits)
    {
        // Delegate the normal table to the single owner:
        // the old `next_int(11)` roll produced black (10)
        // on ~1/11 of ordinary spawns, bypassing the
        // full-moon/hut gate `black_variant` already decided.
        // `black_variant` is a pub field, so only the exact
        // black id is honoured: a stray `Some(200)` must not
        // put an invalid variant into state/traits, and a
        // stray `Some(3)` must not force a non-black variant
        // past the normal roll -- both fall through to it.
        let variant = match self.black_variant {
            Some(CAT_BLACK_VARIANT) => CAT_BLACK_VARIANT,
            _ => horizon_gameplay::cat_spawner::spawn_variant(
                false, false,
                rng.next_int(
                    horizon_gameplay::cat_spawner::NORMAL_VARIANT_COUNT)),
        };
        let mut state = PassiveFacadeState::default();
        if self.kitten {
            state.animal.age = Species::Cat.baby_age();
        }
        state.animal.variant = variant;
        let traits = PassiveSpawnTraits {
            variant: Some(variant),
            max_health: Some(cat_max_health(false)),
            baby_age: Species::Cat.baby_age(),
            ..Default::default()
        };
        (state, traits)
    }
}

/// World facts for ONE proposed cat candidate, measured
/// by the caller at the candidate position (phase 2 of
/// the cat contract). `claimed_beds` / `cat_positions`
/// may be world-wide slices — they are filtered around
/// the candidate inside; `sections_to_village` /
/// `in_hut_structure` must describe the candidate, not
/// the player (that is why this is a separate phase).
pub struct CatCandidateFacts<'a> {
    pub loaded_chunks: &'a [(i32, i32)],
    pub claimed_beds: &'a [BlockPos],
    pub cat_positions: &'a [Vec3],
    pub sections_to_village: i32,
    pub in_hut_structure: bool,
    pub full_moon: bool,
    pub worldgen_hut_cat: bool,
}

/// Phase 2: loaded-chunk check, then the Bedrock village
/// quota / swamp-hut rule for a proposed candidate. Ground/
/// feet/head solidity is NOT checked here — the caller
/// measures it at `pos` first (production does) and only
/// resolves a candidate that can stand there. Caller spawns
/// the returned cat once, at `pos` bottom-centre, with
/// `persistent` + `facade_state()`.
pub fn resolve_cat_candidate(
    pos: BlockPos,
    facts: &CatCandidateFacts,
    rng: &mut Rng,
) -> Option<CatSpawn> {
    if !cat_candidate_chunks(pos).iter()
        .all(|c| facts.loaded_chunks.contains(c))
    {
        return None;
    }
    let cats_in = |radius: f64| {
        let cats: Vec<[f64; 3]> = facts.cat_positions.iter()
            .map(|p| [p.x, p.y, p.z]).collect();
        horizon_gameplay::cat_spawner::cats_near_count(&cats, [pos.x, pos.y, pos.z], radius)
    };
    let beds = cat_occupied_beds(facts.claimed_beds, pos);
    let village_takes = bedrock_village_takes_cat(beds, cats_in(48.0));
    let hut_takes = hut_takes_cat(cats_in(16.0));
    let persistent = cat_spawn_decision(
        facts.sections_to_village, village_takes,
        facts.in_hut_structure, hut_takes)?;
    Some(CatSpawn {
        pos,
        persistent,
        kitten: cat_spawn_is_kitten(rng),
        black_variant: cat_black_variant(facts.worldgen_hut_cat)
            .or_else(|| cat_spawn_is_black(facts.full_moon, rng)
                .then_some(CAT_BLACK_VARIANT)),
    })
}

/// One tick of the natural cat spawner (one-call wrapper
/// over `propose` + [`resolve_cat_candidate`]): countdown
/// (delegated to vendored
/// `horizon_gameplay::cat_spawner::CatSpawner::due`),
/// candidate near a random player, loaded-chunk check,
/// then the Bedrock village quota / swamp-hut rule.
/// The scalar village/hut facts in `input` are taken as
/// describing the candidate area — new callers should
/// use the two-phase form and measure at the candidate.
pub fn tick_cat_spawner(
    spawner: &mut CatSpawner,
    input: &CatSpawnInput,
    rng: &mut Rng,
) -> Option<CatSpawn> {
    let pos = spawner.propose(input.alive_players, rng)?;
    resolve_cat_candidate(pos, &CatCandidateFacts {
        loaded_chunks: input.loaded_chunks,
        claimed_beds: input.claimed_beds,
        cat_positions: input.cat_positions,
        sections_to_village: input.sections_to_village,
        in_hut_structure: input.in_hut_structure,
        full_moon: input.full_moon,
        worldgen_hut_cat: input.worldgen_hut_cat,
    }, rng)
}

/// Post-phase breed confirmation with both parents' real state
/// (the parallel tick only sees the partner snapshot). Returns
/// the child/XP events, or `None` when the pair cannot mate.
pub fn confirm_breed_pair(
    a: &Snapshot,
    a_state: &AnimalState,
    b: &Neighbour,
    b_state: &AnimalState,
    mob_drops: bool,
    rng: &mut Rng,
) -> Option<Vec<PassiveEvent>> {
    if !can_mate(a, a_state, b, b_state) {
        return None;
    }
    let child = offspring_species(a.species, b.species?);
    let mut events = vec![
        PassiveEvent::BreedChild {
            species: child, partner: b.id,
            variant_from_parent: draws_parent_variant(child),
        },
        PassiveEvent::LoveHearts,
    ];
    push_breed_xp(&mut events, a.species, mob_drops, rng);
    Some(events)
}

/// Result of [`PassiveFacadeState::confirm_breed_outcome`]:
/// everything the caller applies, nothing re-rolled.
#[derive(Clone, Debug)]
pub struct PassiveBreedOutcome {
    pub child_species: Species,
    pub partner: u64,
    /// Child owner mirror (shared wolf/cat owner), if any.
    pub owner: Option<u64>,
    pub events: Vec<PassiveEvent>,
    pub child: PassiveFacadeState,
}

/// Gate D one-field adoption bundle: the three per-mob
/// states `entities::Mob` holds today as separate fields,
/// as ONE `Clone + Default` field
/// (`pub passive: PassiveFacadeState`). Drop-in swap, in
/// one diff (single owner — delete all three old fields,
/// keep no second holder):
/// - init: `PassiveFacadeState::from_parts(passive,
///   passive_species, Box::default())` from the values
///   `Mob::new` already seeds, or `::default()` plus
///   seeding through the `DerefMut` animal fields;
/// - `e.passive.<animal field/method>` unchanged
///   (`Deref`/`DerefMut` to [`AnimalState`]);
/// - `e.passive_species` -> `e.passive.species`,
///   `e.allay` -> `e.passive.allay` (still boxed, so
///   `Mob` size and `Clone` are unchanged);
/// - live calls `tick_passive_species(..)` /
///   `passive_damage(..)` -> `e.passive.tick(..)` /
///   `e.passive.damage(..)`, same functions and outputs,
///   so the swap alone is behaviour-identical.
/// One call per remaining path: `interact` /
/// `confirm_breed` / `spawn` / `child` (cat spawning is
/// server state over the horizon-gameplay core directly;
/// `CatSpawner::tick` + `CatSpawn::facade_state` here are
/// adapter/test surface; leash load is
/// `horizon_gameplay::leads::saved_leash`).
/// Adopting any of those must delete its inline
/// `entities` duplicate in the same diff and consume
/// every output field (Gate D); until then they stay
/// zero-caller — exact owed list in the module header.
/// Allay state is only
/// lent to the cores for allays, exactly as the free
/// functions expect.
#[derive(Clone, Debug, Default)]
pub struct PassiveFacadeState {
    pub animal: AnimalState,
    pub species: PassiveSpeciesState,
    pub allay: Box<AllayState>,
}
impl std::ops::Deref for PassiveFacadeState {
    type Target = AnimalState;
    fn deref(&self) -> &AnimalState { &self.animal }
}
impl std::ops::DerefMut for PassiveFacadeState {
    fn deref_mut(&mut self) -> &mut AnimalState {
        &mut self.animal
    }
}
impl PassiveFacadeState {
    /// Wrap the three states `entities` already seeds in
    /// `Mob::new` (the one-field swap's init).
    pub fn from_parts(animal: AnimalState,
                      species: PassiveSpeciesState,
                      allay: Box<AllayState>) -> Self {
        Self { animal, species, allay }
    }
    pub fn new_baby(species: Species) -> Self {
        // Air is deterministic, seed it here; the rolled
        // timers (egg/scute/dig) need an rng and are seeded
        // by `child`, the breed path that has one.
        let mut state = Self {
            animal: AnimalState::new_baby(species),
            ..Self::default()
        };
        state.species.air = initial_air(species);
        state
    }
    /// Per-mob tick ([`tick_passive_species`]).
    pub fn tick(&mut self, input: &PassiveSpeciesInput,
                rng: &mut Rng) -> PassiveSpeciesOutput {
        let allay = (input.base.snap.species == Species::Allay)
            .then_some(&mut *self.allay);
        tick_passive_species(input, &mut self.animal,
                             &mut self.species, allay, rng)
    }
    /// Player right-click ([`interact_passive`]).
    pub fn interact(&mut self, input: &PassiveInteractInput,
                    rng: &mut Rng,
                    events: &mut Vec<PassiveEvent>) -> InteractResult {
        let allay = (input.snap.species == Species::Allay)
            .then_some(&*self.allay);
        interact_passive(input, &mut self.animal,
                         &mut self.species, allay, rng, events)
    }
    /// Damage rules ([`passive_damage`]); returns applied amount.
    #[allow(clippy::too_many_arguments)]
    pub fn damage(&mut self, snap: &Snapshot, amount: f32,
                  kind: DamageKind, attacker: Option<u64>,
                  lethal: bool, game_time: i64, rng: &mut Rng,
                  events: &mut Vec<PassiveEvent>) -> f32 {
        passive_damage(snap, &mut self.animal, &mut self.species,
                       amount, kind, attacker, lethal, game_time,
                       rng, events)
    }
    /// Post-phase breed confirmation ([`confirm_breed_pair`])
    /// plus both parents' cooldown reset. ONE breed driver
    /// only (module header): call this on the lower runtime
    /// id BEFORE that step's facade tick, or not at all
    /// (tick `BreedChild` driver). After a tick breed the
    /// parents are on cooldown and this returns `None`, so
    /// both drivers can never spawn for the same pair.
    pub fn confirm_breed(&mut self, a: &Snapshot, b: &Neighbour,
                         other: &mut Self, mob_drops: bool,
                         rng: &mut Rng) -> Option<Vec<PassiveEvent>> {
        let events = confirm_breed_pair(
            a, &self.animal, b, &other.animal, mob_drops, rng)?;
        self.animal.after_breed(a.species);
        if let Some(bs) = b.species {
            other.animal.after_breed(bs);
        }
        Some(events)
    }
    /// [`confirm_breed`](Self::confirm_breed) with the
    /// whole caller contract in one value: spawn
    /// `outcome.child` exactly once (seeded bundle, baby
    /// age, parent variant/wool, fox trusted player),
    /// apply `outcome.events` (XP/hearts; the `BreedChild`
    /// event inside is the record, not a second spawn
    /// instruction), set the child's owner mirror to
    /// `outcome.owner`, and mirror both parents' cooldowns
    /// (already reset in their bundles). Sheep wool: the
    /// bundle carries a parent pick; a caller with the
    /// dye-mix table overrides `child.animal.wool_color`
    /// with the mix, as the tick driver does today.
    pub fn confirm_breed_outcome(
        &mut self, a: &Snapshot, b: &Neighbour,
        other: &mut Self, mob_drops: bool, rng: &mut Rng,
    ) -> Option<PassiveBreedOutcome> {
        // Capture love causes before confirm resets them
        // (fox trusted player).
        let cause = self.animal.love_cause
            .or(other.animal.love_cause);
        let events = self.confirm_breed(a, b, other, mob_drops, rng)?;
        let (child_species, partner) = events.iter().find_map(|e| {
            match e {
                PassiveEvent::BreedChild { species, partner, .. } =>
                    Some((*species, *partner)),
                _ => None,
            }
        })?;
        let mut child = Self::child(child_species, self, other, rng);
        if child_species == Species::Fox
            && child.animal.trusted_player.is_none()
        {
            child.animal.trusted_player = cause;
        }
        // Tameable offspring inherit the owner when both
        // parents share one (wolf/cat); otherwise wild.
        let owner = match (a.owner, b.owner) {
            (Some(x), Some(y)) if x == y
                && matches!(child_species,
                    Species::Wolf | Species::Cat) => Some(x),
            _ => None,
        };
        Some(PassiveBreedOutcome {
            child_species, partner, owner, events, child,
        })
    }
    /// Offspring state for a `BreedChild` event: baby age,
    /// panda gene via `inherit` (main + hidden) then
    /// `expressed`, parent-drawn variant / wool otherwise.
    pub fn child(species: Species, a: &Self, b: &Self,
                 rng: &mut Rng) -> Self {
        let mut child = Self::new_baby(species);
        if species == Species::Panda {
            let ga = PandaGene::from_id(a.animal.variant);
            let gb = PandaGene::from_id(b.animal.variant);
            let main = PandaGene::inherit(ga, gb, rng);
            let hidden = PandaGene::inherit(gb, ga, rng);
            child.animal.variant =
                panda_gene_id(PandaGene::expressed(main, hidden));
        } else if draws_parent_variant(species) {
            child.animal.variant = if rng.boolean() {
                a.animal.variant
            } else {
                b.animal.variant
            };
        }
        child.animal.wool_color = if rng.boolean() {
            a.animal.wool_color
        } else {
            b.animal.wool_color
        };
        // Fox kits trust the player who bred them (love
        // cause); capture before the parents' love reset
        // when going through `confirm_breed_outcome`.
        if species == Species::Fox {
            child.animal.trusted_player =
                a.animal.love_cause.or(b.animal.love_cause);
        }
        // Rolled spawn timers, drawn last so the variant/wool
        // draws above keep their order: without these a bred
        // chicken laid an egg the tick it grew up
        // (`egg_time == 0`), a bred armadillo shed scute on
        // its first tick (`timer == 0`) and a bred sniffer
        // dug immediately (`cooldown == 0`). Air is seeded
        // by `new_baby`.
        match species {
            Species::Chicken => {
                child.animal.egg_time = chicken_egg_reset(rng);
            }
            Species::Armadillo => {
                child.species.timer = armadillo_scute_interval(rng);
            }
            Species::Sniffer => {
                child.species.cooldown = sniffer_dig_cooldown(rng);
            }
            _ => {}
        }
        child
    }
    /// Spawn path in one call: roll [`passive_spawn_traits`]
    /// and fold them into a fresh bundle. The returned
    /// traits' attribute rolls (horse health/speed, llama
    /// strength, max health) stay caller-applied — consume
    /// them, do not drop them (Gate D output rule).
    pub fn spawn(species: Species, input: &PassiveSpawnInput,
                 rng: &mut Rng) -> (Self, PassiveSpawnTraits) {
        let traits = passive_spawn_traits(species, input, rng);
        let mut state = Self::default();
        state.apply_spawn_traits(&traits);
        (state, traits)
    }
    /// Fold [`passive_spawn_traits`] into this state (variant,
    /// wool, egg timer, scute timer, air, dig cooldown);
    /// attribute rolls (horse health/speed, llama strength,
    /// max health) stay caller-applied. The scute fold is
    /// load-bearing: without it `species.timer` stayed 0 and
    /// the first species tick shed a scute immediately
    /// (`entities` worked around it by re-setting the timer
    /// after this call — that duplicate is now redundant,
    /// same value, owed deletion in the entities lane).
    pub fn apply_spawn_traits(&mut self, traits: &PassiveSpawnTraits) {
        if let Some(v) = traits.variant {
            self.animal.variant = v;
        }
        if let Some(w) = traits.wool_color {
            self.animal.wool_color = w;
        }
        if traits.egg_time > 0 {
            self.animal.egg_time = traits.egg_time;
        }
        if traits.scute_interval > 0 {
            self.species.timer = traits.scute_interval;
        }
        if traits.air > 0 {
            self.species.air = traits.air;
        }
        if traits.dig_cooldown > 0 {
            self.species.cooldown = traits.dig_cooldown;
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh114_species_api {
    use super::*;

    fn snap(species: Species) -> Snapshot {
        Snapshot {
            id: 1, dimension: 0, yaw: 0.0, species, pos: Vec3::ZERO,
            velocity: Vec3::ZERO, width: 0.9, height: 1.4,
            health: 10.0, max_health: 20.0, age_ticks: 1000,
            on_ground: true, in_water: false, in_lava: false,
            fire_ticks: 0, no_ai: false, leashed: false, riding: false,
            sitting: false, tame: false, owner: None, baby: false,
            last_damage: None, last_attacker: None, target: None,
            nav_done: true, day_time: 1000, raining: false,
            thundering: false, mob_griefing: true,
            universal_anger: false, angry: false, difficulty_peaceful: false,
        }
    }

    #[test]
    fn species_tick_runs_every_tick_cores() {
        let mut rng = Rng::new(3);
        // Chicken: egg timer + slow fall.
        let mut chicken = snap(Species::Chicken);
        chicken.on_ground = false;
        chicken.velocity = Vec3::new(0.0, -1.0, 0.0);
        let base = PassiveTickInput {
            snap: &chicken, neighbours: &[], items: &[],
            held_filter: None, stack_limit: 64, player_moved_fast: false,
            water_spot: None, land_spot: None,
        };
        let input = PassiveSpeciesInput::new(&base);
        let mut state = AnimalState { egg_time: 1, ..Default::default() };
        let mut sp = PassiveSpeciesState::default();
        let out = tick_passive_species(&input, &mut state, &mut sp, None, &mut rng);
        assert!(out.decision.events.iter()
            .any(|e| matches!(e, PassiveEvent::LayEgg { .. })));
        assert_eq!(out.velocity_y, Some(-0.6));
        // Dolphin grace + treasure.
        let mut dolphin = snap(Species::Dolphin);
        dolphin.in_water = true;
        let swimmer = Neighbour {
            id: 9, dimension: 0, species: None, is_player: true,
            pos: Vec3::new(2.0, 0.0, 0.0), baby: false, tame: false,
            owner: None, alive: true, holding: None, sneaking: false,
            creative_or_spectator: false, in_water: true, swimming: true,
            in_love: false,
        };
        let base = PassiveTickInput {
            snap: &dolphin, neighbours: &[swimmer], items: &[],
            held_filter: None, stack_limit: 64, player_moved_fast: false,
            water_spot: None, land_spot: None,
        };
        let mut input = PassiveSpeciesInput::new(&base);
        input.treasure_pos = Some(Vec3::new(20.0, 0.0, 0.0));
        let mut sp = PassiveSpeciesState { fed: true, air: 100, ..Default::default() };
        let out = tick_passive_species(
            &input, &mut AnimalState::default(), &mut sp, None, &mut rng);
        assert_eq!(out.grace_player_ids, vec![9]);
        assert!(out.treasure_ready && out.needs_air);
    }

    #[test]
    fn interact_damage_spawn_and_cat_spawner() {
        let mut rng = Rng::new(5);
        let mut sp = PassiveSpeciesState::default();
        // Parrot cookie is lethal; goat milk; cat collar.
        let parrot = snap(Species::Parrot);
        let mut ev = Vec::new();
        assert_eq!(interact_passive(
            &PassiveInteractInput::new(&parrot, 7, "minecraft:cookie"),
            &mut AnimalState::default(), &mut sp, None, &mut rng, &mut ev),
            InteractResult::Consumed);
        assert!(ev.contains(&PassiveEvent::Die));
        let goat = snap(Species::Goat);
        let mut ev = Vec::new();
        assert_eq!(interact_passive(
            &PassiveInteractInput::new(&goat, 7, "minecraft:bucket"),
            &mut AnimalState::default(), &mut sp, None, &mut rng, &mut ev),
            InteractResult::Consumed);
        // Hurt tamed wolf fed by owner heals (+4, consumed),
        // not love; a stranger's food does not heal.
        let mut wolf = snap(Species::Wolf);
        wolf.tame = true;
        wolf.owner = Some(7);
        let mut ev = Vec::new();
        assert_eq!(interact_passive(
            &PassiveInteractInput::new(&wolf, 7, "minecraft:cooked_beef"),
            &mut AnimalState::default(), &mut sp, None, &mut rng, &mut ev),
            InteractResult::Consumed);
        assert!(ev.contains(&PassiveEvent::Heal { amount: 4.0 }));
        assert!(ev.contains(&PassiveEvent::ConsumeHeldItem));
        assert!(!ev.contains(&PassiveEvent::LoveHearts));
        let mut ev = Vec::new();
        interact_passive(
            &PassiveInteractInput::new(&wolf, 8, "minecraft:cooked_beef"),
            &mut AnimalState::default(), &mut sp, None, &mut rng, &mut ev);
        assert!(!ev.iter().any(|e| matches!(e, PassiveEvent::Heal { .. })));
        // Cat fall immunity + armadillo roll reduction.
        let cat = snap(Species::Cat);
        let mut ev = Vec::new();
        assert_eq!(passive_damage(&cat, &mut AnimalState::default(), &mut sp,
            10.0, DamageKind::Fall, None, false, 1000, &mut rng, &mut ev), 0.0);
        let armadillo = snap(Species::Armadillo);
        sp.roll_state = ARMADILLO_SCARED;
        assert_eq!(passive_damage(&armadillo, &mut AnimalState::default(),
            &mut sp, 10.0, DamageKind::Melee, Some(7), false, 1000,
            &mut rng, &mut ev), 5.0);
        // A held totem is only spent on a real lethal hit:
        // zero/negative damage flagged lethal (absorption ate
        // it, already-dead allay) keeps the totem and emits
        // nothing; a positive lethal hit still consumes it.
        let allay = snap(Species::Allay);
        let mut totem_state = AnimalState {
            held_item: Some("minecraft:totem_of_undying".into()),
            held_count: 1, ..AnimalState::default()
        };
        for amount in [0.0, -5.0] {
            let mut ev = Vec::new();
            assert_eq!(passive_damage(&allay, &mut totem_state, &mut sp,
                amount, DamageKind::Melee, Some(7), true, 1000,
                &mut rng, &mut ev), 0.0);
            assert!(ev.is_empty(), "{amount}: {ev:?}");
            assert_eq!(totem_state.held_item.as_deref(),
                Some("minecraft:totem_of_undying"));
            assert_eq!(totem_state.held_count, 1);
        }
        let mut ev = Vec::new();
        assert_eq!(passive_damage(&allay, &mut totem_state, &mut sp,
            10.0, DamageKind::Melee, Some(7), true, 1000,
            &mut rng, &mut ev), 0.0);
        assert!(ev.contains(&PassiveEvent::TotemSaved));
        assert!(totem_state.held_item.is_none());
        assert_eq!(totem_state.held_count, 0);
        // Spawn traits + cat spawner quota.
        let traits = passive_spawn_traits(
            Species::Llama, &PassiveSpawnInput::default(), &mut rng);
        assert!((1..=5).contains(&traits.llama_strength));
        assert_eq!(traits.inventory_columns, traits.llama_strength * 3);
        let mut spawner = CatSpawner::default();
        let players = [Vec3::new(0.0, 64.0, 0.0)];
        let chunks: Vec<(i32, i32)> = (-4..=4)
            .flat_map(|x| (-4..=4).map(move |z| (x, z))).collect();
        let beds: Vec<BlockPos> = (0..8)
            .map(|i| BlockPos::new(i, 64, 0)).collect();
        let input = CatSpawnInput {
            alive_players: &players, loaded_chunks: &chunks,
            claimed_beds: &beds, cat_positions: &[],
            sections_to_village: 0, in_hut_structure: false,
            full_moon: false, worldgen_hut_cat: false,
        };
        let spawn = spawner.tick(&input, &mut rng)
            .expect("8 beds take a village cat");
        assert!(!spawn.persistent);
        // Spawned cat drops into the bundle: variant in
        // range, kitten age iff rolled, traits consumed.
        let (cat_state, cat_traits) = spawn.facade_state(&mut rng);
        // No full moon / hut in this input, so the normal
        // roll must stay in 0..=9: black (10) here would
        // bypass the full-moon/hut gate.
        assert!(cat_state.animal.variant <= 9);
        let ordinary = CatSpawn {
            pos: BlockPos::new(0, 64, 0), persistent: false,
            kitten: false, black_variant: None,
        };
        let mut seen = [false; 10];
        for seed in 0..2_000u64 {
            let (st, _) = ordinary.facade_state(&mut Rng::new(seed));
            assert!(st.animal.variant <= 9,
                "seed {seed}: ordinary cat rolled black");
            seen[st.animal.variant as usize] = true;
        }
        assert!(seen.iter().all(|&v| v),
            "all normal variants 0..=9 reachable: {seen:?}");
        assert_eq!(cat_traits.variant, Some(cat_state.animal.variant));
        assert_eq!(cat_state.animal.is_baby(), spawn.kitten);
        assert_eq!(cat_traits.max_health, Some(cat_max_health(false)));
        let black = CatSpawn {
            pos: BlockPos::new(0, 64, 0), persistent: true,
            kitten: true, black_variant: Some(CAT_BLACK_VARIANT),
        };
        let (black_state, _) = black.facade_state(&mut rng);
        assert_eq!(black_state.animal.variant, CAT_BLACK_VARIANT);
        assert!(black_state.animal.is_baby());
        // Stray pub-field values are not a black roll: an
        // out-of-range or non-black `Some(..)` falls through
        // to the normal 0..=9 table, never into the state.
        for stray in [200u8, 3] {
            let stray_spawn = CatSpawn {
                black_variant: Some(stray), ..black };
            for seed in 0..64u64 {
                let (st, tr) = stray_spawn
                    .facade_state(&mut Rng::new(seed));
                assert!(st.animal.variant <= 9,
                    "stray {stray} seed {seed}: variant {}",
                    st.animal.variant);
                assert_eq!(tr.variant, Some(st.animal.variant));
            }
        }
        // Default input (players only) takes no cat.
        let mut idle = CatSpawner::default();
        assert!(idle.tick(&CatSpawnInput::new(&players), &mut rng).is_none());
    }

    #[test]
    fn parrot_cookie_and_tame_bedrock() {
        // All six Bedrock tame items at 0.33; seeds are
        // not tempt items, and non-seeds never tame.
        let seeds = [
            "minecraft:wheat_seeds", "minecraft:melon_seeds",
            "minecraft:pumpkin_seeds", "minecraft:beetroot_seeds",
            "minecraft:torchflower_seeds", "minecraft:pitcher_pod",
        ];
        for seed in seeds {
            assert!(Species::Parrot.is_food(seed), "{seed}");
            assert!(!Species::Parrot.is_tempt_item(seed), "{seed}");
            assert_eq!(tame_chance(Species::Parrot, seed), Some(0.33));
        }
        assert_eq!(tame_chance(Species::Parrot, "minecraft:cookie"), None);
        assert_eq!(tame_chance(Species::Parrot, "minecraft:wheat"), None);
        assert!(!Species::Parrot.def().can_breed);

        let mut sp = PassiveSpeciesState::default();
        // Cookie: wild + survival consumes and kills even
        // at full health (`force_use`); creative kills
        // without consuming; a stranger's cookie kills a
        // tamed parrot; a shoulder-riding parrot cannot
        // be cookie-fed at all (falls through, no events).
        let mut parrot = snap(Species::Parrot);
        parrot.health = parrot.max_health;
        let mut ev = Vec::new();
        let mut rng = Rng::new(5);
        assert_eq!(interact_passive(
            &PassiveInteractInput::new(&parrot, 7, "minecraft:cookie"),
            &mut AnimalState::default(), &mut sp, None, &mut rng, &mut ev),
            InteractResult::Consumed);
        assert_eq!(ev, vec![
            PassiveEvent::ConsumeHeldItem, PassiveEvent::Die]);
        let mut input = PassiveInteractInput::new(
            &parrot, 7, "minecraft:cookie");
        input.creative = true;
        let mut ev = Vec::new();
        assert_eq!(interact_passive(
            &input, &mut AnimalState::default(), &mut sp, None,
            &mut rng, &mut ev), InteractResult::Consumed);
        assert_eq!(ev, vec![PassiveEvent::Die]);
        let mut tamed = snap(Species::Parrot);
        tamed.tame = true;
        tamed.owner = Some(7);
        let mut ev = Vec::new();
        assert_eq!(interact_passive(
            &PassiveInteractInput::new(&tamed, 8, "minecraft:cookie"),
            &mut AnimalState::default(), &mut sp, None, &mut rng, &mut ev),
            InteractResult::Consumed);
        assert!(ev.contains(&PassiveEvent::Die));
        let mut riding = tamed.clone();
        riding.riding = true;
        let mut ev = Vec::new();
        assert_eq!(interact_passive(
            &PassiveInteractInput::new(&riding, 7, "minecraft:cookie"),
            &mut AnimalState::default(), &mut sp, None, &mut rng, &mut ev),
            InteractResult::Pass);
        assert!(ev.is_empty(), "shoulder parrot: {ev:?}");

        // Tame roll: both outcomes occur across seeds;
        // success consumes, tames, sits (event + state),
        // failure consumes with smoke and no sit/tame.
        let (mut saw_success, mut saw_failure) = (false, false);
        for seed in 0..200_u64 {
            let mut state = AnimalState::default();
            let mut ev = Vec::new();
            let mut rng = Rng::new(seed);
            assert_eq!(interact_passive(
                &PassiveInteractInput::new(
                    &parrot, 7, "minecraft:torchflower_seeds"),
                &mut state, &mut sp, None, &mut rng, &mut ev),
                InteractResult::Consumed);
            assert!(ev.contains(&PassiveEvent::ConsumeHeldItem));
            if ev.contains(&PassiveEvent::Tamed { owner: 7 }) {
                saw_success = true;
                assert!(ev.contains(
                    &PassiveEvent::SitToggled { sitting: true }));
                assert!(state.sitting && state.ordered_to_sit);
                assert_eq!(state.in_love, 0, "seeds never love");
            } else {
                saw_failure = true;
                assert!(ev.contains(&PassiveEvent::TameFailed));
                assert!(!ev.iter().any(|e| matches!(
                    e, PassiveEvent::SitToggled { .. })));
                assert!(!state.sitting && !state.ordered_to_sit);
            }
        }
        assert!(saw_success && saw_failure);
        // Already tamed: seeds are not a re-tame, a heal,
        // or love — owner feeding a hurt parrot passes
        // unconsumed; empty-hand owner toggles sit,
        // a stranger's empty hand does not.
        let mut hurt = tamed.clone();
        hurt.health = 2.0;
        hurt.max_health = 6.0;
        let mut state = AnimalState::default();
        let mut ev = Vec::new();
        assert_eq!(interact_passive(
            &PassiveInteractInput::new(&hurt, 7, "minecraft:wheat_seeds"),
            &mut state, &mut sp, None, &mut rng, &mut ev),
            InteractResult::Pass);
        assert!(ev.is_empty(), "seeds do not heal: {ev:?}");
        assert_eq!(state.in_love, 0);
        let mut ev = Vec::new();
        assert_eq!(interact_passive(
            &PassiveInteractInput::new(&tamed, 8, ""),
            &mut state, &mut sp, None, &mut rng, &mut ev),
            InteractResult::Pass);
        assert!(!state.sitting);
        let mut ev = Vec::new();
        assert_eq!(interact_passive(
            &PassiveInteractInput::new(&tamed, 7, ""),
            &mut state, &mut sp, None, &mut rng, &mut ev),
            InteractResult::SuccessNoConsume);
        assert_eq!(ev, vec![PassiveEvent::SitToggled { sitting: true }]);
        assert!(state.sitting && state.ordered_to_sit);
    }

    #[test]
    fn facade_bundle_adoption_path() {
        let mut rng = Rng::new(11);
        // Constructors: calm defaults, override after.
        let mut pig = Snapshot::new(1, Species::Pig, Vec3::ZERO, 0.9, 0.9, 10.0);
        pig.age_ticks = 1000;
        let mut mate = Neighbour::mob(2, Species::Pig, Vec3::new(1.0, 0.0, 0.0));
        mate.in_love = true;
        let player = Neighbour::player(7, Vec3::new(3.0, 0.0, 0.0));
        assert!(player.is_player && player.id == 7 && player.alive);
        let item = ItemSnapshot::new(0, "minecraft:carrot".into(), 1, Vec3::ZERO);
        assert_eq!(item.item, "minecraft:carrot");
        assert_eq!(item.count, 1);
        // Breed confirm through the bundle resets both parents.
        let mut a = PassiveFacadeState::default();
        a.animal.set_in_love(Some(7));
        let mut b = PassiveFacadeState::default();
        b.animal.set_in_love(Some(7));
        let events = a.confirm_breed(&pig, &mate, &mut b, true, &mut rng)
            .expect("both in love, in range");
        assert!(events.iter().any(|e| matches!(
            e, PassiveEvent::BreedChild { species: Species::Pig, .. })));
        assert_eq!(a.animal.age, 6_000);
        assert_eq!(b.animal.age, 6_000);
        // Child: baby age + panda gene expressed in range.
        let child = PassiveFacadeState::child(Species::Pig, &a, &b, &mut rng);
        assert!(child.animal.is_baby());
        let mut pa = PassiveFacadeState::default();
        pa.variant = panda_gene_id(PandaGene::Brown);
        let cub = PassiveFacadeState::child(Species::Panda, &pa, &pa, &mut rng);
        assert!(cub.animal.variant
            <= panda_gene_id(PandaGene::Aggressive));
        // Gene id mapping round-trips (single source).
        for gene in [PandaGene::Normal, PandaGene::Lazy,
                     PandaGene::Worried, PandaGene::Playful,
                     PandaGene::Brown, PandaGene::Weak,
                     PandaGene::Aggressive] {
            assert_eq!(PandaGene::from_id(panda_gene_id(gene)), gene);
        }
        // Spawn path in one call; traits consumed, not dropped.
        let (hen, traits) = PassiveFacadeState::spawn(
            Species::Chicken, &PassiveSpawnInput::default(), &mut rng);
        assert_eq!(hen.animal.egg_time, traits.egg_time);
        assert!(hen.animal.egg_time > 0);
        assert_eq!(traits.baby_age, Species::Chicken.baby_age());
        // One-field swap init + Deref drop-in: the values
        // `entities` seeds today wrap unchanged, and animal
        // fields/methods read through the bundle directly.
        let mut wrapped = PassiveFacadeState::from_parts(
            AnimalState { egg_time: 42, wool_color: 3,
                          variant: 1, ..Default::default() },
            PassiveSpeciesState::default(), Box::default());
        assert_eq!(wrapped.egg_time, 42);
        assert_eq!(wrapped.wool_color, 3);
        assert_eq!(wrapped.variant, 1);
        assert!(!wrapped.is_baby());
        wrapped.set_in_love(Some(player.id));
        assert_eq!(wrapped.in_love, 600);
        assert_eq!(wrapped.love_cause, Some(7));
        // Tick + damage through the bundle (cat fall immunity).
        let neighbours = [mate];
        let base = PassiveTickInput::new(&pig, &neighbours);
        let input = PassiveSpeciesInput::new(&base);
        // Tick output consumed field by field (Gate D: no
        // adopted-but-unconsumed output), calm pig values.
        let out = a.tick(&input, &mut rng);
        assert_eq!(out.speed_scale, 1.0);
        assert_eq!(out.velocity_y, None);
        assert!(!out.despawn && !out.begging);
        assert!(out.grace_player_ids.is_empty());
        assert_eq!(out.puff_state, 0);
        assert_eq!(out.roll_state, 0);
        assert!(!out.shivering && !out.needs_air);
        assert!(!out.treasure_ready && !out.can_shoulder);
        assert_eq!(out.wolf_armor_stage, 0);
        assert_eq!(out.max_health, None);
        assert_eq!(out.seat_offset, None);
        assert!(!out.decision.events.iter().any(|e| matches!(
            e, PassiveEvent::BreedChild { .. }
                | PassiveEvent::LayEgg { .. })));
        let cat = Snapshot::new(3, Species::Cat, Vec3::ZERO, 0.6, 0.7, 10.0);
        let mut ev = Vec::new();
        assert_eq!(a.damage(&cat, 10.0, DamageKind::Fall, None,
                            false, 1000, &mut rng, &mut ev), 0.0);
    }

    #[test]
    fn spawn_state_seeding_no_instant_first_tick() {
        // Regression: facade spawn constructors dropped the
        // rolled scute timer and never seeded air / dig
        // cooldown, so tick one shed scute, dug, or read as
        // suffocating. `entities::Mob::new` seeding masked
        // it on the natural-spawn path only.
        let mut rng = Rng::new(23);
        let input = PassiveSpawnInput::default();
        // Armadillo: scute timer folded, no shed on tick one.
        let (mut armadillo, traits) = PassiveFacadeState::spawn(
            Species::Armadillo, &input, &mut rng);
        assert!(traits.scute_interval > 0);
        assert_eq!(armadillo.species.timer, traits.scute_interval);
        let snap = Snapshot::new(
            1, Species::Armadillo, Vec3::ZERO, 0.7, 0.65, 12.0);
        let base = PassiveTickInput::new(&snap, &[]);
        let out = armadillo.tick(
            &PassiveSpeciesInput::new(&base), &mut rng);
        assert!(!out.decision.events.iter()
            .any(|e| matches!(e, PassiveEvent::ShedScute)));
        // Sniffer: dig cooldown folded in the entities
        // seeding range, no dig on tick one over grass.
        let (mut sniffer, traits) = PassiveFacadeState::spawn(
            Species::Sniffer, &input, &mut rng);
        assert!((600..=2400).contains(&traits.dig_cooldown));
        assert_eq!(sniffer.species.cooldown, traits.dig_cooldown);
        let snap = Snapshot::new(
            1, Species::Sniffer, Vec3::ZERO, 1.9, 1.75, 14.0);
        let base = PassiveTickInput::new(&snap, &[]);
        let mut species_input = PassiveSpeciesInput::new(&base);
        species_input.block_below = "minecraft:grass_block";
        let out = sniffer.tick(&species_input, &mut rng);
        assert!(!out.decision.events.iter()
            .any(|e| matches!(e, PassiveEvent::DigUpSeed { .. })));
        // Aquatic air seeds match the tick capacities, and a
        // fresh dolphin in water does not need air yet.
        for (species, air) in [
            (Species::Cod, FISH_MAX_AIR),
            (Species::Tadpole, FISH_MAX_AIR),
            (Species::Dolphin, DOLPHIN_MAX_AIR),
            (Species::Axolotl, AXOLOTL_MAX_AIR),
            (Species::Pig, 0),
        ] {
            let (state, traits) =
                PassiveFacadeState::spawn(species, &input, &mut rng);
            assert_eq!(traits.air, air, "{species:?}");
            assert_eq!(state.species.air, air, "{species:?}");
            assert_eq!(initial_air(species), air, "{species:?}");
        }
        let (mut dolphin, _) = PassiveFacadeState::spawn(
            Species::Dolphin, &input, &mut rng);
        let mut snap = Snapshot::new(
            1, Species::Dolphin, Vec3::ZERO, 0.9, 0.6, 10.0);
        snap.in_water = true;
        let base = PassiveTickInput::new(&snap, &[]);
        let out = dolphin.tick(
            &PassiveSpeciesInput::new(&base), &mut rng);
        assert!(!out.needs_air);
        // Bred children seed the same timers/air: no egg on
        // the grow-up tick, no instant scute/dig, fish air.
        let parent = PassiveFacadeState::default();
        let chick = PassiveFacadeState::child(
            Species::Chicken, &parent, &parent, &mut rng);
        assert!(chick.animal.is_baby());
        assert!(chick.animal.egg_time > 0);
        let pup = PassiveFacadeState::child(
            Species::Armadillo, &parent, &parent, &mut rng);
        assert!(pup.species.timer > 0);
        let snifflet = PassiveFacadeState::child(
            Species::Sniffer, &parent, &parent, &mut rng);
        assert!((600..=2400).contains(&snifflet.species.cooldown));
        let fry = PassiveFacadeState::child(
            Species::Cod, &parent, &parent, &mut rng);
        assert_eq!(fry.species.air, FISH_MAX_AIR);
        assert_eq!(
            PassiveFacadeState::new_baby(Species::Axolotl).species.air,
            AXOLOTL_MAX_AIR);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave5_caller_contract {
    use super::*;

    fn snap(species: Species) -> Snapshot {
        Snapshot::new(1, species, Vec3::ZERO, 0.9, 0.9, 10.0)
    }
    fn click(
        st: &mut PassiveFacadeState, snap: &Snapshot,
        player: u64, held: &str,
    ) -> (InteractResult, Vec<PassiveEvent>) {
        let mut rng = Rng::new(7);
        let mut ev = Vec::new();
        let r = st.interact(
            &PassiveInteractInput::new(snap, player, held),
            &mut rng, &mut ev);
        (r, ev)
    }

    #[test]
    fn can_be_leashed_species_table() {
        // Horizon `mobs::leash::can_be_leashed` refusal set,
        // facade species only: bat, panda, turtle, fish,
        // tadpole. Golems/squid/dolphin DO take a lead —
        // the old facade table refused them while the live
        // `entities` arm attached to everything but
        // villager/trader, fish included.
        let refused = [
            Species::Bat, Species::Panda, Species::Turtle,
            Species::Cod, Species::Salmon,
            Species::TropicalFish, Species::Pufferfish,
            Species::Tadpole,
        ];
        for species in Species::ALL {
            assert_eq!(can_be_leashed(&snap(*species)),
                       !refused.contains(species),
                       "{}", species.name());
        }
        // Interact level: a lead click on a refused species
        // passes with no events (caller must not attach),
        // on a golem/squid/dolphin it attaches + consumes.
        let mut st = PassiveFacadeState::default();
        for species in refused {
            let (r, ev) = click(&mut st, &snap(species), 7,
                                "minecraft:lead");
            assert_eq!(r, InteractResult::Pass,
                       "{}", species.name());
            assert!(ev.is_empty(), "{}", species.name());
        }
        for species in [Species::IronGolem, Species::SnowGolem,
                        Species::Squid, Species::GlowSquid,
                        Species::Dolphin, Species::Axolotl] {
            let (r, ev) = click(&mut st, &snap(species), 7,
                                "minecraft:lead");
            assert_eq!(r, InteractResult::Consumed,
                       "{}", species.name());
            assert!(ev.contains(
                &PassiveEvent::LeashAttached { player: 7 }),
                "{}", species.name());
            assert!(ev.contains(&PassiveEvent::ConsumeHeldItem),
                    "{}", species.name());
        }
    }

    #[test]
    fn angry_wolf_refuses_leash() {
        // Calm wolf takes a lead; angry wolf refuses it
        // (Horizon wolf leash rule), tame or not. The
        // refusal is wolf-only: `angry` on another species
        // does not block its lead.
        let calm = snap(Species::Wolf);
        assert!(!calm.angry, "Snapshot::new defaults calm");
        assert!(can_be_leashed(&calm));
        let mut angry = snap(Species::Wolf);
        angry.angry = true;
        assert!(!can_be_leashed(&angry));
        angry.tame = true;
        angry.owner = Some(7);
        assert!(!can_be_leashed(&angry),
                "tame angry wolf still refuses");
        let mut pig = snap(Species::Pig);
        pig.angry = true;
        assert!(can_be_leashed(&pig), "wolf-only refusal");
        // Interact level: lead click on the angry wolf
        // passes with no events (caller must not attach
        // or consume); once calm the same click attaches.
        let mut st = PassiveFacadeState::default();
        let (r, ev) = click(&mut st, &angry, 7, "minecraft:lead");
        assert_eq!(r, InteractResult::Pass);
        assert!(ev.is_empty(), "{ev:?}");
        let (r, ev) = click(&mut st, &calm, 7, "minecraft:lead");
        assert_eq!(r, InteractResult::Consumed);
        assert!(ev.contains(
            &PassiveEvent::LeashAttached { player: 7 }));
        assert!(ev.contains(&PassiveEvent::ConsumeHeldItem));
    }

    #[test]
    fn leash_attach_detach_contract() {
        let pig = snap(Species::Pig);
        let mut st = PassiveFacadeState::default();
        // Attach: sole signals are LeashAttached + consume.
        let (r, ev) = click(&mut st, &pig, 7, "minecraft:lead");
        assert_eq!(r, InteractResult::Consumed);
        assert!(ev.contains(&PassiveEvent::LeashAttached { player: 7 }));
        assert!(ev.contains(&PassiveEvent::ConsumeHeldItem));
        // Creative attach consumes nothing.
        let mut rng = Rng::new(7);
        let mut ev = Vec::new();
        let mut input = PassiveInteractInput::new(&pig, 7, "minecraft:lead");
        input.creative = true;
        assert_eq!(st.interact(&input, &mut rng, &mut ev),
                   InteractResult::Consumed);
        assert!(!ev.contains(&PassiveEvent::ConsumeHeldItem));
        // Detach by holder, empty hand: LeashDetached only,
        // no lead SpawnItem alongside (caller drops it).
        let mut leashed = snap(Species::Pig);
        leashed.leashed = true;
        let mut input = PassiveInteractInput::new(&leashed, 7, "");
        input.leash_holder = Some(7);
        let mut ev = Vec::new();
        assert_eq!(st.interact(&input, &mut rng, &mut ev),
                   InteractResult::SuccessNoConsume);
        assert_eq!(ev, vec![PassiveEvent::LeashDetached { player: 7 }]);
        // Wrong holder and pending-UUID holder never detach.
        for holder in [Some(8), None] {
            let mut input = PassiveInteractInput::new(&leashed, 7, "");
            input.leash_holder = holder;
            let mut ev = Vec::new();
            assert_eq!(st.interact(&input, &mut rng, &mut ev),
                       InteractResult::Pass);
            assert!(ev.is_empty());
        }
        // Already leashed: a second lead does not re-attach.
        let (r, ev) = click(&mut st, &leashed, 7, "minecraft:lead");
        assert_eq!(r, InteractResult::Pass);
        assert!(ev.is_empty());
        // Leashed panda detaches (detach precedes panda arm).
        let mut panda = snap(Species::Panda);
        panda.leashed = true;
        let mut input = PassiveInteractInput::new(&panda, 7, "");
        input.leash_holder = Some(7);
        let mut ev = Vec::new();
        assert_eq!(st.interact(&input, &mut rng, &mut ev),
                   InteractResult::SuccessNoConsume);
        assert!(ev.contains(&PassiveEvent::LeashDetached { player: 7 }));
        // Owner holder click on a pet is sit, not detach.
        let mut wolf = snap(Species::Wolf);
        wolf.tame = true;
        wolf.owner = Some(7);
        wolf.leashed = true;
        wolf.health = wolf.max_health;
        let mut input = PassiveInteractInput::new(&wolf, 7, "");
        input.leash_holder = Some(7);
        let mut ev = Vec::new();
        st.interact(&input, &mut rng, &mut ev);
        assert!(ev.iter().any(|e| matches!(
            e, PassiveEvent::SitToggled { .. })));
        assert!(!ev.iter().any(|e| matches!(
            e, PassiveEvent::LeashDetached { .. })));
        // Strider, like pig, detaches: its mount is
        // saddle-gated, so it is NOT in
        // `leash_detach_blocked_by_mount` (the live
        // `entities::is_rideable` copy gets this wrong).
        let mut strider = snap(Species::Strider);
        strider.leashed = true;
        let mut input = PassiveInteractInput::new(&strider, 7, "");
        input.leash_holder = Some(7);
        let mut ev = Vec::new();
        assert_eq!(st.interact(&input, &mut rng, &mut ev),
                   InteractResult::SuccessNoConsume);
        assert_eq!(ev, vec![PassiveEvent::LeashDetached { player: 7 }]);
        // Rideable holder click mounts (temper), no detach.
        let mut horse = snap(Species::Horse);
        horse.leashed = true;
        let mut input = PassiveInteractInput::new(&horse, 7, "");
        input.leash_holder = Some(7);
        let mut ev = Vec::new();
        st.interact(&input, &mut rng, &mut ev);
        assert!(!ev.iter().any(|e| matches!(
            e, PassiveEvent::LeashDetached { .. })));
    }

    #[test]
    fn interact_item_and_species_contract() {
        let mut st = PassiveFacadeState::default();
        // Sheep shear: wool drop + DamageHeldItem, no consume.
        let sheep = snap(Species::Sheep);
        let (r, ev) = click(&mut st, &sheep, 7, "minecraft:shears");
        assert_eq!(r, InteractResult::SuccessNoConsume);
        assert!(ev.contains(&PassiveEvent::DamageHeldItem));
        assert!(!ev.contains(&PassiveEvent::ConsumeHeldItem));
        assert!(ev.iter().any(|e| matches!(
            e, PassiveEvent::SpawnItem { item, .. }
                if item.ends_with("_wool"))));
        // Creative shear damages nothing.
        let mut st2 = PassiveFacadeState::default();
        let mut rng = Rng::new(7);
        let mut ev = Vec::new();
        let mut input =
            PassiveInteractInput::new(&sheep, 7, "minecraft:shears");
        input.creative = true;
        st2.interact(&input, &mut rng, &mut ev);
        assert!(!ev.contains(&PassiveEvent::DamageHeldItem));
        // Creative tame attempt consumes nothing.
        let wolf = snap(Species::Wolf);
        let mut ev = Vec::new();
        let mut input =
            PassiveInteractInput::new(&wolf, 7, "minecraft:bone");
        input.creative = true;
        assert_eq!(st.interact(&input, &mut rng, &mut ev),
                   InteractResult::Consumed);
        assert!(!ev.contains(&PassiveEvent::ConsumeHeldItem));
        // Wolf collar dye by owner (was cat-only).
        let mut wolf = snap(Species::Wolf);
        wolf.tame = true;
        wolf.owner = Some(7);
        wolf.health = wolf.max_health;
        let (r, ev) = click(&mut st, &wolf, 7, "minecraft:red_dye");
        assert_eq!(r, InteractResult::Consumed);
        assert!(ev.contains(
            &PassiveEvent::CollarDyed { color: "red" }));
        // Camel owner sit toggle; ridden camel does not sit.
        let mut camel = snap(Species::Camel);
        camel.tame = true;
        camel.owner = Some(7);
        let (r, ev) = click(&mut st, &camel, 7, "");
        assert_eq!(r, InteractResult::SuccessNoConsume);
        assert!(ev.contains(
            &PassiveEvent::SitToggled { sitting: true }));
        camel.riding = true;
        let (_, ev) = click(&mut st, &camel, 7, "");
        assert!(!ev.iter().any(|e| matches!(
            e, PassiveEvent::SitToggled { .. })));
        // Llama mount-temper arm is reachable (def.rideable
        // is false for llamas); temper 0 always rejects.
        let llama = snap(Species::Llama);
        let mut st3 = PassiveFacadeState::default();
        let (r, ev) = click(&mut st3, &llama, 7, "");
        assert_eq!(r, InteractResult::SuccessNoConsume);
        assert!(ev.contains(&PassiveEvent::MountRejected));
        assert_eq!(st3.animal.temper, 5);
        // Untamed camel empty-hand passes: Bedrock camels
        // are always `is_tamed`, breed `require_tame:
        // false`, and have no temper roll, so no
        // Tamed/MountRejected and no temper gain here;
        // the caller's saddle/ride arm owns the click.
        let camel = snap(Species::Camel);
        let mut st_camel = PassiveFacadeState::default();
        let (r, ev) = click(&mut st_camel, &camel, 7, "");
        assert_eq!(r, InteractResult::Pass);
        assert!(ev.is_empty(), "{ev:?}");
        assert_eq!(st_camel.animal.temper, 0);
        // Baby mount attempt passes.
        let mut baby = snap(Species::Horse);
        baby.baby = true;
        let (r, _) = click(&mut st3, &baby, 7, "");
        assert_eq!(r, InteractResult::Pass);
    }

    #[test]
    fn allay_interact_contract() {
        let allay = snap(Species::Allay);
        let mut st = PassiveFacadeState::default();
        let mut rng = Rng::new(7);
        // Pass and sneak name-tag: Pass with NO events, so
        // the caller runs its local name-tag arm.
        for (held, sneak) in [("", false),
                              ("minecraft:name_tag", true)] {
            let mut input =
                PassiveInteractInput::new(&allay, 7, held);
            input.sneaking = sneak;
            let mut ev = Vec::new();
            assert_eq!(st.interact(&input, &mut rng, &mut ev),
                       InteractResult::Pass);
            assert!(ev.is_empty(), "{held}");
        }
        // Sneak lead leashes like every other species.
        let mut input =
            PassiveInteractInput::new(&allay, 7, "minecraft:lead");
        input.sneaking = true;
        let mut ev = Vec::new();
        assert_eq!(st.interact(&input, &mut rng, &mut ev),
                   InteractResult::Consumed);
        assert!(ev.contains(&PassiveEvent::LeashAttached { player: 7 }));
        assert!(ev.contains(&PassiveEvent::ConsumeHeldItem));
        // Non-sneak lead is the filter item, not a leash.
        let (r, ev) = click(&mut st, &allay, 7, "minecraft:lead");
        assert_eq!(r, InteractResult::Consumed);
        assert!(ev.contains(
            &PassiveEvent::AllayUse(AllayUse::GiveItem)));
    }

    #[test]
    fn cat_two_phase_contract() {
        let mut rng = Rng::new(9);
        let players = [Vec3::new(0.0, 64.0, 0.0)];
        let mut spawner = CatSpawner::default();
        let pos = spawner.propose(&players, &mut rng)
            .expect("first tick proposes");
        // Countdown consumed: no second proposal this attempt.
        assert!(spawner.propose(&players, &mut rng).is_none());
        let (cx, cz) = (pos.x >> 4, pos.z >> 4);
        let chunks: Vec<(i32, i32)> = (cx - 2..=cx + 2)
            .flat_map(|x| (cz - 2..=cz + 2).map(move |z| (x, z)))
            .collect();
        let beds: Vec<BlockPos> = (0..8)
            .map(|i| BlockPos::new(pos.x + i, pos.y, pos.z))
            .collect();
        let facts = CatCandidateFacts {
            loaded_chunks: &chunks, claimed_beds: &beds,
            cat_positions: &[], sections_to_village: 0,
            in_hut_structure: false, full_moon: false,
            worldgen_hut_cat: false,
        };
        let spawn = resolve_cat_candidate(pos, &facts, &mut rng)
            .expect("8 beds at candidate take a village cat");
        assert_eq!(spawn.pos, pos);
        assert!(!spawn.persistent);
        // Quota full at the candidate (2 cats / 8 beds).
        let cats = [pos.bottom_center(), pos.bottom_center()];
        let full = CatCandidateFacts {
            cat_positions: &cats, ..CatCandidateFacts {
                loaded_chunks: &chunks, claimed_beds: &beds,
                cat_positions: &[], sections_to_village: 0,
                in_hut_structure: false, full_moon: false,
                worldgen_hut_cat: false,
            }
        };
        assert!(resolve_cat_candidate(pos, &full, &mut rng).is_none());
        // Hut facts measured at the candidate: persistent.
        let hut = CatCandidateFacts {
            loaded_chunks: &chunks, claimed_beds: &[],
            cat_positions: &[], sections_to_village: 7,
            in_hut_structure: true, full_moon: false,
            worldgen_hut_cat: false,
        };
        let spawn = resolve_cat_candidate(pos, &hut, &mut rng)
            .expect("empty hut takes a cat");
        assert!(spawn.persistent);
        // Unloaded candidate chunks reject.
        let unloaded = CatCandidateFacts {
            loaded_chunks: &[], ..CatCandidateFacts {
                loaded_chunks: &chunks, claimed_beds: &beds,
                cat_positions: &[], sections_to_village: 0,
                in_hut_structure: false, full_moon: false,
                worldgen_hut_cat: false,
            }
        };
        assert!(resolve_cat_candidate(pos, &unloaded, &mut rng)
            .is_none());
    }

    #[test]
    fn school_cap_and_turtle_home_gates_have_output_effect() {
        let mut rng = Rng::new(17);
        // Cod school: room -> follow leader; full (7 = max-1)
        // -> no school movement claimed.
        let cod = snap(Species::Cod);
        let base = PassiveTickInput::new(&cod, &[]);
        let mut input = PassiveSpeciesInput::new(&base);
        input.school_leader = Some(Vec3::new(10.0, 0.0, 0.0));
        let mut sp = PassiveSpeciesState::default();
        let out = tick_passive_species(
            &input, &mut AnimalState::default(), &mut sp, None, &mut rng);
        assert_eq!(out.decision.goal, "school");
        sp.school_size = 7;
        let out = tick_passive_species(
            &input, &mut AnimalState::default(), &mut sp, None, &mut rng);
        assert_ne!(out.decision.goal, "school");
        // Pregnant turtle away from home returns; already home
        // (walk value 10) claims no return_home movement.
        let turtle = snap(Species::Turtle);
        let base = PassiveTickInput::new(&turtle, &[]);
        let input = PassiveSpeciesInput::new(&base);
        let mut sp = PassiveSpeciesState::default();
        sp.turtle.has_egg = true;
        sp.turtle.home = Some(BlockPos::new(10, 0, 0));
        let out = tick_passive_species(
            &input, &mut AnimalState::default(), &mut sp, None, &mut rng);
        assert_eq!(out.decision.goal, "return_home");
        sp.turtle.home = Some(BlockPos::new(0, 0, 0));
        let out = tick_passive_species(
            &input, &mut AnimalState::default(), &mut sp, None, &mut rng);
        assert_ne!(out.decision.goal, "return_home");
    }

    #[test]
    fn fish_avoid_player_live_in_species_tick() {
        let mut rng = Rng::new(19);
        // Core reads the copied plan: 1.6 inside 8, none at
        // or beyond it, none for non-fish / tadpole.
        assert_eq!(fish_avoid_player_speed(Species::Cod, 7.9), Some(1.6));
        assert_eq!(fish_avoid_player_speed(Species::Pufferfish, 0.0), Some(1.6));
        assert_eq!(fish_avoid_player_speed(Species::Cod, 8.0), None);
        assert_eq!(fish_avoid_player_speed(Species::Cod, -1.0), None);
        assert_eq!(fish_avoid_player_speed(Species::Tadpole, 1.0), None);
        assert_eq!(fish_avoid_player_speed(Species::Pig, 1.0), None);
        // Live tick: cod in water, survival player 4 blocks
        // east -> flee west at plan speed, movement claimed.
        let mut cod = snap(Species::Cod);
        cod.in_water = true;
        let neighbours = [Neighbour::player(9, Vec3::new(4.0, 0.0, 0.0))];
        let base = PassiveTickInput::new(&cod, &neighbours);
        let input = PassiveSpeciesInput::new(&base);
        let out = tick_passive_species(
            &input, &mut AnimalState::default(),
            &mut PassiveSpeciesState::default(), None, &mut rng);
        assert!(out.decision.handled && out.decision.goal == "flee");
        let (pos, speed) = out.decision.move_to.expect("flee move");
        assert!(pos.x < 0.0 && speed == 1.6);
        // Creative/spectator, out-of-range and out-of-water
        // players claim no flee movement.
        let mut creative = Neighbour::player(9, Vec3::new(4.0, 0.0, 0.0));
        creative.creative_or_spectator = true;
        for neighbours in [
            vec![creative],
            vec![Neighbour::player(9, Vec3::new(9.0, 0.0, 0.0))],
        ] {
            let base = PassiveTickInput::new(&cod, &neighbours);
            let input = PassiveSpeciesInput::new(&base);
            let out = tick_passive_species(
                &input, &mut AnimalState::default(),
                &mut PassiveSpeciesState::default(), None, &mut rng);
            assert_ne!(out.decision.goal, "flee");
        }
        let dry = snap(Species::Pufferfish);
        let neighbours = [Neighbour::player(9, Vec3::new(2.0, 0.0, 0.0))];
        let base = PassiveTickInput::new(&dry, &neighbours);
        let input = PassiveSpeciesInput::new(&base);
        let out = tick_passive_species(
            &input, &mut AnimalState::default(),
            &mut PassiveSpeciesState::default(), None, &mut rng);
        assert_ne!(out.decision.goal, "flee");
        // Pufferfish in water flees too (no school arm).
        let mut puffer = snap(Species::Pufferfish);
        puffer.in_water = true;
        let base = PassiveTickInput::new(&puffer, &neighbours);
        let input = PassiveSpeciesInput::new(&base);
        let out = tick_passive_species(
            &input, &mut AnimalState::default(),
            &mut PassiveSpeciesState::default(), None, &mut rng);
        assert!(out.decision.handled && out.decision.goal == "flee");
    }

    #[test]
    fn rabbit_avoid_live_in_species_tick() {
        let mut rng = Rng::new(23);
        // Cores read the copied plan: 2.2 inside 8 (player)
        // / 4 (monster), none at or beyond, none negative.
        assert_eq!(rabbit_avoid_player_speed(7.9), Some(2.2));
        assert_eq!(rabbit_avoid_player_speed(0.0), Some(2.2));
        assert_eq!(rabbit_avoid_player_speed(8.0), None);
        assert_eq!(rabbit_avoid_player_speed(-1.0), None);
        assert_eq!(rabbit_avoid_monster_speed(3.9), Some(2.2));
        assert_eq!(rabbit_avoid_monster_speed(4.0), None);
        assert_eq!(rabbit_avoid_monster_speed(-1.0), None);
        let rabbit = snap(Species::Rabbit);
        let run = |neighbours: &[Neighbour],
                   monster: Option<Vec3>,
                   state: &mut AnimalState,
                   rng: &mut Rng| {
            let base = PassiveTickInput::new(&rabbit, neighbours);
            let mut input = PassiveSpeciesInput::new(&base);
            input.nearest_monster_pos = monster;
            tick_passive_species(
                &input, state,
                &mut PassiveSpeciesState::default(), None, rng)
        };
        // Live tick: survival player 4 blocks east -> flee
        // west at plan speed, movement claimed.
        let neighbours = [Neighbour::player(9, Vec3::new(4.0, 0.0, 0.0))];
        let out = run(&neighbours, None,
                      &mut AnimalState::default(), &mut rng);
        assert!(out.decision.handled && out.decision.goal == "flee");
        let (pos, speed) = out.decision.move_to.expect("flee move");
        assert!(pos.x < 0.0 && speed == 2.2);
        // Creative/spectator, out-of-range and
        // cross-dimension players claim no flee.
        let mut creative = Neighbour::player(9, Vec3::new(4.0, 0.0, 0.0));
        creative.creative_or_spectator = true;
        let mut elsewhere = Neighbour::player(9, Vec3::new(4.0, 0.0, 0.0));
        elsewhere.dimension = 1;
        for neighbours in [
            vec![creative],
            vec![elsewhere],
            vec![Neighbour::player(9, Vec3::new(9.0, 0.0, 0.0))],
        ] {
            let out = run(&neighbours, None,
                          &mut AnimalState::default(), &mut rng);
            assert_ne!(out.decision.goal, "flee");
        }
        // Tempt (3) outranks avoid (4): a carrot holder
        // tempts instead of scaring.
        let mut holder = Neighbour::player(9, Vec3::new(4.0, 0.0, 0.0));
        holder.holding = Some("minecraft:carrot".into());
        let out = run(&[holder], None,
                      &mut AnimalState::default(), &mut rng);
        assert_eq!(out.decision.goal, "tempt");
        // Evil rabbit attacks the player instead of
        // fleeing, and never raids.
        let mut evil = AnimalState::default();
        evil.variant = RABBIT_EVIL;
        let out = run(&neighbours, None, &mut evil, &mut rng);
        assert!(out.decision.handled && out.decision.goal == "attack");
        // Monster inside 4 flees; at 5 (or unfed, the
        // adoption-owed default) it does not.
        let out = run(&[], Some(Vec3::new(2.0, 0.0, 0.0)),
                      &mut AnimalState::default(), &mut rng);
        assert!(out.decision.handled && out.decision.goal == "flee");
        let (pos, speed) = out.decision.move_to.expect("flee move");
        assert!(pos.x < 0.0 && speed == 2.2);
        for monster in [Some(Vec3::new(5.0, 0.0, 0.0)), None] {
            let out = run(&[], monster,
                          &mut AnimalState::default(), &mut rng);
            assert_ne!(out.decision.goal, "flee");
        }
        // Avoid (4) outranks raid garden (5); without a
        // threat the raid still runs.
        let base = PassiveTickInput::new(&rabbit, &neighbours);
        let mut input = PassiveSpeciesInput::new(&base);
        input.crop = "minecraft:carrots";
        input.crop_age = 7;
        input.crop_pos = Some(Vec3::new(3.0, 0.0, 0.0));
        let out = tick_passive_species(
            &input, &mut AnimalState::default(),
            &mut PassiveSpeciesState::default(), None, &mut rng);
        assert_eq!(out.decision.goal, "flee");
        let base = PassiveTickInput::new(&rabbit, &[]);
        let mut input = PassiveSpeciesInput::new(&base);
        input.crop = "minecraft:carrots";
        input.crop_age = 7;
        input.crop_pos = Some(Vec3::new(3.0, 0.0, 0.0));
        let out = tick_passive_species(
            &input, &mut AnimalState::default(),
            &mut PassiveSpeciesState::default(), None, &mut rng);
        assert_eq!(out.decision.goal, "raid_garden");
    }

    #[test]
    fn breed_outcome_single_driver_contract() {
        let mut rng = Rng::new(13);
        // Fox: child trusts the breeding player, both
        // parents cooled down, second confirm is None.
        let fox = snap(Species::Fox);
        let mut mate = Neighbour::mob(
            2, Species::Fox, Vec3::new(1.0, 0.0, 0.0));
        mate.in_love = true;
        let mut a = PassiveFacadeState::default();
        a.animal.set_in_love(Some(7));
        let mut b = PassiveFacadeState::default();
        b.animal.set_in_love(Some(7));
        let out = a.confirm_breed_outcome(&fox, &mate, &mut b, true, &mut rng)
            .expect("both in love, in range");
        assert_eq!(out.child_species, Species::Fox);
        assert_eq!(out.partner, 2);
        assert_eq!(out.owner, None);
        assert!(out.child.animal.is_baby());
        assert_eq!(out.child.animal.trusted_player, Some(7));
        assert_eq!(a.animal.age, 6_000);
        assert_eq!(b.animal.age, 6_000);
        assert!(a.confirm_breed_outcome(&fox, &mate, &mut b, true, &mut rng)
            .is_none(), "cooled parents cannot breed twice");
        // Wolf: shared owner inherited by the pup.
        let mut wolf = snap(Species::Wolf);
        wolf.tame = true;
        wolf.owner = Some(7);
        let mut mate = Neighbour::mob(
            2, Species::Wolf, Vec3::new(1.0, 0.0, 0.0));
        mate.in_love = true;
        mate.tame = true;
        mate.owner = Some(7);
        let mut a = PassiveFacadeState::default();
        a.animal.set_in_love(Some(7));
        let mut b = PassiveFacadeState::default();
        b.animal.set_in_love(Some(7));
        let out = a.confirm_breed_outcome(&wolf, &mate, &mut b, true, &mut rng)
            .expect("wolves in love");
        assert_eq!(out.owner, Some(7));
        assert!(out.events.iter().any(|e| matches!(
            e, PassiveEvent::BreedChild {
                species: Species::Wolf, partner: 2, .. })));
    }

    #[test]
    fn creative_spectator_anger_target_forgiven() {
        // `tick_anger` contract: a dead/creative/spectator
        // target is forgiven. The validity check only read
        // `alive`, so an angry wolf kept its anger (and
        // `SetTarget`) on a creative player, a bee stung
        // one, an iron golem targeted one and a polar bear
        // attacked one for standing near a cub. The merged
        // `creative_or_spectator` flag is the same
        // non-threat signal fish/rabbit/fox flee use.
        let mut rng = Rng::new(29);
        let run = |species: Species, creative: bool,
                   cub_near: bool, rng: &mut Rng| {
            let snap = snap(species);
            let mut player =
                Neighbour::player(9, Vec3::new(1.0, 0.0, 0.0));
            player.creative_or_spectator = creative;
            let neighbours = [player];
            let base = PassiveTickInput::new(&snap, &neighbours);
            let mut input = PassiveSpeciesInput::new(&base);
            input.cub_near = cub_near;
            let mut state = AnimalState::default();
            state.anger = 400;
            state.angry_at = Some(9);
            let out = tick_passive_species(
                &input, &mut state,
                &mut PassiveSpeciesState::default(), None, rng);
            (out, state)
        };
        for species in [Species::Wolf, Species::Bee,
                        Species::IronGolem] {
            let (out, state) = run(species, true, false, &mut rng);
            assert_eq!(state.anger, 0, "{}", species.name());
            assert_eq!(state.angry_at, None, "{}", species.name());
            assert!(out.decision.events.contains(
                &PassiveEvent::AngerStopped), "{}", species.name());
            assert!(!out.decision.events.contains(
                &PassiveEvent::SetTarget(Some(9))),
                "{}", species.name());
            assert!(!out.decision.events.iter().any(|e| matches!(
                e, PassiveEvent::Sting { .. })), "{}", species.name());
            // Survival target: anger persists, target set
            // (bee in sting range stings instead).
            let (out, state) = run(species, false, false, &mut rng);
            assert!(state.anger > 0, "{}", species.name());
            assert_eq!(state.angry_at, Some(9),
                       "{}", species.name());
            assert!(out.decision.events.contains(
                &PassiveEvent::SetTarget(Some(9)))
                || out.decision.events.iter().any(|e| matches!(
                    e, PassiveEvent::Sting { target: 9, .. })),
                "{} {:?}", species.name(), out.decision.events);
        }
        // Polar bear cub defence: creative bystander is
        // not attacked, survival player is.
        let (out, _) = run(Species::PolarBear, true, true, &mut rng);
        assert_ne!(out.decision.goal, "attack");
        assert!(!out.decision.events.contains(
            &PassiveEvent::SetTarget(Some(9))));
        let (out, _) = run(Species::PolarBear, false, true, &mut rng);
        assert_eq!(out.decision.goal, "attack");
        assert!(out.decision.events.contains(
            &PassiveEvent::SetTarget(Some(9))));
    }

    #[test]
    fn attack_targets_must_be_alive_and_threatenable() {
        // Remaining target-validity holes after the anger
        // forgiveness above: the evil rabbit's melee goal
        // selected a creative/spectator player, the iron
        // golem core (which runs before the decision's
        // forgiveness) emitted `SetTarget` for a dead or
        // absent anger target, and pufferfish touch
        // poisoned a creative/spectator player.
        let mut rng = Rng::new(31);

        // Evil rabbit: creative bystander is not attacked,
        // survival player still is.
        let rabbit = snap(Species::Rabbit);
        let run_rabbit = |creative: bool, rng: &mut Rng| {
            let mut player =
                Neighbour::player(9, Vec3::new(4.0, 0.0, 0.0));
            player.creative_or_spectator = creative;
            let neighbours = [player];
            let base = PassiveTickInput::new(&rabbit, &neighbours);
            let input = PassiveSpeciesInput::new(&base);
            let mut state = AnimalState::default();
            state.variant = RABBIT_EVIL;
            tick_passive_species(
                &input, &mut state,
                &mut PassiveSpeciesState::default(), None, rng)
        };
        assert_ne!(run_rabbit(true, &mut rng).decision.goal, "attack");
        assert_eq!(run_rabbit(false, &mut rng).decision.goal, "attack");

        // Iron golem: dead or absent anger target gets no
        // `SetTarget`; a live survival player still does.
        let golem = snap(Species::IronGolem);
        let run_golem = |neighbours: &[Neighbour], rng: &mut Rng| {
            let base = PassiveTickInput::new(&golem, neighbours);
            let input = PassiveSpeciesInput::new(&base);
            let mut state = AnimalState::default();
            state.anger = 400;
            state.angry_at = Some(9);
            tick_passive_species(
                &input, &mut state,
                &mut PassiveSpeciesState::default(), None, rng)
        };
        let mut dead = Neighbour::player(9, Vec3::new(1.0, 0.0, 0.0));
        dead.alive = false;
        for neighbours in [vec![dead], Vec::new()] {
            let out = run_golem(&neighbours, &mut rng);
            assert!(!out.decision.events.contains(
                &PassiveEvent::SetTarget(Some(9))),
                "{:?}", out.decision.events);
        }
        let alive = [Neighbour::player(9, Vec3::new(1.0, 0.0, 0.0))];
        let out = run_golem(&alive, &mut rng);
        assert!(out.decision.events.contains(
            &PassiveEvent::SetTarget(Some(9))));

        // Pufferfish at full puff: creative toucher takes
        // no poison touch, survival toucher does.
        let mut puffer = snap(Species::Pufferfish);
        puffer.in_water = true;
        let run_puffer = |creative: bool, rng: &mut Rng| {
            let mut player =
                Neighbour::player(9, Vec3::new(0.5, 0.0, 0.0));
            player.creative_or_spectator = creative;
            let neighbours = [player];
            let base = PassiveTickInput::new(&puffer, &neighbours);
            let mut input = PassiveSpeciesInput::new(&base);
            input.threat_dist = Some(0.5);
            tick_passive_species(
                &input, &mut AnimalState::default(),
                &mut PassiveSpeciesState::default(), None, rng)
        };
        let out = run_puffer(true, &mut rng);
        assert!(!out.decision.events.iter().any(|e| matches!(
            e, PassiveEvent::PoisonTouch { .. })),
            "{:?}", out.decision.events);
        let out = run_puffer(false, &mut rng);
        assert!(out.decision.events.iter().any(|e| matches!(
            e, PassiveEvent::PoisonTouch { target: 9, .. })),
            "{:?}", out.decision.events);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_extreme_input_audit {
    use super::*;

    // Extreme/corrupt-input audit: saved coords, timers and
    // health can carry i32/i64 extremes or NaN; none of these
    // may panic (debug overflow checks), wrap to the opposite
    // extreme, or turn into a full heal / teleport / move.
    #[test]
    fn extreme_inputs_do_not_panic_or_wrap() {
        // BlockPos arithmetic saturates instead of wrapping.
        assert_eq!(
            BlockPos::new(i32::MAX, i32::MIN, 0).offset_saturating(1, -1, 0),
            BlockPos::new(i32::MAX, i32::MIN, 0));
        assert_eq!(
            BlockPos::new(i32::MIN, 0, 0)
                .manhattan(BlockPos::new(i32::MAX, 0, 0)),
            i32::MAX);
        assert_eq!(
            BlockPos::new(1, 2, 3).manhattan(BlockPos::new(4, 0, 3)),
            5);

        // Full-range draw: span 2^32 overflowed i32 before.
        let mut rng = Rng::new(42);
        for _ in 0..100 {
            let v = rng.next_int_range(i32::MIN, i32::MAX);
            let _ = v; // any i32 is in range; must not panic
            assert!((20..=40).contains(&rng.next_int_range(20, 40)));
        }
        assert_eq!(rng.next_int_range(5, 5), 5);
        assert_eq!(rng.next_int_range(5, 4), 5);

        // `Rng(0)` via the pub field must not stick at the
        // xorshift fixed point: it draws exactly like
        // `Rng::new(0)` instead of returning 0 forever.
        let mut zero = Rng(0);
        let mut seeded = Rng::new(0);
        for _ in 0..16 {
            let v = zero.next_u64();
            assert_ne!(v, 0);
            assert_eq!(v, seeded.next_u64());
        }
        assert_ne!(zero.0, 0);

        // Saved anger end / game time extremes.
        assert_eq!(anger_left(i64::MAX, i64::MIN), i32::MAX);
        assert_eq!(anger_left(100, 40), 60);
        assert_eq!(anger_left(40, 100), 0);

        // Temper caps at max, never wraps to 0.
        assert_eq!(modify_temper(i32::MAX, 5, HORSE_MAX_TEMPER),
                   HORSE_MAX_TEMPER);
        assert_eq!(modify_temper(i32::MIN, -5, HORSE_MAX_TEMPER), 0);
        assert_eq!(modify_temper(10, 5, HORSE_MAX_TEMPER), 15);

        // Timers at i32::MIN tick without panicking.
        let mut chicken = AnimalState::default();
        chicken.egg_time = i32::MIN;
        let mut ev = Vec::new();
        chicken_egg_tick(&mut chicken, true, false,
                         &mut Rng::new(1), &mut ev);
        assert_eq!(ev.len(), 1); // lays, timer re-rolled
        let mut air = i32::MIN;
        assert!(fish_air_tick(&mut air, false));
        assert_eq!(air, i32::MIN);
        let mut bee = BeeState::default();
        bee.pollinate_ticks = i32::MAX;
        assert!(bee_pollinate_tick(&mut bee, true));
        assert!(bee.has_nectar());
        let mut spawner = CatSpawner { next_tick: i32::MIN };
        assert!(spawner.due());

        // Cat beds: a bed 2^31 above must not overflow dy*dy
        // and is not counted; a bed at exactly 48 still is.
        let pos = BlockPos::new(0, 0, 0);
        assert_eq!(cat_occupied_beds(
            &[BlockPos::new(0, i32::MAX, 0),
              BlockPos::new(0, i32::MIN, 0)], pos), 0);
        assert_eq!(cat_occupied_beds(
            &[BlockPos::new(48, 0, 0), BlockPos::new(0, 48, 0),
              BlockPos::new(49, 0, 0)], pos), 2);

        // Cat candidate beyond the coordinate edge (or from a
        // corrupt NaN player position) is refused outright:
        // candidate_pos collapses it onto the all-MAX invalid
        // sentinel, and proposing that would send the caller
        // to measure facts at a position that does not exist.
        // It must not wrap/clamp into a plausible position.
        let mut rng = Rng::new(3);
        assert!(cat_spawn_candidate(
            &mut rng, &[Vec3::new(3.0e9, 64.0, -3.0e9)]).is_none());
        assert!(cat_spawn_candidate(
            &mut rng, &[Vec3::new(f64::NAN, 64.0, 0.0)]).is_none());

        // NaN/inf owner position: stay, never move/teleport.
        let mut wolf = Snapshot::new(
            1, Species::Wolf, Vec3::ZERO, 0.6, 0.85, 20.0);
        wolf.tame = true;
        for owner in [Vec3::new(f64::NAN, 0.0, 0.0),
                      Vec3::new(f64::INFINITY, 0.0, 0.0)] {
            assert_eq!(follow_owner_action(&wolf, owner, false),
                       FollowOwnerAction::Stay);
        }
        assert_eq!(
            follow_owner_action(&wolf, Vec3::new(20.0, 0.0, 0.0),
                                false),
            FollowOwnerAction::Teleport);

        // Negative/NaN distances do not wake a resting bat;
        // NaN health does not regen an allay to full.
        let bat = BatState { resting: true, rest_cooldown: 0 };
        assert!(!bat_should_wake(&bat, false, -1.0));
        assert!(!bat_should_wake(&bat, false, f64::NAN));
        assert!(bat_should_wake(&bat, false, 3.0));
        assert!(allay_regen_tick(f32::NAN, 20.0).is_nan());
        assert_eq!(allay_regen_tick(10.0, f32::INFINITY), 10.0);
    }

    // Absolute-clock cluster: saved age/game/day ticks at i64
    // extremes. Elapsed-time subtraction and end-time addition
    // saturate (no debug panic, no wrap into "fresh hurt" or a
    // negative end), and the rem_euclid day-time readers stay
    // in their normal day/night bands.
    #[test]
    fn extreme_absolute_clocks_do_not_panic_or_wrap() {
        let mut rng = Rng::new(11);

        // wants_panic: opposite extremes are long ago, a hit
        // 40 ticks before i64::MAX still panics, 41 does not,
        // and a future-dated hit never does.
        let mut frog = Snapshot::new(
            1, Species::Frog, Vec3::ZERO, 0.5, 0.5, 10.0);
        frog.age_ticks = i64::MAX;
        for (at, want) in [(i64::MIN, false), (i64::MAX - 40, true),
                           (i64::MAX - 41, false)] {
            frog.last_damage = Some((DamageKind::Melee, at));
            assert_eq!(wants_panic(&frog, &AnimalState::default()),
                       want, "at={at}");
        }
        frog.age_ticks = i64::MIN;
        frog.last_damage = Some((DamageKind::Melee, i64::MAX));
        assert!(!wants_panic(&frog, &AnimalState::default()));

        // start_panic saturates the end age; tick_panic then
        // ends at i64::MAX instead of panicking forever, while
        // a normal end age is untouched.
        frog.age_ticks = i64::MAX;
        let mut fst = AnimalState::default();
        start_panic(&frog, &mut fst, &mut rng);
        assert_eq!(fst.panic_end_age, i64::MAX);
        let mut ev = Vec::new();
        assert!(!tick_panic(&frog, &mut fst, None,
                            Some(Vec3::new(5.0, 0.0, 0.0)), &mut ev));
        assert!(!fst.panicking);
        frog.age_ticks = 1000;
        start_panic(&frog, &mut fst, &mut rng);
        assert!((1100..=1120).contains(&fst.panic_end_age));

        // start_anger saturates; the tick countdown in
        // `state.anger` stays the source of truth at the cap.
        let mut ast = AnimalState::default();
        let ev = start_anger(&mut ast, Some(9), i64::MAX, &mut rng);
        assert!(matches!(ev, PassiveEvent::AngerStarted { ticks, .. }
            if (400..=780).contains(&ticks)));
        assert_eq!(ast.anger_end, i64::MAX);
        assert!((400..=780).contains(&ast.anger));
        let mut ast = AnimalState::default();
        start_anger(&mut ast, Some(9), i64::MIN, &mut rng);
        assert!(ast.anger_end > i64::MIN);
        assert!((400..=780).contains(&ast.anger));
        // Honest limit: at a corrupt negative clock the end
        // lands in the `anger_end <= 0` sentinel band, so a
        // reload through `anger_left` forgives the anger; the
        // live countdown above is unaffected. Clamping the
        // end to 1 would instead reload as i32::MAX ticks.
        assert_eq!(anger_left(ast.anger_end, i64::MIN), 0);

        // Species tick fresh-hurt gate: opposite extremes do
        // not anger a wolf; a hit 1 tick before i64::MAX does,
        // with a saturated anger end.
        let run_wolf = |at: i64, rng: &mut Rng| {
            let mut wolf = Snapshot::new(
                2, Species::Wolf, Vec3::ZERO, 0.6, 0.85, 20.0);
            wolf.age_ticks = i64::MAX;
            wolf.last_damage = Some((DamageKind::Melee, at));
            wolf.last_attacker = Some(9);
            // Live attacker neighbour, else the decision tick
            // forgives the absent target and zeroes the anger.
            let neighbours =
                [Neighbour::player(9, Vec3::new(4.0, 0.0, 0.0))];
            let base = PassiveTickInput::new(&wolf, &neighbours);
            let input = PassiveSpeciesInput::new(&base);
            let mut state = AnimalState::default();
            let out = tick_passive_species(
                &input, &mut state,
                &mut PassiveSpeciesState::default(), None, rng);
            (out, state)
        };
        let (out, state) = run_wolf(i64::MIN, &mut rng);
        assert_eq!(state.anger, 0);
        assert!(!out.decision.events.iter().any(|e| matches!(
            e, PassiveEvent::AngerStarted { .. })),
            "{:?}", out.decision.events);
        let (out, state) = run_wolf(i64::MAX - 1, &mut rng);
        // Started at 400..=780, ticked down once in-decision.
        assert!((399..=779).contains(&state.anger),
                "anger={}", state.anger);
        assert_eq!(state.anger_end, i64::MAX);
        assert!(out.decision.events.iter().any(|e| matches!(
            e, PassiveEvent::AngerStarted { .. })),
            "{:?}", out.decision.events);

        // Day-time readers at i64 extremes: rem_euclid lands
        // i64::MIN at 16192 (night) and i64::MAX at 7807 (day).
        assert!(bees_stay_in_hive(i64::MIN, false));
        assert!(!bees_stay_in_hive(i64::MAX, false));
        assert!(!fox_can_sleep(i64::MIN, false));
        assert!(fox_can_sleep(i64::MAX, false));
        assert_eq!(turtle_egg_hatch_chance(i64::MIN), 0.002);
        assert_eq!(turtle_egg_hatch_chance(i64::MAX), 0.0005);

    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_breed_eligibility {
    use super::*;

    fn snap(species: Species) -> Snapshot {
        Snapshot::new(1, species, Vec3::ZERO, 0.9, 1.4, 20.0)
    }
    fn mate(species: Species, tame: bool) -> Neighbour {
        let mut n = Neighbour::mob(2, species, Vec3::new(1.0, 0.0, 0.0));
        n.in_love = true;
        n.tame = tame;
        n
    }
    fn in_love() -> AnimalState {
        let mut st = AnimalState::default();
        st.set_in_love(Some(7));
        st
    }

    // Horizon BreedGoal::can_use: wolf/cat both tame,
    // AbstractHorse.canParent for horse/donkey/llama. Before
    // this, any two in-love wild wolves/cats or untamed hurt
    // horses bred through both the tick and confirm drivers.
    #[test]
    fn breed_requires_tame_parents_where_vanilla_does() {
        let mut rng = Rng::new(5);
        for species in [Species::Wolf, Species::Cat,
                        Species::Horse, Species::Donkey,
                        Species::Llama, Species::TraderLlama] {
            let wild = snap(species);
            let st = in_love();
            let partner_state = in_love();
            // Neither tame, only partner tame, only self tame.
            assert!(!can_mate(&wild, &st, &mate(species, false),
                              &partner_state), "{species:?} wild pair");
            assert!(!can_mate_neighbour(&wild, &st,
                                        &mate(species, true)),
                    "{species:?} wild self");
            let mut tame = snap(species);
            tame.tame = true;
            assert!(!can_mate(&tame, &st, &mate(species, false),
                              &partner_state), "{species:?} wild mate");
            assert!(!can_mate_neighbour(&tame, &st,
                                        &mate(species, false)),
                    "{species:?} wild mate (tick form)");
            assert!(confirm_breed_pair(&wild, &st,
                                       &mate(species, false),
                                       &partner_state, true, &mut rng)
                    .is_none(), "{species:?} confirm wild pair");
            // Both tame (full health by construction) breeds.
            assert!(can_mate(&tame, &st, &mate(species, true),
                             &partner_state), "{species:?} tame pair");
            assert!(can_mate_neighbour(&tame, &st,
                                       &mate(species, true)),
                    "{species:?} tame pair (tick form)");
        }
        // Cross pairs keep the gate on both species.
        let mut horse = snap(Species::Horse);
        horse.tame = true;
        assert!(can_mate_neighbour(&horse, &in_love(),
                                   &mate(Species::Donkey, true)));
        assert!(!can_mate_neighbour(&horse, &in_love(),
                                    &mate(Species::Donkey, false)));
        let mut llama = snap(Species::Llama);
        llama.tame = true;
        assert!(can_mate_neighbour(&llama, &in_love(),
                                   &mate(Species::TraderLlama, true)));
        assert!(!can_mate_neighbour(&llama, &in_love(),
                                    &mate(Species::TraderLlama, false)));
        // Bedrock harmonization: camels are not tameable, so
        // an untamed camel pair still breeds; farm animals
        // never needed tame.
        for species in [Species::Camel, Species::Pig,
                        Species::Cow, Species::Fox] {
            assert!(can_mate_neighbour(&snap(species), &in_love(),
                                       &mate(species, false)),
                    "{species:?} needs no tame");
        }
    }

    #[test]
    fn equine_parent_must_be_unridden_at_full_health() {
        for species in [Species::Horse, Species::Donkey,
                        Species::Llama, Species::TraderLlama] {
            let mut a = snap(species);
            a.tame = true;
            let partner = mate(species, true);
            assert!(can_mate_neighbour(&a, &in_love(), &partner),
                    "{species:?} baseline");
            a.health = a.max_health - 0.5;
            assert!(!can_mate_neighbour(&a, &in_love(), &partner),
                    "{species:?} hurt parent");
            a.health = a.max_health;
            a.riding = true;
            assert!(!can_mate_neighbour(&a, &in_love(), &partner),
                    "{species:?} ridden parent");
            a.riding = false;
            // Corrupt health is not "full health".
            for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                a.health = bad;
                assert!(!can_mate_neighbour(&a, &in_love(), &partner),
                        "{species:?} health {bad}");
            }
            a.health = a.max_health;
            a.max_health = 0.0;
            assert!(!can_mate_neighbour(&a, &in_love(), &partner),
                    "{species:?} zero max health");
        }
        // Wolf/cat have no full-health gate: a hurt tame wolf
        // still breeds (healing is the feed arm's job).
        let mut wolf = snap(Species::Wolf);
        wolf.tame = true;
        wolf.health = 1.0;
        assert!(can_mate_neighbour(&wolf, &in_love(),
                                   &mate(Species::Wolf, true)));
    }

    #[test]
    fn panicking_parent_is_no_mate_and_tick_driver_agrees() {
        let pig = snap(Species::Pig);
        let mut st = in_love();
        let mut partner_state = in_love();
        partner_state.panicking = true;
        assert!(!can_mate(&pig, &st, &mate(Species::Pig, false),
                          &partner_state), "panicking partner");
        partner_state.panicking = false;
        st.panicking = true;
        assert!(!can_mate(&pig, &st, &mate(Species::Pig, false),
                          &partner_state), "panicking self");
        assert!(!can_mate_neighbour(&pig, &st,
                                    &mate(Species::Pig, false)),
                "panicking self (tick form)");

        // Tick driver: wild wolves in love at 1 block produce
        // no child; the same pair tame does.
        let mut rng = Rng::new(9);
        let run = |tame: bool, rng: &mut Rng| {
            let mut wolf = snap(Species::Wolf);
            wolf.tame = tame;
            let neighbours = [mate(Species::Wolf, tame)];
            let input = PassiveTickInput::new(&wolf, &neighbours);
            let mut state = in_love();
            tick_passive_decision(&input, &mut state, None, rng)
        };
        let out = run(false, &mut rng);
        assert!(!out.events.iter().any(|e| matches!(
            e, PassiveEvent::BreedChild { .. })),
            "wild wolves bred in tick: {:?}", out.events);
        let out = run(true, &mut rng);
        assert!(out.events.iter().any(|e| matches!(
            e, PassiveEvent::BreedChild {
                species: Species::Wolf, partner: 2, .. })),
            "tame wolves did not breed in tick: {:?}", out.events);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_nan_guard_audit {
    use super::*;

    fn snap(species: Species) -> Snapshot {
        Snapshot::new(1, species, Vec3::ZERO, 0.9, 1.4, 20.0)
    }

    // NaN / out-of-domain scalars slipped inverted guards
    // (`x <= 0`, `d >= 9`, `len < eps` are all false for
    // NaN): corrupt damage returned NaN to subtract from
    // health, a NaN deposit threw the allay's pocket item
    // with NaN velocity, a NaN attacker became a NaN panic
    // MoveTo, and a negative polar-bear distance read as
    // "within 16". Normal values are unchanged.
    #[test]
    fn nan_damage_is_no_damage_and_consumes_no_totem() {
        let mut rng = Rng::new(7);
        let mut sp = PassiveSpeciesState::default();
        // Wolf: no anger, no panic, no events, amount 0.
        let wolf = snap(Species::Wolf);
        let mut state = AnimalState::default();
        let mut ev = Vec::new();
        assert_eq!(passive_damage(&wolf, &mut state, &mut sp,
            f32::NAN, DamageKind::Melee, Some(9), false, 100,
            &mut rng, &mut ev), 0.0);
        assert!(ev.is_empty(), "{ev:?}");
        assert_eq!(state.anger, 0);
        assert!(!state.panicking);
        // Allay flagged lethal: the held totem survives.
        let allay = snap(Species::Allay);
        let mut state = AnimalState {
            held_item: Some("minecraft:totem_of_undying".into()),
            held_count: 1,
            ..AnimalState::default()
        };
        let mut ev = Vec::new();
        assert_eq!(passive_damage(&allay, &mut state, &mut sp,
            f32::NAN, DamageKind::Melee, Some(9), true, 100,
            &mut rng, &mut ev), 0.0);
        assert!(ev.is_empty(), "{ev:?}");
        assert_eq!(state.held_item.as_deref(),
                   Some("minecraft:totem_of_undying"));
        assert_eq!(state.held_count, 1);
        // Normal damage still lands and angers the wolf.
        let mut state = AnimalState::default();
        let mut ev = Vec::new();
        assert_eq!(passive_damage(&wolf, &mut state, &mut sp,
            5.0, DamageKind::Melee, Some(9), false, 100,
            &mut rng, &mut ev), 5.0);
        assert!(state.anger > 0);
    }

    #[test]
    fn nan_panic_spot_emits_no_nan_events() {
        let mut rng = Rng::new(8);
        // Panic: NaN attacker position yields no MoveTo and
        // ends goal-panic; a real attacker still flees away.
        let run = |attacker_pos: Vec3, rng: &mut Rng| {
            let mut cow = snap(Species::Cow);
            cow.last_damage = Some((DamageKind::Melee, 0));
            cow.last_attacker = Some(9);
            let neighbours = [Neighbour::player(9, attacker_pos)];
            let input = PassiveTickInput::new(&cow, &neighbours);
            let mut state = AnimalState::default();
            let out = tick_passive_decision(
                &input, &mut state, None, rng);
            (out, state)
        };
        let (out, state) = run(Vec3::new(f64::NAN, 0.0, 0.0),
                               &mut rng);
        assert!(!out.events.iter().any(|e| matches!(
            e, PassiveEvent::MoveTo { .. })), "{:?}", out.events);
        assert!(!state.panicking);
        assert!(state.panic_target.is_none());
        let (out, state) = run(Vec3::new(1.0, 0.0, 0.0), &mut rng);
        assert!(state.panicking);
        assert!(out.events.iter().any(|e| matches!(
            e, PassiveEvent::MoveTo { pos, .. }
                if *pos == Vec3::new(-8.0, 0.0, 0.0))),
            "{:?}", out.events);

        // Tempt: NaN target is no event, near/far unchanged.
        let cow = snap(Species::Cow);
        let nan = Neighbour::player(9, Vec3::new(f64::NAN, 0.0, 0.0));
        assert!(tempt_move(&cow, &nan, 1.0).is_none());
        let near = Neighbour::player(9, Vec3::new(1.0, 0.0, 0.0));
        assert!(matches!(tempt_move(&cow, &near, 1.0),
            Some(PassiveEvent::LookAt { .. })));
        let far = Neighbour::player(9, Vec3::new(5.0, 0.0, 0.0));
        assert!(matches!(tempt_move(&cow, &far, 1.0),
            Some(PassiveEvent::MoveTo { .. })));
    }

    #[test]
    fn out_of_domain_scalars_do_not_act() {
        let mut rng = Rng::new(9);
        // Polar bear: negative / NaN distance is not "close";
        // 16 still is, anger still overrides distance.
        assert!(!polar_bear_hostile(true, true, -1.0, false));
        assert!(!polar_bear_hostile(true, true, f64::NAN, false));
        assert!(polar_bear_hostile(true, true, 16.0, false));
        assert!(!polar_bear_hostile(true, true, 16.5, false));
        assert!(polar_bear_hostile(true, false, 100.0, true));

        // Panic water search: negative range (incl. the
        // i32::MIN negation panic) finds nothing; range 5
        // still finds the water.
        let cow = snap(Species::Cow);
        let water = |p: BlockPos| p == BlockPos::new(2, 0, 0);
        assert_eq!(panic_water_pos(&cow, i32::MIN, false, water),
                   None);
        assert_eq!(panic_water_pos(&cow, -1, false, water), None);
        assert_eq!(panic_water_pos(&cow, 5, false, water),
                   Some(BlockPos::new(2, 0, 0)));

        // Sheep dye: colour 16+ is corrupt — no recolour, no
        // consume; colour 14 still dyes and consumes.
        let sheep = snap(Species::Sheep);
        let mut state = AnimalState::default();
        let mut ev = Vec::new();
        assert_eq!(interact_special(&sheep, &mut state,
            "minecraft:red_dye", Some(200), false, &mut rng,
            &mut ev), InteractResult::Pass);
        assert_eq!(state.wool_color, 0);
        assert!(ev.is_empty(), "{ev:?}");
        assert_eq!(interact_special(&sheep, &mut state,
            "minecraft:red_dye", Some(14), false, &mut rng,
            &mut ev), InteractResult::Consumed);
        assert_eq!(state.wool_color, 14);
        assert!(ev.iter().any(|e| matches!(
            e, PassiveEvent::ConsumeHeldItem)));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_integer_extreme_species_tick {
    use super::*;

    fn snap(species: Species) -> Snapshot {
        Snapshot::new(1, species, Vec3::ZERO, 0.9, 1.4, 20.0)
    }

    // Integer-extreme / unbounded-scalar gaps the NaN audit
    // did not cover: the dolphin air countdown was the one
    // non-saturating timer decrement in the species tick
    // (fish/axolotl go through `fish_air_tick`), and the
    // panic water search scanned a (2*range+1)^2 box with
    // no upper bound on `range`. Normal values unchanged.
    #[test]
    fn dolphin_corrupt_air_clamps_to_zero_and_needs_air() {
        let mut rng = Rng::new(11);
        let mut dolphin = snap(Species::Dolphin);
        dolphin.in_water = true;
        let base = PassiveTickInput {
            snap: &dolphin, neighbours: &[], items: &[],
            held_filter: None, stack_limit: 64,
            player_moved_fast: false,
            water_spot: None, land_spot: None,
        };
        let input = PassiveSpeciesInput::new(&base);
        // i32::MIN: debug panic / release wrap to i32::MAX
        // before; now clamps to 0 and still needs air.
        for corrupt in [i32::MIN, -1, 0] {
            let mut sp = PassiveSpeciesState {
                air: corrupt, ..Default::default()
            };
            let out = tick_passive_species(
                &input, &mut AnimalState::default(), &mut sp,
                None, &mut rng);
            assert_eq!(sp.air, 0, "air={corrupt}");
            assert!(out.needs_air, "air={corrupt}");
        }
        // Normal countdown and out-of-water refill unchanged.
        let mut sp = PassiveSpeciesState {
            air: 100, ..Default::default()
        };
        let out = tick_passive_species(
            &input, &mut AnimalState::default(), &mut sp,
            None, &mut rng);
        assert_eq!(sp.air, 99);
        assert!(out.needs_air);
        let mut dry = snap(Species::Dolphin);
        dry.in_water = false;
        let base = PassiveTickInput {
            snap: &dry, neighbours: &[], items: &[],
            held_filter: None, stack_limit: 64,
            player_moved_fast: false,
            water_spot: None, land_spot: None,
        };
        let input = PassiveSpeciesInput::new(&base);
        let mut sp = PassiveSpeciesState {
            air: i32::MIN, ..Default::default()
        };
        tick_passive_species(
            &input, &mut AnimalState::default(), &mut sp,
            None, &mut rng);
        assert_eq!(sp.air, DOLPHIN_MAX_AIR);
    }

    #[test]
    fn panic_water_huge_range_is_bounded_not_a_hang() {
        let cow = snap(Species::Cow);
        // Water inside the cap is still found at i32::MAX
        // range (this returned only after ~2^64 iterations
        // before the cap).
        let near = |p: BlockPos| p == BlockPos::new(2, 0, 0);
        assert_eq!(panic_water_pos(&cow, i32::MAX, false, near),
                   Some(BlockPos::new(2, 0, 0)));
        // Water beyond the cap is not scanned for, however
        // large the corrupt range claims to be.
        let far = |p: BlockPos| p == BlockPos::new(100, 0, 0);
        assert_eq!(panic_water_pos(&cow, i32::MAX, false, far),
                   None);
        // Vanilla ranges unchanged: 5 finds, 1 does not.
        assert_eq!(panic_water_pos(&cow, 5, false, near),
                   Some(BlockPos::new(2, 0, 0)));
        assert_eq!(panic_water_pos(&cow, 1, false, near), None);
        assert_eq!(panic_water_pos(&cow, 7, false, near),
                   Some(BlockPos::new(2, 0, 0)));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_frog_tongue_prey {
    use super::*;

    // Frog tongue evidence gap: prey (small slime / magma
    // cube) is hostile-lane, so `entities` feeds
    // `target_species: None` for it and the old `Some(prey)`
    // gate made the tongue unreachable live; and the
    // froglight was emitted for any prey, though only a
    // magma cube drops one (a small slime drops nothing).
    fn run(prey: bool, magma: bool, dist: f64)
        -> PassiveSpeciesOutput
    {
        let frog = Snapshot::new(
            1, Species::Frog, Vec3::ZERO, 0.5, 0.5, 10.0);
        let base = PassiveTickInput::new(&frog, &[]);
        let mut input = PassiveSpeciesInput::new(&base);
        // Live shape: no passive species for slime/magma.
        input.target_species = None;
        input.target_pos = Some(Vec3::new(dist, 0.0, 0.0));
        input.target_small_slime_or_magma = prey;
        input.target_small_magma = magma;
        let mut state = AnimalState::default();
        state.variant = 1; // cold -> verdant froglight
        tick_passive_species(
            &input, &mut state,
            &mut PassiveSpeciesState::default(), None,
            &mut Rng::new(7))
    }
    fn froglights(out: &PassiveSpeciesOutput) -> Vec<&str> {
        out.decision.events.iter().filter_map(|e| match e {
            PassiveEvent::SpawnItem { item, .. }
                if item.contains("froglight") => Some(item.as_str()),
            _ => None,
        }).collect()
    }

    #[test]
    fn small_slime_is_eaten_without_froglight() {
        let out = run(true, false, 1.0);
        assert!(out.decision.events.iter().any(|e| matches!(
            e, PassiveEvent::TongueEat { target_species: None })),
            "{:?}", out.decision.events);
        assert!(froglights(&out).is_empty(),
            "{:?}", out.decision.events);
        assert_eq!(out.decision.goal, "tongue");
    }

    #[test]
    fn small_magma_is_eaten_with_variant_froglight() {
        // Magma flag alone also implies tongue prey.
        for prey in [true, false] {
            let out = run(prey, true, 1.0);
            assert!(out.decision.events.iter().any(|e| matches!(
                e, PassiveEvent::TongueEat { .. })),
                "prey={prey} {:?}", out.decision.events);
            assert_eq!(froglights(&out),
                ["minecraft:verdant_froglight"], "prey={prey}");
        }
        // Beyond eating distance: hunt, no eat, no drop;
        // no prey flag at all: no tongue however close.
        let out = run(true, true, 5.0);
        assert_eq!(out.decision.goal, "hunt");
        assert!(froglights(&out).is_empty());
        let out = run(false, false, 1.0);
        assert!(!out.decision.events.iter().any(|e| matches!(
            e, PassiveEvent::TongueEat { .. })),
            "{:?}", out.decision.events);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_mooshroom_stew_flower {
    use super::*;

    // Brown mooshroom stew gap: `suspicious` was
    // `variant == 1` alone, so every bowl on a brown
    // mooshroom minted suspicious stew although no flower
    // had ever been fed (and there was no flower-feeding
    // arm at all). Vanilla: feed one small stew flower,
    // the next bowl is suspicious carrying that flower,
    // then the store is empty again.
    fn mooshroom(variant: u8) -> (Snapshot, AnimalState) {
        let snap = Snapshot::new(
            1, Species::Mooshroom, Vec3::ZERO, 0.9, 1.4, 10.0);
        let state = AnimalState {
            variant, ..Default::default()
        };
        (snap, state)
    }
    fn act(snap: &Snapshot, state: &mut AnimalState, held: &str,
           creative: bool) -> (InteractResult, Vec<PassiveEvent>) {
        let mut ev = Vec::new();
        let r = interact_special(snap, state, held, None,
            creative, &mut Rng::new(3), &mut ev);
        (r, ev)
    }
    fn stew(ev: &[PassiveEvent]) -> (bool, Option<String>) {
        ev.iter().find_map(|e| match e {
            PassiveEvent::StewFromMooshroom {
                suspicious, flower } =>
                Some((*suspicious, flower.clone())),
            _ => None,
        }).expect("stew event")
    }

    #[test]
    fn brown_without_flower_gives_plain_stew() {
        let (snap, mut st) = mooshroom(1);
        let (r, ev) = act(&snap, &mut st, "minecraft:bowl", false);
        assert_eq!(r, InteractResult::Consumed);
        assert_eq!(stew(&ev), (false, None));
        // Red mooshroom: plain too, and a corrupt stored
        // flower on it is dropped, never served.
        let (snap, mut st) = mooshroom(0);
        st.stew_flower = Some("minecraft:poppy".into());
        let (_, ev) = act(&snap, &mut st, "minecraft:bowl", false);
        assert_eq!(stew(&ev), (false, None));
        assert!(st.stew_flower.is_none());
    }

    #[test]
    fn fed_flower_makes_one_suspicious_stew_then_clears() {
        let (snap, mut st) = mooshroom(1);
        let (r, ev) = act(&snap, &mut st, "minecraft:poppy", false);
        assert_eq!(r, InteractResult::Consumed);
        assert!(ev.contains(&PassiveEvent::ConsumeHeldItem));
        assert_eq!(st.stew_flower.as_deref(),
                   Some("minecraft:poppy"));
        // A second flower is refused unconsumed.
        let (r, ev) = act(&snap, &mut st, "minecraft:allium", false);
        assert_eq!(r, InteractResult::Pass);
        assert!(ev.is_empty(), "{ev:?}");
        assert_eq!(st.stew_flower.as_deref(),
                   Some("minecraft:poppy"));
        // Bowl serves it once; the next bowl is plain.
        let (_, ev) = act(&snap, &mut st, "minecraft:bowl", false);
        assert_eq!(stew(&ev),
                   (true, Some("minecraft:poppy".into())));
        assert!(st.stew_flower.is_none());
        let (_, ev) = act(&snap, &mut st, "minecraft:bowl", false);
        assert_eq!(stew(&ev), (false, None));
        // Creative feeding stores without consuming; generic
        // tulip canonicalises to red tulip as in crafting.
        let (r, ev) = act(&snap, &mut st, "minecraft:tulip", true);
        assert_eq!(r, InteractResult::Consumed);
        assert!(!ev.contains(&PassiveEvent::ConsumeHeldItem));
        assert_eq!(st.stew_flower.as_deref(),
                   Some("minecraft:red_tulip"));
        // Shearing into a cow drops the stored flower.
        let (r, _) = act(&snap, &mut st, "minecraft:shears", false);
        assert_eq!(r, InteractResult::SuccessNoConsume);
        assert!(st.stew_flower.is_none());
    }

    #[test]
    fn only_adult_brown_takes_stew_flowers() {
        // Red mooshroom and baby brown refuse the flower.
        let (snap, mut st) = mooshroom(0);
        assert_eq!(act(&snap, &mut st, "minecraft:poppy", false).0,
                   InteractResult::Pass);
        let (snap, mut st) = mooshroom(1);
        st.age = -100;
        assert_eq!(act(&snap, &mut st, "minecraft:poppy", false).0,
                   InteractResult::Pass);
        assert!(st.stew_flower.is_none());
        // Tall / non-effect / post-1.21.50 flowers refused;
        // every Horizon stew-effect flower accepted.
        for bad in ["minecraft:sunflower", "minecraft:lilac",
                    "minecraft:pink_petals",
                    "minecraft:flowering_azalea",
                    "minecraft:golden_dandelion",
                    "minecraft:wheat"] {
            assert_eq!(mooshroom_stew_flower(bad), None, "{bad}");
        }
        for good in ["minecraft:dandelion", "minecraft:torchflower",
                     "minecraft:blue_orchid", "minecraft:allium",
                     "minecraft:azure_bluet",
                     "minecraft:orange_tulip",
                     "minecraft:white_tulip",
                     "minecraft:pink_tulip",
                     "minecraft:oxeye_daisy",
                     "minecraft:cornflower",
                     "minecraft:wither_rose",
                     "minecraft:lily_of_the_valley",
                     "minecraft:open_eyeblossom",
                     "minecraft:closed_eyeblossom"] {
            assert_eq!(mooshroom_stew_flower(good), Some(good));
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_axolotl_hunt_cooldown {
    use super::*;

    // Axolotl hunt defect: target acquisition started the
    // 2400-tick post-kill hunting cooldown, so
    // `axolotl_prey_eligible` refused the same prey on the
    // very next tick — the hunt goal fired for exactly one
    // tick, then the axolotl rested instead of reaching its
    // prey. Acquisition must not start the cooldown; a
    // preset/restored cooldown still gates the hunt.
    fn tick(
        state: &mut AnimalState,
        sp: &mut PassiveSpeciesState,
    ) -> PassiveSpeciesOutput {
        let snap = Snapshot::new(
            1, Species::Axolotl, Vec3::ZERO, 0.75, 0.42, 14.0);
        let prey = [Neighbour::mob(
            2, Species::Cod, Vec3::new(5.0, 0.0, 0.0))];
        let base = PassiveTickInput::new(&snap, &prey);
        let input = PassiveSpeciesInput::new(&base);
        tick_passive_species(
            &input, state, sp, None, &mut Rng::new(7))
    }

    #[test]
    fn hunt_persists_across_ticks_until_prey_gone() {
        let mut state = AnimalState::default();
        let mut sp = PassiveSpeciesState::default();
        for _ in 0..3 {
            let out = tick(&mut state, &mut sp);
            assert_eq!(out.decision.goal, "hunt",
                "{:?}", out.decision.events);
            assert!(out.decision.handled);
            assert_eq!(sp.cooldown, 0,
                "acquisition must not start the cooldown");
        }
        // A preset post-kill cooldown still refuses prey
        // (and counts down one per tick at the tick head).
        sp.cooldown = AXOLOTL_HUNTING_COOLDOWN as i32;
        let out = tick(&mut state, &mut sp);
        assert_ne!(out.decision.goal, "hunt");
        assert_eq!(sp.cooldown,
            AXOLOTL_HUNTING_COOLDOWN as i32 - 1);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_decision_borrow_no_clone {
    use super::*;

    // Speed defect: `tick_passive_decision` cloned every
    // same-dimension neighbour (incl. its `holding` String)
    // and every dropped item (incl. its `item` String) into
    // fresh Vecs on every mob tick — and the items copy was
    // never read. The decision now borrows the slices and
    // filters dimension at each read site. Regression guard:
    // a cross-dimension neighbour must stay invisible to
    // every site that relied on the cloned pre-filter
    // (anger validity, panic attacker, fox flee, cat hunt,
    // follow owner), dropped items must not claim the tick,
    // and the same-dimension controls must still fire.
    fn decision(
        snap: &Snapshot,
        neighbours: &[Neighbour],
        items: &[ItemSnapshot],
        state: &mut AnimalState,
    ) -> PassiveTickOutput {
        let mut input = PassiveTickInput::new(snap, neighbours);
        input.items = items;
        tick_passive_decision(&input, state, None, &mut Rng::new(7))
    }
    fn player_at(id: u64, x: f64, dimension: i32) -> Neighbour {
        let mut n = Neighbour::player(id, Vec3::new(x, 0.0, 0.0));
        n.dimension = dimension;
        n
    }

    #[test]
    fn cross_dimension_neighbours_stay_invisible() {
        // Fox flee + unread items: a player 4 blocks away in
        // another dimension (holding a non-tempt item) and a
        // same-dimension dropped berry claim nothing; the
        // same player here still makes the fox flee.
        let snap = Snapshot::new(
            1, Species::Fox, Vec3::ZERO, 0.6, 0.7, 10.0);
        let mut threat = player_at(2, 4.0, 1);
        threat.holding = Some("minecraft:stone".into());
        let items = [ItemSnapshot::new(
            0, "minecraft:sweet_berries".into(), 1,
            Vec3::new(1.0, 0.0, 0.0))];
        let out = decision(
            &snap, &[threat.clone()], &items,
            &mut AnimalState::default());
        assert!(!out.handled, "{:?}", out.events);
        threat.dimension = 0;
        let out = decision(
            &snap, &[threat], &[],
            &mut AnimalState::default());
        assert_eq!(out.goal, "flee");

        // Cat hunt: rabbit in another dimension is no prey.
        let snap = Snapshot::new(
            1, Species::Cat, Vec3::ZERO, 0.6, 0.7, 10.0);
        let mut prey = Neighbour::mob(
            2, Species::Rabbit, Vec3::new(5.0, 0.0, 0.0));
        prey.dimension = 1;
        let out = decision(
            &snap, &[prey.clone()], &[],
            &mut AnimalState::default());
        assert!(!out.handled, "{:?}", out.events);
        prey.dimension = 0;
        let out = decision(
            &snap, &[prey], &[], &mut AnimalState::default());
        assert_eq!(out.goal, "hunt");

        // Follow owner: owner in another dimension reads as
        // gone (latch dropped, no teleport); here it teleports.
        let mut snap = Snapshot::new(
            1, Species::Wolf, Vec3::ZERO, 0.6, 0.85, 20.0);
        snap.tame = true;
        snap.owner = Some(2);
        let mut state = AnimalState {
            following_owner: true, ..Default::default()
        };
        let out = decision(
            &snap, &[player_at(2, 20.0, 1)], &[], &mut state);
        assert!(!out.handled, "{:?}", out.events);
        assert!(!state.following_owner);
        let out = decision(
            &snap, &[player_at(2, 20.0, 0)], &[],
            &mut AnimalState::default());
        assert_eq!(out.goal, "follow_owner");
        assert!(out.events.iter().any(|e| matches!(
            e, PassiveEvent::TeleportToOwner { .. })));

        // Anger validity: target in another dimension is
        // forgiven; here the countdown just ticks down.
        let snap = Snapshot::new(
            1, Species::Wolf, Vec3::ZERO, 0.6, 0.85, 20.0);
        let angry = || AnimalState {
            anger: 100, angry_at: Some(2),
            ..Default::default()
        };
        let mut state = angry();
        let out = decision(
            &snap, &[player_at(2, 4.0, 1)], &[], &mut state);
        assert_eq!(state.anger, 0);
        assert!(out.events.contains(&PassiveEvent::AngerStopped));
        let mut state = angry();
        decision(&snap, &[player_at(2, 4.0, 0)], &[], &mut state);
        assert_eq!(state.anger, 99);

        // Panic attacker: flee-away spot must not be derived
        // from an attacker in another dimension; here the
        // pig flees directly away from them.
        let mut snap = Snapshot::new(
            1, Species::Pig, Vec3::ZERO, 0.9, 0.9, 10.0);
        snap.age_ticks = 1000;
        snap.last_damage = Some((DamageKind::Melee, 1000));
        snap.last_attacker = Some(2);
        let out = decision(
            &snap, &[player_at(2, 4.0, 1)], &[],
            &mut AnimalState::default());
        assert!(!out.handled, "{:?}", out.events);
        let out = decision(
            &snap, &[player_at(2, 4.0, 0)], &[],
            &mut AnimalState::default());
        assert_eq!(out.goal, "panic");
        assert_eq!(out.move_to.map(|(pos, _)| pos.x), Some(-8.0));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_hot_path_no_scan_no_clone {
    use super::*;

    // Speed defects fixed together, all on the per-mob
    // per-tick path: `Species::def()` linearly scanned the
    // 41-entry table on every call (several calls per tick),
    // every nearest-neighbour selection recomputed both
    // distances in its `min_by` comparator (the champion's
    // distance once per remaining neighbour), and
    // `tick_passive_species` cloned every decision event
    // (incl. item Strings / id Vecs) just to merge it behind
    // the species-phase events. The fixes are O(1) index,
    // single-pass nearest, and `Vec::append` move-merge.
    // These tests pin the semantics each fix relies on.

    #[test]
    fn species_def_table_stays_in_enum_order() {
        // `def()` indexes `SPECIES_DEFS` by discriminant;
        // a table reorder or a new species inserted in only
        // one of the two lists must fail here, not silently
        // hand a mob another species' behaviour table.
        assert_eq!(SPECIES_DEFS.len(), Species::ALL.len());
        for (i, species) in Species::ALL.iter().enumerate() {
            assert_eq!(*species as usize, i, "{species:?}");
            assert_eq!(SPECIES_DEFS[i].species, *species);
            assert_eq!(species.def().species, *species);
        }
    }

    #[test]
    fn nearest_neighbour_keeps_min_by_tie_and_nan_rules() {
        let snap = Snapshot::new(
            1, Species::Pig, Vec3::ZERO, 0.9, 0.9, 10.0);
        let mut dead = Neighbour::player(2, Vec3::new(1.0, 0.0, 0.0));
        dead.alive = false;
        let mut other_dim =
            Neighbour::player(3, Vec3::new(1.0, 0.0, 0.0));
        other_dim.dimension = 1;
        // Equally near (3 blocks either side): `min_by`
        // returns the LAST minimum, and so must the
        // single-pass replacement — fox flee / breed /
        // cat hunt target choice depends on it.
        let neighbours = [
            dead, other_dim,
            Neighbour::player(10, Vec3::new(3.0, 0.0, 0.0)),
            Neighbour::player(11, Vec3::new(-3.0, 0.0, 0.0)),
            Neighbour::player(12, Vec3::new(4.0, 0.0, 0.0)),
        ];
        assert_eq!(
            nearest_neighbour(&snap, &neighbours, |_| true)
                .map(|n| n.id),
            Some(11));
        // Predicate still gates candidates.
        assert_eq!(
            nearest_neighbour(&snap, &neighbours, |n| n.id == 12)
                .map(|n| n.id),
            Some(12));

        // NaN distance (`total_cmp` sorts it above finite)
        // never beats a real neighbour, in either order;
        // with only corrupt positions the last one wins,
        // exactly as `min_by` behaved.
        let nan = Neighbour::player(
            20, Vec3::new(f64::NAN, 0.0, 0.0));
        let real = Neighbour::player(21, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(
            nearest_neighbour(
                &snap, &[nan.clone(), real.clone()], |_| true)
                .map(|n| n.id),
            Some(21));
        assert_eq!(
            nearest_neighbour(&snap, &[real, nan.clone()], |_| true)
                .map(|n| n.id),
            Some(21));
        let nan2 = Neighbour::player(
            22, Vec3::new(0.0, f64::NAN, 0.0));
        assert_eq!(
            nearest_neighbour(&snap, &[nan, nan2], |_| true)
                .map(|n| n.id),
            Some(22));
    }

    #[test]
    fn tempt_and_follow_parent_keep_nearest_semantics() {
        // Tempt: equally near carrot holders, last wins;
        // the shy cat/ocelot moved-fast gate still refuses.
        let pig = Snapshot::new(
            1, Species::Pig, Vec3::ZERO, 0.9, 0.9, 10.0);
        let holder = |id: u64, x: f64, item: &str| {
            let mut n = Neighbour::player(id, Vec3::new(x, 0.0, 0.0));
            n.holding = Some(item.into());
            n
        };
        let neighbours = [
            holder(10, 3.0, "minecraft:carrot"),
            holder(11, -3.0, "minecraft:carrot"),
            holder(12, 2.0, "minecraft:stone"),
        ];
        assert_eq!(
            tempt_target(&pig, &neighbours, false).map(|n| n.id),
            Some(11));
        let cat = Snapshot::new(
            1, Species::Cat, Vec3::ZERO, 0.6, 0.7, 10.0);
        let cod = [holder(10, 3.0, "minecraft:cod")];
        assert!(tempt_target(&cat, &cod, true).is_none());
        assert_eq!(
            tempt_target(&cat, &cod, false).map(|n| n.id),
            Some(10));

        // Follow parent: baby state required, adults of the
        // same species only, strictly beyond 3 blocks and
        // within 16, last of an equally-near pair wins.
        let baby = AnimalState { age: -100, ..Default::default() };
        let mut baby_neighbour =
            Neighbour::mob(9, Species::Pig, Vec3::new(3.5, 0.0, 0.0));
        baby_neighbour.baby = true;
        let neighbours = [
            Neighbour::mob(8, Species::Pig, Vec3::new(2.0, 0.0, 0.0)),
            baby_neighbour,
            Neighbour::mob(10, Species::Pig, Vec3::new(4.0, 0.0, 0.0)),
            Neighbour::mob(11, Species::Pig, Vec3::new(-4.0, 0.0, 0.0)),
            Neighbour::mob(12, Species::Cow, Vec3::new(3.5, 0.0, 0.0)),
        ];
        assert_eq!(
            follow_parent_target(&pig, &baby, &neighbours)
                .map(|n| n.id),
            Some(11));
        assert!(follow_parent_target(
            &pig, &AnimalState::default(), &neighbours).is_none());
    }

    #[test]
    fn gated_nearest_reuses_range_distance_without_changing_choice() {
        // Regression for the double-distance ranged scans:
        // the gate still rejects before any distance is
        // needed, the range test and ranking share the one
        // squared distance, equally-near candidates keep
        // last-wins, and out-of-range / NaN candidates are
        // refused by the range test exactly as before.
        let snap = Snapshot::new(
            1, Species::Pig, Vec3::ZERO, 0.9, 0.9, 10.0);
        let neighbours = [
            Neighbour::mob(10, Species::Pig, Vec3::new(1.0, 0.0, 0.0)),
            Neighbour::player(11, Vec3::new(3.0, 0.0, 0.0)),
            Neighbour::player(12, Vec3::new(-3.0, 0.0, 0.0)),
            Neighbour::player(13, Vec3::new(20.0, 0.0, 0.0)),
            Neighbour::player(14, Vec3::new(f64::NAN, 0.0, 0.0)),
        ];
        let (chosen, dist_sqr) = nearest_neighbour_gated(
            &snap, &neighbours,
            |n| n.is_player,
            |_, d| d <= 100.0,
        ).expect("two in-range players");
        assert_eq!(chosen.id, 12);
        assert_eq!(dist_sqr, 9.0);

        // The breed split (`mate_self_ok` once +
        // `mate_neighbour_gate` per partner) composes to
        // exactly `can_mate_neighbour`, boundary included.
        let mut state = AnimalState::default();
        state.in_love = 100;
        let mut partner =
            Neighbour::mob(2, Species::Pig, Vec3::new(8.0, 0.0, 0.0));
        partner.in_love = true;
        assert!(can_mate_neighbour(&snap, &state, &partner));
        partner.pos = Vec3::new(8.1, 0.0, 0.0);
        assert!(!can_mate_neighbour(&snap, &state, &partner));
        partner.pos = Vec3::new(8.0, 0.0, 0.0);
        partner.baby = true;
        assert!(!can_mate_neighbour(&snap, &state, &partner));
        partner.baby = false;
        state.panicking = true;
        assert!(!can_mate_neighbour(&snap, &state, &partner));
    }

    #[test]
    fn anger_target_existence_scan_keeps_validity_rules() {
        // The anger `SetTarget` refresh no longer runs a
        // nearest scan for a known id; it must still skip
        // creative / dead / other-dimension copies and find
        // the live same-dimension survival player, once.
        let snap = Snapshot::new(
            1, Species::Wolf, Vec3::ZERO, 0.6, 0.85, 20.0);
        let mut creative =
            Neighbour::player(9, Vec3::new(1.0, 0.0, 0.0));
        creative.creative_or_spectator = true;
        let mut dead =
            Neighbour::player(9, Vec3::new(1.0, 0.0, 0.0));
        dead.alive = false;
        let mut other_dim =
            Neighbour::player(9, Vec3::new(1.0, 0.0, 0.0));
        other_dim.dimension = 1;
        let neighbours = [
            creative, dead, other_dim,
            Neighbour::player(9, Vec3::new(100.0, 0.0, 0.0)),
        ];
        let base = PassiveTickInput::new(&snap, &neighbours);
        let input = PassiveSpeciesInput::new(&base);
        let mut state = AnimalState::default();
        state.anger = 400;
        state.angry_at = Some(9);
        let out = tick_passive_species(
            &input, &mut state,
            &mut PassiveSpeciesState::default(), None,
            &mut Rng::new(7));
        assert_eq!(state.angry_at, Some(9));
        assert_eq!(
            out.decision.events.iter()
                .filter(|e| **e == PassiveEvent::SetTarget(Some(9)))
                .count(),
            1, "{:?}", out.decision.events);
    }

    #[test]
    fn species_tick_merges_events_in_order_without_loss() {
        // Species-phase event (bee finishes pollinating)
        // must stay ahead of the decision event (tempt
        // MoveTo toward the flower holder), exactly once
        // each, after the clone-merge became a move-merge.
        let snap = Snapshot::new(
            1, Species::Bee, Vec3::ZERO, 0.7, 0.6, 10.0);
        let mut player =
            Neighbour::player(2, Vec3::new(5.0, 0.0, 0.0));
        player.holding = Some("minecraft:dandelion".into());
        let neighbours = [player];
        let base = PassiveTickInput::new(&snap, &neighbours);
        let mut input = PassiveSpeciesInput::new(&base);
        input.at_flower = true;
        let mut state = AnimalState::default();
        let mut sp = PassiveSpeciesState::default();
        sp.bee.pollinate_ticks = BEE_POLLINATE_TICKS;
        let out = tick_passive_species(
            &input, &mut state, &mut sp, None, &mut Rng::new(7));
        assert!(out.decision.handled);
        assert_eq!(out.decision.goal, "tempt");
        assert_eq!(out.decision.events.len(), 2, "{:?}",
            out.decision.events);
        assert!(matches!(
            out.decision.events[0],
            PassiveEvent::Particles {
                id: "minecraft:falling_nectar_particle", count: 5
            }));
        assert!(matches!(
            out.decision.events[1],
            PassiveEvent::MoveTo { pos, speed }
                if pos.x == 5.0 && speed == 1.25));
        assert!(sp.bee.has_nectar());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_coincident_flee {
    use super::*;

    // Regression: a threat standing exactly on the mob made
    // fox (player + predator) and worried-panda flee emit
    // `MoveTo` to the mob's own position while claiming the
    // tick, and goal-panic ended as "nowhere to go".
    // Rabbit/fish avoid already fell back to +8 x; all flee
    // sites now share `flee_away_pos`. Controls pin the
    // ordinary directly-away spot and the NaN-attacker
    // panic refusal (no invented spot for corrupt input).
    fn pos() -> Vec3 { Vec3::new(10.0, 64.0, 10.0) }

    fn decision(
        snap: &Snapshot, neighbours: &[Neighbour],
    ) -> PassiveTickOutput {
        let input = PassiveTickInput::new(snap, neighbours);
        tick_passive_decision(
            &input, &mut AnimalState::default(), None,
            &mut Rng::new(7))
    }
    fn species_tick(
        snap: &Snapshot, neighbours: &[Neighbour],
        state: &mut AnimalState,
    ) -> PassiveSpeciesOutput {
        let base = PassiveTickInput::new(snap, neighbours);
        let input = PassiveSpeciesInput::new(&base);
        tick_passive_species(
            &input, state, &mut PassiveSpeciesState::default(),
            None, &mut Rng::new(7))
    }

    #[test]
    fn coincident_threat_flees_instead_of_staying() {
        // Fox vs player on the same spot (shared decision).
        let snap = Snapshot::new(1, Species::Fox, pos(), 0.6, 0.7, 10.0);
        let out = decision(&snap, &[Neighbour::player(2, pos())]);
        assert_eq!(out.goal, "flee");
        assert_eq!(out.move_to.map(|(pos, _)| pos.x), Some(18.0));
        // Control: player 4 blocks east, flee 8 blocks west.
        let east = Vec3::new(14.0, 64.0, 10.0);
        let out = decision(&snap, &[Neighbour::player(2, east)]);
        assert_eq!(out.goal, "flee");
        assert_eq!(out.move_to.map(|(pos, _)| pos.x), Some(2.0));

        // Fox vs wolf predator on the same spot (species tick).
        let wolf = Neighbour::mob(2, Species::Wolf, pos());
        let out = species_tick(
            &snap, &[wolf], &mut AnimalState::default());
        assert_eq!(out.decision.goal, "flee");
        assert_eq!(
            out.decision.move_to.map(|(pos, _)| pos.x), Some(18.0));

        // Worried panda vs player on the same spot.
        let snap = Snapshot::new(1, Species::Panda, pos(), 1.3, 1.25, 20.0);
        let mut state = AnimalState {
            variant: panda_gene_id(PandaGene::Worried),
            ..Default::default()
        };
        let out = species_tick(
            &snap, &[Neighbour::player(2, pos())], &mut state);
        assert_eq!(out.decision.goal, "flee");
        assert_eq!(
            out.decision.move_to.map(|(pos, _)| pos.x), Some(18.0));

        // Goal-panic with the attacker on the same spot:
        // panic runs toward the fallback spot, not ends.
        let mut snap = Snapshot::new(1, Species::Pig, pos(), 0.9, 0.9, 10.0);
        snap.age_ticks = 1000;
        snap.last_damage = Some((DamageKind::Melee, 1000));
        snap.last_attacker = Some(2);
        let out = decision(&snap, &[Neighbour::player(2, pos())]);
        assert_eq!(out.goal, "panic");
        assert_eq!(out.move_to.map(|(pos, _)| pos.x), Some(18.0));

        // Corrupt attacker position: no invented flee spot,
        // panic still refuses (finite filter in tick_panic).
        let nan = Vec3::new(f64::NAN, 64.0, 10.0);
        let out = decision(&snap, &[Neighbour::player(2, nan)]);
        assert!(!out.handled, "{:?}", out.events);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_fox_prey_nearest {
    use super::*;

    // Regression: fox prey selection was
    // `min_by_key(priority)` -- distance never broke a
    // priority tie, so the first-listed equally preferred
    // prey won however far it was, and the fox ran past
    // nearer prey of the same kind. Selection is now
    // priority first, then nearest of that priority
    // (first-listed still wins an exact tie, the 16-block
    // range and NaN exclusion are unchanged, and a
    // preferred kind still beats a nearer unpreferred one).

    fn hunt_target_x(
        neighbours: &[Neighbour], state: &mut AnimalState,
    ) -> Option<f64> {
        let snap = Snapshot::new(
            1, Species::Fox, Vec3::new(0.0, 64.0, 0.0), 0.6, 0.7, 10.0);
        let base = PassiveTickInput::new(&snap, neighbours);
        let input = PassiveSpeciesInput::new(&base);
        let out = tick_passive_species(
            &input, state, &mut PassiveSpeciesState::default(),
            None, &mut Rng::new(7));
        assert_eq!(out.decision.goal, "hunt", "{:?}", out.decision.events);
        out.decision.move_to.map(|(pos, _)| pos.x)
    }

    #[test]
    fn fox_hunts_nearest_of_preferred_prey() {
        let chicken = |id: u64, x: f64| {
            Neighbour::mob(id, Species::Chicken, Vec3::new(x, 64.0, 0.0))
        };
        // Far chicken listed first, near chicken second,
        // and a nearer cod (unpreferred for a red fox):
        // the near chicken wins, in either list order.
        let cod = Neighbour::mob(
            4, Species::Cod, Vec3::new(1.0, 64.0, 0.0));
        assert_eq!(
            hunt_target_x(
                &[chicken(2, 12.0), chicken(3, 3.0), cod.clone()],
                &mut AnimalState::default()),
            Some(3.0));
        assert_eq!(
            hunt_target_x(
                &[cod, chicken(3, 3.0), chicken(2, 12.0)],
                &mut AnimalState::default()),
            Some(3.0));
        // Exact distance tie: first listed wins, as before.
        assert_eq!(
            hunt_target_x(
                &[chicken(2, 3.0), chicken(3, -3.0)],
                &mut AnimalState::default()),
            Some(3.0));
        // Snow fox prefers fish: a far cod beats a near
        // chicken (priority still dominates distance).
        let mut snowy = AnimalState::default();
        snowy.variant = 1;
        let cod = Neighbour::mob(
            4, Species::Cod, Vec3::new(10.0, 64.0, 0.0));
        assert_eq!(
            hunt_target_x(&[chicken(2, 2.0), cod], &mut snowy),
            Some(10.0));
        // Out-of-range and NaN prey never start a hunt.
        let snap = Snapshot::new(
            1, Species::Fox, Vec3::new(0.0, 64.0, 0.0), 0.6, 0.7, 10.0);
        for neighbours in [
            vec![chicken(2, 17.0)],
            vec![Neighbour::mob(
                2, Species::Chicken, Vec3::new(f64::NAN, 64.0, 0.0))],
        ] {
            let base = PassiveTickInput::new(&snap, &neighbours);
            let input = PassiveSpeciesInput::new(&base);
            let out = tick_passive_species(
                &input, &mut AnimalState::default(),
                &mut PassiveSpeciesState::default(), None,
                &mut Rng::new(7));
            assert_ne!(out.decision.goal, "hunt");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_cheap_gate_before_scan {
    use super::*;

    // Regression/speed: the panda and polar-bear species
    // arms ran a full nearest-player scan (one distance
    // per player neighbour) every tick even when the
    // cheap half of their rule already decided "no"
    // (non-worried panda; baby or calm cub-less bear),
    // then recomputed `dist()` on the winner. Dolphin
    // grace and wolf begging likewise computed distances
    // for neighbours their cheap gate rejects (argument
    // evaluation / check order). The scans are now gated
    // and the winners reuse the scan's squared distance
    // (rabbit/fish avoid, bee sting too). These tests pin
    // every boundary the gates must preserve.

    fn species_tick(
        snap: &Snapshot, neighbours: &[Neighbour],
        state: &mut AnimalState, cub_near: bool,
    ) -> PassiveSpeciesOutput {
        let base = PassiveTickInput::new(snap, neighbours);
        let mut input = PassiveSpeciesInput::new(&base);
        input.cub_near = cub_near;
        tick_passive_species(
            &input, state, &mut PassiveSpeciesState::default(),
            None, &mut Rng::new(7))
    }
    fn player_x(id: u64, x: f64) -> Neighbour {
        Neighbour::player(id, Vec3::new(x, 64.0, 0.0))
    }

    #[test]
    fn panda_and_polar_gates_keep_boundaries() {
        // Panda: normal gene never flees, worried flees at
        // exactly 8, not beyond it or from a NaN position;
        // equally near players keep last-wins.
        let snap = Snapshot::new(
            1, Species::Panda, Vec3::new(0.0, 64.0, 0.0), 1.3, 1.25, 20.0);
        let out = species_tick(
            &snap, &[player_x(2, 4.0)],
            &mut AnimalState::default(), false);
        assert_ne!(out.decision.goal, "flee");
        let worried = || AnimalState {
            variant: panda_gene_id(PandaGene::Worried),
            ..Default::default()
        };
        let out = species_tick(
            &snap, &[player_x(2, 8.0)], &mut worried(), false);
        assert_eq!(out.decision.goal, "flee");
        assert_eq!(out.decision.move_to.map(|(pos, _)| pos.x), Some(-8.0));
        for neighbours in [
            vec![player_x(2, 8.1)],
            vec![Neighbour::player(2, Vec3::new(f64::NAN, 64.0, 0.0))],
        ] {
            let out = species_tick(
                &snap, &neighbours, &mut worried(), false);
            assert_ne!(out.decision.goal, "flee");
        }
        let out = species_tick(
            &snap, &[player_x(2, 8.0), player_x(3, -8.0)],
            &mut worried(), false);
        assert_eq!(out.decision.move_to.map(|(pos, _)| pos.x), Some(8.0));

        // Polar bear: baby and calm cub-less adult never
        // attack; cub defence ends at exactly 16; anger
        // attacks at any distance; creative never targeted.
        let mut snap = Snapshot::new(
            1, Species::PolarBear, Vec3::new(0.0, 64.0, 0.0), 1.4, 1.4, 30.0);
        snap.baby = true;
        let out = species_tick(
            &snap, &[player_x(2, 4.0)],
            &mut AnimalState::default(), true);
        assert_ne!(out.decision.goal, "attack");
        snap.baby = false;
        let out = species_tick(
            &snap, &[player_x(2, 4.0)],
            &mut AnimalState::default(), false);
        assert_ne!(out.decision.goal, "attack");
        let out = species_tick(
            &snap, &[player_x(2, 16.0)],
            &mut AnimalState::default(), true);
        assert_eq!(out.decision.goal, "attack");
        assert!(out.decision.events.contains(
            &PassiveEvent::SetTarget(Some(2))));
        let out = species_tick(
            &snap, &[player_x(2, 16.1)],
            &mut AnimalState::default(), true);
        assert_ne!(out.decision.goal, "attack");
        let mut angry = AnimalState::default();
        angry.anger = 400;
        angry.angry_at = Some(2);
        let out = species_tick(
            &snap, &[player_x(2, 100.0)], &mut angry, false);
        assert_eq!(out.decision.goal, "attack");
        let mut creative = player_x(2, 4.0);
        creative.creative_or_spectator = true;
        let out = species_tick(
            &snap, &[creative], &mut AnimalState::default(), true);
        assert_ne!(out.decision.goal, "attack");
    }

    #[test]
    fn dolphin_grace_and_wolf_begging_gates_keep_boundaries() {
        // Grace: swimming at exactly 9 counts; a closer
        // non-swimmer, a farther swimmer and a NaN swimmer
        // do not.
        let mut snap = Snapshot::new(
            1, Species::Dolphin, Vec3::new(0.0, 64.0, 0.0), 0.9, 0.6, 10.0);
        snap.in_water = true;
        let swimmer = |id: u64, x: f64| {
            let mut n = player_x(id, x);
            n.swimming = true;
            n
        };
        let neighbours = [
            player_x(2, 2.0),
            swimmer(3, 9.0),
            swimmer(4, 9.1),
            swimmer(5, f64::NAN),
        ];
        let out = species_tick(
            &snap, &neighbours, &mut AnimalState::default(), false);
        assert_eq!(out.grace_player_ids, vec![3]);

        // Begging: bone at exactly 8 counts; empty hands
        // and non-food at point blank and bone beyond 8
        // do not.
        let wolf = Snapshot::new(
            1, Species::Wolf, Vec3::new(0.0, 64.0, 0.0), 0.6, 0.85, 20.0);
        let holder = |x: f64, item: Option<&str>| {
            let mut n = player_x(2, x);
            n.holding = item.map(str::to_owned);
            n
        };
        assert!(wolf_begging(&wolf, &[holder(8.0, Some("minecraft:bone"))]));
        assert!(!wolf_begging(&wolf, &[holder(8.1, Some("minecraft:bone"))]));
        assert!(!wolf_begging(&wolf, &[holder(1.0, Some("minecraft:stone"))]));
        assert!(!wolf_begging(&wolf, &[holder(1.0, None)]));
    }

    #[test]
    fn reused_scan_distance_keeps_avoid_and_sting_boundaries() {
        // Rabbit/fish avoid: strictly inside 8 flees at
        // plan speed, exactly 8 does not.
        let snap = Snapshot::new(
            1, Species::Rabbit, Vec3::new(0.0, 64.0, 0.0), 0.4, 0.5, 3.0);
        let out = species_tick(
            &snap, &[player_x(2, 7.9)],
            &mut AnimalState::default(), false);
        assert_eq!(out.decision.goal, "flee");
        assert_eq!(out.decision.move_to.map(|(_, speed)| speed), Some(2.2));
        let out = species_tick(
            &snap, &[player_x(2, 8.0)],
            &mut AnimalState::default(), false);
        assert_ne!(out.decision.goal, "flee");

        let mut snap = Snapshot::new(
            1, Species::Cod, Vec3::new(0.0, 64.0, 0.0), 0.5, 0.3, 3.0);
        snap.in_water = true;
        let out = species_tick(
            &snap, &[player_x(2, 7.9)],
            &mut AnimalState::default(), false);
        assert_eq!(out.decision.goal, "flee");
        assert_eq!(out.decision.move_to.map(|(_, speed)| speed), Some(1.6));
        let out = species_tick(
            &snap, &[player_x(2, 8.0)],
            &mut AnimalState::default(), false);
        assert_ne!(out.decision.goal, "flee");

        // Bee: sting at exactly 1.5, chase beyond it.
        let snap = Snapshot::new(
            1, Species::Bee, Vec3::new(0.0, 64.0, 0.0), 0.7, 0.6, 10.0);
        let angry = || {
            let mut state = AnimalState::default();
            state.anger = 400;
            state.angry_at = Some(2);
            state
        };
        let out = species_tick(
            &snap, &[player_x(2, 1.5)], &mut angry(), false);
        assert_eq!(out.decision.goal, "sting");
        let out = species_tick(
            &snap, &[player_x(2, 1.6)], &mut angry(), false);
        assert_eq!(out.decision.goal, "attack");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_armadillo_damage_panic {
    use super::*;

    #[test]
    fn damage_panic_matches_wants_panic_species_rule() {
        // Armadillo: environmental causes only, on BOTH
        // paths. `wants_panic` already refused melee; the
        // damage path started panic on it anyway.
        let arm = Snapshot::new(
            1, Species::Armadillo, Vec3::ZERO, 0.7, 0.65, 12.0);
        for kind in [DamageKind::Melee, DamageKind::Projectile] {
            let mut state = AnimalState::default();
            let mut ev = Vec::new();
            assert_eq!(passive_damage(
                &arm, &mut state, &mut PassiveSpeciesState::default(),
                4.0, kind, Some(7), false, 1000,
                &mut Rng::new(1), &mut ev), 4.0);
            assert!(!state.panicking, "{kind:?} panicked armadillo");
        }
        let mut state = AnimalState::default();
        let mut ev = Vec::new();
        passive_damage(
            &arm, &mut state, &mut PassiveSpeciesState::default(),
            4.0, DamageKind::Lava, None, false, 1000,
            &mut Rng::new(1), &mut ev);
        assert!(state.panicking, "lava must panic armadillo");

        // Other species keep the plain panic-cause rule:
        // melee panics, starve does not.
        let cow = Snapshot::new(
            1, Species::Cow, Vec3::ZERO, 0.9, 1.4, 10.0);
        let mut state = AnimalState::default();
        let mut ev = Vec::new();
        passive_damage(
            &cow, &mut state, &mut PassiveSpeciesState::default(),
            4.0, DamageKind::Melee, Some(7), false, 1000,
            &mut Rng::new(1), &mut ev);
        assert!(state.panicking);
        let mut state = AnimalState::default();
        passive_damage(
            &cow, &mut state, &mut PassiveSpeciesState::default(),
            4.0, DamageKind::Starve, None, false, 1000,
            &mut Rng::new(1), &mut ev);
        assert!(!state.panicking);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_panic_water_prune {
    use super::*;
    use std::cell::Cell;

    /// The pre-prune scan, verbatim in behaviour: query
    /// every block in the box, keep the strict-`<` winner.
    fn reference(snap: &Snapshot, range: i32, water: &[BlockPos])
        -> Option<BlockPos>
    {
        let base = snap.pos.block_pos();
        let wide = snap.width.ceil() == 2.0;
        let is_water = |p: BlockPos| water.contains(&p);
        let mut best: Option<(i32, BlockPos)> = None;
        for dx in -range..=range {
            for dz in -range..=range {
                let p = base.offset_saturating(dx, 0, dz);
                if !is_water(p) { continue; }
                if wide && !(is_water(p.offset_saturating(0, 0, 1))
                    && is_water(p.offset_saturating(1, 0, 0))
                    && is_water(p.offset_saturating(1, 0, 1)))
                { continue; }
                let d = p.manhattan(base);
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, p));
                }
            }
        }
        best.map(|(_, p)| p)
    }

    #[test]
    fn prune_keeps_winner_and_skips_discarded_queries() {
        let cow = Snapshot::new(
            1, Species::Cow, Vec3::new(0.5, 64.0, 0.5), 0.9, 1.4, 10.0);
        // Water one block east: found at dx=1, dz=0, after
        // which no remaining candidate can beat d=1 (the
        // only d=0 block is already scanned), so the rest
        // of the 11x11 box is never queried: 6 full
        // columns (dx=-5..=0) + 6 cells (dx=1, dz=-5..=0).
        let queries = Cell::new(0usize);
        let found = panic_water_pos(&cow, 5, false, |p| {
            queries.set(queries.get() + 1);
            p == BlockPos::new(1, 64, 0)
        });
        assert_eq!(found, Some(BlockPos::new(1, 64, 0)));
        assert_eq!(queries.get(), 72, "full box would be 121 queries");

        // Same winner as the unpruned scan on every set:
        // empty, at-feet, four-way tie at d=2 (first in
        // scan order wins), far corners vs near, and a
        // wide mob whose nearer single water fails 2x2.
        let sets: &[&[BlockPos]] = &[
            &[],
            &[BlockPos::new(0, 64, 0)],
            &[BlockPos::new(2, 64, 0), BlockPos::new(0, 64, 3),
              BlockPos::new(-2, 64, 0), BlockPos::new(0, 64, -2)],
            &[BlockPos::new(5, 64, 5), BlockPos::new(-5, 64, -5),
              BlockPos::new(1, 64, 0)],
            &[BlockPos::new(1, 64, 0), BlockPos::new(2, 64, 0),
              BlockPos::new(2, 64, 1), BlockPos::new(3, 64, 0),
              BlockPos::new(3, 64, 1)],
            &[BlockPos::new(-3, 64, 2), BlockPos::new(2, 64, -3),
              BlockPos::new(0, 64, 1)],
        ];
        let camel = Snapshot::new(
            2, Species::Camel, Vec3::new(0.5, 64.0, 0.5), 1.7, 2.3, 32.0);
        for snap in [&cow, &camel] {
            for range in [1, 5, 7] {
                for water in sets {
                    assert_eq!(
                        panic_water_pos(snap, range, false,
                            |p| water.contains(&p)),
                        reference(snap, range, water),
                        "range {range} water {water:?}");
                }
            }
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_expired_anger_restore {
    use super::*;

    fn run(species: Species, anger_end: i64)
        -> (PassiveSpeciesOutput, AnimalState)
    {
        let mut snap = Snapshot::new(
            1, species, Vec3::ZERO, 0.7, 0.6, 10.0);
        snap.age_ticks = 1_000;
        // Survival player inside bee sting range (1.5).
        let neighbours =
            [Neighbour::player(9, Vec3::new(1.0, 0.0, 0.0))];
        let base = PassiveTickInput::new(&snap, &neighbours);
        let input = PassiveSpeciesInput::new(&base);
        // Reloaded state: countdown reset, saved end + target kept.
        let mut state = AnimalState::default();
        state.anger = 0;
        state.anger_end = anger_end;
        state.angry_at = Some(9);
        let out = tick_passive_species(
            &input, &mut state,
            &mut PassiveSpeciesState::default(), None,
            &mut Rng::new(7));
        (out, state)
    }

    #[test]
    fn expired_restored_anger_clears_target() {
        // End exactly reached and long past: no sting, no
        // chase, no golem target, target/end cleared once.
        for species in [Species::Bee, Species::IronGolem] {
            for anger_end in [1_000, 400] {
                let (out, state) = run(species, anger_end);
                assert_eq!(state.anger, 0, "{}", species.name());
                assert_eq!(state.angry_at, None, "{}", species.name());
                assert_eq!(state.anger_end, -1, "{}", species.name());
                assert!(!angry_at_player(&state, 9, false));
                assert!(!out.decision.events.iter().any(|e| matches!(
                    e, PassiveEvent::Sting { .. })),
                    "{} {:?}", species.name(), out.decision.events);
                assert!(!out.decision.events.contains(
                    &PassiveEvent::SetTarget(Some(9))),
                    "{} {:?}", species.name(), out.decision.events);
                assert!(out.decision.events.contains(
                    &PassiveEvent::AngerStopped),
                    "{} {:?}", species.name(), out.decision.events);
                assert!(out.decision.events.contains(
                    &PassiveEvent::SetTarget(None)),
                    "{} {:?}", species.name(), out.decision.events);
                assert_ne!(out.decision.goal, "sting");
                assert_ne!(out.decision.goal, "attack");
            }
        }

        // Not yet expired: restore still revives the anger
        // (400 left, decision countdown ticks it to 399) and
        // the bee stings its target as before.
        let (out, state) = run(Species::Bee, 1_400);
        assert_eq!(state.anger, 399);
        assert_eq!(state.angry_at, Some(9));
        assert!(angry_at_player(&state, 9, false));
        assert!(out.decision.events.iter().any(|e| matches!(
            e, PassiveEvent::Sting { target: 9, .. })),
            "{:?}", out.decision.events);
        assert!(!out.decision.events.contains(
            &PassiveEvent::AngerStopped));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_targetless_anger {
    use super::*;

    // Environmental hurt has no attacker: it must not start
    // targetless persistent anger on either entry point
    // (damage path or species-tick fresh-hurt arm). A
    // targetless `anger > 0` reads under universal anger as
    // angry at every player (`angry_at_player`), blocks wolf
    // leashing via `snap.angry`, and suppresses golem flower
    // offers — a wolf that merely fell turned hostile.
    #[test]
    fn environmental_hurt_starts_no_anger() {
        // Damage path: wolf fall, bee fire, golem drowning.
        for (species, kind) in [
            (Species::Wolf, DamageKind::Fall),
            (Species::Bee, DamageKind::Fire),
            (Species::IronGolem, DamageKind::Drowning),
            (Species::PolarBear, DamageKind::Lava),
        ] {
            let snap = Snapshot::new(
                1, species, Vec3::ZERO, 0.6, 0.85, 20.0);
            let mut state = AnimalState::default();
            let mut ev = Vec::new();
            assert_eq!(passive_damage(
                &snap, &mut state,
                &mut PassiveSpeciesState::default(),
                5.0, kind, None, false, 1000,
                &mut Rng::new(3), &mut ev), 5.0,
                "{}", species.name());
            assert_eq!(state.anger, 0, "{}", species.name());
            assert_eq!(state.angry_at, None, "{}", species.name());
            assert!(!angry_at_player(&state, 9, true),
                "{}", species.name());
            assert!(!ev.iter().any(|e| matches!(
                e, PassiveEvent::AngerStarted { .. })),
                "{} {ev:?}", species.name());
        }

        // Species-tick fresh-hurt arm: same wolf fall, with a
        // bystander player in range and universal anger on.
        let run_tick = |attacker: Option<u64>, kind: DamageKind| {
            let mut wolf = Snapshot::new(
                1, Species::Wolf, Vec3::ZERO, 0.6, 0.85, 20.0);
            wolf.age_ticks = 1000;
            wolf.universal_anger = true;
            wolf.last_damage = Some((kind, 1000));
            wolf.last_attacker = attacker;
            let neighbours =
                [Neighbour::player(9, Vec3::new(4.0, 0.0, 0.0))];
            let base = PassiveTickInput::new(&wolf, &neighbours);
            let input = PassiveSpeciesInput::new(&base);
            let mut state = AnimalState::default();
            let out = tick_passive_species(
                &input, &mut state,
                &mut PassiveSpeciesState::default(), None,
                &mut Rng::new(3));
            (out, state)
        };
        let (out, state) = run_tick(None, DamageKind::Fall);
        assert_eq!(state.anger, 0);
        assert_eq!(state.angry_at, None);
        assert!(!angry_at_player(&state, 9, true));
        assert!(!out.decision.events.iter().any(|e| matches!(
            e, PassiveEvent::AngerStarted { .. })),
            "{:?}", out.decision.events);

        // A real attacker still angers on both paths.
        let (out, state) = run_tick(Some(9), DamageKind::Melee);
        assert!(state.anger > 0);
        assert_eq!(state.angry_at, Some(9));
        assert!(out.decision.events.iter().any(|e| matches!(
            e, PassiveEvent::AngerStarted { target: Some(9), .. })),
            "{:?}", out.decision.events);
        let bee = Snapshot::new(
            1, Species::Bee, Vec3::ZERO, 0.7, 0.6, 10.0);
        let mut state = AnimalState::default();
        let mut ev = Vec::new();
        passive_damage(
            &bee, &mut state, &mut PassiveSpeciesState::default(),
            5.0, DamageKind::Melee, Some(9), false, 1000,
            &mut Rng::new(3), &mut ev);
        assert!(state.anger > 0);
        assert_eq!(state.angry_at, Some(9));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_axolotl_cooldown_gate {
    use super::*;

    // Speed: the axolotl hunt arm scanned every neighbour
    // every tick while the post-kill hunting cooldown ran,
    // although `axolotl_prey_eligible` refuses every prey
    // until it expires. The scan is now gated on
    // `cooldown <= 0`; these boundaries pin what the gate
    // must preserve (the cooldown counts down at the tick
    // head, before the species goals).
    #[test]
    fn cooldown_gate_keeps_hunt_boundaries() {
        let tick = |cooldown: i32| {
            let snap = Snapshot::new(
                1, Species::Axolotl, Vec3::ZERO, 0.75, 0.42, 14.0);
            let prey = [Neighbour::mob(
                2, Species::Cod, Vec3::new(5.0, 0.0, 0.0))];
            let base = PassiveTickInput::new(&snap, &prey);
            let input = PassiveSpeciesInput::new(&base);
            let mut sp = PassiveSpeciesState::default();
            sp.cooldown = cooldown;
            let out = tick_passive_species(
                &input, &mut AnimalState::default(), &mut sp,
                None, &mut Rng::new(7));
            (out, sp.cooldown)
        };
        // Resting: no hunt, cooldown still counts down.
        let (out, cd) = tick(AXOLOTL_HUNTING_COOLDOWN as i32);
        assert_ne!(out.decision.goal, "hunt");
        assert_eq!(cd, AXOLOTL_HUNTING_COOLDOWN as i32 - 1);
        let (out, cd) = tick(2);
        assert_ne!(out.decision.goal, "hunt");
        assert_eq!(cd, 1);
        // Last rest tick: entry 1 counts down to 0 at the
        // tick head and the hunt resumes the same tick.
        let (out, cd) = tick(1);
        assert_eq!(out.decision.goal, "hunt",
            "{:?}", out.decision.events);
        assert_eq!(cd, 0);
        // Ready and corrupt-negative cooldowns hunt, and
        // acquisition still does not start the cooldown.
        for cooldown in [0, -5] {
            let (out, cd) = tick(cooldown);
            assert_eq!(out.decision.goal, "hunt",
                "cooldown {cooldown}: {:?}", out.decision.events);
            assert_eq!(cd, cooldown);
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_sheep_eat_block_recheck {
    use super::*;

    // Regression: completion ignored `block_below`, so grass
    // removed (or the sheep moved onto stone) during the
    // 40-tick eat still regrew wool, aged the baby and
    // reported a finished eat. The edible set is now
    // re-checked on the finishing tick; the uninterrupted
    // path is unchanged.
    #[test]
    fn interrupted_eat_does_not_regrow_or_age() {
        let run = |last_block: &str| {
            let mut st = AnimalState {
                sheared: true, age: -24_000,
                ..AnimalState::default()
            };
            let mut ev = Vec::new();
            assert!(sheep_eat_block_tick(
                &mut st, "minecraft:grass_block", &mut ev));
            assert_eq!(st.eat_block_timer, 40);
            for _ in 0..39 {
                assert!(!sheep_eat_block_tick(
                    &mut st, "minecraft:grass_block", &mut ev));
            }
            assert_eq!(st.eat_block_timer, 1);
            let done = sheep_eat_block_tick(&mut st, last_block, &mut ev);
            (st, ev, done)
        };
        // Interrupted: no regrow, no age-up, no sound, not
        // done; the timer still ends (no stuck eat).
        let (st, ev, done) = run("minecraft:stone");
        assert!(!done);
        assert!(st.sheared);
        assert_eq!(st.age, -24_000);
        assert_eq!(st.eat_block_timer, 0);
        assert!(ev.is_empty(), "{ev:?}");
        // Uninterrupted: exactly the old outcome.
        let (st, ev, done) = run("minecraft:grass_block");
        assert!(done);
        assert!(!st.sheared);
        assert_eq!(st.age, -22_800);
        assert_eq!(ev.len(), 1);
        // Swapping to another edible plant still finishes.
        let (st, _ev, done) = run("minecraft:tall_grass");
        assert!(done && !st.sheared);
        // A non-edible block never starts an eat.
        let mut st = AnimalState::default();
        let mut ev = Vec::new();
        assert!(!sheep_eat_block_tick(&mut st, "minecraft:stone", &mut ev));
        assert_eq!(st.eat_block_timer, 0);
        assert!(ev.is_empty());
    }
}
