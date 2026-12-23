//! live48 lane: `minecraft:root_system` (rooted azalea tree)
//! wrapper over vendored Horizon. LIVE in generation
//! (pass8 re-grep 2026-12-16, superseding the pass4-7
//! 0-caller state): production caller is
//! `features::decoration_rooted_azalea_attempts`, which
//! validates the preset JSON before placement draws,
//! calls [`horizon_rooted_azalea_cells`], discards
//! non-[`rooted_azalea_stampable`] outcomes whole, and
//! preflights/converts final cells via
//! [`rooted_azalea_bedrock_name`] /
//! `rooted_azalea_bedrock_cell_property` (unmapped = Err,
//! nothing stamped); worldgen
//! `place_cave_vegetation_attempts` runs it last on the
//! cave-vegetation stream (iterations `Math.Random(1,2)`
//! drawn first, y [-64,256], snap-to-ceiling 64 +
//! lush-caves gate in `scan_rooted_azalea`, snapshot
//! margin 9, outside reads obsidian) and stamps via
//! `stamp_vegetation_attempts`. Placement is the
//! transcribed BDS 1.18.x rule, NOT 1.21.50-verified;
//! config/tag values were bundle-verified in pass13
//! (below), and nothing here is phone-verified.
//! Pass9 (2026-12-16) re-grepped the production
//! caller (`features.rs:7044`
//! `decoration_rooted_azalea_attempts`, called from
//! worldgen `place_cave_vegetation_attempts:4656`,
//! stamped via `stamp_vegetation_attempts`) and
//! tightened this file's Bedrock conversion to the
//! preset's exact output set: name mapping no longer
//! delegates to live48 tree's whole table (stray
//! dirt/grass/bee_nest/vine/snow cells now fail the
//! caller's preflight instead of stamping), and
//! unknown property keys drop instead of passing
//! through to the stamp path. Tag/config blockers
//! below unchanged; no cargo run by this lane.
//! Pass10 (2026-12-16) re-grepped the same caller
//! lines (unchanged: `features.rs:7044`, worldgen
//! call `:4656`, mount `live48/mod.rs:50`) and fixed
//! the below-trunk gap: the shared azalea preset's
//! rule-based below-trunk provider excludes
//! grass/dirt, so the grass cell under the trunk
//! stayed grass and the rooted column never connected
//! to the tree. BDS 1.21.50's in-repo
//! `azalea_tree_feature.json` sets
//! `base_block: [minecraft:dirt_with_roots]` (any
//! may-grow-on block not listed is replaced by it),
//! so this file now rewrites the nested preset's
//! below-trunk provider to a simple `rooted_dirt`
//! provider, fail-closed if the preset shape drifts
//! (`azalea_tree_json`). No RNG draw changes (both
//! providers are draw-free). With below-trunk rooted
//! dirt guaranteed on tree success,
//! [`rooted_azalea_stampable`] now also requires a
//! final `rooted_dirt` cell, so a partial oak-only
//! outcome can never stamp. Tag/config blockers
//! below unchanged; no cargo run by this lane.
//! Pass11 (2026-12-16) re-grepped the caller (now
//! `features.rs:7072` `decoration_rooted_azalea_attempts`,
//! worldgen call `:4683`, mount `live48/mod.rs:50`;
//! wired-partial, not fully live: tag/config below stay
//! unverified) and closed three in-file gaps. (1)
//! `azalea_tree_json` no longer truncates everything
//! after `below_trunk_provider`: the provider object is
//! brace-matched, a duplicate marker or any trailing
//! field after it is preset drift and errors
//! (`replace_below_trunk_provider`). (2)
//! [`rooted_azalea_stampable`] now requires a connected
//! tree — final `rooted_dirt` directly below a final
//! `oak_log`, plus final azalea/flowering leaves — and
//! allowlist-only final cells, so a partial/disconnected
//! outcome or a stray-cell drift outcome is discarded
//! whole instead of stamping a trunk stub or aborting
//! the caller's whole chunk of attempts via its
//! preflight `Err`. (3) New
//! [`rooted_azalea_bedrock_cell_property`] validates
//! property key+value per cell name (only `oak_log`
//! `axis=x|y|z` survives as `pillar_axis`; known
//! Java-only keys drop; anything else is drift) — the
//! key-only conversion passed
//! values through unchecked and kept `axis` on any
//! cell. Integrator patch for (3) is in the final
//! report of this lane; until it lands the caller still
//! uses the key-only conversion. Tag/config blockers
//! below unchanged; no cargo run by this lane.
//! Pass12 (2026-12-16, G4) wired that integrator
//! patch: `features::decoration_rooted_azalea_attempts`
//! now converts via [`rooted_azalea_bedrock_cell_property`]
//! and errors the whole call (stamps nothing) on
//! preset drift; the key-only conversion and its
//! tests' uses are deleted, and the legacy
//! `ROOT_REPLACEABLE` alias is test-only. Tag/config
//! blockers below unchanged; no cargo run by this lane.
//! Pass13 (2026-12-18) checked this file against the
//! locally fetched vanilla bundle (`.local-bundle/`,
//! fetch-at-install data, not redistributed in-repo):
//! `rooted_azalea_tree` configured feature + the
//! `azalea_root_replaceable` / `azalea_grows_on` /
//! `air` tags. Findings: (1) every [`ROOTED_AZALEA`]
//! config number already matches vanilla exactly —
//! the "best-known, unverified" caveat is retired.
//! (2) The 22-name root-replaceable list is exactly
//! the vanilla tag's 39 members minus the 17
//! palette-absent terracotta names (`red_sand` IS a
//! member; the old over-inclusion worry is retired);
//! it stays spelled out because `veg_tags()` still
//! does not bind the tag (shared file, integrator
//! owed), so [`AZALEA_ROOT_REPLACEABLE_TAG_BOUND`]
//! stays `false`. (3) `allowed_tree_position` was
//! the one real divergence: grass-only below, base
//! cell unrestricted. It now emits the vanilla
//! predicate shape — `all_of(any_of(air,
//! replaceable_by_trees), azalea_grows_on below)` —
//! with `air` spelled out (3 names, palette-present),
//! `replaceable_by_trees` as the tag form (bound in
//! `veg_tags()`, answered by `block_matches_tag`),
//! and `azalea_grows_on` spelled out as its
//! 14-name palette subset
//! ([`AZALEA_GROWS_ON_PALETTE_SUBSET`]; vanilla has
//! 32 members, missing here are the 17 terracotta
//! names + `suspicious_sand`, all palette-absent).
//! Trees can now root on dirt/moss/sand/snow-family
//! surfaces as in vanilla, and a solid base cell no
//! longer accepts the tree. No cargo run by this
//! lane; supervisor snapshot must compile/test it,
//! and phone verification is still owed.
//! Pass4 tightened the lush-cave caller contract, made
//! the azalea tag gap explicit in the API, and added
//! tests. Pass5 re-verified the caller grep, the
//! vendored decode ranges / `place` semantics, and the
//! live48-tree Bedrock-name delegation against source,
//! added the bounds/hanging-roots note below, and pinned
//! JSON field order with distinct config values (the
//! preset's repeated 3/0/20 values cannot catch a
//! format-argument swap). Neither lane ran cargo, so
//! the tests are source-only until a supervisor
//! compiles them. Pass6 (2026-12-16) re-audited for
//! fails first — decoder ranges/fields, JSON shape
//! (simulated format substitution parses as JSON:
//! `type` + all 15 fields the decoder requires),
//! palette presence of all 22
//! approximation names + `hanging_roots`, tree
//! `bedrock_name` delegation, outcome/cell field
//! shapes, bounds constants — and found none to fix;
//! it then audited the tag blocker end-to-end (below)
//! and pinned it with an exact-membership assert plus
//! a decode-error test, so binding the real tag later
//! fails that test until this file flips with it.
//! Pass6 also ran no cargo.
//!
//! Vendored source read first:
//! `crates/horizon-world/src/worldgen/root_system.rs`
//! (230 lines, `RootSystemFeature`: nested tree on a
//! rooted-dirt column, hanging roots below the origin).
//! Its `decode` (line 45) and `place` (line 91) are both
//! `pub(crate)`, so `src/` cannot call them directly —
//! grep proof: `grep -n "pub(crate) fn decode\|
//! pub(crate) fn place" crates/horizon-world/src/
//! worldgen/root_system.rs` -> lines 45 and 91. The real
//! public API is the configured-feature dispatcher:
//! `horizon_world::worldgen::feature_graph::
//! FeatureDefinition::from_json_with_blocks` + `place`,
//! whose `"minecraft:root_system"` arm builds
//! `FeatureDefinition::RootSystem(Box<RootSystemFeature>)`
//! and whose `place` reaches `RootSystemFeature::place`
//! with the nested placed-feature placer. That dispatcher
//! is already wrapped, Bedrock-shaped, by
//! `crate::features::horizon_configured_feature_cells`
//! (synthetic vegetation palette registry + name-reading
//! `FeatureWorld`/`PlacementContext` adapter + Bedrock
//! cells out; decoded features cached per thread by
//! JSON). This lane only adds the missing root-system
//! preset beside the existing tree/bamboo/vines presets
//! in `features.rs`: config -> flat configured-feature
//! JSON -> that dispatcher. No placement logic is
//! reimplemented here; column scan, level test, rooted-
//! dirt attempts and hanging-root survival/sturdy checks
//! are Horizon's own.
//!
//! JSON shape is the vendored decoder's, not the current
//! datapack's: flat fields at top level (no `"config"`
//! wrapper), state providers as
//! `{"type":"minecraft:simple","state":{"id":...}}`
//! (the shape every `features.rs` preset emits), and the
//! nested tree as an inline placed feature
//! `{"feature": <azalea tree JSON>, "placement": []}`
//! reusing `features::horizon_tree_feature_json("azalea")`
//! (bending trunk, weighted azalea/flowering leaves,
//! rooted-dirt below-trunk provider) instead of naming
//! the datapack id `minecraft:azalea_tree`, which the
//! dispatcher cannot resolve.
//!
//! Blocked / adapted points, with proof:
//! - The azalea tag is explicit and unbound:
//!   [`AZALEA_ROOT_REPLACEABLE_TAG`] is
//!   `"#minecraft:azalea_root_replaceable"`, and
//!   [`AZALEA_ROOT_REPLACEABLE_TAG_BOUND`] is `false`
//!   because `veg_tags()` in `features.rs` does not bind
//!   that tag (pass4: the only `src/` hits for
//!   `azalea_root_replaceable` are in this file) and no
//!   sourced tag bundle is on disk
//!   (`docs/TAG_DATA_GAP.md`). Emitting the tag form in
//!   `root_replaceable` would therefore fail decode, so
//!   the JSON spells out
//!   [`AZALEA_ROOT_REPLACEABLE_APPROXIMATION`] instead.
//!   That list is a hand-spelled, palette-shaped
//!   approximation (base-stone + `veg_tags` dirt family
//!   incl. `pale_moss_block` + clay/gravel/sand/red_sand
//!   + snow); pass13 bundle-verified it as the vanilla
//!   tag minus terracotta (header), `red_sand`
//!   included. It must never be reported as the
//!   vanilla tag itself. Terracotta variants
//!   are palette-absent and omitted; they convert only
//!   via the adapter's unknown-name-reads-as-stone
//!   fallback (`veg_state_id` in `features.rs`) — which
//!   also means ANY palette-unknown caller block (ore,
//!   structure block, ...) reads as replaceable stone
//!   and can be overwritten with rooted dirt. A future
//!   caller must pre-map its terrain names; do not feed
//!   raw names blindly. When a sourced tag is bound,
//!   delete the approximation and its legacy alias in
//!   the same change; do not keep two definitions.
//!   Pass6 blocker proof, link by link: (1) the only
//!   tag table the dispatcher sees is `veg_tags()`
//!   (`features.rs`, 20 bound tags as of pass7:
//!   leaves, logs, prevents_nearby_leaf_decay,
//!   replaceable_by_trees, replaceable_by_mushrooms,
//!   base_stone_overworld, features_cannot_replace,
//!   geode_invalid_blocks, fire,
//!   beneath_bamboo_podzol_replaceable, dirt, sand,
//!   small_flowers, tall_flowers, saplings,
//!   supports_chorus_plant, supports_chorus_flower,
//!   sculk_replaceable, sculk_replaceable_world_gen,
//!   sculk_growth_inhibitors) —
//!   `azalea_root_replaceable` is not among them, and
//!   the only `src/` hits for that string are in this
//!   file; (2) `veg_bindings` hands that table to
//!   `FeatureBlockBindings::with_tags`, and vendored
//!   `predicate_block_set`
//!   (`crates/horizon-world/src/worldgen/
//!   block_feature.rs:372`) resolves a `"#…"` string
//!   by table lookup, else
//!   `DecodeError::Registry("unknown predicate block
//!   tag …")` — so emitting
//!   [`AZALEA_ROOT_REPLACEABLE_TAG`] today is a decode
//!   error on every attempt, pinned by test
//!   `unbound_azalea_tag_form_fails_decode`; (3) no
//!   sourced bundle exists on disk to bind instead
//!   (`datapacks/` is a README, `data/` is Bedrock
//!   registry/biome/item tables, no tag JSON anywhere
//!   in those trees; `docs/TAG_DATA_GAP.md` records
//!   the lawful sourcing routes and forbids
//!   hand-extending `veg_tags()`). The 22-name
//!   approximation decomposes exactly as the three
//!   bound tags it borrows — `base_stone_overworld`
//!   (6) + `dirt` (10, incl. `pale_moss_block`) +
//!   `sand` (2, incl. the unverified `red_sand`) —
//!   plus hand-added `clay`, `gravel`, `snow_block`,
//!   `powder_snow`; every name exists in the
//!   vegetation palette, so the spelled-out form
//!   decodes. Unblocking needs, in one change across
//!   shared files this lane does not own: a sourced
//!   tag set with provenance (TAG_DATA_GAP §2/§3),
//!   binding it in `veg_tags()` or its replacement,
//!   flipping [`AZALEA_ROOT_REPLACEABLE_TAG_BOUND`],
//!   emitting the tag form, deleting the
//!   approximation + alias, and updating the two
//!   pinning tests — then BDS lush-cave agreement and
//!   EXBY's phone test before anyone calls it vanilla.
//!   Pass7 (2026-12-16) re-audited the blocker after
//!   `veg_tags()` grew 16 -> 20 bound tags (geode + the
//!   three sculk tags): `azalea_root_replaceable` is
//!   still absent, still only hit in this file under
//!   `src/`, and the spelled-out form still decodes.
//!   New temptation, explicitly rejected: the newly
//!   bound `minecraft:sculk_replaceable` (24 names =
//!   this approximation's 22 + `calcite` +
//!   `dripstone_block`, itself a palette subset per its
//!   `features.rs` comment) is a DIFFERENT vanilla tag;
//!   aliasing `root_replaceable` to
//!   `#minecraft:sculk_replaceable` would silently add
//!   two unverified members, still not be the azalea
//!   tag, and must never be done as an unblock shortcut
//!   (pinned in `azalea_tag_is_explicit_unbound_
//!   approximation`). Pass7 also refreshed the stale
//!   mount line numbers above and ran no cargo.
//! - Config numbers are the vanilla
//!   `rooted_azalea_tree` values (required space 3,
//!   root/hanging radius 3, attempts 20/20, column max
//!   height 100, hanging span 2, allowed water 2,
//!   level test off), bundle-verified in pass13.
//!   `allowed_tree_position` is the vanilla predicate
//!   (pass13, header): base cell air or
//!   `replaceable_by_trees`, cell below in
//!   `azalea_grows_on` (spelled palette subset).
//!
//! Lush-cave caller contract: mounting AND caller are
//! DONE (header, pass8); the contract below is what
//! that caller must keep honouring. No Cargo.toml
//! change needed.
//! - One call is ONE configured-feature attempt. This
//!   wrapper owns no lush-cave biome gate, attempt count,
//!   rarity, in-square spread, origin-height
//!   distribution, spacing, or chunk choice, and none
//!   may be invented here. The worldgen placed-feature
//!   owner must supply that policy from a sourced placed
//!   feature / BDS check. In particular, do NOT call
//!   this for every lush-cave floor/ceiling cell in the
//!   existing moss/clay decoration loop.
//! - `origin` is an air cell in the lush cave below the
//!   surface, in the same x/z column as the intended
//!   tree. Horizon scans upward at most
//!   `root_column_max_height` cells (100 in the preset)
//!   for a candidate that is air/replaceable-by-trees
//!   with an `azalea_grows_on` cell below (pass13) and
//!   whose next 3 cells satisfy the space/water
//!   test; if the nested tree rejects, it keeps scanning
//!   upward. Too deep, no grows-on surface, or
//!   obstructed tree space is a normal no-tree outcome,
//!   not an error.
//! - `block` is a consistent snapshot, not a live world
//!   that changes during the call: terrain plus every
//!   prior feature write the caller intends Horizon to
//!   see. It must answer the full origin column (the
//!   adapter derives the WorldSurface heightmap by
//!   scanning it) and the neighbourhood Horizon reads
//!   for the root column, hanging roots, and azalea
//!   canopy, including neighbouring chunks. Unknown or
//!   unloaded cells must not masquerade as air (`None`)
//!   or as an unknown name; if the caller cannot answer
//!   a coordinate semantically, it must defer the
//!   attempt. After stamping, update the snapshot
//!   before the next attempt. Feature order against
//!   moss/clay/cave-vine decoration is the caller's.
//! - Snapshot names are short or `minecraft:`-prefixed
//!   Java/palette names; `None` means true air only.
//!   Pre-map Bedrock spellings (`dirt_with_roots` ->
//!   `rooted_dirt`, `azalea_leaves_flowered` ->
//!   `flowering_azalea_leaves`). Any other unknown name
//!   reads as stone: sturdy and root-replaceable. There
//!   is no safe generic fallback for protected,
//!   structure, ore, or terracotta blocks; map each to a
//!   palette name with the right air/water/sturdy/
//!   replaceable behaviour, or defer the attempt.
//! - `rng` is the caller's placed-feature stream, kept
//!   in attempt order and never rewound. An invalid
//!   config errors before any draw; a valid attempt may
//!   draw nothing (non-air origin / scan finds no tree
//!   position) or many values (tree/root/hanging), so
//!   the caller must not assume a fixed draw count.
//! - On `Err`, stamp nothing. On `Ok`, `placed` is NOT
//!   tree success: vendored `place` returns `Ok(true)`
//!   for every air origin even when no allowed tree
//!   position is found and zero cells are written (only
//!   a non-air origin returns false), and a rejected
//!   nested tree can leave partial cells in the outcome.
//!   Stamp only when [`rooted_azalea_stampable`] is
//!   true; otherwise discard every cell.
//! - Stamp `out.cells` in returned order (later writes
//!   win, as in Horizon), routing cells that cross a
//!   chunk border to their owning chunk; silently
//!   clipping at the origin chunk truncates the tree,
//!   roots, or hanging roots. Preflight every cell with
//!   [`rooted_azalea_bedrock_name`] /
//!   `rooted_azalea_bedrock_cell_property` before stamping
//!   any of them: an unmapped name is a bug to log with
//!   nothing stamped, never stone.
//!   `rooted_dirt` stamps as `minecraft:dirt_with_roots`
//!   and `flowering_azalea_leaves` as
//!   `minecraft:azalea_leaves_flowered`.
//!
//! Caller sketch (policy, snapshot, and stamp routing
//! are the caller's, per the contract above):
//!    ```ignore
//!    let out = crate::live48::root_system::
//!        horizon_rooted_azalea_cells(
//!            (x, cave_y, z), &mut rng,
//!            |x, y, z| snapshot_name(x, y, z))?;
//!    if crate::live48::root_system::
//!        rooted_azalea_stampable(&out) {
//!        stamp_in_order(out.cells) // later wins
//!    }
//!    ```
//!
//! Hanging roots are attempted only when the
//! column+tree succeeded (vendored `place` lines
//! 98-100), so a zero-cell outcome never carries hanging
//! roots either. Bounds: this wrapper uses the plain
//! dispatcher entry, which fixes overworld
//! `min_y=-64, max_y=319, sea_level=63, world_seed=0`
//! (`features.rs` `horizon_configured_feature_cells`);
//! origin and column must lie in that range — a
//! nether/end caller needs a new wrapper over
//! `horizon_configured_feature_cells_in`, not this one.
//!
//! Delete-local: nothing. There is no local
//! root-system equivalent; the live caller (header)
//! already points here. Do NOT delete the azalea
//! tree preset in `features.rs` (this wrapper nests it),
//! the lush-cave floor decoration in `worldgen.rs`
//! (moss/clay/azalea plants are a different feature), or
//! the `rooted_dirt`/`hanging_roots` palette entries in
//! `features.rs` (decode depends on them).

