//! Iceberg placement: Horizon's own vanilla `minecraft:iceberg`
//! feature, reached through its public configured-feature
//! dispatcher — LIVE (header-truth re-grep 2026-12-16).
//! Production chain in `src/worldgen.rs`:
//! `decoration_feature_table` adds `bedrock_horizon:iceberg`
//! to the frozen-ocean / deep-frozen-ocean step-9 rows
//! (under `options.decoration`), `Gen::decorate_chunk`
//! dispatches that name to `Gen::decorate_iceberg`, and
//! that body validates `iceberg_rate_contract(
//! IcebergEdition::Bedrock)`, runs rarity 1/8 ->
//! in-square -> landed-column biome filter -> conditional
//! blue share 1/100, calls `iceberg_cells` over a real
//! terrain/overlay snapshot (not the open-ocean preset),
//! and stamps only `IcebergStampGuard::stamp_report(..)
//! .cells` through `Gen::put`, releasing bounds-clipped
//! cells back to the one guard created per decoration
//! pass. This module itself stamps nothing; the caller
//! above does. Not phone-verified; BDS generation diff
//! still owed (see rates honesty below).
//!
//! Production-caller audit (2026-12-17, re-grep, no cargo):
//! the only production caller of this module is
//! `Gen::decorate_iceberg` in `src/worldgen.rs` (plus its
//! guard construction in `Gen::decorate_chunk`); every
//! other reference is tests or comments. Dead surface
//! demoted 2026-12-16 (G4): `iceberg_cells_ocean`,
//! `IcebergKind::body_block`, `stamp_cells`, derived
//! contract helpers, `should_stamp`/`is_duplicate`/
//! `final_len`, `IcebergOutcome::count`, and guard
//! `is_empty`/`len`/`reset` are test-only;
//! `final_cells`/`claimed_name`/`duplicate_decision`
//! are private (internal + tests only); `preview_new`
//! is private
//! (only `stamp_report` calls it). (The
//! keep-one decision itself is production: `stamp_report`
//! classifies every final cell through
//! `IcebergDuplicateDecision` and reports the stamped /
//! suppressed / overwritten / collapsed split; the
//! caller still stamps only `report.cells`.) Full chain: server overworld chunk request ->
//! `Gen::generate` (flat/void bypasses decoration) ->
//! `chunk_overlay` merges the 3x3 `cached_decoration`
//! overlays (each `decorate_chunk` with a 12-block margin,
//! so a neighbour's iceberg overhang lands in this chunk
//! exactly once per origin chunk per target-chunk
//! `generate` merge, cached; each neighbouring target
//! chunk independently merges the clipped overhang
//! (intended), and a cache-evicted overlay regenerates
//! deterministically) -> decoration
//! plan (step 9; row present only under
//! `options.decoration`, default on; 3x3 biome selection
//! can dispatch into a chunk whose landed column then
//! fails the biome filter) -> `decorate_iceberg`. Its RNG
//! is one `LegacyRandom` seeded from the plan-reseeded
//! stream, consumed in order rarity -> in-square -> blue
//! share -> Horizon body; the snapshot/claim draw nothing.
//! The stamped overlay is applied in `generate` AFTER the
//! material_stage surface walk (feature-after-surface),
//! then blue-ice/freeze/validation run over the result.
//! Stamped is not guaranteed final: the structures hook
//! and `validate_falling_support` inside `chunk_overlay`
//! run after the iceberg stamp (before the merge), and
//! `fix_chunk` runs after it in `generate`, so later
//! passes can overwrite/remove stamped cells.
//! Two caller limits the header above must not overstate:
//! (1) the guard is per origin-chunk decoration pass, so
//! two neighbouring chunks' icebergs overlapping one cell
//! are resolved by `chunk_overlay`'s 3x3 merge order
//! (later neighbour wins in the overlay map), not by the
//! guard — identical names are idempotent, different
//! names are merge-order, not feature-order. (2) The
//! caller's snapshot spans radius 12 and
//! `SEA_LEVEL-43..=SEA_LEVEL+43` (extended 2026-12-16
//! G4 from -18), covering Horizon's cut-out carve
//! descent to `sea_level - over` (`over` up to 42), so
//! pre-existing packed/blue/snow cells in carve reach
//! are read and carved. Conversely the 12-block
//! decoration margin
//! covers the body's max write offset (11, smooth ring),
//! so bounds-clipping/`release_stamped` is defensive in
//! production, normally empty. The caller claims overlay
//! cells into the guard before `iceberg_cells`; on its
//! error the claims stay, harmless because the plan
//! dispatches iceberg once per pass. Snapshot terrain is
//! an approximation (exact column top, stone below,
//! water/ice-sheet/air above, overlay by name; the
//! material-walk surface iceberg is absent), so
//! replaceability reads are not the assembled chunk's.
//!
//! Why not call the vendored feature directly (blocked, grep
//! proof at audit 2026-12-16):
//! `crates/horizon-world/src/worldgen/iceberg.rs` declares
//! `pub struct IcebergFeature` but both entry points are
//! crate-private — `pub(crate) fn decode(...)` (line 35) and
//! `pub(crate) fn place(...)` (line 71) — and its fields are
//! private, so `src/` can name the type but cannot construct
//! or run it. The public route is
//! `horizon_world::worldgen::feature_graph::FeatureDefinition::
//! from_json_with_blocks` + `FeatureDefinition::place`, whose
//! `"minecraft:iceberg"` arm decodes `IcebergFeature` and whose
//! `Self::Iceberg` arm calls its `place` — the vendored body
//! (ellipse/round shapes, snow-on-top roll, smoothing,
//! cut-out carve, short-circuited RNG draws) runs unchanged.
//!
//! Why not reuse `features::horizon_configured_feature_cells*`:
//! its synthetic vegetation palette has `snow_block` and
//! `snow_layer` but no Java `minecraft:snow`, and
//! `IcebergFeature::decode` requires default states for
//! air/water/snow_block/ice/packed_ice/blue_ice/snow, so
//! iceberg JSON fails decode against that palette
//! ("missing iceberg block minecraft:snow"). This module
//! therefore carries its own minimal synthetic registry +
//! bindings (same construction shape as `features::veg_bindings`,
//! small palette: the iceberg blocks, FeatureBlocks' five,
//! water/lava levels, snow layers, and the 162
//! pale_moss_carpet states `BlockPlacementBindings` mandates).
//! `TreeBlocks::build` (inside decode) additionally requires
//! state-provider + block-property bindings, hence the full
//! bindings stack below; no tags are bound (missing tags are
//! empty classifications in `TreeBlocks`, and iceberg reads
//! only air identity + same-block identity).
//!
//! Bedrock boundary: existing blocks are read by name through
//! the caller's closure (short or `minecraft:`-prefixed;
//! Bedrock `snow` (the FULL snow block; Java `snow_block`) and
//! the Java alias `snow_block` both read as Java `snow_block`,
//! Bedrock `snow_layer` reads as Java `snow`, `flowing_water`
//! as `water`; `None` = air; unknown names read as stone, a
//! conservative obstacle Horizon will not replace — pre-map
//! terrain names outside the palette). Writes come back as
//! Bedrock cells (Java `snow_block` is returned as Bedrock
//! `minecraft:snow` — `minecraft:snow_block` is NOT a Bedrock
//! registry id and would fall back to stone; Java `snow` is
//! returned as `minecraft:snow_layer`) in Horizon write
//! order; writes outside `min_y..=max_y` are dropped at this
//! boundary and reads outside it are air, never the caller
//! closure's terrain (Horizon's over-height can exceed a sea
//! level near the ceiling, and a solid read above the ceiling
//! would change Horizon's replaceability/RNG draws for the
//! clipped layers). An origin x/z or sea level within the
//! body's reach of an i32 extreme errors before any RNG
//! draw, since Horizon's wrapping offsets would otherwise
//! stamp the wrapped cells in-height on the opposite side
//! of the world instead of clipping them. A rewrite of a
//! cell this feature already wrote with the same Bedrock
//! name (water levels / snow layers / air trio included)
//! is not recorded again, so the raw sequence itself is
//! keep-one for identical rewrites; the
//! first write over pre-existing terrain is always recorded
//! (feature-after-surface order), even when it matches the
//! snapshot name. The production caller stamps only
//! `IcebergStampGuard::stamp_report(..).cells` — never the
//! raw write sequence and never bare `final_cells()`
//! (see Wiring as landed below).
//! Horizon's `place` overwrites the origin y with
//! `world.generation().sea_level`, so `origin.1` is ignored
//! and `sea_level` is the real datum. The RNG is the caller's
//! `horizon_core::random::RandomSource` stream
//! (`features::LegacyRandom` implements it); draw order is
//! Horizon's, untouched.
//!
//! Wiring as landed (supersedes the old pass-1/pass4
//! integrator instructions, which must not be followed):
//! the module is mounted and called as above, and the
//! local `// icebergs in frozen ocean` disc in
//! `Gen::decorate_chunk` is already deleted — frozen-ocean
//! SURFACE icebergs (the surface-rule pillar/roof extension)
//! are stamped by the live48 `material_stage` walk inside
//! `generate`. That is a different vanilla system from this
//! cone-iceberg FEATURE; vanilla runs both, so this
//! feature is not double-stamping the surface rule. It
//! goes through the decoration plan (the single per-feature
//! reseed owner in `decorate_chunk`), not a hand-rolled
//! `seed_mix` gate beside it: the placed feature is in
//! `decoration_feature_table`, its body arm is in the
//! dispatch callback (unknown names are skipped loudly
//! there), real terrain is read through `iceberg_cells`
//! (not the open-ocean preset, which cannot see the
//! frozen surface-ice sheet), and only
//! `IcebergStampGuard::stamp_report(..).cells` through
//! `Gen::put` (which clips x/z to the decoration bounds; this
//! module clips y) — never the raw write sequence and never
//! bare `final_cells()`: pass6 keep-one audit found both
//! double-stamp (raw writes repeat positions the carve/smooth
//! passes rewrote, and an outcome re-dispatched by a
//! regenerated overlay, or overlapping the material_stage
//! surface iceberg's identical packed_ice/snow cells, would
//! stamp the same position+name twice). ONE guard per
//! decoration pass; already-stamped overlay cells in reach
//! are claimed into it first via `claim_stamped_cells`
//! (material-walk cells are not readable from decoration,
//! so an identical walk cell re-stamps idempotently in the
//! overlay map and a different-name feature write wins in
//! vanilla feature-after-surface order), and
//! `release_stamped` rolls back bounds-clipped cells: the
//! caller pre-checks bounds/y and never passes clipped
//! cells to `Gen::put` (`put` itself also clips), so in
//! production this is defensive and normally empty — the
//! 12-block margin covers the body's max write offset
//! (11), as the audit paragraph above states.
//! The guard suppresses only identical
//! position+name rewrites; a later different-name write at a
//! claimed position still stamps (decoration-after-surface
//! order), so keep-one does not collapse vanilla's two
//! systems into one. (Java's packed+blue both firing is
//! only a hypothetical two-try example: the wired Bedrock
//! chain is a single try, so that case cannot occur in
//! production and is not a production property.)
//!
//! Rates honesty (the deleted local disc's 0.10 gate + 25%
//! blue mix was invented, neither edition): Java runs two
//! INDEPENDENT placed features per frozen-ocean chunk —
//! `iceberg_packed` tries with probability 1/16 and
//! `iceberg_blue` with 1/200 (both can fire in one chunk;
//! blue is ~0.5% of chunks, not 25% of icebergs). Bedrock
//! tries one iceberg with probability 1/8 per chunk, of
//! which 1/100 is blue. A single 0.10 gate with a 0.25 blue
//! share therefore over-produces blue icebergs ~25-50x and
//! must not be reintroduced. The wired edition is Bedrock
//! (target Bedrock 1.21.50), but the Horizon body itself
//! is Java-shaped: 30% ellipse / 30% snow-cap rolls vs
//! Bedrock's 20% ellipse, so Bedrock rates do not make
//! the stamped shape Bedrock-vanilla. The in-square
//! position + biome filter run in the landed chain above
//! on the plan-reseeded stream; BDS calibration of that
//! stream/order is still owed.
//! Pass4 therefore encodes the rates as a typed contract
//! (`IcebergRateContract` below: exact rationals, edition
//! explicit) and deliberately provides NO gate/roll helper:
//! this module must not invent the stream the integrator's
//! decoration plan owns. Pass5 hardens that contract only:
//! derived exact totals / at-least-one / both-kinds /
//! blue-share rationals, the Horizon body's own ellipse +
//! snow-on-top rolls stated beside the vanilla ones (so a
//! Bedrock-rate wiring cannot silently claim a Bedrock
//! body), and `validate()` rejecting any drift from the
//! canonical contract — including the deleted invented
//! 1/10 gate with 1/4 blue share. Still no gate/roll
//! helper in this module — the production caller above
//! rolls the contract on the decoration plan's stream.
//! Not phone-verified; generation diff vs BDS still owed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use horizon_core::random::RandomSource as _;

