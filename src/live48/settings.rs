//! live48 lane: vendored Horizon noise settings
//! (`crates/horizon-world/src/worldgen/settings.rs`, 45 lines:
//! `NoiseSettings { min_y, height }` with `new` / `create` /
//! `from_json` / `clamp_to_height`), read together with
//! `crates/horizon-world/src/worldgen/generator/noise_settings.rs`
//! (227 lines, the full `NoiseGeneratorSettings` decode).
//!
//! Version check first:
//! - Vendored Horizon is Java Edition 26.3:
//!   `crates/horizon-core/src/version.rs` — `VERSION_ID = "26.3"`,
//!   `PROTOCOL_VERSION = 777`, `DATA_VERSION = 5023`; the vendored
//!   file's own header says "Vertical terrain bounds used by Java
//!   Edition 26.3".
//! - This server targets Bedrock 1.21.50, protocol 766
//!   (`Cargo.toml` description).
//! What crosses that boundary here is only the version-stable
//! datum: an overworld noise column of `min_y = -64`,
//! `height = 384` (top block 319, 24 sections, sub-chunk
//! `-4..=19`), which is exactly what the live Bedrock code already
//! hard-codes (`src/density.rs` `MIN_Y`/`MAX_Y`, `src/worldgen.rs`
//! `MIN_Y`/`MAX_Y`/`SUBCHUNKS`). No 26.3 protocol, data version,
//! block, biome or datapack value is imported by this file, and
//! nothing here claims the 26.3 terrain constants equal BDS
//! 1.21.50 beyond that shared column shape. A BDS diff is still
//! owed for any generated output; this module generates nothing.
//!
//! Why a wrapper at all, and why it is not the deleted tautology:
//! an earlier lane removed a `NoiseSettings`/`VerticalAnchor`
//! datum round-trip from `src/worldgen.rs` because it constructed
//! a Horizon value from local constants and read the same
//! constants back (see that file's header). This wrapper must not
//! be wired that way. Its only value is as the single validated
//! source for the density grid geometry that `src/density.rs`
//! used to re-derive from scattered literals (`MIN_Y`,
//! `MAX_Y`, `HEIGHT`, the `(y - MIN_Y) + (lx + lz * 16) * HEIGHT`
//! index, the `DensityVolume` size/origin, the 4x8x4 noise-cell
//! counts): construction goes through Horizon's own `create` /
//! `from_json` validation (16-alignment of height and minimum,
//! wrapped upper bound `<= 2032`, JSON field ranges
//! `min_y in -2032..=2031`, `height in 0..=4064`), and
//! `clamp_to_height` is Horizon's exact
//! `clampToHeightAccessor` semantics, including the negative
//! height a disjoint accessor range produces (not clamped to
//! zero). If the integrator only reads `min_y`/`height` back
//! into the same literals, delete this file instead.
//!
//! BLOCKED, with grep proof: the full `NoiseGeneratorSettings`
//! (noise range distinct from the level/build range, sea level,
//! default block/fluid, legacy random source,
//! disable-mob-generation, noise router, debug density functions,
//! aquifers, material rule, spawn target) cannot be wrapped from
//! this crate. In the vendored tree,
//! `grep -rn "DecodedNoiseSettings|decode_noise_settings|mod noise_settings|struct Settings"`
//! over `crates/horizon-world/src/worldgen/generator.rs` and
//! `.../generator/noise_settings.rs` shows:
//! `mod noise_settings;` is private (generator.rs:151),
//! `DecodedNoiseSettings` and `GeneratorData::decode_noise_settings`
//! are `pub(super)` (noise_settings.rs:4 and :55), and the
//! resolved `struct Settings` is private (generator.rs:367).
//! Only `worldgen::settings::NoiseSettings` is public
//! (`pub mod settings;`, worldgen.rs:70). So sea level stays the
//! local datum it already is (`src/config.rs` `SEA_LEVEL = 63`,
//! `src/density.rs` `AQUIFER_SEA_LEVEL = 63`); this file does not
//! fake a sea-level/default-block/router field it cannot read.
//! Unblocking the full settings requires a vendored-crate change
//! (make `DecodedNoiseSettings` + `decode_noise_settings` public),
//! which is outside this lane's edit scope.
//!
//! LIVE IN DENSITY (pass 3, 2026-12-16; grep proof:
//! `grep -rn "live48::settings" src/` outside this file hits only
//! `src/density.rs` -- the import at :247 plus header/doc
//! mentions). That caller is the tautology check, and it passes
//! narrowly: `density.rs` does not merely read `min_y`/`height`
//! back into the same literals -- `MIN_Y`/`MAX_Y` alias
//! `OVERWORLD.min_y()`/`max_y()`, both `DensityVolume`
//! constructions use `volume_size()`/`volume_origin(cx, cz)`
//! (density.rs:1757 and :2151), the grid allocation is
//! `grid_len()` (:1762), `ChunkDensity::density` indexes via
//! `grid_index(..)` (:1788), and the aquifer surface-level
//! clamp caps at `exclusive_top()` (:1957/:1959; the
//! preliminary scan itself is the router root since wave5,
//! not a local loop over this column). The scattered
//! literals and the hand-written index formula in that file are
//! gone, so this is the single geometry authority there. Honest
//! limits: (1) the preset itself is still a local `-64`/`384`
//! datum -- no BDS or datapack value is read at runtime, so the
//! win is one validated authority, not new data; (2) the
//! worldgen second authority is resolved (group E,
//! 2026-12-16): `worldgen::MIN_Y`/`MAX_Y`/`SUBCHUNKS` alias
//! `OVERWORLD.min_y()`/`max_y()`/`section_count()` (the
//! hand-written `(y - MIN_Y) / 16` formulas remain, now over
//! the single authority); (3) the rest of this API
//! (`create` / `from_json` /
//! `clamp_to_height` / `contains` / `clamp_y` / section and cell
//! counts) has no production caller yet -- unit-tested here,
//! not live, and not to be counted as wired.
//!
//! Pass 4 (2026-12-16, geometry-authority hardening, this file
//! only, no cargo by lane rule -- candidate, not
//! live/phone-verified): the derived geometry no longer assumes
//! a 16-aligned, non-wrapping column, because two reachable
//! inputs break that assumption. (a) `clamp_to_height` results
//! are unaligned whenever the accessor is (e.g. clamping the
//! overworld to `1..128` yields `min_y = 1`, `height = 127`,
//! spanning sections `0..=7`); the old `height / 16` section
//! count said 7 and `max_section` said 6, and `height / 8` left
//! the top 7 blocks outside every noise cell. Section geometry
//! is now derived from the absolute section grid
//! (`max_section - min_section + 1`) and `cell_count_y` covers
//! the column (ceil). (b) Horizon `create` accepts wrapping
//! columns (only the wrapped upper bound is checked: `min_y =
//! 2_147_483_632`, `height = 16` passes), for which the old
//! `contains` (comparing against the wrapped exclusive top)
//! contained nothing while `max_y` named a real top block, and
//! `clamp_y` could return a wrapped negative. `contains` /
//! `clamp_y` / section bounds now use exact `i64` interval
//! arithmetic; `exclusive_top` / `max_y` keep Horizon's wrapping
//! semantics for the live caller, with `checked_exclusive_top` /
//! `checked_max_y` returning `None` when the geometric value
//! does not fit `i32`. Also added for the worldgen lane's
//! duplicated formulas: `section_index` / `subchunk_offset` /
//! `local_y`, and `checked_grid_len` / `checked_volume_size`
//! mirroring `DensityVolume::new` acceptance (positive height,
//! total cells `<= i32::MAX`) so an absurd column fails as
//! `None` here instead of a saturating `grid_len` allocation or
//! a volume-construction panic there. None of this changes the
//! overworld preset's values (pinned by test); no new production
//! caller is claimed.
//!
//! Pass 5 (2026-12-16, next-pass audit, this file only, no
//! cargo by lane rule -- candidate, not live/phone-verified):
//! two more geometry inconsistencies of the pass-4 shape.
//! (a) `cell_count_y` was still the relative `ceil(height/8)`
//! while `section_count` had moved to the absolute grid: a
//! column `7..=8` crosses an 8-block cell boundary and spans
//! 2 absolute cells, but the relative count said 1 (the
//! preliminary-scan probes in the router root are absolute
//! multiples of 8, so absolute is the grid that matters here).
//! It now spans `min_cell_y..=max_cell_y` on the absolute
//! 8-grid, with `cell_index_y` pinning the mapping; aligned
//! columns (incl. the overworld, 48) are unchanged. (b)
//! Horizon's `clamp_to_height` is wrapping arithmetic, so for
//! a wrapping column or accessor it is not an intersection at
//! all: clamping the overworld to accessor
//! `(2_147_483_632, 16)` (disjoint, above `i32::MAX`'s
//! neighbourhood) returned that accessor unchanged with
//! positive height, i.e. a phantom column containing
//! `i32::MAX`. The verbatim method stays (Horizon semantics,
//! documented as such); `checked_clamp_to_height` is the exact
//! `i64` intersection, `None` only when the resulting
//! (possibly negative) height does not fit `i32`. Grep this
//! pass: neither `cell_count_y` nor either clamp has a
//! production caller (`grep -rn` over `src/` outside this file
//! is empty for both), so this is hardening of a narrow API,
//! not live wiring; the full-settings block above and the
//! worldgen second authority are unchanged.
//!
//! Pass 6 (2026-12-16, P1 test-fix lane for
//! `unaligned_clamp_geometry_covers_the_whole_column`, this
//! file only, no cargo by lane rule): that test was the first
//! P1 group with no supervisor/fix document. It pinned the
//! absolute cell/section indices at both column edges exactly,
//! so a regression to relative counting fails on the index
//! mapping too, not only on the counts. Its root-cause note
//! was incomplete; see pass 7. Rust rerun in the integrator's
//! cargo slot is still owed; nothing here claims the test
//! green.
//!
//! Pass 7 (2026-12-16, test-fix lane 3, same P1 test, this
//! file only, no cargo by lane rule): the actual root cause,
//! found by replaying the vendored clamp arithmetic exactly.
//! The test called `clamp_to_height(1, 128)` expecting the
//! column `1..=127`, but the second argument is the accessor
//! *height*, not its exclusive top: Horizon's intersection
//! (`crates/horizon-world/.../settings.rs` `clamp_to_height`:
//! `min_y = max(..)`, `upper = min(min_y + height,
//! accessor_minimum + accessor_height)`) yields
//! `(min_y = 1, height = 128)`, i.e. `1..=128`, 9 sections,
//! 17 cells -- so the `(1, 127)` assertion could never pass
//! against correct production code, pass-4/5 absolute
//! geometry or not. Production was right; the test input was
//! wrong. The call now passes height `127` for the intended
//! `1..128` accessor range, and every original assertion
//! (8 sections, 16 cells, edge indices, the `-63..=-48`
//! column) is kept unchanged -- nothing weakened, no
//! production code touched. Verified by exact offline replay
//! of the vendored formula; Rust rerun by name in the
//! integrator's cargo slot is still owed, and this is not
//! phone-verified.
//!
//! Pass 8 (2026-12-16, test-fix lane, same test, this file
//! only, no cargo by lane rule): `docs/logs/bh-test-full4.log`
//! still lists this test failing (`left: (1, 128)`,
//! `right: (1, 127)`, panic at the old line 799), but that
//! binary predates the pass-7 fix: the log ends 01:06:04 UTC
//! after 3115.80s of test execution, so execution started by
//! ~00:14:08 UTC (compile earlier still), while this file's
//! pass-7 edit landed 00:18:59 UTC, with the test then at
//! line 827 calling `clamp_to_height(1, 127)`. Re-verified by
//! exact offline replay of the vendored clamp plus the
//! absolute section/cell geometry: old input `(1, 128)`
//! yields `(1, 128)`; new input `(1, 127)` yields `(1, 127)`,
//! `1..=127`, sections `0..=7` (8), cells `0..=15` (16), and
//! the `-63..=-48` column spans sections `-4..=-3` (2) and
//! cells `-8..=-6` (3) -- every assertion in the test holds,
//! none weakened, no production code touched. The owed proof
//! is unchanged: rerun this test by name in the integrator's
//! cargo slot; until then it is candidate, not green, and not
//! phone-verified.
//!
//! Pass 9 (2026-12-16, BH-fix-settings lane, this file only,
//! no cargo by lane rule): per
//! `docs/SUPERVISOR_C2_TEST4_TAIL_FAILS.md` section 3
//! ("already fixed on disk post-binary; rerun only") and the
//! full4 panic itself (`bh-test-full4.log:2541-2544`, old line
//! 799, `left: (1, 128)`, `right: (1, 127)`), no production
//! or expectation change was needed or made. The one edit is
//! the guard pin the audit-freeze triage proposed: the test
//! now also asserts the original failing input
//! `clamp_to_height(1, 128)` yields exactly `(1, 128)`,
//! `1..=128`, 9 sections, 17 cells, edge indices included --
//! strictly stronger, nothing weakened. Re-verified by exact
//! offline replay of the vendored formula plus absolute
//! geometry for both inputs and the `-63..=-48` column. Rust
//! rerun by name in the integrator's cargo slot is still the
//! only proof of green; not phone-verified.
//!
//! Pass 10 (2026-12-16, re-verify lane, same test, this file
//! only, no cargo by lane rule): root cause re-confirmed
//! against the vendored formula itself
//! (`crates/horizon-world/src/worldgen/settings.rs:37-44`:
//! `upper = min(min_y + height, accessor_minimum +
//! accessor_height)`) -- the second argument is accessor
//! height, so the full4 panic (`left: (1, 128)`,
//! `right: (1, 127)`, old line 799) was a wrong test input,
//! not a production bug, and that binary predates the pass-7
//! input fix already on disk. Exact offline replay:
//! `clamp_to_height(1, 127)` -> `(1, 127)`, sections `0..=7`
//! (8), cells `0..=15` (16); guard input `(1, 128)` ->
//! `(1, 128)`, sections `0..=8` (9), cells `0..=16` (17);
//! `-63..=-48` -> sections `-4..=-3` (2), cells `-8..=-6`
//! (3). Every assertion in the test holds; no production or
//! expectation change made, nothing weakened. Rust rerun by
//! name in the integrator's cargo slot remains the only
//! proof of green; not phone-verified.
//!
//! Pass 11 (2026-12-16, clamp zero-execution lane, this file
//! only, no cargo by lane rule -- candidate, not
//! live/phone-verified): re-grep this pass confirms the
//! supervisor verdict: outside this file `live48::settings`
//! is consumed only by `src/density.rs:1303` and
//! `src/worldgen.rs:1332-1335` (the `OVERWORLD` geometry
//! authority), and `clamp_to_height` /
//! `checked_clamp_to_height` have zero callers in `src/`.
//! The in-file root cause: `clamp_to_height` was the only
//! non-`const` geometry method, so a clamped column could
//! not join the const authority chain (`OVERWORLD` ->
//! `MIN_Y`/`MAX_Y`/`SUBCHUNKS`) that production actually
//! executes; a per-chunk runtime clamp call would be fake
//! wiring, since the dimension build ranges are constants.
//! Fix here: `clamp_to_height` is now `const`, its body the
//! vendored wrapping formula copied verbatim (the vendored
//! method is not `const`, so delegation cannot be), with a
//! test pinning exact agreement with the vendored method
//! over wrapping/disjoint/extreme inputs; and the Bedrock
//! nether/end columns are const presets `NETHER` / `END`
//! derived by clamping `OVERWORLD` to their build ranges
//! (`0..=127`, `0..=255` -- the ranges
//! `dimensions::dimension_y_range` pins by test), mirroring
//! Horizon's flat pipeline, which clamps the overworld
//! noise range to the level's build range
//! (`generator/flat.rs:177`). Provenance limit: the accessor
//! literals `(0, 128)` / `(0, 256)` are local Bedrock build
//! ranges, not datapack reads. This still has NO production
//! caller: it becomes live only when the integrator applies
//! the shared-file patch from this lane's report (server
//! `dimension_heights` literals and dimensions
//! `y_max`/`top_y`/`sub_ys`/`biome_subs` literals replaced
//! by these presets, deleting those duplicates). Until
//! then clamp executes only in const-eval of the presets
//! and in unit tests; do not count settings fully live.
//!
//! Pass 12 (2026-12-16, re-grep lane, this file only, no
//! cargo by lane rule -- candidate, not phone-verified):
//! pass 11's "zero callers" is now stale for
//! `clamp_to_height` itself. Production caller, verified by
//! grep this pass: `src/worldgen.rs` `ChunkData::
//! bridge_column()` calls `OVERWORLD.clamp_to_height(
//! feature_region::BRIDGE_MIN_Y, BRIDGE_HEIGHT)` and both
//! `ChunkData::block_at` and `ChunkData::set_block` bound
//! every read/write through the clamped column's
//! `min_y()`/`height()` (output effect: out-of-column
//! reads return air, writes are dropped); `block_at` in
//! turn has production callers (e.g. `src/server.rs`
//! chunk block reads). Both ranges are `-64`/`384` today,
//! so the intersection is the whole column -- the clamp
//! is executed and output-bounding, not yet
//! output-changing. Still zero production callers:
//! `checked_clamp_to_height`, `NETHER`, `END` (grep over
//! `src/` outside this file: no `settings::NETHER` /
//! `settings::END`). Exact remaining wiring for the
//! integrator (shared files, outside this lane): in
//! `src/server.rs` `dimension_heights`, replace the
//! literal arms `(0, 127)` / `(0, 255)` with
//! `crate::live48::settings::NETHER.build_range()` /
//! `...::END.build_range()` and the fallback with
//! `...::OVERWORLD.build_range()` (identical tuples,
//! pinned by test below), deleting the duplicated
//! literals; `dimensions::dimension_y_range` stays on
//! Horizon `dimension_facts` and must not be re-pointed
//! here. Run4's `unaligned_clamp_geometry_covers_the_
//! whole_column` failure remains the pre-pass-7 binary
//! (pass 8/9/10); re-verified by offline replay this
//! pass: `(1, 127)` -> `(1, 127)`, 8 sections, 16 cells;
//! guard `(1, 128)` -> `(1, 128)`, 9 sections, 17 cells.
//! No expectation weakened. In-file hardening this pass:
//! the const Horizon-create validation now covers all
//! three presets, not only `OVERWORLD`, and `build_range`
//! is the single `(min_y, max_y)` entry the wiring above
//! consumes. Fully-live still requires that wiring plus
//! supervisor confirmation and a cargo rerun by name.
//!
//! Pass 13 (2026-12-16, re-grep lane, this file only, no
//! cargo by lane rule -- candidate, not phone-verified):
//! pass 12's remaining wiring is DONE and caller-verified
//! by grep this pass, so `NETHER`/`END` are no longer
//! uncalled: `src/server.rs` `dimension_heights` (whose
//! caller bounds block placement by its `(lo_y, hi_y)`)
//! returns `NETHER.build_range()` / `END.build_range()` /
//! `OVERWORLD.build_range()`; the duplicated literal arms
//! are deleted there. With worldgen `bridge_column`'s
//! `clamp_to_height` (pass 12), clamp and all three
//! presets now execute in production with output effect
//! (placement y bounds; block read/write bounds).
//! Remaining duplicated dimension geometry, for the
//! integrator (shared file `src/dimensions.rs`, outside
//! this lane; exact patch in this lane's report):
//! `generate_dimension_chunk`'s `y_max` literal pair
//! (127/255) and nether `top_y = 127`, and
//! `dimension_chunk_payload`'s `sub_ys` `(0..8)` and
//! `biome_subs` 8/16 literals. In-file support added so
//! that patch is entry-for-literal with identical output:
//! `section_range()` (the `(min_section, max_section)`
//! pair `sub_ys` enumerates) and `checked_build_range()`
//! (the honest `build_range` for empty/wrapping columns,
//! which the raw form cannot tell from a real range).
//! `dimensions::dimension_y_range` still stays on Horizon
//! `dimension_facts` (pass 12) -- do not re-point it here,
//! and its nether `max_y = 127` Bedrock-ceiling override
//! is dimension-type harmonization, not this column.
//! Still zero production callers (grep, this pass):
//! `checked_clamp_to_height`, this wrapper's
//! `create`/`from_json`, cell geometry. Fully-live still
//! requires the dimensions patch above plus supervisor
//! confirmation and a cargo rerun by name.
//!
//! Pass 14 (2026-12-16, G5 EDIT lane, no cargo by lane
//! rule): the dimensions patch above is DONE --
//! generate_dimension_chunk y_max/top_y and
//! dimension_chunk_payload sub_ys/biome_subs/sub offset
//! now read NETHER/END/OVERWORLD presets
//! (max_y/section_range/section_count/min_section), and
//! worldgen cave_biome_quart uses
//! subchunk_offset/local_y instead of hand formulas.
//! Remaining zero-caller surface demoted honestly:
//! create/from_json/horizon/checked_*/cell geometry and
//! the From impls are g5-tests-only; new/max_section/
//! section_index are private internal helpers. Production
//! surface is exactly the preset geometry callers execute
//! (density/worldgen/server/dimensions). Full
//! NoiseGeneratorSettings still BLOCKED above (vendored
//! private); BDS diff + phone test + supervisor verdict
//! still owed -- not claimed fully live here.
//!
//! Pass 15 (2026-12-17, F53 lane, this file only, no cargo
//! by lane rule -- candidate, not phone-verified): defect
//! was in the section-range contract, not the presets.
//! `section_range`'s empty convention (`hi = lo - 1`) makes
//! the one production consumer pattern -- dimensions'
//! `top_y.div_euclid(16).clamp(lo, hi)` -- panic for an
//! empty column (`i32::clamp` requires `lo <= hi`) and
//! forces that caller to hand-derive section geometry
//! outside this authority. `clamped_section_index` is the
//! safe entry: section of `clamp_y(y)`, `None` for an
//! empty column, identical to the dimensions formula for
//! every preset/y (pinned by test, extremes included).
//! Integrator patch owed (shared file, outside this lane):
//! in `dimension_chunk_payload` replace the
//! `div_euclid(16).clamp(lo, hi)` line with
//! `column.clamped_section_index(chunk.top_y).unwrap_or(lo)`
//! (presets are never `None`; output identical). Also
//! fixed two stale claims: NETHER's "production caller
//! owed" (wired pass 13/14) and `checked_clamp_to_height`'s
//! agreement scope (far-disjoint verbatim wraps to a
//! phantom positive height even when neither top wraps;
//! now pinned by test).

