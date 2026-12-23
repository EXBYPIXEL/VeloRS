//! New-version block -> 1.21.50 substitute table preparation
//! (multi-version lane W44), on top of the R13 engine in
//! [`crate::block_mapping`].
//!
//! Decision this serves (EXBY, 2026-12-17, refined same day): velors
//! is native on the new version, 1.21-to-latest clients join on the
//! main port, translation runs only for a joining older client, and
//! blocks the old client does not know get a substitute/update
//! mapping. This module is the data-prep half of that: it knows,
//! from real tree data, which block ids a 1.21.50 client already
//! has, validates proposed substitute rows against that set, and
//! turns validated rows into [`BlockMappingTable`] rules. It is
//! prep only: nothing calls it yet, it sends nothing on the wire,
//! and it must not be described as live multi-version support until
//! an integrator wires it into the production chunk/update path
//! (deleting any duplicate logic there) and EXBY's phone test on a
//! 1.21.50 client passes.
//!
//! Real data, nothing fabricated:
//! * The old-client block set is parsed from
//!   `data/block_registry.txt` -- the same 1.21.50 registry table
//!   `src/registry.rs` embeds as `BLOCK_REGISTRY_TXT` -- via
//!   `include_str!`, so this crate and the root crate can never
//!   disagree about which blocks 1.21.50 knows. Only the id column
//!   is read here; state/property columns stay owned by the root
//!   registry. Knowing a block id says nothing about whether a
//!   particular new-version *state* of it is valid on 1.21.50 --
//!   that is [`crate::block_mapping`]'s exact-state data, supplied
//!   by the integrator, not guessed here.
//! * [`SHIPPED_ROWS`] is EMPTY, on purpose: the tree contains no
//!   new-version -> 1.21.50 substitute decisions to copy (the R13
//!   seed tables are empty for the same reason), and inventing
//!   "nearest-looking block" rows would fabricate registry data.
//!   Rows arrive later from a generated registry diff or an
//!   explicit manual decision, each carrying its [`Provenance`];
//!   [`audit_rows`] refuses rows whose source 1.21.50 already
//!   knows, whose target it does not know, or whose provenance is
//!   synthetic/missing, so a fabricated row cannot slip in quietly.
//! * Newer blocks really do exist in this tree beyond the 1.21.50
//!   registry (e.g. `copper_chest`, `dried_ghast`, `shelf` appear
//!   in horizon-world/gameplay code but not in
//!   `data/block_registry.txt`); [`classify`] reports them as
//!   [`Classification::AbsentNeedsSubstitute`] and
//!   [`uncovered_absent`] turns a native block list into the exact
//!   worklist of substitutes still owed. Choosing their targets is
//!   the integrator's/manual decision, not this module's guess.
//! * [`diff_against_old_client`] is the generated-diff entry point:
//!   given a native registry table in the same on-disk format as
//!   `data/block_registry.txt`, it reports exactly which blocks
//!   the native version added (substitute owed), which it dropped,
//!   and which shared blocks changed state keys, state-key
//!   definitions (type or value domain), enumerated state
//!   values, state count, or default state (a `StateUpdate`
//!   review owed in
//!   [`crate::block_mapping`]).
//!   It derives everything from the two tables and invents no
//!   target; until a real native table lands in the tree, the
//!   only in-tree diff is the old table against itself (empty).
//!   [`build_table_from_diff`] / [`LazyDiffSubstituteTable`] close
//!   the loop from that diff to a real table: manual target
//!   decisions must cover the diff's `added` set *exactly* -- an
//!   added block with no decision, or a decision for a block the
//!   diff did not add, is refused instead of silently shipping an
//!   uncovered block or a stale row. The lazy wrapper builds
//!   (parse + diff + audit) only on the first supported old-client
//!   join, behind a `OnceLock`; native-or-above clients get
//!   identity without touching it.
//!
//! Protocol numbers are not duplicated here: `src/config.rs` owns
//! the Bedrock wire identity (766 / 1.21.50 today); callers pass
//! the native protocol in, exactly as in [`crate::block_mapping`].
//!
//! Lazy per-version (EXBY's zero-cost-when-unused rule): the
//! registry parse is `OnceLock`-deferred to first use, and
//! [`LazySubstituteTables`] builds a version's table only when a
//! client of that exact version first asks -- native clients and
//! versions nobody joins cost nothing. Rows are validated against
//! the one real old registry in the tree (1.21.50), so a table is
//! scoped to that exact protocol only: applying it to an older
//! client (target may not exist there) or a newer-but-below-native
//! client (source may already exist there) would fabricate data,
//! so other below-native versions get a loud
//! [`SubstituteError::UnsupportedVersion`] until their real
//! registry table lands in the tree.

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::sync::{Arc, OnceLock};

use crate::block_mapping::{
    BlockMappingTable, ClientProtocol, MappingError, MappingKind, MatchMode, Origin, Provenance,
    ProtocolRange, RawBlockState, RawRule,
};
use crate::identifier::Identifier;

/// The real 1.21.50 block registry table, shared with
/// `src/registry.rs` (`BLOCK_REGISTRY_TXT`). Header rows (`K|`
/// state keys, `H|` hardness values, `S|` stack sizes) are not
/// block ids and are skipped by [`old_client_block_ids`].
const OLD_REGISTRY_TXT: &str = include_str!("../../../data/block_registry.txt");

/// Provenance reference for anything derived from the table above.
pub const OLD_REGISTRY_REFERENCE: &str = "data/block_registry.txt (1.21.50 block registry)";

/// Block ids the 1.21.50 client knows, bare (no `minecraft:`
/// prefix, as stored in the registry table), sorted and unique.
/// Parsed once from [`OLD_REGISTRY_TXT`]; the sort order of the
/// file itself is pinned by tests, and this function sorts
/// defensively so the sorted-unique contract holds if the file
/// changes.
#[must_use]
pub fn old_client_block_ids() -> &'static [&'static str] {
    static IDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids: Vec<&'static str> = OLD_REGISTRY_TXT
            .lines()
            .filter_map(|line| line.split('|').next())
            .filter(|id| !matches!(*id, "K" | "H" | "S" | ""))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    })
}

/// Strip a `minecraft:` prefix if present; `None` for a foreign
/// namespace, which the vanilla 1.21.50 registry cannot contain.
/// Membership set over [`old_client_block_ids`], built lazily on
/// the first lookup so an unused multi-version lane still costs
/// nothing. Membership used to binary-search the sorted ids:
/// ~11 string compares per lookup, each touching scattered
/// registry text. Measured on the real 1253-id table (standalone
/// rustc bench, 2026-12-18), the set answers the same probes
/// roughly 5x faster; the sorted list stays the public,
/// deterministic form, and a test pins the two to exact
/// agreement over every id.
fn old_client_block_set() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| old_client_block_ids().iter().copied().collect())
}

/// Bare-id (no namespace) membership in the 1.21.50 registry.
fn old_client_knows_bare(bare: &str) -> bool {
    old_client_block_set().contains(bare)
}

fn bare_vanilla_id(id: &str) -> Option<&str> {
    match id.split_once(':') {
        None => Some(id),
        Some(("minecraft", path)) => Some(path),
        Some(_) => None,
    }
}

/// One path/namespace segment `Identifier::parse_namespaced`
/// refuses as degenerate (empty, dot-ending, over 255 bytes, or a
/// Windows device name). Restated as a borrowed check so the
/// hot classification path never builds an owned `Identifier`
/// (an `Arc` plus canonical string) just to throw it away; the
/// device table itself stays owned by `crate::level_id`.
///
/// Precondition: every caller passes only segments already
/// validated against the identifier charset (`[a-z0-9_.-]`, no
/// `/`/`:`/space/`$`/superscript) -- `namespaced_parts` validates
/// each byte before closing its segment, and the registry parser
/// runs `Identifier::is_valid_path` before splitting. That is
/// what makes the device-prefix gate exact: the only device
/// stems spellable in that charset (`con`/`prn`/`aux`/`nul`,
/// `com`/`lpt` plus a digit, each with an optional extension)
/// open with one of these three-byte prefixes, so any other
/// segment (`minecraft`, `stone`, `dir`) cannot be a device
/// name and skips the owner's full backward rescan; a segment
/// that can be one still takes the owner's check, which stays
/// the one device-table owner. Same gate `parse_namespaced`
/// itself uses.
fn degenerate_segment(segment: &str) -> bool {
    let could_be_device = matches!(
        segment.as_bytes(),
        [b'c', b'o', b'n', ..]
            | [b'p', b'r', b'n', ..]
            | [b'a', b'u', b'x', ..]
            | [b'n', b'u', b'l', ..]
            | [b'c', b'o', b'm', ..]
            | [b'l', b'p', b't', ..]
            | [b'c', b'l', b'o', ..]
    );
    segment.is_empty()
        || segment.ends_with('.')
        || segment.len() > 255
        || (could_be_device && crate::level_id::is_windows_device_name(segment))
}

/// Borrowed equivalent of building `minecraft:<id>` (bare input)
/// or `<id>` (namespaced input) and running
/// `Identifier::parse_namespaced` on it: `Some((namespace, path))`
/// exactly when that parse succeeds, with no allocation.
///
/// One byte pass instead of `split_once` (scan to the `:`),
/// `is_valid_namespace`/`is_valid_path` (rescan both parts) and
/// `path.split('/')` (rescan for segment boundaries): the pass
/// locates the one `:`, validates every other byte against the
/// charset owner, and closes each segment at its `:`/`/`/end,
/// where the degenerate test runs on that segment alone. A `/`
/// before the `:` is the only path byte the namespace charset
/// refuses, so it is remembered and refused at the `:` (the same
/// spelling with no `:` is a bare path, where `/` is ordinary);
/// a second `:` is no path byte. An empty namespace/path needs
/// no separate check, as the empty string is itself a degenerate
/// segment, and the lone `..` namespace `is_valid_namespace`
/// refuses ends in `.`, so the trailing-dot test refuses it too.
/// Equivalence with the split-then-validate form (and with
/// `parse_namespaced`) is pinned by tests below.
fn namespaced_parts(id: &str) -> Option<(&str, &str)> {
    let bytes = id.as_bytes();
    let mut colon = None;
    let mut segment_start = 0;
    let mut slash_before_colon = false;
    for (index, &byte) in bytes.iter().enumerate() {
        match byte {
            b':' if colon.is_none() => {
                if slash_before_colon || degenerate_segment(&id[segment_start..index]) {
                    return None;
                }
                colon = Some(index);
                segment_start = index + 1;
            }
            // A second `:`: not a path byte.
            b':' => return None,
            b'/' => {
                if degenerate_segment(&id[segment_start..index]) {
                    return None;
                }
                if colon.is_none() {
                    slash_before_colon = true;
                }
                segment_start = index + 1;
            }
            // The charset owner's byte surface is the path charset
            // plus `:`; both separators are handled above, so what
            // remains is exactly `[a-z0-9_.-]`, valid in a
            // namespace and in a path segment alike.
            _ if Identifier::is_allowed_in_identifier_byte(byte) => {}
            _ => return None,
        }
    }
    if degenerate_segment(&id[segment_start..]) {
        return None;
    }
    Some(match colon {
        None => ("minecraft", id),
        Some(colon) => (&id[..colon], &id[colon + 1..]),
    })
}

/// Bare path of a vanilla id given bare or `minecraft:`-prefixed;
/// `None` for foreign/invalid ids. This is the dedup/coverage
/// key: `stone` and `minecraft:stone` are one block. Using the
/// bare path (not the canonical `minecraft:<path>` string) as
/// the key cannot collide with a refused id kept verbatim: a
/// verbatim key either contains `:` (a bare path never does) or
/// is not a valid path at all (a bare path always is).
fn vanilla_bare_path(id: &str) -> Option<&str> {
    match namespaced_parts(id) {
        Some(("minecraft", path)) => Some(path),
        _ => None,
    }
}

/// Does the 1.21.50 registry contain this block id? Accepts the
/// bare (`stone`) and namespaced (`minecraft:stone`) spellings;
/// foreign namespaces and malformed ids are simply not known.
#[must_use]
pub fn old_client_knows_block(id: &str) -> bool {
    bare_vanilla_id(id).is_some_and(old_client_knows_bare)
}

/// Where a native (new-version) block id stands for a 1.21.50
/// client, by id existence only (states are a separate question;
/// see module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Classification {
    /// In the 1.21.50 registry: no substitute needed for the id.
    KnownToOldClient,
    /// A vanilla id the 1.21.50 registry lacks: a substitute (or
    /// hide) row is owed before this block can be sent to a
    /// 1.21.50 client.
    AbsentNeedsSubstitute,
    /// Non-`minecraft:` namespace: not vanilla registry data, so
    /// the old client knows it only via a resource/behavior pack
    /// this module cannot see. Never auto-substituted.
    ForeignNamespace,
    /// Not a well-formed namespaced/bare identifier at all.
    Invalid,
}

/// Classify one native block id against the 1.21.50 registry.
#[must_use]
pub fn classify(id: &str) -> Classification {
    classify_parts(namespaced_parts(id))
}

/// [`classify`] over already-split parts, so callers that also
/// need the bare path (audit, coverage) parse the id once.
fn classify_parts(parts: Option<(&str, &str)>) -> Classification {
    match parts {
        None => Classification::Invalid,
        Some(("minecraft", path)) => {
            // `path` is already the bare id; routing it through
            // `old_client_knows_block` would re-scan it for a
            // namespace colon it cannot contain.
            if old_client_knows_bare(path) {
                Classification::KnownToOldClient
            } else {
                Classification::AbsentNeedsSubstitute
            }
        }
        Some(_) => Classification::ForeignNamespace,
    }
}

