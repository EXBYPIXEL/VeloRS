//! Spawn bonus chest placement, from vendored Horizon.
//!
//! The search/stamp is NOT reimplemented here: every cell
//! below is written by Horizon's own
//! `horizon_world::worldgen::bonus_chest::BonusChestFeature::
//! place` (crates/horizon-world/src/worldgen/bonus_chest.rs,
//! 102 lines, LGPL-3.0-or-later, see NOTICE.md), bound
//! through its real `BonusChestFeature::new(&FeatureBlock-
//! Bindings)` entry point -- the same constructor
//! `feature_graph.rs` uses for `"minecraft:bonus_chest"`
//! (feature_graph.rs:363) and the vendored growth test
//! drives end to end (`place_feature_fills_the_bonus_chest`,
//! crates/horizon-world/src/level/growth_tests.rs:794: one
//! chest, `LootTable = minecraft:chests/spawn_bonus_chest`,
//! `LootTableSeed` a long). This module is only the Bedrock
//! boundary adapter, the same shape `features.rs` uses for
//! ore / configured features and the sibling live48 lanes
//! use:
//!
//! * a minimal synthetic Java registry (air / cave_air /
//!   void_air, which `FeatureBlockBindings::new` itself
//!   requires for its `air` triple, plus chest / torch --
//!   the only names `BonusChestFeature::new` resolves --
//!   plus one state per adapter class below: stone, water,
//!   oak_leaves, short_grass) so the vendored constructor
//!   can bind its ids; no Bedrock name ever resolves
//!   through it;
//! * a recording `FeatureWorld + PlacementContext` world
//!   that answers Horizon's reads from the caller's
//!   existing-block lookup, captures its `set_block`
//!   writes (flags 2, as vendored), and records its
//!   `set_block_entity_loot_table` call, handing all of it
//!   back as Bedrock cells + loot assignment.
//!
//! What Horizon itself does (vendored `place`, not
//! re-derived): shuffle the 16 x-coordinates and the 16
//! z-coordinates of the origin's chunk independently
//! (Fisher-Yates, `next_int_bound(end)` for end = 16..=2,
//! x pass first), then scan columns x-major; per column
//! take `height(MotionBlockingNoLeaves)`, accept the cell
//! when it is one of the three airs or its collision shape
//! is empty, stamp the default chest state there, assign
//! loot table `minecraft:chests/spawn_bonus_chest` with a
//! seed drawn from the same stream, then stamp a default
//! torch on each of the four horizontal neighbours
//! (north, east, south, west, in that order) where the
//! torch survives, and return true. No acceptable column
//! in the chunk returns false (the two shuffles are still
//! consumed). Origin y is unused by the vendored code;
//! only the origin's chunk matters.
//!
//! Why not the existing `features::horizon_configured_
//! feature_cells("{\"type\":\"minecraft:bonus_chest\"}")`
//! route -- it is blocked twice, grep-proven 2026-12-16:
//! (1) the features vegetation palette has a `chest` row
//! (features.rs:3495) but no `torch` row (no
//! `("torch", ...)` palette entry; only `torchflower`
//! and name-class lists), so
//! `BonusChestFeature::new` fails decode with "unknown
//! bonus chest block minecraft:torch"; (2) `HorizonVegWorld`
//! does not override `set_block_entity_loot_table`
//! (the only mention is a header note,
//! features.rs:672; recording lives in
//! `live48::cave::CaveSideEffectWorld`, not on
//! `HorizonVegWorld`), so the trait default returns
//! `PlacementQueryError::Unavailable` and `place` errors
//! after the chest write, discarding the outcome. Hence
//! the direct constructor + adapter here; do not "fix"
//! this by forking the search into features.rs.
//!
//! Bedrock adaptation is exactly the boundary and nothing
//! else: Java default `minecraft:chest` / `minecraft:torch`
//! become the Bedrock blocks of the same id (both exist in
//! Bedrock 1.21.50; the standing torch is plain
//! `minecraft:torch`, registry.rs maps Java `wall_torch`
//! onto it and the default state is the floor torch).
//! Existing-block answers are name-class approximations,
//! the same honesty level as features.rs' adapter
//! (unknown name = solid obstacle, never air):
//! * collision-empty (candidate cell accepted): the air
//!   trio, water/lava, and the known empty-shape plants /
//!   decor listed in `class_of` (short/tall grass, fern,
//!   flowers, saplings, fire, cobweb, torch, ...);
//! * motion-blocking-no-leaves height: scan the caller's
//!   column for the topmost solid-or-fluid cell that is
//!   not leaves, +1 (a caller height closure overrides
//!   the scan; its contract is that same first-air y --
//!   note `World::surface_height` in server.rs returns
//!   the top solid y itself, so the server wiring passes
//!   `surface_height + 1`, whose chunk heights count
//!   leaves/plants the vanilla heightmap would not --
//!   a caller height topped by leaves / collision-empty
//!   decor / a torch is therefore corrected by falling
//!   back to the column scan for that column, so the
//!   chest never stamps on a tree canopy);
//! * torch survival: sturdy block below (solid or leaves,
//!   mirroring features.rs `is_sturdy`, where leaves are
//!   sturdy and plants/fluids/air are not).
//! Existing-block properties are not read (a waterlogged
//! chest reads as chest, snow layers by name only), as in
//! features.rs.
//!
//! Loot delegation (structures.rs is the single owner):
//! this module never rolls loot and defines no table. It
//! returns the assignment Horizon made -- table id +
//! seed -- for the caller to store on the chest block
//! entity (`containers::BlockEntity::loot_table` /
//! `loot_seed`), after which the live roll path is the
//! existing delegation `fill_loot -> roll_loot_table ->
//! structures::roll_real_loot_table`. DONE (pass3 re-grep
//! 2026-12-16): `minecraft:chests/spawn_bonus_chest` is
//! in `structures::ALL_EMITTED_LOOT_IDS`
//! (structures.rs:4153), `loot_definition_key` maps it
//! to `"spawn_bonus_chest"` (structures.rs:4221), and
//! `REAL_LOOT_TABLES` carries the 14-pool Bedrock table
//! (structures.rs:4747, bonus pools at 4916), covered by
//! `spawn_bonus_chest_loot_and_caller_gates`
//! (structures.rs:18557). So `loot_record()` no longer
//! debug-asserts and a stored assignment rolls real
//! loot. Do not fork a bonus-chest table into this
//! file, containers.rs or server.rs; the structures
//! header's delegation contract forbids the duplicate.
//!
//! CALLER STATUS (re-grep 2026-12-16; grep only, no
//! cargo, no phone test): default-off and wired.
//! * Mounted (`src/lib.rs:227 pub mod live48;`,
//!   `src/live48/mod.rs:55 pub mod bonus_chest;`);
//!   config key `bonus-chest`, default false
//!   (`BONUS_CHEST_DEFAULT`, config.rs:388;
//!   `Config::bonus_chest_enabled`, config.rs:1491).
//! * Production caller: `structures::
//!   place_bonus_chest_if_enabled` (structures.rs:5104,
//!   gate enabled+fresh, else `Ok(None)` drawing no
//!   RNG) -> [`place_bonus_chest_with`]
//!   (structures.rs:5118), pairing the outcome with
//!   `loot_record()`; a placed chest without the loot
//!   assignment is an error there, never empty.
//! * Server: stamp block gated on
//!   `cfg.bonus_chest_enabled()` (server.rs:4467),
//!   fresh = fresh state + no block edits + none of
//!   10 save artifacts (server.rs:4479-4497), calls the
//!   structures caller (server.rs:4550), stamps cells
//!   through `world.set_block` (server.rs:4560), stores
//!   loot exactly once on the chest block entity
//!   (server.rs:4905-4923, guarded
//!   `loot_table.is_none() && !loot_filled`).
//! * Creation fact: server writes it via
//!   [`bonus_chest_creation_fact`] plus torches/seed
//!   extra lines the parser ignores (server.rs:4587),
//!   makes it total write-if-absent for disabled /
//!   failed / non-fresh creations (server.rs:4634),
//!   reads it back through
//!   [`bonus_chest_level_settings_bool`] fed into
//!   `Config::level_settings_bonus_chest_bool`
//!   (server.rs:4653), and `send_pre_spawn` overrides
//!   `start_cfg.bonus_chest` with that fact-derived
//!   bool (server.rs:9709) -- not the live key
//!   `StartGameConfig::from_config` seeds
//!   (packets.rs:1479, written packets.rs:1546).
//!
//! Write-ahead + recovery gate: WIRED in server.rs
//! (G2 2026-12-16). Fresh creation persists
//! `outcome.creation_fact(true)` via
//! persistence::atomic_write_str (tmp+fsync+rename+
//! dir fsync) BEFORE any set_block/loot assignment;
//! persist failure or an inconsistent outcome stamps
//! nothing and assigns no loot. Recovery reads the
//! fact once, gates on
//! [`bonus_chest_recovery_stamp_allowed`], and after
//! deterministic re-placement requires
//! [`bonus_chest_recovery_outcome_allowed`] before
//! stamping; mismatch stamps nothing, assigns no
//! loot, and does not rewrite the recorded fact.
//! DELETE local: nothing. No local search/stamp/
//! table exists to remove; do not delete the
//! features.rs palette/adapter -- other features
//! use it; this module bypasses it for the two
//! blocked reasons above, it does not replace it.
//!
//! Tests below pin the adapter contract (flat floor
//! with exact chest/torch cell output in Horizon
//! order, replaceable candidate, water surface with
//! no torch support, all-solid / ceiling-column /
//! out-of-world caller-height rejection placing
//! nothing, same-seed determinism, caller-height
//! override, negative-chunk origin, loot assignment
//! + record + rolled loot output against the real
//! structures definition, creation-fact
//! format/parse round-trip over all
//! enabled/placed/chest combinations incl. the
//! server's torches/seed lines, writer
//! normalisation, mangled/truncated/conflicting-
//! duplicate/out-of-world facts advertising false,
//! inconsistent hand-built outcomes (missing/misordered
//! cells, duplicate or non-neighbour torches) recording
//! no loot and no creation fact, and the recovery gate
//! incl. recorded-chest mismatch). They are not a
//! substitute for the integrator's cargo run or
//! EXBY's phone test: join a fresh bonus-chest
//! world, see chest + torches at spawn, open it
//! (loot rolls once, then empty on reopen), restart
//! with the key flipped both ways, confirm no
//! re-stamp/refill and the LevelSettings bool
//! follows the fact, not the key.