use horizon_core::random::RandomSource;
use horizon_world::registry::BlockStateId;
use horizon_world::worldgen::feature::FeatureBlocks;
use horizon_world::worldgen::feature_graph::FeatureDefinition;

/// Which vanilla configured iceberg to place: the `state`
/// Horizon stamps (snow-on-top still rolls `snow_block`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IcebergKind {
    /// `iceberg_packed`: `minecraft:packed_ice` body.
    Packed,
    /// `iceberg_blue`: `minecraft:blue_ice` body.
    Blue,
}

impl IcebergKind {
    fn json(self) -> &'static str {
        match self {
            Self::Packed => {
                "{\"type\":\"minecraft:iceberg\",\"state\":\
                 {\"id\":\"minecraft:packed_ice\"}}"
            }
            Self::Blue => {
                "{\"type\":\"minecraft:iceberg\",\"state\":\
                 {\"id\":\"minecraft:blue_ice\"}}"
            }
        }
    }
    /// Bedrock name of the body block this kind stamps.
#[cfg(all(test, feature = "g4-tests"))]
    pub fn body_block(self) -> &'static str {
        match self {
            Self::Packed => "minecraft:packed_ice",
            Self::Blue => "minecraft:blue_ice",
        }
    }
}

/// Edition whose placed-feature rates a contract describes.
/// The two editions are NOT interchangeable scalings of one
/// gate: Java rolls two independent placed features, Bedrock
/// rolls one try and then a conditional blue share. Picking
/// one is the integrator's explicit call; there is no
/// default and no blended rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IcebergEdition {
    Java,
    Bedrock,
}

/// One independent placed-feature try per eligible
/// (frozen-ocean) chunk, as an exact rational chance.
/// `kind: None` means the try's body kind is decided by the
/// contract's conditional blue share (Bedrock), not by this
/// try. `placed_feature: None` means this module does not
/// assert a vanilla identifier for the try (Bedrock's name
/// is not sourced here) — never invent one to fill the slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IcebergTry {
    pub placed_feature: Option<&'static str>,
    pub kind: Option<IcebergKind>,
    pub chance_numerator: u32,
    pub chance_denominator: u32,
}

/// Typed rates/edition contract for the integrator's
/// decoration plan. This is data only: it rolls nothing,
/// draws no RNG, and stamps nothing. The in-square
/// position, biome filter, and RNG stream/order belong to
/// the placed-feature chain that consumes it; a roll helper
/// here would be an invented gate on an invented stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IcebergRateContract {
    pub edition: IcebergEdition,
    /// Independent tries per eligible chunk, in vanilla
    /// order. Java: packed then blue, both may fire.
    /// Bedrock: exactly one try.
    pub tries: &'static [IcebergTry],
    /// Conditional share of a fired try that is blue, as an
    /// exact rational. Bedrock only (`1/100`); Java is
    /// `None` because blue is its own independent try, so a
    /// conditional share must never be applied on top.
    pub blue_share_of_try: Option<(u32, u32)>,
    /// Vanilla ellipse-shape chance for this edition, exact
    /// rational. The Horizon body this module runs always
    /// rolls the Java value (`next_double() > 0.7`, i.e.
    /// 3/10, likewise its snow-on-top roll), so wiring the
    /// Bedrock rates still stamps a Java-shaped body until
    /// the body itself is harmonized — rates alone do not
    /// make it Bedrock-vanilla.
    pub vanilla_ellipse_chance: (u32, u32),
    /// Ellipse chance the Horizon body actually rolls,
    /// whichever edition's rates are wired: `3/10`
    /// (`crates/horizon-world/src/worldgen/iceberg.rs`
    /// `is_ellipse = next_double() > 0.7`). Equal to
    /// `vanilla_ellipse_chance` for Java, NOT for Bedrock
    /// (`1/5`) — see `body_matches_vanilla_ellipse`.
    pub horizon_body_ellipse_chance: (u32, u32),
    /// Snow-on-top chance the Horizon body actually rolls:
    /// `3/10` (`snow_on_top = next_double() > 0.7`, same
    /// vendored body). No Bedrock vanilla value is asserted
    /// here (unsourced in this repo), so this field must
    /// not be read as one.
    pub horizon_body_snow_on_top_chance: (u32, u32),
}

const JAVA_TRIES: &[IcebergTry] = &[
    IcebergTry {
        placed_feature: Some("iceberg_packed"),
        kind: Some(IcebergKind::Packed),
        chance_numerator: 1,
        chance_denominator: 16,
    },
    IcebergTry {
        placed_feature: Some("iceberg_blue"),
        kind: Some(IcebergKind::Blue),
        chance_numerator: 1,
        chance_denominator: 200,
    },
];

const BEDROCK_TRIES: &[IcebergTry] = &[IcebergTry {
    placed_feature: None,
    kind: None,
    chance_numerator: 1,
    chance_denominator: 8,
}];

/// The exact vanilla rate contract for `edition`. No
/// default edition: the caller names which vanilla it is
/// wiring, so a Java rate can never slip into a Bedrock
/// decoration plan (or vice versa) by omission.
pub fn iceberg_rate_contract(
    edition: IcebergEdition,
) -> IcebergRateContract {
    match edition {
        IcebergEdition::Java => IcebergRateContract {
            edition,
            tries: JAVA_TRIES,
            blue_share_of_try: None,
            vanilla_ellipse_chance: (3, 10),
            horizon_body_ellipse_chance: (3, 10),
            horizon_body_snow_on_top_chance: (3, 10),
        },
        IcebergEdition::Bedrock => IcebergRateContract {
            edition,
            tries: BEDROCK_TRIES,
            blue_share_of_try: Some((1, 100)),
            vanilla_ellipse_chance: (1, 5),
            horizon_body_ellipse_chance: (3, 10),
            horizon_body_snow_on_top_chance: (3, 10),
        },
    }
}

/// Reduce `numerator / denominator` to canonical form.
/// Total: a zero denominator (only reachable through a
/// hand-built contract `validate()` rejects) yields
/// `(0, 1)`, never a panic or a `(1, 0)` leak into the
/// integrator's decoration plan. `u128` intermediates keep
/// products of two `u32` rationals exact; a reduced result
/// too wide for `u32` saturates instead of wrapping (the
/// canonical contracts are nowhere near that).
fn reduce_rational(
    numerator: u128,
    denominator: u128,
) -> (u32, u32) {
    if denominator == 0 || numerator == 0 {
        return (0, 1);
    }
    fn gcd(mut a: u128, mut b: u128) -> u128 {
        while b != 0 {
            let r = a % b;
            a = b;
            b = r;
        }
        a.max(1)
    }
    let g = gcd(numerator, denominator);
    let clamp = |v: u128| u32::try_from(v).unwrap_or(u32::MAX);
    (clamp(numerator / g), clamp(denominator / g))
}

fn rational_product(
    a: (u32, u32),
    b: (u32, u32),
) -> (u32, u32) {
    reduce_rational(
        u128::from(a.0) * u128::from(b.0),
        u128::from(a.1) * u128::from(b.1),
    )
}

fn rational_sum(a: (u32, u32), b: (u32, u32)) -> (u32, u32) {
    reduce_rational(
        u128::from(a.0) * u128::from(b.1)
            + u128::from(b.0) * u128::from(a.1),
        u128::from(a.1) * u128::from(b.1),
    )
}

/// `1 - p` for a chance `p`; `(0, 1)` when `p` is not a
/// proper chance (malformed contract, see `validate`).
fn rational_complement(p: (u32, u32)) -> (u32, u32) {
    if p.1 == 0 || p.0 > p.1 {
        return (0, 1);
    }
    reduce_rational(
        u128::from(p.1 - p.0),
        u128::from(p.1),
    )
}

impl IcebergRateContract {
    /// Expected blue icebergs per eligible chunk, exact
    /// reduced rational: Java `1/200` (its own try),
    /// Bedrock `1/8 * 1/100 = 1/800`. Derived from the
    /// contract fields, never a separately stored number
    /// that could drift from them. Total: a hand-built
    /// contract missing the relevant try/share (which
    /// `validate()` rejects) yields `(0, 1)` rather than
    /// panicking on a generation thread.
    pub fn expected_blue_per_chunk(&self) -> (u32, u32) {
        match self.blue_share_of_try {
            Some(share) => match self.tries.first() {
                Some(attempt) => rational_product(
                    (
                        attempt.chance_numerator,
                        attempt.chance_denominator,
                    ),
                    share,
                ),
                None => (0, 1),
            },
            None => match self
                .tries
                .iter()
                .find(|t| t.kind == Some(IcebergKind::Blue))
            {
                Some(blue) => reduce_rational(
                    u128::from(blue.chance_numerator),
                    u128::from(blue.chance_denominator),
                ),
                None => (0, 1),
            },
        }
    }

    /// Expected packed icebergs per eligible chunk, exact
    /// reduced rational: Java `1/16`, Bedrock
    /// `1/8 * 99/100 = 99/800`. Total like
    /// `expected_blue_per_chunk`.
    pub fn expected_packed_per_chunk(&self) -> (u32, u32) {
        match self.blue_share_of_try {
            Some(share) => match self.tries.first() {
                Some(attempt) => rational_product(
                    (
                        attempt.chance_numerator,
                        attempt.chance_denominator,
                    ),
                    rational_complement(share),
                ),
                None => (0, 1),
            },
            None => match self
                .tries
                .iter()
                .find(|t| t.kind == Some(IcebergKind::Packed))
            {
                Some(packed) => reduce_rational(
                    u128::from(packed.chance_numerator),
                    u128::from(packed.chance_denominator),
                ),
                None => (0, 1),
            },
        }
    }

    /// Expected icebergs of either kind per eligible
    /// chunk: Java `1/16 + 1/200 = 27/400`, Bedrock
    /// `99/800 + 1/800 = 1/8`. Note Java's expectation
    /// counts a both-fire chunk twice; for "chunk has any
    /// iceberg" use `probability_at_least_one_per_chunk`.
    pub fn expected_total_per_chunk(&self) -> (u32, u32) {
        rational_sum(
            self.expected_packed_per_chunk(),
            self.expected_blue_per_chunk(),
        )
    }

    /// Probability an eligible chunk gets at least one
    /// iceberg: Java `1 - 15/16 * 199/200 = 43/640`
    /// (strictly below its `27/400` expectation, because
    /// both tries can fire), Bedrock `1/8` (one try, so
    /// it equals the expectation).
    pub fn probability_at_least_one_per_chunk(
        &self,
    ) -> (u32, u32) {
        let mut none = (1, 1);
        for attempt in self.tries {
            none = rational_product(
                none,
                rational_complement((
                    attempt.chance_numerator,
                    attempt.chance_denominator,
                )),
            );
        }
        rational_complement(none)
    }

    /// Probability an eligible chunk gets BOTH a packed
    /// and a blue iceberg: Java `1/16 * 1/200 = 1/3200`
    /// (independent tries), Bedrock `(0, 1)` — its single
    /// try is one kind or the other, never both. An
    /// integrator collapsing Java to one gate loses this
    /// case entirely.
    pub fn probability_both_kinds_per_chunk(
        &self,
    ) -> (u32, u32) {
        if self.blue_share_of_try.is_some() {
            return (0, 1);
        }
        rational_product(
            self.expected_packed_per_chunk(),
            self.expected_blue_per_chunk(),
        )
    }

    /// Blue share among icebergs that do spawn, exact
    /// rational: Java `(1/200) / (27/400) = 2/27`
    /// (~7.4%, NOT a conditional roll — it falls out of
    /// the two independent tries), Bedrock `1/100`. The
    /// deleted local disc's 1/4 blue share matches
    /// neither.
    pub fn blue_share_of_icebergs(&self) -> (u32, u32) {
        let blue = self.expected_blue_per_chunk();
        let total = self.expected_total_per_chunk();
        reduce_rational(
            u128::from(blue.0) * u128::from(total.1),
            u128::from(blue.1) * u128::from(total.0),
        )
    }

    /// Whether the Horizon body's ellipse roll equals
    /// this edition's vanilla ellipse chance: `true` for
    /// Java (`3/10` = `3/10`), `false` for Bedrock (body
    /// `3/10` vs vanilla `1/5`). `false` means wiring
    /// these rates still stamps a Java-shaped body.
    pub fn body_matches_vanilla_ellipse(&self) -> bool {
        self.horizon_body_ellipse_chance
            == self.vanilla_ellipse_chance
    }