/// One proposed substitute row: every state of `source` (a
/// new-version block) is shown to a below-native client as the
/// bare `target` block. Ids are namespaced (`minecraft:...`), as
/// [`RawBlockState`] requires. State-specific rows belong in
/// [`crate::block_mapping`] directly; this table is block-level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubstituteRow {
    pub source: &'static str,
    pub target: &'static str,
    pub provenance: Provenance,
}

/// Shipped substitute rows. EMPTY, on purpose (see module docs):
/// no in-tree substitute decisions exist to copy, and inventing
/// rows would fabricate data. Fill only from a generated registry
/// diff or an explicit manual decision, provenance attached.
pub const SHIPPED_ROWS: &[SubstituteRow] = &[];

/// Provenance of [`BUNDLE_JAVA_UNCOVERED`]: harvested 2026-12-18
/// from the local vanilla bundle only (never redistributed):
/// Java block universe = `loot_table/blocks/*.json` (1201 ids)
/// union block-tag values in `.local-bundle/worldgen-bundle/
/// block_tags.json` (1286 ids total), diffed against
/// `data/block_registry.txt` (1253 Bedrock 1.21.50 ids), the
/// `horizon_items::blocks::bedrock_java_name` rename owner
/// (144 arms), and `src/registry.rs` exact arms (wall variants,
/// potted, filled cauldrons, cave vines, piston arms, explicit
/// folds, coloured bed/banner aux forms). Covered: 1091/1286.
/// The 195 below have NO Bedrock 1.21.50 counterpart and NO
/// substitute decision: they stay fail-closed
/// ([`Classification::AbsentNeedsSubstitute`], no row in
/// [`SHIPPED_ROWS`]) until an integrator/manual decision supplies
/// a provenanced target -- inventing one here would fabricate
/// registry data. Three are plant body forms Bedrock folds into
/// one block (`big_dripleaf_stem`, `twisting_vines_plant`,
/// `weeping_vines_plant`, cf. the existing `kelp_plant` /
/// `cave_vines_plant` folds in `src/registry.rs`): that fold is
/// a registry-translator fix, not a substitute row, and is owed
/// there. Worldgen-bundle block refs: 226, of which 21 are in
/// this list (generation can emit them; old clients must refuse/
/// hide them, never receive them verbatim).
pub const BUNDLE_JAVA_UNCOVERED_REFERENCE: &str =
    ".local-bundle server-26.3.jar loot_table/blocks + worldgen-bundle/block_tags.json vs data/block_registry.txt (audit 2026-12-18)";

/// Java 26.3 (local bundle) block ids with no Bedrock 1.21.50
/// mapping, sorted. Audit worklist only; see
/// [`BUNDLE_JAVA_UNCOVERED_REFERENCE`].
pub const BUNDLE_JAVA_UNCOVERED: &[&str] = &[
    "acacia_shelf",
    "bamboo_shelf",
    "big_dripleaf_stem",
    "birch_shelf",
    "black_concrete_slab",
    "black_concrete_stairs",
    "black_wool_slab",
    "black_wool_stairs",
    "blue_concrete_slab",
    "blue_concrete_stairs",
    "blue_wool_slab",
    "blue_wool_stairs",
    "brown_concrete_slab",
    "brown_concrete_stairs",
    "brown_wool_slab",
    "brown_wool_stairs",
    "bush",
    "cactus_flower",
    "cherry_shelf",
    "chiseled_cinnabar",
    "chiseled_sulfur",
    "cinnabar",
    "cinnabar_brick_slab",
    "cinnabar_brick_stairs",
    "cinnabar_brick_wall",
    "cinnabar_bricks",
    "cinnabar_slab",
    "cinnabar_stairs",
    "cinnabar_wall",
    "copper_bars",
    "copper_chain",
    "copper_chest",
    "copper_golem_statue",
    "copper_lantern",
    "copper_torch",
    "copper_wall_torch",
    "crimson_shelf",
    "cyan_concrete_slab",
    "cyan_concrete_stairs",
    "cyan_wool_slab",
    "cyan_wool_stairs",
    "dark_oak_shelf",
    "dried_ghast",
    "exposed_copper_bars",
    "exposed_copper_chain",
    "exposed_copper_chest",
    "exposed_copper_golem_statue",
    "exposed_copper_lantern",
    "exposed_lightning_rod",
    "firefly_bush",
    "golden_dandelion",
    "gray_concrete_slab",
    "gray_concrete_stairs",
    "gray_wool_slab",
    "gray_wool_stairs",
    "green_concrete_slab",
    "green_concrete_stairs",
    "green_wool_slab",
    "green_wool_stairs",
    "iron_chain",
    "jungle_shelf",
    "leaf_litter",
    "light_blue_concrete_slab",
    "light_blue_concrete_stairs",
    "light_blue_wool_slab",
    "light_blue_wool_stairs",
    "light_gray_concrete_slab",
    "light_gray_concrete_stairs",
    "light_gray_wool_slab",
    "light_gray_wool_stairs",
    "lime_concrete_slab",
    "lime_concrete_stairs",
    "lime_wool_slab",
    "lime_wool_stairs",
    "magenta_concrete_slab",
    "magenta_concrete_stairs",
    "magenta_wool_slab",
    "magenta_wool_stairs",
    "mangrove_shelf",
    "oak_shelf",
    "orange_concrete_slab",
    "orange_concrete_stairs",
    "orange_poplar_leaves",
    "orange_wool_slab",
    "orange_wool_stairs",
    "oxidized_copper_bars",
    "oxidized_copper_chain",
    "oxidized_copper_chest",
    "oxidized_copper_golem_statue",
    "oxidized_copper_lantern",
    "oxidized_lightning_rod",
    "pale_oak_shelf",
    "pink_concrete_slab",
    "pink_concrete_stairs",
    "pink_wool_slab",
    "pink_wool_stairs",
    "polished_cinnabar",
    "polished_cinnabar_slab",
    "polished_cinnabar_stairs",
    "polished_cinnabar_wall",
    "polished_sulfur",
    "polished_sulfur_slab",
    "polished_sulfur_stairs",
    "polished_sulfur_wall",
    "poplar_button",
    "poplar_door",
    "poplar_fence",
    "poplar_fence_gate",
    "poplar_hanging_sign",
    "poplar_log",
    "poplar_planks",
    "poplar_pressure_plate",
    "poplar_sapling",
    "poplar_shelf",
    "poplar_sign",
    "poplar_slab",
    "poplar_stairs",
    "poplar_trapdoor",
    "poplar_wall_hanging_sign",
    "poplar_wall_sign",
    "poplar_wood",
    "potent_sulfur",
    "potted_golden_dandelion",
    "potted_poplar_sapling",
    "purple_concrete_slab",
    "purple_concrete_stairs",
    "purple_wool_slab",
    "purple_wool_stairs",
    "red_concrete_slab",
    "red_concrete_stairs",
    "red_poplar_leaves",
    "red_shrub",
    "red_wool_slab",
    "red_wool_stairs",
    "shelf_mushroom",
    "short_dry_grass",
    "spruce_shelf",
    "straw_bed",
    "stripped_poplar_log",
    "stripped_poplar_wood",
    "sulfur",
    "sulfur_brick_slab",
    "sulfur_brick_stairs",
    "sulfur_brick_wall",
    "sulfur_bricks",
    "sulfur_slab",
    "sulfur_spike",
    "sulfur_stairs",
    "sulfur_wall",
    "tall_dry_grass",
    "test_block",
    "test_instance_block",
    "twisting_vines_plant",
    "warped_shelf",
    "waxed_copper_bars",
    "waxed_copper_chain",
    "waxed_copper_chest",
    "waxed_copper_golem_statue",
    "waxed_copper_lantern",
    "waxed_exposed_copper_bars",
    "waxed_exposed_copper_chain",
    "waxed_exposed_copper_chest",
    "waxed_exposed_copper_golem_statue",
    "waxed_exposed_copper_lantern",
    "waxed_exposed_lightning_rod",
    "waxed_lightning_rod",
    "waxed_oxidized_copper_bars",
    "waxed_oxidized_copper_chain",
    "waxed_oxidized_copper_chest",
    "waxed_oxidized_copper_golem_statue",
    "waxed_oxidized_copper_lantern",
    "waxed_oxidized_lightning_rod",
    "waxed_weathered_copper_bars",
    "waxed_weathered_copper_chain",
    "waxed_weathered_copper_chest",
    "waxed_weathered_copper_golem_statue",
    "waxed_weathered_copper_lantern",
    "waxed_weathered_lightning_rod",
    "weathered_copper_bars",
    "weathered_copper_chain",
    "weathered_copper_chest",
    "weathered_copper_golem_statue",
    "weathered_copper_lantern",
    "weathered_lightning_rod",
    "weeping_vines_plant",
    "white_concrete_slab",
    "white_concrete_stairs",
    "white_wool_slab",
    "white_wool_stairs",
    "wildflowers",
    "yellow_concrete_slab",
    "yellow_concrete_stairs",
    "yellow_poplar_leaves",
    "yellow_wool_slab",
    "yellow_wool_stairs",
];

/// Why a proposed row is not shippable. Reported, never repaired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowProblem {
    /// Source id is not a well-formed identifier.
    InvalidSourceId,
    /// Target id is not a well-formed identifier.
    InvalidTargetId,
    /// Source or target is outside the `minecraft:` namespace.
    ForeignNamespace,
    /// Source already exists on 1.21.50: a substitute would
    /// needlessly hide a real block (state updates are the R13
    /// engine's `StateUpdate` kind, not this table).
    SourceAlreadyKnown,
    /// Target does not exist on 1.21.50: the old client could
    /// not render the substitute either.
    TargetUnknownToOldClient,
    /// Source and target are the same block.
    SourceEqualsTarget,
    /// An earlier row already covers this source; block-level
    /// rows are any-state, so a second one would be ambiguous.
    DuplicateSource,
    /// Provenance reference is empty.
    MissingProvenance,
    /// Synthetic test data must never ship.
    SyntheticProvenance,
}

impl fmt::Display for RowProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::InvalidSourceId => "source is not a valid identifier",
            Self::InvalidTargetId => "target is not a valid identifier",
            Self::ForeignNamespace => "source/target outside the minecraft: namespace",
            Self::SourceAlreadyKnown => "source already exists on the old client",
            Self::TargetUnknownToOldClient => "target does not exist on the old client",
            Self::SourceEqualsTarget => "source and target are the same block",
            Self::DuplicateSource => "duplicate substitute row for source",
            Self::MissingProvenance => "row without provenance reference",
            Self::SyntheticProvenance => "synthetic provenance must not ship",
        };
        f.write_str(text)
    }
}

/// Result of auditing proposed rows against the real 1.21.50
/// registry: how many rows are clean, and every problem found as
/// `(row_index, problem)`, in row order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowAudit {
    pub valid_rows: usize,
    pub problems: Vec<(usize, RowProblem)>,
}

impl RowAudit {
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.problems.is_empty()
    }
}

/// Audit proposed rows. A row can collect several problems; it
/// counts as valid only with none. Duplicate detection treats
/// bare and namespaced spellings of one source as one row.
#[must_use]
pub fn audit_rows(rows: &[SubstituteRow]) -> RowAudit {
    let mut audit = RowAudit::default();
    let mut seen_sources: HashSet<&str> = HashSet::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let problems_before = audit.problems.len();
        let mut push = |audit: &mut RowAudit, problem: RowProblem| {
            audit.problems.push((index, problem));
        };
        if row.provenance.reference.trim().is_empty() {
            push(&mut audit, RowProblem::MissingProvenance);
        }
        if row.provenance.origin == Origin::SyntheticTest {
            push(&mut audit, RowProblem::SyntheticProvenance);
        }
        // One borrowed parse per id serves the duplicate key, the
        // bare-spelling refusal, and the classification below.
        let source_parts = namespaced_parts(row.source);
        let target_parts = namespaced_parts(row.target);
        let source_class = classify_parts(source_parts);
        let target_class = classify_parts(target_parts);
        // Bare and namespaced spellings cover the same source and
        // must not both ship (see `vanilla_bare_path`).
        let seen_key = match source_parts {
            Some(("minecraft", path)) => path,
            _ => row.source,
        };
        if !seen_sources.insert(seen_key) {
            push(&mut audit, RowProblem::DuplicateSource);
        }
        // Rows are namespaced by contract (RawBlockState requires
        // it); a bare row would only fail later, inside the R13
        // builder, so refuse it here with the row's other problems.
        if !row.source.starts_with("minecraft:")
            && matches!(
                source_class,
                Classification::KnownToOldClient | Classification::AbsentNeedsSubstitute
            )
        {
            push(&mut audit, RowProblem::InvalidSourceId);
        }
        if !row.target.starts_with("minecraft:")
            && matches!(
                target_class,
                Classification::KnownToOldClient | Classification::AbsentNeedsSubstitute
            )
        {
            push(&mut audit, RowProblem::InvalidTargetId);
        }
        if row.source == row.target {
            push(&mut audit, RowProblem::SourceEqualsTarget);
        }
        let mut foreign_reported = false;
        match source_class {
            Classification::Invalid => push(&mut audit, RowProblem::InvalidSourceId),
            Classification::ForeignNamespace => {
                foreign_reported = true;
                push(&mut audit, RowProblem::ForeignNamespace);
            }
            Classification::KnownToOldClient => {
                push(&mut audit, RowProblem::SourceAlreadyKnown);
            }
            Classification::AbsentNeedsSubstitute => {}
        }
        match target_class {
            Classification::Invalid => push(&mut audit, RowProblem::InvalidTargetId),
            Classification::ForeignNamespace => {
                if !foreign_reported {
                    push(&mut audit, RowProblem::ForeignNamespace);
                }
            }
            Classification::AbsentNeedsSubstitute => {
                push(&mut audit, RowProblem::TargetUnknownToOldClient);
            }
            Classification::KnownToOldClient => {}
        }
        if audit.problems.len() == problems_before {
            audit.valid_rows += 1;
        }
    }
    audit
}

