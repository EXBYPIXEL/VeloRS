//! live48 lane: vegetation features
//! (`minecraft:vegetation_patch` /
//! `waterlogged_vegetation_patch`, `coral_tree` /
//! `coral_claw`, `huge_red_mushroom` /
//! `huge_brown_mushroom`, `multiface_growth`).
//!
//! Vendored source (read, not copied):
//! `crates/horizon-world/src/worldgen/vegetation.rs`
//! (1050 lines, four bodies). Horizon's own code computes
//! every cell: the patch ground walk (edge/corner rolls,
//! vertical surface scan, depth + extra-bottom, ground
//! conversion, waterlogged exposed-water fill, vegetation
//! chance per surface cell), the coral tree/claw branch
//! walks over a nested placed feature, the huge-mushroom
//! height/cap-face/stem placement with its
//! `can_place_on` predicate, and multiface growth
//! (attachment faces, spread types, sculk-vs-lichen
//! spread rules). None of that walk is reimplemented
//! here; this file only builds the configured-feature
//! JSON presets, validates wrapper inputs before any RNG
//! draw, and translates Horizon's writes to Bedrock
//! names/states for stamping.
//!
//! Real API used (read, not guessed): all four
//! `decode`/`place` pairs in the vendored file are
//! `pub(crate)`, so no direct call from this crate
//! exists. The supported route is the public
//! configured-feature dispatcher
//! `horizon_world::worldgen::feature_graph::
//! FeatureDefinition::from_json_with_blocks` + `place`,
//! reached through the Bedrock boundary in
//! `crate::features::horizon_configured_feature_cells`
//! / `horizon_configured_feature_cells_in` (synthetic
//! vegetation palette + name-reading world adapter +
//! recorded writes as `HorizonFeatureOutcome`).
//!
//! Caller truth (pass 3, re-grepped 2026-12-16; this
//! supersedes the earlier not-registered header):
//! registered (`pub mod vegetation;` in
//! `src/live48/mod.rs`, `pub mod live48;` in
//! `src/lib.rs`). `src/features.rs` delegates its four
//! same-named entries here (moss patch, huge mushroom,
//! coral, multiface; local JSON duplicates deleted,
//! including the broken mushroom preset that omitted
//! the decoder-required `can_place_on`). Production
//! callers today, via those features entries:
//! `Gen::decorate_giant_mushroom` in `src/worldgen.rs`
//! (mushroom-island attempts, hand-stamped stem/cap
//! body deleted) and the warm-ocean arm of
//! `Gen::decorate_vegetation` (coral tree/claw at the
//! old `r < 0.10` gate, single-cell coral choice
//! deleted; sea-pickle/seagrass arms unchanged). Moss
//! patch and multiface have NO production caller yet —
//! only features.rs tests — lush-cave moss is still the
//! local roll chain in worldgen's underground
//! decoration and no glow-lichen/sculk-vein attempt
//! exists. Compile, stamping and phone behaviour are
//! unverified — this lane ran no cargo; do not quote
//! any of this as vanilla-proven.
//!
//! Stamp boundary (pass-3 fix): worldgen stamps
//! outcomes through `stamp_feature_outcome` ->
//! `stamp_feature_cells`, which prefixes the short name
//! and passes `properties` verbatim to `put_states`
//! (only `axis` -> `pillar_axis` is mapped there).
//! Raw Java properties therefore fell through
//! `registry::runtime_id`'s unknown-key fallback to the
//! DEFAULT state: every mushroom cap stamped pattern
//! 14 regardless of Horizon's face booleans, multiface
//! would stamp default bits, pale-moss-carpet sides
//! (`low`/`bottom`) are not Bedrock keys at all. So
//! every outcome leaving this file is stamp-ready:
//! `stamp_ready` below rewrites the known vegetation
//! blocks' properties to Bedrock keys/values in place
//! (cap faces -> `huge_mushroom_bits` pattern via the
//! canonical `registry::huge_mushroom_pattern`,
//! multiface faces -> `multi_face_direction_bits`,
//! pale sides `low` -> `short` under
//! `pale_moss_carpet_side_*` + `bottom` ->
//! `upper_block_bit`, Java-only `waterlogged`/`level`/
//! stem `axis` dropped so the Bedrock default stamps).
//! Names stay short Java names (identical to Bedrock
//! short names for every block these presets write).
//! `bedrock_cells` remains for callers that want owned
//! Bedrock names/states and accepts both raw-Java and
//! stamp-ready properties. Existing-block properties
//! are not read by the palette adapter and
//! survival/sturdy answers are name-based approximations
//! (features.rs section doc) — inherited limits.
//!
//! Pass-4 contract (moss/multiface, this file only):
//! multiface blocks are allowlisted to the two the
//! vendored decoder can classify without class bindings
//! (`glow_lichen` / `sculk_vein` — `resin_clump` is not
//! in the features palette and was never placeable
//! through this route, it only decode-errored later);
//! attachment faces are caller-selectable
//! (`MultifaceFaces`, all-faces default unchanged) and
//! an all-false face set errors before any RNG draw
//! instead of silently placing nothing. Duplicate list
//! entries, oversized lists/weights and names that are
//! not plain short ids error the same way. Reader
//! contract inherited from features.rs: a name outside
//! its palette reads as `"stone"`, so unknown snapshot
//! tops are moss-replaceable and match a multiface
//! `can_be_placed_on: ["stone"]` — callers must return
//! real short names for every cell they care about.
//! `stamp_ready` is total for the known blocks: stray
//! Java keys beside an already-stamp-ready key
//! (`waterlogged`, stem `axis`, duplicate keys) are
//! dropped rather than left to poison the registry
//! lookup into its default state, out-of-range
//! stamp-ready values fall back to the block default,
//! pale carpet normalizes from Java sides even without
//! `bottom`, and Java-only `snowy`/`waterlogged` are
//! dropped on every other cell. A waterlogged
//! multiface cell stamps dry (Bedrock multiface has no
//! waterlogging state here) — inherited, not hidden.
//!
//! Remaining wiring (shared files, not this lane;
//! re-grep anchors, line numbers drift):
//!
//! 1. Coral snapshot bounds in worldgen's warm-ocean
//!    arm are too tight and truncate Horizon's walk:
//!    `feature_snapshot(overlay, origin, 4, height,
//!    height + 6)` reads air outside that box, so the
//!    water predicate refuses branch cells above
//!    origin+5 (a tree branch can place up to
//!    origin+8: trunk <= 3, branch height <= 6) or past
//!    radius 4 (claw `inway` walks). Widen to radius 8,
//!    `height..=height + 10` in that caller; the
//!    mushroom snapshot (radius 4, `height - 1..=
//!    height + 9`) is safe because out-of-box reads as
//!    air, which mushroom placement accepts, and the
//!    `can_place_on` ground cell is inside the box.
//! 2. Moss patch: in worldgen's lush-cave underground
//!    decoration (grep `BIOME_LUSH_CAVES`), replace the
//!    local floor/ceiling moss rolls (`moss_block` /
//!    `moss_carpet` / `azalea` puts and their
//!    probability chain) with patch attempts: floor
//!    origins call `features::horizon_moss_patch_cells
//!    (false, false, origin, ..)` over a snapshot
//!    reader (occupied overlay cells as `"stone"`,
//!    cave floor/ceiling tops by real name — the patch
//!    `replaceable` set must see dirt/grass/stone),
//!    ceiling origins use
//!    `horizon_vegetation_patch_cells` with
//!    `moss_patch_config(false, false)` and
//!    `surface: PatchSurface::Ceiling` (carpet/grass
//!    vegetation will mostly fail survival hanging
//!    under a ceiling — vanilla ceiling vegetation is
//!    hanging roots/cave vines, palette-blocked, so do
//!    not quote ceiling carpet). DELETE the local moss
//!    puts in the same commit. BLOCKED, keep local:
//!    clay pools, small dripleaf, cave vines, spore
//!    blossom in the same block — the features palette
//!    has no `small_dripleaf`/`cave_vines*`/
//!    `spore_blossom` rows, so those names fail Horizon
//!    decode until the palette lane adds them. Pale-moss
//!    patch (`pale: true`) has no local caller; wire
//!    its attempt in pale-garden decoration when that
//!    placed-feature count is datapack/BDS-checked.
//!    Moss/multiface numbers here are the features
//!    lane's best-known vanilla values, not
//!    datapack-verified; same status for the mushroom
//!    `can_place_on` list and coral weighted species.
//! 3. Multiface: add attempts — glow lichen in
//!    lush/dripstone caves, sculk vein in deep dark —
//!    calling `features::horizon_multiface_cells
//!    (block, can_be_placed_on, origin, ..)` with the
//!    cave stone names the reader returns, then stamp
//!    via `stamp_feature_outcome` (properties are
//!    stamp-ready, above). Attempt density is owed a
//!    datapack/BDS diff; do not invent a vanilla count
//!    from the wrapper.
//! 4. Proof after wiring: grep shows worldgen callers
//!    for all four bodies, no local moss puts left in
//!    the lush block; then cargo + the tests below, a
//!    BDS vegetation-count diff per biome family,
//!    golden re-pin from printed actuals, and EXBY's
//!    phone test before any vanilla claim.
//!
//! Pass-5 caller audit (2026-12-16, re-grepped; no
//! vegetation test failed in the last full log —
//! 13/13 `live48::vegetation` ok — so this pass is
//! audit + contract pins, no behaviour change):
//! moss/multiface still have NO production caller.
//! `features.rs` wrappers delegate here and are only
//! reached from features tests; worldgen's lush block
//! (`BIOME_LUSH_CAVES`) still runs its local clay /
//! moss / dripleaf / azalea / carpet / ceiling-moss /
//! cave-vine / spore-blossom roll chain, deep-dark
//! still only stamps local sculk/sensor/catalyst, and
//! no glow-lichen or sculk-vein attempt exists
//! anywhere in worldgen/dimensions (the only
//! worldgen mention is the floating-block audit).
//! Two caller traps the wiring lane must not miss:
//! (a) worldgen's `feature_snapshot` is a HEIGHTFIELD
//! snapshot (below surface top reads `"stone"`, above
//! reads air/water) — it cannot represent a cave, so
//! moss/multiface attempts need a cave snapshot built
//! from carved/overlay/solid state with real short
//! names, sized by `vegetation_patch_reach` /
//! `MULTIFACE_REACH` below; a tighter box reads as
//! air/stone outside it and silently truncates or
//! invents ground. (b) Multiface `search_range` is
//! NOT a scan distance: the vendored body retries
//! the SAME neighbour cell that many times, so the
//! attempt origin must already sit beside a
//! `can_be_placed_on` face (writes land within 2
//! cells of origin); picking random cave air and
//! expecting a 20-block search places almost
//! nothing. Stamp side is safe for these two:
//! outcomes are stamp-ready (above) and worldgen's
//! cave `bounds` already carry a 16-block margin, so
//! a radius-8 patch from an in-chunk origin is not
//! clipped at the chunk border.
//!
//! Pass-6 caller/density audit (2026-12-16, re-grepped;
//! supersedes pass-5's no-caller verdict and the
//! remaining-wiring list above): all four bodies now
//! have production callers. Moss floor+ceiling, glow
//! lichen and sculk vein run in worldgen's
//! `place_cave_vegetation_attempts` (underground
//! overlay, after dripstone+sculk patch, before the
//! per-position cave loop; local lush moss puts
//! deleted) via features'
//! `decoration_moss_patch_attempts` /
//! `decoration_multiface_attempts`; pale moss runs as
//! worldgen's `decorate_pale_moss_patch` plan body;
//! huge mushroom (`decorate_giant_mushroom`, 1..=3
//! attempts, mushroom biome, trees option) and coral
//! (warm-ocean `r < 0.10`, snapshot still radius 4 /
//! height..=height+6 — wiring item 1 above is still
//! open) are unchanged. Density truth, against the
//! BDS packs in-repo (`tools/bds-compare/bds/
//! behavior_packs/`): attempt counts are worldgen's
//! documented defaults, NOT BDS — lush floor 48 vs
//! BDS lush rule 104 iterations (1.18.0, snap-to-floor
//! vertical search 12; ceiling 32 has no BDS rule at
//! all), glow lichen 128 (inside BDS 1.18.0's
//! Math.Random(104,157) but gated lush/dripstone only
//! where BDS is all-overworld underground), sculk
//! vein 64 vs BDS 1.19.20 Math.Random(204,250), pale
//! 6 vs BDS 1.21.50 iterations 1. Preset defaults
//! fixed in this pass from those packs: pale patch
//! no longer inherits lush numbers (vegetation_chance
//! 0.3, xz_radius 2..=4, extra_edge 0.75 — BDS
//! 1.21.50 `pale_moss_patch_feature`), moss/pale
//! replaceable lists widened to the BDS lists minus
//! palette-absent `polished_*`/`cave_vines*` names
//! (a palette-absent name decode-errors the whole
//! feature; `dirt_with_roots` spelled `rooted_dirt`),
//! and `horizon_multiface_cells` now defaults per
//! block (glow lichen ceiling+wall only, spread 0.5,
//! BDS 1.17.0; sculk vein all faces, spread 1.0, BDS
//! 1.19.20; search_range 20 both). Still wrong in
//! shared files, exact fixes owed there: features'
//! `horizon_multiface_cells_faces` hardcodes spread
//! 0.5 and worldgen passes `MultifaceFaces::ALL` +
//! wide can-place-on lists (20/14 names vs BDS
//! lichen stone/dripstone_block/deepslate, vein
//! stone/deepslate/cobbled_deepslate/deepslate_tiles/
//! cracked_deepslate_tiles/deepslate_bricks/
//! cracked_deepslate_bricks/tuff/planks), so
//! production lichen still grows on floors and vein
//! still spreads at half rate until those callers use
//! `multiface_default_faces` /
//! `multiface_default_spread` below; worldgen's
//! `LUSH_MOSS_REPLACEABLE` scan gate still mirrors the
//! old narrow list, so origins on granite/tuff/etc.
//! reject before the widened body list can convert
//! them. Lush xz_radius stays Java 4..=7 (BDS
//! horizontal_radius 4..=8 is Bedrock-body semantics,
//! not fed raw into Horizon's Java walk);
//! extra_bottom_chance 0.15 has no BDS field and
//! stays best-known. Coral/mushroom have no BDS
//! feature JSON in the 1.21.50 pack (engine-hardcoded)
//! — their gates/weights remain unverified. No cargo
//! in this lane; golden re-pin + BDS count diff +
//! phone test owed, nothing here is vanilla-proven.
//!
//! Pass-7 attempts audit (2026-12-16, re-grepped):
//! worldgen's local `veg_attempts` lists only 22 of
//! the 65 `BIOME_*` ids; its `_ => 90` default
//! swallows the other 43, including every hills
//! variant with a stamping arm in
//! `decorate_vegetation` (forest/birch/taiga/snowy-
//! taiga hills at 90 vs their bases' 35/35/35/30,
//! ~2.6x over-density in a pure hills chunk) and
//! 34 ids whose scan arm stamps nothing at all
//! (oceans, peaks, desert/badlands since dead-bush/
//! cactus moved to their own slots, cave biomes),
//! where 90 only inflates `veg_max`, burns stream
//! draws and dilutes mixed-chunk acceptance.
//! `vegetation_attempts` below is the exhaustive
//! replacement: existing explicit values preserved,
//! hills/old-growth/grove/windswept-savanna share
//! their family value, wooded badlands (plains arm,
//! sparse) 20, every no-arm/unknown id 0 — max is
//! meadow's 70, no 90 anywhere. These are the local
//! scan's counts, NOT vanilla placed-feature counts.
//! INTEGRATOR PATCH (shared file, not this lane):
//! in `src/worldgen.rs` replace the whole local
//! `fn veg_attempts` body with
//! `crate::live48::vegetation::vegetation_attempts
//! (biome)` (keep the name/signature; its two
//! production callers and two tests are unchanged,
//! bamboo-hills equality still holds), widen
//! `decorate_coral`'s snapshot to
//! `feature_snapshot(overlay, origin,
//! CORAL_SNAPSHOT_RADIUS, col.height,
//! col.height + CORAL_SNAPSHOT_TOP)` (constants
//! below; today radius 4 / +6 truncates Horizon's
//! branch walk), pass
//! `multiface_default_faces("glow_lichen")` instead
//! of `MultifaceFaces::ALL` at the glow-lichen
//! `decoration_multiface_attempts` call (vein keeps
//! ALL), and point `scan_moss`'s gate at
//! `moss_patch_config(false, false).replaceable`
//! instead of the narrow local
//! `LUSH_MOSS_REPLACEABLE` (delete that const;
//! pale gate likewise via `moss_patch_config(true,
//! false).replaceable`). Golden hashes/RNG streams
//! move by design (hills density, no-arm chunks
//! stop drawing); re-pin from printed actuals, BDS
//! count diff + phone test owed. Until that patch
//! lands this table has no production caller and
//! nothing here is claimed fully live or vanilla.
//!
//! Pass-8 caller audit (2026-12-16, re-grepped;
//! supersedes the stale parts of pass 6/7): attempt
//! counts are now transcribed in worldgen (lush
//! floor/ceiling 125/125, glow lichen
//! Math.Random(104,157), sculk vein
//! Math.Random(204,250), pale 1 — provenance at
//! `LUSH_MOSS_FLOOR_ATTEMPTS`), features'
//! `horizon_multiface_cells_faces` now runs
//! `multiface_default_spread` (vein 1.0, not the old
//! hardcoded 0.5), coral moved to its own
//! `decorate_coral` plan slot, and the features
//! palette gained the polished/deepslate-brick
//! family + `cave_vines`/`cave_vines_plant`, so the
//! moss replaceable lists below now carry the full
//! BDS lists (Java spellings for the cave-vine
//! entries) instead of pass 6's omissions, and
//! `multiface_default_can_place_on` below carries
//! the BDS can-place-on lists (vein minus
//! palette-absent `planks`). Still open in shared
//! files, exact integrator patch owed there (this
//! lane edits only this file, no cargo):
//! (1) `veg_attempts` delegation (pass 7) AND add
//! `BIOME_OLD_GROWTH_PINE_HILLS` to
//! `decorate_vegetation`'s taiga arm — today it is
//! the one biome this table rates positive (35,
//! family value) with no stamping arm, so its
//! attempts only burn draws and dilute mixed
//! chunks; every other positive id has an arm.
//! (2) Coral snapshot widening (pass 7 constants).
//! (3) Mushroom snapshot top: `decorate_giant_
//! mushroom` reads `height - 1..=height + 9`, but
//! Horizon's height doubles on a 1/12 roll to
//! 8..=12, so a tall cap writes up to origin+12
//! (= height+13) over cells the snapshot answered
//! air for, and the stamp path overwrites overlay
//! there unconditionally; widen to
//! `HUGE_MUSHROOM_SNAPSHOT_RADIUS` /
//! `height + HUGE_MUSHROOM_SNAPSHOT_TOP` below.
//! (4) Glow-lichen faces: worldgen still passes
//! `MultifaceFaces::ALL`, so production lichen
//! grows on floors; pass
//! `multiface_default_faces("glow_lichen")` (vein
//! keeps ALL). (5) Can-place-on lists: replace
//! worldgen's wide `GLOW_LICHEN_ON` (20 names) /
//! `SCULK_VEIN_ON` (14) with
//! `multiface_default_can_place_on(..)` at both the
//! `decoration_multiface_attempts` call and its
//! `scan_multiface` gate, and add the polished /
//! deepslate-brick / cave-vine names to
//! `vegetation_snapshot_name` — without that they
//! read `obsidian` and the new list entries are
//! inert in production (decode-safe, never
//! matched). (6) Moss scan gates (pass 7):
//! `scan_moss`/`scan_pale_moss` still gate on the
//! narrow local 5/4-name lists, rejecting origins
//! on granite/tuff/polished/etc. the body would
//! convert. (7) Glow-lichen biome gate is still
//! lush/dripstone only vs the BDS rule's
//! overworld-underground tag (worldgen's own owed
//! note). Until (1)-(6) land, golden re-pin + BDS
//! census + phone test are owed and nothing here
//! is claimed fully live or vanilla-proven.
//!
//! Pass-9 wiring (2026-12-16, G6 lane; unrun, no
//! cargo): items (2)-(6) landed in worldgen under
//! the shared-callers flock — coral snapshot
//! `CORAL_SNAPSHOT_RADIUS`/`height +
//! CORAL_SNAPSHOT_TOP`, mushroom snapshot
//! `HUGE_MUSHROOM_SNAPSHOT_RADIUS`/`height +
//! HUGE_MUSHROOM_SNAPSHOT_TOP`, glow lichen passes
//! `multiface_default_faces` (no floor growth) and
//! both multiface bodies + scan gates pass
//! `multiface_default_can_place_on`, moss/pale scan
//! gates read `moss_patch_config(..).replaceable`
//! (the four local duplicate tables in worldgen
//! deleted), and `vegetation_snapshot_name` now
//! names the polished + deepslate-brick/tile
//! family so those list entries match in
//! production. Item (7) (lichen biome gate),
//! golden re-pin (lichen faces/can-place-on and
//! moss origins change output by design), BDS
//! census and EXBY phone test remain owed;
//! nothing here is claimed fully live or
//! vanilla-proven until TEST + supervisor.
//!
//! Pass-10 caller audit (2026-12-18, re-grepped;
//! supersedes the stale parts of pass 7/8/9, no
//! behaviour change in this pass): pass 8 item (1)
//! half landed — worldgen's `veg_attempts` is now
//! a one-line delegation to `vegetation_attempts`
//! below (local table deleted), so this table HAS
//! a production caller; jungle-family biomes reach
//! their fern/grass arm through biome_predicate's
//! `jungle_tag`, not literal `BIOME_JUNGLE*` arms.
//! Still open in shared files (exact integrator
//! patch owed there; this lane edits only this
//! file, no cargo): (a) `BIOME_OLD_GROWTH_PINE_
//! HILLS` is still absent from `decorate_
//! vegetation`'s taiga arm, so its table value 35
//! only inflates `veg_max`, burns acceptance draws
//! and dilutes mixed chunks while stamping
//! nothing — add it to that arm (preferred: fern/
//! mushroom parity with old-growth pine) or, if
//! the integrator decides otherwise, zero it here
//! and in the exhaustive test in the same change;
//! (b) item (7) unchanged: glow-lichen attempts
//! still gate on lush/dripstone only
//! (`place_cave_vegetation_attempts` scan list)
//! vs the BDS overworld-underground rule. Coral
//! and mushroom snapshots DO use the constants
//! below in production now (pass 9), and pale
//! moss preset values re-checked against the
//! in-repo BDS 1.21.50 `pale_moss_patch_feature`
//! (depth 1..=2, vertical 5, chance 0.3, radius
//! 2..=4, edge 0.75, replaceable list) — exact
//! match, no change. `resin_clump` stays out of
//! `MULTIFACE_BLOCKS` on purpose: the vendored
//! decoder classifies only glow_lichen/sculk_vein
//! by name, and features' test pins resin_clump
//! erroring before any RNG draw. Golden re-pin +
//! BDS census + phone test still owed; nothing
//! here is vanilla-proven.