    /// Cross-check every derived rational against the
    /// raw contract fields using the rational helpers.
    /// Production gate, not test decoration: `validate`
    /// (called by `Gen::decorate_iceberg` before any
    /// stamp) and `iceberg_cells` itself (before any RNG
    /// draw / Horizon placement) both refuse to emit
    /// cells when this fails, so a drifted rate or a
    /// broken helper changes generation output (no
    /// iceberg) instead of silently stamping at wrong
    /// rates. Identities: packed+blue recomposes the
    /// total; blue-share-of-icebergs * total == blue;
    /// at-least-one == 1 - product of complements and
    /// never exceeds the total; both-kinds is the
    /// packed*blue product for independent tries and
    /// exactly zero for the conditional-share shape.
    fn derived_rates_consistent(&self) -> bool {
        let packed = self.expected_packed_per_chunk();
        let blue = self.expected_blue_per_chunk();
        let total = self.expected_total_per_chunk();
        if rational_sum(packed, blue) != total {
            return false;
        }
        if rational_product(self.blue_share_of_icebergs(), total)
            != blue
        {
            return false;
        }
        let mut none = (1, 1);
        for attempt in self.tries {
            none = rational_product(
                none,
                rational_complement((
                    attempt.chance_numerator,
                    attempt.chance_denominator,
                )),
            );
        }
        let at_least_one =
            self.probability_at_least_one_per_chunk();
        if at_least_one != rational_complement(none) {
            return false;
        }
        // at_least_one <= total, exact cross-product.
        if u128::from(at_least_one.0) * u128::from(total.1)
            > u128::from(total.0) * u128::from(at_least_one.1)
        {
            return false;
        }
        let both = self.probability_both_kinds_per_chunk();
        let expected_both = if self.blue_share_of_try.is_some() {
            (0, 1)
        } else {
            rational_product(packed, blue)
        };
        if both != expected_both {
            return false;
        }
        // Ellipse honesty is part of the same gate: the
        // body-match flag must agree with the raw fields.
        self.body_matches_vanilla_ellipse()
            == (self.horizon_body_ellipse_chance
                == self.vanilla_ellipse_chance)
    }

    /// Reject any contract that is not exactly the
    /// canonical vanilla contract for its edition.
    /// Structural checks run first for a precise reason
    /// (empty tries, non-reduced or improper chances,
    /// kind/share shape mismatches), then exact equality
    /// with `iceberg_rate_contract(edition)` catches
    /// rate drift — e.g. reintroducing the deleted
    /// invented `1/10` gate with a `1/4` blue share, or
    /// quietly editing one denominator. The integrator
    /// should `validate()` whatever contract it wires;
    /// contracts from `iceberg_rate_contract` always pass.
    pub fn validate(&self) -> Result<(), &'static str> {
        fn proper_reduced(
            chance: (u32, u32),
        ) -> Result<(), &'static str> {
            if chance.1 == 0 {
                return Err("iceberg chance denominator is zero");
            }
            if chance.0 == 0 || chance.0 >= chance.1 {
                return Err(
                    "iceberg chance is not a proper fraction",
                );
            }
            if reduce_rational(
                u128::from(chance.0),
                u128::from(chance.1),
            ) != chance
            {
                return Err("iceberg chance is not reduced");
            }
            Ok(())
        }
        if self.tries.is_empty() {
            return Err("iceberg contract has no tries");
        }
        for attempt in self.tries {
            proper_reduced((
                attempt.chance_numerator,
                attempt.chance_denominator,
            ))?;
        }
        proper_reduced(self.vanilla_ellipse_chance)?;
        proper_reduced(self.horizon_body_ellipse_chance)?;
        proper_reduced(self.horizon_body_snow_on_top_chance)?;
        match self.blue_share_of_try {
            Some(share) => {
                proper_reduced(share)?;
                if self.tries.len() != 1
                    || self.tries[0].kind.is_some()
                {
                    return Err(
                        "blue share requires one kindless try",
                    );
                }
            }
            None => {
                let kinds: Vec<Option<IcebergKind>> =
                    self.tries.iter().map(|t| t.kind).collect();
                if kinds
                    != [
                        Some(IcebergKind::Packed),
                        Some(IcebergKind::Blue),
                    ]
                {
                    return Err(
                        "shareless contract needs packed \
                         then blue tries",
                    );
                }
            }
        }
        if !self.derived_rates_consistent() {
            return Err(
                "iceberg derived rates are inconsistent",
            );
        }
        if *self != iceberg_rate_contract(self.edition) {
            return Err(
                "iceberg contract drifts from canonical \
                 vanilla rates",
            );
        }
        Ok(())
    }
}

/// One Horizon write, as a Bedrock cell. Stamp in order;
/// later writes win (see `IcebergOutcome::final_cells`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IcebergCell {
    pub pos: (i32, i32, i32),
    /// Full Bedrock name, e.g. `minecraft:packed_ice`,
    /// `minecraft:snow` (full snow block), `minecraft:snow_layer`,
    /// `minecraft:water`, `minecraft:air`.
    pub name: &'static str,
}

/// Result of one iceberg placement: Horizon's success flag
/// (always `true` on the iceberg arm) plus every write it
/// made, in order — including carve/smooth writes of
/// air/water over cells it placed earlier in the same call.
#[derive(Clone, Debug, Default)]
pub struct IcebergOutcome {
    pub placed: bool,
    pub cells: Vec<IcebergCell>,
}

impl IcebergOutcome {
    /// Final cell per position (last write wins), sorted by
    /// position — the set `stamp_report` classifies; the
    /// caller stamps only the report's cells, never this.
    fn final_cells(&self) -> Vec<IcebergCell> {
        let mut by_pos: BTreeMap<(i32, i32, i32), IcebergCell> =
            BTreeMap::new();
        for cell in &self.cells {
            by_pos.insert(cell.pos, *cell);
        }
        by_pos.into_values().collect()
    }
    /// Count of final cells with this Bedrock name.
#[cfg(all(test, feature = "g4-tests"))]
    pub fn count(&self, name: &str) -> usize {
        self.final_cells()
            .iter()
            .filter(|c| c.name == name)
            .count()
    }
}

/// Keep-one decision for one final cell against the
/// guard's ledger — the single classification every
/// caller path shares, so no caller re-derives it by
/// comparing `claimed_name` itself. Only
/// `SuppressIdentical` is a duplicate: the same position
/// already carries the same Bedrock name, so stamping
/// again would double-stamp. A different name at a
/// claimed position is a real later write in vanilla
/// order (`StampOverwrite`, carrying the name it
/// replaces) and must stamp; collapsing it into the
/// duplicate case would merge vanilla's separate
/// surface-iceberg and feature systems into one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IcebergDuplicateDecision {
    /// Nothing claimed at the position: stamp it.
    StampNew,
    /// A different name is claimed there: stamp over it.
    StampOverwrite {
        /// Name currently claimed at the position.
        previous: &'static str,
    },
    /// The identical position+name is already claimed:
    /// keep the one already stamped, emit nothing.
    SuppressIdentical,
}

impl IcebergDuplicateDecision {
    /// Whether the caller must hand the cell to
    /// `Gen::put` (new or overwrite), as opposed to
    /// suppressing it as an identical duplicate.
#[cfg(all(test, feature = "g4-tests"))]
    pub fn should_stamp(self) -> bool {
        !matches!(self, Self::SuppressIdentical)
    }
    /// Whether this cell is a keep-one duplicate.
#[cfg(all(test, feature = "g4-tests"))]
    pub fn is_duplicate(self) -> bool {
        matches!(self, Self::SuppressIdentical)
    }
}

/// What one guarded stamp actually emits: the cells to hand
/// to `Gen::put` (exactly once), the final cells withheld
/// as identical position+name duplicates, and Horizon's
/// placed flag split out so an empty stamp is never
/// ambiguous. Accounting is complete for a placed
/// outcome: `cells.len() + suppressed_cells.len()` is the
/// outcome's final-cell count, and adding
/// `collapsed_writes` (raw writes the outcome's own
/// last-write-wins dedup folded away before the ledger
/// ever saw them) gives its raw write count — every
/// write is classified exactly once. An unplaced outcome
/// reports all-empty with `placed == false`, whatever
/// cells it carried.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IcebergStampReport {
    pub placed: bool,
    /// Cells to stamp once (`StampNew` + `StampOverwrite`
    /// decisions), sorted by position.
    pub cells: Vec<IcebergCell>,
    /// Final cells withheld as `SuppressIdentical`
    /// duplicates, sorted by position. Never stamp or
    /// `release_stamped` these: the kept original is
    /// still claimed under the same name.
    pub suppressed_cells: Vec<IcebergCell>,
    /// `suppressed_cells.len()`, kept as a plain count
    /// for callers that only log the suppression total.
    pub suppressed_duplicates: usize,
    /// The `StampOverwrite` subset of `cells`, each with
    /// the claimed name it replaces, so a caller can
    /// audit (or undo) exactly which prior cells this
    /// stamp overwrote without re-reading the ledger.
    pub overwritten: Vec<(IcebergCell, &'static str)>,
    /// Raw writes collapsed inside the outcome itself
    /// (carve/smooth rewrites of a position, last write
    /// wins) before the keep-one ledger decision.
    pub collapsed_writes: usize,
}

impl IcebergStampReport {
    /// Distinct final positions the outcome carried:
    /// stamped plus suppressed. Zero for unplaced.
#[cfg(all(test, feature = "g4-tests"))]
    pub fn final_len(&self) -> usize {
        self.cells.len() + self.suppressed_cells.len()
    }
}

/// Keep-one double-stamp ledger for one chunk decoration
/// pass (pass6). The material_stage surface iceberg and this
/// feature are separate vanilla systems, and Java's packed
/// and blue tries can both fire — none of that may be
/// collapsed — but the same position with the same Bedrock
/// name must stamp exactly once per pass, however many
/// outcomes, regenerated overlays, or overlapping systems
/// re-emit it. Claim the material walk's already-stamped
/// cells first (`claim_stamped_cells`), then stamp each
/// outcome through `stamp_report` and emit only its cells.
/// A different name at a claimed position is a real later
/// write in vanilla order and always passes, updating the
/// ledger; only identical rewrites are suppressed. An
/// unplaced outcome stamps and claims nothing, even if it
/// carries cells. One guard per pass: a fresh guard per
/// attempt defeats it, a guard shared across chunks would
/// suppress a neighbour's legitimate stamp (production
/// constructs a fresh guard per pass; `reset` is test-only).
#[derive(Clone, Debug, Default)]
pub struct IcebergStampGuard {
    /// Claim stack per position, oldest first, current
    /// name last. A stack, not one remembered predecessor:
    /// overwriting A -> B -> C and then releasing the
    /// bounds-clipped C, then B, must restore A, or the
    /// next identical A would wrongly stamp again and
    /// break keep-one. Identical re-claims via
    /// `claim_stamped_cells` push a layer too (two systems
    /// really asserting the same cell), so releasing one
    /// layer still leaves the name claimed; suppressed
    /// duplicates never claim, so they add no layer.
    claimed: BTreeMap<(i32, i32, i32), Vec<&'static str>>,
}