use horizon_world::worldgen::settings::NoiseSettings;

/// Re-exported so callers of [`BedrockNoiseSettings::create`] /
/// [`BedrockNoiseSettings::from_json`] need not name
/// `horizon-world` for the error type.
#[cfg(all(test, feature = "g5-tests"))]
pub use horizon_world::worldgen::DecodeError;

/// Bedrock-side view of Horizon's [`NoiseSettings`]: one noise
/// column (`min_y`, `height`) plus the density-grid geometry
/// derived from it. The inner value is Horizon's own type, so
/// validation and clamping are vendored code, not a local copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockNoiseSettings {
    inner: NoiseSettings,
}

/// The live overworld noise column: `min_y = -64`,
/// `height = 384`, top block 319. Built with the unchecked record
/// constructor because Horizon's `create` is not `const`; the
/// compile-time assertion below mirrors `create`'s three checks
/// exactly (wrapped upper bound `<= 2032`, then height and
/// minimum 16-alignment, vendored
/// `crates/horizon-world/src/worldgen/settings.rs:20-31`), so a
/// preset drift into an invalid column fails the production
/// build, not only the test
/// `overworld_preset_passes_horizon_validation`, which still
/// proves this exact pair passes Horizon's real `create`.
pub const OVERWORLD: BedrockNoiseSettings = BedrockNoiseSettings {
    inner: NoiseSettings::new(-64, 384),
};