use crate::features::{
    horizon_configured_feature_cells,
    horizon_configured_feature_cells_in, SEA_LEVEL,
};
use crate::registry::StateValue;
use crate::worldgen::{MAX_Y, MIN_Y};

pub use crate::features::{
    HorizonFeatureOutcome, HorizonPlacedCell, LegacyRandom,
};

/// Short block name safe to interpolate into configured-
/// feature JSON (same rule as features.rs `veg_valid_name`:
/// no quotes/braces/namespace injection). Validated
/// before any RNG draw, so a bad name consumes no stream.
fn valid_name(name: &str) -> bool {
    // Plain short id only: no namespace, path or leading
    // digit/underscore for the JSON interpolation to
    // smuggle past the decoder as a different block.
    let mut bytes = name.bytes();
    matches!(bytes.next(), Some(b) if b.is_ascii_lowercase())
        && bytes.all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || b == b'_'
        })
}

fn valid_names(names: &[&str]) -> bool {
    // Bounded, duplicate-free: a duplicated replaceable /
    // can-place-on entry is a caller bug, not a weight.
    !names.is_empty()
        && names.len() <= 256
        && names.iter().all(|n| valid_name(n))
        && names.iter().enumerate().all(|(i, n)| {
            !names[..i].contains(n)
        })
}

/// JSON spelling of a validated chance (`-0.0` would
/// otherwise interpolate as `-0`).
fn chance_json(value: f32) -> f32 {
    if value == 0.0 { 0.0 } else { value }
}