/// Building a table from rows failed: either the audit found
/// problems (all of them, so the integrator fixes data in one
/// pass) or the R13 engine refused the resulting rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubstituteError {
    Audit(RowAudit),
    Mapping(MappingError),
    /// `old` is not strictly below `native` (or has no successor
    /// protocol to bound its exact-version range).
    InvalidVersionPair {
        old: ClientProtocol,
        native: ClientProtocol,
    },
    /// Below-native client whose version has no real registry
    /// table in the tree yet; refusing beats guessing substitutes
    /// validated against a different version's registry.
    UnsupportedVersion(ClientProtocol),
    /// The native registry table handed to
    /// [`build_table_from_diff`] does not parse strictly, so no
    /// honest diff (hence no table) exists for it.
    Registry(RegistryParseError),
    /// Manual decisions do not cover the registry diff's `added`
    /// set exactly: `uncovered_added` are native blocks the old
    /// client lacks with no substitute decision (bare ids,
    /// sorted), `stale_decisions` are decision sources (as
    /// written) the diff did not add. Either side non-empty
    /// refuses the whole table.
    DiffCoverage {
        uncovered_added: Vec<&'static str>,
        stale_decisions: Vec<&'static str>,
    },
}

impl fmt::Display for SubstituteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Audit(audit) => {
                write!(f, "substitute rows failed audit: {:?}", audit.problems)
            }
            Self::Mapping(error) => write!(f, "mapping table refused rows: {error}"),
            Self::InvalidVersionPair { old, native } => write!(
                f,
                "old protocol {} is not below native protocol {}",
                old.get(),
                native.get()
            ),
            Self::UnsupportedVersion(client) => write!(
                f,
                "no real old-client registry in tree for protocol {}",
                client.get()
            ),
            Self::Registry(error) => write!(f, "native registry table refused: {error}"),
            Self::DiffCoverage {
                uncovered_added,
                stale_decisions,
            } => write!(
                f,
                "decisions do not cover registry diff exactly: \
                 uncovered added {uncovered_added:?}, stale decisions {stale_decisions:?}"
            ),
        }
    }
}

impl std::error::Error for SubstituteError {}

/// Turn audited rows into R13 rules for clients of exactly the
/// `old` protocol (the version whose real registry the rows were
/// audited against; the caller owns the protocol numbers and
/// `old` must be that registry's version, below `native`). Each
/// row becomes an any-state [`MappingKind::Substitute`] rule with
/// its provenance preserved, so resolution reports stay honest
/// about where a substitution came from. The range is
/// `[old, old + 1)`, never "everything below native": the audit
/// proves nothing about any other version (see module docs).
pub fn build_table(
    rows: &[SubstituteRow],
    old: ClientProtocol,
    native: ClientProtocol,
) -> Result<BlockMappingTable, SubstituteError> {
    let Some(next) = old.get().checked_add(1).map(ClientProtocol::new) else {
        return Err(SubstituteError::InvalidVersionPair { old, native });
    };
    if old >= native {
        return Err(SubstituteError::InvalidVersionPair { old, native });
    }
    let audit = audit_rows(rows);
    if !audit.is_clean() {
        return Err(SubstituteError::Audit(audit));
    }
    build_table_from_audited_rows(rows, old, next)
}

/// [`build_table`] minus the audit, for callers that already ran
/// it (the diff path audits before its coverage check; auditing
/// the same rows again there would repeat every registry lookup
/// for an identical verdict). Callers must have validated
/// `old < native` and the audit; `next` is `old + 1`, the exact
/// version range's exclusive end.
fn build_table_from_audited_rows(
    rows: &[SubstituteRow],
    old: ClientProtocol,
    next: ClientProtocol,
) -> Result<BlockMappingTable, SubstituteError> {
    let rules: Vec<RawRule> = rows
        .iter()
        .map(|row| RawRule {
            source: RawBlockState::bare(row.source),
            match_mode: MatchMode::AnyState,
            target: RawBlockState::bare(row.target),
            kind: MappingKind::Substitute,
            applies_to: ProtocolRange::new(old, Some(next)),
            provenance: row.provenance,
        })
        .collect();
    BlockMappingTable::build(&rules, &[], &[]).map_err(SubstituteError::Mapping)
}

/// The shipped table (currently empty: see [`SHIPPED_ROWS`]).
/// With no rows, old-client resolution falls through to the
/// caller's fallback policy in [`crate::block_mapping`] -- loud
/// refusal by default, never a silent invented substitute.
pub fn shipped_table(
    old: ClientProtocol,
    native: ClientProtocol,
) -> Result<BlockMappingTable, SubstituteError> {
    build_table(SHIPPED_ROWS, old, native)
}

/// Lazy per-version substitute tables: construction builds
/// nothing (no registry parse, no audit, no table); a version's
/// table materializes on the first [`Self::table_for`] call from
/// a client of that version and is cached (`Arc`) for later
/// joins. Native-or-above clients return `Ok(None)` -- identity,
/// zero translation cost -- without touching the cache. Only the
/// validated `old` version (the one real registry in the tree)
/// can materialize; any other below-native version is
/// [`SubstituteError::UnsupportedVersion`], never a table
/// validated against the wrong registry. A failed build is
/// cached too, exactly as in [`LazyDiffSubstituteTable`]: the
/// rows are `'static` and immutable, so retrying could only
/// re-audit the same rows to the same failure on every join.
pub struct LazySubstituteTables {
    rows: &'static [SubstituteRow],
    old: ClientProtocol,
    native: ClientProtocol,
    // Only `old` can materialize (see `table_for`), so one slot
    // suffices.
    built: OnceLock<Result<Arc<BlockMappingTable>, SubstituteError>>,
}

impl LazySubstituteTables {
    #[must_use]
    pub const fn new(
        rows: &'static [SubstituteRow],
        old: ClientProtocol,
        native: ClientProtocol,
    ) -> Self {
        Self {
            rows,
            old,
            native,
            built: OnceLock::new(),
        }
    }

    /// The shipped rows, lazily (currently empty: see
    /// [`SHIPPED_ROWS`]).
    #[must_use]
    pub const fn shipped(old: ClientProtocol, native: ClientProtocol) -> Self {
        Self::new(SHIPPED_ROWS, old, native)
    }

    /// Versions materialized so far, sorted. Empty until a
    /// supported old client actually joins.
    #[must_use]
    pub fn built_versions(&self) -> Vec<ClientProtocol> {
        if matches!(self.built.get(), Some(Ok(_))) {
            vec![self.old]
        } else {
            Vec::new()
        }
    }

    /// Table for a joining `client`, building it on first use
    /// for that version. See the type docs for the native and
    /// unsupported-version cases.
    pub fn table_for(
        &self,
        client: ClientProtocol,
    ) -> Result<Option<Arc<BlockMappingTable>>, SubstituteError> {
        // Pair validation precedes the identity shortcut: with
        // `old >= native` the supported old client itself is
        // `>= native`, so checking identity first would hand it
        // `Ok(None)` (no translation) instead of the
        // `InvalidVersionPair` `build_table` refuses the same
        // caller bug with. One comparison; nothing is built.
        if self.old >= self.native {
            return Err(SubstituteError::InvalidVersionPair {
                old: self.old,
                native: self.native,
            });
        }
        if client >= self.native {
            return Ok(None);
        }
        if client != self.old {
            return Err(SubstituteError::UnsupportedVersion(client));
        }
        // `get_or_init` also serializes racing first joins: the
        // table (or its failure) is built once, not once per racer.
        match self
            .built
            .get_or_init(|| build_table(self.rows, self.old, self.native).map(Arc::new))
        {
            Ok(table) => Ok(Some(Arc::clone(table))),
            Err(error) => Err(error.clone()),
        }
    }
}

/// Sources covered by a row that actually passes [`audit_rows`].
/// A refused row (unknown target, synthetic/missing provenance,
/// duplicate, ...) covers nothing: counting it would drop a block
/// from the owed worklist while no shippable table substitutes it.
fn covered_sources(rows: &[SubstituteRow]) -> HashSet<&'static str> {
    let mut refused = vec![false; rows.len()];
    for &(index, _) in &audit_rows(rows).problems {
        refused[index] = true;
    }
    // `filter_map` reports a zero lower bound, so collecting
    // would grow the set by rehashing; the row count bounds it.
    let mut covered = HashSet::with_capacity(rows.len());
    covered.extend(
        rows.iter()
            .enumerate()
            .filter(|(index, _)| !refused[*index])
            .filter_map(|(_, row)| vanilla_bare_path(row.source)),
    );
    covered
}

/// [`covered_sources`] deferred until the first absent id
/// actually needs it: auditing every row (two registry lookups
/// each) and building the set is wasted work when a native list
/// turns out all-known/foreign/invalid, or a diff added nothing
/// coverable -- and with the shipped empty rows it is never
/// built at all. Same lazy rule as the tables themselves:
/// no old-client work until an old-client question is asked.
struct LazyCovered<'r> {
    rows: &'r [SubstituteRow],
    covered: Option<HashSet<&'static str>>,
}

impl<'r> LazyCovered<'r> {
    fn new(rows: &'r [SubstituteRow]) -> Self {
        Self {
            rows,
            covered: None,
        }
    }

    fn contains(&mut self, bare: &str) -> bool {
        if self.rows.is_empty() {
            return false;
        }
        let rows = self.rows;
        self.covered
            .get_or_insert_with(|| covered_sources(rows))
            .contains(bare)
    }
}

/// Coverage of a native block-id list for the old client: how
/// many ids it already knows, how many absent ids an audited row
/// covers, and how many absent ids are still owed a substitute.
/// Foreign and invalid ids are counted separately and never
/// silently treated as covered. Duplicate ids in the input count
/// once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    pub known: usize,
    pub covered_by_row: usize,
    pub uncovered_absent: usize,
    pub foreign: usize,
    pub invalid: usize,
}

#[must_use]
pub fn coverage<'a>(
    native_ids: impl IntoIterator<Item = &'a str>,
    rows: &[SubstituteRow],
) -> Coverage {
    let mut covered = LazyCovered::new(rows);
    let native_ids = native_ids.into_iter();
    // Every distinct id lands in `seen`, so the iterator's lower
    // bound (exact for slice/array inputs, the common case) is
    // the right capacity up front instead of rehashing as it
    // grows -- capped, so a duplicate-heavy input far larger
    // than any registry does not preallocate for ids that will
    // mostly dedup away.
    let mut seen: HashSet<&'a str> =
        HashSet::with_capacity(native_ids.size_hint().0.min(4096));
    let mut result = Coverage::default();
    for id in native_ids {
        // One borrowed parse serves dedup, classification, and
        // the covered check; bare/namespaced spellings count once.
        let parts = namespaced_parts(id);
        let seen_key = match parts {
            Some(("minecraft", path)) => path,
            _ => id,
        };
        if !seen.insert(seen_key) {
            continue;
        }
        match classify_parts(parts) {
            Classification::KnownToOldClient => result.known += 1,
            Classification::AbsentNeedsSubstitute => {
                if covered.contains(seen_key) {
                    result.covered_by_row += 1;
                } else {
                    result.uncovered_absent += 1;
                }
            }
            Classification::ForeignNamespace => result.foreign += 1,
            Classification::Invalid => result.invalid += 1,
        }
    }
    result
}

/// The substitute worklist: native ids absent from the 1.21.50
/// registry with no audited row covering them, deduplicated and sorted
/// for a deterministic report. This is the exact list an
/// integrator/manual decision must still supply targets for --
/// derived from real registry data, with no target guessed here.
#[must_use]
pub fn uncovered_absent<'a>(
    native_ids: impl IntoIterator<Item = &'a str>,
    rows: &[SubstituteRow],
) -> Vec<&'a str> {
    let mut covered = LazyCovered::new(rows);
    let mut seen: HashSet<&'a str> = HashSet::new();
    let mut owed: Vec<&str> = Vec::new();
    for id in native_ids {
        let parts = namespaced_parts(id);
        if classify_parts(parts) != Classification::AbsentNeedsSubstitute {
            continue;
        }
        // Absent implies a vanilla path; dedup on it so bare and
        // namespaced spellings owe one row, spelled as first seen.
        let Some(("minecraft", path)) = parts else {
            continue;
        };
        if !covered.contains(path) && seen.insert(path) {
            owed.push(id);
        }
    }
    owed.sort_unstable();
    owed
}