/// The Bedrock nether column: `min_y = 0`, `height = 128`,
/// top block 127, 8 sections (`0..=7`). Derived, not a second
/// literal pair: Horizon's `clampToHeightAccessor` of the
/// overworld noise column to the nether build range, the
/// same operation Horizon's flat pipeline performs when a
/// level's build range is narrower than the overworld noise
/// range (`generator/flat.rs` `flat_pipeline_of_type`). The
/// accessor `(0, 128)` is the local Bedrock build-range
/// datum (`dimensions::dimension_y_range(DIM_NETHER)` pins
/// `(0, 127)`); no datapack value is read. Production
/// callers: server `dimension_heights` and dimensions
/// chunk generation/payload (pass 13/14 header).
pub const NETHER: BedrockNoiseSettings = OVERWORLD.clamp_to_height(0, 128);

/// The Bedrock end column: `min_y = 0`, `height = 256`, top
/// block 255, 16 sections (`0..=15`). Derived exactly like
/// [`NETHER`], clamped to the end build range
/// (`dimensions::dimension_y_range(DIM_END)` pins `(0, 255)`).
pub const END: BedrockNoiseSettings = OVERWORLD.clamp_to_height(0, 256);

const _: () = {
    // All three presets, not only OVERWORLD: a drift in the
    // clamp accessors above must fail the production build
    // the same way, mirroring Horizon's `create` checks.
    let presets = [OVERWORLD, NETHER, END];
    let mut i = 0;
    while i < presets.len() {
        assert!(presets[i].min_y().wrapping_add(presets[i].height()) <= 2032);
        assert!(presets[i].height() % 16 == 0);
        assert!(presets[i].min_y() % 16 == 0);
        assert!(presets[i].height() > 0);
        i += 1;
    }
};

impl BedrockNoiseSettings {
    /// Unchecked, exactly like Horizon's record constructor: no
    /// bounds or alignment check. Prefer [`Self::create`] for
    /// anything not a compile-time preset.
    const fn new(min_y: i32, height: i32) -> Self {
        Self {
            inner: NoiseSettings::new(min_y, height),
        }
    }

    /// Horizon's `create` helper: wrapped upper bound `<= 2032`
    /// first, then height 16-alignment, then minimum
    /// 16-alignment. Note the wrapping check is Horizon's (Java)
    /// semantics, kept verbatim rather than "fixed" locally.
    #[cfg(all(test, feature = "g5-tests"))]
    pub fn create(min_y: i32, height: i32) -> Result<Self, DecodeError> {
        Ok(Self {
            inner: NoiseSettings::create(min_y, height)?,
        })
    }

    /// Horizon's JSON codec for `{"min_y": .., "height": ..}`,
    /// with its stricter field ranges (`min_y in -2032..=2031`,
    /// `height in 0..=4064`) applied before `create`.
    #[cfg(all(test, feature = "g5-tests"))]
    pub fn from_json(json: &str) -> Result<Self, DecodeError> {
        Ok(Self {
            inner: NoiseSettings::from_json(json)?,
        })
    }

    /// The vendored value itself, for callers that must hand a
    /// `NoiseSettings` to other Horizon code.
    #[cfg(all(test, feature = "g5-tests"))]
    pub const fn horizon(self) -> NoiseSettings {
        self.inner
    }

    pub const fn min_y(self) -> i32 {
        self.inner.min_y
    }

    pub const fn height(self) -> i32 {
        self.inner.height
    }

    /// Exclusive top: `min_y + height` with Java wrapping, as in
    /// Horizon's accessor arithmetic. For a validated column this
    /// is the first y above the world (320 for the overworld).
    /// Wrapping is Horizon's semantics, kept for the live caller;
    /// for a column whose geometric top leaves `i32` (reachable
    /// through `create`'s wrapped-bound check) this wraps, and
    /// [`Self::checked_exclusive_top`] is the honest form.
    pub const fn exclusive_top(self) -> i32 {
        self.inner.min_y.wrapping_add(self.inner.height)
    }

    /// Geometric exclusive top, or `None` when `min_y + height`
    /// does not fit `i32`. Exact (no wrap) for every column.
    #[cfg(all(test, feature = "g5-tests"))]
    pub const fn checked_exclusive_top(self) -> Option<i32> {
        let top = self.inner.min_y as i64 + self.inner.height as i64;
        if top >= i32::MIN as i64 && top <= i32::MAX as i64 {
            Some(top as i32)
        } else {
            None
        }
    }

    /// Inclusive top block: `exclusive_top - 1` (319 for the
    /// overworld). Meaningful only when `height > 0` and the
    /// geometric top fits `i32`; a zero/negative-height column
    /// (possible after [`Self::clamp_to_height`] on a disjoint
    /// range) has no top block and this returns `min_y - 1` or
    /// lower, unclamped, matching Horizon's no-clamp stance, and
    /// a wrapping column returns the wrapped value. Use
    /// [`Self::checked_max_y`] when either case must be told
    /// apart from a real top block.
    pub const fn max_y(self) -> i32 {
        self.exclusive_top().wrapping_sub(1)
    }

    /// Geometric top block, or `None` when the column is empty
    /// (`height <= 0`) or its top block does not fit `i32`.
    #[cfg(all(test, feature = "g5-tests"))]
    pub const fn checked_max_y(self) -> Option<i32> {
        if self.inner.height <= 0 {
            None
        } else {
            // Direct, not checked_exclusive_top() - 1: the top
            // block can fit i32 (i32::MAX) while the exclusive
            // top above it does not.
            let top = self.inner.min_y as i64 + self.inner.height as i64 - 1;
            if top <= i32::MAX as i64 {
                Some(top as i32)
            } else {
                None
            }
        }
    }

    /// Inclusive `(min_y, max_y)` build range: the tuple
    /// shape `src/server.rs` `dimension_heights` returns
    /// today from duplicated literals. This is the single
    /// entry that wiring consumes (see pass-12 header);
    /// meaningful only for a positive-height column whose
    /// top fits `i32` (all three presets), same caveat as
    /// [`Self::max_y`].
    pub const fn build_range(self) -> (i32, i32) {
        (self.inner.min_y, self.max_y())
    }