use std::collections::HashMap;
use horizon_core::random::RandomSource as _;

use crate::features::{HorizonPlacedCell, LegacyRandom};
use crate::worldgen::{MAX_Y, MIN_Y};

/// Loot table Horizon assigns the bonus chest
/// (vendored bonus_chest.rs:84). Stored verbatim; roll-
/// time aliasing is structures.rs' alone.
pub const BONUS_CHEST_LOOT_TABLE: &str =
    "minecraft:chests/spawn_bonus_chest";
/// Bedrock block stamped for the chest cell.
pub const BONUS_CHEST_BLOCK: &str = "minecraft:chest";
/// Bedrock block stamped for each surviving torch cell.
pub const BONUS_CHEST_TORCH_BLOCK: &str = "minecraft:torch";

/// Result of one Horizon bonus-chest placement: Horizon's
/// own success flag, every write it made in order (chest
/// first, then torches north/east/south/west), and the
/// loot assignment it made. `placed == false` means no
/// column in the origin chunk was acceptable; `cells`
/// is then empty and no loot was assigned, but the two
/// coordinate shuffles were still drawn from `rng`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BonusChestOutcome {
    pub placed: bool,
    pub cells: Vec<HorizonPlacedCell>,
    /// Chest position, when placed.
    pub chest: Option<(i32, i32, i32)>,
    /// Torch positions, in Horizon's stamp order.
    pub torches: Vec<(i32, i32, i32)>,
    /// Table Horizon assigned (always
    /// [`BONUS_CHEST_LOOT_TABLE`] when placed).
    pub loot_table: Option<String>,
    /// Seed Horizon drew for the assignment
    /// (`random.next_long()`, vendored semantics: drawn
    /// only because a chest block entity is there).
    pub loot_seed: Option<i64>,
}

impl BonusChestOutcome {
    /// The vendored outcome shape, checked whole:
    /// unplaced writes/assigns nothing; placed is
    /// exactly one in-world chest as the first cell,
    /// then at most four unique torch cells (in
    /// `torches` order) on its horizontal neighbours,
    /// all with default (empty) properties, plus the
    /// bonus loot assignment and its seed. Public
    /// fields mean a hand-built outcome can break any
    /// of this; every consumer below (`loot_record`,
    /// `creation_fact`, recovery) gates on it instead
    /// of trusting `placed` / `chest` alone.
    fn is_consistent(&self) -> bool {
        if !self.placed {
            return self.cells.is_empty()
                && self.chest.is_none()
                && self.torches.is_empty()
                && self.loot_table.is_none()
                && self.loot_seed.is_none();
        }
        let Some(chest) = self.chest else {
            return false;
        };
        chest_in_world(chest)
            && self.torches.len() <= 4
            && self.cells.len() == self.torches.len() + 1
            && self.cells.first().is_some_and(|c| {
                c.name == "chest"
                    && c.pos == chest
                    && c.properties.is_empty()
            })
            && self.cells[1..]
                .iter()
                .zip(&self.torches)
                .all(|(c, t)| {
                    c.name == "torch"
                        && c.pos == *t
                        && c.properties.is_empty()
                })
            && self.torches.iter().enumerate().all(
                |(i, t)| {
                    !self.torches[..i].contains(t)
                        && t.1 == chest.1
                        && (i64::from(t.0) - i64::from(chest.0))
                            .abs()
                            + (i64::from(t.2)
                                - i64::from(chest.2))
                                .abs()
                            == 1
                },
            )
            && self.loot_table.as_deref()
                == Some(BONUS_CHEST_LOOT_TABLE)
            && self.loot_seed.is_some()
    }

    /// Creation-fact text for this outcome, for the
    /// server's write-ahead persist (module header
    /// write-ahead): `None` for an inconsistent
    /// outcome, and for a placed outcome under a
    /// disabled creation decision -- either stamps
    /// nothing. A consistent unplaced outcome records
    /// `placed=false` with no chest, exactly as
    /// [`bonus_chest_creation_fact`] writes it.
    pub fn creation_fact(
        &self,
        enabled: bool,
    ) -> Option<String> {
        if !self.is_consistent()
            || (!enabled && self.placed)
        {
            return None;
        }
        Some(bonus_chest_creation_fact(
            enabled, self.placed, self.chest,
        ))
    }

    /// The assignment as a structures loot record, for
    /// integrators materialising loot through the
    /// structure-records path instead of writing the
    /// chest block entity directly (pick one owner).
    /// Safe since structures added `spawn_bonus_chest`
    /// to `ALL_EMITTED_LOOT_IDS` / `loot_definition_key`
    /// / `REAL_LOOT_TABLES` (module header), so
    /// `LootRecord::new`'s membership debug-assert holds
    /// and the record rolls the real 14-pool table.
    pub fn loot_record(
        &self,
    ) -> Option<crate::structures::LootRecord> {
        let pos = self.chest?;
        // Never substitute the bonus table/seed 0 for
        // a missing or foreign assignment, and never
        // record loot for cells that are not the
        // vendored chest+torches stamp: a hand-built
        // or vendored-changed outcome records nothing
        // rather than silently rolling bonus loot.
        if !self.placed || !self.is_consistent() {
            return None;
        }
        let seed = self.loot_seed?;
        let mut record = crate::structures::LootRecord::new(
            pos,
            BONUS_CHEST_BLOCK,
            BONUS_CHEST_LOOT_TABLE,
            "bonus_chest",
        );
        record.loot_seed = seed;
        Some(record)
    }
}

/// Parsed `bonus-chest.txt` creation fact (single
/// owner of the format; see
/// [`bonus_chest_creation_fact`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BonusChestCreationFact {
    pub enabled: bool,
    pub placed: bool,
    pub chest: Option<(i32, i32, i32)>,
}

