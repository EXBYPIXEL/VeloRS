//! Vanilla `minecraft:iceberg`, with native float/double rounding and the
//! short-circuited random draws of IcebergFeature.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    feature::FeatureWorld,
    placement::PlacementContext,
    required,
    tree::{TreeResult, kind, read, write},
    tree_blocks::{self as tb, TreeBlocks},
};
use crate::registry::BlockStateId;
use horizon_core::random::RandomSource;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct IcebergFeature {
    state: BlockStateId,
    blocks: Arc<TreeBlocks>,
    air: BlockStateId,
    water: BlockStateId,
    snow_block: BlockStateId,
    ice: BlockStateId,
    packed_ice: BlockStateId,
    blue_ice: BlockStateId,
    snow: BlockStateId,
}
fn ceil(v: f32) -> i32 {
    f64::from(v).ceil() as i32
}
fn pow2(v: i32) -> f64 {
    // Every caller passes a small offset/radius (|v| <= 64 in practice), so
    // the square is exact in f64; routing it through Java `pow` (fdlibm on
    // AArch64) per block column was pure overhead.
    f64::from(v * v)
}
fn sin_cos(angle: f64) -> (f64, f64) {
    (
        horizon_core::jmath::sin(angle),
        horizon_core::jmath::cos(angle),
    )
}
impl IcebergFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        if kind(&object)? != "minecraft:iceberg" {
            return Err(DecodeError::Field("iceberg type"));
        }
        let state = bindings
            .codec
            .decode(required(&object, "state")?.get(), false)
            .map_err(|e| DecodeError::Registry(e.to_string()))?;
        let registry = bindings.registry();
        let get = |name: &str| {
            registry
                .default_state(name)
                .ok_or_else(|| DecodeError::Registry(format!("missing iceberg block {name}")))
        };
        Ok(Self {
            state,
            blocks: bindings.tree_blocks()?,
            air: get("minecraft:air")?,
            water: get("minecraft:water")?,
            snow_block: get("minecraft:snow_block")?,
            ice: get("minecraft:ice")?,
            packed_ice: get("minecraft:packed_ice")?,
            blue_ice: get("minecraft:blue_ice")?,
            snow: get("minecraft:snow")?,
        })
    }
    fn is(&self, a: BlockStateId, b: BlockStateId) -> bool {
        // `same_block(x, x)` is always true (both sides look up the same
        // registry entry, in range or not), and most states read back
        // here are exactly the default states placed above, so the
        // equality fast path skips two registry lookups per check in
        // the smooth/carve/generate scans without changing the result.
        a == b || self.blocks.same_block(a, b)
    }
    fn iceberg_state(&self, s: BlockStateId) -> bool {
        self.is(s, self.packed_ice) || self.is(s, self.snow_block) || self.is(s, self.blue_ice)
    }
    fn exact_class(&self, state: BlockStateId) -> ExactStateClass {
        classify_exact_state(
            &state,
            &self.air,
            &self.water,
            &self.snow,
            &[self.packed_ice, self.snow_block, self.blue_ice],
        )
    }
    fn is_iceberg_state(&self, state: BlockStateId) -> bool {
        iceberg_from_exact_class(self.exact_class(state), || self.iceberg_state(state))
    }
    fn is_placeable(&self, state: BlockStateId) -> bool {
        // `generate_block` runs for every in-shape cell, most of them
        // exact air (above) or exact water (below), yet the old check
        // paid the `is_air` registry lookup first for every one of
        // them -- and up to three more `same_block` lookups for exact
        // packed/blue ice or a snow layer, which can never be
        // replaced. Exact default states decide by equality here;
        // non-default variants keep the old lookup path unchanged.
        placeable_from_exact_defaults(
            &state,
            &[self.air, self.water, self.snow_block, self.ice],
            &[self.packed_ice, self.blue_ice, self.snow],
            || {
                self.blocks.is_air(state)
                    || self.is(state, self.snow_block)
                    || self.is(state, self.ice)
                    || self.is(state, self.water)
            },
        )
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let origin = [origin[0], world.generation().sea_level, origin[2]];
        let snow_on_top = random.next_double() > 0.7;
        let angle = random.next_double() * 2.0 * std::f64::consts::PI;
        let ellipse_a = 11 - random.next_int_bound(5)?;
        let ellipse_c = 3 + random.next_int_bound(3)?;
        let is_ellipse = random.next_double() > 0.7;
        let mut over = if is_ellipse {
            random.next_int_bound(6)? + 6
        } else {
            random.next_int_bound(15)? + 3
        };
        if !is_ellipse && random.next_double() > 0.9 {
            over += random.next_int_bound(19)? + 7;
        }
        let under = (over + random.next_int_bound(11)?).min(18);
        let width = (over + random.next_int_bound(7)? - random.next_int_bound(5)?).min(11);
        let a = if is_ellipse { ellipse_a } else { 11 };
        let trig = sin_cos(angle);
        // Ellipse `signed_ellipse` above water depends on `y` only through
        // the top-layer `c` reduction in `generate_block`
        // (`y > 0 && over - y <= 3`); every other layer shares the same
        // per-column value, so compute that grid once instead of two
        // fdlibm `pow` calls per column per layer. Pure math, no random
        // draws, and the stored values are bit-identical to recomputing.
        let above_grid = if is_ellipse {
            ellipse_signed_grid(a, a, ellipse_c, [0; 3], trig)
        } else {
            Vec::new()
        };
        // Ellipse radius depends on `y` alone (no random draws), yet it
        // was recomputed for every one of the `(2a)^2` columns; compute
        // the per-layer values once. Loop order and every random draw
        // below are unchanged, so output is identical.
        let above_radii = if is_ellipse {
            ellipse_radii(over, width)
        } else {
            Vec::new()
        };
        for xo in -a..a {
            for zo in -a..a {
                // Grid column is fixed for the whole `y` stack.
                let column = ellipse_grid_index(a, xo, zo);
                // An outside-ellipse column (`signed >= 0`) used to call
                // `generate_block` for every layer, where the non-top
                // layers return on that same grid value before any
                // random draw, read, or write; the ellipse radius is
                // precomputed, so those layers draw nothing either.
                // Start such a column at its top layers instead -- the
                // only ones whose reduced `c` can change the sign --
                // and keep every other column (and the round shape,
                // whose per-cell draw precedes the sign check) at 0.
                let signed = if is_ellipse {
                    above_grid[column]
                } else {
                    f64::NAN
                };
                let y_start = ellipse_above_y_start(is_ellipse, signed, over);
                for y in y_start..over {
                    let radius = if is_ellipse {
                        above_radii[y as usize]
                    } else {
                        self.radius_round(random, y, over, width)?
                    };
                    if is_ellipse || xo < radius {
                        let ellipse_signed = if is_ellipse && !(y > 0 && over - y <= 3) {
                            Some(above_grid[column])
                        } else {
                            None
                        };
                        self.generate_block(
                            world,
                            random,
                            origin,
                            over,
                            xo,
                            y,
                            zo,
                            radius,
                            a,
                            is_ellipse,
                            ellipse_c,
                            trig,
                            ellipse_signed,
                            snow_on_top,
                        )?;
                    }
                }
            }
        }
        self.smooth(world, origin, width, over, is_ellipse, ellipse_a)?;
        // Under water `y < 0`, so the top-layer `c` reduction never
        // applies and ellipse `signed_ellipse` varies only with `new_a`,
        // which takes few distinct values over the layers. Cache one
        // grid per `new_a` (built lazily, pure math, no random draws).
        // Seed the cache with the above-water grid instead of dropping
        // it: at depth 1 `new_a == a` always in the ellipse case
        // (`ceil(a * (1 - 1 / (8 * under)))` with `a` in 7..=11 and
        // `under` in 6..=18 lands in `(a - 1, a]`), and that layer's
        // key `(a, a, ellipse_c, 0, 0)` is exactly the above-water
        // grid's, so the first under-water layer previously rebuilt
        // the identical `(2a)^2` grid -- two `pow` calls per cell --
        // from scratch. Moving it is bit-identical and draws no
        // randoms; a seed that somehow never matched would only cost
        // one extra key comparison per distinct `new_a`.
        let mut under_grids: EllipseGridCache =
            seeded_under_grids(is_ellipse, a, ellipse_c, above_grid);
        // `new_a` likewise depends on `y` alone; precompute it per
        // under-water layer instead of per column. `radius_steep`
        // still draws per cell exactly as before.
        let under_axes = if is_ellipse {
            ellipse_under_axes(a, under)
        } else {
            Vec::new()
        };
        for xo in -a..a {
            for zo in -a..a {
                let column = ellipse_grid_index(a, xo, zo);
                let mut y = -1;
                while y > -under {
                    let new_a = if is_ellipse {
                        under_axes[(-y - 1) as usize]
                    } else {
                        a
                    };
                    let radius = self.radius_steep(random, -y, under, width)?;
                    if xo < radius {
                        let ellipse_signed = if is_ellipse {
                            let pos = cached_ellipse_grid(
                                &mut under_grids,
                                a,
                                new_a,
                                ellipse_c,
                                [0; 3],
                                trig,
                            );
                            Some(under_grids[pos].1[column])
                        } else {
                            None
                        };
                        self.generate_block(
                            world,
                            random,
                            origin,
                            under,
                            xo,
                            y,
                            zo,
                            radius,
                            new_a,
                            is_ellipse,
                            ellipse_c,
                            trig,
                            ellipse_signed,
                            snow_on_top,
                        )?;
                    }
                    y -= 1;
                }
            }
        }
        let cut_out = if is_ellipse {
            random.next_double() > 0.1
        } else {
            random.next_double() > 0.7
        };
        if cut_out {
            self.cut_out(
                world, random, width, over, origin, is_ellipse, ellipse_a, angle, ellipse_c,
            )?;
        }
        Ok(true)
    }
    #[allow(clippy::too_many_arguments)]
    fn cut_out<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        width: i32,
        height: i32,
        origin: [i32; 3],
        is_ellipse: bool,
        ellipse_a: i32,
        angle: f64,
        ellipse_c: i32,
    ) -> TreeResult<(), W::Error> {
        let sign_x = if random.next_boolean() { -1 } else { 1 };
        let sign_z = if random.next_boolean() { -1 } else { 1 };
        let mut x_off = random.next_int_bound((width / 2 - 2).max(1))?;
        if random.next_boolean() {
            x_off = width / 2 + 1 - random.next_int_bound((width - width / 2 - 1).max(1))?;
        }
        let mut z_off = random.next_int_bound((width / 2 - 2).max(1))?;
        if random.next_boolean() {
            z_off = width / 2 + 1 - random.next_int_bound((width - width / 2 - 1).max(1))?;
        }
        if is_ellipse {
            x_off = random.next_int_bound((ellipse_a - 5).max(1))?;
            z_off = x_off;
        }
        let local = [sign_x * x_off, 0, sign_z * z_off];
        let angle = if is_ellipse {
            angle + std::f64::consts::FRAC_PI_2
        } else {
            random.next_double() * 2.0 * std::f64::consts::PI
        };
        let trig = sin_cos(angle);
        // `signed_ellipse` in `carve` depends on the layer only through
        // `radius` (hence the ellipse axes `a`/`c`); `local` and `trig`
        // are fixed for the whole cut-out and the radius takes few
        // distinct values over the layers. Cache one grid per axes pair
        // across layers instead of recomputing two `pow` calls per cell
        // per layer. Pure math, no random draws, values bit-identical.
        let mut carve_grids: EllipseGridCache = Vec::new();
        for y in 0..height - 3 {
            let radius = self.radius_round(random, y, height, width)?;
            self.carve(
                world,
                &mut carve_grids,
                radius,
                y,
                origin,
                false,
                trig,
                local,
                ellipse_a,
                ellipse_c,
            )?;
        }
        let mut y = -1;
        while y > -height + random.next_int_bound(5)? {
            let radius = self.radius_steep(random, -y, height, width)?;
            self.carve(
                world,
                &mut carve_grids,
                radius,
                y,
                origin,
                true,
                trig,
                local,
                ellipse_a,
                ellipse_c,
            )?;
            y -= 1;
        }
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn carve<W: FeatureWorld>(
        &self,
        world: &mut W,
        grids: &mut EllipseGridCache,
        radius: i32,
        y: i32,
        origin: [i32; 3],
        under_water: bool,
        trig: (f64, f64),
        local: [i32; 3],
        ellipse_a: i32,
        ellipse_c: i32,
    ) -> TreeResult<(), W::Error> {
        let a = radius + 1 + ellipse_a / 3;
        let c = (radius - 3).min(3) + ellipse_c / 2 - 1;
        if a <= 0 {
            // `-a..a` is empty, as before; skip building an empty grid.
            return Ok(());
        }
        let pos = cached_ellipse_grid(grids, a, a, c, local, trig);
        let grid = &grids[pos].1;
        // Walk the grid rows directly instead of recomputing the flat
        // index per cell; `iceberg_state` already covers `snow_block`,
        // so the old extra `is(state, snow_block)` check was redundant.
        let row_len = (2 * a) as usize;
        for (row, xo) in grid.chunks_exact(row_len).zip(-a..a) {
            for (cell, zo) in row.iter().zip(-a..a) {
                if *cell < 0.0 {
                    let p = tb::offset(origin, xo, y, zo);
                    let state = read(world, p)?;
                    // Most carved cells are exact air/water/snow, which
                    // `iceberg_state` could only reject after three
                    // `same_block` registry lookups; classify exact
                    // default states first and fall back for variants.
                    let is_iceberg = self.is_iceberg_state(state);
                    if is_iceberg {
                        if under_water {
                            write(world, p, self.water, 3)?;
                        } else {
                            write(world, p, self.air, 3)?;
                            let above = tb::offset(p, 0, 1, 0);
                            if self.is(read(world, above)?, self.snow) {
                                write(world, above, self.air, 3)?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn generate_block<W: FeatureWorld, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
        height: i32,
        xo: i32,
        y: i32,
        zo: i32,
        radius: i32,
        a: i32,
        is_ellipse: bool,
        ellipse_c: i32,
        trig: (f64, f64),
        ellipse_signed: Option<f64>,
        snow_on_top: bool,
    ) -> TreeResult<(), W::Error> {
        let signed = if is_ellipse {
            match ellipse_signed {
                // Caller-supplied grid value, bit-identical to the
                // recomputation below for layers where `c` is unreduced
                // (above water) or `a` is the cached `new_a` (below).
                Some(signed) => signed,
                None => {
                    let mut c = ellipse_c;
                    if y > 0 && height - y <= 3 {
                        c -= 4 - (height - y);
                    }
                    signed_ellipse(xo, zo, [0; 3], a, c, trig)
                }
            }
        } else {
            let off = 10.0f32 * random.next_float().clamp(0.2, 0.8) / radius as f32;
            f64::from(off) + pow2(xo) + pow2(zo) - pow2(radius)
        };
        // `signedDist < 0.0` fails for NaN too (a zero-width ellipse layer at its centre).
        if signed.is_nan() || signed >= 0.0 {
            return Ok(());
        }
        let p = tb::offset(origin, xo, y, zo);
        let compare = if is_ellipse {
            -0.5
        } else {
            f64::from(-6 - random.next_int_bound(3)?)
        };
        if signed > compare && random.next_double() > 0.9 {
            return Ok(());
        }
        let h_diff = height - y;
        let state = read(world, p)?;
        if self.is_placeable(state) {
            let randomness = !is_ellipse || random.next_double() > 0.05;
            let divisor = if is_ellipse { 3 } else { 2 };
            let snow = snow_on_top
                && !self.is(state, self.water)
                && f64::from(h_diff)
                    <= f64::from(random.next_int_bound((height / divisor).max(1))?)
                        + f64::from(height) * 0.6
                && randomness;
            write(world, p, if snow { self.snow_block } else { self.state }, 3)?;
        }
        Ok(())
    }
    fn radius_round<R: RandomSource, E>(
        &self,
        random: &mut R,
        y: i32,
        height: i32,
        width: i32,
    ) -> TreeResult<i32, E> {
        let k = 3.5f32 - random.next_float();
        let mut scale = (1.0f32 - pow2(y) as f32 / (height as f32 * k)) * width as f32;
        if height > 15 + random.next_int_bound(5)? {
            let temp = if y < 3 + random.next_int_bound(6)? {
                y / 2
            } else {
                y
            };
            scale = (1.0f32 - temp as f32 / (height as f32 * k * 0.4f32)) * width as f32;
        }
        Ok(ceil(scale / 2.0))
    }
    fn radius_steep<R: RandomSource, E>(
        &self,
        random: &mut R,
        y: i32,
        height: i32,
        width: i32,
    ) -> TreeResult<i32, E> {
        let k = 1.0f32 + random.next_float() / 2.0;
        let scale = (1.0f32 - y as f32 / (height as f32 * k)) * width as f32;
        Ok(ceil(scale / 2.0))
    }
    fn smooth<W: FeatureWorld>(
        &self,
        world: &mut W,
        origin: [i32; 3],
        width: i32,
        height: i32,
        is_ellipse: bool,
        ellipse_a: i32,
    ) -> TreeResult<(), W::Error> {
        let a = if is_ellipse { ellipse_a } else { width / 2 };
        for x in -a..=a {
            for z in -a..=a {
                for y in 0..=height {
                    let p = tb::offset(origin, x, y, z);
                    let state = read(world, p)?;
                    // Most of the smooth volume is exact air (then
                    // water at sea level): previously each such cell
                    // paid four `same_block` registry lookups (three
                    // in `iceberg_state`, one for snow) only to be
                    // skipped. Exact default states classify by
                    // equality; non-default variants keep the old
                    // lookup path, and `is_iceberg` is reused below.
                    let is_iceberg = match self.exact_class(state) {
                        ExactStateClass::Iceberg => true,
                        ExactStateClass::Snow => false,
                        ExactStateClass::Skip => continue,
                        ExactStateClass::Unknown => {
                            let is_iceberg = self.iceberg_state(state);
                            if !(is_iceberg || self.is(state, self.snow)) {
                                continue;
                            }
                            is_iceberg
                        }
                    };
                    if self.blocks.is_air(read(world, tb::offset(p, 0, -1, 0))?) {
                        write(world, p, self.air, 3)?;
                        write(world, tb::offset(p, 0, 1, 0), self.air, 3)?;
                    } else if is_iceberg {
                        let mut counter = 0;
                        for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                            // Neighbours of an edge cell are usually exact
                            // air/water/snow or an exact iceberg default;
                            // `iceberg_state` paid up to three `same_block`
                            // registry lookups for each of the four, where
                            // the exact classification (as in `carve`)
                            // decides by equality and only non-default
                            // variants fall back to the lookup path.
                            if !self.is_iceberg_state(read(world, tb::offset(p, dx, 0, dz))?) {
                                counter += 1;
                            }
                        }
                        if counter >= 3 {
                            write(world, p, self.air, 3)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
/// Classification of a state that is exactly one of the default
/// states this feature places/reads. The defaults come from distinct
/// registry names (`air`, `water`, `snow`, `packed_ice`,
/// `snow_block`, `blue_ice`), so an exact match needs no
/// `same_block` lookup to decide iceberg/snow membership; anything
/// else (e.g. a non-default water/snow variant) is `Unknown` and
/// must go through the registry path as before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExactStateClass {
    /// Exact air/water: neither iceberg nor snow.
    Skip,
    /// Exact snow layer: smooth candidate, not iceberg.
    Snow,
    /// Exact packed ice / snow block / blue ice.
    Iceberg,
    /// Not an exact default state; caller must look it up.
    Unknown,
}
fn classify_exact_state<T: PartialEq>(
    state: &T,
    air: &T,
    water: &T,
    snow: &T,
    iceberg: &[T; 3],
) -> ExactStateClass {
    if state == air || state == water {
        ExactStateClass::Skip
    } else if iceberg.contains(state) {
        ExactStateClass::Iceberg
    } else if state == snow {
        ExactStateClass::Snow
    } else {
        ExactStateClass::Unknown
    }
}
/// Iceberg membership from an exact classification: exact defaults are
/// decided without the `same_block` registry lookups in `fallback`,
/// which runs only for `Unknown` (non-default variants), exactly where
/// the old `iceberg_state` check was the sole decider.
fn iceberg_from_exact_class(class: ExactStateClass, fallback: impl FnOnce() -> bool) -> bool {
    match class {
        ExactStateClass::Iceberg => true,
        ExactStateClass::Skip | ExactStateClass::Snow => false,
        ExactStateClass::Unknown => fallback(),
    }
}
/// Whether `generate_block` may replace `state`, decided from exact
/// default states when possible: the replaceable defaults (air,
/// water, snow block, ice) and the known non-replaceable defaults
/// (packed ice, blue ice, snow layer) are distinct registry names,
/// so equality decides both ways and `fallback` -- the old
/// `is_air`/`same_block` lookup chain -- runs only for non-default
/// variants (e.g. another water level), exactly where it was the
/// sole decider before.
fn placeable_from_exact_defaults<T: PartialEq>(
    state: &T,
    placeable: &[T; 4],
    non_placeable: &[T; 3],
    fallback: impl FnOnce() -> bool,
) -> bool {
    if placeable.contains(state) {
        true
    } else if non_placeable.contains(state) {
        false
    } else {
        fallback()
    }
}
fn signed_ellipse(xo: i32, zo: i32, origin: [i32; 3], a: i32, c: i32, trig: (f64, f64)) -> f64 {
    let dx = f64::from(xo - origin[0]);
    let dz = f64::from(zo - origin[2]);
    // `angle` is fixed for a whole iceberg/carve, so sin/cos are computed
    // once by the caller instead of per block (thousands of fdlibm calls).
    let (sin, cos) = trig;
    horizon_core::jmath::pow((dx * cos - dz * sin) / f64::from(a), 2.0)
        + horizon_core::jmath::pow((dx * sin + dz * cos) / f64::from(c), 2.0)
        - 1.0
}
/// Per-column `signed_ellipse` values for `xo, zo in -range_a..range_a`
/// at fixed ellipse axes `a`/`c` around `origin`, in row-major
/// (`xo` outer) order.
fn ellipse_signed_grid(
    range_a: i32,
    a: i32,
    c: i32,
    origin: [i32; 3],
    trig: (f64, f64),
) -> Vec<f64> {
    let width = (2 * range_a).max(0) as usize;
    let mut grid = Vec::with_capacity(width * width);
    for xo in -range_a..range_a {
        for zo in -range_a..range_a {
            grid.push(signed_ellipse(xo, zo, origin, a, c, trig));
        }
    }
    grid
}
/// Lazily built `ellipse_signed_grid`s keyed by
/// `(range_a, a, c, origin_x, origin_z)`. One cache serves one fixed
/// `trig` (one iceberg placement or one cut-out); it must not be shared
/// across angles.
type EllipseGridCache = Vec<((i32, i32, i32, i32, i32), Vec<f64>)>;
/// Index of the grid for these axes in `cache`, building it on first
/// use. The stored values are exactly the per-cell `signed_ellipse`
/// results, so reusing a grid changes no output and draws no randoms.
fn cached_ellipse_grid(
    cache: &mut EllipseGridCache,
    range_a: i32,
    a: i32,
    c: i32,
    origin: [i32; 3],
    trig: (f64, f64),
) -> usize {
    let key = (range_a, a, c, origin[0], origin[2]);
    match cache.iter().position(|(k, _)| *k == key) {
        Some(pos) => pos,
        None => {
            cache.push((key, ellipse_signed_grid(range_a, a, c, origin, trig)));
            cache.len() - 1
        }
    }
}
/// Under-water grid cache seeded with the above-water ellipse grid
/// (key `(a, a, ellipse_c, 0, 0)`, the `new_a == a` first under-water
/// layer), or empty for the round shape, whose above-water grid is
/// empty and never consulted below.
fn seeded_under_grids(
    is_ellipse: bool,
    a: i32,
    ellipse_c: i32,
    above_grid: Vec<f64>,
) -> EllipseGridCache {
    if is_ellipse {
        vec![((a, a, ellipse_c, 0, 0), above_grid)]
    } else {
        Vec::new()
    }
}
fn ellipse_grid_index(range_a: i32, xo: i32, zo: i32) -> usize {
    ((xo + range_a) * (2 * range_a) + (zo + range_a)) as usize
}
/// First above-water layer worth visiting for one column. Only an
/// ellipse column known to be outside (`signed >= 0`) may skip layers,
/// and only its non-top layers: those reuse `signed` verbatim in
/// `generate_block` and return before any random draw, while top
/// layers (`y > 0 && over - y <= 3`) recompute with a reduced `c` and
/// must still run. Inside (`signed < 0`), NaN, and round-shape columns
/// start at 0, so their draws and output are untouched.
fn ellipse_above_y_start(is_ellipse: bool, signed: f64, over: i32) -> i32 {
    if is_ellipse && signed >= 0.0 {
        (over - 3).max(1)
    } else {
        0
    }
}
/// Above-water ellipse radius per layer `y in 0..over`, using the exact
/// float expression the per-column loop used before hoisting.
fn ellipse_radii(over: i32, width: i32) -> Vec<i32> {
    (0..over)
        .map(|y| {
            let scale = (1.0f32 - pow2(y) as f32 / (over as f32 * 1.0f32)) * width as f32;
            ceil(scale / 2.0)
        })
        .collect()
}
/// Under-water ellipse axis per layer, indexed by `-y - 1` for
/// `y in -(under - 1)..=-1`, using the exact float expression the
/// per-column loop used before hoisting.
fn ellipse_under_axes(a: i32, under: i32) -> Vec<i32> {
    (1..under)
        .map(|depth| {
            let y = -depth;
            ceil(a as f32 * (1.0f32 - pow2(y) as f32 / (under as f32 * 8.0f32)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        EllipseGridCache, ExactStateClass, cached_ellipse_grid, ceil, classify_exact_state,
        ellipse_above_y_start, ellipse_grid_index, ellipse_radii, ellipse_signed_grid,
        ellipse_under_axes, iceberg_from_exact_class, placeable_from_exact_defaults, pow2,
        seeded_under_grids, signed_ellipse, sin_cos,
    };

    #[test]
    fn pow2_is_exact_square_over_iceberg_range() {
        for v in -64..=64 {
            assert_eq!(pow2(v), f64::from(v) * f64::from(v), "v={v}");
            // Matches Java pow on this platform for these small integers.
            assert_eq!(pow2(v), horizon_core::jmath::pow(f64::from(v), 2.0), "v={v}");
        }
    }

    #[test]
    fn precomputed_trig_matches_direct_signed_ellipse() {
        for angle in [0.0, 0.7, 2.3, -1.9, std::f64::consts::PI] {
            let (sin, cos) = sin_cos(angle);
            assert_eq!(sin, horizon_core::jmath::sin(angle));
            assert_eq!(cos, horizon_core::jmath::cos(angle));
            for (xo, zo, a, c) in [(0, 0, 11, 4), (5, -3, 9, 3), (-11, 11, 7, 5), (3, 3, 11, 0)] {
                let got = signed_ellipse(xo, zo, [1, 0, -2], a, c, (sin, cos));
                let dx = f64::from(xo - 1);
                let dz = f64::from(zo + 2);
                let want = horizon_core::jmath::pow((dx * cos - dz * sin) / f64::from(a), 2.0)
                    + horizon_core::jmath::pow((dx * sin + dz * cos) / f64::from(c), 2.0)
                    - 1.0;
                assert!(
                    got == want || (got.is_nan() && want.is_nan()),
                    "angle={angle} xo={xo} zo={zo} a={a} c={c}: {got} vs {want}"
                );
            }
        }
    }

    #[test]
    fn ellipse_signed_grid_matches_direct_per_cell() {
        // The cached grid must be bit-identical to recomputing
        // `signed_ellipse` per column, including the under-water shape
        // (loop range wider than the ellipse axis `a`) and `c == 0`
        // (inf/NaN cells), and the index must not transpose xo/zo.
        for angle in [0.0, 0.7, 2.3, -1.9] {
            let trig = sin_cos(angle);
            for (range_a, a, c) in [(11, 11, 4), (9, 7, 3), (11, 5, 0), (7, 11, 5)] {
                let grid = ellipse_signed_grid(range_a, a, c, [0; 3], trig);
                assert_eq!(grid.len(), (2 * range_a * 2 * range_a) as usize);
                for xo in -range_a..range_a {
                    for zo in -range_a..range_a {
                        let got = grid[ellipse_grid_index(range_a, xo, zo)];
                        let want = signed_ellipse(xo, zo, [0; 3], a, c, trig);
                        assert!(
                            got == want || (got.is_nan() && want.is_nan()),
                            "angle={angle} range_a={range_a} a={a} c={c} xo={xo} zo={zo}: \
                             {got} vs {want}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn hoisted_ellipse_layers_match_per_column_formula() {
        // Regression for hoisting the ellipse radius / under-water axis
        // out of the column loops: every precomputed entry must equal
        // the exact float expression the per-column code evaluated,
        // at the index the loops now read (`y` above water,
        // `-y - 1` below), including degenerate heights and a
        // negative width. An off-by-one in either index fails here.
        for over in [0, 1, 3, 6, 11, 18, 40] {
            for width in [-1, 0, 3, 11] {
                let radii = ellipse_radii(over, width);
                assert_eq!(radii.len(), over.max(0) as usize);
                for y in 0..over {
                    let scale =
                        (1.0f32 - pow2(y) as f32 / (over as f32 * 1.0f32)) * width as f32;
                    assert_eq!(
                        radii[y as usize],
                        ceil(scale / 2.0),
                        "over={over} width={width} y={y}"
                    );
                }
            }
        }
        for under in [0, 1, 2, 5, 18] {
            for a in [7, 9, 11] {
                let axes = ellipse_under_axes(a, under);
                assert_eq!(axes.len(), (under - 1).max(0) as usize);
                let mut y = -1;
                while y > -under {
                    let want =
                        ceil(a as f32 * (1.0f32 - pow2(y) as f32 / (under as f32 * 8.0f32)));
                    assert_eq!(
                        axes[(-y - 1) as usize],
                        want,
                        "a={a} under={under} y={y}"
                    );
                    y -= 1;
                }
            }
        }
    }

    #[test]
    fn cached_ellipse_grid_reuses_axes_and_matches_direct() {
        // Regression for the cut-out carve cache: a repeated axes pair
        // (same radius on a later layer) must reuse the already-built
        // grid instead of recomputing it, a different `c` or a different
        // centre must not be served a stale grid, and every cached cell
        // -- including the offset-centre carve shape and a zero `c` --
        // must equal the direct per-cell `signed_ellipse` value.
        let trig = sin_cos(0.7);
        let mut cache: EllipseGridCache = Vec::new();
        let first = cached_ellipse_grid(&mut cache, 9, 9, 3, [2, 0, -3], trig);
        assert_eq!(cache.len(), 1);
        let again = cached_ellipse_grid(&mut cache, 9, 9, 3, [2, 0, -3], trig);
        assert_eq!(again, first);
        assert_eq!(cache.len(), 1, "same axes must not rebuild the grid");
        let other_c = cached_ellipse_grid(&mut cache, 9, 9, 0, [2, 0, -3], trig);
        assert_ne!(other_c, first);
        let other_centre = cached_ellipse_grid(&mut cache, 9, 9, 3, [-2, 0, 3], trig);
        assert_ne!(other_centre, first);
        assert_eq!(cache.len(), 3);
        for (pos, c, centre) in [
            (first, 3, [2, 0, -3]),
            (other_c, 0, [2, 0, -3]),
            (other_centre, 3, [-2, 0, 3]),
        ] {
            let grid = &cache[pos].1;
            assert_eq!(grid.len(), 18 * 18);
            for xo in -9..9 {
                for zo in -9..9 {
                    let got = grid[ellipse_grid_index(9, xo, zo)];
                    let want = signed_ellipse(xo, zo, centre, 9, c, trig);
                    assert!(
                        got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                        "c={c} centre={centre:?} xo={xo} zo={zo}: {got} vs {want}"
                    );
                }
            }
        }
    }

    #[test]
    fn seeded_under_grid_is_reused_for_first_under_layer() {
        // Regression for seeding the under-water cache with the
        // above-water grid: in the ellipse parameter range the first
        // under-water layer always has `new_a == a`, so its lookup
        // must hit the seed (no rebuilt grid), a shrunken `new_a`
        // must still build its own grid, the seeded cells must equal
        // direct `signed_ellipse` values bit for bit, and the round
        // shape must seed nothing. A wrong seed key fails the reuse
        // assertion instead of silently rebuilding every iceberg.
        for a in 7..=11 {
            for under in 6..=18 {
                assert_eq!(
                    ellipse_under_axes(a, under)[0],
                    a,
                    "a={a} under={under}: first under-water layer"
                );
            }
        }
        let trig = sin_cos(0.7);
        let (a, ellipse_c) = (11, 4);
        let above = ellipse_signed_grid(a, a, ellipse_c, [0; 3], trig);
        let mut cache = seeded_under_grids(true, a, ellipse_c, above);
        assert_eq!(cache.len(), 1);
        let first = cached_ellipse_grid(&mut cache, a, a, ellipse_c, [0; 3], trig);
        assert_eq!(first, 0);
        assert_eq!(cache.len(), 1, "seeded grid must not be rebuilt");
        for xo in -a..a {
            for zo in -a..a {
                let got = cache[first].1[ellipse_grid_index(a, xo, zo)];
                let want = signed_ellipse(xo, zo, [0; 3], a, ellipse_c, trig);
                assert_eq!(got.to_bits(), want.to_bits(), "xo={xo} zo={zo}");
            }
        }
        let shrunk = cached_ellipse_grid(&mut cache, a, a - 1, ellipse_c, [0; 3], trig);
        assert_ne!(shrunk, first);
        assert_eq!(cache.len(), 2);
        assert!(seeded_under_grids(false, a, ellipse_c, Vec::new()).is_empty());
    }

    #[test]
    fn outside_ellipse_columns_skip_only_non_top_layers() {
        // Regression for starting outside-ellipse columns at their top
        // layers: a skipped layer must be exactly a non-top layer
        // (which reuses the `signed >= 0` grid value and returns in
        // `generate_block` before any random draw), every top layer
        // (`y > 0 && over - y <= 3`, where the reduced `c` recomputes
        // the sign) must still run, and inside/NaN/round columns must
        // start at 0 so no draw is ever skipped. An off-by-one in the
        // start layer fails the top-layer assertion.
        for over in 0..=18 {
            let start = ellipse_above_y_start(true, 0.0, over);
            assert_eq!(start, ellipse_above_y_start(true, 2.5, over));
            for y in 0..over {
                let top = y > 0 && over - y <= 3;
                if y < start {
                    assert!(!top, "over={over} y={y}: skipped a top layer");
                }
                if top {
                    assert!(y >= start, "over={over} y={y}: top layer skipped");
                }
            }
            assert_eq!(ellipse_above_y_start(true, -0.5, over), 0, "over={over}");
            assert_eq!(ellipse_above_y_start(true, f64::NAN, over), 0, "over={over}");
            assert_eq!(ellipse_above_y_start(false, 2.5, over), 0, "over={over}");
            assert_eq!(ellipse_above_y_start(false, f64::NAN, over), 0, "over={over}");
        }
        // Ellipse heights in `place` are 6..=11: outside columns keep
        // only their three top layers.
        assert_eq!(ellipse_above_y_start(true, 0.0, 6), 3);
        assert_eq!(ellipse_above_y_start(true, 0.0, 11), 8);
    }

    #[test]
    fn exact_state_classification_skips_only_exact_defaults() {
        // Regression for the smooth/carve fast path: exact air/water
        // must skip without registry lookups, exact snow stays a
        // non-iceberg smooth candidate, each exact iceberg default
        // stays iceberg, and any non-default variant (e.g. another
        // water level or snow-layer count, or an unrelated block)
        // must be `Unknown` so the caller still runs the old
        // `same_block` path instead of silently skipping it.
        let (air, water, snow) = (0u32, 1u32, 2u32);
        let iceberg = [3u32, 4, 5]; // packed_ice, snow_block, blue_ice
        let class = |state: u32| classify_exact_state(&state, &air, &water, &snow, &iceberg);
        assert_eq!(class(air), ExactStateClass::Skip);
        assert_eq!(class(water), ExactStateClass::Skip);
        assert_eq!(class(snow), ExactStateClass::Snow);
        for state in iceberg {
            assert_eq!(class(state), ExactStateClass::Iceberg, "state={state}");
        }
        for state in [6u32, 7, 100, u32::MAX] {
            assert_eq!(class(state), ExactStateClass::Unknown, "state={state}");
        }
    }

    #[test]
    fn iceberg_membership_skips_registry_fallback_for_exact_defaults() {
        // Regression for routing `smooth`'s four neighbour checks (and
        // `carve`) through the exact classification: exact iceberg
        // defaults must count as iceberg and exact air/water/snow must
        // not, in both cases without running the `same_block` fallback
        // (the panicking closure fails the test if it is ever called),
        // while an `Unknown` non-default variant must still be decided
        // by that fallback, whichever way it answers.
        let no_fallback = || panic!("exact defaults must not run the registry fallback");
        assert!(iceberg_from_exact_class(ExactStateClass::Iceberg, no_fallback));
        assert!(!iceberg_from_exact_class(ExactStateClass::Skip, no_fallback));
        assert!(!iceberg_from_exact_class(ExactStateClass::Snow, no_fallback));
        assert!(iceberg_from_exact_class(ExactStateClass::Unknown, || true));
        assert!(!iceberg_from_exact_class(ExactStateClass::Unknown, || false));
    }

    #[test]
    fn placeable_exact_defaults_skip_registry_fallback() {
        // Regression for the `generate_block` fast path: every exact
        // replaceable default (air, water, snow block, ice) must stay
        // replaceable and every exact non-replaceable default (packed
        // ice, blue ice, snow layer) must stay unreplaceable, in both
        // cases without running the `is_air`/`same_block` fallback
        // (the panicking closure fails the test if it is ever called),
        // while a non-default variant must still be decided by that
        // fallback, whichever way it answers. Swapping a state between
        // the two lists, or deciding variants by equality, fails here.
        let placeable = [0u32, 1, 2, 3]; // air, water, snow_block, ice
        let non_placeable = [4u32, 5, 6]; // packed_ice, blue_ice, snow
        let no_fallback = || panic!("exact defaults must not run the registry fallback");
        for state in placeable {
            assert!(
                placeable_from_exact_defaults(&state, &placeable, &non_placeable, no_fallback),
                "state={state}"
            );
        }
        for state in non_placeable {
            assert!(
                !placeable_from_exact_defaults(&state, &placeable, &non_placeable, no_fallback),
                "state={state}"
            );
        }
        for state in [7u32, 100, u32::MAX] {
            assert!(
                placeable_from_exact_defaults(&state, &placeable, &non_placeable, || true),
                "state={state}"
            );
            assert!(
                !placeable_from_exact_defaults(&state, &placeable, &non_placeable, || false),
                "state={state}"
            );
        }
    }
}