/// One block row of a registry table in the
/// `data/block_registry.txt` format, reduced to what a
/// multi-version diff needs: its state keys (resolved through
/// the table's `K|` header, in row order), each key's full
/// header definition, the decoded enumerated state values, how
/// many states the row enumerates, and which of them is the
/// default. The definitions matter as much as the names:
/// enumerated `s` values are indices into the definition's
/// value list and `b`/`i` values encode differently on the
/// wire, so a native table that renames/reorders a value
/// domain or retypes a key changes what every enumerated state
/// means while keeping names and counts identical -- a diff over
/// names alone would call that "unchanged" and ship states the
/// old client decodes wrongly. The values matter too: swapping
/// one enumerated value for another (`age` states `0;1` ->
/// `0;2`), or reordering the enumeration under a fixed
/// `default_index`, keeps keys, definitions, and count
/// identical while changing which states exist (and which one
/// is the bare default), so a count-only diff would owe no
/// `StateUpdate` review for a state the old client never had.
/// Hardness/tool/drop columns stay owned by the root registry;
/// they do not decide old-client sendability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryBlock<'a> {
    pub state_keys: Vec<&'a str>,
    /// Raw `K|` header entry per state key, parallel to
    /// `state_keys` (e.g. `pillar_axis~s~x,y,z`, `age~i`).
    pub state_key_signatures: Vec<&'a str>,
    /// Decoded enumerated states, flat with stride
    /// `state_keys.len()`, in enumeration order (`s` values as
    /// domain indices, `b`/`i` as integers -- the same decoding
    /// duplicate detection uses, so `0` and `00` are one value).
    /// Empty for a stateless row's one implicit state.
    pub state_values: Vec<i64>,
    pub state_count: usize,
    pub default_index: usize,
}

/// A parsed registry table: bare block id -> row, sorted by id.
/// Borrows the source text; parsing the real 1.21.50 table is
/// deferred behind [`old_client_registry`], so an unused
/// multi-version lane still costs nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegistryTable<'a> {
    pub blocks: BTreeMap<&'a str, RegistryBlock<'a>>,
}

/// A registry table that cannot be diffed honestly. Unlike the
/// root loader (which skips malformed rows so the server still
/// starts), a diff must refuse: a silently skipped native block
/// would read as "not added" and ship unsubstituted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistryParseError {
    /// No `K|` state-key header, or a second one.
    KeyHeader,
    /// Row is not the 9-column registry shape (1-based line).
    MalformedRow { line: usize },
    /// Block id is not a bare vanilla path.
    InvalidBlockId { line: usize },
    /// Same block id twice; which row is real is unknowable.
    DuplicateBlock { line: usize },
    /// State-key index outside the `K|` header.
    UnknownStateKeyIndex { line: usize },
    /// Same state key twice on one block.
    DuplicateStateKey { line: usize },
    /// Same enumerated state twice on one block; the duplicate
    /// inflates the state count a diff compares, so it can mask
    /// a state the native table actually dropped.
    DuplicateState { line: usize },
    /// A state value is not encodable for its key: in the real
    /// table format (`src/registry.rs` loader) `s` values are
    /// indices into the `K|` header's value list, `b` values are
    /// 0/1, and `i` values are integers. The root loader silently
    /// defaults anything else (empty string / 0), so accepting it
    /// here would diff a corrupt native table as if it were real.
    InvalidStateValue { line: usize },
    /// A state's value count differs from the key count, or a
    /// keyed block enumerates no states.
    StateArity { line: usize },
    /// Default-state index outside the enumerated states.
    InvalidDefaultIndex { line: usize },
}

impl fmt::Display for RegistryParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KeyHeader => f.write_str("registry table needs exactly one K| header"),
            Self::MalformedRow { line } => write!(f, "registry line {line}: not 9 columns"),
            Self::InvalidBlockId { line } => write!(f, "registry line {line}: invalid block id"),
            Self::DuplicateBlock { line } => write!(f, "registry line {line}: duplicate block"),
            Self::UnknownStateKeyIndex { line } => {
                write!(f, "registry line {line}: state-key index outside K| header")
            }
            Self::DuplicateStateKey { line } => {
                write!(f, "registry line {line}: duplicate state key")
            }
            Self::DuplicateState { line } => {
                write!(f, "registry line {line}: duplicate enumerated state")
            }
            Self::InvalidStateValue { line } => {
                write!(f, "registry line {line}: state value not encodable for its key")
            }
            Self::StateArity { line } => {
                write!(f, "registry line {line}: state values do not match state keys")
            }
            Self::InvalidDefaultIndex { line } => {
                write!(f, "registry line {line}: default state outside enumerated states")
            }
        }
    }
}

impl std::error::Error for RegistryParseError {}

/// `str::parse::<usize>` acceptance (optional `+`, ASCII digits,
/// overflow refused) without the generic parser: this runs per
/// state value of a 15k-state table on the first old-client join.
fn parse_usize_fast(text: &str) -> Option<usize> {
    let digits = text.strip_prefix('+').unwrap_or(text).as_bytes();
    if digits.is_empty() {
        return None;
    }
    let mut value: usize = 0;
    for &byte in digits {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(usize::from(byte - b'0'))?;
    }
    Some(value)
}

/// `str::parse::<i64>` acceptance, same contract as above.
fn parse_i64_fast(text: &str) -> Option<i64> {
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let digits = digits.as_bytes();
    if digits.is_empty() {
        return None;
    }
    // Magnitude cap: |i64::MIN| for negatives, i64::MAX otherwise.
    let limit: u64 = if negative { 1 << 63 } else { i64::MAX as u64 };
    let mut magnitude: u64 = 0;
    for &byte in digits {
        if !byte.is_ascii_digit() {
            return None;
        }
        magnitude = magnitude
            .checked_mul(10)?
            .checked_add(u64::from(byte - b'0'))?;
        if magnitude > limit {
            return None;
        }
    }
    if negative {
        // magnitude == 1<<63 is i64::MIN; smaller negates cleanly.
        i64::try_from(magnitude).map(|value| -value).ok().or(Some(i64::MIN))
    } else {
        i64::try_from(magnitude).ok()
    }
}

/// FNV-1a over one decoded state tuple; exactness of duplicate
/// detection comes from the verification scan against the flat
/// buffer, not from the hash width.
fn hash_state(decoded: &[i64]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &value in decoded {
        hash ^= value as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Parse a registry table in the exact `data/block_registry.txt`
/// format (`K|`/`H|`/`S|` headers plus 9-column block rows).
/// Strict: see [`RegistryParseError`].
pub fn parse_registry_table(text: &str) -> Result<RegistryTable<'_>, RegistryParseError> {
    // (name, type, value-list length for `s` keys, raw header
    // entry) per `K|` entry. The raw entry is the diff signature
    // stored on each block that references the key.
    let mut key_defs: Option<Vec<(&str, &str, usize, &str)>> = None;
    let mut table = RegistryTable::default();
    // Scratch reused across rows: allocating these per keyed
    // block (659 of 1253 rows in the real table) dominated the
    // parse. Capacities grow to the largest row once and are
    // freed with the parse; nothing here outlives it.
    let mut state_key_indices: Vec<usize> = Vec::new();
    let mut flat: Vec<i64> = Vec::new();
    let mut seen_hashes: HashSet<u64> = HashSet::new();
    let mut decoded: Vec<i64> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line_no = index + 1;
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("K|") {
            if key_defs.is_some() {
                return Err(RegistryParseError::KeyHeader);
            }
            let mut defs: Vec<(&str, &str, usize, &str)> = Vec::new();
            for entry in rest.split(';') {
                // Real header shape: `name~b`, `name~i`, or
                // `name~s~value,value,...`. Anything else cannot
                // encode state values, so it cannot be diffed.
                let mut parts = entry.split('~');
                let name = parts.next().unwrap_or("");
                // A repeated key name makes every later reference
                // ambiguous (two definitions, one name a diff
                // compares by), so the header is corrupt.
                if defs.iter().any(|def| def.0 == name) {
                    return Err(RegistryParseError::KeyHeader);
                }
                let def = match (parts.next(), parts.next(), parts.next()) {
                    (Some(kind @ ("b" | "i")), None, None) if !name.is_empty() => {
                        (name, kind, 0, entry)
                    }
                    (Some("s"), Some(values), None) if !name.is_empty() => {
                        // A repeated domain value gives two indices
                        // one meaning: enumerated states differing
                        // only there are the same state counted
                        // twice, masking a dropped state in a diff.
                        let mut domain: Vec<&str> = Vec::new();
                        for value in values.split(',') {
                            if value.is_empty() || domain.contains(&value) {
                                return Err(RegistryParseError::KeyHeader);
                            }
                            domain.push(value);
                        }
                        (name, "s", domain.len(), entry)
                    }
                    _ => return Err(RegistryParseError::KeyHeader),
                };
                defs.push(def);
            }
            key_defs = Some(defs);
            continue;
        }
        if line.starts_with("H|") || line.starts_with("S|") {
            continue;
        }
        // Fixed 9-column shape into a stack array; no per-row Vec.
        let mut fields = [""; 9];
        let mut field_count = 0;
        for field in line.split('|') {
            if field_count == 9 {
                return Err(RegistryParseError::MalformedRow { line: line_no });
            }
            fields[field_count] = field;
            field_count += 1;
        }
        if field_count != 9 {
            return Err(RegistryParseError::MalformedRow { line: line_no });
        }
        let id = fields[0];
        // `:` needs no separate check: it is not a valid path byte.
        // Degenerate segments (`con`, `a//b`, `a.`) are refused
        // too: `classify` calls them Invalid, so accepting one
        // here would put an id in the diff that no substitute row
        // can ever cover.
        if id.is_empty()
            || !Identifier::is_valid_path(id)
            || id.split('/').any(degenerate_segment)
        {
            return Err(RegistryParseError::InvalidBlockId { line: line_no });
        }
        let keys = key_defs
            .as_ref()
            .ok_or(RegistryParseError::KeyHeader)?;
        let key_count = if fields[7].is_empty() {
            0
        } else {
            fields[7].matches(',').count() + 1
        };
        let mut state_keys: Vec<&str> = Vec::with_capacity(key_count);
        let mut state_key_signatures: Vec<&str> = Vec::with_capacity(key_count);
        state_key_indices.clear();
        if !fields[7].is_empty() {
            for raw in fields[7].split(',') {
                let key_index = parse_usize_fast(raw)
                    .ok_or(RegistryParseError::UnknownStateKeyIndex { line: line_no })?;
                let def = keys
                    .get(key_index)
                    .ok_or(RegistryParseError::UnknownStateKeyIndex { line: line_no })?;
                if state_key_indices.contains(&key_index) {
                    return Err(RegistryParseError::DuplicateStateKey { line: line_no });
                }
                state_keys.push(def.0);
                state_key_signatures.push(def.3);
                state_key_indices.push(key_index);
            }
        }
        // A stateless row enumerates one implicit state (the root
        // loader reads its empty state field the same way).
        let (state_count, state_values) = if fields[8].is_empty() {
            if !state_keys.is_empty() {
                return Err(RegistryParseError::StateArity { line: line_no });
            }
            (1, Vec::new())
        } else {
            let arity = state_keys.len();
            // Decoded states in the shared flat scratch buffer
            // (stride = arity), not a Vec per state. Duplicate
            // detection scans the flat buffer directly while the
            // row is small -- 612 of the real table's 659 keyed
            // blocks enumerate at most 32 states, where a fresh
            // HashSet per block cost more than the scan -- and
            // switches to hashed tuples past that, a hash hit
            // verified exactly against the flat buffer so a
            // collision can cost a scan but never a wrong verdict.
            // Decoded values, not spellings: `0` and `00` are the
            // same state to the root loader, so they must collide
            // here too or the duplicate inflates the diffed count.
            const LINEAR_DUP_LIMIT: usize = 32;
            flat.clear();
            let mut count = 0;
            for state in fields[8].split(';') {
                // Arity is judged before any value, as before: a
                // wrong-width state is StateArity even if a value
                // in it is also unencodable.
                if state.matches(',').count() + 1 != arity {
                    return Err(RegistryParseError::StateArity { line: line_no });
                }
                decoded.clear();
                for (raw, &key_index) in state.split(',').zip(&state_key_indices) {
                    let (_, key_type, domain_len, _) = keys[key_index];
                    let value: i64 = match key_type {
                        // Index into the header's value list.
                        "s" => parse_usize_fast(raw)
                            .filter(|value| *value < domain_len)
                            .map(|value| value as i64),
                        "b" => parse_i64_fast(raw).filter(|value| (0..=1).contains(value)),
                        _ => parse_i64_fast(raw)
                            .and_then(|value| i32::try_from(value).ok())
                            .map(i64::from),
                    }
                    .ok_or(RegistryParseError::InvalidStateValue { line: line_no })?;
                    decoded.push(value);
                }
                let duplicate = if count < LINEAR_DUP_LIMIT {
                    flat.chunks_exact(arity).any(|prior| prior == decoded)
                } else {
                    if count == LINEAR_DUP_LIMIT {
                        // First hashed row state: seed the set from
                        // the states the linear scan already cleared
                        // (clearing any previous row's hashes).
                        seen_hashes.clear();
                        for prior in flat.chunks_exact(arity) {
                            seen_hashes.insert(hash_state(prior));
                        }
                    }
                    let hash = hash_state(&decoded);
                    // Insert first: its return value already says
                    // whether the hash was present, so one hash
                    // lookup per state replaces the contains+insert
                    // pair (two SipHash probes over the same u64).
                    // The set ends in the same state either way,
                    // and `flat` does not yet hold this state, so
                    // the exact verification scan is unchanged.
                    let hash_seen = !seen_hashes.insert(hash);
                    hash_seen && flat.chunks_exact(arity).any(|prior| prior == decoded)
                };
                if duplicate {
                    return Err(RegistryParseError::DuplicateState { line: line_no });
                }
                flat.extend_from_slice(&decoded);
                count += 1;
            }
            // The decoded tuples outlive the parse (the diff
            // compares them), so they are cloned out of the
            // reused scratch buffer, whose capacity then serves
            // the next row.
            (count, flat.clone())
        };
        let default_index = parse_usize_fast(fields[5])
            .ok_or(RegistryParseError::InvalidDefaultIndex { line: line_no })?;
        if default_index >= state_count {
            return Err(RegistryParseError::InvalidDefaultIndex { line: line_no });
        }
        let block = RegistryBlock {
            state_keys,
            state_key_signatures,
            state_values,
            state_count,
            default_index,
        };
        if table.blocks.insert(id, block).is_some() {
            return Err(RegistryParseError::DuplicateBlock { line: line_no });
        }
    }
    if key_defs.is_none() {
        return Err(RegistryParseError::KeyHeader);
    }
    Ok(table)
}