    /// [`Self::build_range`] when it names a real range, else
    /// `None`: empty (`height <= 0`) and wrapping-top columns
    /// have no `(min_y, max_y)` tuple, and the raw form would
    /// hand back an inverted/wrapped pair indistinguishable
    /// from a narrow real range. Presets are `Some` (pinned
    /// by test); use this for any non-preset column.
    #[cfg(all(test, feature = "g5-tests"))]
    pub const fn checked_build_range(self) -> Option<(i32, i32)> {
        match self.checked_max_y() {
            Some(max_y) => Some((self.inner.min_y, max_y)),
            None => None,
        }
    }

    /// Whether `y` is a block y inside this column. A
    /// zero/negative-height column contains nothing. Exact
    /// `i64` interval arithmetic, not a comparison against the
    /// wrapping [`Self::exclusive_top`]: a `create`-accepted
    /// wrapping column (`min_y = 2_147_483_632`, `height = 16`)
    /// really contains `i32::MAX`, and the wrapped comparison
    /// said it contained nothing.
    pub const fn contains(self, y: i32) -> bool {
        self.inner.height > 0
            && y as i64 >= self.inner.min_y as i64
            && (y as i64) < self.inner.min_y as i64 + self.inner.height as i64
    }

    /// Clamp `y` into the column's block range. For a
    /// non-positive height there is nothing to clamp into, so
    /// `min_y` is returned rather than panicking on an inverted
    /// range. The upper end is the geometric top capped at
    /// `i32::MAX`, never the wrapped [`Self::max_y`] (which is
    /// negative for a wrapping column and would clamp every
    /// in-column y down to it).
    pub const fn clamp_y(self, y: i32) -> i32 {
        if self.inner.height <= 0 || y < self.inner.min_y {
            self.inner.min_y
        } else {
            let top = self.inner.min_y as i64 + self.inner.height as i64 - 1;
            if y as i64 > top {
                // top >= min_y here, and y > top with y an i32
                // means top fits i32.
                top as i32
            } else {
                y
            }
        }
    }

    /// Horizon's `clampToHeightAccessor`: intersect this column
    /// with an accessor range (`accessor_minimum`,
    /// `accessor_height`), e.g. a Bedrock build range. Disjoint
    /// ranges yield a negative height, exactly as vendored; the
    /// grid methods below treat that as an empty column instead
    /// of allocating or indexing into it.
    ///
    /// `const`, unlike the vendored method, so clamped columns
    /// can be const presets ([`NETHER`], [`END`]) in the same
    /// authority chain as [`OVERWORLD`]; delegation cannot be
    /// const, so the body is the vendored wrapping formula
    /// copied verbatim (`min_y = max(..)`, `upper = min(..)`
    /// over wrapping sums, height `upper - min_y` wrapping).
    /// The test `clamp_to_height_const_matches_vendored_exactly`
    /// pins exact agreement with the vendored method,
    /// wrapping and disjoint cases included; if the vendored
    /// formula ever changes, that test is the tripwire.
    pub const fn clamp_to_height(self, accessor_minimum: i32, accessor_height: i32) -> Self {
        let min_y = if self.inner.min_y > accessor_minimum {
            self.inner.min_y
        } else {
            accessor_minimum
        };
        let self_top = self.inner.min_y.wrapping_add(self.inner.height);
        let accessor_top = accessor_minimum.wrapping_add(accessor_height);
        let upper = if self_top < accessor_top {
            self_top
        } else {
            accessor_top
        };
        Self::new(min_y, upper.wrapping_sub(min_y))
    }

    /// Exact `i64` intersection with an accessor range: the
    /// checked counterpart of [`Self::clamp_to_height`]. The
    /// verbatim Horizon form is wrapping arithmetic, so for a
    /// wrapping column or accessor it is not an intersection at
    /// all -- clamping the overworld to accessor
    /// `(2_147_483_632, 16)` returns that accessor unchanged
    /// with positive height, a phantom column containing
    /// `i32::MAX`, where the exact intersection is disjoint
    /// with a negative height. Disjoint ranges keep Horizon's
    /// negative-height convention (never clamped to zero);
    /// `None` only when that resulting height does not fit
    /// `i32` (possible for far-disjoint ranges, e.g. a column
    /// at `i32::MAX` clamped to an accessor at `i32::MIN`,
    /// where the verbatim form wraps to a phantom height of
    /// 1 even though neither top wraps). Agrees with
    /// [`Self::clamp_to_height`] exactly whenever neither
    /// top wraps and the resulting height fits `i32`.
    #[cfg(all(test, feature = "g5-tests"))]
    pub const fn checked_clamp_to_height(
        self,
        accessor_minimum: i32,
        accessor_height: i32,
    ) -> Option<Self> {
        let min_y = if self.inner.min_y > accessor_minimum {
            self.inner.min_y
        } else {
            accessor_minimum
        };
        let self_top = self.inner.min_y as i64 + self.inner.height as i64;
        let accessor_top = accessor_minimum as i64 + accessor_height as i64;
        let upper = if self_top < accessor_top {
            self_top
        } else {
            accessor_top
        };
        let height = upper - min_y as i64;
        if height >= i32::MIN as i64 && height <= i32::MAX as i64 {
            Some(Self::new(min_y, height as i32))
        } else {
            None
        }
    }

    /// Number of 16-block sections (sub-chunks) the column
    /// spans on the absolute section grid: 24 for the overworld,
    /// 0 for a non-positive height. Derived as
    /// `max_section - min_section + 1`, not `height / 16`: an
    /// unaligned column (a `clamp_to_height` result, e.g.
    /// `min_y = 1`, `height = 127`) spans 8 sections, where the
    /// division said 7 and silently dropped the top one. The
    /// two agree exactly for 16-aligned columns.
    pub const fn section_count(self) -> i32 {
        if self.inner.height <= 0 {
            0
        } else {
            self.max_section() - self.min_section() + 1
        }
    }

    /// Section (sub-chunk) index of the column floor:
    /// `-4` for the overworld. Floor division, so an unaligned
    /// floor (`min_y = -63`) is in section `-4`, not `-3`.
    pub const fn min_section(self) -> i32 {
        self.inner.min_y.div_euclid(16)
    }

    /// Section (sub-chunk) index of the top block:
    /// `19` for the overworld. Geometric (`i64`) top, so a
    /// wrapping column's top section is still named correctly.
    /// For a non-positive height this is `min_section() - 1`
    /// (empty-range convention: max < min), not a real section.
    const fn max_section(self) -> i32 {
        if self.inner.height <= 0 {
            self.min_section() - 1
        } else {
            // Fits i32: |min_y + height| < 2^32, /16 < 2^28.
            ((self.inner.min_y as i64 + self.inner.height as i64 - 1).div_euclid(16)) as i32
        }
    }

    /// Inclusive `(min_section, max_section)` pair: the
    /// section span a payload enumerates (`(-4, 19)`
    /// overworld, `(0, 7)` nether, `(0, 15)` end -- the
    /// `(0..8)` / 8 / 16 literals `dimensions` hand-writes
    /// today). Empty column: `max < min`, so
    /// `(lo..=hi).collect()` is empty, matching
    /// `section_count() == 0`.
    pub const fn section_range(self) -> (i32, i32) {
        (self.min_section(), self.max_section())
    }

    /// Section index of `y` clamped into the column: the
    /// section a payload must reach to include `y`, capped
    /// at the column's edge sections. `None` for an empty
    /// column, which has no section to clamp into -- the
    /// case the hand-written
    /// `y.div_euclid(16).clamp(lo, hi)` over
    /// [`Self::section_range`] panics on (`hi = lo - 1`
    /// there). For a non-empty column this equals that
    /// formula exactly (pinned by test over the presets,
    /// extremes included), including a wrapping column,
    /// where `clamp_y` caps at `i32::MAX` instead of naming
    /// a wrapped section.
    pub const fn clamped_section_index(self, y: i32) -> Option<i32> {
        if self.inner.height <= 0 {
            None
        } else {
            Some(self.clamp_y(y).div_euclid(16))
        }
    }

    /// Absolute section index of block `y`, or `None` when `y`
    /// is outside the column. The one place the
    /// `y.div_euclid(16)` mapping is computed; callers must not
    /// re-derive it as `(y - min_y) / 16`, which is the
    /// *relative* offset and only equals this for a floor at
    /// section 0.
    const fn section_index(self, y: i32) -> Option<i32> {
        if self.contains(y) {
            Some(y.div_euclid(16))
        } else {
            None
        }
    }

    /// Sub-chunk offset of block `y` from the column floor
    /// section (`0` at `min_y`'s section, `23` at the overworld
    /// top), or `None` outside the column. Always
    /// `< section_count()` when `Some`. This replaces the
    /// hand-written `((y - MIN_Y) / 16) as usize` in worldgen,
    /// which is only correct for a 16-aligned floor.
    pub const fn subchunk_offset(self, y: i32) -> Option<usize> {
        match self.section_index(y) {
            Some(section) => Some((section - self.min_section()) as usize),
            None => None,
        }
    }

    /// Block `y`'s offset inside its section (`0..16`), or
    /// `None` outside the column. Euclidean, so negative y maps
    /// into its section (`-1` is offset 15 of section `-1`),
    /// unlike a bare `y % 16`.
    pub const fn local_y(self, y: i32) -> Option<i32> {
        if self.contains(y) {
            Some(y.rem_euclid(16))
        } else {
            None
        }
    }

    /// Density-grid height in blocks, as `usize` for allocation:
    /// 384 for the overworld, 0 for a non-positive height.
    pub const fn grid_height(self) -> usize {
        if self.inner.height <= 0 {
            0
        } else {
            self.inner.height as usize
        }
    }

    /// Cells in one chunk's density grid (`16 * height * 16`):
    /// 98,304 for the overworld.
    pub const fn grid_len(self) -> usize {
        // Saturating: an unchecked/validated-but-absurd height
        // (Horizon `create` accepts e.g. min_y = i32::MIN with a
        // near-i32::MAX height, since only the wrapped upper
        // bound is checked) must not overflow-panic here; the
        // real allocation would fail on its own. Exact for any
        // column whose grid is addressable, incl. the overworld.
        // Prefer `checked_grid_len` for anything not a preset:
        // saturation turns an absurd column into a huge
        // allocation attempt instead of a clean `None`.
        16usize
            .saturating_mul(self.grid_height())
            .saturating_mul(16)
    }