fn unit_chance(value: f32) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

fn simple_provider(name: &str) -> String {
    format!(
        "{{\"type\":\"minecraft:simple\",\"state\":\
         {{\"id\":\"minecraft:{name}\"}}}}"
    )
}

fn weighted_provider(entries: &[(&str, u32)]) -> String {
    let rows: Vec<String> = entries
        .iter()
        .map(|(name, weight)| {
            format!(
                "{{\"data\":{{\"id\":\"minecraft:{name}\"}},\
                 \"weight\":{weight}}}"
            )
        })
        .collect();
    format!(
        "{{\"type\":\"minecraft:weighted\",\"entries\":[{}]}}",
        rows.join(",")
    )
}

fn int_provider(range: (i32, i32)) -> String {
    if range.0 == range.1 {
        range.0.to_string()
    } else {
        format!(
            "{{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":{},\"max_inclusive\":{}}}",
            range.0, range.1
        )
    }
}

/// Run one vegetation configured feature with explicit
/// dimension bounds, sea level and world seed (the
/// mushroom min/max-y refusal and the patch heightmap
/// scan read them; non-overworld callers must not pass
/// overworld values). Inverted bounds error before any
/// RNG draw, via the features entry.
#[allow(clippy::too_many_arguments)]
pub fn horizon_vegetation_feature_cells_in(
    json: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_configured_feature_cells_in(
        json, origin, rng, block, None, min_y, max_y,
        sea_level, world_seed,
    )
    .map(stamp_ready)
}

fn run(
    json: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_configured_feature_cells(json, origin, rng, block)
        .map(stamp_ready)
}

// ---------------------------------------------------------------------------
// Surface vegetation scan attempts (worldgen decorate_vegetation)
// ---------------------------------------------------------------------------

/// Attempts per chunk for worldgen's surface
/// vegetation scan if the whole chunk were `biome`
/// (a Bedrock `BIOME_*` id from `crate::worldgen`),
/// exhaustive over all 65 ids — header pass 7.
/// Positive exactly for the biomes with a stamping
/// arm in `decorate_vegetation`; hills variants
/// share their base biome's value instead of the
/// old `_ => 90` default that swallowed 43/65 ids.
/// No-arm and unknown ids are 0, so they neither
/// inflate the caller's `veg_max` nor burn its
/// stream. Local scan counts, not vanilla counts.
pub fn vegetation_attempts(biome: i32) -> i32 {
    use crate::worldgen::{
        BIOME_BAMBOO_JUNGLE, BIOME_BAMBOO_JUNGLE_HILLS,
        BIOME_BIRCH_FOREST, BIOME_BIRCH_HILLS,
        BIOME_CHERRY_GROVE, BIOME_DARK_FOREST,
        BIOME_FLOWER_FOREST, BIOME_FOREST,
        BIOME_FOREST_HILLS, BIOME_GROVE, BIOME_JUNGLE,
        BIOME_JUNGLE_HILLS, BIOME_MANGROVE_SWAMP,
        BIOME_MEADOW, BIOME_OLD_GROWTH_BIRCH,
        BIOME_OLD_GROWTH_PINE,
        BIOME_OLD_GROWTH_PINE_HILLS,
        BIOME_OLD_GROWTH_SPRUCE, BIOME_PALE_GARDEN,
        BIOME_PLAINS, BIOME_SAVANNA,
        BIOME_SAVANNA_PLATEAU, BIOME_SNOWY_TAIGA,
        BIOME_SNOWY_TAIGA_HILLS, BIOME_SPARSE_JUNGLE,
        BIOME_SUNFLOWER_PLAINS, BIOME_SWAMP, BIOME_TAIGA,
        BIOME_TAIGA_HILLS, BIOME_WINDSWEPT_SAVANNA,
        BIOME_WOODED_BADLANDS,
    };
    match biome {
        BIOME_JUNGLE | BIOME_BAMBOO_JUNGLE
        | BIOME_JUNGLE_HILLS
        | BIOME_BAMBOO_JUNGLE_HILLS => 60,
        BIOME_SPARSE_JUNGLE => 40,
        BIOME_SAVANNA | BIOME_SAVANNA_PLATEAU
        | BIOME_PLAINS | BIOME_SUNFLOWER_PLAINS
        | BIOME_WINDSWEPT_SAVANNA => 45,
        BIOME_MEADOW => 70,
        BIOME_FLOWER_FOREST => 60,
        // Forest/taiga family, hills and old-growth
        // included at the base value (pass 7).
        BIOME_FOREST | BIOME_FOREST_HILLS
        | BIOME_BIRCH_FOREST | BIOME_BIRCH_HILLS
        | BIOME_OLD_GROWTH_BIRCH | BIOME_TAIGA
        | BIOME_TAIGA_HILLS | BIOME_OLD_GROWTH_PINE
        | BIOME_OLD_GROWTH_PINE_HILLS
        | BIOME_OLD_GROWTH_SPRUCE | BIOME_SWAMP => 35,
        BIOME_DARK_FOREST | BIOME_SNOWY_TAIGA
        | BIOME_SNOWY_TAIGA_HILLS | BIOME_GROVE
        | BIOME_MANGROVE_SWAMP | BIOME_PALE_GARDEN => 30,
        BIOME_CHERRY_GROVE => 50,
        // Plains arm, but sparse badlands soil.
        BIOME_WOODED_BADLANDS => 20,
        // Every other known id (oceans, rivers,
        // beaches, peaks, snowy plains/slopes,
        // mushroom fields, desert/badlands whose
        // scan arm stamps nothing, cave biomes) and
        // any unknown id: no scan attempts.
        _ => 0,
    }
}

// ---------------------------------------------------------------------------
// Vegetation patch (plain + waterlogged, floor + ceiling)
// ---------------------------------------------------------------------------

/// Which cave surface a vegetation patch grows from:
/// `Floor` converts the ground below the origin air
/// cell, `Ceiling` the ground above it (lush-cave
/// ceiling moss). Maps to Horizon's `surface` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchSurface {
    Floor,
    Ceiling,
}

/// Configured values for one vegetation patch, mirroring
/// the fields `VegetationPatchFeature::decode` requires.
/// Ranges are `(min, max)` uniform int providers.
#[derive(Clone, Copy, Debug)]
pub struct VegetationPatchConfig<'a> {
    pub waterlogged: bool,
    pub surface: PatchSurface,
    /// Ground block the patch converts tops to.
    pub ground: &'a str,
    /// Existing tops the ground conversion may replace.
    pub replaceable: &'a [&'a str],
    /// Weighted vegetation placed on converted ground.
    pub vegetation: &'a [(&'a str, u32)],
    pub depth: (i32, i32),
    pub extra_bottom_chance: f32,
    pub vertical_range: i32,
    pub vegetation_chance: f32,
    pub xz_radius: (i32, i32),
    pub extra_edge_chance: f32,
}

/// BDS `moss_patch_feature` replaceable list
/// (1.21.40 pack; 1.21.50 ships only the bonemeal
/// variant, same list plus `pale_moss_block`), now
/// complete: the features palette carries the
/// polished family and cave vines (header pass 8),
/// so pass 6's omissions are restored.
/// `rooted_dirt` is BDS `dirt_with_roots`;
/// `cave_vines`/`cave_vines_plant` are the Java
/// spellings of BDS `cave_vines` +
/// `cave_vines_head/body_with_berries`. Entries a
/// caller's snapshot never names (polished,
/// cave-vine) are decode-safe but inert until the
/// snapshot names them (header pass 8 item 5).
const MOSS_REPLACEABLE: &[&str] = &[
    "dirt",
    "coarse_dirt",
    "podzol",
    "rooted_dirt",
    "grass_block",
    "mycelium",
    "stone",
    "granite",
    "polished_granite",
    "diorite",
    "polished_diorite",
    "andesite",
    "polished_andesite",
    "deepslate",
    "tuff",
    "moss_block",
    "cave_vines",
    "cave_vines_plant",
];
const MOSS_VEGETATION: &[(&str, u32)] = &[
    ("moss_carpet", 25),
    ("short_grass", 10),
    ("azalea", 4),
    ("flowering_azalea", 2),
];
/// BDS 1.21.50 `pale_moss_patch_feature` replaceable
/// list, complete as above (no cave-vine entries in
/// the pale list).
const PALE_MOSS_REPLACEABLE: &[&str] = &[
    "dirt",
    "coarse_dirt",
    "podzol",
    "rooted_dirt",
    "grass_block",
    "mycelium",
    "stone",
    "granite",
    "polished_granite",
    "diorite",
    "polished_diorite",
    "andesite",
    "polished_andesite",
    "deepslate",
    "tuff",
    "moss_block",
    "pale_moss_block",
];
const PALE_MOSS_VEGETATION: &[(&str, u32)] =
    &[("pale_moss_carpet", 1)];

/// Moss / pale-moss patch configuration (BDS-pack
/// numbers, header pass 6). Pale vegetation is
/// carpet only —
/// reusing the lush azalea/grass entries for pale was
/// the wrapper defect the features audit fixed.
pub fn moss_patch_config(
    pale: bool,
    waterlogged: bool,
) -> VegetationPatchConfig<'static> {
    VegetationPatchConfig {
        waterlogged,
        surface: PatchSurface::Floor,
        ground: if pale { "pale_moss_block" } else { "moss_block" },
        replaceable: if pale {
            PALE_MOSS_REPLACEABLE
        } else {
            MOSS_REPLACEABLE
        },
        vegetation: if pale {
            PALE_MOSS_VEGETATION
        } else {
            MOSS_VEGETATION
        },
        depth: (1, 2),
        extra_bottom_chance: 0.15,
        vertical_range: 5,
        // Pale is NOT lush with a different ground:
        // BDS 1.21.50 pale patch is sparser and
        // smaller (header pass 6).
        vegetation_chance: if pale { 0.3 } else { 0.8 },
        xz_radius: if pale { (2, 4) } else { (4, 7) },
        extra_edge_chance: if pale { 0.75 } else { 0.3 },
    }
}

/// Configured-feature JSON for a vegetation patch.
/// Invalid names, empty replaceable/vegetation lists,
/// zero weights, out-of-decode-range numbers (depth
/// 1..=128, vertical range 1..=256, chances in 0..=1 —
/// the vendored decoder's own bounds) error before any
/// RNG draw. A name outside the features palette fails
/// later with Horizon's decode error instead.
pub fn vegetation_patch_feature_json(
    config: &VegetationPatchConfig<'_>,
) -> Result<String, String> {
    let ranges_ok = config.depth.0 >= 1
        && config.depth.0 <= config.depth.1
        && config.depth.1 <= 128
        && (1..=256).contains(&config.vertical_range)
        && config.xz_radius.0 >= 0
        && config.xz_radius.0 <= config.xz_radius.1
        && config.xz_radius.1 <= 64;
    if !valid_name(config.ground)
        || !valid_names(config.replaceable)
        || config.vegetation.is_empty()
        || config.vegetation.len() > 64
        || config.vegetation.iter().enumerate().any(
            |(i, (name, weight))| {
                !valid_name(name)
                    || *weight == 0
                    || *weight > 1_000_000
                    || config.vegetation[..i]
                        .iter()
                        .any(|(seen, _)| seen == name)
            },
        )
        || !ranges_ok
        || !unit_chance(config.extra_bottom_chance)
        || !unit_chance(config.vegetation_chance)
        || !unit_chance(config.extra_edge_chance)
    {
        return Err(format!(
            "invalid vegetation patch config {config:?}"
        ));
    }
    let kind = if config.waterlogged {
        "waterlogged_vegetation_patch"
    } else {
        "vegetation_patch"
    };
    let surface = match config.surface {
        PatchSurface::Floor => "floor",
        PatchSurface::Ceiling => "ceiling",
    };
    let replaceable: Vec<String> = config
        .replaceable
        .iter()
        .map(|name| format!("\"minecraft:{name}\""))
        .collect();
    Ok(format!(
        "{{\"type\":\"minecraft:{kind}\",\
         \"surface\":\"{surface}\",\
         \"depth\":{},\
         \"extra_bottom_block_chance\":{},\
         \"vertical_range\":{},\
         \"vegetation_chance\":{},\
         \"xz_radius\":{},\
         \"extra_edge_column_chance\":{},\
         \"ground_state\":{},\
         \"replaceable\":[{}],\
         \"vegetation_feature\":{{\"feature\":\
         {{\"type\":\"minecraft:simple_block\",\"to_place\":{}}},\
         \"placement\":[]}}}}",
        int_provider(config.depth),
        chance_json(config.extra_bottom_chance),
        config.vertical_range,
        chance_json(config.vegetation_chance),
        int_provider(config.xz_radius),
        chance_json(config.extra_edge_chance),
        simple_provider(config.ground),
        replaceable.join(","),
        weighted_provider(config.vegetation),
    ))
}