impl BonusChestCreationFact {
    /// LevelSettings BonusChest bool this fact
    /// advertises: `true` only for the one consistent
    /// created-with-chest state -- enabled at creation
    /// AND Horizon placed AND the chest position is
    /// recorded inside the world height range. Every
    /// other combination (disabled, unplaced,
    /// `placed=true` with a missing / unparseable
    /// `chest=` line, e.g. a truncated or hand-mangled
    /// file, or a chest y no block can occupy)
    /// advertises `false`, so the bool can never claim
    /// a chest the world never verifiably got. Checked
    /// here as well as in the parser/writer because
    /// the fields are public: a hand-built fact gets
    /// the same gate as a parsed one.
    pub fn level_settings_bool(&self) -> bool {
        self.enabled
            && self.placed
            && self.chest.is_some_and(chest_in_world)
    }
}

/// The `bonus-chest.txt` creation-fact text server.rs
/// persists in the world dir (single owner of the
/// format; server.rs persists
/// `BonusChestOutcome::creation_fact` write-ahead
/// before stamping (module header) and calls this
/// for the total-fact block.
/// The writer normalises inconsistent inputs instead of
/// persisting them: `placed` without `enabled`, or
/// without an in-world chest position, is written
/// `placed=false`, and a chest position that does not
/// survive that gate is dropped (`chest=None`), so a
/// fact this writer emitted always round-trips
/// through [`parse_bonus_chest_creation_fact`] to a
/// consistent state. `enabled` is written verbatim.
pub fn bonus_chest_creation_fact(
    enabled: bool,
    placed: bool,
    chest: Option<(i32, i32, i32)>,
) -> String {
    let placed = enabled
        && placed
        && chest.is_some_and(chest_in_world);
    let chest = if placed { chest } else { None };
    format!(
        "# velors bonus chest creation fact\n\
         enabled={enabled}\nplaced={placed}\n\
         chest={chest:?}\n"
    )
}

/// A chest position a block can actually occupy:
/// y inside the world height range. x/z are not
/// range-checked (any i32 column is representable;
/// only the height range is a hard world bound).
fn chest_in_world(pos: (i32, i32, i32)) -> bool {
    (MIN_Y..=MAX_Y).contains(&pos.1)
}

/// Parse a persisted creation fact. `None` in (no
/// file: pre-feature world) is `None` out; any text,
/// however mangled, parses to a fact whose missing /
/// unparseable fields default to `false` / `None`
/// (advertising `false`, see
/// [`BonusChestCreationFact::level_settings_bool`]).
/// Only the exact lowercase `true` counts as true,
/// and only the exact lowercase keys count (a
/// `Enabled=` typo reads as missing, hence false).
/// Unknown lines and `#` comments are ignored, so a
/// future writer's extra key stays readable here.
/// Duplicate known keys must agree: a conflicting
/// duplicate (the shape of a second fact appended
/// to the first, or a hand "correction" appended
/// instead of edited in place) poisons the whole
/// fact back to the default, so appended lines can
/// never flip a recorded creation decision either
/// way; identical duplicates (a fact rewritten
/// without truncation) still parse. A leading UTF-8
/// BOM (Windows editor) is stripped. `chest=`
/// accepts the writer's `Some((x, y, z))` / `None`
/// and a hand-written plain `(x, y, z)`; anything
/// else (garbage, wrong arity, i32 overflow, y
/// outside the world height range) reads as no
/// chest.
pub fn parse_bonus_chest_creation_fact(
    fact: Option<&str>,
) -> Option<BonusChestCreationFact> {
    let fact = fact?;
    let fact = fact.strip_prefix('\u{feff}').unwrap_or(fact);
    let mut parsed = BonusChestCreationFact::default();
    // First value seen per known key; a later value
    // that disagrees is a conflict (see above).
    let mut seen_enabled: Option<bool> = None;
    let mut seen_placed: Option<bool> = None;
    let mut seen_chest: Option<Option<(i32, i32, i32)>> =
        None;
    let mut conflict = false;
    for line in fact.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=')
        else {
            continue;
        };
        match (key.trim(), value.trim()) {
            ("enabled", value) => {
                let value = value == "true";
                conflict |=
                    seen_enabled.is_some_and(|v| v != value);
                seen_enabled = Some(value);
                parsed.enabled = value;
            }
            ("placed", value) => {
                let value = value == "true";
                conflict |=
                    seen_placed.is_some_and(|v| v != value);
                seen_placed = Some(value);
                parsed.placed = value;
            }
            ("chest", value) => {
                let value = parse_fact_chest(value);
                conflict |=
                    seen_chest.is_some_and(|v| v != value);
                seen_chest = Some(value);
                parsed.chest = value;
            }
            _ => {}
        }
    }
    if conflict {
        return Some(BonusChestCreationFact::default());
    }
    Some(parsed)
}

fn parse_fact_chest(
    value: &str,
) -> Option<(i32, i32, i32)> {
    let inner = value
        .strip_prefix("Some(")
        .and_then(|v| v.strip_suffix(')'))
        .unwrap_or(value)
        .trim()
        .strip_prefix('(')?
        .strip_suffix(')')?;
    let mut coords = inner.split(',');
    let mut next = || {
        coords.next()?.trim().parse::<i32>().ok()
    };
    let pos = (next()?, next()?, next()?);
    (coords.next().is_none() && chest_in_world(pos))
        .then_some(pos)
}

/// LevelSettings BonusChest bool from the persisted
/// creation fact -- the owed packets/server source
/// (module header), deliberately NOT the live
/// `bonus-chest` key and NOT config.rs'
/// `level_settings_bonus_chest_bool(Option<bool>)`,
/// which trusts a caller-supplied bool: feed that
/// helper `Some(this)` if it must stay, never a raw
/// `placed` / live-key value. `true` only when the
/// fact is the consistent enabled+placed+chest state
/// ([`BonusChestCreationFact::level_settings_bool`]);
/// a missing fact, `placed=false`, `enabled=false`,
/// a missing/garbled/out-of-world `chest=` line,
/// conflicting duplicate keys, or unparseable text
/// all advertise `false`.
pub fn bonus_chest_level_settings_bool(
    fact: Option<&str>,
) -> bool {
    parse_bonus_chest_creation_fact(fact)
        .is_some_and(|f| f.level_settings_bool())
}

/// The chest a persisted fact recorded, when the
/// fact is the one consistent created-with-chest
/// state (enabled + placed + in-world chest);
/// `None` for a disabled-creation, placed=false,
/// missing, garbled, out-of-world, or
/// conflicting-duplicate fact. This is the position
/// a recovery re-placement must reproduce exactly.
pub fn bonus_chest_recovery_chest(
    fact: Option<&str>,
) -> Option<(i32, i32, i32)> {
    parse_bonus_chest_creation_fact(fact)
        .filter(|f| f.level_settings_bool())
        .and_then(|f| f.chest)
}

/// Whether a persisted fact permits the server's
/// crash-recovery re-stamp (fact present, no save
/// artifacts yet, module header recovery gate): only
/// the one consistent created-with-chest fact does,
/// so flipping `bonus-chest` on before the first
/// snapshot cannot retro-fit a chest the creation
/// decision refused. Necessary, not sufficient: the
/// caller must still pass the re-placement through
/// [`bonus_chest_recovery_outcome_allowed`] before
/// stamping. Wired in server.rs Game::new (G2
/// 2026-12-16): recovery requires this gate on the
/// fact text read once, plus the outcome gate.
pub fn bonus_chest_recovery_stamp_allowed(
    fact: Option<&str>,
) -> bool {
    bonus_chest_recovery_chest(fact).is_some()
}

/// Whether a deterministic recovery re-placement may
/// stamp: the fact must permit recovery
/// ([`bonus_chest_recovery_chest`]) AND `outcome`
/// must be a fully consistent placed stamp whose
/// chest is exactly the recorded one. A mismatch
/// (seed / spawn / terrain drift since creation), an
/// unplaced re-placement, or a hand-built outcome
/// with missing/misordered cells stamps nothing and
/// assigns no loot; the recorded fact is left as is.
pub fn bonus_chest_recovery_outcome_allowed(
    fact: Option<&str>,
    outcome: &BonusChestOutcome,
) -> bool {
    outcome.placed
        && outcome.is_consistent()
        && outcome.chest.is_some()
        && outcome.chest == bonus_chest_recovery_chest(fact)
}