impl IcebergStampGuard {
    pub fn new() -> Self {
        Self::default()
    }
#[cfg(all(test, feature = "g4-tests"))]
    pub fn is_empty(&self) -> bool {
        self.claimed.is_empty()
    }
#[cfg(all(test, feature = "g4-tests"))]
    pub fn len(&self) -> usize {
        self.claimed.len()
    }
#[cfg(all(test, feature = "g4-tests"))]
    pub fn reset(&mut self) {
        self.claimed.clear();
    }
    /// Name currently claimed at `pos`, if any.
    fn claimed_name(
        &self,
        pos: (i32, i32, i32),
    ) -> Option<&'static str> {
        self.claimed
            .get(&pos)
            .and_then(|stack| stack.last().copied())
    }
    /// Keep-one decision for `cell` against the current
    /// ledger, claiming nothing: previewing the same
    /// cell twice decides identically, and a later
    /// `stamp_report` still emits it if it should stamp.
    /// `stamp_report`/`preview_new` classify through this
    /// same decision, so a caller pre-checking bounds or
    /// budget per cell can never disagree with the stamp.
    fn duplicate_decision(
        &self,
        cell: IcebergCell,
    ) -> IcebergDuplicateDecision {
        match self.claimed_name(cell.pos) {
            None => IcebergDuplicateDecision::StampNew,
            Some(previous) if previous == cell.name => {
                IcebergDuplicateDecision::SuppressIdentical
            }
            Some(previous) => {
                IcebergDuplicateDecision::StampOverwrite {
                    previous,
                }
            }
        }
    }
    fn claim(&mut self, cell: IcebergCell) {
        self.claimed
            .entry(cell.pos)
            .or_default()
            .push(cell.name);
    }
    /// Claim cells already stamped by another system (the
    /// material_stage surface iceberg) so an outcome
    /// re-emitting them identically is suppressed, while a
    /// different-name feature write over them still stamps.
    /// Returns how many cells changed the claimed name;
    /// an identical re-claim changes no name (not counted)
    /// but still pushes a claim layer, so one later
    /// `release_stamped` of that name cannot unclaim a
    /// cell another system also asserted. An exact
    /// duplicate repeated back-to-back within ONE call
    /// counts once, though: a caller list repeating a
    /// cell (the production claim list is built per
    /// snapshot position, so a repeat is a bug, not two
    /// systems) must not push phantom layers that a
    /// later single release could never peel, leaving
    /// the name claimed forever. Two systems asserting
    /// the same cell claim in separate calls. A repeat
    /// after a different name at the same position is
    /// NOT a duplicate: `packed -> blue -> packed` is
    /// an ordered overwrite chain whose final claimed
    /// name is packed, and folding the last packed away
    /// would leave blue claimed over a cell the caller
    /// last asserted as packed.
    pub fn claim_stamped_cells(
        &mut self,
        cells: impl IntoIterator<Item = IcebergCell>,
    ) -> usize {
        let mut changed = 0;
        let mut previous: Option<((i32, i32, i32), &'static str)> =
            None;
        for cell in cells {
            if previous == Some((cell.pos, cell.name)) {
                continue;
            }
            previous = Some((cell.pos, cell.name));
            if self.claimed_name(cell.pos) != Some(cell.name) {
                changed += 1;
            }
            self.claim(cell);
        }
        changed
    }
    /// The stamp `stamp_report` would emit, without
    /// claiming anything.
    fn preview_new(
        &self,
        outcome: &IcebergOutcome,
    ) -> IcebergStampReport {
        if !outcome.placed {
            return IcebergStampReport::default();
        }
        // final_cells is the keep-one set within the outcome
        // (raw writes repeat carved/smoothed positions, last
        // write wins); the ledger decision is keep-one
        // across outcomes and systems. Both folds are
        // reported, so no write vanishes unclassified.
        let final_cells = outcome.final_cells();
        let mut report = IcebergStampReport {
            placed: true,
            collapsed_writes: outcome
                .cells
                .len()
                .saturating_sub(final_cells.len()),
            ..IcebergStampReport::default()
        };
        for cell in final_cells {
            match self.duplicate_decision(cell) {
                IcebergDuplicateDecision::SuppressIdentical => {
                    report.suppressed_cells.push(cell);
                }
                IcebergDuplicateDecision::StampNew => {
                    report.cells.push(cell);
                }
                IcebergDuplicateDecision::StampOverwrite {
                    previous,
                } => {
                    report.overwritten.push((cell, previous));
                    report.cells.push(cell);
                }
            }
        }
        report.suppressed_duplicates =
            report.suppressed_cells.len();
        report
    }
    /// Claim and return exactly the cells to stamp once.
    pub fn stamp_report(
        &mut self,
        outcome: &IcebergOutcome,
    ) -> IcebergStampReport {
        let report = self.preview_new(outcome);
        for cell in &report.cells {
            self.claim(*cell);
        }
        report
    }
    /// `stamp_report(..).cells` for callers that do not need
    /// the suppression count.
#[cfg(all(test, feature = "g4-tests"))]
    pub fn stamp_cells(
        &mut self,
        outcome: &IcebergOutcome,
    ) -> Vec<IcebergCell> {
        self.stamp_report(outcome).cells
    }
    /// Roll back cells `Gen::put` clipped outside the
    /// decoration bounds, so the ledger tracks the world,
    /// not the attempt: releasing pops one claim layer,
    /// restoring the name beneath it (or unclaiming), so
    /// the cell may stamp again in a pass whose bounds
    /// include it and an identical cell under it stays
    /// suppressed. Only the current top layer can be
    /// released — releasing a name the ledger does not
    /// currently hold at that position is a no-op. Never
    /// release `suppressed_cells`: they never claimed,
    /// and their name matches the kept original's top
    /// layer, so releasing one would pop the original.
    /// An exact duplicate repeated back-to-back within
    /// ONE call releases once (the production clipped
    /// list carries unique positions, so a repeat is a
    /// double-release bug and must not pop the kept
    /// layer beneath); call again to peel another
    /// identical layer. A same-position sequence still
    /// peels stepwise in list order, including a name
    /// that recurs after a different one
    /// (`packed -> blue -> packed` over a
    /// packed/blue/packed stack, top first, peels
    /// all three).
    /// Returns how many claims were rolled back.
    pub fn release_stamped(
        &mut self,
        cells: impl IntoIterator<Item = IcebergCell>,
    ) -> usize {
        let mut released = 0;
        let mut previous: Option<((i32, i32, i32), &'static str)> =
            None;
        for cell in cells {
            if previous == Some((cell.pos, cell.name)) {
                continue;
            }
            previous = Some((cell.pos, cell.name));
            let Some(stack) = self.claimed.get_mut(&cell.pos)
            else {
                continue;
            };
            if stack.last() != Some(&cell.name) {
                continue;
            }
            stack.pop();
            released += 1;
            if stack.is_empty() {
                self.claimed.remove(&cell.pos);
            }
        }
        released
    }
}

// ---------------------------------------------------------------------------
// Minimal synthetic palette + bindings (boundary only; no
// Bedrock name ever resolves through this registry).
// ---------------------------------------------------------------------------

const CLASS_FULL: u8 = 1; // solid + can-occlude + full shape
const CLASS_REPLACEABLE: u8 = 2;
const CLASS_LIQUID: u8 = 4;

struct Palette {
    /// (short Java name, properties) per state id, in order.
    states: Vec<(&'static str, Vec<(&'static str, String)>)>,
    flags: Vec<u8>,
    /// Default state id per short name (first state built).
    defaults: HashMap<&'static str, u32>,
}

fn build_palette() -> Palette {
    let mut palette = Palette {
        states: Vec::new(),
        flags: Vec::new(),
        defaults: HashMap::new(),
    };
    let push = |palette: &mut Palette,
                    name: &'static str,
                    props: Vec<(&'static str, String)>,
                    class: u8| {
        let id = palette.states.len() as u32;
        palette.defaults.entry(name).or_insert(id);
        palette.states.push((name, props));
        palette.flags.push(class);
    };
    // Air trio: FeatureBlockBindings requires all three.
    for name in ["air", "cave_air", "void_air"] {
        push(&mut palette, name, Vec::new(), CLASS_REPLACEABLE);
    }
    // FeatureBlocks' five + the iceberg blocks.
    for name in [
        "stone",
        "cobblestone",
        "end_stone",
        "obsidian",
        "ice",
        "packed_ice",
        "blue_ice",
        "snow_block",
    ] {
        push(&mut palette, name, Vec::new(), CLASS_FULL);
    }
    // Fluids: every level, source (0) first = default.
    for level in 0..=15 {
        push(
            &mut palette,
            "water",
            vec![("level", level.to_string())],
            CLASS_LIQUID | CLASS_REPLACEABLE,
        );
    }
    for level in 0..=15 {
        push(
            &mut palette,
            "lava",
            vec![("level", level.to_string())],
            CLASS_LIQUID,
        );
    }
    // Java snow layer; default layers=1. This is the state
    // the features palette lacks and iceberg decode needs.
    for layers in 1..=8 {
        push(
            &mut palette,
            "snow",
            vec![("layers", layers.to_string())],
            CLASS_REPLACEABLE,
        );
    }
    // The 162 pale_moss_carpet states BlockPlacementBindings
    // mandates (bottom x 4 sides of none/low/tall); default
    // bottom=true, all sides none (built first).
    for bottom in ["true", "false"] {
        for north in ["none", "low", "tall"] {
            for east in ["none", "low", "tall"] {
                for south in ["none", "low", "tall"] {
                    for west in ["none", "low", "tall"] {
                        push(
                            &mut palette,
                            "pale_moss_carpet",
                            vec![
                                ("bottom", bottom.to_string()),
                                ("north", north.to_string()),
                                ("east", east.to_string()),
                                ("south", south.to_string()),
                                ("west", west.to_string()),
                            ],
                            CLASS_REPLACEABLE,
                        );
                    }
                }
            }
        }
    }
    palette
}

/// Build registry + full feature bindings over the palette
/// and hand them to `f` (bindings borrow the registry).
/// Panics only on a bug in the fixed palette above, never on
/// caller input.
fn with_bindings<R>(
    palette: &Palette,
    f: impl FnOnce(
        &horizon_world::worldgen::block_feature::FeatureBlockBindings<'_>,
    ) -> R,
) -> R {
    use horizon_core::nbt::Tag;
    let states: Vec<Tag> = palette
        .states
        .iter()
        .map(|(name, props)| {
            let mut entries = vec![(
                "id",
                Tag::String(format!("minecraft:{name}").as_str().into()),
            )];
            if !props.is_empty() {
                entries.push((
                    "properties",
                    Tag::compound(
                        props.iter().map(|(k, v)| {
                            (*k, Tag::String(v.as_str().into()))
                        }),
                    ),
                ));
            }
            Tag::compound(entries)
        })
        .collect();
    let defaults: horizon_core::nbt::Compound = palette
        .defaults
        .iter()
        .map(|(name, id)| {
            (
                format!("minecraft:{name}").as_str().into(),
                Tag::Int(*id as i32),
            )
        })
        .collect();
    let registry = horizon_world::registry::BlockRegistry::from_nbt(
        &Tag::compound([
            (
                "DataVersion",
                Tag::Int(horizon_world::DATA_VERSION),
            ),
            ("states", Tag::List(states.clone())),
            ("defaults", Tag::Compound(defaults)),
        ]),
    )
    .expect("iceberg palette registry is valid");
    // Two shapes: empty, and the full cube (solid-render /
    // occlusion for CLASS_FULL blocks).
    let shape = |full: bool| {
        let coords = if full {
            vec![0.0f64.to_bits() as i64, 1.0f64.to_bits() as i64]
        } else {
            vec![0]
        };
        Tag::compound([
            ("x", Tag::LongArray(coords.clone())),
            ("y", Tag::LongArray(coords.clone())),
            ("z", Tag::LongArray(coords)),
            (
                "occupied",
                Tag::ByteArray(if full { vec![1] } else { vec![] }),
            ),
            ("cube", Tag::Byte(i8::from(full))),
            ("cube_axes", Tag::Byte(if full { 7 } else { 0 })),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            (
                "discrete_max",
                Tag::IntArray(vec![i32::from(full); 3]),
            ),
        ])
    };
    let cached: Vec<i32> = palette
        .flags
        .iter()
        .map(|class| i32::from(class & CLASS_FULL != 0))
        .collect();
    let collision_tag = Tag::compound([
        (
            "DataVersion",
            Tag::Int(horizon_world::DATA_VERSION),
        ),
        ("states", Tag::List(states.clone())),
        (
            "shapes",
            Tag::List(vec![shape(false), shape(true)]),
        ),
        ("cached_shapes", Tag::IntArray(cached)),
    ]);
    let collisions =
        horizon_world::collision::CachedCollisionRegistry::from_nbt(
            &collision_tag,
            &registry,
        )
        .expect("iceberg palette collisions are valid");
    let mut block_flags: horizon_core::nbt::Compound =
        BTreeMap::new();
    for (name, id) in &palette.defaults {
        let class = palette.flags[*id as usize];
        // BlockDefinitionProperties bits: 1 force-solid-on,
        // 2 force-solid-off, 4 replaceable, 8 liquid,
        // 16 can-occlude.
        let mut bits = 0i8;
        if class & CLASS_FULL != 0 {
            bits |= 1 | 16;
        }
        if class & CLASS_REPLACEABLE != 0 {
            bits |= 4;
        }
        if class & CLASS_LIQUID != 0 {
            bits |= 8;
        }
        if matches!(*name, "air" | "cave_air" | "void_air") {
            bits |= 2;
        }
        block_flags.insert(
            format!("minecraft:{name}").as_str().into(),
            Tag::Byte(bits),
        );
    }
    let properties =
        horizon_world::block_properties::BlockPropertiesRegistry::from_nbt(
            &Tag::compound([
                (
                    "DataVersion",
                    Tag::Int(horizon_world::DATA_VERSION),
                ),
                ("states", Tag::List(states)),
                ("blocks", Tag::Compound(block_flags)),
                ("occlusion", collision_tag),
            ]),
            &collisions,
        )
        .expect("iceberg palette properties are valid");
    let tags: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let providers =
        horizon_world::worldgen::state_provider::StateProviderBindings::new(
            &registry,
            BTreeSet::new(),
            &tags,
        )
        .expect("iceberg state providers are valid")
        .with_block_properties(&properties)
        .expect("iceberg provider properties are valid");
    let catalog =
        horizon_world::worldgen::state_provider::StateProviderCatalog::from_resources(
            &BTreeMap::new(),
        )
        .expect("empty provider catalog is valid");
    let mossy_carpets: BTreeSet<String> =
        ["minecraft:pale_moss_carpet".to_string()]
            .into_iter()
            .collect();
    let placement =
        horizon_world::block_placement::BlockPlacementBindings::new(
            &registry,
            &properties,
            &BTreeSet::new(),
            &mossy_carpets,
        )
        .expect("iceberg placement bindings are valid");
    let bindings =
        horizon_world::worldgen::block_feature::FeatureBlockBindings::with_tags(
            &registry,
            BTreeSet::new(),
            &tags,
        )
        .expect("iceberg feature bindings are valid")
        .with_block_properties(&properties)
        .expect("iceberg binding properties are valid")
        .with_state_providers(providers, catalog, placement)
        .expect("iceberg binding providers are valid");
    f(&bindings)
}

thread_local! {
    /// Decoded iceberg features, cached per generation
    /// thread (bindings/registry rebuilt only on a cache
    /// miss; two kinds). Palette construction is
    /// deterministic, so cached state ids always match the
    /// world adapter's palette.
    static ICEBERG_FEATURES: std::cell::RefCell<
        [Option<FeatureDefinition>; 2],
    > = const { std::cell::RefCell::new([None, None]) };
}

fn iceberg_feature(
    kind: IcebergKind,
    palette: &Palette,
) -> Result<FeatureDefinition, String> {
    let slot = match kind {
        IcebergKind::Packed => 0,
        IcebergKind::Blue => 1,
    };
    ICEBERG_FEATURES.with(|cache| {
        if let Some(feature) = &cache.borrow()[slot] {
            return Ok(feature.clone());
        }
        let feature = with_bindings(palette, |bindings| {
            FeatureDefinition::from_json_with_blocks(
                kind.json(),
                bindings,
            )
        })
        .map_err(|e| e.to_string())?;
        // The dispatcher must have taken the iceberg arm;
        // anything else is a vendored-decode surprise, not a
        // caller error, and must not place silently.
        if !matches!(feature, FeatureDefinition::Iceberg(_)) {
            return Err(
                "iceberg JSON did not decode as minecraft:iceberg"
                    .to_string(),
            );
        }
        cache.borrow_mut()[slot] = Some(feature.clone());
        Ok(feature)
    })
}

fn feature_blocks(palette: &Palette) -> FeatureBlocks {
    let id = |name: &str| BlockStateId(palette.defaults[name]);
    FeatureBlocks {
        air: id("air"),
        stone: id("stone"),
        cobblestone: id("cobblestone"),
        end_stone: id("end_stone"),
        obsidian: id("obsidian"),
    }
}

/// Caller world adapter: reads block names, records Horizon
/// writes over an overlay (later reads in the same feature
/// see earlier writes, as in Horizon — smoothing and the
/// cut-out carve depend on it).
struct IcebergWorld<'a> {
    palette: &'a Palette,
    block: &'a dyn Fn(i32, i32, i32) -> Option<&'static str>,
    overlay: HashMap<(i32, i32, i32), u32>,
    writes: Vec<((i32, i32, i32), u32)>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
}