use crate::features::{
    horizon_configured_feature_cells, horizon_tree_feature_json,
    HorizonFeatureOutcome, LegacyRandom,
};

/// Root-system config, field-for-field the vendored
/// decoder's ints (`root_system.rs` decode ranges are
/// enforced by [`horizon_root_system_feature_json`]
/// before any JSON is built, so an invalid config
/// errors without consuming RNG).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootSystemConfig {
    pub required_vertical_space_for_tree: i32,
    pub level_test_distance: i32,
    pub max_level_deviation: i32,
    pub root_radius: i32,
    pub root_placement_attempts: i32,
    pub root_column_max_height: i32,
    pub hanging_root_radius: i32,
    pub hanging_roots_vertical_span: i32,
    pub hanging_root_placement_attempts: i32,
    pub allowed_vertical_water_for_tree: i32,
}

/// Vanilla `rooted_azalea_tree` values, verified
/// field-for-field against the locally fetched bundle
/// in pass13 (module header).
pub const ROOTED_AZALEA: RootSystemConfig = RootSystemConfig {
    required_vertical_space_for_tree: 3,
    level_test_distance: 0,
    max_level_deviation: 0,
    root_radius: 3,
    root_placement_attempts: 20,
    root_column_max_height: 100,
    hanging_root_radius: 3,
    hanging_roots_vertical_span: 2,
    hanging_root_placement_attempts: 20,
    allowed_vertical_water_for_tree: 2,
};