/// The real 1.21.50 registry, parsed once on first use. Panics
/// only if the in-tree table stops parsing, which the tests pin
/// (1253 blocks / 15162 states) -- a corrupt shipped table must
/// fail loudly, never diff as empty.
#[must_use]
pub fn old_client_registry() -> &'static RegistryTable<'static> {
    static TABLE: OnceLock<RegistryTable<'static>> = OnceLock::new();
    TABLE.get_or_init(|| {
        parse_registry_table(OLD_REGISTRY_TXT).expect("in-tree 1.21.50 registry parses")
    })
}

/// A shared block whose state shape changed between versions:
/// keys the native row added/removed, both state counts, and
/// both default-state indices. An entry with empty
/// added/removed keys and equal counts is a definition-, value-,
/// or default-only change (a key's type or value domain, key
/// order, the enumerated values or their order, or the default
/// state): the enumerated indices mean something different
/// natively, which is exactly what a name/count diff used to
/// miss. Any entry here owes a `StateUpdate` review in
/// [`crate::block_mapping`] before native states of this block
/// are sent to the old client -- id existence alone (see
/// [`classify`]) does not prove its new states render there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateShapeChange<'a> {
    pub block: &'a str,
    pub added_keys: Vec<&'a str>,
    pub removed_keys: Vec<&'a str>,
    pub old_state_count: usize,
    pub native_state_count: usize,
    pub old_default_index: usize,
    pub native_default_index: usize,
}

/// Exact diff of a native registry table against an old one,
/// derived only from the two tables. `added` is the substitute
/// worklist source; `removed` needs nothing (the old client
/// knowing a block native dropped is harmless); `state_changes`
/// is the `StateUpdate` review list. No target is guessed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegistryDiff<'a> {
    pub added: Vec<&'a str>,
    pub removed: Vec<&'a str>,
    pub common: usize,
    pub state_changes: Vec<StateShapeChange<'a>>,
}

impl<'a> RegistryDiff<'a> {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.state_changes.is_empty()
    }

    /// Added blocks no audited shipped/proposed row covers yet, bare ids
    /// in sorted order -- the exact substitutes still owed.
    #[must_use]
    pub fn substitute_worklist(&self, rows: &[SubstituteRow]) -> Vec<&'a str> {
        let mut covered = LazyCovered::new(rows);
        let mut owed = Vec::new();
        for &id in &self.added {
            // An added id with no vanilla bare path (foreign or
            // invalid; only reachable from a hand-built diff, the
            // parser refuses them) can never be covered by an
            // audited row, so it stays owed -- dropping it would
            // report the worklist empty over an unsubstituted
            // block, the fail-open `build_table_from_diff`'s
            // coverage check already refuses. It also never
            // triggers the row audit: only a coverable id does.
            match vanilla_bare_path(id) {
                Some(bare) if covered.contains(bare) => {}
                _ => owed.push(id),
            }
        }
        owed
    }

    /// Shared blocks owing a `StateUpdate` review, sorted.
    #[must_use]
    pub fn state_update_worklist(&self) -> Vec<&'a str> {
        self.state_changes.iter().map(|c| c.block).collect()
    }
}

/// `(added, removed)` state-key names between two rows, each
/// sorted and unique -- the exact output two `BTreeSet`
/// differences produced, without tree-node allocations per key.
/// A block carries at most 5 state keys in the real table, so
/// sorting two small borrowed copies and merge-walking them is
/// far cheaper than building sets; the sort also keeps a
/// hand-built table with many (or duplicate) keys at
/// `O(n log n)` instead of a quadratic scan.
fn key_differences<'a>(
    native_keys: &[&'a str],
    old_keys: &[&'a str],
) -> (Vec<&'a str>, Vec<&'a str>) {
    let mut native_sorted = native_keys.to_vec();
    native_sorted.sort_unstable();
    native_sorted.dedup();
    let mut old_sorted = old_keys.to_vec();
    old_sorted.sort_unstable();
    old_sorted.dedup();
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut native_iter = native_sorted.into_iter().peekable();
    let mut old_iter = old_sorted.into_iter().peekable();
    loop {
        match (native_iter.peek(), old_iter.peek()) {
            (None, None) => break,
            (Some(_), None) => added.extend(native_iter.by_ref()),
            (None, Some(_)) => removed.extend(old_iter.by_ref()),
            (Some(native_key), Some(old_key)) => match native_key.cmp(old_key) {
                std::cmp::Ordering::Less => {
                    added.push(native_iter.next().expect("peeked"));
                }
                std::cmp::Ordering::Greater => {
                    removed.push(old_iter.next().expect("peeked"));
                }
                std::cmp::Ordering::Equal => {
                    native_iter.next();
                    old_iter.next();
                }
            },
        }
    }
    (added, removed)
}

/// Diff two parsed tables (`native` against `old`). Sorted and
/// deterministic: both maps iterate in id order.
#[must_use]
pub fn diff_tables<'a>(native: &RegistryTable<'a>, old: &RegistryTable<'a>) -> RegistryDiff<'a> {
    // Both maps iterate in id order, so one merge pass replaces a
    // tree lookup per block on each side.
    let mut diff = RegistryDiff::default();
    let mut native_iter = native.blocks.iter().peekable();
    let mut old_iter = old.blocks.iter().peekable();
    loop {
        let native_id = native_iter.peek().map(|(id, _)| *id);
        let old_id = old_iter.peek().map(|(id, _)| *id);
        match (native_id, old_id) {
            (None, None) => break,
            (Some(id), None) => {
                diff.added.push(id);
                native_iter.next();
            }
            (None, Some(id)) => {
                diff.removed.push(id);
                old_iter.next();
            }
            (Some(native_id), Some(old_id)) => match native_id.cmp(old_id) {
                std::cmp::Ordering::Less => {
                    diff.added.push(native_id);
                    native_iter.next();
                }
                std::cmp::Ordering::Greater => {
                    diff.removed.push(old_id);
                    old_iter.next();
                }
                std::cmp::Ordering::Equal => {
                    let (_, native_block) = native_iter.next().expect("peeked");
                    let (_, old_block) = old_iter.next().expect("peeked");
                    diff.common += 1;
                    // Names alone do not decide sameness: the key
                    // definitions (type/value domain/order) decide
                    // what the enumerated indices mean, the values
                    // decide which states exist (a same-count swap
                    // or reorder is still a new/changed state),
                    // and the default index decides the bare state.
                    // Compared once: the branch below reuses it
                    // instead of re-walking both key lists. Cheap
                    // integer fields come before the signature and
                    // (longest) value lists so a count/default
                    // change short-circuits before them.
                    let keys_equal = native_block.state_keys == old_block.state_keys;
                    let shape_changed = !keys_equal
                        || native_block.state_count != old_block.state_count
                        || native_block.default_index != old_block.default_index
                        || native_block.state_key_signatures != old_block.state_key_signatures
                        || native_block.state_values != old_block.state_values;
                    if shape_changed {
                        // Identical key lists need no difference
                        // building: nothing was added or removed
                        // by name.
                        let (added_keys, removed_keys) = if keys_equal {
                            (Vec::new(), Vec::new())
                        } else {
                            key_differences(&native_block.state_keys, &old_block.state_keys)
                        };
                        diff.state_changes.push(StateShapeChange {
                            block: native_id,
                            added_keys,
                            removed_keys,
                            old_state_count: old_block.state_count,
                            native_state_count: native_block.state_count,
                            old_default_index: old_block.default_index,
                            native_default_index: native_block.default_index,
                        });
                    }
                }
            },
        }
    }
    diff
}

/// Diff a native registry table (same format as
/// `data/block_registry.txt`) against the real 1.21.50 table.
/// This is how substitute rows get their provenance
/// (`Origin::GeneratedFromRegistry`): the diff proves a source is absent
/// on the old client; choosing its target remains a manual
/// decision the audit then validates.
pub fn diff_against_old_client<'a>(
    native_text: &'a str,
) -> Result<RegistryDiff<'a>, RegistryParseError>
where
    'static: 'a,
{
    let native = parse_registry_table(native_text)?;
    // The old table is 'static, so it coerces to the native
    // text's lifetime; ids in `removed` may borrow either side.
    let old: &RegistryTable<'a> = old_client_registry();
    Ok(diff_tables(&native, old))
}

/// Build the real substitute table for `old` clients from a
/// native registry table plus manual target decisions.
///
/// The diff decides *which* blocks need substitutes; the
/// decisions only choose targets, and they must cover the
/// diff's `added` set exactly (see
/// [`SubstituteError::DiffCoverage`]). Without that check, wiring
/// a hand-maintained row list next to a generated diff could
/// silently ship an added block with no substitute (the old
/// client then gets a broken/refused block) or keep a stale row
/// for a block native no longer adds. Rows still pass the full
/// [`audit_rows`] validation (target known to the old client,
/// no duplicates, provenance present), and
/// carry [`Origin::ManualDecision`] with the caller's
/// `provenance_reference`, because the target choice is manual
/// even though the source set is generated.
///
/// `native_registry_text` is `'static` (an `include_str!` table,
/// like [`OLD_REGISTRY_TXT`]) so diff ids can be reported in
/// errors without copying. Shared blocks whose state shape
/// changed are *not* handled here: they owe a `StateUpdate`
/// review via [`RegistryDiff::state_update_worklist`], and this
/// table must not be described as covering them.
pub fn build_table_from_diff(
    native_registry_text: &'static str,
    decisions: &[(&'static str, &'static str)],
    provenance_reference: &'static str,
    old: ClientProtocol,
    native: ClientProtocol,
) -> Result<BlockMappingTable, SubstituteError> {
    if old >= native {
        return Err(SubstituteError::InvalidVersionPair { old, native });
    }
    let diff =
        diff_against_old_client(native_registry_text).map_err(SubstituteError::Registry)?;
    let rows: Vec<SubstituteRow> = decisions
        .iter()
        .map(|&(source, target)| SubstituteRow {
            source,
            target,
            provenance: Provenance::new(Origin::ManualDecision, provenance_reference),
        })
        .collect();
    // Audit first: invalid/foreign/known-source/unknown-target
    // rows are data bugs with their own precise problems; the
    // coverage check below only judges well-formed rows against
    // the diff. (A decision for a block the old client already
    // knows is SourceAlreadyKnown here, never "stale".)
    let audit = audit_rows(&rows);
    if !audit.is_clean() {
        return Err(SubstituteError::Audit(audit));
    }
    // As in `covered_sources`: bound the set up front instead
    // of growing it through `filter_map`'s zero lower bound.
    let mut decided: HashSet<&str> = HashSet::with_capacity(rows.len());
    decided.extend(rows.iter().filter_map(|row| vanilla_bare_path(row.source)));
    let uncovered_added: Vec<&'static str> = diff
        .added
        .iter()
        .copied()
        .filter(|id| vanilla_bare_path(id).is_none_or(|bare| !decided.contains(bare)))
        .collect();
    // `diff.added` is sorted bare ids, so staleness is a binary
    // search per decision, not another hash set over the diff.
    let stale_decisions: Vec<&'static str> = rows
        .iter()
        .map(|row| row.source)
        .filter(|source| {
            vanilla_bare_path(source)
                .is_none_or(|bare| diff.added.binary_search(&bare).is_err())
        })
        .collect();
    if !uncovered_added.is_empty() || !stale_decisions.is_empty() {
        return Err(SubstituteError::DiffCoverage {
            uncovered_added,
            stale_decisions,
        });
    }
    // The audit above already passed; `old < native` was checked
    // on entry, so `old + 1` cannot overflow.
    let next = old
        .get()
        .checked_add(1)
        .map(ClientProtocol::new)
        .ok_or(SubstituteError::InvalidVersionPair { old, native })?;
    build_table_from_audited_rows(&rows, old, next)
}

/// Lazy [`build_table_from_diff`]: construction stores inputs
/// only -- no registry parse, diff, or audit -- and the table
/// materializes behind a [`OnceLock`] on the first supported
/// old-client join, then is shared (`Arc`) by later joins.
/// Native-or-above clients return `Ok(None)` (identity) without
/// touching the lock, so a native-only server never pays for
/// multi-version data it does not use; other below-native
/// versions are [`SubstituteError::UnsupportedVersion`], exactly
/// as in [`LazySubstituteTables`]. Inputs are `'static` and
/// immutable, so a failed build is cached too: retrying with the
/// same inputs could only fail identically, and the cached error
/// keeps every old join failing loudly instead of re-parsing.
pub struct LazyDiffSubstituteTable {
    native_registry_text: &'static str,
    decisions: &'static [(&'static str, &'static str)],
    provenance_reference: &'static str,
    old: ClientProtocol,
    native: ClientProtocol,
    built: OnceLock<Result<Arc<BlockMappingTable>, SubstituteError>>,
}

impl LazyDiffSubstituteTable {
    #[must_use]
    pub const fn new(
        native_registry_text: &'static str,
        decisions: &'static [(&'static str, &'static str)],
        provenance_reference: &'static str,
        old: ClientProtocol,
        native: ClientProtocol,
    ) -> Self {
        Self {
            native_registry_text,
            decisions,
            provenance_reference,
            old,
            native,
            built: OnceLock::new(),
        }
    }

