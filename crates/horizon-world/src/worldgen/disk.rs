//! Circular descending replacement columns and postprocessing above each run.
//!
//! Horizon copy first: the configured-feature decode and the
//! radius/circle/column-scan/`mark_above` placement below are the copied
//! `minecraft:disk` body. Bedrock harmonization is the plain-data boundary
//! around it — the Bedrock caller supplies provider/target states through
//! [`FeatureBlockBindings`] (its registry already carries the Bedrock block
//! names/states) and stamps the resulting cells/marks; no Bedrock-specific
//! disk walk exists beside this one. The bounds, circle predicate and read
//! box are single-owned here so the Bedrock caller's pre-validation,
//! terrain capture and mark cross-check delegate instead of restating them.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    block_predicate::BlockPredicate,
    feature::FeatureWorld,
    int_range,
    placement::{PlacementContext, PlacementQueryError},
    required,
    state_provider::{BlockStateProvider, StateProviderError},
    value_provider::IntProvider,
};
use crate::registry::BlockStateId;
use horizon_core::random::{InvalidBound, RandomSource};

/// Largest radius the copied disk codec accepts (`radius` provider bounds
/// must lie within `0..=MAX_RADIUS`).
pub const MAX_RADIUS: i32 = 8;
/// Largest `half_height` the copied disk codec accepts (`0..=MAX_HALF_HEIGHT`).
pub const MAX_HALF_HEIGHT: i32 = 4;
/// How many non-air cells above a run head `mark_above` marks for
/// postprocessing before stopping.
pub const POSTPROCESSING_ABOVE: i32 = 2;

/// Whether a plain radius range satisfies the disk codec: ordered and
/// within `0..=MAX_RADIUS`. The Bedrock caller pre-validates its uniform
/// range with this before any RNG draw instead of restating the limits
/// (or the ordering check) beside it.
pub fn radius_bounds_valid(bounds: [i32; 2]) -> bool {
    bounds[0] >= 0 && bounds[0] <= bounds[1] && bounds[1] <= MAX_RADIUS
}

/// The radius provider's codec bounds, as vanilla's
/// `IntProvider.getMinValue`/`getMaxValue` report them — the pair the
/// disk codec's `0..=MAX_RADIUS` validation actually checks. This is
/// deliberately not [`IntProvider::bounds`]: that pair is the effective
/// sample range, and for a clamped provider it intersects the clamp
/// range with the source range. A disjoint clamp therefore reports an
/// inverted pair (clamped constant 0 into `100..=101` reports
/// `[100, 0]`), which a plain `lo >= 0 && hi <= MAX_RADIUS` check waves
/// through even though every sample is the clamp endpoint 100 — a
/// radius-100 disk. Vanilla reports the clamp range itself
/// (`[100, 101]`) and the codec rejects it; a clamp into `0..=8` of an
/// out-of-range source likewise reports `[0, 8]` and passes, as vanilla
/// does. Weighted providers report the span over their entries, except
/// that an entry whose own pair is inverted — an empty nested weighted
/// list, or an inverted source range — rejects the whole provider:
/// folding it into the span would mask it behind a valid sibling (the
/// empty list's `[i32::MAX, i32::MIN]` merged with `[2, 2]` reports
/// `[2, 2]`), so decode would accept a provider that has no sample
/// whenever that entry is drawn.
fn provider_radius_bounds(provider: &IntProvider) -> [i32; 2] {
    match provider {
        IntProvider::Weighted(list) => {
            let mut bounds = [i32::MAX, i32::MIN];
            for (entry, _) in list.entries().iter() {
                let next = provider_radius_bounds(entry);
                if next[0] > next[1] {
                    // Inverted entry (see the doc above): propagate
                    // the inverted pair instead of letting the span
                    // fold mask it behind a valid sibling, in either
                    // entry order.
                    return [i32::MAX, i32::MIN];
                }
                bounds = [bounds[0].min(next[0]), bounds[1].max(next[1])];
            }
            bounds
        }
        IntProvider::Constant(value) => [*value; 2],
        IntProvider::Uniform { min, max }
        | IntProvider::BiasedToBottom { min, max }
        | IntProvider::VeryBiasedToBottom { min, max }
        | IntProvider::Trapezoid { min, max, .. }
        | IntProvider::Clamped { min, max, .. }
        | IntProvider::ClampedNormal { min, max, .. } => [*min, *max],
    }
}