/// The vanilla block tag this feature's
/// `root_replaceable` field names in datapack form.
/// Explicitly NOT bound in the `features.rs` vegetation
/// palette today, so it must not be emitted into the
/// configured-feature JSON (module header /
/// TAG_DATA_GAP).
pub const AZALEA_ROOT_REPLACEABLE_TAG: &str =
    "#minecraft:azalea_root_replaceable";

/// Whether [`AZALEA_ROOT_REPLACEABLE_TAG`] is bound to a
/// sourced member set the dispatcher can decode.
/// `false` until `veg_tags()` (or its replacement)
/// binds the real tag; flipping this without binding
/// the tag makes every rooted-azalea attempt a decode
/// error.
pub const AZALEA_ROOT_REPLACEABLE_TAG_BOUND: bool = false;

/// Spelled-out palette subset of
/// [`AZALEA_ROOT_REPLACEABLE_TAG`]: bundle-verified in
/// pass13 as exactly the vanilla tag's 39 members
/// minus the 17 palette-absent terracotta names — but
/// still NOT the tag itself, and never report it as
/// such (module header / TAG_DATA_GAP). Short names;
/// JSON adds the `minecraft:` prefix and spells the
/// list out because the tag itself is unbound.
pub const AZALEA_ROOT_REPLACEABLE_APPROXIMATION: &[&str] = &[
    // base_stone_overworld
    "stone", "granite", "diorite", "andesite", "tuff",
    "deepslate",
    // dirt family
    "dirt", "grass_block", "podzol", "coarse_dirt",
    "mycelium", "rooted_dirt", "moss_block",
    "pale_moss_block", "mud",
    "muddy_mangrove_roots",
    // lush-ground extras + red sand
    "clay", "gravel", "sand", "red_sand",
    // snow
    "snow_block", "powder_snow",
];

/// Legacy alias for
/// [`AZALEA_ROOT_REPLACEABLE_APPROXIMATION`]. The short
/// name hid that this is an approximation of an unbound
/// tag, not the tag itself; new code must use the
/// explicit name. Delete both when a sourced
/// [`AZALEA_ROOT_REPLACEABLE_TAG`] is bound.
#[cfg(all(test, feature = "g4-tests"))]
pub const ROOT_REPLACEABLE: &[&str] =
    AZALEA_ROOT_REPLACEABLE_APPROXIMATION;

/// Spelled-out palette subset of the vanilla
/// `minecraft:azalea_grows_on` tag, used as the
/// below-cell half of `allowed_tree_position`
/// (pass13, module header). Vanilla tag (32 members)
/// = `substrate_overworld` (dirt/mud/moss/grass
/// families, 10) + `sand` tag (sand, red_sand,
/// suspicious_sand) + `terracotta` tag (17) +
/// snow_block + powder_snow. The 17 terracotta names
/// and `suspicious_sand` are absent from the
/// `features.rs` vegetation palette, so they cannot
/// be named here; a terracotta/suspicious-sand surface
/// reads as stone through the adapter fallback and
/// simply never accepts the tree (fail-closed, unlike
/// root-replaceable's unknown=stone overwrite risk).
/// Delete this list when a sourced tag is bound in
/// `veg_tags()` and emit the tag form instead; do not
/// keep two definitions.
pub const AZALEA_GROWS_ON_PALETTE_SUBSET: &[&str] = &[
    // substrate_overworld: dirt + mud + moss + grass
    "dirt", "coarse_dirt", "rooted_dirt",
    "mud", "muddy_mangrove_roots",
    "moss_block", "pale_moss_block",
    "grass_block", "podzol", "mycelium",
    // sand tag (suspicious_sand palette-absent)
    "sand", "red_sand",
    // snow
    "snow_block", "powder_snow",
];

fn check(name: &str, value: i32, low: i32, high: i32)
    -> Result<(), String>
{
    if (low..=high).contains(&value) {
        Ok(())
    } else {
        Err(format!(
            "invalid root_system {name} {value} (decoder range {low}..={high})"))
    }
}

/// Nested azalea tree JSON with the below-trunk
/// provider harmonized to Bedrock (pass10, header):
/// the shared preset's rule-based provider keeps
/// grass/dirt under the trunk, but BDS's azalea
/// `base_block` replaces it with `dirt_with_roots`,
/// so the provider becomes a simple `rooted_dirt`
/// state. The preset emits `below_trunk_provider`
/// as its last field for azalea (no root placer /
/// ground patch); anything else is preset drift and
/// errors instead of silently keeping the grass.
fn azalea_tree_json() -> Result<String, String> {
    let tree = horizon_tree_feature_json("azalea")
        .ok_or_else(|| "azalea tree preset missing".to_string())?;
    replace_below_trunk_provider(&tree)
}