    /// Grid length when the column is actually usable as a
    /// density volume, else `None`: positive height and total
    /// cells `<= i32::MAX`, mirroring `DensityVolume::new`'s
    /// acceptance (positive dimensions, Java array-index domain)
    /// for the `[16, height, 16]` size and unit steps the live
    /// caller passes. An empty/disjoint or absurd column is
    /// `None` here rather than a 0-length or saturating grid
    /// that only fails later, inside volume construction or
    /// allocation.
    #[cfg(all(test, feature = "g5-tests"))]
    pub const fn checked_grid_len(self) -> Option<usize> {
        if self.inner.height <= 0 {
            None
        } else {
            match 16usize.checked_mul(self.grid_height()) {
                Some(n) => match n.checked_mul(16) {
                    Some(total) if total <= i32::MAX as usize => Some(total),
                    _ => None,
                },
                None => None,
            }
        }
    }

    /// Index into a chunk density grid in the layout
    /// `src/density.rs` already uses,
    /// `(y - min_y) + (lx + lz * 16) * height`, or `None` when
    /// `lx`/`lz` are outside `0..16` or `y` is outside the
    /// column. This is the one place that layout is computed.
    pub const fn grid_index(self, lx: i32, y: i32, lz: i32) -> Option<usize> {
        if lx < 0 || lx >= 16 || lz < 0 || lz >= 16 || !self.contains(y) {
            None
        } else {
            // i64 difference + checked usize math: the plain
            // `y - min_y` i32 subtraction overflow-panics in debug
            // for an unchecked extreme column (min_y = i32::MIN,
            // height = i32::MAX, y = -2 is inside it), and the
            // column offset can exceed a 32-bit usize. An
            // unaddressable index is `None`, never a wrap.
            let dy = (y as i64 - self.inner.min_y as i64) as usize;
            let column = lx as usize + lz as usize * 16;
            match column.checked_mul(self.grid_height()) {
                Some(base) => base.checked_add(dy),
                None => None,
            }
        }
    }

    /// `DensityVolume` size for one chunk column, in Horizon's
    /// `[x, y, z]` order: `[16, 384, 16]` for the overworld.
    /// Raw: a non-positive height is passed through, and
    /// `DensityVolume::new` rejects it -- use
    /// [`Self::checked_volume_size`] to learn that here instead.
    pub const fn volume_size(self) -> [i32; 3] {
        [16, self.inner.height, 16]
    }

    /// [`Self::volume_size`] when `DensityVolume::new` would
    /// accept it (see [`Self::checked_grid_len`]), else `None`.
    #[cfg(all(test, feature = "g5-tests"))]
    pub const fn checked_volume_size(self) -> Option<[i32; 3]> {
        match self.checked_grid_len() {
            Some(_) => Some(self.volume_size()),
            None => None,
        }
    }

    /// `DensityVolume` origin for chunk `(cx, cz)`:
    /// `[cx * 16, min_y, cz * 16]`, wrapping like the live
    /// `cx * 16` it replaces.
    pub const fn volume_origin(self, cx: i32, cz: i32) -> [i32; 3] {
        [cx.wrapping_mul(16), self.inner.min_y, cz.wrapping_mul(16)]
    }

    /// Absolute 8-block noise-cell index of the column floor:
    /// `-8` for the overworld. Floor division, so an unaligned
    /// floor (`min_y = -63`) is in cell `-8`, not `-7`.
    #[cfg(all(test, feature = "g5-tests"))]
    pub const fn min_cell_y(self) -> i32 {
        self.inner.min_y.div_euclid(8)
    }

    /// Absolute noise-cell index of the top block: `39` for the
    /// overworld. Geometric (`i64`) top, so a wrapping column's
    /// top cell is still named correctly. For a non-positive
    /// height this is `min_cell_y() - 1` (empty-range
    /// convention: max < min), not a real cell.
    #[cfg(all(test, feature = "g5-tests"))]
    pub const fn max_cell_y(self) -> i32 {
        if self.inner.height <= 0 {
            self.min_cell_y() - 1
        } else {
            // Fits i32: |min_y + height| < 2^32, /8 < 2^29.
            ((self.inner.min_y as i64 + self.inner.height as i64 - 1).div_euclid(8)) as i32
        }
    }

    /// Absolute noise-cell index of block `y`, or `None` when
    /// `y` is outside the column. The preliminary-scan probes
    /// are absolute multiples of 8, so this -- not a relative
    /// `(y - min_y) / 8` -- is the mapping that agrees with
    /// them for an unaligned floor.
    #[cfg(all(test, feature = "g5-tests"))]
    pub const fn cell_index_y(self, y: i32) -> Option<i32> {
        if self.contains(y) {
            Some(y.div_euclid(8))
        } else {
            None
        }
    }

    /// Noise cells the column spans on the absolute 8-block
    /// grid: 48 for the overworld, 0 for a non-positive height.
    /// Derived as `max_cell_y - min_cell_y + 1`, not the
    /// relative `ceil(height / 8)`: a column `7..=8` crosses an
    /// absolute cell boundary and spans 2 cells, where the
    /// relative count said 1. The two agree exactly for columns
    /// whose floor is 8-aligned, which every validated column
    /// has; `clamp_to_height` results need not be.
    #[cfg(all(test, feature = "g5-tests"))]
    pub const fn cell_count_y(self) -> i32 {
        if self.inner.height <= 0 {
            0
        } else {
            self.max_cell_y() - self.min_cell_y() + 1
        }
    }
}

#[cfg(all(test, feature = "g5-tests"))]
impl From<NoiseSettings> for BedrockNoiseSettings {
    fn from(inner: NoiseSettings) -> Self {
        Self { inner }
    }
}

#[cfg(all(test, feature = "g5-tests"))]
impl From<BedrockNoiseSettings> for NoiseSettings {
    fn from(settings: BedrockNoiseSettings) -> Self {
        settings.inner
    }
}

#[cfg(all(test, feature = "g5-tests"))]
mod tests {
    use super::*;

    #[test]
    fn overworld_preset_matches_live_bedrock_column() {
        // The literals src/density.rs and src/worldgen.rs carry
        // today: MIN_Y -64, MAX_Y 319, SUBCHUNKS 24 (sub_y -4..=19).
        assert_eq!(OVERWORLD.min_y(), -64);
        assert_eq!(OVERWORLD.height(), 384);
        assert_eq!(OVERWORLD.max_y(), 319);
        assert_eq!(OVERWORLD.exclusive_top(), 320);
        assert_eq!(OVERWORLD.section_count(), 24);
        assert_eq!(OVERWORLD.min_section(), -4);
        assert_eq!(OVERWORLD.max_section(), 19);
        assert_eq!(OVERWORLD.cell_count_y(), 48);
        assert_eq!(OVERWORLD.min_cell_y(), -8);
        assert_eq!(OVERWORLD.max_cell_y(), 39);
        assert_eq!(OVERWORLD.cell_index_y(-64), Some(-8));
        assert_eq!(OVERWORLD.cell_index_y(319), Some(39));
        assert_eq!(OVERWORLD.cell_index_y(-65), None);
        assert_eq!(OVERWORLD.cell_index_y(320), None);
        assert!(OVERWORLD.contains(-64));
        assert!(OVERWORLD.contains(319));
        assert!(!OVERWORLD.contains(-65));
        assert!(!OVERWORLD.contains(320));
        assert_eq!(OVERWORLD.clamp_y(-100), -64);
        assert_eq!(OVERWORLD.clamp_y(63), 63);
        assert_eq!(OVERWORLD.clamp_y(1_000), 319);
    }