/// Whether a `half_height` satisfies the disk codec.
pub fn half_height_valid(half_height: i32) -> bool {
    (0..=MAX_HALF_HEIGHT).contains(&half_height)
}

/// The copied disk circle test: a column at offset `(dx, dz)` from the
/// origin is visited iff `dx*dx + dz*dz <= radius*radius`. Computed
/// without `i32` overflow: a far offset whose square would wrap (65536
/// squares to 0, 46341 to a negative) is outside the disk, not inside
/// it. A negative radius contains nothing, matching the empty
/// `columns` walk and `place`'s rejection of a negative sample: the
/// old `unsigned_abs` silently treated radius -5 as radius 5, so a
/// cross-check with an unvalidated negative radius reported columns
/// inside a disk that is never walked. The Bedrock caller's placement
/// cross-check uses this same predicate rather than a second copy of
/// the formula.
pub fn contains_column(dx: i32, dz: i32, radius: i32) -> bool {
    let Ok(radius) = u32::try_from(radius) else {
        return false;
    };
    if dx.unsigned_abs() > radius || dz.unsigned_abs() > radius {
        return false;
    }
    let (dx, dz, radius) = (i64::from(dx), i64::from(dz), i64::from(radius));
    // |dx|, |dz| <= radius above, so each square fits i64 and the
    // subtraction cannot go negative; a plain dx*dx + dz*dz would
    // overflow i64 at dx = dz = radius = 2^31.
    dx * dx <= radius * radius - dz * dz
}

/// Inclusive box of every cell a disk placement can read for a config with
/// the given maximum radius and half height at `origin`: the max-radius
/// square, `origin.y - half_height` up to
/// `origin.y + half_height + POSTPROCESSING_ABOVE` (the column scan plus
/// `mark_above`'s reads). Radius/half height are clamped to the codec
/// bounds and the box saturates at the `i32` edges, so capturing terrain
/// for an invalid config or extreme origin stays bounded; placement then
/// rejects the invalid config before any RNG draw.
pub fn read_bounds(origin: [i32; 3], max_radius: i32, half_height: i32) -> ([i32; 3], [i32; 3]) {
    let radius = max_radius.clamp(0, MAX_RADIUS);
    let half = half_height.clamp(0, MAX_HALF_HEIGHT);
    (
        [
            origin[0].saturating_sub(radius),
            origin[1].saturating_sub(half),
            origin[2].saturating_sub(radius),
        ],
        [
            origin[0].saturating_add(radius),
            origin[1].saturating_add(half + POSTPROCESSING_ABOVE),
            origin[2].saturating_add(radius),
        ],
    )
}