// Synthetic registry state ids, in registry order below.
const ID_AIR: u32 = 0;
const ID_CAVE_AIR: u32 = 1;
const ID_VOID_AIR: u32 = 2;
const ID_CHEST: u32 = 3;
const ID_TORCH: u32 = 4;
const ID_SOLID: u32 = 5; // minecraft:stone
const ID_FLUID: u32 = 6; // minecraft:water
const ID_LEAVES: u32 = 7; // minecraft:oak_leaves
const ID_EMPTY: u32 = 8; // minecraft:short_grass

/// Short block name: strip namespace and `[properties]`.
fn short(name: &str) -> &str {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    name.split('[').next().unwrap_or(name)
}

/// Adapter class of an existing Bedrock block name, as a
/// synthetic state id. Unknown names are solid obstacles
/// (features.rs' conservative rule), never air.
fn class_of(name: &str) -> u32 {
    let s = short(name);
    match s {
        "air" | "" => ID_AIR,
        "cave_air" => ID_CAVE_AIR,
        "void_air" => ID_VOID_AIR,
        "chest" | "trapped_chest" => ID_CHEST,
        "torch" | "soul_torch" | "redstone_torch"
        | "unlit_redstone_torch" | "wall_torch" => ID_TORCH,
        "water" | "flowing_water" | "lava"
        | "flowing_lava" | "bubble_column" => ID_FLUID,
        "leaves" | "leaves2" => ID_LEAVES,
        _ if s.ends_with("_leaves")
            || s == "azalea_leaves_flowered" =>
        {
            ID_LEAVES
        }
        // Empty collision shape in vanilla: candidate
        // cells holding these are replaced by the chest.
        "short_grass" | "tall_grass" | "fern"
        | "large_fern" | "deadbush" | "dead_bush" | "bush"
        | "short_dry_grass" | "tall_dry_grass" | "seagrass"
        | "tall_seagrass" | "kelp" | "kelp_plant" | "vine"
        | "cave_vines" | "weeping_vines" | "twisting_vines"
        | "hanging_roots" | "pale_hanging_moss" | "fire"
        | "soul_fire" | "cobweb" | "tripwire"
        | "structure_void" | "light_block" | "dandelion"
        | "poppy" | "blue_orchid" | "allium"
        | "azure_bluet" | "red_tulip" | "orange_tulip"
        | "white_tulip" | "pink_tulip" | "oxeye_daisy"
        | "cornflower" | "lily_of_the_valley"
        | "wither_rose" | "torchflower" | "eyeblossom"
        | "closed_eyeblossom" | "open_eyeblossom"
        | "wildflowers" | "cactus_flower" | "firefly_bush"
        | "brown_mushroom" | "red_mushroom"
        | "crimson_fungus" | "warped_fungus" | "azalea"
        | "flowering_azalea" | "mangrove_propagule"
        | "spore_blossom" | "frogspawn" | "glow_lichen"
        | "sculk_vein" | "resin_clump" | "lever"
        | "tripwire_hook" | "rail" | "golden_rail"
        | "detector_rail" | "activator_rail"
        | "sunflower" | "lilac" | "rose_bush" | "peony"
        | "pitcher_plant" | "pink_petals" | "leaf_litter"
        | "snow" | "ladder" | "redstone_wire"
        | "sugar_cane" | "sweet_berry_bush" | "wheat"
        | "carrots" | "potatoes" | "beetroots"
        | "nether_wart" | "moss_carpet"
        | "pale_moss_carpet" | "sea_pickle" => ID_EMPTY,
        _ if s.ends_with("_sapling")
            || s.ends_with("_button")
            || s.ends_with("_coral")
            || s.ends_with("_coral_fan")
            || s.ends_with("_coral_wall_fan")
            || s.ends_with("_carpet")
            || s.ends_with("_pressure_plate")
            || s.ends_with("_sign")
            || s.ends_with("_banner") =>
        {
            ID_EMPTY
        }
        _ => ID_SOLID,
    }
}

/// The nine-state Java registry `BonusChestFeature::new`
/// binds against. Not a block table: no Bedrock name
/// resolves through it.
fn bonus_chest_registry(
) -> horizon_world::registry::BlockRegistry {
    use horizon_core::nbt::Tag;
    let state = |id: &str| {
        // `FeatureBlockBindings::new` builds Horizon's
        // `FluidStateTable` over every registry state, and
        // `FluidState::from_block` rejects a liquid block
        // with no parseable `level` property ("invalid
        // liquid block level"). Vanilla's default water
        // state is the source, `level=0`, which is also
        // this adapter's fluid class; the other eight
        // states carry no property the bindings validate.
        if id == "minecraft:water" {
            Tag::compound([
                ("id", Tag::String(id.into())),
                (
                    "properties",
                    Tag::compound([(
                        "level",
                        Tag::String("0".into()),
                    )]),
                ),
            ])
        } else {
            Tag::compound([("id", Tag::String(id.into()))])
        }
    };
    let names = [
        "minecraft:air",
        "minecraft:cave_air",
        "minecraft:void_air",
        "minecraft:chest",
        "minecraft:torch",
        "minecraft:stone",
        "minecraft:water",
        "minecraft:oak_leaves",
        "minecraft:short_grass",
    ];
    horizon_world::registry::BlockRegistry::from_nbt(
        &Tag::compound([
            (
                "DataVersion",
                Tag::Int(horizon_world::DATA_VERSION),
            ),
            (
                "states",
                Tag::List(names.iter().map(|n| state(n)).collect()),
            ),
            (
                "defaults",
                Tag::compound(
                    names.iter().enumerate().map(|(i, n)| {
                        (*n, Tag::Int(i as i32))
                    }),
                ),
            ),
        ]),
    )
    .expect("synthetic bonus chest registry is valid")
}

/// Caller world adapter: reads block names, records
/// Horizon writes over an overlay (so the loot-table
/// hook sees the chest Horizon just stamped, as in the
/// vendored worlds).
struct BonusChestWorld<'a> {
    block: &'a dyn Fn(i32, i32, i32) -> Option<&'static str>,
    height: Option<&'a dyn Fn(i32, i32) -> i32>,
    overlay: HashMap<(i32, i32, i32), u32>,
    writes: Vec<((i32, i32, i32), u32)>,
    loot: Option<(String, i64)>,
}

impl BonusChestWorld<'_> {
    fn read_id(&self, x: i32, y: i32, z: i32) -> u32 {
        // Out-of-world reads as solid obstacle: a
        // column solid to MAX_Y scans to height
        // MAX_Y+1 and must be skipped, not stamped
        // above the world, and an extreme caller
        // height (i32::MIN/MAX) rejects every column
        // instead of overflowing `y - 1` in torch
        // survival or stamping outside the height
        // range.
        if !(MIN_Y..=MAX_Y).contains(&y) {
            return ID_SOLID;
        }
        if let Some(id) = self.overlay.get(&(x, y, z)) {
            return *id;
        }
        match (self.block)(x, y, z) {
            None => ID_AIR,
            Some(name) => class_of(name),
        }
    }
}