/// Snapshot box a patch caller must supply around
/// `origin`, as `(xz_radius, y_radius)`: Horizon's
/// walk samples `xz_radius + 1` columns each way,
/// scans `vertical_range` cells for the surface, then
/// converts `depth` (+1 on the extra-bottom roll)
/// ground cells inwards. Reads or writes outside the
/// caller's snapshot are answered from its outside
/// default (air/stone), which truncates the patch or
/// invents replaceable ground — size the box from
/// this, not from the origin cell. Moss preset:
/// `(8, 8)`.
pub fn vegetation_patch_reach(
    config: &VegetationPatchConfig<'_>,
) -> (i32, i32) {
    let depth = config.depth.1
        + i32::from(config.extra_bottom_chance > 0.0);
    (
        config.xz_radius.1.saturating_add(1),
        config.vertical_range.saturating_add(depth),
    )
}

/// Place one vegetation patch with Horizon's own
/// `VegetationPatchFeature` at `origin` (the air cell
/// the ground scan starts from; converted ground lands
/// one cell inwards, vegetation one cell outwards).
/// Production callers: header pass 6.
pub fn horizon_vegetation_patch_cells(
    config: &VegetationPatchConfig<'_>,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    let json = vegetation_patch_feature_json(config)?;
    run(&json, origin, rng, block)
}

/// Moss / pale-moss patch, floor surface
/// (`waterlogged` selects the waterlogged variant,
/// whose enclosed ground cells fill with water before
/// vegetation placement, per the vendored body).
/// ONE attempt at `origin` on the caller's stream: no
/// attempt count, density or biome gate is owned here.
/// `block` must return real short names (unknown names
/// read as `"stone"` in the features palette and are
/// therefore replaceable — header pass-4 contract).
pub fn horizon_moss_patch_cells(
    pale: bool,
    waterlogged: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_vegetation_patch_cells(
        &moss_patch_config(pale, waterlogged),
        origin,
        rng,
        block,
    )
}

// ---------------------------------------------------------------------------
// Coral tree / claw
// ---------------------------------------------------------------------------

const CORAL_BLOCKS: &[(&str, u32)] = &[
    ("tube_coral_block", 1),
    ("brain_coral_block", 1),
    ("bubble_coral_block", 1),
    ("fire_coral_block", 1),
    ("horn_coral_block", 1),
];

/// Snapshot box a coral caller must supply around
/// `origin`: Horizon's branch walk places up to
/// origin+8 (trunk <= 3, branch height <= 6) and
/// claw `inway` walks past radius 4, so radius 8 /
/// top +10 keeps every read inside the box instead
/// of answering air and refusing branch cells
/// (header pass 7; worldgen's `decorate_coral`
/// uses these constants since pass 9).
pub const CORAL_SNAPSHOT_RADIUS: i32 = 8;
pub const CORAL_SNAPSHOT_TOP: i32 = 10;

/// Configured-feature JSON for a coral tree (`claw`
/// false) or coral claw: Horizon's branch walk over a
/// nested placed `simple_block` of weighted coral
/// blocks, gated by a `matching_blocks: water`
/// predicate so branches only grow through water, as
/// vanilla's nested feature does.
pub fn coral_feature_json(claw: bool) -> String {
    let kind = if claw { "coral_claw" } else { "coral_tree" };
    format!(
        "{{\"type\":\"minecraft:{kind}\",\
         \"feature\":{{\"feature\":\
         {{\"type\":\"minecraft:simple_block\",\"to_place\":{}}},\
         \"placement\":[{{\"type\":\
         \"minecraft:block_predicate_filter\",\"predicate\":\
         {{\"type\":\"minecraft:matching_blocks\",\
         \"blocks\":\"minecraft:water\"}}}}]}}}}",
        weighted_provider(CORAL_BLOCKS),
    )
}

/// Place one coral tree/claw with Horizon's own
/// `CoralFeature` at `origin` (first trunk cell; must
/// read as water). Production caller: worldgen's
/// `decorate_coral` plan slot via
/// `features::horizon_coral_cells`, snapshot sized
/// by the constants above.
pub fn horizon_coral_cells(
    claw: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    run(&coral_feature_json(claw), origin, rng, block)
}

// ---------------------------------------------------------------------------
// Huge mushroom
// ---------------------------------------------------------------------------

/// Snapshot box a huge-mushroom caller must supply:
/// `feature_snapshot(overlay, origin,
/// HUGE_MUSHROOM_SNAPSHOT_RADIUS, height - 1,
/// height + HUGE_MUSHROOM_SNAPSHOT_TOP)` for
/// `origin = (x, height + 1, z)`. Horizon's height
/// is 4..=6, doubled to 8..=12 on a 1/12 roll, and
/// the cap sits at origin+height, so the top must
/// reach height+13; a shorter top answers air
/// above it and the stamp then overwrites real
/// overlay cells there (header pass 8 item 3;
/// worldgen uses these constants since pass 9).
/// Radius 4 covers the foliage radius 2 with the
/// margin the current caller already uses.
pub const HUGE_MUSHROOM_SNAPSHOT_RADIUS: i32 = 4;
pub const HUGE_MUSHROOM_SNAPSHOT_TOP: i32 = 13;

/// Ground a huge mushroom may grow on by default:
/// mushroom-fields mycelium, dark-forest soils and the
/// nylium bonemeal bases. Boundary configuration (see
/// module doc), not a datapack quote.
pub const HUGE_MUSHROOM_GROUND: &[&str] = &[
    "mycelium",
    "podzol",
    "grass_block",
    "dirt",
    "coarse_dirt",
    "rooted_dirt",
    "moss_block",
    "crimson_nylium",
    "warped_nylium",
];

/// Configured-feature JSON for a huge red/brown
/// mushroom, including the `can_place_on` predicate
/// the deleted features preset omitted (module doc).
/// Empty/invalid ground names error before any RNG draw.
pub fn huge_mushroom_feature_json(
    red: bool,
    can_place_on: &[&str],
) -> Result<String, String> {
    if !valid_names(can_place_on) {
        return Err(format!(
            "invalid huge mushroom ground {can_place_on:?}"
        ));
    }
    let (kind, cap) = if red {
        ("huge_red_mushroom", "red_mushroom_block")
    } else {
        ("huge_brown_mushroom", "brown_mushroom_block")
    };
    let ground: Vec<String> = can_place_on
        .iter()
        .map(|name| format!("\"minecraft:{name}\""))
        .collect();
    Ok(format!(
        "{{\"type\":\"minecraft:{kind}\",\
         \"cap_provider\":{},\"stem_provider\":{},\
         \"foliage_radius\":2,\
         \"can_place_on\":{{\"type\":\
         \"minecraft:matching_blocks\",\"blocks\":[{}]}}}}",
        simple_provider(cap),
        simple_provider("mushroom_stem"),
        ground.join(","),
    ))
}

/// Huge mushroom on caller-named ground, placed by
/// Horizon's own `HugeMushroomFeature` at `origin`
/// (first stem cell; ground is the cell below).
pub fn horizon_huge_mushroom_cells_on(
    red: bool,
    can_place_on: &[&str],
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    let json = huge_mushroom_feature_json(red, can_place_on)?;
    run(&json, origin, rng, block)
}

/// Huge mushroom on [`HUGE_MUSHROOM_GROUND`].
/// Production caller: worldgen's
/// `decorate_giant_mushroom` via
/// `features::horizon_huge_mushroom_cells`.
pub fn horizon_huge_mushroom_cells(
    red: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_huge_mushroom_cells_on(
        red,
        HUGE_MUSHROOM_GROUND,
        origin,
        rng,
        block,
    )
}

// ---------------------------------------------------------------------------
// Multiface growth (glow lichen / sculk vein)
// ---------------------------------------------------------------------------

/// The only multiface blocks this route can place: the
/// vendored decoder classifies spread behaviour by name
/// when no class bindings are supplied, and the
/// features palette carries exactly these two.
pub const MULTIFACE_BLOCKS: &[&str] =
    &["glow_lichen", "sculk_vein"];

/// Snapshot radius (all axes) a multiface caller must
/// supply around `origin`: the vendored body reads the
/// origin's neighbours, spread targets up to 2 cells
/// away, and the block behind a spread target (3).
/// Writes land within 2 cells of `origin` regardless
/// of `search_range` — that field only retries the
/// same neighbour cell, it is not a scan distance, so
/// `origin` must already sit beside a placeable face.
pub const MULTIFACE_REACH: i32 = 3;

/// Which attachment faces multiface growth may use
/// (Horizon's `can_place_on_floor/ceiling/wall`).
/// At least one must be set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MultifaceFaces {
    pub floor: bool,
    pub ceiling: bool,
    pub wall: bool,
}

impl MultifaceFaces {
    pub const ALL: Self = Self {
        floor: true,
        ceiling: true,
        wall: true,
    };

    fn any(self) -> bool {
        self.floor || self.ceiling || self.wall
    }
}

/// Configured-feature JSON for multiface growth of
/// `block` (one of [`MULTIFACE_BLOCKS`]) on the given
/// `can_be_placed_on` short block names, restricted to
/// `faces`. Search range is the vendored decoder's
/// 1..=64; invalid inputs (including a non-multiface
/// block and an empty face set) error before any RNG
/// draw instead of decode-erroring or no-opping later.
pub fn multiface_feature_json_with_faces(
    block: &str,
    can_be_placed_on: &[&str],
    search_range: i32,
    chance_of_spreading: f32,
    faces: MultifaceFaces,
) -> Result<String, String> {
    if !MULTIFACE_BLOCKS.contains(&block)
        || !valid_names(can_be_placed_on)
        || !(1..=64).contains(&search_range)
        || !unit_chance(chance_of_spreading)
        || !faces.any()
    {
        return Err(format!(
            "invalid multiface config {block:?} \
             {can_be_placed_on:?} {search_range} \
             {chance_of_spreading} {faces:?}"
        ));
    }
    let on: Vec<String> = can_be_placed_on
        .iter()
        .map(|name| format!("\"minecraft:{name}\""))
        .collect();
    Ok(format!(
        "{{\"type\":\"minecraft:multiface_growth\",\
         \"block\":\"minecraft:{block}\",\
         \"search_range\":{search_range},\
         \"can_place_on_floor\":{},\
         \"can_place_on_ceiling\":{},\
         \"can_place_on_wall\":{},\
         \"chance_of_spreading\":{},\
         \"can_be_placed_on\":[{}]}}",
        faces.floor,
        faces.ceiling,
        faces.wall,
        chance_json(chance_of_spreading),
        on.join(","),
    ))
}

/// [`multiface_feature_json_with_faces`] on all faces
/// (the shape every existing caller already gets).
pub fn multiface_feature_json(
    block: &str,
    can_be_placed_on: &[&str],
    search_range: i32,
    chance_of_spreading: f32,
) -> Result<String, String> {
    multiface_feature_json_with_faces(
        block,
        can_be_placed_on,
        search_range,
        chance_of_spreading,
        MultifaceFaces::ALL,
    )
}

/// Multiface growth with explicit search range / spread
/// chance, placed by Horizon's own
/// `MultifaceGrowthFeature` at `origin` (air or water
/// cell beside a placeable face).
pub fn horizon_multiface_cells_with(
    block: &str,
    can_be_placed_on: &[&str],
    search_range: i32,
    chance_of_spreading: f32,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block_reader: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_multiface_cells_with_faces(
        block,
        can_be_placed_on,
        search_range,
        chance_of_spreading,
        MultifaceFaces::ALL,
        origin,
        rng,
        block_reader,
    )
}