#[derive(Clone, Debug)]
pub struct DiskFeature {
    provider: BlockStateProvider,
    target: BlockPredicate,
    radius: IntProvider,
    half_height: i32,
    air: [BlockStateId; 3],
}
#[derive(Debug)]
pub enum DiskError<E> {
    Random(InvalidBound),
    Provider(StateProviderError<E>),
    Query(PlacementQueryError),
    World(E),
    WorkLimit,
}
impl<E: std::fmt::Display> std::fmt::Display for DiskError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Random(e) => e.fmt(f),
            Self::Provider(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
            Self::World(e) => e.fmt(f),
            Self::WorkLimit => f.write_str("disk feature work limit exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for DiskError<E> {}
impl DiskFeature {
    pub fn from_json(json: &str, bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        Self::decode(json, bindings, 0, &mut 65536)
    }
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        if depth > 128 || *remaining == 0 {
            return Err(DecodeError::Field("disk depth or work"));
        }
        *remaining -= 1;
        let object: Object = serde_json::from_str(json)?;
        let (providers, catalog, _) = bindings
            .simple_blocks
            .as_ref()
            .ok_or(DecodeError::Field("disk provider bindings"))?;
        let provider = catalog.provider_with_budget(
            required(&object, "state_provider")?.get(),
            providers,
            depth + 1,
            remaining,
        )?;
        let target = BlockPredicate::decode_with_blocks(
            required(&object, "target")?.get(),
            depth + 1,
            remaining,
            Some(bindings),
        )?;
        let radius = IntProvider::decode(required(&object, "radius")?, depth + 1, remaining)?;
        if !radius_bounds_valid(provider_radius_bounds(&radius)) {
            return Err(DecodeError::Field("disk radius range"));
        }
        let half_height = int_range(
            required(&object, "half_height")?,
            "disk half height",
            0,
            MAX_HALF_HEIGHT,
        )?;
        Ok(Self {
            provider,
            target,
            radius,
            half_height,
            air: bindings.air,
        })
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> Result<bool, DiskError<W::Error>> {
        let radius = self.radius.sample(random).map_err(DiskError::Random)?;
        if !(0..=MAX_RADIUS).contains(&radius) {
            // Decode bounds the provider to 0..=MAX_RADIUS, so a sample
            // outside it is a provider bug; fail with the same work
            // limit the old flat walk burned through instead of
            // walking a square the codec never accepted.
            return Err(DiskError::WorkLimit);
        }
        let mut any = false;
        // No work counter: the radius guard above plus the clamped
        // half height bound one placement to at most
        // `columns(MAX_RADIUS).count() * (2 * MAX_HALF_HEIGHT + 2)`
        // column/cell visits (1970), so the old per-visit `spend`
        // against a 1_048_576 budget could never trip — it only
        // added a decrement and branch to every visited cell. The
        // bound is pinned by `max_place_work_stays_far_below_old_limit`.
        // The descending y sequence is the same for every column, so
        // compute it once instead of rebuilding the iterator (and
        // redoing its wrapping_add) for each of up to 197 columns.
        let (ys, y_len) = column_ys_array(origin[1], self.half_height);
        // Vanilla visit order (see `columns`): wrapping_add keeps
        // columns correct even when the square crosses an i32 edge,
        // where the old min/max/width arithmetic produced a negative
        // width.
        for (dx, dz) in columns(radius) {
            let x = origin[0].wrapping_add(dx);
            let z = origin[2].wrapping_add(dz);
            let mut run = ColumnRun::default();
            for &y in &ys[..y_len] {
                let p = [x, y, z];
                if self.target.test(world, p).map_err(DiskError::Query)? {
                    if let Some(state) = self
                        .provider
                        .get_optional_state(world, random, p)
                        .map_err(DiskError::Provider)?
                    {
                        world.set_block(p, state, 2).map_err(DiskError::World)?;
                        if run.written() {
                            self.mark_above(world, p)?;
                        }
                        any = true;
                    } else {
                        run.unwritten();
                    }
                } else {
                    run.unwritten();
                }
            }
        }
        Ok(any)
    }
    fn mark_above<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        mut p: [i32; 3],
    ) -> Result<(), DiskError<W::Error>> {
        for _ in 0..POSTPROCESSING_ABOVE {
            p[1] = p[1].wrapping_add(1);
            if self
                .air
                .contains(&world.block(p).map_err(DiskError::World)?)
            {
                break;
            }
            world.mark_postprocessing(p).map_err(DiskError::Query)?;
        }
        Ok(())
    }
}
/// Run-head tracking for one descending column scan: `mark_above`
/// runs only for the first written cell of each contiguous written
/// run. A scanned cell that was not written ends the run, whether it
/// failed the target predicate or matched it but the provider
/// returned no state — the next written cell below either gap heads
/// a new run and needs its own marks above it. (The old
/// `previous_placed` flag only reset on a non-target cell, so a
/// provider-skipped target cell left it set and the written cell
/// below the gap silently lost its postprocessing marks, even
/// though nothing was written directly above it.)
#[derive(Default)]
struct ColumnRun {
    previous_written: bool,
}
impl ColumnRun {
    /// Record a written cell; returns whether it heads a run and so
    /// needs `mark_above`.
    fn written(&mut self) -> bool {
        let head = !self.previous_written;
        self.previous_written = true;
        head
    }
    /// Record a scanned-but-unwritten cell: the next written cell
    /// heads a new run.
    fn unwritten(&mut self) {
        self.previous_written = false;
    }
}
/// Descending y values of one column scan as a fixed array plus its
/// length: `origin_y + half_height` down to `origin_y - half_height`,
/// wrapping at the `i32` edges like the column x/z offsets.
/// Count-based on purpose: the old `top`/`bottom` comparison scanned
/// zero cells whenever the column crossed an edge (at
/// `origin_y = i32::MAX`, `half_height = 1`, the wrapped top
/// `i32::MIN` is not `> bottom`), silently placing nothing.
/// `half_height` is clamped to the codec bounds, as in
/// [`read_bounds`], so a broken invariant cannot widen the scan (or
/// overflow the array). Returning the array lets `place` compute the
/// sequence once and reuse it for every column.
fn column_ys_array(
    origin_y: i32,
    half_height: i32,
) -> ([i32; (2 * MAX_HALF_HEIGHT + 1) as usize], usize) {
    let half = half_height.clamp(0, MAX_HALF_HEIGHT);
    let len = (2 * half + 1) as usize;
    let top = origin_y.wrapping_add(half);
    let mut ys = [0; (2 * MAX_HALF_HEIGHT + 1) as usize];
    for (i, y) in ys[..len].iter_mut().enumerate() {
        *y = top.wrapping_sub(i as i32);
    }
    (ys, len)
}
/// Live column entries across every codec radius
/// (1 + 5 + 13 + 29 + 49 + 81 + 113 + 149 + 197). If `MAX_RADIUS`
/// ever grows past what fits, `build_columns` panics in const
/// evaluation on the table index instead of silently truncating a
/// disk (well before an offset could overflow the `i8` entries).
const TOTAL_COLUMNS: usize = 637;
/// Every codec radius's column offsets, precomputed at compile time
/// in the dx-outer/dz-inner visit order and packed back to back:
/// radius `r` owns `COLUMNS[COLUMN_OFFSETS[r]..COLUMN_OFFSETS[r + 1]]`
/// with no padding between radii. Offsets fit `i8` because the codec
/// bounds them to `-MAX_RADIUS..=MAX_RADIUS`, so the packed table is
/// `2 * TOTAL_COLUMNS` bytes instead of the old padded
/// `(MAX_RADIUS + 1) * 197` rows of `(i32, i32)` — the whole table
/// stays cache-resident alongside the other feature tables worldgen
/// interleaves, and `columns` widens each entry back to `i32` as it
/// yields it. `place` already rejects a sampled radius outside
/// `0..=MAX_RADIUS` before walking, so the table covers every
/// reachable radius and a placement no longer pays up to
/// `2 * MAX_RADIUS + 1` `isqrt` calls plus the nested
/// range/flat-map iterator state to rediscover the same offsets —
/// it iterates a plain slice. The extent per `dx` is
/// `floor(sqrt(radius^2 - dx^2))`, exactly the largest `|dz|` the
/// circle predicate accepts, so set and order are unchanged; the
/// equivalence is pinned by
/// `columns_match_circle_predicate_at_every_codec_radius` and the
/// packing by `columns_table_is_packed_without_padding`.
const COLUMNS_AND_OFFSETS: (
    [(i8, i8); TOTAL_COLUMNS],
    [usize; (MAX_RADIUS + 2) as usize],
) = build_columns();
const COLUMNS: [(i8, i8); TOTAL_COLUMNS] = COLUMNS_AND_OFFSETS.0;
const COLUMN_OFFSETS: [usize; (MAX_RADIUS + 2) as usize] = COLUMNS_AND_OFFSETS.1;
const fn build_columns() -> ([(i8, i8); TOTAL_COLUMNS], [usize; (MAX_RADIUS + 2) as usize]) {
    let mut table = [(0, 0); TOTAL_COLUMNS];
    let mut offsets = [0usize; (MAX_RADIUS + 2) as usize];
    let mut index = 0;
    let mut radius = 0;
    while radius <= MAX_RADIUS {
        offsets[radius as usize] = index;
        let mut dx = -radius;
        while dx <= radius {
            let (radius64, dx64) = (radius as i64, dx as i64);
            let dz_max = (radius64 * radius64 - dx64 * dx64).isqrt() as i32;
            let mut dz = -dz_max;
            while dz <= dz_max {
                table[index] = (dx as i8, dz as i8);
                index += 1;
                dz += 1;
            }
            dx += 1;
        }
        radius += 1;
    }
    offsets[(MAX_RADIUS + 1) as usize] = index;
    (table, offsets)
}
/// In-circle column offsets in the copied vanilla visit order: `dx`
/// outer, `dz` inner. The order is observable, not cosmetic — a
/// weighted/random state provider draws once per written cell, so
/// walking `dz` outer instead transposes which column receives which
/// draw (and the write/mark order) versus vanilla for the same seed.
fn columns(radius: i32) -> impl Iterator<Item = (i32, i32)> {
    // A radius outside the codec bounds yields nothing: `place`
    // rejects it with `WorkLimit` before this walk, and the old
    // `-radius..=radius` range overflowed (panic in debug builds)
    // at `radius = i32::MIN` instead of yielding an empty walk.
    let slice: &'static [(i8, i8)] = if (0..=MAX_RADIUS).contains(&radius) {
        let radius = radius as usize;
        &COLUMNS[COLUMN_OFFSETS[radius]..COLUMN_OFFSETS[radius + 1]]
    } else {
        &[]
    };
    slice.iter().map(|&(dx, dz)| (i32::from(dx), i32::from(dz)))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codec_bounds_are_the_single_owner() {
        assert!(radius_bounds_valid([0, MAX_RADIUS]));
        assert!(radius_bounds_valid([2, 6]));
        assert!(!radius_bounds_valid([-1, 6]));
        assert!(!radius_bounds_valid([0, MAX_RADIUS + 1]));
        // An inverted plain range is not a valid uniform radius.
        assert!(!radius_bounds_valid([6, 2]));
        assert!(half_height_valid(0));
        assert!(half_height_valid(MAX_HALF_HEIGHT));
        assert!(!half_height_valid(-1));
        assert!(!half_height_valid(MAX_HALF_HEIGHT + 1));
    }

    #[test]
    fn provider_bounds_are_the_codec_pair_not_the_sample_range() {
        let bounds = |json: &str| {
            provider_radius_bounds(&IntProvider::from_json(json).unwrap())
        };
        // Disjoint clamp: every sample is 100, so the codec pair must
        // say so and be rejected (the effective-range pair was the
        // inverted [100, 0], which slipped past the old check).
        let disjoint = bounds(
            r#"{"type":"minecraft:clamped","source":0,"min_inclusive":100,"max_inclusive":101}"#,
        );
        assert_eq!(disjoint, [100, 101]);
        assert!(!radius_bounds_valid(disjoint));
        // The mirror image: samples are -100, likewise rejected.
        let below = bounds(
            r#"{"type":"minecraft:clamped","source":100,"min_inclusive":-101,"max_inclusive":-100}"#,
        );
        assert_eq!(below, [-101, -100]);
        assert!(!radius_bounds_valid(below));
        // Clamping an out-of-range source into the codec range is
        // valid, exactly as vanilla's getMinValue/getMaxValue report.
        let clamped_in = bounds(
            r#"{"type":"minecraft:clamped","source":{"type":"minecraft:uniform","min_inclusive":100,"max_inclusive":200},"min_inclusive":0,"max_inclusive":8}"#,
        );
        assert_eq!(clamped_in, [0, 8]);
        assert!(radius_bounds_valid(clamped_in));
        // Weighted providers span their entries, clamped ones included.
        let weighted = bounds(
            r#"{"type":"minecraft:weighted_list","distribution":[{"data":2,"weight":1},{"data":{"type":"minecraft:clamped","source":0,"min_inclusive":100,"max_inclusive":101},"weight":1}]}"#,
        );
        assert_eq!(weighted, [2, 101]);
        assert!(!radius_bounds_valid(weighted));
        // Regression: an inverted entry (empty nested weighted list,
        // or an inverted uniform range) must not be masked by a
        // valid sibling in the span fold — `[2, 2]` merged with the
        // empty list's `[i32::MAX, i32::MIN]` used to report the
        // valid-looking `[2, 2]` in either entry order, so disk
        // decode accepted a provider with an entry that has no
        // sample. If the provider decoder itself ever rejects these
        // shapes, that rejection also satisfies the invariant; what
        // must never happen is a decoded provider whose codec pair
        // passes `radius_bounds_valid`.
        for json in [
            r#"{"type":"minecraft:weighted_list","distribution":[{"data":2,"weight":1},{"data":{"type":"minecraft:weighted_list","distribution":[]},"weight":1}]}"#,
            r#"{"type":"minecraft:weighted_list","distribution":[{"data":{"type":"minecraft:weighted_list","distribution":[]},"weight":1},{"data":2,"weight":1}]}"#,
            r#"{"type":"minecraft:weighted_list","distribution":[{"data":{"type":"minecraft:uniform","min_inclusive":6,"max_inclusive":2},"weight":1},{"data":0,"weight":1}]}"#,
        ] {
            if let Ok(provider) = IntProvider::from_json(json) {
                assert!(
                    !radius_bounds_valid(provider_radius_bounds(&provider)),
                    "{json}"
                );
            }
        }
    }

    #[test]
    fn circle_includes_the_rim_only() {
        // Radius 2: axis rim and (1,1) are in; (2,1) and (2,2) are out.
        assert!(contains_column(0, 0, 2));
        assert!(contains_column(2, 0, 2));
        assert!(contains_column(0, -2, 2));
        assert!(contains_column(1, 1, 2));
        assert!(!contains_column(2, 1, 2));
        assert!(!contains_column(2, 2, 2));
        assert!(contains_column(0, 0, 0));
        assert!(!contains_column(1, 0, 0));
        assert!(contains_column(MAX_RADIUS, 0, MAX_RADIUS));
        // Far offsets must not wrap inside the disk: in i32, 65536^2
        // wraps to 0 and 46341^2 wraps negative, both of which the old
        // wrapping predicate accepted as inside radius 8.
        assert!(!contains_column(65536, 0, MAX_RADIUS));
        assert!(!contains_column(46341, 0, MAX_RADIUS));
        assert!(!contains_column(0, i32::MIN, MAX_RADIUS));
        // Regression: a negative radius is an empty disk, like the
        // `columns` walk — `unsigned_abs` used to mirror it into a
        // positive one, so radius -5 contained its rim (3, 4) and
        // even the origin, columns `place` never visits (it rejects
        // the negative sample outright).
        assert!(!contains_column(0, 0, -1));
        assert!(!contains_column(3, 4, -5));
        assert!(!contains_column(0, 0, i32::MIN));
        for radius in [-1, -MAX_RADIUS, i32::MIN] {
            assert_eq!(columns(radius).count(), 0, "radius {radius}");
        }
    }

    #[test]
    fn read_bounds_cover_scan_and_marks_and_clamp() {
        // Sand preset shape: max radius 6, half height 2 at floor y=60.
        assert_eq!(
            read_bounds([10, 60, -4], 6, 2),
            ([4, 58, -10], [16, 64, 2])
        );
        // Invalid configs clamp to the codec bounds instead of widening.
        assert_eq!(
            read_bounds([0, 60, 0], 1000, 1000),
            (
                [-MAX_RADIUS, 60 - MAX_HALF_HEIGHT, -MAX_RADIUS],
                [
                    MAX_RADIUS,
                    60 + MAX_HALF_HEIGHT + POSTPROCESSING_ABOVE,
                    MAX_RADIUS
                ]
            )
        );
        assert_eq!(read_bounds([0, 60, 0], -3, -3), ([0, 60, 0], [0, 62, 0]));
        // Extreme origins saturate rather than wrap.
        let (lo, hi) = read_bounds([i32::MAX, i32::MIN, 0], 6, 2);
        assert_eq!(lo[0], i32::MAX - 6);
        assert_eq!(hi[0], i32::MAX);
        assert_eq!(lo[1], i32::MIN);
        assert_eq!(hi[1], i32::MIN + 4);
    }

    #[test]
    fn column_ys_descends_and_wraps_at_i32_edges() {
        let ys = |origin_y: i32, half_height: i32| {
            let (ys, len) = column_ys_array(origin_y, half_height);
            ys[..len].to_vec()
        };
        assert_eq!(ys(60, 0), vec![60]);
        assert_eq!(ys(60, 2), vec![62, 61, 60, 59, 58]);
        // Regression: the old top/bottom comparison scanned zero
        // cells here (wrapped top i32::MIN is not > bottom), so a
        // disk at the i32 edge silently placed nothing.
        assert_eq!(ys(i32::MAX, 1), vec![i32::MIN, i32::MAX, i32::MAX - 1]);
        assert_eq!(ys(i32::MIN, 1), vec![i32::MIN + 1, i32::MIN, i32::MAX]);
        // Always exactly 2*half_height + 1 cells, codec max included,
        // and an out-of-codec half height clamps instead of
        // overflowing the fixed array.
        assert_eq!(ys(i32::MAX, MAX_HALF_HEIGHT).len(), 9);
        assert_eq!(ys(60, 1000).len(), 9);
        assert_eq!(ys(60, -3), vec![60]);
    }

    #[test]
    fn max_place_work_stays_far_below_old_limit() {
        // Regression guard for removing the per-visit work counter
        // from `place`: with the radius guard (0..=MAX_RADIUS) and
        // the clamped half height, one placement visits at most this
        // many columns plus cells — far below the old 1_048_576
        // budget, which therefore could never trip. If the codec
        // bounds ever grow enough to break this, the counter (or an
        // equivalent bound) has to come back.
        let (_, y_len) = column_ys_array(0, MAX_HALF_HEIGHT);
        let visits = columns(MAX_RADIUS).count() * (y_len + 1);
        assert_eq!(visits, 1970);
        assert!(visits < 1_048_576);
    }

    #[test]
    fn columns_visit_x_outer_z_inner_like_vanilla() {
        // Regression: the walk used to be dz-outer/dx-inner, which
        // transposes provider RNG draws across columns for the same
        // seed. Vanilla starts at (-radius, 0) and exhausts dz for
        // each dx before advancing dx; a dz-outer walk of radius 1
        // would start (0, -1), (-1, 0), (0, 0), ...
        assert_eq!(columns(0).collect::<Vec<_>>(), vec![(0, 0)]);
        assert_eq!(
            columns(1).collect::<Vec<_>>(),
            vec![(-1, 0), (0, -1), (0, 0), (0, 1), (1, 0)]
        );
        assert_eq!(
            columns(2).collect::<Vec<_>>(),
            vec![
                (-2, 0),
                (-1, -1),
                (-1, 0),
                (-1, 1),
                (0, -2),
                (0, -1),
                (0, 0),
                (0, 1),
                (0, 2),
                (1, -1),
                (1, 0),
                (1, 1),
                (2, 0),
            ]
        );
        // Same column set as the circle predicate at the codec max.
        assert_eq!(columns(MAX_RADIUS).count(), 197);
        assert!(columns(MAX_RADIUS).all(|(dx, dz)| contains_column(dx, dz, MAX_RADIUS)));
    }

    #[test]
    fn columns_match_circle_predicate_at_every_codec_radius() {
        // Regression for the dz-extent walk: it must yield exactly
        // the square-filtered-by-`contains_column` sequence (set and
        // order) at every radius the codec accepts, including the
        // exact-rim columns where `radius^2 - dx^2` is a perfect
        // square (dx = 0, dz = radius) and the near-rim columns
        // where flooring the root decides inclusion.
        for radius in 0..=MAX_RADIUS {
            let brute_force: Vec<(i32, i32)> = (-radius..=radius)
                .flat_map(|dx| {
                    (-radius..=radius).filter_map(move |dz| {
                        contains_column(dx, dz, radius).then_some((dx, dz))
                    })
                })
                .collect();
            assert_eq!(
                columns(radius).collect::<Vec<_>>(),
                brute_force,
                "radius {radius}"
            );
        }
    }

    #[test]
    fn columns_table_counts_and_out_of_codec_radius() {
        // Regression for the precomputed table: each radius must
        // yield exactly its live count — a packed slice that ran
        // into the next radius would revisit columns (extra
        // provider draws and writes), and a short slice would drop
        // rim columns. The origin appears exactly once per disk.
        let counts: Vec<usize> = (0..=MAX_RADIUS).map(|r| columns(r).count()).collect();
        assert_eq!(counts, vec![1, 5, 13, 29, 49, 81, 113, 149, 197]);
        for radius in 0..=MAX_RADIUS {
            assert_eq!(
                columns(radius).filter(|&column| column == (0, 0)).count(),
                1,
                "radius {radius}"
            );
        }
        // Out-of-codec radii yield an empty walk, never an overflow:
        // the old `-radius..=radius` range panicked in debug builds
        // at `i32::MIN`. `place` rejects these radii before walking,
        // so empty here cannot silently shrink a real disk.
        for radius in [-1, i32::MIN, MAX_RADIUS + 1, i32::MAX] {
            assert_eq!(columns(radius).count(), 0, "radius {radius}");
        }
    }

    #[test]
    fn columns_table_is_packed_without_padding() {
        // Regression for the packed `(i8, i8)` table: the offsets
        // must partition the table exactly — every live entry owned
        // by exactly one radius, no `(0, 0)` padding rows between
        // radii, and no entry left over past the last radius (a
        // leftover would be dead weight the packing exists to drop,
        // and an offset short of the table end would mean a radius
        // silently lost its rim columns).
        assert_eq!(COLUMN_OFFSETS, [0, 1, 6, 19, 48, 97, 178, 291, 440, 637]);
        assert_eq!(COLUMN_OFFSETS[(MAX_RADIUS + 1) as usize], COLUMNS.len());
        assert_eq!(
            (0..=MAX_RADIUS).map(|r| columns(r).count()).sum::<usize>(),
            COLUMNS.len()
        );
        // The footprint the packing buys: two `i8` per live entry,
        // against the old padded `(MAX_RADIUS + 1) x 197` rows of
        // `(i32, i32)`. If this ever stops holding, the table has
        // grown padding (or wider entries) again.
        assert_eq!(std::mem::size_of_val(&COLUMNS), 2 * TOTAL_COLUMNS);
        assert!(
            std::mem::size_of_val(&COLUMNS)
                < (MAX_RADIUS + 1) as usize * 197 * std::mem::size_of::<(i32, i32)>()
        );
    }

    #[test]
    fn provider_skipped_cell_starts_a_new_run_head() {
        // Regression: a target cell whose provider returns no state
        // is not written, so the written cell below it heads a new
        // run and must get `mark_above`. The old flag stayed set
        // across the skipped cell and those marks were lost.
        let mut run = ColumnRun::default();
        assert!(run.written(), "first written cell heads the run");
        assert!(!run.written(), "contiguous written cell is no head");
        run.unwritten(); // target matched, provider returned None
        assert!(run.written(), "written cell below the gap is a head");
        assert!(!run.written(), "its contiguous successor is not");
        run.unwritten(); // non-target gap
        assert!(run.written(), "written cell below a non-target gap");
    }
}