impl horizon_world::worldgen::feature::FeatureWorld
    for BonusChestWorld<'_>
{
    type Error = std::convert::Infallible;
    fn block(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        horizon_world::registry::BlockStateId,
        Self::Error,
    > {
        Ok(horizon_world::registry::BlockStateId(
            self.read_id(position[0], position[1], position[2]),
        ))
    }
    fn set_block(
        &mut self,
        position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        let key = (position[0], position[1], position[2]);
        self.overlay.insert(key, state.0);
        self.writes.push((key, state.0));
        Ok(true)
    }
}

impl horizon_world::worldgen::placement::PlacementContext
    for BonusChestWorld<'_>
{
    fn generation(
        &self,
    ) -> horizon_world::worldgen::anchor::WorldGenerationContext
    {
        crate::features::bedrock_carver_context()
    }
    fn min_y(
        &mut self,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        Ok(MIN_Y)
    }
    fn max_y(
        &mut self,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        Ok(MAX_Y)
    }
    /// MotionBlockingNoLeaves only (the one kind the
    /// vendored feature queries; other kinds answer the
    /// same scan rather than erroring, so a future
    /// vendored change degrades to this approximation
    /// instead of failing placement).
    fn height(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        x: i32,
        z: i32,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        if let Some(height) = self.height {
            let height = height(x, z);
            // A caller height whose top cell is leaves,
            // a collision-empty plant/decor, or a torch
            // counted a block MotionBlockingNoLeaves
            // excludes (server.rs passes
            // `surface_height + 1`, whose chunk heights
            // count tree canopies): trusting it would
            // stamp the chest on the canopy / floating
            // over the plant. That one provably-wrong
            // shape falls back to the column scan below;
            // every other caller height is trusted as
            // documented, including air-topped ones.
            let counted_excluded = height > MIN_Y
                && height <= MAX_Y + 1
                && matches!(
                    self.read_id(x, height - 1, z),
                    ID_LEAVES | ID_EMPTY | ID_TORCH
                );
            if !counted_excluded {
                return Ok(height);
            }
        }
        let mut y = MAX_Y;
        while y >= MIN_Y {
            match self.read_id(x, y, z) {
                ID_SOLID | ID_FLUID | ID_CHEST => {
                    return Ok(y + 1);
                }
                _ => y -= 1,
            }
        }
        Ok(MIN_Y)
    }
    fn state_collision_empty(
        &mut self,
        state: horizon_world::registry::BlockStateId,
        _position: [i32; 3],
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        Ok(matches!(
            state.0,
            ID_AIR | ID_CAVE_AIR | ID_VOID_AIR | ID_TORCH
                | ID_FLUID | ID_EMPTY
        ))
    }
    /// Floor-torch survival: sturdy block below (solid or
    /// leaves). Horizon only ever asks this for its torch
    /// state; other states answer the same rule. A torch
    /// at `MIN_Y` has no block below it in the world, and
    /// one above `MAX_Y` is outside the world entirely:
    /// neither survives. (`read_id` answers out-of-world
    /// reads as solid so candidate columns there are
    /// rejected; that answer must not leak in here as
    /// torch support, or a chest stamped at the world
    /// floor over a void column gets four floating
    /// torches.)
    fn block_survives(
        &mut self,
        _state: horizon_world::registry::BlockStateId,
        position: [i32; 3],
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        Ok(position[1] > MIN_Y
            && position[1] <= MAX_Y
            && matches!(
                self.read_id(
                    position[0],
                    position[1] - 1,
                    position[2]
                ),
                ID_SOLID | ID_LEAVES | ID_CHEST
            ))
    }
    /// Vendored semantics (`RandomizableContainer.
    /// setBlockEntityLootTable`): only a chest actually
    /// at `position` takes the table, and only then is
    /// the seed drawn from `random`; anything else is a
    /// successful no-op drawing nothing.
    fn set_block_entity_loot_table(
        &mut self,
        position: [i32; 3],
        table: &str,
        random: &mut impl horizon_core::random::RandomSource,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        if self.read_id(position[0], position[1], position[2])
            == ID_CHEST
        {
            let seed =
                horizon_core::random::RandomSource::next_long(
                    random,
                );
            self.loot = Some((table.to_string(), seed));
        }
        Ok(())
    }
}

/// Run Horizon's bonus-chest feature at `origin` (only
/// its chunk matters), reading existing blocks from
/// `block` (short or `minecraft:`-prefixed name, `None`
/// = air; the closure must answer real terrain for the
/// whole origin chunk plus the one-cell torch ring, not
/// just an overlay) and scanning `block` for column
/// heights. Errors are Horizon's decode/execution errors
/// as text; on execution error no cells are returned.
pub fn place_bonus_chest(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<BonusChestOutcome, String> {
    place_bonus_chest_with(origin, rng, &block, None)
}

/// [`place_bonus_chest`] with a caller height function
/// (first air y above the motion-blocking-no-leaves top
/// per column -- see the module header for the
/// `surface_height + 1` server mapping), instead of
/// scanning `block` column by column.
pub fn place_bonus_chest_with(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    height: Option<&dyn Fn(i32, i32) -> i32>,
) -> Result<BonusChestOutcome, String> {
    let registry = bonus_chest_registry();
    let bindings = horizon_world::worldgen::block_feature::
        FeatureBlockBindings::new(
            &registry,
            std::collections::BTreeSet::new(),
        )
        .map_err(|e| e.to_string())?;
    let feature = horizon_world::worldgen::bonus_chest::
        BonusChestFeature::new(&bindings)
            .map_err(|e| e.to_string())?;
    let mut world = BonusChestWorld {
        block,
        height,
        overlay: HashMap::new(),
        writes: Vec::new(),
        loot: None,
    };
    let placed = feature
        .place(&mut world, rng, [origin.0, origin.1, origin.2])
        .map_err(|e| e.to_string())?;
    // Horizon writes only chest/torch here; anything
    // else is a vendored change the caller must see as
    // an error, never a silent rename to some block.
    let mut cells: Vec<HorizonPlacedCell> =
        Vec::with_capacity(world.writes.len());
    for (pos, id) in &world.writes {
        let name = match *id {
            ID_CHEST => "chest",
            ID_TORCH => "torch",
            other => {
                return Err(format!(
                    "bonus chest: unexpected Horizon \
                     write state {other} at {pos:?}"
                ));
            }
        };
        cells.push(HorizonPlacedCell {
            pos: *pos,
            name,
            properties: Vec::new(),
        });
    }
    let chest = cells
        .iter()
        .find(|c| c.name == "chest")
        .map(|c| c.pos);
    let torches: Vec<(i32, i32, i32)> = cells
        .iter()
        .filter(|c| c.name == "torch")
        .map(|c| c.pos)
        .collect();
    let (loot_table, loot_seed) = match world.loot {
        Some((table, seed)) => (Some(table), Some(seed)),
        None => (None, None),
    };
    // Outcome invariants (vendored shape, checked
    // whole by `is_consistent`): placed iff exactly
    // one in-world chest as first write, unique torch
    // neighbours matching `torches`, and the bonus
    // loot assignment; unplaced writes and assigns
    // nothing. A vendored change breaking these is an
    // error here, never cells the caller stamps or a
    // chest without loot.
    let outcome = BonusChestOutcome {
        placed,
        cells,
        chest,
        torches,
        loot_table,
        loot_seed,
    };
    if !outcome.is_consistent() {
        return Err(format!(
            "bonus chest: inconsistent Horizon outcome \
             {outcome:?}"
        ));
    }
    Ok(outcome)
}

#[cfg(all(test, feature = "g2-tests"))]
mod tests {
    use super::*;

    fn flat(
        seed: i64,
    ) -> BonusChestOutcome {
        let mut rng = LegacyRandom::new(seed);
        place_bonus_chest((0, 64, 0), &mut rng, |_, y, _| {
            if y < 64 {
                Some("minecraft:grass_block")
            } else {
                None
            }
        })
        .expect("flat placement")
    }

    #[test]
    fn flat_floor_places_chest_torches_and_loot() {
        let out = flat(42);
        assert!(out.placed);
        let chest = out.chest.expect("chest placed");
        assert!((0..16).contains(&chest.0));
        assert_eq!(chest.1, 64);
        assert!((0..16).contains(&chest.2));
        // Chest is Horizon's first write; torches follow
        // on sturdy neighbours (grass below), 2..=4 of
        // them inside the chunk edge cases included --
        // the ring reads grass below everywhere here.
        assert_eq!(out.cells[0].name, "chest");
        assert_eq!(out.cells[0].pos, chest);
        assert_eq!(out.torches.len(), 4);
        // Exact Horizon stamp order: chest, then torches
        // north/east/south/west (vendored [[0,-1],[1,0],
        // [0,1],[-1,0]]), cell names in the same order.
        assert_eq!(
            out.torches,
            vec![
                (chest.0, 64, chest.2 - 1),
                (chest.0 + 1, 64, chest.2),
                (chest.0, 64, chest.2 + 1),
                (chest.0 - 1, 64, chest.2),
            ]
        );
        assert_eq!(
            out.cells.iter().map(|c| c.name).collect::<Vec<_>>(),
            vec!["chest", "torch", "torch", "torch", "torch"]
        );
        for torch in &out.torches {
            assert_eq!(torch.1, 64);
            assert_eq!(
                (torch.0 - chest.0).abs()
                    + (torch.2 - chest.2).abs(),
                1
            );
        }
        assert_eq!(
            out.loot_table.as_deref(),
            Some(BONUS_CHEST_LOOT_TABLE)
        );
        assert!(out.loot_seed.is_some());
    }

    #[test]
    fn same_seed_same_chest() {
        assert_eq!(flat(7).chest, flat(7).chest);
        assert_eq!(flat(7).loot_seed, flat(7).loot_seed);
    }

    #[test]
    fn replaceable_candidate_is_replaced() {
        // Short grass on the surface: height scan stops
        // at the grass block (y=63), candidate y=64 holds
        // short_grass, collision-empty, so Horizon stamps
        // the chest over it.
        let mut rng = LegacyRandom::new(1);
        let out = place_bonus_chest(
            (0, 64, 0),
            &mut rng,
            |_, y, _| match y {
                ..=62 => Some("minecraft:dirt"),
                63 => Some("minecraft:grass_block"),
                64 => Some("minecraft:short_grass"),
                _ => None,
            },
        )
        .expect("replaceable placement");
        assert!(out.placed);
        assert_eq!(out.chest.map(|c| c.1), Some(64));
    }

    #[test]
    fn water_surface_places_chest_without_torches() {
        // Motion-blocking height counts the water top;
        // the chest stamps on it, but no neighbour torch
        // survives over water.
        let mut rng = LegacyRandom::new(1);
        let out = place_bonus_chest(
            (0, 64, 0),
            &mut rng,
            |_, y, _| match y {
                ..=62 => Some("minecraft:sand"),
                63 => Some("minecraft:water"),
                _ => None,
            },
        )
        .expect("water placement");
        assert!(out.placed);
        assert_eq!(out.chest.map(|c| c.1), Some(64));
        assert!(out.torches.is_empty());
        assert!(out.loot_seed.is_some());
    }

    #[test]
    fn void_column_chest_at_world_floor_gets_no_torches() {
        // All-air chunk: the height scan answers MIN_Y and
        // Horizon stamps the chest at the world floor, but
        // there is no block below MIN_Y to support a torch.
        // Out-of-world reads answer solid (candidate
        // rejection); that must not count as torch support.
        let mut rng = LegacyRandom::new(1);
        let out = place_bonus_chest(
            (0, 64, 0),
            &mut rng,
            |_, _, _| None,
        )
        .expect("void placement");
        assert!(out.placed);
        assert_eq!(out.chest.map(|c| c.1), Some(MIN_Y));
        assert!(out.torches.is_empty(), "{:?}", out.torches);
        assert_eq!(out.cells.len(), 1);
        assert!(out.loot_seed.is_some());
    }

    #[test]
    fn all_solid_chunk_places_nothing() {
        let mut rng = LegacyRandom::new(1);
        let out = place_bonus_chest(
            (0, 64, 0),
            &mut rng,
            |_, _, _| Some("minecraft:stone"),
        )
        .expect("solid placement");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
        assert_eq!(out.chest, None);
        assert_eq!(out.loot_table, None);
        assert_eq!(out.loot_seed, None);
    }

    #[test]
    fn caller_height_overrides_scan() {
        // Block closure says air everywhere; the height
        // closure pins the surface at y=70, so the chest
        // lands there and torches get no support (air
        // below in the block closure).
        let mut rng = LegacyRandom::new(1);
        let out = place_bonus_chest_with(
            (0, 64, 0),
            &mut rng,
            &|_, _, _| None,
            Some(&|_, _| 70),
        )
        .expect("height placement");
        assert!(out.placed);
        assert_eq!(out.chest.map(|c| c.1), Some(70));
        assert!(out.torches.is_empty());
    }

    #[test]
    fn caller_height_counting_canopy_is_corrected() {
        // Server wiring passes surface_height + 1, whose
        // chunk heights count leaves: a canopy at
        // y=68..=70 over ground at y<64 reports height
        // 71. MotionBlockingNoLeaves excludes leaves, so
        // the chest must land on the ground (y=64), not
        // stamp on the canopy.
        let mut rng = LegacyRandom::new(1);
        let out = place_bonus_chest_with(
            (0, 64, 0),
            &mut rng,
            &|_, y, _| match y {
                ..=63 => Some("minecraft:grass_block"),
                68..=70 => Some("minecraft:oak_leaves"),
                _ => None,
            },
            Some(&|_, _| 71),
        )
        .expect("canopy placement");
        assert!(out.placed);
        assert_eq!(out.chest.map(|c| c.1), Some(64));
        assert_eq!(out.torches.len(), 4);
        // Same correction when the caller height counted
        // a collision-empty plant: chest replaces the
        // plant at y=64 instead of floating at y=65.
        let mut rng = LegacyRandom::new(1);
        let out = place_bonus_chest_with(
            (0, 64, 0),
            &mut rng,
            &|_, y, _| match y {
                ..=63 => Some("minecraft:grass_block"),
                64 => Some("minecraft:short_grass"),
                _ => None,
            },
            Some(&|_, _| 65),
        )
        .expect("plant placement");
        assert!(out.placed);
        assert_eq!(out.chest.map(|c| c.1), Some(64));
    }

    #[test]
    fn empty_shape_surface_blocks_are_replaced() {
        // Snow layer / ladder / carpet / sign / tall
        // flower on the surface: collision-empty, so the
        // height scan stops at the ground and Horizon
        // stamps the chest over them at y=64.
        for name in [
            "minecraft:snow",
            "minecraft:ladder",
            "minecraft:white_carpet",
            "minecraft:oak_sign",
            "minecraft:sunflower",
            "minecraft:stone_pressure_plate",
        ] {
            let mut rng = LegacyRandom::new(1);
            let out = place_bonus_chest(
                (0, 64, 0),
                &mut rng,
                |_, y, _| match y {
                    ..=63 => Some("minecraft:grass_block"),
                    64 => Some(name),
                    _ => None,
                },
            )
            .expect("empty-shape placement");
            assert!(out.placed, "{name}");
            assert_eq!(
                out.chest.map(|c| c.1),
                Some(64),
                "{name}"
            );
        }
    }

    #[test]
    fn loot_definition_and_record_are_real() {
        // Structures now owns a real spawn_bonus_chest
        // definition (module header); the assignment
        // this module returns must resolve and record.
        assert_eq!(
            crate::structures::loot_definition_key(
                BONUS_CHEST_LOOT_TABLE
            ),
            Some("spawn_bonus_chest")
        );
        assert!(crate::structures::ALL_EMITTED_LOOT_IDS
            .contains(&BONUS_CHEST_LOOT_TABLE));
        let out = flat(42);
        let record = out.loot_record().expect("loot record");
        assert_eq!(record.pos, out.chest.unwrap());
        assert_eq!(
            record.stored_table(),
            BONUS_CHEST_LOOT_TABLE
        );
        assert_eq!(record.loot_seed, out.loot_seed.unwrap());
    }

    #[test]
    fn negative_chunk_origin_places_in_that_chunk() {
        // Spawn can sit at negative coordinates; the
        // chest must land in the origin's chunk
        // (-16..0 here), not the mirrored positive one.
        let mut rng = LegacyRandom::new(42);
        let out = place_bonus_chest(
            (-1, 64, -1),
            &mut rng,
            |_, y, _| {
                if y < 64 {
                    Some("minecraft:grass_block")
                } else {
                    None
                }
            },
        )
        .expect("negative placement");
        assert!(out.placed);
        let chest = out.chest.expect("chest placed");
        assert!((-16..0).contains(&chest.0), "{chest:?}");
        assert_eq!(chest.1, 64);
        assert!((-16..0).contains(&chest.2), "{chest:?}");
        assert_eq!(out.torches.len(), 4);
    }

    #[test]
    fn creation_fact_round_trips_and_gates_bool() {
        // Exact bytes server.rs writes today for the
        // enabled+placed case (server.rs:3838-3842).
        let fact = bonus_chest_creation_fact(
            true,
            true,
            Some((3, 64, -5)),
        );
        assert_eq!(
            fact,
            "# velors bonus chest creation fact\n\
             enabled=true\nplaced=true\n\
             chest=Some((3, 64, -5))\n"
        );
        assert!(bonus_chest_level_settings_bool(
            Some(&fact)
        ));
        // Enabled but Horizon placed nothing: the bool
        // must not advertise a chest that never was.
        let unplaced =
            bonus_chest_creation_fact(true, false, None);
        assert!(!bonus_chest_level_settings_bool(
            Some(&unplaced)
        ));
        // Created disabled, missing fact, and garbage
        // all advertise false.
        let disabled =
            bonus_chest_creation_fact(false, false, None);
        assert!(!bonus_chest_level_settings_bool(
            Some(&disabled)
        ));
        assert!(!bonus_chest_level_settings_bool(None));
        assert!(!bonus_chest_level_settings_bool(
            Some("not a fact\nplaced=yes\n")
        ));
        // CRLF + stray whitespace from a hand edit.
        assert!(bonus_chest_level_settings_bool(Some(
            " enabled = true \r\nplaced=true\r\n\
             chest=Some((3, 64, -5))\r\n"
        )));
        // Pass6 contract: enabled+placed without a
        // recorded chest position (truncated write,
        // mangled file) must not advertise a chest.
        assert!(!bonus_chest_level_settings_bool(Some(
            "enabled=true\nplaced=true\n"
        )));
        assert!(!bonus_chest_level_settings_bool(Some(
            "enabled=true\nplaced=true\nchest=None\n"
        )));
    }

    #[test]
    fn creation_fact_all_combinations_normalise() {
        // Every enabled x placed x chest input: the
        // writer normalises, the parser round-trips
        // the normalised state, and exactly one state
        // (enabled + placed + chest) advertises true.
        for enabled in [false, true] {
            for placed in [false, true] {
                for chest in [None, Some((3, 64, -5))] {
                    let fact = bonus_chest_creation_fact(
                        enabled, placed, chest,
                    );
                    let parsed =
                        parse_bonus_chest_creation_fact(
                            Some(&fact),
                        )
                        .expect("written fact parses");
                    // Pass7: placed also requires
                    // enabled -- a disabled creation
                    // cannot have placed anything.
                    let want_placed = enabled
                        && placed
                        && chest.is_some();
                    assert_eq!(
                        parsed,
                        BonusChestCreationFact {
                            enabled,
                            placed: want_placed,
                            chest: if want_placed {
                                chest
                            } else {
                                None
                            },
                        },
                        "{fact}"
                    );
                    assert_eq!(
                        bonus_chest_level_settings_bool(
                            Some(&fact)
                        ),
                        enabled && want_placed,
                        "{fact}"
                    );
                }
            }
        }
        // No file is distinct from an empty/garbled
        // file, but both advertise false.
        assert_eq!(
            parse_bonus_chest_creation_fact(None),
            None
        );
        assert_eq!(
            parse_bonus_chest_creation_fact(Some("")),
            Some(BonusChestCreationFact::default())
        );
    }

    #[test]
    fn creation_fact_parse_mangled_and_hand_edited() {
        let bool_of = |s: &str| {
            bonus_chest_level_settings_bool(Some(s))
        };
        // Hand-written plain tuple, unknown lines and
        // comments (even containing '=') ignored.
        assert!(bool_of(
            "# note enabled=false\n\
             enabled=true\nplaced=true\n\
             chest=(3,64,-5)\nowner=exby\n"
        ));
        // Duplicate keys (pass7): identical repeats
        // parse (rewrite without truncation), but a
        // conflicting duplicate poisons the fact --
        // appended lines flip nothing, either way.
        assert!(bool_of(
            "enabled=true\nplaced=true\n\
             chest=Some((3, 64, -5))\n\
             enabled=true\nplaced=true\n\
             chest=Some((3, 64, -5))\n"
        ));
        assert!(!bool_of(
            "enabled=true\nplaced=true\n\
             chest=Some((3, 64, -5))\nplaced=false\n"
        ));
        assert!(!bool_of(
            "enabled=false\nenabled=true\n\
             placed=true\nchest=Some((3, 64, -5))\n"
        ));
        // Only exact lowercase `true` counts.
        assert!(!bool_of(
            "enabled=TRUE\nplaced=true\n\
             chest=Some((3, 64, -5))\n"
        ));
        // Garbled / wrong-arity / overflowing chest
        // reads as no chest, hence false.
        for chest in [
            "chest=garbage",
            "chest=Some((3, 64))",
            "chest=Some((3, 64, -5, 9))",
            "chest=Some((9999999999, 64, -5))",
            "chest=Some((3.5, 64, -5))",
        ] {
            assert!(
                !bool_of(&format!(
                    "enabled=true\nplaced=true\n{chest}\n"
                )),
                "{chest}"
            );
        }
        // Parsed positions keep exact coordinates,
        // including i32 extremes the writer can emit.
        let fact = bonus_chest_creation_fact(
            true,
            true,
            Some((i32::MIN, -64, i32::MAX)),
        );
        assert_eq!(
            parse_bonus_chest_creation_fact(Some(&fact))
                .and_then(|f| f.chest),
            Some((i32::MIN, -64, i32::MAX))
        );
    }

    #[test]
    fn creation_fact_conflicts_and_bounds_fail_closed() {
        let bool_of = |s: &str| {
            bonus_chest_level_settings_bool(Some(s))
        };
        // Appended second fact over a disabled first:
        // the classic flip attempt; conflict poisons.
        let disabled =
            bonus_chest_creation_fact(false, false, None);
        let enabled = bonus_chest_creation_fact(
            true,
            true,
            Some((3, 64, -5)),
        );
        assert!(!bool_of(&format!("{disabled}{enabled}")));
        assert!(!bool_of(&format!("{enabled}{disabled}")));
        // Same fact appended to itself still parses.
        assert!(bool_of(&format!("{enabled}{enabled}")));
        // Conflicting chest positions poison too, as
        // does a later garbled chest over a good one.
        assert!(!bool_of(
            "enabled=true\nplaced=true\n\
             chest=Some((3, 64, -5))\n\
             chest=Some((4, 64, -5))\n"
        ));
        assert!(!bool_of(
            "enabled=true\nplaced=true\n\
             chest=Some((3, 64, -5))\nchest=garbage\n"
        ));
        // Out-of-world chest y: parser, writer, and a
        // hand-built fact all fail closed; the exact
        // height bounds still count.
        for y in [MIN_Y - 1, MAX_Y + 1, i32::MAX] {
            assert!(
                !bool_of(&format!(
                    "enabled=true\nplaced=true\n\
                     chest=Some((3, {y}, -5))\n"
                )),
                "y={y}"
            );
            let fact = bonus_chest_creation_fact(
                true,
                true,
                Some((3, y, -5)),
            );
            assert!(
                fact.contains("placed=false")
                    && fact.contains("chest=None"),
                "{fact}"
            );
            assert!(!BonusChestCreationFact {
                enabled: true,
                placed: true,
                chest: Some((3, y, -5)),
            }
            .level_settings_bool());
        }
        for y in [MIN_Y, MAX_Y] {
            assert!(bool_of(&format!(
                "enabled=true\nplaced=true\n\
                 chest=Some((3, {y}, -5))\n"
            )));
        }
        // Disabled creation never records a placement,
        // whatever the caller passes.
        let fact = bonus_chest_creation_fact(
            false,
            true,
            Some((3, 64, -5)),
        );
        assert_eq!(
            fact,
            "# velors bonus chest creation fact\n\
             enabled=false\nplaced=false\nchest=None\n"
        );
        // BOM from a Windows editor, and exact-key
        // strictness: a capitalised key is missing.
        assert!(bool_of(
            "\u{feff}# velors bonus chest creation \
             fact\nenabled=true\nplaced=true\n\
             chest=Some((3, 64, -5))\n"
        ));
        assert!(!bool_of(
            "Enabled=true\nplaced=true\n\
             chest=Some((3, 64, -5))\n"
        ));
        // Truncated mid-value last line (no newline).
        assert!(!bool_of(
            "enabled=true\nplaced=true\n\
             chest=Some((3, 64, -5)"
        ));
    }

    #[test]
    fn ceiling_and_out_of_world_heights_place_nothing() {
        // Solid at MAX_Y: height scan answers MAX_Y+1,
        // the candidate reads solid (out-of-world), so
        // no column is acceptable and nothing stamps
        // above the world.
        let mut rng = LegacyRandom::new(1);
        let out = place_bonus_chest(
            (0, 64, 0),
            &mut rng,
            |_, y, _| {
                if y == MAX_Y {
                    Some("minecraft:stone")
                } else {
                    None
                }
            },
        )
        .expect("ceiling placement");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
        assert_eq!(out.loot_table, None);
        assert_eq!(out.loot_seed, None);
        // Caller heights outside the world (incl. i32
        // extremes) reject every column without
        // overflow in torch survival / height math.
        for height in
            [MIN_Y - 1, MAX_Y + 1, i32::MIN, i32::MAX]
        {
            let mut rng = LegacyRandom::new(1);
            let out = place_bonus_chest_with(
                (0, 64, 0),
                &mut rng,
                &|_, y, _| {
                    if y < 64 {
                        Some("minecraft:grass_block")
                    } else {
                        None
                    }
                },
                Some(&move |_, _| height),
            )
            .expect("out-of-world height placement");
            assert!(!out.placed, "height={height}");
            assert!(out.cells.is_empty(), "height={height}");
            assert_eq!(out.chest, None, "height={height}");
            assert_eq!(out.loot_seed, None, "height={height}");
        }
    }

    #[test]
    fn loot_output_rolls_real_stacks() {
        // The assignment this module returns, rolled
        // through structures (single loot owner), is
        // real output: 14 pools x 1 roll, every pool
        // non-empty, axe pool first, pickaxe second,
        // deterministic for the recorded seed.
        let out = flat(42);
        let record = out.loot_record().expect("loot record");
        let rolled = crate::structures::roll_real_loot_table(
            record.stored_table(),
            record.loot_seed,
        )
        .expect("bonus table rolls");
        assert_eq!(rolled.len(), 14, "{rolled:?}");
        assert!(rolled.iter().all(|r| r.count >= 1));
        assert!(matches!(
            rolled[0].item,
            "minecraft:stone_axe" | "minecraft:wooden_axe"
        ));
        assert!(matches!(
            rolled[1].item,
            "minecraft:stone_pickaxe"
                | "minecraft:wooden_pickaxe"
        ));
        let again = crate::structures::roll_real_loot_table(
            record.stored_table(),
            record.loot_seed,
        )
        .expect("bonus table re-rolls");
        assert_eq!(rolled, again);
    }

    #[test]
    fn hand_built_inconsistent_outcome_records_no_loot() {
        let cell = |pos, name| HorizonPlacedCell {
            pos,
            name,
            properties: Vec::new(),
        };
        let base = BonusChestOutcome {
            placed: true,
            cells: vec![
                cell((3, 64, -5), "chest"),
                cell((3, 64, -6), "torch"),
            ],
            chest: Some((3, 64, -5)),
            torches: vec![(3, 64, -6)],
            loot_table: Some(BONUS_CHEST_LOOT_TABLE.into()),
            loot_seed: Some(7),
        };
        assert!(base.loot_record().is_some());
        // Write-ahead fact: consistent placed/unplaced
        // outcomes record; placed under a disabled
        // decision and every inconsistent shape below
        // record nothing (stamp nothing).
        assert_eq!(
            base.creation_fact(true),
            Some(bonus_chest_creation_fact(
                true,
                true,
                Some((3, 64, -5))
            ))
        );
        assert_eq!(base.creation_fact(false), None);
        let unplaced = BonusChestOutcome::default();
        assert_eq!(
            unplaced.creation_fact(true),
            Some(bonus_chest_creation_fact(
                true, false, None
            ))
        );
        assert_eq!(
            unplaced.creation_fact(false),
            Some(bonus_chest_creation_fact(
                false, false, None
            ))
        );
        for bad in [
            BonusChestOutcome {
                placed: false,
                ..base.clone()
            },
            BonusChestOutcome {
                chest: None,
                ..base.clone()
            },
            BonusChestOutcome {
                chest: Some((3, MAX_Y + 1, -5)),
                ..base.clone()
            },
            BonusChestOutcome {
                loot_table: Some(
                    "minecraft:chests/simple_dungeon".into(),
                ),
                ..base.clone()
            },
            BonusChestOutcome {
                loot_table: None,
                ..base.clone()
            },
            BonusChestOutcome {
                loot_seed: None,
                ..base.clone()
            },
            // Cells are the stamp: missing, misordered,
            // mismatched, duplicated, or non-neighbour
            // cells record no loot and no fact, however
            // plausible `chest` / loot look alone.
            BonusChestOutcome {
                cells: Vec::new(),
                torches: Vec::new(),
                ..base.clone()
            },
            BonusChestOutcome {
                cells: vec![
                    cell((3, 64, -6), "torch"),
                    cell((3, 64, -5), "chest"),
                ],
                ..base.clone()
            },
            BonusChestOutcome {
                cells: vec![
                    cell((4, 64, -5), "chest"),
                    cell((3, 64, -6), "torch"),
                ],
                ..base.clone()
            },
            BonusChestOutcome {
                cells: vec![
                    cell((3, 64, -5), "chest"),
                    cell((3, 64, -6), "torch"),
                    cell((3, 64, -6), "torch"),
                ],
                torches: vec![(3, 64, -6), (3, 64, -6)],
                ..base.clone()
            },
            BonusChestOutcome {
                cells: vec![
                    cell((3, 64, -5), "chest"),
                    cell((5, 64, -5), "torch"),
                ],
                torches: vec![(5, 64, -5)],
                ..base.clone()
            },
            BonusChestOutcome {
                torches: Vec::new(),
                ..base.clone()
            },
        ] {
            assert_eq!(bad.loot_record(), None, "{bad:?}");
            assert_eq!(bad.creation_fact(true), None, "{bad:?}");
        }
    }

    #[test]
    fn recovery_stamp_gate_only_for_created_chest() {
        // Only the enabled+placed+chest fact permits a
        // recovery re-stamp; disabled/unplaced/missing/
        // garbled/conflicting facts never do (server
        // still gates on existence alone -- header).
        let created = bonus_chest_creation_fact(
            true,
            true,
            Some((3, 64, -5)),
        );
        assert!(bonus_chest_recovery_stamp_allowed(
            Some(&created)
        ));
        for fact in [
            bonus_chest_creation_fact(false, false, None),
            bonus_chest_creation_fact(true, false, None),
            "enabled=true\nplaced=true\n".to_string(),
            format!(
                "{created}placed=false\n"
            ),
            "garbage\n".to_string(),
        ] {
            assert!(
                !bonus_chest_recovery_stamp_allowed(
                    Some(&fact)
                ),
                "{fact}"
            );
        }
        assert!(!bonus_chest_recovery_stamp_allowed(None));
        assert_eq!(
            bonus_chest_recovery_chest(Some(&created)),
            Some((3, 64, -5))
        );
        assert_eq!(bonus_chest_recovery_chest(None), None);
        // The re-placement must reproduce the recorded
        // chest exactly, as a fully consistent stamp:
        // same chest stamps, drifted / unplaced /
        // cell-less outcomes and a refused fact do not.
        let cell = |pos, name| HorizonPlacedCell {
            pos,
            name,
            properties: Vec::new(),
        };
        let outcome = |chest| BonusChestOutcome {
            placed: true,
            cells: vec![cell(chest, "chest")],
            chest: Some(chest),
            torches: Vec::new(),
            loot_table: Some(BONUS_CHEST_LOOT_TABLE.into()),
            loot_seed: Some(7),
        };
        assert!(bonus_chest_recovery_outcome_allowed(
            Some(&created),
            &outcome((3, 64, -5))
        ));
        for bad in [
            outcome((4, 64, -5)),
            outcome((3, 65, -5)),
            BonusChestOutcome::default(),
            BonusChestOutcome {
                cells: Vec::new(),
                ..outcome((3, 64, -5))
            },
        ] {
            assert!(
                !bonus_chest_recovery_outcome_allowed(
                    Some(&created),
                    &bad
                ),
                "{bad:?}"
            );
        }
        let refused =
            bonus_chest_creation_fact(false, false, None);
        assert!(!bonus_chest_recovery_outcome_allowed(
            Some(&refused),
            &outcome((3, 64, -5))
        ));
        assert!(!bonus_chest_recovery_outcome_allowed(
            None,
            &outcome((3, 64, -5))
        ));
    }
}