    #[test]
    fn overworld_preset_passes_horizon_validation() {
        // The const preset bypasses `create`; prove the same pair
        // passes Horizon's own validation and JSON codec.
        assert_eq!(BedrockNoiseSettings::create(-64, 384).unwrap(), OVERWORLD);
        assert_eq!(
            BedrockNoiseSettings::from_json(r#"{"min_y": -64, "height": 384}"#).unwrap(),
            OVERWORLD
        );
        assert_eq!(OVERWORLD.horizon(), NoiseSettings::new(-64, 384));
        assert_eq!(NoiseSettings::from(OVERWORLD), OVERWORLD.horizon());
        assert_eq!(
            BedrockNoiseSettings::from(OVERWORLD.horizon()),
            OVERWORLD
        );
    }

    #[test]
    fn create_rejects_misalignment_and_upper_bound_in_horizon_order() {
        // Height alignment is checked before minimum alignment.
        assert!(matches!(
            BedrockNoiseSettings::create(-63, 383),
            Err(DecodeError::Field("noise height alignment"))
        ));
        assert!(matches!(
            BedrockNoiseSettings::create(-63, 384),
            Err(DecodeError::Field("noise minimum alignment"))
        ));
        // Wrapped upper bound > 2032 is checked first of all.
        assert!(matches!(
            BedrockNoiseSettings::create(2016, 32),
            Err(DecodeError::Field("noise upper bound"))
        ));
        // JSON field ranges are stricter than `create`.
        assert!(BedrockNoiseSettings::from_json(r#"{"min_y": -2048, "height": 384}"#).is_err());
        assert!(BedrockNoiseSettings::from_json(r#"{"min_y": -64, "height": 4080}"#).is_err());
        assert!(BedrockNoiseSettings::from_json(r#"{"min_y": -64}"#).is_err());
    }

    #[test]
    fn clamp_to_height_is_horizon_intersection_including_disjoint() {
        // Bedrock nether build range 0..=127 over the overworld
        // column leaves 0..=127.
        let clamped = OVERWORLD.clamp_to_height(0, 128);
        assert_eq!((clamped.min_y(), clamped.height()), (0, 128));
        assert_eq!(clamped.max_y(), 127);
        // Identical range is a no-op.
        assert_eq!(OVERWORLD.clamp_to_height(-64, 384), OVERWORLD);
        // Disjoint accessor above the column: Horizon does not
        // clamp the resulting negative height to zero, and the
        // grid view of it is empty rather than panicking.
        let disjoint = OVERWORLD.clamp_to_height(512, 128);
        assert_eq!((disjoint.min_y(), disjoint.height()), (512, -192));
        assert!(!disjoint.contains(512));
        assert_eq!(disjoint.grid_height(), 0);
        assert_eq!(disjoint.grid_len(), 0);
        assert_eq!(disjoint.grid_index(0, 512, 0), None);
        assert_eq!(disjoint.clamp_y(512), 512);
        assert_eq!(disjoint.section_count(), 0);
    }

    #[test]
    fn density_grid_geometry_matches_density_rs_layout() {
        assert_eq!(OVERWORLD.grid_height(), 384);
        assert_eq!(OVERWORLD.grid_len(), 16 * 384 * 16);
        assert_eq!(OVERWORLD.volume_size(), [16, 384, 16]);
        assert_eq!(OVERWORLD.volume_origin(3, -2), [48, -64, -32]);
        // Corners of the (y - min_y) + (lx + lz * 16) * height
        // layout: first cell, top of first column, last cell.
        assert_eq!(OVERWORLD.grid_index(0, -64, 0), Some(0));
        assert_eq!(OVERWORLD.grid_index(0, 319, 0), Some(383));
        assert_eq!(OVERWORLD.grid_index(1, -64, 0), Some(384));
        assert_eq!(OVERWORLD.grid_index(0, -64, 1), Some(16 * 384));
        assert_eq!(
            OVERWORLD.grid_index(15, 319, 15),
            Some(OVERWORLD.grid_len() - 1)
        );
        // Outside the chunk or the column is None, never a wrap.
        assert_eq!(OVERWORLD.grid_index(-1, 0, 0), None);
        assert_eq!(OVERWORLD.grid_index(16, 0, 0), None);
        assert_eq!(OVERWORLD.grid_index(0, 0, 16), None);
        assert_eq!(OVERWORLD.grid_index(0, -65, 0), None);
        assert_eq!(OVERWORLD.grid_index(0, 320, 0), None);
    }

    #[test]
    fn horizon_create_accepts_zero_and_negative_aligned_heights() {
        // Verbatim Horizon semantics, not locally "fixed": `create`
        // checks only the wrapped upper bound and 16-alignment, so
        // zero/negative aligned heights pass; the JSON codec's
        // field range (height 0..=4064) is what rejects negative.
        let zero = BedrockNoiseSettings::create(-64, 0).unwrap();
        assert!(!zero.contains(-64));
        assert_eq!(zero.grid_len(), 0);
        assert_eq!(zero.grid_index(0, -64, 0), None);
        let negative = BedrockNoiseSettings::create(-64, -16).unwrap();
        assert_eq!(negative.height(), -16);
        assert!(!negative.contains(-64));
        assert!(BedrockNoiseSettings::from_json(r#"{"min_y": -64, "height": -16}"#).is_err());
        assert_eq!(
            BedrockNoiseSettings::from_json(r#"{"min_y": -64, "height": 0}"#).unwrap(),
            zero
        );
    }

    #[test]
    fn grid_index_extreme_unchecked_column_does_not_overflow() {
        // Regression: plain `y - min_y` i32 arithmetic panicked in
        // debug here (y = -2 inside [i32::MIN, i32::MIN + i32::MAX)).
        let extreme = BedrockNoiseSettings::new(i32::MIN, i32::MAX);
        assert!(extreme.contains(-2));
        assert_eq!(extreme.grid_index(0, -2, 0), Some(2_147_483_646));
        // Empty/disjoint column: max_section is the empty-range
        // sentinel min_section - 1, volume height stays negative
        // (DensityVolume construction would reject it; only the
        // grid view guards), never a silent clamp to zero.
        let disjoint = OVERWORLD.clamp_to_height(512, 128);
        assert_eq!(disjoint.min_section(), 32);
        assert_eq!(disjoint.max_section(), 31);
        assert_eq!(disjoint.volume_size(), [16, -192, 16]);
        assert_eq!(disjoint.checked_grid_len(), None);
        assert_eq!(disjoint.checked_volume_size(), None);
        assert_eq!(disjoint.checked_max_y(), None);
    }

    #[test]
    fn wrapping_create_column_geometry_is_exact_not_wrapped() {
        // Horizon `create` checks only the wrapped upper bound,
        // so this column passes validation even though its
        // geometric exclusive top leaves i32. Geometry must stay
        // exact: the old contains() compared against the wrapped
        // top and contained nothing, contradicting max_y().
        let wrapping = BedrockNoiseSettings::create(2_147_483_632, 16).unwrap();
        assert_eq!(wrapping.exclusive_top(), i32::MIN); // wrapped, Horizon form
        assert_eq!(wrapping.checked_exclusive_top(), None);
        assert_eq!(wrapping.max_y(), i32::MAX);
        // Top block fits i32 even though the exclusive top does not.
        assert_eq!(wrapping.checked_max_y(), Some(i32::MAX));
        assert!(wrapping.contains(2_147_483_632));
        assert!(wrapping.contains(i32::MAX));
        assert!(!wrapping.contains(2_147_483_631));
        assert_eq!(wrapping.clamp_y(0), 2_147_483_632);
        assert_eq!(wrapping.clamp_y(i32::MAX), i32::MAX);
        assert_eq!(wrapping.section_count(), 1);
        assert_eq!(wrapping.grid_index(0, i32::MAX, 0), Some(15));

        // Taller still: no i32 top block at all, and clamp_y must
        // cap at i32::MAX, never return the wrapped negative max_y.
        let taller = BedrockNoiseSettings::create(2_147_483_632, 32).unwrap();
        assert_eq!(taller.checked_max_y(), None);
        assert!(taller.max_y() < 0); // wrapped form, documented as such
        assert!(taller.contains(i32::MAX));
        assert_eq!(taller.clamp_y(i32::MAX), i32::MAX);
        assert_eq!(taller.max_section(), taller.min_section() + 1);
        assert_eq!(taller.section_count(), 2);
    }

    #[test]
    fn unaligned_clamp_geometry_covers_the_whole_column() {
        // clamp_to_height with an unaligned accessor is the
        // reachable unaligned column: 1..=127 spans sections
        // 0..=7 (8, not 127/16 = 7) and needs 16 noise cells
        // (not 127/8 = 15). The second argument is the accessor
        // height, not its exclusive top, so the 1..128 range
        // is height 127; passing 128 yields 1..=128 (the
        // original full2 failure -- production was right).
        let clamped = OVERWORLD.clamp_to_height(1, 127);
        assert_eq!((clamped.min_y(), clamped.height()), (1, 127));
        assert_eq!(clamped.max_y(), 127);
        assert_eq!(clamped.checked_max_y(), Some(127));
        assert_eq!(clamped.checked_exclusive_top(), Some(128));
        assert_eq!(clamped.min_section(), 0);
        assert_eq!(clamped.max_section(), 7);
        assert_eq!(clamped.section_count(), 8);
        assert_eq!(clamped.cell_count_y(), 16);
        assert_eq!(clamped.subchunk_offset(127), Some(7));
        assert_eq!(clamped.local_y(127), Some(15));
        // Absolute indices at both edges (pass 6): the floor
        // block is in section/cell 0 and the top block in
        // section 7 / cell 15, so the counts above are the
        // absolute-grid spans, not relative divisions.
        assert_eq!(clamped.section_index(1), Some(0));
        assert_eq!(clamped.section_index(127), Some(7));
        assert_eq!(clamped.min_cell_y(), 0);
        assert_eq!(clamped.max_cell_y(), 15);
        assert_eq!(clamped.cell_index_y(1), Some(0));
        assert_eq!(clamped.cell_index_y(127), Some(15));

        // Unaligned negative floor: -63..=-48 crosses a section
        // boundary, so 2 sections for a 16-block column.
        let shifted = BedrockNoiseSettings::new(-63, 16);
        assert_eq!(shifted.min_section(), -4);
        assert_eq!(shifted.max_section(), -3);
        assert_eq!(shifted.section_count(), 2);
        assert_eq!(shifted.section_index(-63), Some(-4));
        assert_eq!(shifted.subchunk_offset(-63), Some(0));
        assert_eq!(shifted.subchunk_offset(-48), Some(1));
        assert_eq!(shifted.local_y(-63), Some(1));
        // Absolute 8-grid: -63..=-48 spans cells -8, -7, -6 --
        // 3 cells, where the relative ceil(16/8) said 2.
        assert_eq!(shifted.min_cell_y(), -8);
        assert_eq!(shifted.max_cell_y(), -6);
        assert_eq!(shifted.cell_count_y(), 3);
        assert_eq!(shifted.cell_index_y(-63), Some(-8));
        assert_eq!(shifted.cell_index_y(-48), Some(-6));
        assert_eq!(shifted.section_index(-48), Some(-3));
        assert_eq!(shifted.local_y(-48), Some(0));

        // Guard pin (pass 9): the original failing input itself.
        // Height 128 is the accessor 1..129, so the exact
        // Horizon result is (1, 128) -- the full4 panic's
        // `left: (1, 128)` -- spanning 1..=128, sections 0..=8
        // (9) and cells 0..=16 (17). Pinning it here means the
        // height-vs-exclusive-top confusion cannot return by
        // "fixing" production or the input above to match a
        // misread expectation.
        let taller = OVERWORLD.clamp_to_height(1, 128);
        assert_eq!((taller.min_y(), taller.height()), (1, 128));
        assert_eq!(taller.max_y(), 128);
        assert_eq!(taller.checked_exclusive_top(), Some(129));
        assert_eq!(taller.min_section(), 0);
        assert_eq!(taller.max_section(), 8);
        assert_eq!(taller.section_count(), 9);
        assert_eq!(taller.min_cell_y(), 0);
        assert_eq!(taller.max_cell_y(), 16);
        assert_eq!(taller.cell_count_y(), 17);
        assert_eq!(taller.section_index(128), Some(8));
        assert_eq!(taller.cell_index_y(128), Some(16));
        assert_eq!(taller.subchunk_offset(128), Some(8));
        assert_eq!(taller.local_y(128), Some(0));
    }

    #[test]
    fn subchunk_mapping_matches_worldgen_formulas_on_overworld() {
        // The mapping worldgen hand-writes as (y - MIN_Y) / 16 and
        // (y - MIN_Y) % 16, pinned here so that lane can alias it.
        assert_eq!(OVERWORLD.section_index(-64), Some(-4));
        assert_eq!(OVERWORLD.subchunk_offset(-64), Some(0));
        assert_eq!(OVERWORLD.local_y(-64), Some(0));
        assert_eq!(OVERWORLD.section_index(-1), Some(-1));
        assert_eq!(OVERWORLD.subchunk_offset(-1), Some(3));
        assert_eq!(OVERWORLD.local_y(-1), Some(15));
        assert_eq!(OVERWORLD.subchunk_offset(0), Some(4));
        assert_eq!(OVERWORLD.local_y(0), Some(0));
        assert_eq!(OVERWORLD.section_index(319), Some(19));
        assert_eq!(OVERWORLD.subchunk_offset(319), Some(23));
        assert_eq!(OVERWORLD.local_y(319), Some(15));
        for y in [-65, 320] {
            assert_eq!(OVERWORLD.section_index(y), None);
            assert_eq!(OVERWORLD.subchunk_offset(y), None);
            assert_eq!(OVERWORLD.local_y(y), None);
        }
        // Every in-column y lands in exactly one sub-chunk.
        for y in OVERWORLD.min_y()..=OVERWORLD.max_y() {
            let offset = OVERWORLD.subchunk_offset(y).unwrap();
            assert!(offset < OVERWORLD.section_count() as usize);
            assert_eq!(
                OVERWORLD.min_section() + offset as i32,
                OVERWORLD.section_index(y).unwrap()
            );
            assert_eq!(
                OVERWORLD.section_index(y).unwrap() * 16 + OVERWORLD.local_y(y).unwrap(),
                y
            );
        }
    }

    #[test]
    fn checked_grid_and_volume_mirror_density_volume_acceptance() {
        assert_eq!(OVERWORLD.checked_grid_len(), Some(98_304));
        assert_eq!(OVERWORLD.checked_volume_size(), Some([16, 384, 16]));
        assert_eq!(OVERWORLD.checked_exclusive_top(), Some(320));
        assert_eq!(OVERWORLD.checked_max_y(), Some(319));
        // Empty column: raw grid_len is 0, checked form is None.
        let zero = BedrockNoiseSettings::create(-64, 0).unwrap();
        assert_eq!(zero.checked_grid_len(), None);
        assert_eq!(zero.checked_volume_size(), None);
        // DensityVolume's i32::MAX cell cap, at the boundary:
        // 16 * 8_388_607 * 16 fits, one block taller does not.
        let fits = BedrockNoiseSettings::new(0, 8_388_607);
        assert_eq!(fits.checked_grid_len(), Some(2_147_483_392));
        let too_tall = BedrockNoiseSettings::new(0, 8_388_608);
        assert_eq!(too_tall.checked_grid_len(), None);
        assert_eq!(too_tall.checked_volume_size(), None);
        // Absurd-but-create-shaped column: checked form refuses
        // instead of handing back a saturating allocation size.
        let absurd = BedrockNoiseSettings::new(i32::MIN, i32::MAX);
        assert_eq!(absurd.checked_grid_len(), None);
        assert_eq!(absurd.checked_volume_size(), None);
    }

    #[test]
    fn geometry_matches_i64_interval_model_for_small_columns() {
        // Brute-force model check over aligned, unaligned, empty
        // and negative columns: contains/clamp/sections must all
        // agree with exact i64 interval arithmetic.
        for min_y in (-70..=70).step_by(7) {
            for height in (-20..=70).step_by(5) {
                let column = BedrockNoiseSettings::new(min_y, height);
                let top = min_y as i64 + height as i64; // exclusive
                if height > 0 {
                    assert_eq!(
                        column.section_count(),
                        column.max_section() - column.min_section() + 1
                    );
                    assert_eq!(column.checked_max_y(), Some((top - 1) as i32));
                    assert_eq!(column.checked_exclusive_top(), Some(top as i32));
                    // Absolute 8-grid span, not relative ceil:
                    // an unaligned floor can span one more cell.
                    assert_eq!(column.min_cell_y(), min_y.div_euclid(8));
                    assert_eq!(column.max_cell_y(), ((top - 1).div_euclid(8)) as i32);
                    assert_eq!(
                        column.cell_count_y(),
                        column.max_cell_y() - column.min_cell_y() + 1
                    );
                    assert!(column.cell_count_y() * 8 >= height);
                } else {
                    assert_eq!(column.section_count(), 0);
                    assert_eq!(column.cell_count_y(), 0);
                    assert_eq!(column.max_cell_y(), column.min_cell_y() - 1);
                    assert_eq!(column.checked_max_y(), None);
                }
                for y in -80..=150 {
                    let inside = height > 0 && (y as i64) >= min_y as i64 && (y as i64) < top;
                    assert_eq!(column.contains(y), inside, "min_y={min_y} height={height} y={y}");
                    let clamped = column.clamp_y(y);
                    if height <= 0 {
                        assert_eq!(clamped, min_y);
                    } else {
                        assert!(column.contains(clamped));
                        assert_eq!(clamped, y.clamp(min_y, (top - 1) as i32));
                    }
                    assert_eq!(column.section_index(y).is_some(), inside);
                    assert_eq!(column.cell_index_y(y).is_some(), inside);
                    if inside {
                        assert_eq!(column.cell_index_y(y), Some(y.div_euclid(8)));
                        let cell = column.cell_index_y(y).unwrap();
                        assert!(cell >= column.min_cell_y() && cell <= column.max_cell_y());
                        assert_eq!(column.section_index(y), Some(y.div_euclid(16)));
                        assert_eq!(column.local_y(y), Some(y.rem_euclid(16)));
                        let offset = column.subchunk_offset(y).unwrap();
                        assert!(offset < column.section_count() as usize);
                    }
                }
            }
        }
    }

    #[test]
    fn cell_count_y_is_absolute_grid_span_not_relative_ceil() {
        // 7..=8 crosses an absolute 8-boundary: 2 cells, where
        // the relative ceil(2/8) said 1.
        let crossing = BedrockNoiseSettings::new(7, 2);
        assert_eq!(crossing.min_cell_y(), 0);
        assert_eq!(crossing.max_cell_y(), 1);
        assert_eq!(crossing.cell_count_y(), 2);
        assert_eq!(crossing.cell_index_y(7), Some(0));
        assert_eq!(crossing.cell_index_y(8), Some(1));
        assert_eq!(crossing.cell_index_y(6), None);
        assert_eq!(crossing.cell_index_y(9), None);
        // 8-aligned floor: absolute and relative agree.
        let aligned = BedrockNoiseSettings::new(8, 8);
        assert_eq!((aligned.min_cell_y(), aligned.max_cell_y()), (1, 1));
        assert_eq!(aligned.cell_count_y(), 1);
        let aligned_negative = BedrockNoiseSettings::new(-8, 8);
        assert_eq!(
            (aligned_negative.min_cell_y(), aligned_negative.max_cell_y()),
            (-1, -1)
        );
        assert_eq!(aligned_negative.cell_count_y(), 1);
        // Crossing zero: -1..=0 spans cells -1 and 0.
        let zero_crossing = BedrockNoiseSettings::new(-1, 2);
        assert_eq!(zero_crossing.cell_count_y(), 2);
        assert_eq!(zero_crossing.cell_index_y(-1), Some(-1));
        assert_eq!(zero_crossing.cell_index_y(0), Some(0));
        // Empty column: count 0, max is the empty-range sentinel.
        let empty = BedrockNoiseSettings::new(7, 0);
        assert_eq!(empty.cell_count_y(), 0);
        assert_eq!(empty.min_cell_y(), 0);
        assert_eq!(empty.max_cell_y(), -1);
        assert_eq!(empty.cell_index_y(7), None);
        // Wrapping column: geometric top cell, still exact.
        let wrapping = BedrockNoiseSettings::create(2_147_483_632, 16).unwrap();
        assert_eq!(wrapping.min_cell_y(), 268_435_454);
        assert_eq!(wrapping.max_cell_y(), 268_435_455);
        assert_eq!(wrapping.cell_count_y(), 2);
        assert_eq!(wrapping.cell_index_y(i32::MAX), Some(268_435_455));
    }

    #[test]
    fn checked_clamp_to_height_is_exact_intersection_not_wrapping() {
        // Non-wrapping inputs: agrees with the verbatim form,
        // including the disjoint negative-height convention.
        for (accessor_minimum, accessor_height) in
            [(0, 128), (-64, 384), (512, 128), (-512, 128), (1, 128)]
        {
            assert_eq!(
                OVERWORLD.checked_clamp_to_height(accessor_minimum, accessor_height),
                Some(OVERWORLD.clamp_to_height(accessor_minimum, accessor_height)),
                "accessor=({accessor_minimum}, {accessor_height})"
            );
        }
        let disjoint_below = OVERWORLD.checked_clamp_to_height(-512, 128).unwrap();
        assert_eq!((disjoint_below.min_y(), disjoint_below.height()), (-64, -320));

        // Phantom case: the verbatim wrapping form returns the
        // disjoint accessor unchanged and it contains i32::MAX;
        // the exact intersection is disjoint (negative height)
        // and contains nothing.
        let phantom = OVERWORLD.clamp_to_height(2_147_483_632, 16);
        assert_eq!((phantom.min_y(), phantom.height()), (2_147_483_632, 16));
        assert!(phantom.contains(i32::MAX));
        let exact = OVERWORLD
            .checked_clamp_to_height(2_147_483_632, 16)
            .unwrap();
        assert_eq!((exact.min_y(), exact.height()), (2_147_483_632, -2_147_483_312));
        assert!(!exact.contains(i32::MAX));
        assert_eq!(exact.cell_count_y(), 0);

        // Wrapping column clamped to the overworld range: the
        // verbatim form keeps a positive phantom height, the
        // exact form is the same disjoint intersection.
        let wrapping = BedrockNoiseSettings::create(2_147_483_632, 32).unwrap();
        assert_eq!(wrapping.clamp_to_height(-64, 384).height(), 32);
        let exact = wrapping.checked_clamp_to_height(-64, 384).unwrap();
        assert_eq!((exact.min_y(), exact.height()), (2_147_483_632, -2_147_483_312));
        assert!(!exact.contains(i32::MAX));

        // Far-disjoint: the exact negative height leaves i32,
        // so None rather than a wrapped positive column. The
        // verbatim form wraps to a phantom (i32::MAX, 1)
        // containing i32::MAX even though neither top wraps
        // -- pin it so the agreement scope above stays honest.
        let far = BedrockNoiseSettings::new(i32::MAX, 0);
        assert_eq!(far.checked_clamp_to_height(i32::MIN, 0), None);
        let far_phantom = far.clamp_to_height(i32::MIN, 0);
        assert_eq!((far_phantom.min_y(), far_phantom.height()), (i32::MAX, 1));
        assert!(far_phantom.contains(i32::MAX));
        // Identity at the extremes still fits exactly.
        let extreme = BedrockNoiseSettings::new(i32::MIN, i32::MAX);
        assert_eq!(
            extreme.checked_clamp_to_height(i32::MIN, i32::MAX),
            Some(extreme)
        );
    }

    #[test]
    fn dimension_presets_are_clamped_overworld_column() {
        // Const-context proof: the clamp that derives the
        // presets evaluates at compile time, like OVERWORLD.
        const CLAMPED_NETHER: BedrockNoiseSettings = OVERWORLD.clamp_to_height(0, 128);
        assert_eq!(CLAMPED_NETHER, NETHER);

        // Nether build range 0..=127: 8 sections, the counts
        // dimensions' payload code hand-writes today.
        assert_eq!((NETHER.min_y(), NETHER.height()), (0, 128));
        assert_eq!(NETHER.max_y(), 127);
        assert_eq!(NETHER.exclusive_top(), 128);
        assert_eq!(NETHER.section_count(), 8);
        assert_eq!((NETHER.min_section(), NETHER.max_section()), (0, 7));
        assert!(NETHER.contains(0) && NETHER.contains(127));
        assert!(!NETHER.contains(-1) && !NETHER.contains(128));
        assert_eq!(NETHER, BedrockNoiseSettings::new(0, 128));
        assert_eq!(BedrockNoiseSettings::create(0, 128).unwrap(), NETHER);
        assert_eq!(OVERWORLD.checked_clamp_to_height(0, 128), Some(NETHER));

        // End build range 0..=255: 16 sections.
        assert_eq!((END.min_y(), END.height()), (0, 256));
        assert_eq!(END.max_y(), 255);
        assert_eq!(END.exclusive_top(), 256);
        assert_eq!(END.section_count(), 16);
        assert_eq!((END.min_section(), END.max_section()), (0, 15));
        assert!(END.contains(0) && END.contains(255));
        assert!(!END.contains(-1) && !END.contains(256));
        assert_eq!(END, BedrockNoiseSettings::new(0, 256));
        assert_eq!(BedrockNoiseSettings::create(0, 256).unwrap(), END);
        assert_eq!(OVERWORLD.checked_clamp_to_height(0, 256), Some(END));

        // Identity: clamping the overworld to its own build
        // range is the overworld, so the three presets are one
        // authority, not three literal pairs. This is also
        // the exact production call shape in worldgen's
        // `ChunkData::bridge_column` (BRIDGE_MIN_Y -64,
        // BRIDGE_HEIGHT 384 today).
        assert_eq!(OVERWORLD.clamp_to_height(-64, 384), OVERWORLD);

        // build_range is exactly the tuple server
        // `dimension_heights` hand-writes per dimension, so
        // the integrator wiring is a literal-for-entry swap
        // with identical output.
        assert_eq!(OVERWORLD.build_range(), (-64, 319));
        assert_eq!(NETHER.build_range(), (0, 127));
        assert_eq!(END.build_range(), (0, 255));
        // And each preset passes Horizon's real validation,
        // matching the const assertion over all three.
        for preset in [OVERWORLD, NETHER, END] {
            assert_eq!(
                BedrockNoiseSettings::create(preset.min_y(), preset.height()).unwrap(),
                preset
            );
        }
    }

    #[test]
    fn clamp_to_height_const_matches_vendored_exactly() {
        // The const body is a verbatim copy of the vendored
        // wrapping formula; pin it against the vendored method
        // itself over aligned, unaligned, disjoint, negative,
        // wrapping and extreme inputs, so the copy cannot
        // drift from Horizon silently.
        let columns = [
            (-64, 384),
            (0, 128),
            (0, 256),
            (1, 127),
            (-63, 16),
            (512, -192),
            (-64, 0),
            (-64, -16),
            (2_147_483_632, 16),
            (2_147_483_632, 32),
            (i32::MIN, i32::MAX),
            (i32::MAX, 0),
            (i32::MIN, 0),
        ];
        let accessors = [
            (-64, 384),
            (0, 128),
            (0, 256),
            (1, 127),
            (1, 128),
            (512, 128),
            (-512, 128),
            (2_147_483_632, 16),
            (i32::MIN, 0),
            (i32::MAX, 0),
            (i32::MIN, i32::MAX),
            (0, -16),
        ];
        for (min_y, height) in columns {
            let column = BedrockNoiseSettings::new(min_y, height);
            for (accessor_minimum, accessor_height) in accessors {
                assert_eq!(
                    column
                        .clamp_to_height(accessor_minimum, accessor_height)
                        .horizon(),
                    column
                        .horizon()
                        .clamp_to_height(accessor_minimum, accessor_height),
                    "column=({min_y}, {height}) accessor=({accessor_minimum}, {accessor_height})"
                );
            }
        }
    }

    #[test]
    fn grid_index_is_a_bijection_for_unaligned_column() {
        let column = BedrockNoiseSettings::new(-63, 37);
        let mut seen = vec![false; column.grid_len()];
        for lz in 0..16 {
            for lx in 0..16 {
                for y in column.min_y()..=column.max_y() {
                    let index = column.grid_index(lx, y, lz).unwrap();
                    assert!(!seen[index], "duplicate grid index {index}");
                    seen[index] = true;
                }
            }
        }
        assert!(seen.iter().all(|hit| *hit));
        assert_eq!(column.checked_grid_len(), Some(column.grid_len()));
    }

    #[test]
    fn section_range_and_checked_build_range_match_dimension_literals() {
        // The exact values dimensions hand-writes today, so the
        // integrator patch is entry-for-literal, identical
        // output: sub_ys (0..8), biome_subs 8/16, y_max
        // 127/255, nether top_y 127.
        assert_eq!(OVERWORLD.section_range(), (-4, 19));
        assert_eq!(NETHER.section_range(), (0, 7));
        assert_eq!(END.section_range(), (0, 15));
        let (lo, hi) = NETHER.section_range();
        assert_eq!((lo..=hi).collect::<Vec<_>>(), (0..8).collect::<Vec<_>>());
        assert_eq!(NETHER.section_count(), 8);
        assert_eq!(END.section_count(), 16);
        assert_eq!(NETHER.max_y(), 127);
        assert_eq!(END.max_y(), 255);
        for preset in [OVERWORLD, NETHER, END] {
            assert_eq!(preset.checked_build_range(), Some(preset.build_range()));
            let (lo, hi) = preset.section_range();
            assert_eq!(hi - lo + 1, preset.section_count());
        }
        // Empty/disjoint: no build range, empty section span.
        let disjoint = OVERWORLD.clamp_to_height(512, 128);
        assert_eq!(disjoint.checked_build_range(), None);
        let (lo, hi) = disjoint.section_range();
        assert!(hi < lo);
        assert_eq!((lo..=hi).count(), 0);
        // Wrapping top: raw build_range wraps negative (the
        // documented Horizon form), checked form refuses.
        let wrapping = BedrockNoiseSettings::create(2_147_483_632, 32).unwrap();
        assert!(wrapping.build_range().1 < 0);
        assert_eq!(wrapping.checked_build_range(), None);
        // Unaligned column: span covers both edge sections.
        assert_eq!(BedrockNoiseSettings::new(-63, 16).section_range(), (-4, -3));
    }

    #[test]
    fn clamped_section_index_matches_dimensions_formula_and_handles_empty() {
        // Identical to dimensions' hand-written
        // `top_y.div_euclid(16).clamp(lo, hi)` for every
        // preset, below/inside/above and at i32 extremes,
        // so the integrator swap is output-identical.
        for preset in [OVERWORLD, NETHER, END] {
            let (lo, hi) = preset.section_range();
            for y in (-1_000..=1_000).chain([i32::MIN, i32::MAX]) {
                assert_eq!(
                    preset.clamped_section_index(y),
                    Some(y.div_euclid(16).clamp(lo, hi)),
                    "preset={preset:?} y={y}"
                );
            }
        }
        assert_eq!(OVERWORLD.clamped_section_index(-1_000), Some(-4));
        assert_eq!(OVERWORLD.clamped_section_index(1_000), Some(19));
        assert_eq!(NETHER.clamped_section_index(1_000), Some(7));
        assert_eq!(END.clamped_section_index(-1), Some(0));
        // Empty/disjoint column: None, where clamp(lo, hi)
        // over section_range would panic (hi = lo - 1).
        let disjoint = OVERWORLD.clamp_to_height(512, 128);
        let (lo, hi) = disjoint.section_range();
        assert!(hi < lo);
        assert_eq!(disjoint.clamped_section_index(512), None);
        assert_eq!(BedrockNoiseSettings::new(0, 0).clamped_section_index(0), None);
        assert_eq!(BedrockNoiseSettings::new(0, -16).clamped_section_index(0), None);
        // Unaligned column clamps to its edge sections.
        let shifted = BedrockNoiseSettings::new(-63, 16);
        assert_eq!(shifted.clamped_section_index(-1_000), Some(-4));
        assert_eq!(shifted.clamped_section_index(-48), Some(-3));
        assert_eq!(shifted.clamped_section_index(1_000), Some(-3));
        // Wrapping column: caps at i32::MAX's section, never
        // a wrapped negative; the geometric max_section
        // above i32 is unreachable by any i32 y.
        let wrapping = BedrockNoiseSettings::create(2_147_483_632, 32).unwrap();
        assert_eq!(wrapping.clamped_section_index(0), Some(134_217_727));
        assert_eq!(
            wrapping.clamped_section_index(i32::MAX),
            Some(i32::MAX.div_euclid(16))
        );
    }
}