/// Pure core of [`azalea_tree_json`] (pass11): swap the
/// preset's rule-based below-trunk provider for a simple
/// `rooted_dirt` provider, fail-closed on any shape
/// drift. The provider value is brace-matched (strings
/// and escapes honoured), so a field added after it
/// errors instead of being silently truncated away with
/// the old tail-replacement, and a duplicate
/// `below_trunk_provider` marker errors instead of
/// rewriting only the first.
fn replace_below_trunk_provider(tree: &str)
    -> Result<String, String>
{
    let marker = "\"below_trunk_provider\":";
    let start = tree.find(marker).ok_or_else(|| {
        "azalea preset below_trunk_provider missing".to_string()
    })?;
    if tree[start + marker.len()..].contains(marker) {
        return Err(
            "azalea preset below_trunk_provider duplicated"
                .to_string());
    }
    let value_start = start + marker.len();
    let bytes = tree.as_bytes();
    if bytes.get(value_start) != Some(&b'{') {
        return Err(format!(
            "azalea preset below-trunk shape drifted: {}",
            &tree[start..]));
    }
    // Brace-match the provider object.
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut value_end = None;
    for (i, &b) in bytes.iter().enumerate().skip(value_start) {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    value_end = Some(i + 1);
                    break;
                }
            }
            _ => {}
        }
    }
    let value_end = value_end.ok_or_else(|| {
        "azalea preset below-trunk provider unbalanced"
            .to_string()
    })?;
    let provider = &tree[value_start..value_end];
    // Azalea has no root placer / ground patch, so the
    // provider is the preset's last field: exactly the
    // tree object's closing brace may follow it.
    if &tree[value_end..] != "}"
        || !provider.contains("\"minecraft:rule_based\"")
        || !provider.contains("\"minecraft:rooted_dirt\"")
        || !provider.contains("\"minecraft:grass_block\"")
    {
        return Err(format!(
            "azalea preset below-trunk shape drifted: {}",
            &tree[start..]));
    }
    Ok(format!(
        "{}{marker}{{\"type\":\"minecraft:simple\",\
         \"state\":{{\"id\":\"minecraft:rooted_dirt\"}}}}}}",
        &tree[..start]))
}

/// Configured-feature JSON for one root system nesting
/// the azalea tree preset, in the vendored decoder's
/// flat shape. `root_replaceable` spells out
/// [`AZALEA_ROOT_REPLACEABLE_APPROXIMATION`]; it never
/// emits [`AZALEA_ROOT_REPLACEABLE_TAG`] while
/// [`AZALEA_ROOT_REPLACEABLE_TAG_BOUND`] is `false`.
/// `allowed_tree_position` is the vanilla predicate
/// (pass13): `all_of(any_of(air spelled out,
/// replaceable_by_trees tag form — bound in
/// `veg_tags()`), azalea_grows_on spelled palette
/// subset at offset [0,-1,0])`.
/// Ranges mirror `RootSystemFeature::decode` exactly;
/// out-of-range values error here instead of failing
/// Horizon's decode later.
pub fn horizon_root_system_feature_json(
    cfg: &RootSystemConfig,
) -> Result<String, String> {
    check("required_vertical_space_for_tree",
          cfg.required_vertical_space_for_tree, 1, 64)?;
    check("level_test_distance",
          cfg.level_test_distance, 0, 16)?;
    check("max_level_deviation",
          cfg.max_level_deviation, 0, 64)?;
    check("root_radius", cfg.root_radius, 1, 64)?;
    check("root_placement_attempts",
          cfg.root_placement_attempts, 1, 256)?;
    check("root_column_max_height",
          cfg.root_column_max_height, 1, 4096)?;
    check("hanging_root_radius",
          cfg.hanging_root_radius, 1, 64)?;
    check("hanging_roots_vertical_span",
          cfg.hanging_roots_vertical_span, 1, 16)?;
    check("hanging_root_placement_attempts",
          cfg.hanging_root_placement_attempts, 1, 256)?;
    check("allowed_vertical_water_for_tree",
          cfg.allowed_vertical_water_for_tree, 1, 64)?;
    let tree = azalea_tree_json()?;
    let replaceable: Vec<String> =
        AZALEA_ROOT_REPLACEABLE_APPROXIMATION.iter()
            .map(|n| format!("\"minecraft:{n}\"")).collect();
    let grows_on: Vec<String> =
        AZALEA_GROWS_ON_PALETTE_SUBSET.iter()
            .map(|n| format!("\"minecraft:{n}\"")).collect();
    Ok(format!(
        "{{\"type\":\"minecraft:root_system\",\
         \"feature\":{{\"feature\":{tree},\"placement\":[]}},\
         \"required_vertical_space_for_tree\":{},\
         \"level_test_distance\":{},\
         \"max_level_deviation\":{},\
         \"root_radius\":{},\
         \"root_replaceable\":[{}],\
         \"root_state_provider\":{{\"type\":\"minecraft:simple\",\
         \"state\":{{\"id\":\"minecraft:rooted_dirt\"}}}},\
         \"root_placement_attempts\":{},\
         \"root_column_max_height\":{},\
         \"hanging_root_radius\":{},\
         \"hanging_roots_vertical_span\":{},\
         \"hanging_root_state_provider\":{{\"type\":\"minecraft:simple\",\
         \"state\":{{\"id\":\"minecraft:hanging_roots\"}}}},\
         \"hanging_root_placement_attempts\":{},\
         \"allowed_vertical_water_for_tree\":{},\
         \"allowed_tree_position\":{{\"type\":\"minecraft:all_of\",\
         \"predicates\":[{{\"type\":\"minecraft:any_of\",\
         \"predicates\":[{{\"type\":\"minecraft:matching_blocks\",\
         \"blocks\":[\"minecraft:air\",\"minecraft:cave_air\",\
         \"minecraft:void_air\"]}},\
         {{\"type\":\"minecraft:matching_block_tag\",\
         \"tag\":\"minecraft:replaceable_by_trees\"}}]}},\
         {{\"type\":\"minecraft:matching_blocks\",\
         \"blocks\":[{}],\"offset\":[0,-1,0]}}]}}}}",
        cfg.required_vertical_space_for_tree,
        cfg.level_test_distance,
        cfg.max_level_deviation,
        cfg.root_radius,
        replaceable.join(","),
        cfg.root_placement_attempts,
        cfg.root_column_max_height,
        cfg.hanging_root_radius,
        cfg.hanging_roots_vertical_span,
        cfg.hanging_root_placement_attempts,
        cfg.allowed_vertical_water_for_tree,
        grows_on.join(","),
    ))
}

/// Place ONE root-system attempt (Horizon
/// `RootSystemFeature` via the configured-feature
/// dispatcher) at `origin`, the air cell in the cave
/// the column rises from. The caller owns biome,
/// attempt policy, origin choice, snapshot, RNG stream,
/// and stamping (module header contract); this wrapper
/// invents none of them. `block` answers a consistent
/// snapshot by short or `minecraft:`-prefixed
/// Java/palette name, `None` = true air only; it must
/// answer the full origin column and the surrounding
/// root/canopy neighbourhood, not just an overlay or
/// the origin chunk. Returns Horizon's placed flag
/// (true for any air origin, even with zero cells —
/// header) plus every write in order; stamp only if
/// [`rooted_azalea_stampable`] holds, and stamp nothing
/// on `Err`. LIVE via
/// `features::decoration_rooted_azalea_attempts`.
pub fn horizon_root_system_cells(
    cfg: &RootSystemConfig,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    let json = horizon_root_system_feature_json(cfg)?;
    horizon_configured_feature_cells(&json, origin, rng, block)
}

/// Vanilla rooted-azalea preset (pass13-verified):
/// [`ROOTED_AZALEA`] config, azalea tree on top, root
/// column converted through
/// [`AZALEA_ROOT_REPLACEABLE_APPROXIMATION`] (not the
/// unbound [`AZALEA_ROOT_REPLACEABLE_TAG`]). One lush-
/// cave attempt; caller contract in the module header.
/// LIVE via `features::decoration_rooted_azalea_attempts`
/// <- worldgen `place_cave_vegetation_attempts`.
pub fn horizon_rooted_azalea_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_root_system_cells(&ROOTED_AZALEA, origin, rng, block)
}

/// Whether an outcome may be stamped: Horizon reported
/// placement AND the final cells prove a connected
/// azalea tree actually placed — a final `rooted_dirt`
/// directly below a final `oak_log` (the simple
/// below-trunk provider guarantees rooted dirt under
/// the trunk base on tree success, pass10) plus final
/// azalea/flowering leaves (pass11: a partial tree
/// that wrote below-trunk + one log and then rejected,
/// or a log disconnected from any rooted dirt, is not
/// a tree). Every final non-air cell must also be in
/// the [`rooted_azalea_bedrock_name`] allowlist, so a
/// stray-cell preset-drift outcome is discarded whole
/// here instead of reaching the caller's preflight,
/// whose `Err` aborts its whole chunk of attempts.
/// `placed` alone is true for every air origin,
/// including no-tree scans with zero cells (module
/// header contract).
pub fn rooted_azalea_stampable(
    outcome: &HorizonFeatureOutcome,
) -> bool {
    if !outcome.placed {
        return false;
    }
    let finals = outcome.final_cells();
    let connected = finals.iter().any(|log| {
        log.name == "oak_log"
            && finals.iter().any(|below| {
                below.name == "rooted_dirt"
                    && below.pos
                        == (log.pos.0, log.pos.1 - 1, log.pos.2)
            })
    });
    let leaves = finals.iter().any(|c| {
        matches!(c.name,
                 "azalea_leaves" | "flowering_azalea_leaves")
    });
    let allowlisted = finals.iter().all(|c| {
        matches!(c.name, "air" | "cave_air" | "void_air")
            || rooted_azalea_bedrock_name(c.name).is_some()
    });
    connected && leaves && allowlisted
}