impl IcebergWorld<'_> {
    fn state_id(&self, name: &str) -> u32 {
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        let short = match short {
            // Bedrock `snow` is the full snow block (Java
            // `snow_block`); only `snow_layer` is Java `snow`.
            // Reading Bedrock snow as the layer made Horizon
            // refuse to replace it (it replaces snow_block).
            "snow" | "snow_block" => "snow_block",
            "snow_layer" => "snow",
            "flowing_water" => "water",
            "flowing_lava" => "lava",
            other => other,
        };
        self.palette
            .defaults
            .get(short)
            .copied()
            .unwrap_or(self.palette.defaults["stone"])
    }
    fn read_id(&self, x: i32, y: i32, z: i32) -> u32 {
        // Out-of-height reads are air in vanilla, whatever
        // the caller closure would answer there: Horizon's
        // clipped over/under layers still read (and draw
        // RNG on) those cells, so a solid closure answer
        // above the ceiling / below the floor would change
        // replaceability and the draw stream for layers
        // that can never stamp.
        if !(self.min_y..=self.max_y).contains(&y) {
            return self.palette.defaults["air"];
        }
        if let Some(id) = self.overlay.get(&(x, y, z)) {
            return *id;
        }
        match (self.block)(x, y, z) {
            None => self.palette.defaults["air"],
            Some(name) => self.state_id(name),
        }
    }
    fn write(&mut self, pos: [i32; 3], state: u32) {
        // Dimension ceiling/floor: Horizon can stamp up to
        // ~42 above sea level (and carve/smooth one higher);
        // never hand the caller cells it cannot stamp.
        if !(self.min_y..=self.max_y).contains(&pos[1]) {
            return;
        }
        let key = (pos[0], pos[1], pos[2]);
        // Keep-one at the write boundary: a rewrite of a
        // cell this feature already wrote (smooth/carve
        // re-touching its own air/body) with the same
        // BEDROCK name is not recorded again, so no
        // consumer of the raw sequence can double-stamp
        // it. Bedrock name, not state id: water levels,
        // snow layers, and the air trio are distinct Java
        // states that all stamp as one Bedrock cell, so
        // an id-only check would record the same
        // position+name twice. The overlay still takes
        // the new state id, so later reads in this
        // feature see the write Horizon made. Only the
        // feature's own overlay counts — a first write
        // matching the pre-existing snapshot name still
        // records, since the assembled chunk may differ
        // from the snapshot (material-walk surface
        // iceberg) and the feature write must win in
        // feature-after-surface order.
        if let Some(&existing) = self.overlay.get(&key) {
            if bedrock_name(
                self.palette.states[existing as usize].0,
            ) == bedrock_name(
                self.palette.states[state as usize].0,
            ) {
                self.overlay.insert(key, state);
                return;
            }
        }
        self.overlay.insert(key, state);
        self.writes.push((key, state));
    }
    fn outcome(&self, placed: bool) -> IcebergOutcome {
        IcebergOutcome {
            placed,
            cells: self
                .writes
                .iter()
                .map(|(pos, id)| IcebergCell {
                    pos: *pos,
                    name: bedrock_name(
                        self.palette.states[*id as usize].0,
                    ),
                })
                .collect(),
        }
    }
}

/// Java palette name -> Bedrock name for every block the
/// iceberg feature can write (body, snow_block, air, water,
/// snow layer); anything else is a palette bug and reads as
/// stone rather than stamping an unknown name.
fn bedrock_name(java: &str) -> &'static str {
    match java {
        "air" | "cave_air" | "void_air" => "minecraft:air",
        "water" => "minecraft:water",
        "ice" => "minecraft:ice",
        "packed_ice" => "minecraft:packed_ice",
        "blue_ice" => "minecraft:blue_ice",
        // Bedrock id of the full snow block; the Java id
        // `minecraft:snow_block` is unregistered in Bedrock
        // and falls back to stone when stamped.
        "snow_block" => "minecraft:snow",
        "snow" => "minecraft:snow_layer",
        _ => "minecraft:stone",
    }
}

impl horizon_world::worldgen::feature::FeatureWorld
    for IcebergWorld<'_>
{
    type Error = std::convert::Infallible;
    fn block(
        &mut self,
        position: [i32; 3],
    ) -> Result<BlockStateId, Self::Error> {
        Ok(BlockStateId(
            self.read_id(position[0], position[1], position[2]),
        ))
    }
    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        self.write(position, state.0);
        Ok(true)
    }
}

impl horizon_world::worldgen::placement::PlacementContext
    for IcebergWorld<'_>
{
    fn generation(
        &self,
    ) -> horizon_world::worldgen::anchor::WorldGenerationContext
    {
        // Iceberg's place() reads sea_level from here and
        // overwrites the origin y with it — this must be the
        // caller's datum, not a hardcoded overworld value.
        horizon_world::worldgen::anchor::WorldGenerationContext::from_inclusive_bounds(
            self.min_y,
            self.max_y,
            self.sea_level,
        )
    }
    fn min_y(
        &mut self,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        Ok(self.min_y)
    }
    fn max_y(
        &mut self,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        Ok(self.max_y)
    }
    fn sea_level(
        &mut self,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        Ok(self.sea_level)
    }
    fn block_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        BlockStateId,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        Ok(BlockStateId(
            self.read_id(position[0], position[1], position[2]),
        ))
    }
    fn set_section_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.write(position, state.0);
        Ok(())
    }
    fn height(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        _x: i32,
        _z: i32,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        // No heightmap is modelled here, so say so
        // instead of guessing one. The old scan returned
        // first-non-air for every kind (OceanFloor must
        // ignore water, MotionBlocking must ignore a
        // snow layer), read the production caller's
        // truncated snapshot (sea_level +/- 43) as air
        // above it, and decremented past i32::MIN on an
        // all-air column at that floor. Iceberg's place
        // never queries height (it reads sea_level from
        // `generation()`), so refusing changes no
        // stamped cell; a future arm that does query
        // gets an honest error, not a fabricated surface.
        Err(horizon_world::worldgen::placement::
            PlacementQueryError::Unavailable)
    }
}