    /// Has a supported old client materialized the table yet?
    /// Native and unsupported joins never flip this, and neither
    /// does a failed build: its cached error is not a table
    /// (same rule as `LazySubstituteTables::built_versions`).
    #[must_use]
    pub fn is_built(&self) -> bool {
        matches!(self.built.get(), Some(Ok(_)))
    }

    /// Table for a joining `client`; see the type docs for the
    /// native-identity and unsupported-version cases.
    pub fn table_for(
        &self,
        client: ClientProtocol,
    ) -> Result<Option<Arc<BlockMappingTable>>, SubstituteError> {
        // As in `LazySubstituteTables::table_for`: validate the
        // pair before the identity shortcut, or an `old >= native`
        // caller bug hands the old client identity instead of
        // `build_table_from_diff`'s `InvalidVersionPair`.
        if self.old >= self.native {
            return Err(SubstituteError::InvalidVersionPair {
                old: self.old,
                native: self.native,
            });
        }
        if client >= self.native {
            return Ok(None);
        }
        if client != self.old {
            return Err(SubstituteError::UnsupportedVersion(client));
        }
        match self.built.get_or_init(|| {
            build_table_from_diff(
                self.native_registry_text,
                self.decisions,
                self.provenance_reference,
                self.old,
                self.native,
            )
            .map(Arc::new)
        }) {
            Ok(table) => Ok(Some(Arc::clone(table))),
            Err(error) => Err(error.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_mapping::{BlockState, FallbackPolicy, ResolutionKind};

    // Synthetic protocol numbers only: the real ones are owned by
    // src/config.rs. Block ids below are real tree data: present
    // in / absent from data/block_registry.txt as asserted.
    const OLD: ClientProtocol = ClientProtocol::new(100);
    const NATIVE: ClientProtocol = ClientProtocol::new(200);
    // Test-fixture row only; never in SHIPPED_ROWS. Labeled as a
    // manual decision so the audit path for shippable rows is the
    // one under test.
    const FIXTURE: Provenance = Provenance::new(
        Origin::ManualDecision,
        "mv_block_substitutes test fixture (not shipped)",
    );

    fn row(source: &'static str, target: &'static str) -> SubstituteRow {
        SubstituteRow {
            source,
            target,
            provenance: FIXTURE,
        }
    }

    #[test]
    fn old_registry_is_the_real_1253_sorted_unique_ids() {
        let ids = old_client_block_ids();
        assert_eq!(ids.len(), 1253);
        assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
        // Header rows are not block ids.
        for header in ["K", "H", "S"] {
            assert!(!ids.contains(&header));
        }
        for known in ["air", "stone", "chest", "pale_oak_log", "creaking_heart"] {
            assert!(old_client_knows_block(known), "{known}");
            assert!(old_client_knows_block(&format!("minecraft:{known}")));
        }
    }

    #[test]
    fn old_client_membership_matches_sorted_registry_exactly() {
        // The membership set behind `classify` must agree with
        // the sorted public list on every real id, and refuse
        // every audited absent id plus non-bare spellings (the
        // bare lookup must never silently accept a namespace).
        for id in old_client_block_ids() {
            assert!(old_client_knows_bare(id), "{id}");
            assert_eq!(classify(id), Classification::KnownToOldClient, "{id}");
        }
        for absent in BUNDLE_JAVA_UNCOVERED {
            assert!(!old_client_knows_bare(absent), "{absent}");
        }
        for refused in ["", "K", "minecraft:stone", "velors:stone", "stone:extra"] {
            assert!(!old_client_knows_bare(refused), "{refused:?}");
        }
    }

    #[test]
    fn namespaced_parts_matches_parse_namespaced() {
        // The single-pass borrowed parse must accept exactly what
        // the owned owner accepts, device stems, slash-bearing
        // namespaces, second colons and degenerate segments
        // included; a drift here would misclassify ids (a device
        // stem read as absent-and-substitutable, or a real block
        // read as invalid).
        for id in [
            "minecraft:stone",
            "velors:custom_block",
            "my.mod:dir/item.v2",
            "minecraft:con",
            "minecraft:aux.txt",
            "minecraft:com1",
            "minecraft:com0.txt",
            "minecraft:console",
            "minecraft:clock",
            "Minecraft:Stone",
            "minecraft:",
            ":stone",
            "a/b:stone",
            "con/foo:stone",
            "minecraft:stone:extra",
            "minecraft:..",
            "minecraft:a//b",
            "minecraft:a.",
            "minecraft:CON",
            "",
        ] {
            let parsed = Identifier::parse_namespaced(id);
            assert_eq!(
                namespaced_parts(id),
                parsed
                    .as_ref()
                    .map(|parsed| (parsed.namespace(), parsed.path())),
                "{id:?}"
            );
        }
        // Bare input is the `minecraft:`-prefixed form.
        for id in ["stone", "copper_chest", "con", "aux.txt", "dir/item", "a//b", ""] {
            let parsed = Identifier::parse_namespaced(&format!("minecraft:{id}"));
            assert_eq!(
                namespaced_parts(id),
                parsed
                    .as_ref()
                    .map(|parsed| (parsed.namespace(), parsed.path())),
                "{id:?}"
            );
        }
        // Every real registry id, both spellings.
        for id in old_client_block_ids() {
            assert_eq!(namespaced_parts(id), Some(("minecraft", *id)), "{id}");
            let namespaced = format!("minecraft:{id}");
            assert_eq!(
                namespaced_parts(&namespaced),
                Some(("minecraft", *id)),
                "{namespaced}"
            );
        }
    }

    #[test]
    fn newer_tree_blocks_are_absent_and_need_substitutes() {
        // These ids occur in horizon-world/gameplay code but not
        // in the 1.21.50 registry table.
        for absent in [
            "copper_chest",
            "copper_golem_statue",
            "dried_ghast",
            "shelf",
            "copper_torch",
        ] {
            assert!(!old_client_knows_block(absent), "{absent}");
            assert_eq!(
                classify(&format!("minecraft:{absent}")),
                Classification::AbsentNeedsSubstitute
            );
        }
        assert_eq!(classify("minecraft:stone"), Classification::KnownToOldClient);
        assert_eq!(classify("stone"), Classification::KnownToOldClient);
        assert_eq!(
            classify("velors:custom_block"),
            Classification::ForeignNamespace
        );
        assert_eq!(classify("Minecraft:Stone"), Classification::Invalid);
        assert_eq!(classify(""), Classification::Invalid);
    }

    #[test]
    fn shipped_rows_empty_and_table_refuses_by_default() {
        assert!(SHIPPED_ROWS.is_empty());
        let table = shipped_table(OLD, NATIVE).unwrap();
        assert!(table.is_empty());
        let state = BlockState::bare(
            Identifier::parse_namespaced("minecraft:copper_chest").unwrap(),
        );
        // No invented substitute: old client gets a loud refusal.
        assert_eq!(
            table.resolve(&state, OLD, NATIVE, &FallbackPolicy::Refuse),
            None
        );
        // Native client is identity regardless of the table.
        let native = table
            .resolve(&state, NATIVE, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(native.kind, ResolutionKind::NativeIdentity);
    }

    #[test]
    fn audit_refuses_fabricated_or_wrong_rows() {
        let rows = [
            row("minecraft:copper_chest", "minecraft:chest"), // valid fixture
            row("minecraft:stone", "minecraft:cobblestone"), // source known
            row("minecraft:shelf", "minecraft:copper_chest"), // target unknown
            row("minecraft:dried_ghast", "minecraft:dried_ghast"), // same
            row("minecraft:copper_chest", "minecraft:barrel"), // duplicate
            SubstituteRow {
                source: "minecraft:copper_torch",
                target: "minecraft:torch",
                provenance: Provenance::new(Origin::SyntheticTest, "x"),
            },
            SubstituteRow {
                source: "velors:custom",
                target: "minecraft:stone",
                provenance: Provenance::new(Origin::ManualDecision, "  "),
            },
        ];
        let audit = audit_rows(&rows);
        assert_eq!(audit.valid_rows, 1);
        let problems: Vec<RowProblem> =
            audit.problems.iter().map(|(_, problem)| *problem).collect();
        for expected in [
            RowProblem::SourceAlreadyKnown,
            RowProblem::TargetUnknownToOldClient,
            RowProblem::SourceEqualsTarget,
            RowProblem::DuplicateSource,
            RowProblem::SyntheticProvenance,
            RowProblem::ForeignNamespace,
            RowProblem::MissingProvenance,
        ] {
            assert!(problems.contains(&expected), "{expected:?} in {problems:?}");
        }
        // And building from unaudited rows is refused wholesale.
        assert!(matches!(
            build_table(&rows, OLD, NATIVE),
            Err(SubstituteError::Audit(_))
        ));
    }

    #[test]
    fn valid_row_builds_rule_that_resolves_for_old_client_only() {
        let rows = [row("minecraft:copper_chest", "minecraft:chest")];
        assert!(audit_rows(&rows).is_clean());
        let table = build_table(&rows, OLD, NATIVE).unwrap();
        assert_eq!(table.rule_count(), 1);
        let state = BlockState::bare(
            Identifier::parse_namespaced("minecraft:copper_chest").unwrap(),
        );
        let resolved = table
            .resolve(&state, OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.kind, ResolutionKind::Rule(MappingKind::Substitute));
        assert_eq!(resolved.target.id().path(), "chest");
        assert_eq!(resolved.provenance, Some(FIXTURE));
        // Native client never sees the substitute.
        let native = table
            .resolve(&state, NATIVE, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(native.target.id().path(), "copper_chest");
        // Exact-version scope: rows audited against OLD's registry
        // prove nothing for OLD-1 (target may not exist) or OLD+1
        // (source may already exist), so both refuse loudly.
        for other in [
            ClientProtocol::new(OLD.get() - 1),
            ClientProtocol::new(OLD.get() + 1),
        ] {
            assert_eq!(
                table.resolve(&state, other, NATIVE, &FallbackPolicy::Refuse),
                None,
                "protocol {}",
                other.get()
            );
        }
        // old >= native is a caller bug, refused before any audit.
        assert!(matches!(
            build_table(&rows, NATIVE, NATIVE),
            Err(SubstituteError::InvalidVersionPair { .. })
        ));
    }

    #[test]
    fn lazy_tables_build_only_on_first_old_join() {
        const ROWS: &[SubstituteRow] = &[SubstituteRow {
            source: "minecraft:copper_chest",
            target: "minecraft:chest",
            provenance: FIXTURE,
        }];
        let lazy = LazySubstituteTables::new(ROWS, OLD, NATIVE);
        assert!(lazy.built_versions().is_empty());
        // Native join: identity, nothing materialized.
        assert!(lazy.table_for(NATIVE).unwrap().is_none());
        assert!(lazy.built_versions().is_empty());
        // Below-native version with no real registry: loud, and
        // still nothing built or cached.
        let other = ClientProtocol::new(OLD.get() + 1);
        assert!(matches!(
            lazy.table_for(other),
            Err(SubstituteError::UnsupportedVersion(p)) if p == other
        ));
        assert!(lazy.built_versions().is_empty());
        // First OLD join builds once; second reuses the same Arc.
        let first = lazy.table_for(OLD).unwrap().unwrap();
        assert_eq!(first.rule_count(), 1);
        assert_eq!(lazy.built_versions(), vec![OLD]);
        let second = lazy.table_for(OLD).unwrap().unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        // Shipped lazy set is equally inert until an old join.
        let shipped = LazySubstituteTables::shipped(OLD, NATIVE);
        assert!(shipped.built_versions().is_empty());
        assert!(shipped.table_for(OLD).unwrap().unwrap().is_empty());
    }

    #[test]
    fn coverage_and_worklist_come_from_real_registry() {
        let native_ids = [
            "minecraft:stone",
            "minecraft:copper_chest",
            "minecraft:shelf",
            "minecraft:shelf", // duplicate counts once
            "velors:custom_block",
            "Not Valid",
        ];
        let rows = [row("minecraft:copper_chest", "minecraft:chest")];
        assert_eq!(
            coverage(native_ids, &rows),
            Coverage {
                known: 1,
                covered_by_row: 1,
                uncovered_absent: 1,
                foreign: 1,
                invalid: 1,
            }
        );
        assert_eq!(
            uncovered_absent(native_ids, &rows),
            vec!["minecraft:shelf"]
        );
        // With the shipped (empty) rows everything absent is owed.
        assert_eq!(
            uncovered_absent(native_ids, SHIPPED_ROWS),
            vec!["minecraft:copper_chest", "minecraft:shelf"]
        );
    }

    #[test]
    fn real_old_registry_parses_strictly_and_diffs_empty_against_itself() {
        let table = old_client_registry();
        assert_eq!(table.blocks.len(), 1253);
        assert_eq!(table.blocks.len(), old_client_block_ids().len());
        let states: usize = table.blocks.values().map(|b| b.state_count).sum();
        assert_eq!(states, 15162);
        assert_eq!(table.blocks["acacia_log"].state_keys, vec!["pillar_axis"]);
        assert_eq!(
            table.blocks["acacia_log"].state_key_signatures,
            vec!["pillar_axis~s~x,y,z"]
        );
        assert_eq!(table.blocks["acacia_log"].state_values, vec![0, 1, 2]);
        assert_eq!(table.blocks["acacia_fence"].state_count, 1);
        assert!(table.blocks["acacia_fence"].state_values.is_empty());
        let diff = diff_against_old_client(OLD_REGISTRY_TXT).unwrap();
        assert!(diff.is_empty(), "{diff:?}");
        assert_eq!(diff.common, 1253);
        assert!(diff.substitute_worklist(SHIPPED_ROWS).is_empty());
        assert!(diff.state_update_worklist().is_empty());
    }

    #[test]
    fn registry_diff_reports_added_removed_and_state_shape_changes() {
        // Synthetic fixture tables (not shipped data): the diff
        // mechanics are what is under test, with ids chosen from
        // real tree names so nothing here can be mistaken for a
        // generated native registry.
        let old = parse_registry_table(
            "K|pillar_axis~s~x,y,z;age~i\n\
             stone|0|0|0|1|0|stone||\n\
             acacia_log|0|0|0|1|0|acacia_log|0|0;1;2\n\
             dirt|0|0|0|1|0|dirt||\n",
        )
        .unwrap();
        let native = parse_registry_table(
            "K|pillar_axis~s~x,y,z;age~i\n\
             stone|0|0|0|1|0|stone|1|0;1\n\
             acacia_log|0|0|0|1|0|acacia_log|0|0;1;2\n\
             copper_chest|0|0|0|1|0|copper_chest||\n",
        )
        .unwrap();
        let diff = diff_tables(&native, &old);
        assert_eq!(diff.added, vec!["copper_chest"]);
        assert_eq!(diff.removed, vec!["dirt"]);
        assert_eq!(diff.common, 2);
        assert_eq!(diff.state_update_worklist(), vec!["stone"]);
        let change = &diff.state_changes[0];
        assert_eq!(change.added_keys, vec!["age"]);
        assert!(change.removed_keys.is_empty());
        assert_eq!((change.old_state_count, change.native_state_count), (1, 2));
        // Worklist empties only when a row actually covers it.
        assert_eq!(diff.substitute_worklist(SHIPPED_ROWS), vec!["copper_chest"]);
        let rows = [row("minecraft:copper_chest", "minecraft:chest")];
        assert!(diff.substitute_worklist(&rows).is_empty());
    }

    #[test]
    fn registry_parse_refuses_tables_it_cannot_diff_honestly() {
        for (text, expected) in [
            ("stone|0|0|0|1|0|stone||\n", RegistryParseError::KeyHeader),
            (
                "K|age~i\nK|age~i\nstone|0|0|0|1|0|stone||\n",
                RegistryParseError::KeyHeader,
            ),
            (
                "K|age~i\nstone|0|0\n",
                RegistryParseError::MalformedRow { line: 2 },
            ),
            (
                "K|age~i\nstone|0|0|0|1|0|stone||\nstone|0|0|0|1|0|stone||\n",
                RegistryParseError::DuplicateBlock { line: 3 },
            ),
            (
                "K|age~i\nstone|0|0|0|1|0|stone|7|0\n",
                RegistryParseError::UnknownStateKeyIndex { line: 2 },
            ),
            (
                "K|age~i\nstone|0|0|0|1|0|stone|0,0|0,0\n",
                RegistryParseError::DuplicateStateKey { line: 2 },
            ),
            (
                "K|age~i\nstone|0|0|0|1|0|stone|0|0,1\n",
                RegistryParseError::StateArity { line: 2 },
            ),
            (
                "K|age~i\nstone|0|0|0|1|5|stone||\n",
                RegistryParseError::InvalidDefaultIndex { line: 2 },
            ),
        ] {
            assert_eq!(parse_registry_table(text), Err(expected), "{text:?}");
        }
    }

    #[test]
    fn bare_and_namespaced_spellings_are_one_block_everywhere() {
        // Coverage/worklist dedup across spellings.
        let ids = ["stone", "minecraft:stone", "copper_chest", "minecraft:copper_chest"];
        assert_eq!(
            coverage(ids, SHIPPED_ROWS),
            Coverage { known: 1, covered_by_row: 0, uncovered_absent: 1, foreign: 0, invalid: 0 }
        );
        assert_eq!(uncovered_absent(ids, SHIPPED_ROWS), vec!["copper_chest"]);
        // A bare row is refused by audit (namespaced contract),
        // and its namespaced twin still counts as a duplicate.
        let rows = [
            row("copper_chest", "minecraft:chest"),
            row("minecraft:copper_chest", "minecraft:barrel"),
        ];
        let audit = audit_rows(&rows);
        assert_eq!(audit.valid_rows, 0);
        let problems: Vec<RowProblem> = audit.problems.iter().map(|(_, p)| *p).collect();
        assert!(problems.contains(&RowProblem::InvalidSourceId), "{problems:?}");
        assert!(problems.contains(&RowProblem::DuplicateSource), "{problems:?}");
    }

    #[test]
    fn refused_rows_do_not_cover_the_worklist() {
        // A row the audit refuses substitutes nothing, so its
        // source stays owed: unknown target and synthetic
        // provenance must not read as coverage.
        let rows = [
            row("minecraft:copper_chest", "minecraft:shelf"),
            SubstituteRow {
                source: "minecraft:shelf",
                target: "minecraft:stone",
                provenance: Provenance::new(Origin::SyntheticTest, "x"),
            },
            row("minecraft:dried_ghast", "minecraft:stone"),
        ];
        assert_eq!(audit_rows(&rows).valid_rows, 1);
        let ids = [
            "minecraft:copper_chest",
            "minecraft:shelf",
            "minecraft:dried_ghast",
        ];
        assert_eq!(
            coverage(ids, &rows),
            Coverage {
                known: 0,
                covered_by_row: 1,
                uncovered_absent: 2,
                foreign: 0,
                invalid: 0,
            }
        );
        assert_eq!(
            uncovered_absent(ids, &rows),
            vec!["minecraft:copper_chest", "minecraft:shelf"]
        );
        // Same rule on the registry-diff worklist.
        let old = parse_registry_table("K|age~i\nstone|0|0|0|1|0|stone||\n").unwrap();
        let native = parse_registry_table(
            "K|age~i\n\
             stone|0|0|0|1|0|stone||\n\
             copper_chest|0|0|0|1|0|copper_chest||\n\
             dried_ghast|0|0|0|1|0|dried_ghast||\n",
        )
        .unwrap();
        let diff = diff_tables(&native, &old);
        assert_eq!(diff.substitute_worklist(&rows), vec!["copper_chest"]);
    }

    #[test]
    fn diff_table_requires_exact_coverage_and_builds_lazily() {
        // Fixture native table (not shipped data): stone is shared
        // with the real 1.21.50 registry, copper_chest is the one
        // added block, so the diff owes exactly one decision.
        const NATIVE_TEXT: &str = "K|age~i\n\
             stone|0|0|0|1|0|stone||\n\
             copper_chest|0|0|0|1|0|copper_chest||\n";
        const DECISIONS: &[(&str, &str)] = &[("minecraft:copper_chest", "minecraft:chest")];
        // Missing decision: the added block must not ship uncovered.
        assert_eq!(
            build_table_from_diff(NATIVE_TEXT, &[], "fixture", OLD, NATIVE).err(),
            Some(SubstituteError::DiffCoverage {
                uncovered_added: vec!["copper_chest"],
                stale_decisions: vec![],
            })
        );
        // Stale decision: shelf is absent from 1.21.50 (audit-clean)
        // but this native table did not add it.
        assert_eq!(
            build_table_from_diff(
                NATIVE_TEXT,
                &[
                    ("minecraft:copper_chest", "minecraft:chest"),
                    ("minecraft:shelf", "minecraft:stone"),
                ],
                "fixture",
                OLD,
                NATIVE,
            )
            .err(),
            Some(SubstituteError::DiffCoverage {
                uncovered_added: vec![],
                stale_decisions: vec!["minecraft:shelf"],
            })
        );
        // Unparseable native table: refused, never diffed as empty.
        assert!(matches!(
            build_table_from_diff("not a registry\n", DECISIONS, "fixture", OLD, NATIVE),
            Err(SubstituteError::Registry(_))
        ));
        // Lazy: native identity is zero-cost -- even garbage inputs
        // are never parsed for a native join -- and an unsupported
        // below-native join builds nothing either.
        let garbage =
            LazyDiffSubstituteTable::new("not a registry\n", DECISIONS, "fixture", OLD, NATIVE);
        assert!(garbage.table_for(NATIVE).unwrap().is_none());
        assert!(!garbage.is_built());
        let other = ClientProtocol::new(OLD.get() + 1);
        assert!(matches!(
            garbage.table_for(other),
            Err(SubstituteError::UnsupportedVersion(p)) if p == other
        ));
        assert!(!garbage.is_built());
        // First OLD join builds once from the diff; second reuses it.
        let lazy = LazyDiffSubstituteTable::new(NATIVE_TEXT, DECISIONS, "fixture", OLD, NATIVE);
        assert!(!lazy.is_built());
        let first = lazy.table_for(OLD).unwrap().unwrap();
        assert!(lazy.is_built());
        assert_eq!(first.rule_count(), 1);
        let state = BlockState::bare(
            Identifier::parse_namespaced("minecraft:copper_chest").unwrap(),
        );
        let resolved = first
            .resolve(&state, OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.kind, ResolutionKind::Rule(MappingKind::Substitute));
        assert_eq!(resolved.target.id().path(), "chest");
        assert_eq!(
            resolved.provenance,
            Some(Provenance::new(Origin::ManualDecision, "fixture"))
        );
        let second = lazy.table_for(OLD).unwrap().unwrap();
        assert!(Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn registry_parse_refuses_duplicate_enumerated_states() {
        // A duplicated tuple inflates state_count, the value a
        // diff compares: native "0;0" (one real state, counted
        // twice) would diff clean against an old "0;1" and hide
        // the dropped state. Refuse it like duplicate blocks/keys.
        assert_eq!(
            parse_registry_table(
                "K|pillar_axis~s~x,y,z\n\
                 acacia_log|0|0|0|1|0|acacia_log|0|0;0\n"
            ),
            Err(RegistryParseError::DuplicateState { line: 2 })
        );
        // Distinct states still parse, with their real count.
        let table = parse_registry_table(
            "K|pillar_axis~s~x,y,z\n\
             acacia_log|0|0|0|1|0|acacia_log|0|0;1;2\n",
        )
        .unwrap();
        assert_eq!(table.blocks["acacia_log"].state_count, 3);
        // Same state, different spelling (`00` decodes to index
        // 0 in the root loader): still a duplicate, not two states.
        assert_eq!(
            parse_registry_table(
                "K|pillar_axis~s~x,y,z\n\
                 acacia_log|0|0|0|1|0|acacia_log|0|0;00\n"
            ),
            Err(RegistryParseError::DuplicateState { line: 2 })
        );
    }

    #[test]
    fn registry_parse_refuses_unencodable_state_values() {
        // Real format: `s` values index the K| value list, `b`
        // values are 0/1, `i` values are integers. The root
        // loader silently defaults anything else, so a native
        // table carrying it is corrupt and must not diff clean.
        for text in [
            // String index past the x,y,z value list, and a
            // literal value where an index belongs.
            "K|pillar_axis~s~x,y,z\nacacia_log|0|0|0|1|0|acacia_log|0|3\n",
            "K|pillar_axis~s~x,y,z\nacacia_log|0|0|0|1|0|acacia_log|0|x\n",
            "K|active~b\nstone|0|0|0|1|0|stone|0|2\n",
            "K|age~i\nstone|0|0|0|1|0|stone|0|old\n",
            // Header entries that cannot encode values at all.
            "K|pillar_axis~s\nstone|0|0|0|1|0|stone||\n",
            "K|age~q\nstone|0|0|0|1|0|stone||\n",
        ] {
            let expected = if text.contains("~s\n") || text.contains("~q") {
                RegistryParseError::KeyHeader
            } else {
                RegistryParseError::InvalidStateValue { line: 2 }
            };
            assert_eq!(parse_registry_table(text), Err(expected), "{text:?}");
        }
        // Encodable values of every type still parse.
        let table = parse_registry_table(
            "K|pillar_axis~s~x,y,z;active~b;age~i\n\
             stone|0|0|0|1|0|stone|0,1,2|2,1,15;0,0,0\n",
        )
        .unwrap();
        assert_eq!(table.blocks["stone"].state_count, 2);
    }
    #[test]
    fn bundle_java_uncovered_is_sorted_absent_and_fail_closed() {
        assert_eq!(BUNDLE_JAVA_UNCOVERED.len(), 195);
        let mut sorted = BUNDLE_JAVA_UNCOVERED.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted, BUNDLE_JAVA_UNCOVERED);
        for id in BUNDLE_JAVA_UNCOVERED {
            assert_eq!(classify(id), Classification::AbsentNeedsSubstitute, "{id}");
            assert!(!old_client_knows_block(id), "{id}");
        }
        // No substitute was invented for any of them.
        assert!(SHIPPED_ROWS.is_empty());
        assert_eq!(
            uncovered_absent(BUNDLE_JAVA_UNCOVERED.iter().copied(), SHIPPED_ROWS).len(),
            195
        );
        for plant_body in ["big_dripleaf_stem", "twisting_vines_plant", "weeping_vines_plant"] {
            assert!(BUNDLE_JAVA_UNCOVERED.contains(&plant_body));
        }
    }

    #[test]
    fn classify_edge_spellings_match_namespaced_parse() {
        // Pins the borrowed (zero-allocation) classification
        // against the owned `parse_namespaced` semantics it
        // replaces: degenerate segments and device names are
        // Invalid even under a foreign namespace, an empty
        // namespace/path is Invalid, and a valid foreign id is
        // ForeignNamespace rather than Invalid.
        for invalid in [
            "",
            ":stone",
            "minecraft:",
            "minecraft:con",
            "velors:con",
            "minecraft:a.",
            "minecraft:a//b",
            "minecraft:/stone",
            "stone/",
            "..",
            "Minecraft:Stone",
            "minecraft:stone:extra",
        ] {
            assert_eq!(classify(invalid), Classification::Invalid, "{invalid:?}");
        }
        assert_eq!(classify("velors:stone"), Classification::ForeignNamespace);
        assert_eq!(
            classify("minecraft:..a"),
            Classification::AbsentNeedsSubstitute
        );
        assert_eq!(classify("a/b"), Classification::AbsentNeedsSubstitute);
        // Dedup key equivalence across spellings, foreign kept apart.
        assert_eq!(vanilla_bare_path("stone"), Some("stone"));
        assert_eq!(vanilla_bare_path("minecraft:stone"), Some("stone"));
        assert_eq!(vanilla_bare_path("velors:stone"), None);
        assert_eq!(vanilla_bare_path(":stone"), None);
    }

    #[test]
    fn registry_parse_int_spellings_match_std_parse() {
        // The fast int parsers keep `str::parse` acceptance:
        // leading `+`/zeros and `-0` decode, lone signs and
        // overflow refuse.
        let table = parse_registry_table(
            "K|age~i\nstone|0|0|0|1|+0|stone|0|+1;-0;007\n",
        )
        .unwrap();
        assert_eq!(table.blocks["stone"].state_count, 3);
        for text in [
            "K|age~i\nstone|0|0|0|1|0|stone|0|+\n",
            "K|age~i\nstone|0|0|0|1|0|stone|0|2147483648\n",
            "K|age~i\nstone|0|0|0|1|0|stone|0|-2147483649\n",
            "K|age~i\nstone|0|0|0|1|-1|stone||\n",
        ] {
            assert!(parse_registry_table(text).is_err(), "{text:?}");
        }
        // -0 and 0 are the same decoded state: duplicate.
        assert_eq!(
            parse_registry_table("K|age~i\nstone|0|0|0|1|0|stone|0|-0;0\n"),
            Err(RegistryParseError::DuplicateState { line: 2 })
        );
    }

    #[test]
    fn registry_diff_detects_definition_value_and_default_only_changes() {
        // Same key names, same state count, same enumerated
        // indices -- but the indices mean something else. A
        // name/count diff called every pair below "unchanged"
        // and owed no StateUpdate review.
        for (old_text, native_text) in [
            // Value domain reordered: index 0 was x, is now y.
            (
                "K|pillar_axis~s~x,y,z\nstone|0|0|0|1|0|stone|0|0;1;2\n",
                "K|pillar_axis~s~y,x,z\nstone|0|0|0|1|0|stone|0|0;1;2\n",
            ),
            // Key retyped: int values now encode as booleans.
            (
                "K|age~i\nstone|0|0|0|1|0|stone|0|0;1\n",
                "K|age~b\nstone|0|0|0|1|0|stone|0|0;1\n",
            ),
            // Key order swapped: tuple positions swap meaning.
            (
                "K|age~i;active~b\nstone|0|0|0|1|0|stone|0,1|0,0;1,1\n",
                "K|age~i;active~b\nstone|0|0|0|1|0|stone|1,0|0,0;1,1\n",
            ),
            // Default state moved, everything else identical.
            (
                "K|age~i\nstone|0|0|0|1|0|stone|0|0;1\n",
                "K|age~i\nstone|0|0|0|1|1|stone|0|0;1\n",
            ),
            // Enumerated value swapped at the same count: age=2
            // is a state the old enumeration never had.
            (
                "K|age~i\nstone|0|0|0|1|0|stone|0|0;1\n",
                "K|age~i\nstone|0|0|0|1|0|stone|0|0;2\n",
            ),
            // Enumeration reordered under a fixed default index:
            // the bare default state itself changed value.
            (
                "K|age~i\nstone|0|0|0|1|0|stone|0|0;1\n",
                "K|age~i\nstone|0|0|0|1|0|stone|0|1;0\n",
            ),
        ] {
            let old = parse_registry_table(old_text).unwrap();
            let native = parse_registry_table(native_text).unwrap();
            let diff = diff_tables(&native, &old);
            assert_eq!(diff.state_update_worklist(), vec!["stone"], "{native_text:?}");
            let change = &diff.state_changes[0];
            assert!(change.added_keys.is_empty(), "{change:?}");
            assert!(change.removed_keys.is_empty(), "{change:?}");
            assert_eq!(change.old_state_count, change.native_state_count);
        }
        // The default move is reported, not just flagged.
        let old = parse_registry_table("K|age~i\nstone|0|0|0|1|0|stone|0|0;1\n").unwrap();
        let native = parse_registry_table("K|age~i\nstone|0|0|0|1|1|stone|0|0;1\n").unwrap();
        let change = &diff_tables(&native, &old).state_changes[0];
        assert_eq!((change.old_default_index, change.native_default_index), (0, 1));
    }

    #[test]
    fn registry_parse_refuses_ambiguous_headers_and_degenerate_ids() {
        for text in [
            // One key name, two definitions: references ambiguous.
            "K|age~i;age~b\nstone|0|0|0|1|0|stone|0|0\n",
            // One domain value at two indices: same state twice.
            "K|pillar_axis~s~x,x\nstone|0|0|0|1|0|stone|0|0;1\n",
        ] {
            assert_eq!(
                parse_registry_table(text),
                Err(RegistryParseError::KeyHeader),
                "{text:?}"
            );
        }
        // Ids `classify` calls Invalid must not enter a diff,
        // where no audited row could ever cover them.
        for id in ["con", "a//b", "a.", "/stone", ".."] {
            let text = format!("K|age~i\n{id}|0|0|0|1|0|stone||\n");
            assert_eq!(
                parse_registry_table(&text),
                Err(RegistryParseError::InvalidBlockId { line: 2 }),
                "{id:?}"
            );
        }
    }

    #[test]
    fn substitute_worklist_never_drops_uncoverable_added_ids() {
        // Hand-built diff (the parser refuses these ids): foreign
        // and invalid added ids stay owed instead of vanishing
        // from the worklist while nothing substitutes them.
        let diff = RegistryDiff {
            added: vec!["copper_chest", "velors:custom", "Not Valid"],
            ..RegistryDiff::default()
        };
        let rows = [row("minecraft:copper_chest", "minecraft:chest")];
        assert_eq!(
            diff.substitute_worklist(&rows),
            vec!["velors:custom", "Not Valid"]
        );
    }

    #[test]
    fn lazy_tables_cache_failure_and_large_rows_still_dedup() {
        // Immutable static rows: a failed build fails identically
        // on every join and never reports a built version.
        const BAD: &[SubstituteRow] = &[SubstituteRow {
            source: "minecraft:copper_chest",
            target: "minecraft:shelf",
            provenance: FIXTURE,
        }];
        let lazy = LazySubstituteTables::new(BAD, OLD, NATIVE);
        let first = lazy.table_for(OLD).err();
        assert!(matches!(first, Some(SubstituteError::Audit(_))));
        assert_eq!(lazy.table_for(OLD).err(), first);
        assert!(lazy.built_versions().is_empty());
        // Same rule on the diff path: a cached build failure is
        // not a materialized table, so `is_built` stays false
        // while every old join keeps failing identically.
        let lazy_diff =
            LazyDiffSubstituteTable::new("not a registry\n", &[], "fixture", OLD, NATIVE);
        let first = lazy_diff.table_for(OLD).err();
        assert!(matches!(first, Some(SubstituteError::Registry(_))));
        assert!(!lazy_diff.is_built());
        assert_eq!(lazy_diff.table_for(OLD).err(), first);
        assert!(!lazy_diff.is_built());
        // Past the linear duplicate scan, the hashed path still
        // refuses a repeated state (including one from the
        // linear-scanned prefix) and accepts distinct states.
        let states = (0..40)
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
            .join(";");
        let text = format!("K|age~i\nstone|0|0|0|1|0|stone|0|{states}\n");
        assert_eq!(
            parse_registry_table(&text).unwrap().blocks["stone"].state_count,
            40
        );
        let dup = format!("K|age~i\nstone|0|0|0|1|0|stone|0|{states};0\n");
        assert_eq!(
            parse_registry_table(&dup),
            Err(RegistryParseError::DuplicateState { line: 2 })
        );
    }

    #[test]
    fn registry_diff_key_differences_are_sorted_and_unique() {
        // Row order is not sorted order: added/removed key names
        // must still come out sorted (the old `BTreeSet`
        // difference contract), shared keys in neither list.
        let old = parse_registry_table(
            "K|zeta~i;alpha~i;shared~i\nstone|0|0|0|1|0|stone|0,1,2|0,0,0\n",
        )
        .unwrap();
        let native = parse_registry_table(
            "K|gamma~i;beta~i;shared~i\nstone|0|0|0|1|0|stone|0,1,2|0,0,0\n",
        )
        .unwrap();
        let diff = diff_tables(&native, &old);
        let change = &diff.state_changes[0];
        assert_eq!(change.added_keys, vec!["beta", "gamma"]);
        assert_eq!(change.removed_keys, vec!["alpha", "zeta"]);
        // Duplicate keys (only reachable hand-built; the parser
        // refuses them) collapse to one entry, as set
        // difference did.
        assert_eq!(
            key_differences(&["beta", "beta", "shared"], &["alpha", "alpha", "shared"]),
            (vec!["beta"], vec!["alpha"])
        );
        assert_eq!(key_differences(&[], &["age"]), (Vec::new(), vec!["age"]));
        assert_eq!(key_differences(&["age"], &[]), (vec!["age"], Vec::new()));
    }

    #[test]
    fn coverage_without_absent_ids_never_needs_the_rows() {
        // The covered set is built lazily on the first absent id:
        // an all-known/foreign/invalid list (and an empty diff)
        // must report exactly, rows or no rows, and a list whose
        // absent ids arrive after known ones still resolves
        // coverage from that first absent id on.
        let rows = [row("minecraft:copper_chest", "minecraft:chest")];
        let known_only = ["minecraft:stone", "velors:custom_block", "Not Valid"];
        assert_eq!(
            coverage(known_only, &rows),
            Coverage {
                known: 1,
                covered_by_row: 0,
                uncovered_absent: 0,
                foreign: 1,
                invalid: 1,
            }
        );
        assert!(uncovered_absent(known_only, &rows).is_empty());
        assert!(RegistryDiff::default()
            .substitute_worklist(&rows)
            .is_empty());
        let mixed = [
            "minecraft:stone",
            "minecraft:copper_chest",
            "copper_chest", // duplicate of the covered id, bare spelling
            "minecraft:shelf",
        ];
        assert_eq!(
            coverage(mixed, &rows),
            Coverage {
                known: 1,
                covered_by_row: 1,
                uncovered_absent: 1,
                foreign: 0,
                invalid: 0,
            }
        );
        assert_eq!(uncovered_absent(mixed, &rows), vec!["minecraft:shelf"]);
        // Shipped (empty) rows cover nothing, absent ids included.
        assert_eq!(
            uncovered_absent(mixed, SHIPPED_ROWS),
            vec!["minecraft:copper_chest", "minecraft:shelf"]
        );
    }

    #[test]
    fn large_state_rows_dedup_past_the_hash_threshold_per_block() {
        // Past the linear-scan limit, duplicate detection is the
        // insert-first hash set verified against the flat buffer:
        // a repeat of a post-threshold state (not just a prefix
        // state) is refused, and the hash set is reseeded per
        // block, so a second block enumerating the same states
        // is not a duplicate of the first.
        let states = (0..64)
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
            .join(";");
        let two_blocks = format!(
            "K|age~i\n\
             stone|0|0|0|1|0|stone|0|{states}\n\
             dirt|0|0|0|1|0|dirt|0|{states}\n"
        );
        let table = parse_registry_table(&two_blocks).unwrap();
        assert_eq!(table.blocks["stone"].state_count, 64);
        assert_eq!(table.blocks["dirt"].state_count, 64);
        // Repeat of state 40, first enumerated past the threshold.
        let dup = format!("K|age~i\nstone|0|0|0|1|0|stone|0|{states};40\n");
        assert_eq!(
            parse_registry_table(&dup),
            Err(RegistryParseError::DuplicateState { line: 2 })
        );
    }

    #[test]
    fn lazy_tables_refuse_invalid_version_pair_before_identity() {
        // `old >= native` is the caller bug `build_table` /
        // `build_table_from_diff` refuse with InvalidVersionPair.
        // The lazy identity shortcut (`client >= native`) must
        // not bypass it: the supported old client is itself
        // `>= native` then, and handing it `Ok(None)` would ship
        // it no translation at all instead of failing loudly.
        for (old, native) in [(NATIVE, NATIVE), (ClientProtocol::new(300), NATIVE)] {
            let expected = SubstituteError::InvalidVersionPair { old, native };
            let lazy = LazySubstituteTables::shipped(old, native);
            assert_eq!(lazy.table_for(old).err(), Some(expected.clone()));
            assert_eq!(lazy.table_for(native).err(), Some(expected.clone()));
            assert!(lazy.built_versions().is_empty());
            let lazy_diff =
                LazyDiffSubstituteTable::new("not a registry\n", &[], "fixture", old, native);
            assert_eq!(lazy_diff.table_for(old).err(), Some(expected.clone()));
            assert_eq!(lazy_diff.table_for(native).err(), Some(expected));
            assert!(!lazy_diff.is_built());
        }
        // A valid pair keeps the zero-cost native identity.
        let lazy = LazySubstituteTables::shipped(OLD, NATIVE);
        assert!(lazy.table_for(NATIVE).unwrap().is_none());
        assert!(lazy.built_versions().is_empty());
    }
}
