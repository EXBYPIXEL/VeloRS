//! Eroded-badlands pillars and frozen-ocean icebergs, before chunk integration.
use super::biome_temperature::BiomeTemperature;
use crate::registry::BlockStateId;
use horizon_core::{
    noise::Noise,
    position::BlockPos,
    random::{PositionalRandom, RandomSource},
};
use std::sync::Arc;

/// Reads and writes retain provider order. The chunk adapter supplies vanilla
/// out-of-height reads and generation-height write clipping.
pub trait MaterialColumn {
    type Error;
    fn block(&mut self, y: i32) -> Result<BlockStateId, Self::Error>;
    fn set_block(&mut self, y: i32, state: BlockStateId) -> Result<(), Self::Error>;
    fn is_air(&self, state: BlockStateId) -> bool;
    fn same_block(&self, left: BlockStateId, right: BlockStateId) -> bool;
}
#[derive(Clone, Copy, Debug)]
pub struct ExtensionBlocks {
    pub default: BlockStateId,
    pub water: BlockStateId,
    pub packed_ice: BlockStateId,
    pub snow: BlockStateId,
}
#[derive(Clone, Debug)]
pub struct ExtensionNoises {
    pub badlands_surface: Arc<dyn Noise>,
    pub badlands_pillar: Arc<dyn Noise>,
    pub badlands_roof: Arc<dyn Noise>,
    pub iceberg_surface: Arc<dyn Noise>,
    pub iceberg_pillar: Arc<dyn Noise>,
    pub iceberg_roof: Arc<dyn Noise>,
}
#[derive(Debug)]
pub enum ExtensionError<E> {
    Column(E),
    IterationLimit,
}
impl<E: std::fmt::Display> std::fmt::Display for ExtensionError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Column(error) => error.fmt(f),
            Self::IterationLimit => f.write_str("material column iteration bound exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for ExtensionError<E> {}
impl<E> From<E> for ExtensionError<E> {
    fn from(error: E) -> Self {
        Self::Column(error)
    }
}

/// Random is the world's root positional factory. Noises and biome temperatures
/// must be configured for the same immutable world-generation settings.
pub struct MaterialExtensions<P> {
    random: P,
    blocks: ExtensionBlocks,
    noises: ExtensionNoises,
    sea_level: i32,
}
impl<P: PositionalRandom> MaterialExtensions<P> {
    pub fn new(
        random: P,
        blocks: ExtensionBlocks,
        noises: ExtensionNoises,
        sea_level: i32,
    ) -> Self {
        Self {
            random,
            blocks,
            noises,
            sea_level,
        }
    }
    pub fn eroded_badlands<C: MaterialColumn>(
        &self,
        column: &mut C,
        x: i32,
        z: i32,
        surface_y: i32,
        min_y: i32,
    ) -> Result<(), ExtensionError<C::Error>> {
        let x = f64::from(x);
        let z = f64::from(z);
        let amplitude = java_min(
            (f64::from(self.noises.badlands_surface.get3(x, 0.0, z)) * 8.25).abs(),
            f64::from(self.noises.badlands_pillar.get3(x * 0.2, 0.0, z * 0.2) * 15.0),
        );
        // Positive gate, as in vanilla: the inverted `amplitude <= 0.0`
        // let a NaN sample through (every NaN comparison is false), and
        // the NaN top below then cast to `0`, filling a spurious pillar
        // down from `y = 0`. Finite amplitudes behave identically.
        if !(amplitude > 0.0) {
            return Ok(());
        }
        let roof = (f64::from(self.noises.badlands_roof.get3(x * 0.75, 0.0, z * 0.75)) * 1.5).abs();
        let top = 64.0 + java_min(amplitude * amplitude * 2.5, (roof * 50.0).ceil() + 24.0);
        if top.is_nan() {
            // A NaN roof sample reaches here with a finite amplitude;
            // casting it to `0` would fill the same spurious pillar.
            return Ok(());
        }
        let top = top.floor() as i32;
        if surface_y > top || top < min_y {
            // `top < min_y` scanned and filled nothing before, too; the
            // early return also skips the two lookups below.
            return Ok(());
        }
        // Whether the default/water blocks are air, asked once per column
        // instead of two `same_block` registry lookups per leading air
        // cell in the scan below: a cell just proven air cannot be the
        // same block as a non-air default or water. Degenerate air
        // default/water still gets its `same_block` check, so the break /
        // return behaviour (and read/write order) is unchanged.
        let default_is_air = column.is_air(self.blocks.default);
        let water_is_air = column.is_air(self.blocks.water);
        let mut budget = 1 << 20;
        // The fill pass below used to re-read every leading air cell (and
        // the first non-air cell) that this scan had just read. Record the
        // first non-air cell while scanning — `is_air` is only consulted
        // until it is found, exactly the cells the old fill pass checked —
        // so the fill needs no second column lookup per cell. Writes stay
        // in the same top-down order.
        let mut first_non_air = None;
        let mut broke_on_air_default = false;
        let mut y = top;
        while y >= min_y {
            tick(&mut budget)?;
            let state = column.block(y)?;
            let air = first_non_air.is_none() && column.is_air(state);
            if first_non_air.is_none() && !air {
                first_non_air = Some(y);
            }
            // `air` is true only for a cell just proven air, before the
            // first non-air cell; after that it is false and both checks
            // run exactly as before.
            if (!air || default_is_air) && column.same_block(state, self.blocks.default) {
                broke_on_air_default = air;
                break;
            }
            if (!air || water_is_air) && column.same_block(state, self.blocks.water) {
                return Ok(());
            }
            if y == min_y {
                break;
            }
            y -= 1;
        }
        match first_non_air {
            Some(stop) => {
                let mut y = top;
                while y > stop {
                    tick(&mut budget)?;
                    column.set_block(y, self.blocks.default)?;
                    y -= 1;
                }
            }
            // Degenerate default-is-air: the scan stopped at an air cell
            // and never saw what lies below it, so the fill must scan on.
            None if broke_on_air_default => {
                let mut y = top;
                while y >= min_y {
                    tick(&mut budget)?;
                    let state = column.block(y)?;
                    if !column.is_air(state) {
                        break;
                    }
                    column.set_block(y, self.blocks.default)?;
                    if y == min_y {
                        break;
                    }
                    y -= 1;
                }
            }
            // Scan reached `min_y` through air only (or `top < min_y`):
            // every scanned cell fills, still without re-reading.
            None => {
                let mut y = top;
                while y >= min_y {
                    tick(&mut budget)?;
                    column.set_block(y, self.blocks.default)?;
                    if y == min_y {
                        break;
                    }
                    y -= 1;
                }
            }
        }
        Ok(())
    }
    pub fn frozen_ocean<C: MaterialColumn>(
        &self,
        column: &mut C,
        biome: &mut BiomeTemperature,
        position: [i32; 2],
        surface_y: i32,
        minimum_surface_y: i32,
    ) -> Result<(), ExtensionError<C::Error>> {
        self.frozen_ocean_with_melt(
            column,
            position,
            surface_y,
            minimum_surface_y,
            |position, sea| Ok(biome.should_melt_frozen_ocean_iceberg_slightly(position, sea)),
        )
    }
    /// Defer the biome lookup until the native noise/height checks reach it.
    pub fn frozen_ocean_with_melt<C: MaterialColumn>(
        &self,
        column: &mut C,
        position: [i32; 2],
        surface_y: i32,
        minimum_surface_y: i32,
        melt: impl FnOnce(BlockPos, i32) -> Result<bool, C::Error>,
    ) -> Result<(), ExtensionError<C::Error>> {
        let [x, z] = position;
        let dx = f64::from(x);
        let dz = f64::from(z);
        let amplitude = java_min(
            (f64::from(self.noises.iceberg_surface.get3(dx, 0.0, dz)) * 8.25).abs(),
            f64::from(self.noises.iceberg_pillar.get3(dx * 1.28, 0.0, dz * 1.28) * 15.0),
        );
        // Positive gate, as in vanilla: `amplitude <= 1.8` let a NaN
        // sample through to scan the whole column filling nothing.
        if !(amplitude > 1.8) {
            return Ok(());
        }
        let roof =
            (f64::from(self.noises.iceberg_roof.get3(dx * 1.17, 0.0, dz * 1.17)) * 1.5).abs();
        let mut height = java_min(amplitude * amplitude * 1.2, (roof * 40.0).ceil() + 14.0);
        if melt(BlockPos::new(x, self.sea_level, z), self.sea_level)? {
            height -= 2.0;
        }
        // A NaN roof sample makes the height NaN; the positive gate
        // rejects it instead of scanning (and possibly exhausting the
        // iteration budget) while filling nothing.
        if !(height > 2.0) {
            return Ok(());
        }
        let bottom = f64::from(self.sea_level) - height - 7.0;
        let top = height + f64::from(self.sea_level);
        let mut random = self.random.at(BlockPos::new(x, 0, z));
        let snow_limit = 2 + random.next_int_bound(4).unwrap();
        let snow_height = self
            .sea_level
            .wrapping_add(18)
            .wrapping_add(random.next_int_bound(10).unwrap());
        let mut snow_count = 0;
        let top_y = top as i32;
        let mut y = surface_y.max(top_y.wrapping_add(1));
        let mut budget = 1 << 20;
        while y >= minimum_surface_y {
            tick(&mut budget)?;
            // Vanilla reads the cell once and tests that state for both the
            // air and water branches; re-reading it in the water branch only
            // repeated the column lookup. The `||`/`&&` short-circuiting
            // keeps the random-draw order exactly as before: the water draw
            // happens only when the air branch failed, and only after the
            // water/height tests pass.
            let state = column.block(y)?;
            // Vanilla compares against the fractional `top`/`bottom`, not
            // their truncations: the cell at `floor(top)` is below the top
            // and draws/fills, and a negative fractional bottom admits the
            // cell at its ceiling. Truncating first dropped that top cell
            // (and its random draw) from nearly every iceberg.
            // The height tests run before `is_air`/`same_block` (registry
            // lookups in the production adapter): a cell at or above `top`
            // cannot fill through the air branch, and a cell at or above
            // sea level or at or below `bottom` cannot fill through the
            // water branch, so those cells skip the lookup entirely. The
            // conjunctions are unchanged, so each random draw still happens
            // for exactly the same cells in the same order.
            let fill = (f64::from(y) < top
                && column.is_air(state)
                && random.next_double() > 0.01)
                || (y < self.sea_level
                    && f64::from(y) > bottom
                    && column.same_block(state, self.blocks.water)
                    && random.next_double() > 0.15);
            if fill {
                let state = if snow_count <= snow_limit && y > snow_height {
                    snow_count += 1;
                    self.blocks.snow
                } else {
                    self.blocks.packed_ice
                };
                column.set_block(y, state)?;
            }
            // Stop at the floor instead of wrapping past it: with
            // `minimum_surface_y == i32::MIN`, `wrapping_sub(1)` jumped
            // to `i32::MAX` and rescanned from the top until the budget
            // ran out, returning `IterationLimit` for a finished scan.
            // Above the floor `y > i32::MIN`, so the decrement is safe.
            if y == minimum_surface_y {
                break;
            }
            y -= 1;
        }
        Ok(())
    }
}
fn tick<E>(remaining: &mut usize) -> Result<(), ExtensionError<E>> {
    if *remaining == 0 {
        return Err(ExtensionError::IterationLimit);
    }
    *remaining -= 1;
    Ok(())
}
fn java_min(a: f64, b: f64) -> f64 {
    if a.is_nan() {
        a
    } else if b.is_nan() {
        b
    } else if a == 0.0 && b == 0.0 {
        f64::from_bits(a.to_bits() | b.to_bits())
    } else if a <= b {
        a
    } else {
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::{noise::NanRange, random::InvalidBound};
    use std::{
        cell::{Cell, RefCell},
        collections::VecDeque,
        convert::Infallible,
        rc::Rc,
    };

    const AIR: BlockStateId = BlockStateId(0);
    const WATER: BlockStateId = BlockStateId(1);
    const PACKED_ICE: BlockStateId = BlockStateId(2);
    const SNOW: BlockStateId = BlockStateId(3);
    const STONE: BlockStateId = BlockStateId(4);
    const TERRACOTTA: BlockStateId = BlockStateId(5);

    #[derive(Debug)]
    struct ConstNoise(f32);
    impl Noise for ConstNoise {
        fn range(&self) -> Result<[f32; 2], NanRange> {
            Ok([self.0, self.0])
        }
        fn get2(&self, _: f64, _: f64) -> f32 {
            self.0
        }
        fn get3(&self, _: f64, _: f64, _: f64) -> f32 {
            self.0
        }
    }

    /// Scripted `next_double` stream shared between factory and source, so
    /// the test pins exactly which cells draw (and in which order).
    #[derive(Clone)]
    struct ScriptedFactory(Rc<RefCell<VecDeque<f64>>>);
    struct ScriptedRandom(Rc<RefCell<VecDeque<f64>>>);
    impl PositionalRandom for ScriptedFactory {
        type Source = ScriptedRandom;
        fn at(&self, _: BlockPos) -> Self::Source {
            ScriptedRandom(Rc::clone(&self.0))
        }
        fn from_seed(&self, _: i64) -> Self::Source {
            ScriptedRandom(Rc::clone(&self.0))
        }
        fn from_hash_of(&self, _: &str) -> Self::Source {
            ScriptedRandom(Rc::clone(&self.0))
        }
        fn from_hash_of_utf16(&self, _: &[u16]) -> Self::Source {
            ScriptedRandom(Rc::clone(&self.0))
        }
    }
    impl RandomSource for ScriptedRandom {
        type Positional = ScriptedFactory;
        fn set_seed(&mut self, _: i64) {}
        fn next_int(&mut self) -> i32 {
            0
        }
        fn next_int_bound(&mut self, _: i32) -> Result<i32, InvalidBound> {
            Ok(0)
        }
        fn next_long(&mut self) -> i64 {
            0
        }
        fn next_boolean(&mut self) -> bool {
            false
        }
        fn next_float(&mut self) -> f32 {
            0.0
        }
        fn next_double(&mut self) -> f64 {
            self.0
                .borrow_mut()
                .pop_front()
                .expect("unscripted next_double draw")
        }
        fn next_gaussian(&mut self) -> f64 {
            0.0
        }
        fn fork_positional(&mut self) -> Self::Positional {
            ScriptedFactory(Rc::clone(&self.0))
        }
        fn fork(&mut self) -> Self {
            ScriptedRandom(Rc::clone(&self.0))
        }
    }

    #[derive(Default)]
    struct CountingColumn {
        reads: Vec<i32>,
        writes: Vec<(i32, BlockStateId)>,
        air_checks: Cell<usize>,
        same_checks: Cell<usize>,
    }
    impl MaterialColumn for CountingColumn {
        type Error = Infallible;
        fn block(&mut self, y: i32) -> Result<BlockStateId, Self::Error> {
            self.reads.push(y);
            Ok(match y {
                84 => STONE,
                60..=62 => WATER,
                _ => AIR,
            })
        }
        fn set_block(&mut self, y: i32, state: BlockStateId) -> Result<(), Self::Error> {
            self.writes.push((y, state));
            Ok(())
        }
        fn is_air(&self, state: BlockStateId) -> bool {
            self.air_checks.set(self.air_checks.get() + 1);
            state == AIR
        }
        fn same_block(&self, left: BlockStateId, right: BlockStateId) -> bool {
            self.same_checks.set(self.same_checks.get() + 1);
            left == right
        }
    }

    /// Regression: the frozen-ocean loop used to read every cell whose air
    /// branch failed a second time for the water branch. Each cell must be
    /// read exactly once, with the fill result and random-draw order of the
    /// two-branch test unchanged. It also pins the fractional-top boundary:
    /// comparing against `top as i32` instead of `top` skipped the cell at
    /// `floor(top)` and its random draw, and the height-first branch order:
    /// cells that cannot fill at their height must not pay the `is_air` /
    /// `same_block` registry lookups.
    #[test]
    fn frozen_ocean_reads_each_cell_once() {
        // Const 0.5 noise at sea level 63: amplitude 4.125, height
        // 20.41875, so top = 83.41875 and the scan runs y = 84 down to 60.
        // Snow height is 63 + 18 + 0 = 81.
        // Draws: y=84 stone draws nothing; y=83 air is below the fractional
        // top, draws 0.0 and fails without a water draw; y=82..=63 air and
        // y=62..=60 water each draw 0.5 and fill — y=82 with snow (above
        // the snow height, within the snow limit), the rest packed ice.
        let mut script = VecDeque::from([0.0]);
        script.extend(std::iter::repeat_n(0.5, 23));
        let script = Rc::new(RefCell::new(script));
        let noise: Arc<dyn Noise> = Arc::new(ConstNoise(0.5));
        let extensions = MaterialExtensions::new(
            ScriptedFactory(Rc::clone(&script)),
            ExtensionBlocks {
                default: STONE,
                water: WATER,
                packed_ice: PACKED_ICE,
                snow: SNOW,
            },
            ExtensionNoises {
                badlands_surface: Arc::clone(&noise),
                badlands_pillar: Arc::clone(&noise),
                badlands_roof: Arc::clone(&noise),
                iceberg_surface: Arc::clone(&noise),
                iceberg_pillar: Arc::clone(&noise),
                iceberg_roof: Arc::clone(&noise),
            },
            63,
        );
        let mut column = CountingColumn::default();
        extensions
            .frozen_ocean_with_melt(&mut column, [0, 0], 84, 60, |_, _| Ok(false))
            .unwrap();
        assert_eq!(column.reads, (60..=84).rev().collect::<Vec<_>>());
        let mut expected_writes = vec![(82, SNOW)];
        expected_writes.extend((60..=81).rev().map(|y| (y, PACKED_ICE)));
        assert_eq!(column.writes, expected_writes);
        assert!(script.borrow().is_empty(), "every scripted draw consumed");
        // Height-first checks: y=84 sits above the fractional top and sea
        // level, so it pays neither lookup; y=83 fails its air draw above
        // sea level, so it pays no water lookup either; filled air cells
        // short-circuit before the water branch. Only y=83..=60 check air
        // (24) and only the water cells y=62..=60 check same-block (3).
        // The lookup-first order paid 25 and 5 for the same writes/draws.
        assert_eq!(column.air_checks.get(), 24);
        assert_eq!(column.same_checks.get(), 3);
    }

    #[derive(Default)]
    struct BadlandsColumn {
        reads: Vec<i32>,
        writes: Vec<(i32, BlockStateId)>,
        air_checks: Cell<usize>,
        same_checks: Cell<usize>,
    }
    impl MaterialColumn for BadlandsColumn {
        type Error = Infallible;
        fn block(&mut self, y: i32) -> Result<BlockStateId, Self::Error> {
            self.reads.push(y);
            Ok(match y {
                100 => STONE,
                98 => TERRACOTTA,
                _ => AIR,
            })
        }
        fn set_block(&mut self, y: i32, state: BlockStateId) -> Result<(), Self::Error> {
            self.writes.push((y, state));
            Ok(())
        }
        fn is_air(&self, state: BlockStateId) -> bool {
            self.air_checks.set(self.air_checks.get() + 1);
            state == AIR
        }
        fn same_block(&self, left: BlockStateId, right: BlockStateId) -> bool {
            self.same_checks.set(self.same_checks.get() + 1);
            left == right
        }
    }

    fn badlands_extensions(default: BlockStateId) -> MaterialExtensions<ScriptedFactory> {
        let noise: Arc<dyn Noise> = Arc::new(ConstNoise(0.5));
        MaterialExtensions::new(
            ScriptedFactory(Rc::new(RefCell::new(VecDeque::new()))),
            ExtensionBlocks {
                default,
                water: WATER,
                packed_ice: PACKED_ICE,
                snow: SNOW,
            },
            ExtensionNoises {
                badlands_surface: Arc::clone(&noise),
                badlands_pillar: Arc::clone(&noise),
                badlands_roof: Arc::clone(&noise),
                iceberg_surface: Arc::clone(&noise),
                iceberg_pillar: Arc::clone(&noise),
                iceberg_roof: Arc::clone(&noise),
            },
            63,
        )
    }

    /// Regression: the eroded-badlands fill pass used to re-read the
    /// leading air cells (and first non-air cell) the scan had just read.
    /// Each scanned cell must now be read exactly once, with the same
    /// top-down writes. Const 0.5 noise gives amplitude 4.125 and
    /// top = floor(64 + 42.5390625) = 106; the column is air down to
    /// stone at 100, air at 99, default terracotta at 98.
    #[test]
    fn eroded_badlands_fill_does_not_reread_scanned_cells() {
        let extensions = badlands_extensions(TERRACOTTA);
        let mut column = BadlandsColumn::default();
        extensions
            .eroded_badlands(&mut column, 0, 0, 90, 90)
            .unwrap();
        assert_eq!(column.reads, (98..=106).rev().collect::<Vec<_>>());
        assert_eq!(
            column.writes,
            (101..=106)
                .rev()
                .map(|y| (y, TERRACOTTA))
                .collect::<Vec<_>>()
        );
        // Leading air cells (106..=101) pay no `same_block` lookup: the
        // non-air default/water are ruled out by the two upfront `is_air`
        // checks. Only stone at 100, the air cell at 99 below it (no
        // longer proven air to the scan), and terracotta at 98 check
        // same-block (2 + 2 + 1). The old order paid 17 same-block and
        // 7 air checks for the same reads/writes; now 5 and 9.
        assert_eq!(column.same_checks.get(), 5);
        assert_eq!(column.air_checks.get(), 9);

        // Degenerate default-is-air still scans below the break cell:
        // the first scan stops at 106, the fill then reads on to min_y.
        let extensions = badlands_extensions(AIR);
        let mut column = BadlandsColumn::default();
        extensions
            .eroded_badlands(&mut column, 0, 0, 90, 104)
            .unwrap();
        assert_eq!(column.reads, vec![106, 106, 105, 104]);
        assert_eq!(
            column.writes,
            (104..=106).rev().map(|y| (y, AIR)).collect::<Vec<_>>()
        );
        // The air default is not skipped: its `same_block` check still
        // breaks the scan at 106 (1 same-block check; 2 upfront plus
        // 1 scan plus 3 fill air checks).
        assert_eq!(column.same_checks.get(), 1);
        assert_eq!(column.air_checks.get(), 6);
    }

    /// Regression: with `minimum_surface_y == i32::MIN` the frozen-ocean
    /// loop used to `wrapping_sub` past the floor to `i32::MAX` and
    /// rescan from the top until the iteration budget returned
    /// `IterationLimit`. The scan must stop at the floor and succeed.
    /// Const 0.5 noise at sea level `i32::MIN` gives height 20.41875, so
    /// top is `i32::MIN + 20.41875`, the scan runs `i32::MIN + 22` down
    /// to `i32::MIN`, and the air cells at `i32::MIN + 20` and below
    /// draw and fill (snow above the `i32::MIN + 18` snow height, then
    /// packed ice). No cell is below sea level, so the water branch and
    /// its `same_block` lookup never run.
    #[test]
    fn frozen_ocean_stops_at_i32_min_floor() {
        let script = Rc::new(RefCell::new(VecDeque::from([0.5; 21])));
        let noise: Arc<dyn Noise> = Arc::new(ConstNoise(0.5));
        let extensions = MaterialExtensions::new(
            ScriptedFactory(Rc::clone(&script)),
            ExtensionBlocks {
                default: STONE,
                water: WATER,
                packed_ice: PACKED_ICE,
                snow: SNOW,
            },
            ExtensionNoises {
                badlands_surface: Arc::clone(&noise),
                badlands_pillar: Arc::clone(&noise),
                badlands_roof: Arc::clone(&noise),
                iceberg_surface: Arc::clone(&noise),
                iceberg_pillar: Arc::clone(&noise),
                iceberg_roof: Arc::clone(&noise),
            },
            i32::MIN,
        );
        let mut column = CountingColumn::default();
        extensions
            .frozen_ocean_with_melt(
                &mut column,
                [0, 0],
                i32::MIN + 22,
                i32::MIN,
                |_, _| Ok(false),
            )
            .unwrap();
        assert_eq!(
            column.reads,
            (i32::MIN..=i32::MIN + 22).rev().collect::<Vec<_>>()
        );
        let mut expected_writes = vec![(i32::MIN + 20, SNOW), (i32::MIN + 19, SNOW)];
        expected_writes.extend((i32::MIN..=i32::MIN + 18).rev().map(|y| (y, PACKED_ICE)));
        assert_eq!(column.writes, expected_writes);
        assert!(script.borrow().is_empty(), "every scripted draw consumed");
        assert_eq!(column.air_checks.get(), 21);
        assert_eq!(column.same_checks.get(), 0);
    }

    /// Regression: the amplitude/height gates were written as inverted
    /// early returns (`amplitude <= 0.0`, `height <= 2.0`), so a NaN noise
    /// sample slipped through every comparison. Eroded badlands then cast
    /// the NaN top to `0` and filled a spurious pillar down from `y = 0`;
    /// frozen ocean scanned the whole column (and could exhaust the
    /// iteration budget) while filling nothing. Vanilla's positive gates
    /// (`amplitude > 0`, `height > 2`) reject NaN, so both extensions
    /// must now return without reading or writing a single cell.
    #[test]
    fn nan_noise_samples_fill_nothing() {
        let make = |surface: f32, pillar: f32, roof: f32| {
            let surface: Arc<dyn Noise> = Arc::new(ConstNoise(surface));
            let pillar: Arc<dyn Noise> = Arc::new(ConstNoise(pillar));
            let roof: Arc<dyn Noise> = Arc::new(ConstNoise(roof));
            MaterialExtensions::new(
                ScriptedFactory(Rc::new(RefCell::new(VecDeque::new()))),
                ExtensionBlocks {
                    default: TERRACOTTA,
                    water: WATER,
                    packed_ice: PACKED_ICE,
                    snow: SNOW,
                },
                ExtensionNoises {
                    badlands_surface: Arc::clone(&surface),
                    badlands_pillar: Arc::clone(&pillar),
                    badlands_roof: Arc::clone(&roof),
                    iceberg_surface: surface,
                    iceberg_pillar: pillar,
                    iceberg_roof: roof,
                },
                63,
            )
        };

        // NaN amplitude, and finite amplitude with a NaN roof (which made
        // the top NaN): neither may scan or fill below `y = 0`.
        for extensions in [make(f32::NAN, f32::NAN, f32::NAN), make(0.5, 0.5, f32::NAN)] {
            let mut column = BadlandsColumn::default();
            extensions
                .eroded_badlands(&mut column, 0, 0, -10, -20)
                .unwrap();
            assert!(column.reads.is_empty(), "reads: {:?}", column.reads);
            assert!(column.writes.is_empty(), "writes: {:?}", column.writes);
        }

        // NaN amplitude returns before the melt lookup; a NaN roof makes
        // the height NaN and returns after it. Neither scans the column.
        let melt_called = Cell::new(false);
        let mut column = CountingColumn::default();
        make(f32::NAN, f32::NAN, f32::NAN)
            .frozen_ocean_with_melt(&mut column, [0, 0], 84, 60, |_, _| {
                melt_called.set(true);
                Ok(false)
            })
            .unwrap();
        assert!(!melt_called.get());
        assert!(column.reads.is_empty(), "reads: {:?}", column.reads);
        assert!(column.writes.is_empty(), "writes: {:?}", column.writes);

        let mut column = CountingColumn::default();
        make(0.5, 0.5, f32::NAN)
            .frozen_ocean_with_melt(&mut column, [0, 0], 84, 60, |_, _| Ok(false))
            .unwrap();
        assert!(column.reads.is_empty(), "reads: {:?}", column.reads);
        assert!(column.writes.is_empty(), "writes: {:?}", column.writes);
    }
}