/// Place one vanilla iceberg through Horizon's own
/// `IcebergFeature::place` (via the public dispatcher) at
/// `origin` — origin y is overwritten with `sea_level` by
/// Horizon, exactly as vanilla. Existing blocks are read
/// from `block` (see module docs for name rules); Horizon
/// replaces only air / snow_block / ice / water and carves
/// its own body back to air (above water) or water (below).
/// Inverted bounds, a sea level outside them, or an origin
/// x/z / sea level within the body's reach of the i32
/// extremes error before any RNG draw: Horizon's offsets
/// wrap (`wrapping_add`), so a body stamped at
/// `i32::MAX` would reappear at `i32::MIN` in-height
/// instead of clipping. Execution errors are Horizon's,
/// as text.
#[allow(clippy::too_many_arguments)]
pub fn iceberg_cells<R: RandomSource>(
    kind: IcebergKind,
    origin: (i32, i32, i32),
    sea_level: i32,
    min_y: i32,
    max_y: i32,
    rng: &mut R,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<IcebergOutcome, String> {
    // Rational-helper gate on the generation output
    // itself: both canonical contracts must validate
    // (which cross-checks every derived rational via
    // `derived_rates_consistent`) before any RNG draw
    // or Horizon placement, so this entry point cannot
    // stamp at drifted rates even if a caller skipped
    // its own `validate()`. Canonical contracts always
    // pass; failure means the rate table/helpers broke.
    for edition in [IcebergEdition::Java, IcebergEdition::Bedrock]
    {
        iceberg_rate_contract(edition)
            .validate()
            .map_err(|e| {
                format!("iceberg rate contract invalid: {e}")
            })?;
    }
    if min_y > max_y {
        return Err(format!(
            "inverted dimension bounds {min_y} > {max_y}"
        ));
    }
    if !(min_y..=max_y).contains(&sea_level) {
        return Err(format!(
            "sea level {sea_level} outside {min_y}..={max_y}"
        ));
    }
    // The generation context carries height as i32;
    // bounds wider than that would overflow it.
    if i64::from(max_y) - i64::from(min_y) + 1
        > i64::from(i32::MAX)
    {
        return Err(format!(
            "dimension bounds {min_y}..={max_y} exceed \
             i32 height"
        ));
    }
    // Horizon's position offsets wrap, and its reads and
    // writes reach |xo|,|zo| <= 11 (smooth ring) and
    // sea_level - 42 ..= sea_level + 43 (cut-out carve
    // below, over + smooth/carve above). An origin or
    // sea level nearer than that to an i32 extreme
    // would wrap cells to the opposite side of the
    // world, in-height and stampable, instead of
    // clipping at the dimension bounds. Margins are
    // rounded up (32 / 64) so a future reach change
    // inside them stays safe; origin y is not checked,
    // Horizon overwrites it with sea_level. The
    // production caller passes a chunk column and
    // SEA_LEVEL, nowhere near either margin.
    for (label, value, reach) in [
        ("origin x", origin.0, 32),
        ("origin z", origin.2, 32),
        ("sea level", sea_level, 64),
    ] {
        if value.checked_sub(reach).is_none()
            || value.checked_add(reach).is_none()
        {
            return Err(format!(
                "iceberg {label} {value} within {reach} \
                 of an i32 extreme; body offsets would wrap"
            ));
        }
    }
    // The 213-state palette is fixed; build it once per
    // process, not per fired try (the decoded features
    // above are already thread-cached).
    static PALETTE: std::sync::OnceLock<Palette> =
        std::sync::OnceLock::new();
    let palette = PALETTE.get_or_init(build_palette);
    let feature = iceberg_feature(kind, palette)?;
    let blocks = feature_blocks(palette);
    let mut world = IcebergWorld {
        palette,
        block,
        overlay: HashMap::new(),
        writes: Vec::new(),
        min_y,
        max_y,
        sea_level,
    };
    let placed = feature
        .place(
            &mut world,
            rng,
            [origin.0, origin.1, origin.2],
            blocks,
        )
        .map_err(|e| e.to_string())?;
    Ok(world.outcome(placed))
}

/// Open-ocean preset: water below `sea_level`, air at and
/// above it. A frozen surface-ice sheet is not read (the
/// body still stamps over where it would be); use
/// `iceberg_cells` with a terrain closure for that.
#[cfg(all(test, feature = "g4-tests"))]
pub fn iceberg_cells_ocean<R: RandomSource>(
    kind: IcebergKind,
    origin: (i32, i32, i32),
    sea_level: i32,
    min_y: i32,
    max_y: i32,
    rng: &mut R,
) -> Result<IcebergOutcome, String> {
    iceberg_cells(
        kind,
        origin,
        sea_level,
        min_y,
        max_y,
        rng,
        &|_x, y, _z| {
            if y < sea_level {
                Some("minecraft:water")
            } else {
                None
            }
        },
    )
}

#[cfg(all(test, feature = "g4-tests"))]
mod tests {
    use super::*;
    use horizon_core::random::LegacyRandom;

    const SEA: i32 = 63;
    const MIN_Y: i32 = -64;
    const MAX_Y: i32 = 319;

    #[test]
    fn palette_has_every_iceberg_decode_block() {
        // The exact default states IcebergFeature::decode
        // requires, incl. Java snow (absent from the
        // features vegetation palette).
        let palette = build_palette();
        for name in [
            "air",
            "water",
            "snow_block",
            "ice",
            "packed_ice",
            "blue_ice",
            "snow",
        ] {
            assert!(
                palette.defaults.contains_key(name),
                "palette missing {name}"
            );
        }
        // 162 mandated pale_moss_carpet states.
        assert_eq!(
            palette
                .states
                .iter()
                .filter(|(n, _)| *n == "pale_moss_carpet")
                .count(),
            162
        );
    }

    #[test]
    fn packed_iceberg_places_over_open_ocean() {
        let mut rng = LegacyRandom::new(42);
        let out = iceberg_cells_ocean(
            IcebergKind::Packed,
            (8, SEA, 8),
            SEA,
            MIN_Y,
            MAX_Y,
            &mut rng,
        )
        .expect("packed iceberg places");
        assert!(out.placed);
        let cells = out.final_cells();
        assert!(!cells.is_empty(), "iceberg wrote no cells");
        // Body present, above and below the sea datum
        // (vanilla over/under structure), names only from
        // the iceberg write set.
        assert!(out.count("minecraft:packed_ice") > 0);
        assert!(cells.iter().any(|c| c.pos.1 >= SEA));
        assert!(cells.iter().any(|c| c.pos.1 < SEA));
        for cell in &cells {
            assert!(
                matches!(
                    cell.name,
                    "minecraft:packed_ice"
                        | "minecraft:snow"
                        | "minecraft:snow_layer"
                        | "minecraft:air"
                        | "minecraft:water"
                ),
                "unexpected iceberg cell {}",
                cell.name
            );
            // Horizon footprint: xo/zo within -11..11 of
            // origin (a <= 11), carve a few wider.
            assert!((cell.pos.0 - 8).abs() <= 16);
            assert!((cell.pos.2 - 8).abs() <= 16);
        }
        // final_cells is deduped and sorted.
        let mut sorted = cells.clone();
        sorted.sort_by_key(|c| c.pos);
        assert_eq!(cells, sorted);
        let unique: BTreeSet<_> =
            cells.iter().map(|c| c.pos).collect();
        assert_eq!(unique.len(), cells.len());
    }

    #[test]
    fn blue_iceberg_body_is_blue_ice() {
        let mut rng = LegacyRandom::new(7);
        let out = iceberg_cells_ocean(
            IcebergKind::Blue,
            (0, SEA, 0),
            SEA,
            MIN_Y,
            MAX_Y,
            &mut rng,
        )
        .expect("blue iceberg places");
        assert!(out.placed);
        assert!(out.count("minecraft:blue_ice") > 0);
        assert_eq!(out.count("minecraft:packed_ice"), 0);
    }

    #[test]
    fn deterministic_for_same_seed_and_origin_y_ignored() {
        // Horizon overwrites origin y with sea level, so a
        // different origin y must not change the outcome.
        let run = |origin_y: i32| {
            let mut rng = LegacyRandom::new(20261214);
            iceberg_cells_ocean(
                IcebergKind::Packed,
                (100, origin_y, -50),
                SEA,
                MIN_Y,
                MAX_Y,
                &mut rng,
            )
            .expect("iceberg places")
            .final_cells()
        };
        assert_eq!(run(SEA), run(0));
        assert_eq!(run(SEA), run(MAX_Y));
    }

    #[test]
    fn solid_terrain_is_not_replaced() {
        // Unknown/existing solid reads as stone; Horizon
        // only replaces air/snow_block/ice/water, so a
        // fully solid world yields no writes.
        let mut rng = LegacyRandom::new(1);
        let out = iceberg_cells(
            IcebergKind::Packed,
            (0, SEA, 0),
            SEA,
            MIN_Y,
            MAX_Y,
            &mut rng,
            &|_x, _y, _z| Some("minecraft:stone"),
        )
        .expect("iceberg runs over stone");
        assert!(out.placed);
        assert!(out.cells.is_empty());
    }

    #[test]
    fn surface_ice_is_replaced_like_vanilla() {
        // Frozen-ocean sheet: ice at sea-1, water below,
        // air above — the body must still form.
        let mut rng = LegacyRandom::new(99);
        let out = iceberg_cells(
            IcebergKind::Packed,
            (0, SEA, 0),
            SEA,
            MIN_Y,
            MAX_Y,
            &mut rng,
            &|_x, y, _z| {
                if y == SEA - 1 {
                    Some("minecraft:ice")
                } else if y < SEA {
                    Some("minecraft:water")
                } else {
                    None
                }
            },
        )
        .expect("iceberg places on frozen ocean");
        assert!(out.count("minecraft:packed_ice") > 0);
    }

    #[test]
    fn bedrock_snow_names_map_both_ways() {
        // Output: Java snow_block -> Bedrock minecraft:snow
        // (never the unregistered minecraft:snow_block);
        // Java snow layer -> minecraft:snow_layer.
        assert_eq!(bedrock_name("snow_block"), "minecraft:snow");
        assert_eq!(bedrock_name("snow"), "minecraft:snow_layer");
        // Input: a world of Bedrock full snow blocks is
        // replaceable terrain for Horizon (Java snow_block),
        // so the body forms; reading it as the Java layer
        // (the old mapping) yielded zero writes.
        let mut rng = LegacyRandom::new(99);
        let out = iceberg_cells(
            IcebergKind::Packed,
            (0, SEA, 0),
            SEA,
            MIN_Y,
            MAX_Y,
            &mut rng,
            &|_x, _y, _z| Some("minecraft:snow"),
        )
        .expect("iceberg places over Bedrock snow blocks");
        assert!(out.count("minecraft:packed_ice") > 0);
        assert_eq!(out.count("minecraft:snow_block"), 0);
    }

    #[test]
    fn writes_are_clipped_to_dimension_bounds() {
        // Sea level at the ceiling/floor: Horizon's
        // over/under structure must not leak cells outside
        // min_y..=max_y to the caller.
        for sea in [MIN_Y, MAX_Y] {
            let mut rng = LegacyRandom::new(42);
            let out = iceberg_cells_ocean(
                IcebergKind::Packed,
                (0, sea, 0),
                sea,
                MIN_Y,
                MAX_Y,
                &mut rng,
            )
            .expect("iceberg places at bound sea level");
            assert!(!out.cells.is_empty());
            assert!(out
                .cells
                .iter()
                .all(|c| (MIN_Y..=MAX_Y).contains(&c.pos.1)));
        }
    }

    #[test]
    fn invalid_bounds_error_before_rng_draw() {
        let mut rng = LegacyRandom::new(5);
        let mut fresh = LegacyRandom::new(5);
        assert!(iceberg_cells_ocean(
            IcebergKind::Packed,
            (0, SEA, 0),
            SEA,
            MAX_Y,
            MIN_Y,
            &mut rng,
        )
        .is_err());
        assert!(iceberg_cells_ocean(
            IcebergKind::Packed,
            (0, SEA, 0),
            MAX_Y + 1,
            MIN_Y,
            MAX_Y,
            &mut rng,
        )
        .is_err());
        // Bounds wider than an i32 height overflow the
        // generation context; rejected, not wrapped.
        assert!(iceberg_cells_ocean(
            IcebergKind::Packed,
            (0, SEA, 0),
            SEA,
            i32::MIN,
            i32::MAX,
            &mut rng,
        )
        .is_err());
        assert_eq!(rng.next_long(), fresh.next_long());
    }

    #[test]
    fn java_contract_is_two_independent_tries() {
        let contract = iceberg_rate_contract(IcebergEdition::Java);
        assert_eq!(contract.edition, IcebergEdition::Java);
        // Packed and blue are separate placed features that
        // can both fire in one chunk; blue is NOT a share
        // of the packed try.
        assert_eq!(contract.tries.len(), 2);
        assert_eq!(
            contract.tries[0].placed_feature,
            Some("iceberg_packed")
        );
        assert_eq!(contract.tries[0].kind, Some(IcebergKind::Packed));
        assert_eq!(
            (
                contract.tries[0].chance_numerator,
                contract.tries[0].chance_denominator
            ),
            (1, 16)
        );
        assert_eq!(
            contract.tries[1].placed_feature,
            Some("iceberg_blue")
        );
        assert_eq!(contract.tries[1].kind, Some(IcebergKind::Blue));
        assert_eq!(
            (
                contract.tries[1].chance_numerator,
                contract.tries[1].chance_denominator
            ),
            (1, 200)
        );
        assert_eq!(contract.blue_share_of_try, None);
        assert_eq!(contract.expected_packed_per_chunk(), (1, 16));
        assert_eq!(contract.expected_blue_per_chunk(), (1, 200));
        assert_eq!(contract.vanilla_ellipse_chance, (3, 10));
    }

    #[test]
    fn bedrock_contract_is_one_try_with_blue_share() {
        let contract =
            iceberg_rate_contract(IcebergEdition::Bedrock);
        assert_eq!(contract.edition, IcebergEdition::Bedrock);
        // One try per chunk; kind is conditional, so the
        // try itself carries no kind and no asserted
        // placed-feature identifier.
        assert_eq!(contract.tries.len(), 1);
        assert_eq!(contract.tries[0].placed_feature, None);
        assert_eq!(contract.tries[0].kind, None);
        assert_eq!(
            (
                contract.tries[0].chance_numerator,
                contract.tries[0].chance_denominator
            ),
            (1, 8)
        );
        assert_eq!(contract.blue_share_of_try, Some((1, 100)));
        // 1/8 * 99/100 and 1/8 * 1/100, exact.
        assert_eq!(contract.expected_packed_per_chunk(), (99, 800));
        assert_eq!(contract.expected_blue_per_chunk(), (1, 800));
        assert_eq!(contract.vanilla_ellipse_chance, (1, 5));
    }

    #[test]
    fn contract_never_matches_the_deleted_invented_gate() {
        // Regression guard for the deleted local disc: a
        // single 0.10 gate with a 25% blue share. Neither
        // edition may collapse to that shape, and blue must
        // stay two orders of magnitude rarer than packed.
        for edition in [IcebergEdition::Java, IcebergEdition::Bedrock]
        {
            let contract = iceberg_rate_contract(edition);
            for attempt in contract.tries {
                assert_ne!(
                    (
                        attempt.chance_numerator,
                        attempt.chance_denominator
                    ),
                    (1, 10),
                    "invented 0.10 gate reintroduced"
                );
                assert!(attempt.chance_denominator > 0);
                assert!(
                    attempt.chance_numerator
                        < attempt.chance_denominator
                );
            }
            assert_ne!(contract.blue_share_of_try, Some((1, 4)));
            let (blue_num, blue_den) =
                contract.expected_blue_per_chunk();
            let (packed_num, packed_den) =
                contract.expected_packed_per_chunk();
            // Packed outnumbers blue by >12x in both
            // editions (Java 12.5x, Bedrock 99x); asserted
            // in exact cross-product form, no float gate.
            assert!(
                blue_num * packed_den * 12
                    < packed_num * blue_den,
                "blue icebergs far too common for {edition:?}"
            );
        }
        // The editions genuinely differ; wiring one where
        // the other was meant is a visible contract change.
        assert_ne!(
            iceberg_rate_contract(IcebergEdition::Java),
            iceberg_rate_contract(IcebergEdition::Bedrock)
        );
    }

    #[test]
    fn derived_rates_are_exact_for_both_editions() {
        let java = iceberg_rate_contract(IcebergEdition::Java);
        // 1/16 + 1/200, 1 - 15/16*199/200, 1/16*1/200,
        // (1/200)/(27/400) — all exact, no float anywhere.
        assert_eq!(java.expected_total_per_chunk(), (27, 400));
        assert_eq!(
            java.probability_at_least_one_per_chunk(),
            (43, 640)
        );
        assert_eq!(
            java.probability_both_kinds_per_chunk(),
            (1, 3200)
        );
        assert_eq!(java.blue_share_of_icebergs(), (2, 27));
        let bedrock =
            iceberg_rate_contract(IcebergEdition::Bedrock);
        assert_eq!(bedrock.expected_total_per_chunk(), (1, 8));
        // One try: at-least-one equals the expectation,
        // and both kinds in one chunk is impossible.
        assert_eq!(
            bedrock.probability_at_least_one_per_chunk(),
            (1, 8)
        );
        assert_eq!(
            bedrock.probability_both_kinds_per_chunk(),
            (0, 1)
        );
        assert_eq!(bedrock.blue_share_of_icebergs(), (1, 100));
        for contract in [java, bedrock] {
            // Packed + blue expectations recompose the
            // total (cross-product equality, exact).
            let (pn, pd) = contract.expected_packed_per_chunk();
            let (bn, bd) = contract.expected_blue_per_chunk();
            let (tn, td) = contract.expected_total_per_chunk();
            assert_eq!(
                (pn * bd + bn * pd) * td,
                tn * pd * bd,
                "expectations do not recompose for {:?}",
                contract.edition
            );
            // At-least-one never exceeds the expectation.
            let (an, ad) =
                contract.probability_at_least_one_per_chunk();
            assert!(an * td <= tn * ad);
        }
        // Java at-least-one is strictly below expectation
        // (both-fire chunks counted once, not twice).
        let (an, ad) = java.probability_at_least_one_per_chunk();
        let (tn, td) = java.expected_total_per_chunk();
        assert!(an * td < tn * ad);
    }

    #[test]
    fn rational_helpers_gate_generation_output() {
        // Helpers are production now (no test cfg): exact
        // arithmetic, total on malformed input.
        assert_eq!(reduce_rational(6, 8), (3, 4));
        assert_eq!(reduce_rational(1, 0), (0, 1));
        assert_eq!(rational_product((1, 8), (1, 100)), (1, 800));
        assert_eq!(rational_sum((99, 800), (1, 800)), (1, 8));
        assert_eq!(rational_complement((1, 100)), (99, 100));
        assert_eq!(rational_complement((3, 2)), (0, 1));
        for edition in [IcebergEdition::Java, IcebergEdition::Bedrock]
        {
            let contract = iceberg_rate_contract(edition);
            assert!(contract.derived_rates_consistent());
            assert_eq!(contract.validate(), Ok(()));
        }
        // The gate sits inside iceberg_cells before RNG:
        // canonical rates pass and the Horizon body still
        // stamps real cells (not an empty/error outcome).
        let mut rng = LegacyRandom::new(7);
        let out = iceberg_cells_ocean(
            IcebergKind::Blue,
            (8, SEA, 8),
            SEA,
            MIN_Y,
            MAX_Y,
            &mut rng,
        )
        .expect("gated iceberg places");
        assert!(out.placed);
        assert!(out.count("minecraft:blue_ice") > 0);
    }

    #[test]
    fn horizon_body_rolls_are_stated_not_assumed_vanilla() {
        let java = iceberg_rate_contract(IcebergEdition::Java);
        assert_eq!(java.horizon_body_ellipse_chance, (3, 10));
        assert_eq!(java.horizon_body_snow_on_top_chance, (3, 10));
        assert!(java.body_matches_vanilla_ellipse());
        let bedrock =
            iceberg_rate_contract(IcebergEdition::Bedrock);
        // Same Java-shaped body under Bedrock rates:
        // ellipse 3/10 rolled vs 1/5 vanilla. Wiring the
        // Bedrock contract must not claim a Bedrock body.
        assert_eq!(bedrock.horizon_body_ellipse_chance, (3, 10));
        assert_eq!(
            bedrock.horizon_body_snow_on_top_chance,
            (3, 10)
        );
        assert_eq!(bedrock.vanilla_ellipse_chance, (1, 5));
        assert!(!bedrock.body_matches_vanilla_ellipse());
    }

    #[test]
    fn validate_accepts_canonical_and_rejects_drift() {
        for edition in [IcebergEdition::Java, IcebergEdition::Bedrock]
        {
            assert_eq!(
                iceberg_rate_contract(edition).validate(),
                Ok(())
            );
        }
        // The deleted invented gate: one 1/10 try, 1/4 blue.
        const INVENTED: &[IcebergTry] = &[IcebergTry {
            placed_feature: None,
            kind: None,
            chance_numerator: 1,
            chance_denominator: 10,
        }];
        let mut invented =
            iceberg_rate_contract(IcebergEdition::Bedrock);
        invented.tries = INVENTED;
        invented.blue_share_of_try = Some((1, 4));
        assert!(invented.validate().is_err());
        // A conditional share stacked on Java's independent
        // blue try would double-count blue.
        let mut stacked =
            iceberg_rate_contract(IcebergEdition::Java);
        stacked.blue_share_of_try = Some((1, 100));
        assert!(stacked.validate().is_err());
        // Kind pinned on Bedrock's conditional try.
        const PINNED: &[IcebergTry] = &[IcebergTry {
            placed_feature: None,
            kind: Some(IcebergKind::Packed),
            chance_numerator: 1,
            chance_denominator: 8,
        }];
        let mut pinned =
            iceberg_rate_contract(IcebergEdition::Bedrock);
        pinned.tries = PINNED;
        assert!(pinned.validate().is_err());
        // Single-denominator drift, unreduced chance, zero
        // denominator, empty tries, ellipse drift.
        const DRIFTED: &[IcebergTry] = &[
            IcebergTry {
                placed_feature: Some("iceberg_packed"),
                kind: Some(IcebergKind::Packed),
                chance_numerator: 1,
                chance_denominator: 15,
            },
            IcebergTry {
                placed_feature: Some("iceberg_blue"),
                kind: Some(IcebergKind::Blue),
                chance_numerator: 1,
                chance_denominator: 200,
            },
        ];
        let mut drifted =
            iceberg_rate_contract(IcebergEdition::Java);
        drifted.tries = DRIFTED;
        assert!(drifted.validate().is_err());
        const UNREDUCED: &[IcebergTry] = &[IcebergTry {
            placed_feature: None,
            kind: None,
            chance_numerator: 2,
            chance_denominator: 16,
        }];
        let mut unreduced =
            iceberg_rate_contract(IcebergEdition::Bedrock);
        unreduced.tries = UNREDUCED;
        assert!(unreduced.validate().is_err());
        const ZERO_DEN: &[IcebergTry] = &[IcebergTry {
            placed_feature: None,
            kind: None,
            chance_numerator: 1,
            chance_denominator: 0,
        }];
        let mut zero_den =
            iceberg_rate_contract(IcebergEdition::Bedrock);
        zero_den.tries = ZERO_DEN;
        assert!(zero_den.validate().is_err());
        let mut empty =
            iceberg_rate_contract(IcebergEdition::Bedrock);
        empty.tries = &[];
        assert!(empty.validate().is_err());
        let mut ellipse_drift =
            iceberg_rate_contract(IcebergEdition::Bedrock);
        ellipse_drift.vanilla_ellipse_chance = (3, 10);
        assert!(ellipse_drift.validate().is_err());
    }

    #[test]
    fn malformed_contract_derived_rates_do_not_panic() {
        // Hand-built nonsense validate() rejects must still
        // not panic a generation thread if derived rates
        // are read first: everything degrades to (0, 1).
        let mut empty =
            iceberg_rate_contract(IcebergEdition::Bedrock);
        empty.tries = &[];
        assert!(empty.validate().is_err());
        assert_eq!(empty.expected_blue_per_chunk(), (0, 1));
        assert_eq!(empty.expected_packed_per_chunk(), (0, 1));
        assert_eq!(empty.expected_total_per_chunk(), (0, 1));
        assert_eq!(
            empty.probability_at_least_one_per_chunk(),
            (0, 1)
        );
        assert_eq!(empty.blue_share_of_icebergs(), (0, 1));
        let mut shareless_empty =
            iceberg_rate_contract(IcebergEdition::Java);
        shareless_empty.tries = &[];
        assert_eq!(
            shareless_empty.expected_blue_per_chunk(),
            (0, 1)
        );
        assert_eq!(
            shareless_empty.probability_both_kinds_per_chunk(),
            (0, 1)
        );
    }

    fn synthetic_outcome(
        placed: bool,
        writes: &[((i32, i32, i32), &'static str)],
    ) -> IcebergOutcome {
        IcebergOutcome {
            placed,
            cells: writes
                .iter()
                .map(|(pos, name)| IcebergCell {
                    pos: *pos,
                    name,
                })
                .collect(),
        }
    }

    #[test]
    fn stamp_guard_keeps_one_per_position_and_name() {
        // Raw writes repeat a carved/smoothed position: only
        // the last write stamps, once. Re-stamping the same
        // outcome (regenerated overlay / double dispatch)
        // emits nothing and reports every cell suppressed.
        let outcome = synthetic_outcome(
            true,
            &[
                ((0, 63, 0), "minecraft:packed_ice"),
                ((0, 63, 0), "minecraft:snow"),
                ((1, 62, 0), "minecraft:packed_ice"),
            ],
        );
        let mut guard = IcebergStampGuard::new();
        let first = guard.stamp_report(&outcome);
        assert!(first.placed);
        assert_eq!(
            first.cells,
            vec![
                IcebergCell {
                    pos: (0, 63, 0),
                    name: "minecraft:snow",
                },
                IcebergCell {
                    pos: (1, 62, 0),
                    name: "minecraft:packed_ice",
                },
            ]
        );
        assert_eq!(first.suppressed_duplicates, 0);
        assert!(first.suppressed_cells.is_empty());
        assert!(first.overwritten.is_empty());
        // 3 raw writes, 2 final cells: the carved-over
        // packed write is reported collapsed, not lost.
        assert_eq!(first.collapsed_writes, 1);
        assert_eq!(first.final_len(), 2);
        let second = guard.stamp_report(&outcome);
        assert!(second.cells.is_empty());
        assert_eq!(second.suppressed_duplicates, 2);
        assert_eq!(second.suppressed_cells, first.cells);
        assert_eq!(second.collapsed_writes, 1);
        assert_eq!(second.final_len(), 2);
        assert_eq!(guard.len(), 2);
    }

    #[test]
    fn stamp_guard_suppresses_only_identical_overlap() {
        // Material-walk surface iceberg already stamped
        // packed_ice + snow: identical feature cells are
        // keep-one suppressed, but a blue body over the
        // packed cell (Java both-tries / later vanilla
        // order) is a different name and must still stamp.
        let mut guard = IcebergStampGuard::new();
        assert_eq!(
            guard.claim_stamped_cells([
                IcebergCell {
                    pos: (0, 63, 0),
                    name: "minecraft:packed_ice",
                },
                IcebergCell {
                    pos: (0, 64, 0),
                    name: "minecraft:snow",
                },
            ]),
            2
        );
        let blue = synthetic_outcome(
            true,
            &[
                ((0, 63, 0), "minecraft:blue_ice"),
                ((0, 64, 0), "minecraft:snow"),
            ],
        );
        // Preview claims nothing: the real stamp still emits.
        assert_eq!(guard.preview_new(&blue).cells.len(), 1);
        let report = guard.stamp_report(&blue);
        assert_eq!(report.cells.len(), 1);
        assert_eq!(report.cells[0].name, "minecraft:blue_ice");
        assert_eq!(report.suppressed_duplicates, 1);
        assert_eq!(
            report.suppressed_cells,
            vec![IcebergCell {
                pos: (0, 64, 0),
                name: "minecraft:snow",
            }]
        );
        // The blue cell is an overwrite, not a duplicate:
        // the report names what it replaced.
        assert_eq!(
            report.overwritten,
            vec![(
                IcebergCell {
                    pos: (0, 63, 0),
                    name: "minecraft:blue_ice",
                },
                "minecraft:packed_ice",
            )]
        );
        assert_eq!(
            guard.claimed_name((0, 63, 0)),
            Some("minecraft:blue_ice")
        );
    }

    #[test]
    fn stamp_guard_unplaced_and_release_and_reset() {
        let mut guard = IcebergStampGuard::new();
        // Unplaced stamps and claims nothing, cells or not.
        let unplaced = synthetic_outcome(
            false,
            &[((0, 63, 0), "minecraft:packed_ice")],
        );
        assert_eq!(
            guard.stamp_report(&unplaced),
            IcebergStampReport::default()
        );
        assert!(guard.is_empty());
        // A bounds-clipped stamp releases back to the name
        // it replaced, so the material cell is claimed
        // again and the feature cell may stamp elsewhere.
        guard.claim_stamped_cells([IcebergCell {
            pos: (0, 63, 0),
            name: "minecraft:packed_ice",
        }]);
        let blue = synthetic_outcome(
            true,
            &[((0, 63, 0), "minecraft:blue_ice")],
        );
        let stamped = guard.stamp_cells(&blue);
        assert_eq!(guard.release_stamped(stamped), 1);
        assert_eq!(
            guard.claimed_name((0, 63, 0)),
            Some("minecraft:packed_ice")
        );
        assert_eq!(guard.stamp_cells(&blue).len(), 1);
        // Releasing a name the ledger no longer holds is a
        // no-op; reset is the only cross-pass reuse.
        assert_eq!(
            guard.release_stamped([IcebergCell {
                pos: (0, 63, 0),
                name: "minecraft:packed_ice",
            }]),
            0
        );
        guard.reset();
        assert!(guard.is_empty());
        assert_eq!(guard.stamp_cells(&blue).len(), 1);
    }

    #[test]
    fn duplicate_decision_is_caller_ready_and_stacked() {
        let cell = |name| IcebergCell {
            pos: (0, 63, 0),
            name,
        };
        let mut guard = IcebergStampGuard::new();
        // Pure preview decision: new, then identical is
        // the only duplicate, different name overwrites.
        assert_eq!(
            guard.duplicate_decision(cell("minecraft:packed_ice")),
            IcebergDuplicateDecision::StampNew
        );
        assert!(guard
            .duplicate_decision(cell("minecraft:packed_ice"))
            .should_stamp());
        guard.claim_stamped_cells([cell("minecraft:packed_ice")]);
        let dup =
            guard.duplicate_decision(cell("minecraft:packed_ice"));
        assert_eq!(
            dup,
            IcebergDuplicateDecision::SuppressIdentical
        );
        assert!(dup.is_duplicate() && !dup.should_stamp());
        assert_eq!(
            guard.duplicate_decision(cell("minecraft:blue_ice")),
            IcebergDuplicateDecision::StampOverwrite {
                previous: "minecraft:packed_ice",
            }
        );
        // Deciding claimed nothing.
        assert_eq!(guard.len(), 1);
        // Overwrite chain A -> B -> C, released stepwise,
        // restores each predecessor: identical A stays
        // suppressed until its own layer is released.
        let blue = synthetic_outcome(
            true,
            &[((0, 63, 0), "minecraft:blue_ice")],
        );
        let snow = synthetic_outcome(
            true,
            &[((0, 63, 0), "minecraft:snow")],
        );
        guard.stamp_report(&blue);
        guard.stamp_report(&snow);
        assert_eq!(
            guard.release_stamped([cell("minecraft:snow")]),
            1
        );
        assert_eq!(
            guard.claimed_name((0, 63, 0)),
            Some("minecraft:blue_ice")
        );
        assert_eq!(
            guard.release_stamped([cell("minecraft:blue_ice")]),
            1
        );
        assert_eq!(
            guard.duplicate_decision(cell("minecraft:packed_ice")),
            IcebergDuplicateDecision::SuppressIdentical
        );
        // Identical re-claim layers: one release cannot
        // unclaim what two systems asserted.
        assert_eq!(
            guard
                .claim_stamped_cells([cell("minecraft:packed_ice")]),
            0
        );
        assert_eq!(
            guard.release_stamped([cell("minecraft:packed_ice")]),
            1
        );
        assert_eq!(
            guard.claimed_name((0, 63, 0)),
            Some("minecraft:packed_ice")
        );
        assert_eq!(
            guard.release_stamped([cell("minecraft:packed_ice")]),
            1
        );
        assert!(guard.is_empty());
    }

    #[test]
    fn write_boundary_is_keep_one_for_identical_rewrites() {
        // Identical rewrite of the feature's own cell is
        // recorded once; a first write over terrain records
        // even when it matches the terrain name (the
        // assembled chunk may differ from the snapshot);
        // out-of-height writes drop and read back air even
        // when the closure answers solid there.
        let palette = build_palette();
        let packed = palette.defaults["packed_ice"];
        let air = palette.defaults["air"];
        let block = |_x: i32, _y: i32, _z: i32| {
            Some("minecraft:packed_ice")
        };
        let mut world = IcebergWorld {
            palette: &palette,
            block: &block,
            overlay: HashMap::new(),
            writes: Vec::new(),
            min_y: MIN_Y,
            max_y: MAX_Y,
            sea_level: SEA,
        };
        world.write([0, SEA, 0], packed);
        world.write([0, SEA, 0], packed);
        assert_eq!(world.writes.len(), 1);
        // Distinct Java states, one Bedrock name: water
        // level 1 over water level 0 (and cave_air over
        // air below) records nothing new, but the overlay
        // takes the new state so later reads see it.
        let water = palette.defaults["water"];
        world.write([1, SEA, 0], water);
        world.write([1, SEA, 0], water + 1);
        assert_eq!(world.writes.len(), 2);
        assert_eq!(world.read_id(1, SEA, 0), water + 1);
        world.write([0, SEA, 0], air);
        world.write([0, SEA, 0], palette.defaults["cave_air"]);
        assert_eq!(world.writes.len(), 3);
        assert_eq!(
            world.read_id(0, SEA, 0),
            palette.defaults["cave_air"]
        );
        world.write([0, MAX_Y + 1, 0], packed);
        world.write([0, MIN_Y - 1, 0], packed);
        assert_eq!(world.writes.len(), 3);
        assert_eq!(world.read_id(0, MAX_Y + 1, 0), air);
        assert_eq!(world.read_id(0, MIN_Y - 1, 0), air);
        // In-bounds terrain still reads through the closure.
        assert_eq!(world.read_id(5, SEA, 5), packed);
    }

    #[test]
    fn out_of_height_terrain_does_not_change_the_body() {
        // Sea near the ceiling/floor: Horizon's clipped
        // layers read out-of-height cells and draw RNG on
        // their replaceability, so a closure answering
        // packed_ice there must not change the outcome vs
        // the open-ocean (air) answer.
        for seed in [1, 7, 42, 99, 20261214] {
            for sea in [MAX_Y - 5, MIN_Y + 5] {
                let run = |solid_outside: bool| {
                    let mut rng = LegacyRandom::new(seed);
                    iceberg_cells(
                        IcebergKind::Packed,
                        (0, sea, 0),
                        sea,
                        MIN_Y,
                        MAX_Y,
                        &mut rng,
                        &|_x, y, _z| {
                            if solid_outside
                                && !(MIN_Y..=MAX_Y).contains(&y)
                            {
                                Some("minecraft:packed_ice")
                            } else if y < sea {
                                Some("minecraft:water")
                            } else {
                                None
                            }
                        },
                    )
                    .expect("iceberg places near bound")
                    .final_cells()
                };
                assert_eq!(
                    run(false),
                    run(true),
                    "seed {seed} sea {sea}"
                );
            }
        }
    }

    #[test]
    fn guard_exact_duplicates_in_one_call_count_once() {
        // A repeated cell in one claim list is one
        // assertion, not two systems: it must not push a
        // phantom layer no single release can peel. A
        // repeated cell in one release list is a
        // double-release bug: it must not pop the kept
        // layer beneath. Separate calls still layer.
        let cell = IcebergCell {
            pos: (0, 63, 0),
            name: "minecraft:packed_ice",
        };
        let mut guard = IcebergStampGuard::new();
        assert_eq!(guard.claim_stamped_cells([cell, cell]), 1);
        assert_eq!(guard.release_stamped([cell, cell]), 1);
        assert!(guard.is_empty());
        // Two systems, two calls: two layers, and one
        // release call naming the cell twice peels one.
        guard.claim_stamped_cells([cell]);
        guard.claim_stamped_cells([cell]);
        assert_eq!(guard.release_stamped([cell, cell]), 1);
        assert_eq!(
            guard.claimed_name(cell.pos),
            Some("minecraft:packed_ice")
        );
        assert_eq!(guard.release_stamped([cell]), 1);
        assert!(guard.is_empty());
        // Same position, different names in one release
        // call still peels stepwise (not deduped away).
        let blue = IcebergCell {
            pos: cell.pos,
            name: "minecraft:blue_ice",
        };
        guard.claim_stamped_cells([cell, blue]);
        assert_eq!(guard.release_stamped([blue, cell]), 2);
        assert!(guard.is_empty());
        // A name recurring after a different name is an
        // ordered overwrite chain, not a duplicate:
        // packed -> blue -> packed claims packed last
        // (3 name changes), and releasing top-first
        // packed -> blue -> packed peels all three
        // layers. Folding either recurring packed away
        // would leave blue claimed / a packed layer
        // stranded under it.
        assert_eq!(
            guard.claim_stamped_cells([cell, blue, cell]),
            3
        );
        assert_eq!(
            guard.claimed_name(cell.pos),
            Some("minecraft:packed_ice")
        );
        assert_eq!(
            guard.release_stamped([cell, blue, cell]),
            3
        );
        assert!(guard.is_empty());
        // Back-to-back duplicates inside a chain still
        // count once: packed,packed,blue,blue is two
        // layers, not four.
        assert_eq!(
            guard.claim_stamped_cells([cell, cell, blue, blue]),
            2
        );
        assert_eq!(
            guard.release_stamped([blue, blue, cell, cell]),
            2
        );
        assert!(guard.is_empty());
    }

    #[test]
    fn extreme_origin_or_sea_errors_before_rng_draw() {
        // Horizon's offsets wrap: a body at an i32
        // extreme would stamp in-height on the opposite
        // side of the world instead of clipping. Reject
        // before any draw; origin y stays ignored.
        let mut rng = LegacyRandom::new(5);
        let mut fresh = LegacyRandom::new(5);
        for origin in [
            (i32::MAX, SEA, 0),
            (i32::MIN, SEA, 0),
            (0, SEA, i32::MAX),
            (0, SEA, i32::MIN),
        ] {
            assert!(iceberg_cells_ocean(
                IcebergKind::Packed,
                origin,
                SEA,
                MIN_Y,
                MAX_Y,
                &mut rng,
            )
            .is_err());
        }
        // Sea level inside the bounds but within the
        // body's vertical reach of an extreme.
        assert!(iceberg_cells_ocean(
            IcebergKind::Packed,
            (0, i32::MAX, 0),
            i32::MAX,
            i32::MAX - 10,
            i32::MAX,
            &mut rng,
        )
        .is_err());
        assert!(iceberg_cells_ocean(
            IcebergKind::Packed,
            (0, i32::MIN, 0),
            i32::MIN,
            i32::MIN,
            i32::MIN + 10,
            &mut rng,
        )
        .is_err());
        assert_eq!(rng.next_long(), fresh.next_long());
        // Just inside the margins still places, with no
        // wrapped cell on the opposite side.
        let mut rng = LegacyRandom::new(42);
        let out = iceberg_cells_ocean(
            IcebergKind::Packed,
            (i32::MAX - 32, SEA, i32::MIN + 32),
            SEA,
            MIN_Y,
            MAX_Y,
            &mut rng,
        )
        .expect("iceberg places inside the margin");
        assert!(!out.cells.is_empty());
        assert!(out.cells.iter().all(|c| c.pos.0 > 0
            && c.pos.2 < 0
            && (MIN_Y..=MAX_Y).contains(&c.pos.1)));
    }

    #[test]
    fn height_is_unavailable_not_a_guessed_heightmap() {
        // The adapter models no heightmap: every kind at
        // any column is Unavailable, never a first-non-air
        // scan of the caller's truncated snapshot (which
        // also underflowed past i32::MIN on an all-air
        // column at that floor). Bounds/sea-level queries
        // stay coherent with `generation()`, which is
        // what Horizon's iceberg place actually reads.
        use horizon_world::worldgen::placement::{
            PlacementContext as _, PlacementQueryError,
        };
        let palette = build_palette();
        let block = |_x: i32, _y: i32, _z: i32|
            -> Option<&'static str> { None };
        let mut world = IcebergWorld {
            palette: &palette,
            block: &block,
            overlay: HashMap::new(),
            writes: Vec::new(),
            min_y: MIN_Y,
            max_y: MAX_Y,
            sea_level: SEA,
        };
        let generation = world.generation();
        assert_eq!(generation.min_y, MIN_Y);
        assert_eq!(generation.height, MAX_Y - MIN_Y + 1);
        assert_eq!(generation.sea_level, SEA);
        assert_eq!(world.min_y().unwrap(), MIN_Y);
        assert_eq!(world.max_y().unwrap(), MAX_Y);
        assert_eq!(world.sea_level().unwrap(), SEA);
        for kind in
            horizon_world::heightmap::HeightmapType::ALL
        {
            for (x, z) in [(0, 0), (i32::MAX, i32::MIN)] {
                assert!(
                    matches!(
                        world.height(kind, x, z),
                        Err(PlacementQueryError::Unavailable)
                    ),
                    "{kind:?} at ({x}, {z})"
                );
            }
        }
        // Extreme floor, all-air column: refused at
        // once, no scan to (or past) i32::MIN.
        world.min_y = i32::MIN;
        assert!(matches!(
            world.height(
                horizon_world::heightmap::HeightmapType::WorldSurface,
                0,
                0,
            ),
            Err(PlacementQueryError::Unavailable)
        ));
    }

    #[test]
    fn kind_body_blocks_are_bedrock_names() {
        assert_eq!(
            IcebergKind::Packed.body_block(),
            "minecraft:packed_ice"
        );
        assert_eq!(
            IcebergKind::Blue.body_block(),
            "minecraft:blue_ice"
        );
    }
}