/// [`horizon_multiface_cells_with`] restricted to
/// `faces` (e.g. wall-only lichen, floor-only vein).
/// ONE attempt at `origin` on the caller's stream; the
/// reader contract is the header pass-4 one (unknown
/// names read as `"stone"`).
#[allow(clippy::too_many_arguments)]
pub fn horizon_multiface_cells_with_faces(
    block: &str,
    can_be_placed_on: &[&str],
    search_range: i32,
    chance_of_spreading: f32,
    faces: MultifaceFaces,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block_reader: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    let json = multiface_feature_json_with_faces(
        block,
        can_be_placed_on,
        search_range,
        chance_of_spreading,
        faces,
    )?;
    run(&json, origin, rng, block_reader)
}

/// Vanilla attachment faces per multiface block
/// (header pass 6): glow lichen never grows on a
/// floor (BDS 1.17.0 `glow_lichen_feature`:
/// floor false, ceiling/wall true); sculk vein uses
/// all faces (BDS 1.19.20). Unknown blocks get
/// `ALL` and then error in validation, as before.
/// Production caller passes this instead of
/// `MultifaceFaces::ALL` (header pass 9).
pub fn multiface_default_faces(block: &str) -> MultifaceFaces {
    match block {
        "glow_lichen" => MultifaceFaces {
            floor: false,
            ceiling: true,
            wall: true,
        },
        _ => MultifaceFaces::ALL,
    }
}

/// Vanilla spread chance per multiface block: glow
/// lichen 0.5, sculk vein 1.0 (header pass 6) — the
/// old shared 0.5 halved vein spread.
pub fn multiface_default_spread(block: &str) -> f32 {
    match block {
        "sculk_vein" => 1.0,
        _ => 0.5,
    }
}

/// BDS glow-lichen `can_place_on` (1.17.0
/// `glow_lichen_feature`, the last pack carrying
/// it): stone family only, not worldgen's wide
/// 20-name soil/stone list.
const GLOW_LICHEN_CAN_PLACE_ON: &[&str] =
    &["stone", "dripstone_block", "deepslate"];
/// BDS sculk-vein `can_place_on` (1.19.20
/// `sculk_vein_feature`) minus palette-absent
/// `planks` (no such row in the features palette;
/// naming it would decode-error the whole
/// feature). The deepslate-brick/tile entries are
/// palette rows now but read `obsidian` through
/// worldgen's snapshot until it names them
/// (header pass 8 item 5).
const SCULK_VEIN_CAN_PLACE_ON: &[&str] = &[
    "stone",
    "deepslate",
    "cobbled_deepslate",
    "deepslate_tiles",
    "cracked_deepslate_tiles",
    "deepslate_bricks",
    "cracked_deepslate_bricks",
    "tuff",
];

/// Vanilla `can_be_placed_on` list per multiface
/// block (above). Unknown blocks get an empty list,
/// which validation rejects before any RNG draw —
/// unlike faces/spread, there is no safe default
/// face list to fall back to. Production callers
/// passes this at both the attempts call and
/// their environment-scan gate (header pass 9).
pub fn multiface_default_can_place_on(
    block: &str,
) -> &'static [&'static str] {
    match block {
        "glow_lichen" => GLOW_LICHEN_CAN_PLACE_ON,
        "sculk_vein" => SCULK_VEIN_CAN_PLACE_ON,
        _ => &[],
    }
}

/// Multiface growth with the block's vanilla defaults
/// (search range 20, per-block faces/spread above).
/// Production caller: features'
/// `decoration_multiface_attempts` via the faces
/// entry, which runs the per-block spread and now
/// receives the per-block faces + BDS can-place-on
/// lists from worldgen (header pass 9).
pub fn horizon_multiface_cells(
    block: &str,
    can_be_placed_on: &[&str],
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block_reader: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_multiface_cells_with_faces(
        block,
        can_be_placed_on,
        20,
        multiface_default_spread(block),
        multiface_default_faces(block),
        origin,
        rng,
        block_reader,
    )
}

// ---------------------------------------------------------------------------
// Stamp-ready property translation
// ---------------------------------------------------------------------------

/// `'static` spellings for the integer state values
/// stamp-ready properties carry (mushroom pattern
/// 0..=15, multiface mask 0..=63, upper-block bit).
const INT_STR: [&str; 64] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    "10", "11", "12", "13", "14", "15", "16", "17",
    "18", "19", "20", "21", "22", "23", "24", "25",
    "26", "27", "28", "29", "30", "31", "32", "33",
    "34", "35", "36", "37", "38", "39", "40", "41",
    "42", "43", "44", "45", "46", "47", "48", "49",
    "50", "51", "52", "53", "54", "55", "56", "57",
    "58", "59", "60", "61", "62", "63",
];

fn prop<'a>(
    cell: &'a HorizonPlacedCell,
    key: &str,
) -> Option<&'a str> {
    cell.properties
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
}

/// Rewrite one outcome's known vegetation blocks to
/// Bedrock property keys/values in place, so the
/// worldgen stamp path (verbatim properties ->
/// `put_states`, header) resolves the intended state
/// instead of the registry default. Unknown blocks and
/// already-stamp-ready properties pass through
/// unchanged; names stay short (see header).
fn stamp_ready(
    mut outcome: HorizonFeatureOutcome,
) -> HorizonFeatureOutcome {
    for cell in &mut outcome.cells {
        let name = cell.name;
        if name.ends_with("_mushroom_block")
            || name == "mushroom_stem"
        {
            // Cap cells carry Java face booleans; stem
            // cells carry only the palette's `axis`
            // (Bedrock stem has no pillar_axis, its
            // default pattern 15 is Java's all-faces
            // stem), so axis-only drops to no properties.
            // A stamp-ready pattern beside stray Java keys
            // keeps only the pattern: left in place, the
            // stray key poisons the registry lookup into
            // the default state. Out-of-range patterns
            // likewise fall back to the default.
            if crate::registry::HUGE_MUSHROOM_FACES
                .iter()
                .any(|side| prop(cell, side).is_some())
            {
                let faces =
                    crate::registry::HUGE_MUSHROOM_FACES
                        .map(|side| {
                            prop(cell, side) != Some("false")
                        });
                let pattern =
                    crate::registry::huge_mushroom_pattern(
                        name == "mushroom_stem",
                        faces,
                    );
                cell.properties = vec![(
                    "huge_mushroom_bits",
                    INT_STR[pattern as usize],
                )];
            } else {
                match prop(cell, "huge_mushroom_bits")
                    .and_then(|v| v.parse::<usize>().ok())
                    .filter(|v| *v <= 15)
                {
                    Some(pattern) => {
                        cell.properties = vec![(
                            "huge_mushroom_bits",
                            INT_STR[pattern],
                        )];
                    }
                    None => cell.properties.clear(),
                }
            }
        } else if matches!(
            name,
            "glow_lichen" | "sculk_vein" | "resin_clump"
        ) {
            // Face booleans win over a stale bits key;
            // a valid bits key survives alone (its
            // `waterlogged`/duplicate companions do not);
            // anything else is explicit no-face bits,
            // never a registry-default gamble.
            if ["down", "up", "north", "south", "west", "east"]
                .iter()
                .any(|side| prop(cell, side).is_some())
            {
                let mut bits = 0usize;
                for (side, bit) in [
                    ("down", 1),
                    ("up", 2),
                    ("north", 4),
                    ("south", 8),
                    ("west", 16),
                    ("east", 32),
                ] {
                    if prop(cell, side) == Some("true") {
                        bits |= bit;
                    }
                }
                cell.properties = vec![(
                    "multi_face_direction_bits",
                    INT_STR[bits],
                )];
            } else {
                let bits = prop(
                    cell,
                    "multi_face_direction_bits",
                )
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|v| *v <= 63)
                .unwrap_or(0);
                cell.properties = vec![(
                    "multi_face_direction_bits",
                    INT_STR[bits],
                )];
            }
        } else if name == "pale_moss_carpet"
            && ["bottom", "north", "east", "south", "west",
                "upper_block_bit",
                "pale_moss_carpet_side_north",
                "pale_moss_carpet_side_east",
                "pale_moss_carpet_side_south",
                "pale_moss_carpet_side_west"]
                .iter()
                .any(|key| prop(cell, key).is_some())
        {
            // Java sides are none/low/tall; Bedrock
            // `pale_moss_carpet_side_*` is none/short/
            // tall, and `bottom=false` is the upper
            // layer (`upper_block_bit=1`). Sides alone
            // still normalize, a missing `bottom` keeps a
            // valid stamp-ready upper bit, and every
            // value is validated into the same canonical
            // five keys, strays dropped.
            let mut properties = Vec::new();
            for (side, key) in [
                ("north", "pale_moss_carpet_side_north"),
                ("east", "pale_moss_carpet_side_east"),
                ("south", "pale_moss_carpet_side_south"),
                ("west", "pale_moss_carpet_side_west"),
            ] {
                // Per side, the Java spelling wins and a
                // stamp-ready side is the fallback.
                let raw = prop(cell, side)
                    .or_else(|| prop(cell, key));
                let value = match raw {
                    Some("low") | Some("short") => "short",
                    Some("tall") => "tall",
                    _ => "none",
                };
                properties.push((key, value));
            }
            let upper = match prop(cell, "bottom") {
                Some("false") => "1",
                Some(_) => "0",
                None => match prop(cell, "upper_block_bit") {
                    Some("1") => "1",
                    _ => "0",
                },
            };
            properties.push(("upper_block_bit", upper));
            cell.properties = properties;
        } else if name.ends_with("_coral_block")
            || matches!(name, "water" | "lava")
        {
            // Java-only `waterlogged` / fluid `level` are
            // the only properties these writes ever carry;
            // Bedrock stamps the default state (coral
            // block, source fluid), so nothing survives.
            cell.properties.clear();
        } else {
            // Java-only keys on any other vegetation write
            // (snowy ground, waterlogged roots/plants):
            // not Bedrock keys, and one unknown key sends
            // the whole state to the registry default.
            cell.properties.retain(|(k, _)| {
                !matches!(*k, "waterlogged" | "snowy")
            });
        }
    }
    outcome
}

// ---------------------------------------------------------------------------
// Bedrock stamp translation
// ---------------------------------------------------------------------------

/// One Horizon vegetation write translated to the
/// Bedrock boundary: stamp in vector order (later
/// writes win), resolving `name` + `bedrock_states`
/// through the registry (header step 2).
#[derive(Clone, Debug, PartialEq)]
pub struct VegetationCell {
    pub pos: (i32, i32, i32),
    pub name: String,
    pub bedrock_states: Vec<(String, StateValue)>,
}

/// Translate every write of one placement to Bedrock
/// name/states via the shared registry translator
/// (`block_tick::java_to_bedrock`): mushroom face
/// booleans -> `huge_mushroom_bits`, multiface faces ->
/// `multi_face_direction_bits`, pale-moss-carpet sides
/// -> `pale_moss_carpet_side_*`, Java-only names to
/// their Bedrock forms. Order is preserved. Accepts
/// both raw-Java properties and this file's stamp-ready
/// properties (the outcomes above): stamp-ready keys
/// the Java-side translator cannot read back are
/// re-applied over its result, and a raw pale-carpet
/// `low` side (which that translator drops) maps to
/// Bedrock `short` here.
pub fn bedrock_cells(
    outcome: &HorizonFeatureOutcome,
) -> Vec<VegetationCell> {
    outcome
        .cells
        .iter()
        .map(|cell| {
            let view = crate::block_tick::java_to_bedrock(
                cell.name,
                &cell.properties,
            );
            let mut bedrock_states: Vec<(
                String,
                StateValue,
            )> = view
                .states
                .into_iter()
                .map(|(key, value)| {
                    let value = match value {
                        crate::block_tick::StateVal::Int(i) => {
                            StateValue::Int(i)
                        }
                        crate::block_tick::StateVal::Bool(b) => {
                            StateValue::Int(i64::from(b))
                        }
                        crate::block_tick::StateVal::Str(s) => {
                            StateValue::Str(s)
                        }
                    };
                    (key, value)
                })
                .collect();
            let mut set_state =
                |key: &str, value: StateValue| {
                    if let Some(slot) = bedrock_states
                        .iter_mut()
                        .find(|(k, _)| k == key)
                    {
                        slot.1 = value;
                    } else {
                        bedrock_states
                            .push((key.to_string(), value));
                    }
                };
            for (key, value) in &cell.properties {
                // Re-apply only in-range stamp-ready
                // values: an out-of-range bits/upper value
                // or bogus side spelling must not override
                // the translator's canonical state.
                match *key {
                    "huge_mushroom_bits"
                    | "multi_face_direction_bits"
                    | "upper_block_bit" => {
                        let max = match *key {
                            "huge_mushroom_bits" => 15,
                            "multi_face_direction_bits" => 63,
                            _ => 1,
                        };
                        if let Ok(n) = value.parse::<i64>() {
                            if (0..=max).contains(&n) {
                                set_state(
                                    key,
                                    StateValue::Int(n),
                                );
                            }
                        }
                    }
                    "pale_moss_carpet_side_north"
                    | "pale_moss_carpet_side_east"
                    | "pale_moss_carpet_side_south"
                    | "pale_moss_carpet_side_west" => {
                        let side = match *value {
                            "low" | "short" => Some("short"),
                            "tall" => Some("tall"),
                            "none" => Some("none"),
                            _ => None,
                        };
                        if let Some(side) = side {
                            set_state(
                                key,
                                StateValue::Str(
                                    side.to_string(),
                                ),
                            );
                        }
                    }
                    "north" | "east" | "south" | "west"
                        if cell.name
                            == "pale_moss_carpet"
                            && *value == "low" =>
                    {
                        set_state(
                            &format!(
                                "pale_moss_carpet_side_{key}"
                            ),
                            StateValue::Str(
                                "short".to_string(),
                            ),
                        );
                    }
                    _ => {}
                }
            }
            VegetationCell {
                pos: cell.pos,
                name: view.name,
                bedrock_states,
            }
        })
        .collect()
}