/// Bedrock `minecraft:` name for one root-system output
/// cell's short Java/palette name, or `None` if
/// unmapped. Exact allowlist for THIS preset's output
/// set only (pass9: previously delegated to live48
/// tree's whole table, so a stray `dirt`/`grass_block`/
/// `bee_nest`/`vine`/`snow` cell from a preset drift
/// would pass the caller's preflight and stamp; the
/// nested azalea preset has no decorators, so its only
/// outputs are trunk/leaves/below-trunk `rooted_dirt`,
/// plus this feature's `rooted_dirt` column and
/// `hanging_roots`). `rooted_dirt` ->
/// `minecraft:dirt_with_roots`,
/// `flowering_azalea_leaves` ->
/// `minecraft:azalea_leaves_flowered`. The caller
/// preflights every cell and stamps nothing if any
/// name is `None` — never fall back to stone.
pub fn rooted_azalea_bedrock_name(short: &str) -> Option<&'static str> {
    Some(match short {
        "oak_log" => "minecraft:oak_log",
        "azalea_leaves" => "minecraft:azalea_leaves",
        "flowering_azalea_leaves" =>
            "minecraft:azalea_leaves_flowered",
        "rooted_dirt" => "minecraft:dirt_with_roots",
        "hanging_roots" => "minecraft:hanging_roots",
        _ => return None,
    })
}

/// Value- and cell-aware Bedrock property conversion
/// (pass11; the key-only conversion it superseded
/// was deleted in pass12 when the caller wired
/// this one): `Some(Some((key, value)))` keeps the renamed
/// state, `Some(None)` drops a known Java-only state,
/// and `None` is preset drift — the caller must error
/// / stamp nothing for that outcome, never pass the
/// pair through. Only `oak_log` `axis=x|y|z` survives
/// (as `pillar_axis`); leaf `distance`/`persistent`/
/// `waterlogged` and hanging-roots `waterlogged` drop;
/// `axis` on a non-log, an out-of-range axis value, a
/// property on `rooted_dirt`, or any other key/cell
/// combination is drift. The key-only conversion kept
/// `axis` on any cell and never checked its value, so
/// a drifted `axis=up` would stamp as a bogus
/// `pillar_axis` state.
pub fn rooted_azalea_bedrock_cell_property(
    cell_name: &str,
    key: &'static str,
    value: &'static str,
) -> Option<Option<(&'static str, &'static str)>> {
    match (cell_name, key) {
        ("oak_log", "axis") => match value {
            "x" | "y" | "z" =>
                Some(Some(("pillar_axis", value))),
            _ => None,
        },
        ("azalea_leaves" | "flowering_azalea_leaves",
         "distance" | "persistent" | "waterlogged") =>
            Some(None),
        ("hanging_roots", "waterlogged") => Some(None),
        _ => None,
    }
}

#[cfg(all(test, feature = "g4-tests"))]
mod tests {
    use super::*;

    /// Cave air below y=40, stone column 40..=62, grass
    /// surface at 63, air above: the column Horizon
    /// scans up from the origin to the grass.
    fn cave_under_grass(_x: i32, y: i32, _z: i32)
        -> Option<&'static str>
    {
        if y < 40 {
            None
        } else if y < 63 {
            Some("stone")
        } else if y == 63 {
            Some("grass_block")
        } else {
            None
        }
    }

    #[test]
    fn json_is_flat_decoder_shape_with_nested_azalea() {
        let json = horizon_root_system_feature_json(&ROOTED_AZALEA)
            .expect("vanilla config valid");
        assert!(json.starts_with(
            "{\"type\":\"minecraft:root_system\""), "{json}");
        // No datapack "config" wrapper, no unbound tag,
        // no unresolvable placed-feature id.
        assert!(!json.contains("\"config\""), "{json}");
        assert!(!json.contains(AZALEA_ROOT_REPLACEABLE_TAG),
                "{json}");
        assert!(!json.contains("azalea_root_replaceable"), "{json}");
        assert!(!json.contains("\"minecraft:azalea_tree\""), "{json}");
        // Pass10: below-trunk is simple rooted_dirt
        // (BDS base_block), never the preset's
        // grass-keeping rule-based provider.
        assert!(json.contains(
            "\"below_trunk_provider\":{\"type\":\
             \"minecraft:simple\",\"state\":{\"id\":\
             \"minecraft:rooted_dirt\"}}"), "{json}");
        assert!(!json.contains("rule_based"), "{json}");
        assert!(json.contains("\"root_state_provider\""), "{json}");
        assert!(json.contains("minecraft:rooted_dirt"), "{json}");
        assert!(json.contains("minecraft:hanging_roots"), "{json}");
        assert!(json.contains("flowering_azalea_leaves"), "{json}");
        for name in AZALEA_ROOT_REPLACEABLE_APPROXIMATION {
            assert!(json.contains(&format!("\"minecraft:{name}\"")),
                    "{name} missing from {json}");
        }
    }