// Overworld bounds the presets above run in, pinned so
// the header wiring and the features plain entry cannot
// drift apart silently.
const _: () = assert!(MAX_Y == MIN_Y + 383);
const _: () = assert!(SEA_LEVEL == 63);

#[cfg(all(test, feature = "g6-tests"))]
mod tests {
    use super::*;

    /// Flat grass ground at y=63, air above.
    fn ground(_x: i32, y: i32, _z: i32) -> Option<&'static str> {
        if y < 63 {
            Some("dirt")
        } else if y == 63 {
            Some("grass_block")
        } else {
            None
        }
    }

    #[test]
    fn moss_patch_converts_ground_and_grows() {
        let mut rng = LegacyRandom::new(11);
        let out = horizon_moss_patch_cells(
            false, false, (8, 64, 8), &mut rng, ground,
        )
        .expect("moss patch places");
        assert!(out.placed, "{out:?}");
        assert!(out.count("moss_block") >= 10, "{out:?}");
        // Converted ground sits at/below the surface top,
        // vegetation above it, never the reverse.
        for cell in out.final_cells() {
            match cell.name {
                "moss_block" => assert!(cell.pos.1 <= 63, "{cell:?}"),
                "moss_carpet" | "short_grass" | "azalea"
                | "flowering_azalea" => {
                    assert_eq!(cell.pos.1, 64, "{cell:?}")
                }
                other => panic!("unexpected patch cell {other}"),
            }
        }
        // Deterministic per stream.
        let again = horizon_moss_patch_cells(
            false,
            false,
            (8, 64, 8),
            &mut LegacyRandom::new(11),
            ground,
        )
        .unwrap();
        assert_eq!(out.cells, again.cells);
    }

    #[test]
    fn pale_moss_patch_is_carpet_only() {
        let out = horizon_moss_patch_cells(
            true,
            false,
            (8, 64, 8),
            &mut LegacyRandom::new(11),
            ground,
        )
        .expect("pale moss patch places");
        assert!(out.count("pale_moss_block") >= 1, "{out:?}");
        assert_eq!(
            out.count("azalea")
                + out.count("flowering_azalea")
                + out.count("short_grass")
                + out.count("moss_carpet"),
            0,
            "{out:?}"
        );
        // Stamp-ready carpet: Bedrock side keys with
        // none/short/tall values, never Java low/bottom.
        for cell in out.final_cells() {
            if cell.name == "pale_moss_carpet" {
                assert!(cell.properties.iter().all(|(k, v)| {
                    (k.starts_with("pale_moss_carpet_side_")
                        && matches!(*v, "none" | "short" | "tall"))
                        || (*k == "upper_block_bit"
                            && matches!(*v, "0" | "1"))
                }), "{cell:?}");
            }
        }
    }

    #[test]
    fn ceiling_patch_converts_ceiling() {
        // Stone ceiling at y>=70, air below: the patch
        // converts ceiling cells upward and hangs carpet
        // in the air cell under them.
        let cave = |_x: i32, y: i32, _z: i32| {
            if y >= 70 {
                Some("stone")
            } else {
                None
            }
        };
        let mut config = moss_patch_config(false, false);
        config.surface = PatchSurface::Ceiling;
        let out = horizon_vegetation_patch_cells(
            &config,
            (8, 69, 8),
            &mut LegacyRandom::new(11),
            cave,
        )
        .expect("ceiling patch places");
        assert!(out.placed, "{out:?}");
        assert!(out.count("moss_block") >= 1, "{out:?}");
        for cell in out.final_cells() {
            if cell.name == "moss_block" {
                assert!(cell.pos.1 >= 70, "{cell:?}");
            }
        }
    }

    #[test]
    fn waterlogged_patch_json_and_validation() {
        let json = vegetation_patch_feature_json(
            &moss_patch_config(false, true),
        )
        .unwrap();
        assert!(json.contains("waterlogged_vegetation_patch"));
        assert!(json.contains("\"surface\":\"floor\""));
        // Invalid configs error without consuming RNG.
        let mut rng = LegacyRandom::new(5);
        let mut bad = moss_patch_config(false, false);
        bad.vegetation_chance = 1.5;
        assert!(horizon_vegetation_patch_cells(
            &bad, (8, 64, 8), &mut rng, ground,
        )
        .is_err());
        bad.vegetation_chance = 0.8;
        bad.depth = (0, 2);
        assert!(vegetation_patch_feature_json(&bad).is_err());
        bad.depth = (1, 2);
        bad.ground = "moss_block\"}";
        assert!(vegetation_patch_feature_json(&bad).is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(5).next_long()
        );
    }

    #[test]
    fn coral_tree_and_claw_grow_only_in_water() {
        // Warm-ocean column: sand floor y=49, water above.
        let ocean = |_x: i32, y: i32, _z: i32| {
            if y <= 49 {
                Some("sand")
            } else if y <= 62 {
                Some("water")
            } else {
                None
            }
        };
        for claw in [false, true] {
            let out = horizon_coral_cells(
                claw,
                (8, 50, 8),
                &mut LegacyRandom::new(5),
                ocean,
            )
            .expect("coral places");
            assert!(out.placed, "claw={claw} {out:?}");
            assert!(out.cells.len() >= 2, "claw={claw} {out:?}");
            for cell in &out.cells {
                assert!(
                    cell.name.ends_with("_coral_block"),
                    "{cell:?}"
                );
                assert!(
                    (50..=62).contains(&cell.pos.1),
                    "{cell:?}"
                );
                // Java waterlogged dropped: Bedrock
                // coral block stamps its default state.
                assert!(cell.properties.is_empty(), "{cell:?}");
            }
        }
        // Dry origin: the water predicate refuses the
        // nested feature, so no dry coral is written.
        let out = horizon_coral_cells(
            false,
            (8, 64, 8),
            &mut LegacyRandom::new(5),
            ground,
        )
        .expect("dry coral is not an error");
        assert!(out.cells.is_empty(), "{out:?}");
    }

    #[test]
    fn huge_mushroom_carries_can_place_on() {
        // The deleted features preset omitted this field and
        // could only decode-error; pin it here.
        let json =
            huge_mushroom_feature_json(true, HUGE_MUSHROOM_GROUND)
                .unwrap();
        assert!(json.contains("\"can_place_on\""), "{json}");
        assert!(json.contains("huge_red_mushroom"), "{json}");
        for red in [true, false] {
            let out = horizon_huge_mushroom_cells(
                red,
                (8, 64, 8),
                &mut LegacyRandom::new(5),
                ground,
            )
            .expect("mushroom places");
            assert!(out.placed, "red={red} {out:?}");
            assert!(out.count("mushroom_stem") >= 3, "{out:?}");
            let cap = if red {
                "red_mushroom_block"
            } else {
                "brown_mushroom_block"
            };
            assert!(out.count(cap) >= 5, "{out:?}");
            // Stamp-ready: cap faces already collapsed
            // to huge_mushroom_bits (worldgen stamps
            // properties verbatim; raw face booleans
            // would fall back to default pattern 14),
            // stem axis dropped to the default state.
            let final_cells = out.final_cells();
            let caps: Vec<&str> = final_cells
                .iter()
                .filter(|c| c.name == cap)
                .map(|c| {
                    assert_eq!(c.properties.len(), 1, "{c:?}");
                    assert_eq!(
                        c.properties[0].0,
                        "huge_mushroom_bits"
                    );
                    c.properties[0].1
                })
                .collect();
            assert!(
                caps.iter().any(|v| *v != "14"),
                "cap patterns all default: {caps:?}"
            );
            assert!(out
                .final_cells()
                .iter()
                .filter(|c| c.name == "mushroom_stem")
                .all(|c| c.properties.is_empty()));
            // Bedrock stamp keeps the same pattern.
            let cells = bedrock_cells(&out);
            assert!(cells.iter().any(|c| {
                c.bedrock_states
                    .iter()
                    .any(|(k, _)| k == "huge_mushroom_bits")
            }));
        }
        // Stone ground is not in the default list:
        // Horizon refuses, writes nothing.
        let stone = |_x: i32, y: i32, _z: i32| {
            if y <= 63 {
                Some("stone")
            } else {
                None
            }
        };
        let out = horizon_huge_mushroom_cells(
            true,
            (8, 64, 8),
            &mut LegacyRandom::new(5),
            stone,
        )
        .unwrap();
        assert!(!out.placed && out.cells.is_empty(), "{out:?}");
        // Empty ground list errors without RNG.
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_huge_mushroom_cells_on(
            true, &[], (8, 64, 8), &mut rng, ground,
        )
        .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(5).next_long()
        );
    }

    #[test]
    fn multiface_grows_on_wall_and_translates() {
        let wall = |x: i32, y: i32, _z: i32| {
            if x == 9 && y >= 60 {
                Some("stone")
            } else if y == 63 {
                Some("grass_block")
            } else if y < 63 {
                Some("dirt")
            } else {
                None
            }
        };
        let out = horizon_multiface_cells(
            "glow_lichen",
            &["stone"],
            (8, 66, 8),
            &mut LegacyRandom::new(5),
            wall,
        )
        .expect("lichen places");
        assert!(out.placed, "{out:?}");
        assert!(out.count("glow_lichen") >= 1, "{out:?}");
        // Stamp-ready: face booleans already collapsed
        // to multi_face_direction_bits, no Java keys left.
        assert!(out.cells.iter().all(|c| {
            c.properties.len() == 1
                && c.properties[0].0
                    == "multi_face_direction_bits"
        }), "{out:?}");
        assert!(out.cells.iter().any(|c| {
            c.properties[0].1 != "0"
        }), "{out:?}");
        // Bedrock stamp preserves those bits.
        let cells = bedrock_cells(&out);
        assert!(cells.iter().all(|c| c.name == "minecraft:glow_lichen"));
        assert!(cells.iter().any(|c| {
            c.bedrock_states.iter().any(|(k, v)| {
                k == "multi_face_direction_bits"
                    && *v != StateValue::Int(0)
            })
        }));
        // Invalid names/ranges error without RNG.
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_multiface_cells(
            "glow_lichen\"}",
            &["stone"],
            (8, 66, 8),
            &mut rng,
            wall,
        )
        .is_err());
        assert!(multiface_feature_json(
            "glow_lichen",
            &["stone"],
            0,
            0.5,
        )
        .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(5).next_long()
        );
    }

    #[test]
    fn stamp_ready_rewrites_java_properties() {
        let cell = |name, properties| HorizonPlacedCell {
            pos: (0, 64, 0),
            name,
            properties,
        };
        let out = stamp_ready(HorizonFeatureOutcome {
            placed: true,
            cells: vec![
                // Cap on top+east only -> pattern 6.
                cell(
                    "red_mushroom_block",
                    vec![
                        ("down", "false"),
                        ("up", "true"),
                        ("north", "false"),
                        ("south", "false"),
                        ("west", "false"),
                        ("east", "true"),
                    ],
                ),
                cell("mushroom_stem", vec![("axis", "y")]),
                cell(
                    "glow_lichen",
                    vec![
                        ("down", "false"),
                        ("up", "true"),
                        ("north", "true"),
                        ("south", "false"),
                        ("west", "false"),
                        ("east", "false"),
                        ("waterlogged", "true"),
                    ],
                ),
                cell(
                    "pale_moss_carpet",
                    vec![
                        ("bottom", "false"),
                        ("north", "low"),
                        ("east", "tall"),
                        ("south", "none"),
                        ("west", "none"),
                    ],
                ),
                cell(
                    "tube_coral_block",
                    vec![("waterlogged", "true")],
                ),
                cell("water", vec![("level", "0")]),
                // Unknown blocks pass through untouched.
                cell("oak_log", vec![("axis", "y")]),
            ],
        });
        let props: Vec<_> =
            out.cells.iter().map(|c| &c.properties).collect();
        assert_eq!(
            props[0],
            &vec![("huge_mushroom_bits", "6")]
        );
        assert!(props[1].is_empty());
        assert_eq!(
            props[2],
            &vec![("multi_face_direction_bits", "6")]
        );
        assert_eq!(
            props[3],
            &vec![
                ("pale_moss_carpet_side_north", "short"),
                ("pale_moss_carpet_side_east", "tall"),
                ("pale_moss_carpet_side_south", "none"),
                ("pale_moss_carpet_side_west", "none"),
                ("upper_block_bit", "1"),
            ]
        );
        assert!(props[4].is_empty() && props[5].is_empty());
        assert_eq!(props[6], &vec![("axis", "y")]);
        // Idempotent: stamp-ready input is unchanged.
        let again = stamp_ready(out.clone());
        assert_eq!(again.cells.len(), out.cells.len());
        for (a, b) in again.cells.iter().zip(&out.cells) {
            assert_eq!(a.properties, b.properties);
        }
        // bedrock_cells reads stamp-ready properties back.
        let cells = bedrock_cells(&out);
        assert!(cells[0].bedrock_states.iter().any(|(k, v)| {
            k == "huge_mushroom_bits"
                && *v == StateValue::Int(6)
        }));
        assert!(cells[3].bedrock_states.iter().any(|(k, v)| {
            k == "pale_moss_carpet_side_north"
                && *v == StateValue::Str("short".to_string())
        }));
    }

    #[test]
    fn moss_config_contract_and_validation() {
        // Pin the preset shape; pale never inherits
        // lush vegetation entries OR lush density
        // (BDS 1.21.50 pale patch, header pass 6).
        for pale in [false, true] {
            let config = moss_patch_config(pale, false);
            assert_eq!(config.surface, PatchSurface::Floor);
            assert_eq!(config.depth, (1, 2));
            assert_eq!(config.vertical_range, 5);
            // Full BDS replaceable lists (pass 8): the
            // polished family is back in both, cave
            // vines only in lush.
            for name in [
                "polished_granite",
                "polished_diorite",
                "polished_andesite",
            ] {
                assert!(
                    config.replaceable.contains(&name),
                    "{name} pale={pale}"
                );
            }
            if pale {
                assert_eq!(config.xz_radius, (2, 4));
                assert_eq!(config.vegetation_chance, 0.3);
                assert_eq!(config.extra_edge_chance, 0.75);
                assert!(config
                    .replaceable
                    .contains(&"pale_moss_block"));
                assert!(!config
                    .replaceable
                    .contains(&"cave_vines"));
            } else {
                assert_eq!(config.xz_radius, (4, 7));
                assert_eq!(config.vegetation_chance, 0.8);
                assert_eq!(config.extra_edge_chance, 0.3);
                assert!(config.replaceable.contains(&"tuff"));
                assert!(!config
                    .replaceable
                    .contains(&"pale_moss_block"));
                assert!(config
                    .replaceable
                    .contains(&"cave_vines"));
                assert!(config
                    .replaceable
                    .contains(&"cave_vines_plant"));
            }
            let json =
                vegetation_patch_feature_json(&config).unwrap();
            assert!(json.contains(config.ground), "{json}");
            for (name, weight) in config.vegetation {
                assert!(json.contains(name), "{json}");
                assert!(
                    json.contains(&format!(
                        "\"weight\":{weight}"
                    )),
                    "{json}"
                );
            }
        }
        let pale_json = vegetation_patch_feature_json(
            &moss_patch_config(true, false),
        )
        .unwrap();
        assert!(!pale_json.contains("azalea"), "{pale_json}");
        // Duplicates, oversized weights and non-short-id
        // names error before any RNG draw.
        let mut rng = LegacyRandom::new(5);
        let mut bad = moss_patch_config(false, false);
        bad.replaceable = &["dirt", "dirt"];
        assert!(vegetation_patch_feature_json(&bad).is_err());
        bad.replaceable = MOSS_REPLACEABLE;
        bad.vegetation = &[("moss_carpet", 1), ("moss_carpet", 2)];
        assert!(vegetation_patch_feature_json(&bad).is_err());
        bad.vegetation = &[("moss_carpet", u32::MAX)];
        assert!(vegetation_patch_feature_json(&bad).is_err());
        bad.vegetation = MOSS_VEGETATION;
        bad.ground = "9moss_block";
        assert!(vegetation_patch_feature_json(&bad).is_err());
        bad.ground = "a/b";
        assert!(horizon_vegetation_patch_cells(
            &bad, (8, 64, 8), &mut rng, ground,
        )
        .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(5).next_long()
        );
    }

    #[test]
    fn waterlogged_moss_patch_stamps_clean() {
        let out = horizon_moss_patch_cells(
            false,
            true,
            (8, 64, 8),
            &mut LegacyRandom::new(11),
            ground,
        )
        .expect("waterlogged moss patch places");
        assert!(out.placed, "{out:?}");
        // Enclosed converted ground fills with water and
        // vegetation lands in that cell; whatever the
        // sturdy approximation leaves, no Java-only
        // property survives to the stamp path.
        for cell in out.final_cells() {
            assert!(cell.pos.1 <= 64, "{cell:?}");
            assert!(
                cell.properties.iter().all(|(k, _)| {
                    !matches!(*k, "waterlogged" | "level")
                }),
                "{cell:?}"
            );
            if cell.name == "water" {
                assert!(cell.properties.is_empty(), "{cell:?}");
            }
        }
    }

    #[test]
    fn multiface_faces_allowlist_and_sculk() {
        // Only the two decoder-classifiable blocks, at
        // least one face: errors consume no RNG.
        let mut rng = LegacyRandom::new(5);
        for block in ["resin_clump", "stone", "vine"] {
            assert!(multiface_feature_json(
                block, &["stone"], 20, 0.5,
            )
            .is_err(), "{block}");
        }
        assert!(multiface_feature_json_with_faces(
            "glow_lichen",
            &["stone"],
            20,
            0.5,
            MultifaceFaces {
                floor: false,
                ceiling: false,
                wall: false,
            },
        )
        .is_err());
        assert!(horizon_multiface_cells(
            "sculk_vein", &["stone", "stone"], (8, 66, 8),
            &mut rng, ground,
        )
        .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(5).next_long()
        );
        // Wall-only JSON spells the flags out.
        let json = multiface_feature_json_with_faces(
            "glow_lichen",
            &["stone"],
            20,
            0.5,
            MultifaceFaces {
                floor: false,
                ceiling: false,
                wall: true,
            },
        )
        .unwrap();
        assert!(json.contains("\"can_place_on_floor\":false"));
        assert!(json.contains("\"can_place_on_wall\":true"));
        // Floor-only lichen on grass: spread chance 0
        // pins exactly one cell, down face = bit 1.
        let out = horizon_multiface_cells_with_faces(
            "glow_lichen",
            &["grass_block"],
            20,
            0.0,
            MultifaceFaces {
                floor: true,
                ceiling: false,
                wall: false,
            },
            (8, 64, 8),
            &mut LegacyRandom::new(5),
            ground,
        )
        .expect("floor lichen places");
        assert_eq!(out.cells.len(), 1, "{out:?}");
        assert_eq!(
            out.cells[0].properties,
            vec![("multi_face_direction_bits", "1")]
        );
        // Wall-only at the same origin finds no wall.
        let out = horizon_multiface_cells_with_faces(
            "glow_lichen",
            &["grass_block"],
            20,
            0.0,
            MultifaceFaces {
                floor: false,
                ceiling: false,
                wall: true,
            },
            (8, 64, 8),
            &mut LegacyRandom::new(5),
            ground,
        )
        .expect("wall-only lichen is not an error");
        assert!(out.cells.is_empty(), "{out:?}");
        // Sculk vein against an east wall, no spread:
        // exactly one cell, east face = bit 32.
        let wall = |x: i32, y: i32, _z: i32| {
            if x == 9 && y >= 60 {
                Some("deepslate")
            } else {
                None
            }
        };
        let out = horizon_multiface_cells_with(
            "sculk_vein",
            &["deepslate"],
            20,
            0.0,
            (8, 66, 8),
            &mut LegacyRandom::new(5),
            wall,
        )
        .expect("sculk vein places");
        assert_eq!(out.cells.len(), 1, "{out:?}");
        assert_eq!(out.cells[0].name, "sculk_vein");
        assert_eq!(
            out.cells[0].properties,
            vec![("multi_face_direction_bits", "32")]
        );
    }

    #[test]
    fn stamp_ready_hardening_strays_and_ranges() {
        let cell = |name, properties| HorizonPlacedCell {
            pos: (0, 64, 0),
            name,
            properties,
        };
        let out = stamp_ready(HorizonFeatureOutcome {
            placed: true,
            cells: vec![
                // Stamp-ready pattern + stray axis: the
                // pattern survives alone.
                cell(
                    "red_mushroom_block",
                    vec![
                        ("huge_mushroom_bits", "6"),
                        ("axis", "y"),
                    ],
                ),
                // Out-of-range pattern: default state.
                cell(
                    "brown_mushroom_block",
                    vec![("huge_mushroom_bits", "99")],
                ),
                // Valid bits + waterlogged + duplicate:
                // first valid bits survive alone.
                cell(
                    "glow_lichen",
                    vec![
                        ("multi_face_direction_bits", "32"),
                        ("waterlogged", "true"),
                        ("multi_face_direction_bits", "1"),
                    ],
                ),
                // No faces, no bits: explicit zero bits.
                cell("sculk_vein", vec![]),
                // Pale sides without `bottom` normalize;
                // stamp-ready upper bit is kept.
                cell(
                    "pale_moss_carpet",
                    vec![
                        ("north", "low"),
                        ("upper_block_bit", "1"),
                        ("waterlogged", "false"),
                    ],
                ),
                // Stamp-ready pale with bogus values is
                // value-validated, strays dropped.
                cell(
                    "pale_moss_carpet",
                    vec![
                        ("pale_moss_carpet_side_north", "bogus"),
                        ("pale_moss_carpet_side_east", "low"),
                        ("upper_block_bit", "7"),
                        ("snowy", "true"),
                    ],
                ),
                // Java-only keys drop on other writes.
                cell(
                    "grass_block",
                    vec![("snowy", "true")],
                ),
                cell(
                    "hanging_roots",
                    vec![("waterlogged", "true")],
                ),
                cell(
                    "dead_tube_coral_block",
                    vec![
                        ("waterlogged", "false"),
                        ("level", "0"),
                    ],
                ),
            ],
        });
        let props: Vec<_> =
            out.cells.iter().map(|c| &c.properties).collect();
        assert_eq!(props[0], &vec![("huge_mushroom_bits", "6")]);
        assert!(props[1].is_empty());
        assert_eq!(
            props[2],
            &vec![("multi_face_direction_bits", "32")]
        );
        assert_eq!(
            props[3],
            &vec![("multi_face_direction_bits", "0")]
        );
        assert_eq!(
            props[4],
            &vec![
                ("pale_moss_carpet_side_north", "short"),
                ("pale_moss_carpet_side_east", "none"),
                ("pale_moss_carpet_side_south", "none"),
                ("pale_moss_carpet_side_west", "none"),
                ("upper_block_bit", "1"),
            ]
        );
        assert_eq!(
            props[5],
            &vec![
                ("pale_moss_carpet_side_north", "none"),
                ("pale_moss_carpet_side_east", "short"),
                ("pale_moss_carpet_side_south", "none"),
                ("pale_moss_carpet_side_west", "none"),
                ("upper_block_bit", "0"),
            ]
        );
        assert!(props[6].is_empty() && props[7].is_empty());
        assert!(props[8].is_empty());
        // bedrock_cells never re-applies out-of-range
        // stamp-ready values over the translator.
        let raw = HorizonFeatureOutcome {
            placed: true,
            cells: vec![
                cell(
                    "glow_lichen",
                    vec![("multi_face_direction_bits", "999")],
                ),
                cell(
                    "red_mushroom_block",
                    vec![("huge_mushroom_bits", "99")],
                ),
            ],
        };
        for bedrock in bedrock_cells(&raw) {
            for (key, value) in &bedrock.bedrock_states {
                if key == "multi_face_direction_bits" {
                    assert_ne!(*value, StateValue::Int(999));
                }
                if key == "huge_mushroom_bits" {
                    assert_ne!(*value, StateValue::Int(99));
                }
            }
        }
    }

    #[test]
    fn bedrock_cells_preserve_order_and_names() {
        let out = horizon_moss_patch_cells(
            false,
            false,
            (8, 64, 8),
            &mut LegacyRandom::new(11),
            ground,
        )
        .unwrap();
        let cells = bedrock_cells(&out);
        assert_eq!(cells.len(), out.cells.len());
        for (bedrock, java) in cells.iter().zip(&out.cells) {
            assert_eq!(bedrock.pos, java.pos);
            assert_eq!(
                bedrock.name,
                format!("minecraft:{}", java.name)
            );
        }
    }

    #[test]
    fn moss_multiface_caller_reach_contract() {
        // Reach pins the snapshot box the worldgen
        // caller supplies (margin 9 covers both).
        for pale in [false, true] {
            for waterlogged in [false, true] {
                assert_eq!(
                    vegetation_patch_reach(
                        &moss_patch_config(pale, waterlogged)
                    ),
                    if pale { (5, 8) } else { (8, 8) }
                );
            }
        }
        // Per-block multiface density defaults
        // (header pass 6): lichen no floor, vein
        // full spread.
        assert!(!multiface_default_faces("glow_lichen").floor);
        assert!(multiface_default_faces("glow_lichen").ceiling);
        assert!(multiface_default_faces("glow_lichen").wall);
        assert_eq!(
            multiface_default_faces("sculk_vein"),
            MultifaceFaces::ALL
        );
        assert_eq!(multiface_default_spread("glow_lichen"), 0.5);
        assert_eq!(multiface_default_spread("sculk_vein"), 1.0);
        assert_eq!(MULTIFACE_REACH, 3);
        // BDS can-place-on lists (pass 8), exact.
        assert_eq!(
            multiface_default_can_place_on("glow_lichen"),
            ["stone", "dripstone_block", "deepslate"]
        );
        assert_eq!(
            multiface_default_can_place_on("sculk_vein"),
            [
                "stone",
                "deepslate",
                "cobbled_deepslate",
                "deepslate_tiles",
                "cracked_deepslate_tiles",
                "deepslate_bricks",
                "cracked_deepslate_bricks",
                "tuff",
            ]
        );
        assert!(multiface_default_can_place_on("vine")
            .is_empty());
        // Cave fixture: stone floor y<=63, air pocket,
        // stone ceiling y>=70. Every patch write stays
        // inside the reach box around the origin, and
        // floor moss never converts the ceiling.
        let cave = |_x: i32, y: i32, _z: i32| {
            if y <= 63 || y >= 70 {
                Some("stone")
            } else {
                None
            }
        };
        let out = horizon_moss_patch_cells(
            false,
            false,
            (8, 64, 8),
            &mut LegacyRandom::new(11),
            cave,
        )
        .expect("cave moss patch places");
        assert!(out.count("moss_block") >= 1, "{out:?}");
        assert!(out.cells.iter().all(|c| {
            (c.pos.0 - 8).abs() <= 8
                && (c.pos.1 - 64).abs() <= 8
                && (c.pos.2 - 8).abs() <= 8
                && !(c.name == "moss_block" && c.pos.1 >= 70)
        }), "{out:?}");
        // Multiface search_range is not a scan: a wall
        // five cells away is never reached, however
        // large the range, and nothing is written.
        let far_wall = |x: i32, _y: i32, _z: i32| {
            if x >= 13 { Some("stone") } else { None }
        };
        let out = horizon_multiface_cells_with(
            "glow_lichen",
            &["stone"],
            64,
            0.5,
            (8, 64, 8),
            &mut LegacyRandom::new(5),
            far_wall,
        )
        .expect("far multiface decodes");
        assert!(!out.placed && out.cells.is_empty(), "{out:?}");
        // Beside a wall it places, writes within 2.
        let near_wall = |x: i32, _y: i32, _z: i32| {
            if x >= 9 { Some("stone") } else { None }
        };
        let out = horizon_multiface_cells(
            "glow_lichen",
            &["stone"],
            (8, 64, 8),
            &mut LegacyRandom::new(5),
            near_wall,
        )
        .expect("near multiface places");
        assert!(out.count("glow_lichen") >= 1, "{out:?}");
        assert!(out.cells.iter().all(|c| {
            (c.pos.0 - 8).abs() <= 2
                && (c.pos.1 - 64).abs() <= 2
                && (c.pos.2 - 8).abs() <= 2
        }), "{out:?}");
    }

    #[test]
    fn vegetation_attempts_exhaustive_no_90_default() {
        use crate::worldgen::*;
        // All 65 BIOME_* ids, in declaration order.
        let all = [
            BIOME_OCEAN, BIOME_PLAINS, BIOME_DESERT,
            BIOME_MOUNTAINS, BIOME_FOREST, BIOME_TAIGA,
            BIOME_SWAMP, BIOME_RIVER, BIOME_FROZEN_RIVER,
            BIOME_SNOWY_PLAINS, BIOME_ICE_MOUNTAINS,
            BIOME_MUSHROOM, BIOME_BEACH,
            BIOME_DESERT_HILLS, BIOME_FOREST_HILLS,
            BIOME_TAIGA_HILLS, BIOME_WINDSWEPT_GRAVELLY_HILLS,
            BIOME_JUNGLE, BIOME_JUNGLE_HILLS,
            BIOME_SPARSE_JUNGLE, BIOME_DEEP_OCEAN,
            BIOME_STONY_SHORE, BIOME_SNOWY_BEACH,
            BIOME_BIRCH_FOREST, BIOME_BIRCH_HILLS,
            BIOME_DARK_FOREST, BIOME_SNOWY_TAIGA,
            BIOME_SNOWY_TAIGA_HILLS,
            BIOME_OLD_GROWTH_PINE,
            BIOME_OLD_GROWTH_PINE_HILLS,
            BIOME_WINDSWEPT_FOREST, BIOME_SAVANNA,
            BIOME_SAVANNA_PLATEAU, BIOME_BADLANDS,
            BIOME_WOODED_BADLANDS, BIOME_BADLANDS_PLATEAU,
            BIOME_WARM_OCEAN, BIOME_DEEP_WARM_OCEAN,
            BIOME_LUKEWARM_OCEAN,
            BIOME_DEEP_LUKEWARM_OCEAN, BIOME_COLD_OCEAN,
            BIOME_DEEP_COLD_OCEAN, BIOME_FROZEN_OCEAN,
            BIOME_DEEP_FROZEN_OCEAN, BIOME_BAMBOO_JUNGLE,
            BIOME_BAMBOO_JUNGLE_HILLS,
            BIOME_SUNFLOWER_PLAINS, BIOME_FLOWER_FOREST,
            BIOME_ICE_SPIKES, BIOME_OLD_GROWTH_SPRUCE,
            BIOME_WINDSWEPT_SAVANNA, BIOME_ERODED_BADLANDS,
            BIOME_JAGGED_PEAKS, BIOME_FROZEN_PEAKS,
            BIOME_SNOWY_SLOPES, BIOME_GROVE, BIOME_MEADOW,
            BIOME_LUSH_CAVES, BIOME_DRIPSTONE_CAVES,
            BIOME_STONY_PEAKS, BIOME_DEEP_DARK,
            BIOME_MANGROVE_SWAMP, BIOME_CHERRY_GROVE,
            BIOME_PALE_GARDEN, BIOME_OLD_GROWTH_BIRCH,
        ];
        assert_eq!(all.len(), 65);
        // No id reaches the old 90 default; meadow
        // is the densest scan biome.
        assert!(all.iter().all(|&b| {
            (0..=70).contains(&vegetation_attempts(b))
        }));
        assert_eq!(vegetation_attempts(BIOME_MEADOW), 70);
        // 31 stamping-arm biomes positive, 34 zero.
        assert_eq!(
            all.iter()
                .filter(|&&b| vegetation_attempts(b) > 0)
                .count(),
            31
        );
        // Hills share their base biome, never 90.
        for (hills, base) in [
            (BIOME_FOREST_HILLS, BIOME_FOREST),
            (BIOME_BIRCH_HILLS, BIOME_BIRCH_FOREST),
            (BIOME_TAIGA_HILLS, BIOME_TAIGA),
            (BIOME_SNOWY_TAIGA_HILLS, BIOME_SNOWY_TAIGA),
            (BIOME_JUNGLE_HILLS, BIOME_JUNGLE),
            (BIOME_BAMBOO_JUNGLE_HILLS, BIOME_BAMBOO_JUNGLE),
            (BIOME_OLD_GROWTH_PINE_HILLS,
             BIOME_OLD_GROWTH_PINE),
        ] {
            assert_eq!(
                vegetation_attempts(hills),
                vegetation_attempts(base),
                "hills {hills} vs base {base}"
            );
            assert!(vegetation_attempts(hills) > 0);
        }
        // Existing explicit values preserved.
        assert_eq!(vegetation_attempts(BIOME_JUNGLE), 60);
        assert_eq!(vegetation_attempts(BIOME_SPARSE_JUNGLE), 40);
        assert_eq!(vegetation_attempts(BIOME_PLAINS), 45);
        assert_eq!(vegetation_attempts(BIOME_FLOWER_FOREST), 60);
        assert_eq!(vegetation_attempts(BIOME_FOREST), 35);
        assert_eq!(vegetation_attempts(BIOME_DARK_FOREST), 30);
        assert_eq!(vegetation_attempts(BIOME_CHERRY_GROVE), 50);
        assert_eq!(
            vegetation_attempts(BIOME_OLD_GROWTH_BIRCH), 35);
        // No-arm biomes and unknown ids: zero, so
        // they cannot inflate veg_max or burn draws.
        for b in [
            BIOME_OCEAN, BIOME_DESERT, BIOME_DESERT_HILLS,
            BIOME_BADLANDS, BIOME_WINDSWEPT_GRAVELLY_HILLS,
            BIOME_MUSHROOM, BIOME_SNOWY_PLAINS,
            BIOME_JAGGED_PEAKS, BIOME_LUSH_CAVES,
            BIOME_DEEP_DARK, -1, 999,
        ] {
            assert_eq!(vegetation_attempts(b), 0, "biome {b}");
        }
        // Coral snapshot contract (pass 7).
        assert_eq!(CORAL_SNAPSHOT_RADIUS, 8);
        assert_eq!(CORAL_SNAPSHOT_TOP, 10);
        // Mushroom snapshot contract (pass 8): top
        // covers the doubled height 12 cap at
        // origin+12 = height+13.
        assert_eq!(HUGE_MUSHROOM_SNAPSHOT_RADIUS, 4);
        assert_eq!(HUGE_MUSHROOM_SNAPSHOT_TOP, 13);
    }

    #[test]
    fn coral_json_and_multiface_blocks_are_exact() {
        // `coral_feature_json` is the only coral entry
        // shape: tree/claw differ only in the feature
        // type, both filter on water, and neither leaks
        // the other kind.
        let tree = coral_feature_json(false);
        assert!(tree.contains(
            "\"type\":\"minecraft:coral_tree\""),
            "{tree}");
        assert!(!tree.contains("coral_claw"), "{tree}");
        let claw = coral_feature_json(true);
        assert!(claw.contains(
            "\"type\":\"minecraft:coral_claw\""),
            "{claw}");
        assert!(!claw.contains("coral_tree"), "{claw}");
        for json in [&tree, &claw] {
            assert!(json.contains(
                "\"blocks\":\"minecraft:water\""),
                "{json}");
            assert!(json.contains("matching_blocks"),
                    "{json}");
        }
        assert_eq!(MULTIFACE_BLOCKS,
                   ["glow_lichen", "sculk_vein"]);
    }
}