    #[test]
    fn invalid_config_errors_without_rng() {
        let mut rng = LegacyRandom::new(5);
        for bad in [
            RootSystemConfig {
                required_vertical_space_for_tree: 0,
                ..ROOTED_AZALEA },
            RootSystemConfig {
                root_radius: 65, ..ROOTED_AZALEA },
            RootSystemConfig {
                hanging_roots_vertical_span: 0,
                ..ROOTED_AZALEA },
            RootSystemConfig {
                root_column_max_height: 4097,
                ..ROOTED_AZALEA },
            RootSystemConfig {
                level_test_distance: 17, ..ROOTED_AZALEA },
        ] {
            assert!(horizon_root_system_cells(
                &bad, (8, 39, 8), &mut rng, cave_under_grass)
                .is_err(), "{bad:?}");
        }
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn rooted_azalea_places_column_tree_and_hanging_roots() {
        let mut rng = LegacyRandom::new(42);
        let out = horizon_rooted_azalea_cells(
            (8, 39, 8), &mut rng, cave_under_grass)
            .expect("root system decodes and places");
        assert!(out.placed, "{out:?}");
        assert!(rooted_azalea_stampable(&out), "{out:?}");
        // Rooted-dirt column through the stone, below the
        // grass surface.
        assert!(out.count("rooted_dirt") >= 10, "{out:?}");
        assert!(out.final_cells().iter()
            .filter(|c| c.name == "rooted_dirt")
            .all(|c| c.pos.1 < 64
                 && (c.pos.0 - 8).abs() <= 2
                 && (c.pos.2 - 8).abs() <= 2), "{out:?}");
        // Below-trunk grass converted to rooted dirt
        // (pass10), connecting column to trunk.
        assert!(out.final_cells().iter().any(|c|
            c.name == "rooted_dirt" && c.pos == (8, 63, 8)),
            "{out:?}");
        // Azalea tree on the surface: oak trunk + azalea
        // (or flowering) leaves above y=63.
        assert!(out.count("oak_log") >= 3, "{out:?}");
        assert!(out.count("azalea_leaves")
                + out.count("flowering_azalea_leaves") >= 10,
                "{out:?}");
        assert!(out.final_cells().iter()
            .filter(|c| c.name == "oak_log")
            .all(|c| c.pos.1 >= 64), "{out:?}");
        // Hanging roots near the cave origin, under a
        // sturdy block (rooted dirt / stone column base).
        assert!(out.count("hanging_roots") >= 1, "{out:?}");
        assert!(out.final_cells().iter()
            .filter(|c| c.name == "hanging_roots")
            .all(|c| (c.pos.1 - 39).abs() <= 1), "{out:?}");
        // Deterministic per stream, like the tree preset.
        let mut again_rng = LegacyRandom::new(42);
        let again = horizon_rooted_azalea_cells(
            (8, 39, 8), &mut again_rng, cave_under_grass)
            .expect("second run");
        assert_eq!(out.cells, again.cells);
        assert_eq!(rng.next_long(), again_rng.next_long());
    }

    #[test]
    fn placed_flag_is_not_tree_success() {
        // Origin inside stone: Horizon returns placed =
        // false before any write.
        let mut rng = LegacyRandom::new(1);
        let out = horizon_rooted_azalea_cells(
            (8, 50, 8), &mut rng, cave_under_grass)
            .expect("decode ok");
        assert!(!out.placed && out.cells.is_empty(), "{out:?}");
        assert!(!rooted_azalea_stampable(&out), "{out:?}");
        // Stone surface (no grass for the tree position):
        // column scan finds no allowed position, yet
        // vendored `place` still returns Ok(true) for the
        // air origin with zero writes — `placed` alone
        // must never be read as "tree placed" (header).
        let stone_surface = |_x: i32, y: i32, _z: i32| {
            if y < 40 {
                None
            } else if y <= 63 {
                Some("stone")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(1);
        let out = horizon_rooted_azalea_cells(
            (8, 39, 8), &mut rng, stone_surface)
            .expect("decode ok");
        assert!(out.placed, "{out:?}");
        assert!(out.cells.is_empty(), "{out:?}");
        assert_eq!(out.count("oak_log"), 0, "{out:?}");
        assert!(!rooted_azalea_stampable(&out), "{out:?}");
    }

    #[test]
    fn allowed_tree_position_is_vanilla_predicate() {
        // Pass13: grows-on subset is exactly pinned —
        // vanilla azalea_grows_on (32) minus palette-
        // absent terracotta (17) + suspicious_sand.
        assert_eq!(AZALEA_GROWS_ON_PALETTE_SUBSET.len(), 14);
        assert!(!AZALEA_GROWS_ON_PALETTE_SUBSET.iter()
            .any(|n| n.contains("terracotta")
                 || *n == "suspicious_sand"));
        let json = horizon_root_system_feature_json(&ROOTED_AZALEA)
            .expect("vanilla config valid");
        // Tag form only for the bound replaceable tag;
        // unbound azalea tags never emitted.
        assert!(json.contains(
            "\"tag\":\"minecraft:replaceable_by_trees\""),
            "{json}");
        assert!(!json.contains("azalea_grows_on"), "{json}");
        assert!(!json.contains("#minecraft:"), "{json}");

        // Non-grass grows-on surface (dirt at 63): the
        // old grass-only predicate rejected this; the
        // vanilla predicate roots the tree on it and
        // below-trunk converts it to rooted dirt.
        let cave_under_dirt = |_x: i32, y: i32, _z: i32| {
            if y < 40 {
                None
            } else if y < 63 {
                Some("stone")
            } else if y == 63 {
                Some("dirt")
            } else {
                None
            }
        };
        let out = horizon_rooted_azalea_cells(
            (8, 39, 8), &mut LegacyRandom::new(42),
            cave_under_dirt).expect("decode ok");
        assert!(rooted_azalea_stampable(&out), "{out:?}");
        assert!(out.final_cells().iter().any(|c|
            c.name == "rooted_dirt" && c.pos == (8, 63, 8)),
            "{out:?}");
        assert!(out.count("oak_log") >= 3, "{out:?}");

        // Solid base cell over grass (stone at 64): the
        // old predicate accepted it (below=grass) and
        // the trunk overwrote the stone; vanilla
        // requires air/replaceable at the base, and no
        // higher candidate has a grows-on cell below,
        // so this is a zero-cell no-tree outcome.
        let blocked_base = |_x: i32, y: i32, _z: i32| {
            if y < 40 {
                None
            } else if y < 63 {
                Some("stone")
            } else if y == 63 {
                Some("grass_block")
            } else if y == 64 {
                Some("stone")
            } else {
                None
            }
        };
        let out = horizon_rooted_azalea_cells(
            (8, 39, 8), &mut LegacyRandom::new(42),
            blocked_base).expect("decode ok");
        assert!(out.placed, "{out:?}");
        assert!(out.cells.is_empty(), "{out:?}");
        assert!(!rooted_azalea_stampable(&out), "{out:?}");

        // Replaceable base cell (short_grass at 64 over
        // grass) still accepts, via the bound
        // replaceable_by_trees tag.
        let replaceable_base = |_x: i32, y: i32, _z: i32| {
            if y < 40 {
                None
            } else if y < 63 {
                Some("stone")
            } else if y == 63 {
                Some("grass_block")
            } else if y == 64 {
                Some("short_grass")
            } else {
                None
            }
        };
        let out = horizon_rooted_azalea_cells(
            (8, 39, 8), &mut LegacyRandom::new(42),
            replaceable_base).expect("decode ok");
        assert!(rooted_azalea_stampable(&out), "{out:?}");
        assert!(out.count("oak_log") >= 3, "{out:?}");
    }

    #[test]
    fn azalea_tag_is_explicit_unbound_approximation() {
        // The tag identity and its unbound status are API,
        // not just header prose: flipping BOUND without
        // binding a sourced tag in features.rs breaks
        // decode, and the approximation must never be
        // renamed/reported as the tag itself.
        assert_eq!(AZALEA_ROOT_REPLACEABLE_TAG,
                   "#minecraft:azalea_root_replaceable");
        assert!(!AZALEA_ROOT_REPLACEABLE_TAG_BOUND);
        assert_eq!(ROOT_REPLACEABLE,
                   AZALEA_ROOT_REPLACEABLE_APPROXIMATION);
        // Exact pin: any membership change is a deliberate
        // edit here + header, never a silent "tag update".
        // Decomposition (header): base_stone_overworld (6)
        // + dirt (10) + sand (2) + clay/gravel/snow (4).
        assert_eq!(
            AZALEA_ROOT_REPLACEABLE_APPROXIMATION.len(), 22);
        assert_eq!(
            AZALEA_ROOT_REPLACEABLE_APPROXIMATION,
            [
                "stone", "granite", "diorite", "andesite",
                "tuff", "deepslate",
                "dirt", "grass_block", "podzol",
                "coarse_dirt", "mycelium", "rooted_dirt",
                "moss_block", "pale_moss_block", "mud",
                "muddy_mangrove_roots",
                "clay", "gravel", "sand", "red_sand",
                "snow_block", "powder_snow",
            ].as_slice());
        let mut sorted =
            AZALEA_ROOT_REPLACEABLE_APPROXIMATION.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(),
                   AZALEA_ROOT_REPLACEABLE_APPROXIMATION.len(),
                   "duplicate in \
                    {AZALEA_ROOT_REPLACEABLE_APPROXIMATION:?}");
        // Dirt family matches veg_tags() minecraft:dirt,
        // incl. pale_moss_block.
        assert!(AZALEA_ROOT_REPLACEABLE_APPROXIMATION
            .contains(&"pale_moss_block"));
        // Palette-absent terracotta stays out (converts
        // only via unknown=stone; header warns that also
        // endangers any other unknown caller block).
        assert!(!AZALEA_ROOT_REPLACEABLE_APPROXIMATION.iter()
            .any(|n| n.contains("terracotta")));
        let json = horizon_root_system_feature_json(&ROOTED_AZALEA)
            .expect("vanilla config valid");
        assert!(!json.contains(AZALEA_ROOT_REPLACEABLE_TAG),
                "unbound tag emitted: {json}");
        assert!(!json.contains("#minecraft:"),
                "no tag form: {json}");
        // Pass7: sculk_replaceable is bound now and is
        // this list + calcite/dripstone_block, but it is
        // a different tag — never alias root_replaceable
        // to it as an unblock shortcut (header).
        assert!(!json.contains("sculk_replaceable"),
                "sculk tag aliased: {json}");
        for extra in ["calcite", "dripstone_block"] {
            assert!(!AZALEA_ROOT_REPLACEABLE_APPROXIMATION
                .contains(&extra),
                "{extra} crept in from sculk_replaceable");
        }
        let start = json.find("\"root_replaceable\":[")
            .expect("root_replaceable array") + 20;
        let end = json[start..].find(']').expect("array end")
            + start;
        assert_eq!(json[start..end].matches("minecraft:")
            .count(),
            AZALEA_ROOT_REPLACEABLE_APPROXIMATION.len(),
            "{json}");
    }

    #[test]
    fn unbound_azalea_tag_form_fails_decode() {
        // Blocker pin (header, pass6): the datapack tag
        // form cannot be emitted while veg_tags() does
        // not bind azalea_root_replaceable — vendored
        // predicate_block_set errors "unknown predicate
        // block tag …". If a sourced tag is ever bound
        // in features.rs, this test fails on purpose:
        // flip AZALEA_ROOT_REPLACEABLE_TAG_BOUND, emit
        // the tag, and delete the approximation + alias
        // in that same change; never keep two definitions.
        let json = horizon_root_system_feature_json(&ROOTED_AZALEA)
            .expect("vanilla config valid");
        let start = json.find("\"root_replaceable\":[")
            .expect("root_replaceable array");
        let end = json[start..].find(']').expect("array end")
            + start;
        let tagged = format!(
            "{}\"root_replaceable\":\"{}\"{}",
            &json[..start],
            AZALEA_ROOT_REPLACEABLE_TAG,
            &json[end + 1..]);
        let err = horizon_configured_feature_cells(
            &tagged, (8, 39, 8), &mut LegacyRandom::new(1),
            cave_under_grass)
            .expect_err("unbound tag form must fail decode");
        assert!(err.contains("unknown predicate block tag"),
                "{err}");
        assert!(err.contains("azalea_root_replaceable"),
                "{err}");
    }

    #[test]
    fn rooted_azalea_preset_and_stamp_contract_are_pinned() {
        // Preset numbers are bundle-verified vanilla
        // (pass13, header); pin them so a drift is a
        // deliberate edit, not a silent caller change.
        assert_eq!(ROOTED_AZALEA, RootSystemConfig {
            required_vertical_space_for_tree: 3,
            level_test_distance: 0,
            max_level_deviation: 0,
            root_radius: 3,
            root_placement_attempts: 20,
            root_column_max_height: 100,
            hanging_root_radius: 3,
            hanging_roots_vertical_span: 2,
            hanging_root_placement_attempts: 20,
            allowed_vertical_water_for_tree: 2,
        });
        let json = horizon_root_system_feature_json(&ROOTED_AZALEA)
            .expect("vanilla config valid");
        for field in [
            "\"required_vertical_space_for_tree\":3",
            "\"level_test_distance\":0",
            "\"max_level_deviation\":0",
            "\"root_radius\":3",
            "\"root_placement_attempts\":20",
            "\"root_column_max_height\":100",
            "\"hanging_root_radius\":3",
            "\"hanging_roots_vertical_span\":2",
            "\"hanging_root_placement_attempts\":20",
            "\"allowed_vertical_water_for_tree\":2",
            // Pass13 vanilla predicate shape: base cell
            // air/replaceable_by_trees, grows-on below.
            "\"allowed_tree_position\":{\"type\":\
             \"minecraft:all_of\",\"predicates\":[{\"type\":\
             \"minecraft:any_of\",\"predicates\":[{\"type\":\
             \"minecraft:matching_blocks\",\"blocks\":\
             [\"minecraft:air\",\"minecraft:cave_air\",\
             \"minecraft:void_air\"]},{\"type\":\
             \"minecraft:matching_block_tag\",\"tag\":\
             \"minecraft:replaceable_by_trees\"}]},\
             {\"type\":\"minecraft:matching_blocks\",\
             \"blocks\":[\"minecraft:dirt\",\
             \"minecraft:coarse_dirt\",\
             \"minecraft:rooted_dirt\",\"minecraft:mud\",\
             \"minecraft:muddy_mangrove_roots\",\
             \"minecraft:moss_block\",\
             \"minecraft:pale_moss_block\",\
             \"minecraft:grass_block\",\"minecraft:podzol\",\
             \"minecraft:mycelium\",\"minecraft:sand\",\
             \"minecraft:red_sand\",\
             \"minecraft:snow_block\",\
             \"minecraft:powder_snow\"],\
             \"offset\":[0,-1,0]}]}",
        ] {
            assert!(json.contains(field), "{field} in {json}");
        }

        // Stampability is final-cell based: placed alone,
        // root/hanging cells alone, and an oak log later
        // overwritten are all discard-whole outcomes.
        use crate::features::HorizonPlacedCell;
        let cell = |name: &'static str| HorizonPlacedCell {
            pos: (8, 64, 8), name, properties: Vec::new(),
        };
        let outcome = |placed: bool,
                       cells: Vec<HorizonPlacedCell>| {
            HorizonFeatureOutcome { placed, cells }
        };
        assert!(!rooted_azalea_stampable(
            &outcome(true, Vec::new())));
        assert!(!rooted_azalea_stampable(&outcome(true, vec![
            cell("rooted_dirt"), cell("hanging_roots"),
        ])));
        assert!(!rooted_azalea_stampable(
            &outcome(false, vec![cell("oak_log")])));
        assert!(!rooted_azalea_stampable(&outcome(true, vec![
            cell("oak_log"), cell("rooted_dirt"),
        ])));
        // Pass10: oak alone (partial tree, no rooted
        // dirt) never stamps. Pass11: rooted dirt +
        // log without leaves (partial tree) and leaves
        // + log with the rooted dirt NOT directly below
        // the log (disconnected) never stamp either;
        // below-trunk rooted dirt + log + leaves does.
        assert!(!rooted_azalea_stampable(&outcome(true, vec![
            cell("oak_log"),
        ])));
        let below = HorizonPlacedCell {
            pos: (8, 63, 8), name: "rooted_dirt",
            properties: Vec::new(),
        };
        let leaves = HorizonPlacedCell {
            pos: (8, 67, 8), name: "azalea_leaves",
            properties: Vec::new(),
        };
        assert!(!rooted_azalea_stampable(&outcome(true, vec![
            below.clone(), cell("oak_log"),
        ])));
        let stray_dirt = HorizonPlacedCell {
            pos: (9, 63, 8), name: "rooted_dirt",
            properties: Vec::new(),
        };
        assert!(!rooted_azalea_stampable(&outcome(true, vec![
            stray_dirt, cell("oak_log"), leaves.clone(),
        ])));
        assert!(rooted_azalea_stampable(&outcome(true, vec![
            below, cell("oak_log"), leaves.clone(),
        ])));
        // Pass11: a stray non-allowlist final cell
        // discards the outcome whole here instead of
        // aborting the caller's chunk via preflight Err.
        let stray = HorizonPlacedCell {
            pos: (8, 62, 8), name: "dirt",
            properties: Vec::new(),
        };
        let below = HorizonPlacedCell {
            pos: (8, 63, 8), name: "rooted_dirt",
            properties: Vec::new(),
        };
        assert!(!rooted_azalea_stampable(&outcome(true, vec![
            stray, below, cell("oak_log"), leaves,
        ])));

        // Every name/property the preset can emit has a
        // Bedrock stamp mapping; unknown output fails
        // closed instead of stamping stone.
        assert_eq!(rooted_azalea_bedrock_name("oak_log"),
                   Some("minecraft:oak_log"));
        assert_eq!(rooted_azalea_bedrock_name("azalea_leaves"),
                   Some("minecraft:azalea_leaves"));
        assert_eq!(
            rooted_azalea_bedrock_name("flowering_azalea_leaves"),
            Some("minecraft:azalea_leaves_flowered"));
        assert_eq!(rooted_azalea_bedrock_name("rooted_dirt"),
                   Some("minecraft:dirt_with_roots"));
        assert_eq!(rooted_azalea_bedrock_name("hanging_roots"),
                   Some("minecraft:hanging_roots"));
        assert_eq!(rooted_azalea_bedrock_name("stone"), None);
        assert_eq!(rooted_azalea_bedrock_name("air"), None);
        assert_eq!(
            rooted_azalea_bedrock_name("white_terracotta"), None);
        assert_eq!(
            rooted_azalea_bedrock_cell_property(
                "oak_log", "axis", "y"),
            Some(Some(("pillar_axis", "y"))));
        for dropped in ["distance", "persistent", "waterlogged"] {
            assert_eq!(
                rooted_azalea_bedrock_cell_property(
                    "azalea_leaves", dropped, "true"),
                Some(None));
        }
        // Pass9 exact-allowlist: tree-table names this
        // preset cannot emit fail preflight, and stray
        // property keys drop instead of stamping.
        for stray in ["dirt", "grass_block", "bee_nest",
                      "vine", "snow", "oak_leaves",
                      "birch_log", "moss_block"] {
            assert_eq!(rooted_azalea_bedrock_name(stray),
                       None, "{stray}");
        }
        assert_eq!(
            rooted_azalea_bedrock_cell_property(
                "oak_log", "facing", "north"),
            None);
        assert_eq!(
            rooted_azalea_bedrock_cell_property(
                "oak_log", "age", "0"),
            None);

        // A real successful outcome preflights clean:
        // the caller can stamp it in order without an
        // unmapped-name abort.
        let out = horizon_rooted_azalea_cells(
            (8, 39, 8), &mut LegacyRandom::new(42),
            cave_under_grass).expect("rooted azalea places");
        assert!(rooted_azalea_stampable(&out), "{out:?}");
        for placed_cell in &out.cells {
            assert!(rooted_azalea_bedrock_name(placed_cell.name)
                    .is_some(), "unmapped output {placed_cell:?}");
            for (key, _) in &placed_cell.properties {
                assert!(matches!(*key,
                    "axis" | "distance" | "persistent"
                    | "waterlogged"),
                    "unpinned property {placed_cell:?}");
            }
        }
    }

    #[test]
    fn lush_cave_no_tree_cases_are_not_stampable() {
        // Origin more than root_column_max_height (100)
        // below the grass: the scan never reaches the
        // surface. Normal no-tree outcome, placed=true,
        // zero cells, discard whole.
        let deep_cave = |_x: i32, y: i32, _z: i32| {
            if y < -49 {
                None
            } else if y < 63 {
                Some("stone")
            } else if y == 63 {
                Some("grass_block")
            } else {
                None
            }
        };
        let out = horizon_rooted_azalea_cells(
            (8, -50, 8), &mut LegacyRandom::new(7), deep_cave)
            .expect("decode ok");
        assert!(out.placed && out.cells.is_empty(), "{out:?}");
        assert!(!rooted_azalea_stampable(&out), "{out:?}");

        // Grass surface, but stone inside the required
        // 3-cell tree space above the candidate: no
        // allowed position before the heightmap stops
        // the scan. Same discard-whole outcome.
        let obstructed = |_x: i32, y: i32, _z: i32| {
            if y == 66 {
                Some("stone")
            } else {
                cave_under_grass(0, y, 0)
            }
        };
        let out = horizon_rooted_azalea_cells(
            (8, 39, 8), &mut LegacyRandom::new(7), obstructed)
            .expect("decode ok");
        assert!(out.placed && out.cells.is_empty(), "{out:?}");
        assert!(!rooted_azalea_stampable(&out), "{out:?}");
    }

    #[test]
    fn prefixed_snapshot_names_match_short_names() {
        // Caller contract: short and minecraft:-prefixed
        // palette names are the same snapshot. Same seed
        // + same terrain semantics = identical writes.
        let prefixed = |_x: i32, y: i32, _z: i32| {
            if y < 40 {
                None
            } else if y < 63 {
                Some("minecraft:stone")
            } else if y == 63 {
                Some("minecraft:grass_block")
            } else {
                None
            }
        };
        let short = horizon_rooted_azalea_cells(
            (8, 39, 8), &mut LegacyRandom::new(42),
            cave_under_grass).expect("short names place");
        let prefixed = horizon_rooted_azalea_cells(
            (8, 39, 8), &mut LegacyRandom::new(42), prefixed)
            .expect("prefixed names place");
        assert_eq!(short.cells, prefixed.cells);
        assert!(rooted_azalea_stampable(&prefixed),
                "{prefixed:?}");
    }

    #[test]
    fn unknown_snapshot_names_read_as_replaceable_stone() {
        // Hazard pin (header): palette-unknown snapshot
        // names read as stone, so a terracotta column —
        // and equally a protected/structure block the
        // caller failed to pre-map — is converted to
        // rooted dirt. The caller must map semantically
        // or defer; there is no safe generic fallback.
        let terracotta_column = |_x: i32, y: i32, _z: i32| {
            if y < 40 {
                None
            } else if y < 63 {
                Some("white_terracotta")
            } else if y == 63 {
                Some("grass_block")
            } else {
                None
            }
        };
        let out = horizon_rooted_azalea_cells(
            (8, 39, 8), &mut LegacyRandom::new(42),
            terracotta_column).expect("decode ok");
        assert!(rooted_azalea_stampable(&out), "{out:?}");
        assert!(out.final_cells().iter().any(|c|
            c.name == "rooted_dirt"
            && (40..63).contains(&c.pos.1)), "{out:?}");
    }

    #[test]
    fn json_fields_carry_their_own_config_values() {
        // Distinct in-range values per field: the preset
        // repeats 3/0/20, so its pin cannot catch two
        // format arguments swapped between placeholders.
        let cfg = RootSystemConfig {
            required_vertical_space_for_tree: 5,
            level_test_distance: 6,
            max_level_deviation: 7,
            root_radius: 8,
            root_placement_attempts: 9,
            root_column_max_height: 10,
            hanging_root_radius: 11,
            hanging_roots_vertical_span: 12,
            hanging_root_placement_attempts: 13,
            allowed_vertical_water_for_tree: 14,
        };
        let json = horizon_root_system_feature_json(&cfg)
            .expect("distinct config valid");
        for field in [
            "\"required_vertical_space_for_tree\":5",
            "\"level_test_distance\":6",
            "\"max_level_deviation\":7",
            "\"root_radius\":8",
            "\"root_placement_attempts\":9",
            "\"root_column_max_height\":10",
            "\"hanging_root_radius\":11",
            "\"hanging_roots_vertical_span\":12",
            "\"hanging_root_placement_attempts\":13",
            "\"allowed_vertical_water_for_tree\":14",
        ] {
            assert!(json.contains(field), "{field} in {json}");
        }
    }

    #[test]
    fn every_config_field_range_is_enforced() {
        // Each field just outside its decoder range, plus
        // the all-extremes config staying valid JSON-side.
        let bads = [
            RootSystemConfig { max_level_deviation: 65,
                ..ROOTED_AZALEA },
            RootSystemConfig { root_placement_attempts: 0,
                ..ROOTED_AZALEA },
            RootSystemConfig { root_placement_attempts: 257,
                ..ROOTED_AZALEA },
            RootSystemConfig { hanging_root_radius: 0,
                ..ROOTED_AZALEA },
            RootSystemConfig { hanging_roots_vertical_span: 17,
                ..ROOTED_AZALEA },
            RootSystemConfig {
                hanging_root_placement_attempts: 257,
                ..ROOTED_AZALEA },
            // Decoder range is 1..=64: 0 is invalid even
            // though "no water allowed" reads natural.
            RootSystemConfig {
                allowed_vertical_water_for_tree: 0,
                ..ROOTED_AZALEA },
            RootSystemConfig { level_test_distance: -1,
                ..ROOTED_AZALEA },
        ];
        for bad in bads {
            assert!(horizon_root_system_feature_json(&bad)
                .is_err(), "{bad:?}");
        }
        let extremes = RootSystemConfig {
            required_vertical_space_for_tree: 64,
            level_test_distance: 16,
            max_level_deviation: 64,
            root_radius: 64,
            root_placement_attempts: 256,
            root_column_max_height: 4096,
            hanging_root_radius: 64,
            hanging_roots_vertical_span: 16,
            hanging_root_placement_attempts: 256,
            allowed_vertical_water_for_tree: 64,
        };
        assert!(horizon_root_system_feature_json(&extremes)
            .is_ok());
    }

    #[test]
    fn live_caller_bedrock_conversion_shape() {
        // Mirror features::decoration_rooted_azalea_attempts:
        // stampable gate, final_cells, air dropped, every
        // name/property converted. Output must be pure
        // Bedrock names with no Java spellings left.
        let out = horizon_rooted_azalea_cells(
            (8, 39, 8), &mut LegacyRandom::new(42),
            cave_under_grass).expect("rooted azalea places");
        assert!(rooted_azalea_stampable(&out), "{out:?}");
        let mut names: Vec<&str> = Vec::new();
        for cell in out.final_cells() {
            if matches!(cell.name,
                        "air" | "cave_air" | "void_air") {
                continue;
            }
            names.push(rooted_azalea_bedrock_name(cell.name)
                .expect("caller preflight must pass"));
            for (key, value) in &cell.properties {
                let converted =
                    rooted_azalea_bedrock_cell_property(
                        cell.name, key, value)
                        .expect("no preset drift");
                if let Some((k, _)) = converted {
                    assert_eq!(k, "pillar_axis",
                               "only axis survives: {cell:?}");
                }
            }
        }
        assert!(names.iter().all(|n| n.starts_with("minecraft:")));
        for want in ["minecraft:dirt_with_roots",
                     "minecraft:oak_log",
                     "minecraft:hanging_roots"] {
            assert!(names.contains(&want), "{want} in {names:?}");
        }
        for java in ["minecraft:rooted_dirt",
                     "minecraft:flowering_azalea_leaves"] {
            assert!(!names.contains(&java), "{java} leaked");
        }
    }

    #[test]
    fn below_trunk_rewrite_fails_closed_on_drift() {
        // Pass11: the old tail replacement silently
        // truncated any field after below_trunk_provider.
        let provider = "\"below_trunk_provider\":\
            {\"type\":\"minecraft:rule_based\",\"rules\":\
            [{\"if_true\":{\"type\":\"minecraft:not\",\
            \"predicate\":{\"type\":\
            \"minecraft:matching_blocks\",\"blocks\":\
            [\"minecraft:rooted_dirt\",\
            \"minecraft:grass_block\"]}},\"then\":\
            {\"type\":\"minecraft:simple\",\"state\":\
            {\"id\":\"minecraft:rooted_dirt\"}}}]}";
        let tree = format!(
            "{{\"type\":\"minecraft:tree\",{provider}}}");
        let out = replace_below_trunk_provider(&tree)
            .expect("preset shape rewrites");
        assert!(out.contains(
            "\"below_trunk_provider\":{\"type\":\
             \"minecraft:simple\""), "{out}");
        assert!(!out.contains("rule_based"), "{out}");
        assert!(out.ends_with("}}"), "{out}");
        // Trailing field after the provider: drift,
        // never silently dropped.
        let drifted = format!(
            "{{\"type\":\"minecraft:tree\",{provider},\
             \"decorators\":[]}}");
        assert!(replace_below_trunk_provider(&drifted)
            .is_err());
        // Duplicate marker: drift.
        let duplicated = format!(
            "{{\"type\":\"minecraft:tree\",{provider},\
             {provider}}}");
        assert!(replace_below_trunk_provider(&duplicated)
            .is_err());
        // Missing marker / non-rule-based provider.
        assert!(replace_below_trunk_provider(
            "{\"type\":\"minecraft:tree\"}").is_err());
        assert!(replace_below_trunk_provider(
            "{\"below_trunk_provider\":{\"type\":\
             \"minecraft:simple\",\"state\":{\"id\":\
             \"minecraft:dirt\"}}}").is_err());
        // Braces inside strings do not end the provider.
        let braced = format!(
            "{{\"note\":\"}}\",{provider}}}");
        assert!(replace_below_trunk_provider(&braced)
            .is_ok());
    }

    #[test]
    fn cell_property_conversion_is_value_aware() {
        // Pass11: only oak_log axis=x|y|z survives.
        for axis in ["x", "y", "z"] {
            assert_eq!(
                rooted_azalea_bedrock_cell_property(
                    "oak_log", "axis", axis),
                Some(Some(("pillar_axis", axis))));
        }
        assert_eq!(
            rooted_azalea_bedrock_cell_property(
                "oak_log", "axis", "up"),
            None);
        // Known Java-only states drop per cell.
        for name in ["azalea_leaves",
                     "flowering_azalea_leaves"] {
            for key in ["distance", "persistent",
                        "waterlogged"] {
                assert_eq!(
                    rooted_azalea_bedrock_cell_property(
                        name, key, "true"),
                    Some(None), "{name} {key}");
            }
        }
        assert_eq!(
            rooted_azalea_bedrock_cell_property(
                "hanging_roots", "waterlogged", "false"),
            Some(None));
        // Drift: axis on a non-log, any property on
        // rooted_dirt, unknown keys/cells.
        assert_eq!(
            rooted_azalea_bedrock_cell_property(
                "azalea_leaves", "axis", "y"),
            None);
        assert_eq!(
            rooted_azalea_bedrock_cell_property(
                "rooted_dirt", "waterlogged", "false"),
            None);
        assert_eq!(
            rooted_azalea_bedrock_cell_property(
                "oak_log", "facing", "north"),
            None);
        assert_eq!(
            rooted_azalea_bedrock_cell_property(
                "dirt", "axis", "y"),
            None);
        // A real outcome converts clean through the
        // value-aware path the integrator will wire.
        let out = horizon_rooted_azalea_cells(
            (8, 39, 8), &mut LegacyRandom::new(42),
            cave_under_grass).expect("rooted azalea places");
        assert!(rooted_azalea_stampable(&out), "{out:?}");
        for placed_cell in &out.final_cells() {
            for (key, value) in &placed_cell.properties {
                assert!(
                    rooted_azalea_bedrock_cell_property(
                        placed_cell.name, key, value)
                        .is_some(),
                    "drift property {placed_cell:?}");
            }
        }
    }
}
