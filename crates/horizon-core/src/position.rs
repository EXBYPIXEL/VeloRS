//! Integer coordinates and vanilla's packed position formats.
//!
//! Horizon copy, harmonized to Bedrock only where a format crosses to
//! Bedrock: the packed longs (`BlockPos`/`SectionPos`/`ChunkPos::pack`),
//! `section_index` (Java paletted-container order) and
//! `pack_offset_coordinates` (Java post-processing marks) are internal
//! Horizon/Java formats, not Bedrock wire encodings, and must not be
//! sent to a Bedrock client as-is. `section_relative` (X<<8|Z<<4|Y)
//! coincides with the Bedrock subchunk block index, but no production
//! caller uses it yet, so it is gated out of production below.
//! `section_index` and `ChunkPos::is_within_distance` are *not*
//! gated: both have production callers outside this crate
//! (horizon-world chunk/bulk-section palette reads, and
//! horizon-client-lib ticket levels respectively). A 2026-12-18
//! revision gated both `pub(crate)` on a mistaken no-caller grep,
//! which broke those production callers; do not re-gate either
//! without grepping `crates/` + `src/` for the method name.
//!
//! Honest caller state (grep of `src/` + `crates/`, 2026-12-17):
//! production callers outside this crate use `new`, `offset`, `at_y`,
//! `pack`/`unpack` (BlockPos), `section`, `chunk`, `section_index`,
//! `pack_offset_coordinates`, `dist_manhattan`, `center`,
//! `bottom_center`, `java_hash_code` (BlockPos),
//! `SectionPos::containing`/`pack` (bulk-section cache key)/
//! `min_block_x`/`min_block_z`, and
//! `ChunkPos::region`/`region_local`/`is_within_distance`.
//! Every other method here had no caller outside this crate and is
//! `pub(crate)`, so a future external caller is a compile error until
//! it is deliberately re-promoted with a real production use. The
//! subset with no non-test caller anywhere (only this module's tests
//! and each other) is additionally gated
//! `cfg(any(test, feature = "test-support"))`, so production builds
//! carry no dead-code warnings for the unwired Horizon surface;
//! wiring one into production means removing its gate with the
//! caller, in the integrator's change.
//! `BlockPos::ZERO` had no production caller naming it (only tests
//! and origin placeholders in production adapters, which now spell
//! the identical value `BlockPos::default()`), so it is demoted
//! below: public only under `test`/`test-support`, `pub(crate)` in
//! production. The
//! `BlockBoxIter`/`BlockIterationTooLarge` re-export below has no
//! external caller naming either type (only intra-crate
//! `geometry::sweep` calls the `between_*` constructors in
//! `position/iter.rs`), so the re-export and all four `between_*`
//! constructors are demoted together to `pub(crate)`
//! (compile-enforced; re-promote only with a real production use).
//! `SectionPos::new` likewise has no production caller outside
//! this crate (the one vendored horizon-world caller spells the
//! identical value with the public fields), so it is public only
//! under `test`/`test-support` and `pub(crate)` in production.
//! `ChunkPos::pack` has no production caller *outside this crate*
//! (its external uses were vendored horizon-world blending/aquifer
//! map keys and a `/forceload` sort key, now gated/rewired), so it
//! is public only under `test`/`test-support` and `pub(crate)` in
//! production. It does have an intra-crate production caller:
//! `ticks` keys its per-chunk tick queues by `pack` and decodes
//! them with `ChunkPos::unpack`, so the production arm must stay
//! ungated `pub(crate)` — gating it to `test`/`test-support` like
//! the unwired surface below would break chunk ticking. `ChunkPos::region`/`region_local` are
//! Java Anvil 32x32 region-file coordinates, internal carrier use
//! only: Bedrock LevelDB has no region files, and `ChunkPos::pack`
//! (x low, z high) is at most the coordinate prefix of a Bedrock
//! chunk key, never a complete key (no dimension/record suffix).
//! This module is not yet the single owner in practice: local
//! duplicates remain outside it (e.g. `div_euclid(16)`/`>> 4`/`<< 4`
//! chunk scaling and `+ 0.5` centres in `src/`), which only their
//! owning lanes/integrator can delete. The tuple/array position
//! aliases in `src/packets.rs`, `src/villager.rs` and
//! `src/structures.rs` (`BlockPos3`) are gated `pub(crate)` (no
//! longer public surface), and `src/block_tick.rs` still exposes a
//! public tuple alias `Pos`, all parallel spellings inside the
//! root crate;
//! deleting them is integrator rewiring onto this module, not done
//! here. The dimension-tagged `containers::BlockPos` wrapper already
//! delegates to this `BlockPos` and is boundary state, not a duplicate.
mod iter;
// Nameable return/error types of the `pub(crate)` `between_*`
// constructors; no caller names either type yet (geometry::sweep
// uses inference), so without this the re-export itself warns.
#[allow(unused_imports)]
pub(crate) use iter::{BlockBoxIter, BlockIterationTooLarge};

use crate::geometry::Vec3;
#[cfg(any(test, feature = "test-support"))]
use crate::geometry::{Axis, Direction};

/// Visibility alias, single-sourced: an item with no production caller
/// outside this crate is `pub` only under `test`/`test-support` (so
/// tests and test-support consumers keep the vanilla name) and
/// `pub(crate)` in production (so a new external caller is a compile
/// error until deliberately re-promoted with a real production use).
/// Writing both cfg copies by hand let their bodies drift; each item
/// below is spelled once and expanded to the pair.
macro_rules! test_public {
    ($(#[$meta:meta])* const $name:ident: $ty:ty = $value:expr;) => {
        $(#[$meta])*
        #[cfg(any(test, feature = "test-support"))]
        pub const $name: $ty = $value;
        $(#[$meta])*
        #[cfg(not(any(test, feature = "test-support")))]
        pub(crate) const $name: $ty = $value;
    };
    ($(#[$meta:meta])* const fn $name:ident($self_:tt) -> $ret:ty $body:block) => {
        $(#[$meta])*
        #[cfg(any(test, feature = "test-support"))]
        #[inline]
        pub const fn $name($self_) -> $ret $body
        $(#[$meta])*
        #[cfg(not(any(test, feature = "test-support")))]
        #[inline]
        pub(crate) const fn $name($self_) -> $ret $body
    };
    ($(#[$meta:meta])* const fn $name:ident($($arg:ident: $arg_ty:ty),* $(,)?)
        -> $ret:ty $body:block) => {
        $(#[$meta])*
        #[cfg(any(test, feature = "test-support"))]
        #[inline]
        pub const fn $name($($arg: $arg_ty),*) -> $ret $body
        $(#[$meta])*
        #[cfg(not(any(test, feature = "test-support")))]
        #[inline]
        pub(crate) const fn $name($($arg: $arg_ty),*) -> $ret $body
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    test_public! {
        /// Vanilla `BlockPos.ZERO`. No production caller names it: the
        /// origin placeholders in production adapters spell the identical
        /// value `BlockPos::default()`, so this is public only under
        /// `test`/`test-support` and `pub(crate)` in production
        /// (compile-enforced; re-promote only with a real production use).
        /// The production arm is unused inside this crate too, hence
        /// the `allow(dead_code)` scoped to exactly that arm.
        #[cfg_attr(not(any(test, feature = "test-support")), allow(dead_code))]
        const ZERO: Self = Self::new(0, 0, 0);
    }

    #[inline]
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    /// Vanilla `Vec3i.get(Direction.Axis)`: the component on `axis`
    /// (`Axis.choose(x, y, z)`), so axis-indexed callers do not re-match
    /// X/Y/Z locally and drift from the axis order.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn get(self, axis: Axis) -> i32 {
        match axis {
            Axis::X => self.x,
            Axis::Y => self.y,
            Axis::Z => self.z,
        }
    }

    /// Values outside the signed 26/12/26-bit ranges are truncated as in vanilla.
    /// Spelled sign-extend-then-shift, not mask-then-shift: the `x`
    /// mask is redundant (shifting the sign-extended value left 38
    /// drops every bit above the low 26 out of the word), and
    /// masking `z` after its shift lets aarch64 emit one `bfi`
    /// bitfield insert for the whole `z` field instead of
    /// and/shift/or -- one instruction fewer on the phone build,
    /// identical codegen on x86_64, where the compiler already
    /// dropped the `x` mask (both checked in emitted asm). The
    /// equivalence test below pins this against the masked form
    /// at the field boundaries and the `i32` extremes, so the
    /// truncation/aliasing semantics cannot drift with the spelling.
    #[inline]
    pub const fn pack(self) -> i64 {
        ((self.x as i64) << 38)
            | (((self.z as i64) << 12) & 0x3ff_ffff_000)
            | ((self.y as i64) & 0xfff)
    }

    #[inline]
    pub const fn unpack(value: i64) -> Self {
        Self::new(
            (value >> 38) as i32,
            (value << 52 >> 52) as i32,
            (value << 26 >> 38) as i32,
        )
    }

    #[inline]
    pub const fn offset(self, dx: i32, dy: i32, dz: i32) -> Self {
        Self::new(
            self.x.wrapping_add(dx),
            self.y.wrapping_add(dy),
            self.z.wrapping_add(dz),
        )
    }

    /// Vanilla `BlockPos.offset(Vec3i)`: component-wise wrapping add.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn offset_pos(self, other: Self) -> Self {
        self.offset(other.x, other.y, other.z)
    }

    /// Vanilla `BlockPos.atY(int)`: same column, height replaced. Single
    /// owner of the column-preserving height swap; heightmap/precipitation
    /// scans must not rebuild `BlockPos::new(pos.x, y, pos.z)` by hand.
    #[inline]
    pub const fn at_y(self, y: i32) -> Self {
        Self::new(self.x, y, self.z)
    }

    /// Vanilla `BlockPos.relative(Direction.Axis, int)`: `steps` along
    /// one axis only (negative steps go the opposite way), wrapping.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn relative_axis(self, axis: Axis, steps: i32) -> Self {
        match axis {
            Axis::X => self.offset(steps, 0, 0),
            Axis::Y => self.offset(0, steps, 0),
            Axis::Z => self.offset(0, 0, steps),
        }
    }

    /// Vanilla `BlockPos.relative(Direction)`: one step along the face
    /// normal. Single owner of the normal-to-offset step; placement,
    /// piston, fluid and neighbour code must not unpack `normal()` and
    /// re-add it by hand.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn relative(self, direction: Direction) -> Self {
        let [dx, dy, dz] = direction.normal();
        self.offset(dx, dy, dz)
    }

    /// Vanilla `BlockPos.relative(Direction, int)`: `n` steps, with the
    /// Java `int` multiply/add wrapping (a negative `n` steps backwards).
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn relative_steps(self, direction: Direction, steps: i32) -> Self {
        let [dx, dy, dz] = direction.normal();
        self.offset(
            dx.wrapping_mul(steps),
            dy.wrapping_mul(steps),
            dz.wrapping_mul(steps),
        )
    }

    /// Vanilla `above()` / `below()` / `north()` / `south()` / `east()` /
    /// `west()`, each delegating to `relative` so the axis signs
    /// (north is `-Z`, east is `+X`) have exactly one definition.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn above(self) -> Self {
        self.relative(Direction::Up)
    }
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn below(self) -> Self {
        self.relative(Direction::Down)
    }
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn north(self) -> Self {
        self.relative(Direction::North)
    }
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn south(self) -> Self {
        self.relative(Direction::South)
    }
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn east(self) -> Self {
        self.relative(Direction::East)
    }
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn west(self) -> Self {
        self.relative(Direction::West)
    }

    /// Vanilla `above(int)` and siblings.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn above_steps(self, steps: i32) -> Self {
        self.relative_steps(Direction::Up, steps)
    }
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn below_steps(self, steps: i32) -> Self {
        self.relative_steps(Direction::Down, steps)
    }
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn north_steps(self, steps: i32) -> Self {
        self.relative_steps(Direction::North, steps)
    }
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn south_steps(self, steps: i32) -> Self {
        self.relative_steps(Direction::South, steps)
    }
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn east_steps(self, steps: i32) -> Self {
        self.relative_steps(Direction::East, steps)
    }
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn west_steps(self, steps: i32) -> Self {
        self.relative_steps(Direction::West, steps)
    }

    /// Vanilla `Vec3i.subtract(Vec3i)`, wrapping as Java `int` does.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn subtract(self, other: Self) -> Self {
        Self::new(
            self.x.wrapping_sub(other.x),
            self.y.wrapping_sub(other.y),
            self.z.wrapping_sub(other.z),
        )
    }

    /// Vanilla `Vec3i.multiply(int)`, wrapping.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn multiply(self, scale: i32) -> Self {
        Self::new(
            self.x.wrapping_mul(scale),
            self.y.wrapping_mul(scale),
            self.z.wrapping_mul(scale),
        )
    }

    /// Vanilla `Vec3i.cross(Vec3i)`, wrapping multiply/subtract.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn cross(self, other: Self) -> Self {
        Self::new(
            self.y
                .wrapping_mul(other.z)
                .wrapping_sub(self.z.wrapping_mul(other.y)),
            self.z
                .wrapping_mul(other.x)
                .wrapping_sub(self.x.wrapping_mul(other.z)),
            self.x
                .wrapping_mul(other.y)
                .wrapping_sub(self.y.wrapping_mul(other.x)),
        )
    }

    /// Vanilla `Vec3i.distSqr(Vec3i)`: `distSqr(other, true)`, so the
    /// `+ 0.5` centre shift applies to `self` only, never to `other`.
    /// This is centre-of-self to corner-of-other, not the plain
    /// component difference: it is asymmetric
    /// (`a.dist_sqr(b) != b.dist_sqr(a)`) and `a.dist_sqr(a) == 0.75`.
    /// Each coordinate widens to `double` before subtracting (no Java
    /// `int` subtraction, so no wrapping at the extremes), summed X,
    /// then Y, then Z; delegating to `dist_to_center_sqr` keeps that
    /// centre formula single-owned. Mob pathing's guarded variant
    /// (symmetric centre-to-centre) must therefore not be spelled
    /// `dist_sqr` in a trait: this inherent method shadows a
    /// same-named trait method at every call site, silently replacing
    /// the guard with the asymmetric vanilla form. The mob traits
    /// spell it `dist_sqr_guarded`.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn dist_sqr(self, other: Self) -> f64 {
        self.dist_to_center_sqr(Vec3::new(
            other.x as f64,
            other.y as f64,
            other.z as f64,
        ))
    }

    /// Vanilla `Vec3i.closerThan(Vec3i, double)`: strictly inside.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn closer_than(self, other: Self, distance: f64) -> bool {
        self.dist_sqr(other) < distance * distance
    }

    /// Vanilla `Vec3i.distManhattan(Vec3i)`: each component difference is
    /// a wrapping Java `int` subtraction, `Math.abs` of it (so
    /// `i32::MIN` stays negative), widened to `float`, summed X+Y+Z in
    /// `f32`, then truncated to `int`. The float accumulation is
    /// observable above 2^24 and must not be "fixed" to integer math.
    /// Live production callers: sculk spread checks and, through the
    /// `[i32; 3]` adapter in tree_blocks, tree/sculk/vegetation worldgen.
    /// (Mob pathing's saturating variant is a deliberate guard, not this
    /// function.)
    #[inline]
    pub const fn dist_manhattan(self, other: Self) -> i32 {
        let dx = self.x.wrapping_sub(other.x).wrapping_abs();
        let dy = self.y.wrapping_sub(other.y).wrapping_abs();
        let dz = self.z.wrapping_sub(other.z).wrapping_abs();
        // Fast path, bit-identical to the float form below: when the
        // term sum is at most 2^24, every term and every partial sum
        // is an integer in `0..=2^24`, hence exactly representable
        // in `f32`, so the float additions and the truncation are
        // all exact and the integer sum is the same value -- without
        // three int->float conversions and a float->int conversion
        // on the nearby-position checks sculk and tree worldgen
        // actually make. The sum is taken in `u64` so it cannot wrap
        // back under the bound (three near-`i32::MAX` terms wrap a
        // `u32` sum to a small value), and the one negative term
        // `wrapping_abs` can produce, `i32::MIN`, reads as 2^31 here
        // and falls through to the float form, so the observable
        // float rounding above 2^24 is unchanged. (The previous
        // `(dx | dy | dz) <= 5_592_405` guard was stricter than this
        // exactness condition: a single-axis distance of, say,
        // 10_000_000, or uneven terms summing under 2^24, took the
        // float path for no observable difference.)
        // The widening is spelled with `as` casts, not `From`,
        // here and in the centre/distance functions below: `From`
        // is not const-stable, so the `From` spelling kept this
        // whole surface out of const contexts (constant positions
        // in tables/statics paid a runtime call the constructors
        // above already avoid). The casts are the identical
        // widening -- same values, identical emitted asm on
        // x86_64 and aarch64 -- so only const-evaluability moves.
        let sum = (dx as u32 as u64) + (dy as u32 as u64) + (dz as u32 as u64);
        if sum <= 16_777_216 {
            return sum as i32;
        }
        (dx as f32 + dy as f32 + dz as f32) as i32
    }

    /// Vanilla `BlockPos.distToCenterSqr(Vec3)`: squared distance from the
    /// block centre (`+ 0.5` on every axis) to `point`.
    /// No production caller anywhere (grep of `crates/` + `src/` +
    /// `tests/` + `examples/`, 2026-12-18: the only mentions outside
    /// this file are comments in horizon-world `ground_support`,
    /// which deliberately re-derives the split summation instead of
    /// calling this), so like its only callers `dist_sqr` /
    /// `closer_to_center_than` it is gated to `test`/`test-support`;
    /// the header above previously listed it as a production caller,
    /// which was stale. Re-promote to `pub` only with a real
    /// production use, in the integrator's change.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn dist_to_center_sqr(self, point: Vec3) -> f64 {
        let dx = self.x as f64 + 0.5 - point.x;
        let dy = self.y as f64 + 0.5 - point.y;
        let dz = self.z as f64 + 0.5 - point.z;
        dx * dx + dy * dy + dz * dz
    }

    /// Vanilla `BlockPos.closerToCenterThan(Vec3, double)`.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn closer_to_center_than(self, point: Vec3, distance: f64) -> bool {
        self.dist_to_center_sqr(point) < distance * distance
    }

    /// Vanilla `BlockPos.center()` (`Vec3.atCenterOf`).
    #[inline]
    pub const fn center(self) -> Vec3 {
        Vec3::new(
            self.x as f64 + 0.5,
            self.y as f64 + 0.5,
            self.z as f64 + 0.5,
        )
    }

    /// Vanilla `BlockPos.bottomCenter()` (`Vec3.atBottomCenterOf`): the
    /// centre of the bottom face, Y unshifted.
    #[inline]
    pub const fn bottom_center(self) -> Vec3 {
        Vec3::new(
            self.x as f64 + 0.5,
            self.y as f64,
            self.z as f64 + 0.5,
        )
    }

    #[inline]
    pub const fn section(self) -> SectionPos {
        SectionPos::new(
            SectionPos::block_to_section_coord(self.x),
            SectionPos::block_to_section_coord(self.y),
            SectionPos::block_to_section_coord(self.z),
        )
    }

    #[inline]
    pub const fn chunk(self) -> ChunkPos {
        ChunkPos::new(
            SectionPos::block_to_section_coord(self.x),
            SectionPos::block_to_section_coord(self.z),
        )
    }

    /// Java section-relative short (X in bits 8..11, Z in 4..7, Y in
    /// 0..3); the same bit order as the Bedrock subchunk block index,
    /// but no production caller uses this yet (crate-private).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn section_relative(self) -> u16 {
        (((self.x & 15) << 8) | ((self.z & 15) << 4) | (self.y & 15)) as u16
    }

    /// Java paletted-container index (Y<<8|Z<<4|X). This is *not* the
    /// Bedrock subchunk order (X<<8|Z<<4|Y, see `section_relative`):
    /// serializing a Bedrock subchunk with this index transposes
    /// every block. Production callers outside this crate:
    /// horizon-world chunk palette reads/writes and bulk-section
    /// block reads, so this stays `pub` and ungated (unlike
    /// `section_relative`, which has no production caller).
    #[inline]
    pub const fn section_index(self) -> usize {
        (((self.y & 15) << 8) | ((self.z & 15) << 4) | (self.x & 15)) as usize
    }

    /// Vanilla `ProtoChunk.packOffsetCoordinates(x, y, z)`: the
    /// post-processing / to-be-ticked short, X in bits 0..3, Y in 4..7,
    /// Z in 8..11. This is *not* `section_relative` (the section-update
    /// packet short, X in 8..11, Z in 4..7, Y in 0..3): the two vanilla
    /// formats transpose every axis, so packing a post-processing mark
    /// with the packet layout schedules the fluid/tick update at a
    /// transposed position. Single owner of this layout; worldgen
    /// post-processing marks must not re-derive the shifts locally.
    /// Inverse: `SectionPos::unpack_offset_coordinates`.
    #[inline]
    pub const fn pack_offset_coordinates(self) -> u16 {
        ((self.x & 15) | ((self.y & 15) << 4) | ((self.z & 15) << 8)) as u16
    }

    /// Vanilla `Vec3i.hashCode`: `(y + z * 31) * 31 + x`, wrapping as in
    /// Java. This decides `java.util.HashSet<BlockPos>` bucket/iteration
    /// order (redstone, POI sections, tree placement), so it must not be
    /// re-derived locally; the Rust `Hash` below is a different function.
    #[inline]
    pub const fn java_hash_code(self) -> i32 {
        self.y
            .wrapping_add(self.z.wrapping_mul(31))
            .wrapping_mul(31)
            .wrapping_add(self.x)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SectionPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl SectionPos {
    test_public! {
        /// No production caller outside this crate names this
        /// constructor, so it is public only under
        /// `test`/`test-support` and `pub(crate)` in production
        /// (compile-enforced; re-promote only with a real production use).
        const fn new(x: i32, y: i32, z: i32) -> Self {
            Self { x, y, z }
        }
    }

    /// Vanilla `SectionPos.of(Vec3)`: the section of the floored block.
    /// Delegates to `BlockPos::containing` so the Java floor rule
    /// (negatives floor, NaN is 0, extremes saturate) has one owner;
    /// re-deriving it here let the two containing rules drift apart.
    #[inline]
    pub fn containing(at: Vec3) -> Self {
        BlockPos::containing(at).section()
    }

    /// Vanilla `SectionPos.of(BlockPos)`.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn of_block(block: BlockPos) -> Self {
        block.section()
    }

    /// Vanilla `SectionPos.of(ChunkPos, int)`: section column of a chunk
    /// at section height `section_y`.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn of_chunk(chunk: ChunkPos, section_y: i32) -> Self {
        Self::new(chunk.x, section_y, chunk.z)
    }

    /// Vanilla `SectionPos.sectionRelative(int)`: block coordinate
    /// inside its section, `coord & 15` (floor semantics for negatives).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn section_relative_coord(coord: i32) -> i32 {
        coord & 15
    }

    /// Vanilla `SectionPos.blockToSectionCoord(int)`: `coord >> 4`.
    /// The arithmetic shift floors negative coordinates; integer `/ 16`
    /// truncates toward zero and is not this function. Single scalar
    /// owner of the block-to-section scale: `BlockPos::section` and
    /// `BlockPos::chunk` delegate here, and chunk/section lookups must
    /// not re-derive `>> 4` / `div_euclid(16)` locally.
    // `#[inline]` is load-bearing, not decoration: the pub wrappers
    // (`BlockPos::section`/`chunk`) are `#[inline]`, but without it
    // here their cross-crate inlined bodies still called this
    // helper once per axis instead of shifting in place.
    #[inline]
    pub(crate) const fn block_to_section_coord(coord: i32) -> i32 {
        coord >> 4
    }

    /// Vanilla `SectionPos.sectionToBlockCoord(int)`: `section << 4`,
    /// wrapping as Java `int` arithmetic does at the extremes. Single
    /// scalar owner of the section-to-block scale; `min_block_*` on
    /// both `SectionPos` and `ChunkPos` delegate here.
    // Same inline chain as `block_to_section_coord`: without it the
    // `#[inline]` pub `min_block_x`/`min_block_z` still called this
    // helper from other crates instead of shifting in place.
    #[inline]
    pub(crate) const fn section_to_block_coord(section_coord: i32) -> i32 {
        section_coord.wrapping_shl(4)
    }

    /// Vanilla `SectionPos.sectionToBlockCoord(int, int)`:
    /// `(section << 4) + offset`, both operations wrapping, `offset`
    /// unmasked exactly as vanilla leaves it.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn section_to_block_coord_with_offset(section_coord: i32, offset: i32) -> i32 {
        Self::section_to_block_coord(section_coord).wrapping_add(offset)
    }

    /// Vanilla `Vec3i.get(Direction.Axis)`, inherited by `SectionPos`.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn get(self, axis: Axis) -> i32 {
        BlockPos::new(self.x, self.y, self.z).get(axis)
    }

    /// Vanilla `Vec3i.distManhattan`, inherited by `SectionPos`.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn dist_manhattan(self, other: Self) -> i32 {
        BlockPos::new(self.x, self.y, self.z)
            .dist_manhattan(BlockPos::new(other.x, other.y, other.z))
    }

    /// Vanilla `SectionPos.asLong`: x in bits 42..63, z in 20..41, y in
    /// 0..19. Values outside the signed 22/20/22-bit ranges are
    /// truncated as in vanilla, so distinct sections a full field
    /// width apart (2^22 in x/z, 2^20 in y) pack to the same long:
    /// unlike `ChunkPos::pack`, this is *not* an injective key, and a
    /// cache/map keyed by it alone aliases those sections (the
    /// bulk-section caller preserves that vanilla aliasing on
    /// purpose; do not add another keyed caller assuming uniqueness).
    /// Same sign-extend-then-shift spelling as `BlockPos::pack`
    /// (the `x` mask is dropped by the shift itself, `z` is masked
    /// after shifting so aarch64 uses one `bfi` for its field;
    /// x86_64 codegen unchanged), pinned against the masked form
    /// by the same equivalence test.
    #[inline]
    pub const fn pack(self) -> i64 {
        ((self.x as i64) << 42)
            | (((self.z as i64) << 20) & 0x3f_ffff0_0000)
            | ((self.y as i64) & 0xf_ffff)
    }

    /// Inverse of `pack` (vanilla `SectionPos.of(long)`): each field
    /// sign-extends from its 22/20/22-bit width, so an out-of-range
    /// section does not round-trip through `pack` (see there).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn unpack(value: i64) -> Self {
        Self::new(
            (value >> 42) as i32,
            (value << 44 >> 44) as i32,
            (value << 22 >> 42) as i32,
        )
    }

    /// Vanilla `Vec3i.hashCode`, inherited by `SectionPos` as by `BlockPos`.
    // `#[inline]` is load-bearing, not decoration: the `JavaKey`
    // `java_hash` impl below is `#[inline]` and generic, so a
    // `JavaHashMap<SectionPos, _>` instantiated in another crate
    // inlines that body there; without it here the inlined body
    // still called this helper across the crate boundary (same
    // inline chain as `block_to_section_coord` above; `BlockPos`'s
    // own `java_hash_code` already carries it).
    #[inline]
    pub(crate) const fn java_hash_code(self) -> i32 {
        BlockPos::new(self.x, self.y, self.z).java_hash_code()
    }

    /// Vanilla `SectionPos.minBlockX/Y/Z`: the section origin block
    /// coordinate (`section << 4`), wrapping as Java int arithmetic
    /// does at the extremes. Single owner of the section-to-block
    /// scale; callers must not re-derive `<< 4` / `* 16` locally.
    #[inline]
    pub const fn min_block_x(self) -> i32 {
        SectionPos::section_to_block_coord(self.x)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn min_block_y(self) -> i32 {
        Self::section_to_block_coord(self.y)
    }

    #[inline]
    pub const fn min_block_z(self) -> i32 {
        SectionPos::section_to_block_coord(self.z)
    }

    /// Vanilla `SectionPos.maxBlockX/Y/Z`: the last block of the section,
    /// `min + 15`, wrapping with the same Java `int` arithmetic.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn max_block_x(self) -> i32 {
        self.min_block_x().wrapping_add(15)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn max_block_y(self) -> i32 {
        self.min_block_y().wrapping_add(15)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn max_block_z(self) -> i32 {
        self.min_block_z().wrapping_add(15)
    }

    /// The section origin as a block position (`minBlock*` on all axes).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn min_block_pos(self) -> BlockPos {
        BlockPos::new(self.min_block_x(), self.min_block_y(), self.min_block_z())
    }

    /// Vanilla `SectionPos.center()`: `minBlock + 8` on every axis (not
    /// `+ 7`/`+ 15`); the one owner of that offset.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn center(self) -> BlockPos {
        self.min_block_pos().offset(8, 8, 8)
    }

    /// Vanilla `SectionPos.chunk()`: the chunk column of this section.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn chunk(self) -> ChunkPos {
        ChunkPos::new(self.x, self.z)
    }

    /// Vanilla `SectionPos.offset(int, int, int)` in section units.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn offset(self, dx: i32, dy: i32, dz: i32) -> Self {
        Self::new(
            self.x.wrapping_add(dx),
            self.y.wrapping_add(dy),
            self.z.wrapping_add(dz),
        )
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn relative_to_block(self, relative: u16) -> BlockPos {
        // Inverse of `BlockPos::section_relative`, built on the shared
        // origin + `offset` owners instead of a second hand-rolled add.
        self.min_block_pos().offset(
            ((relative >> 8) & 15) as i32,
            (relative & 15) as i32,
            ((relative >> 4) & 15) as i32,
        )
    }

    /// Vanilla `ProtoChunk.unpackOffsetCoordinates(packed, sectionY,
    /// chunkPos)`, harmonized onto the section that owns the mark:
    /// X is bits 0..3, Y is 4..7, Z is 8..11 of the packed short, added
    /// to this section's origin. Inverse of
    /// `BlockPos::pack_offset_coordinates`; not interchangeable with
    /// `relative_to_block`, whose packet layout transposes the axes.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn unpack_offset_coordinates(self, packed: u16) -> BlockPos {
        self.min_block_pos().offset(
            (packed & 15) as i32,
            ((packed >> 4) & 15) as i32,
            ((packed >> 8) & 15) as i32,
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    #[inline]
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    test_public! {
        /// Vanilla `ChunkPos.toLong`: x in the low word, z in the high
        /// word. No production caller outside this crate (see module
        /// header), so public only under `test`/`test-support` and
        /// `pub(crate)` in production — but not gated away in
        /// production: `ticks` keys its per-chunk tick queues by this
        /// value, relying on it being injective over the full
        /// `i32` x/z pair (unlike the truncating `BlockPos::pack`).
        /// Re-promote to `pub` only with a real external production
        /// use, e.g. the generator flip.
        const fn pack(self) -> i64 {
            ((self.x as u32 as u64) | ((self.z as u32 as u64) << 32)) as i64
        }
    }

    /// Inverse of `pack` (vanilla `ChunkPos` long constructor):
    /// x is the low word, z the high word, both sign-extended.
    /// Production caller: `ticks` decodes its packed chunk keys
    /// (`can_tick` checks, `drain_dirty_chunks`, area key scan), so
    /// this must not be gated to `test`/`test-support`; it stays
    /// `pub(crate)` as no external crate names it.
    // `#[inline]` is load-bearing, not decoration: `ticks` decodes
    // its packed keys in drain/scan loops (one site even passes
    // this as the `map` function item), and without it the body is
    // not guaranteed available across codegen units, so each
    // decode stayed a call instead of the shift/truncate pair.
    #[inline]
    pub(crate) const fn unpack(value: i64) -> Self {
        Self::new(value as i32, (value >> 32) as i32)
    }

    #[inline]
    pub const fn region(self) -> Self {
        Self::new(self.x >> 5, self.z >> 5)
    }

    #[inline]
    pub const fn region_local(self) -> (u8, u8) {
        ((self.x & 31) as u8, (self.z & 31) as u8)
    }

    /// Vanilla `ChunkPos.getMinBlockX/Z`: `chunk << 4`, wrapping as Java
    /// `int` does. Single owner of the chunk-to-block scale; callers must
    /// not re-derive `chunk.x * 16` / `chunk.x << 4` locally (the two
    /// differ only in overflow behaviour the owner now fixes once).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn min_block_x(self) -> i32 {
        SectionPos::section_to_block_coord(self.x)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn min_block_z(self) -> i32 {
        SectionPos::section_to_block_coord(self.z)
    }

    /// Vanilla `ChunkPos.getMaxBlockX/Z`: `min + 15`, wrapping.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn max_block_x(self) -> i32 {
        self.min_block_x().wrapping_add(15)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn max_block_z(self) -> i32 {
        self.min_block_z().wrapping_add(15)
    }

    /// Vanilla `ChunkPos.getMiddleBlockX/Z`: `min + 8`, wrapping.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn middle_block_x(self) -> i32 {
        self.min_block_x().wrapping_add(8)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn middle_block_z(self) -> i32 {
        self.min_block_z().wrapping_add(8)
    }

    /// Vanilla `ChunkPos.getBlockAt(int, int, int)`: the block at chunk-
    /// local `x`/`z` (unmasked, as vanilla leaves them) and world `y`.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn block_at(self, x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos::new(
            self.min_block_x().wrapping_add(x),
            y,
            self.min_block_z().wrapping_add(z),
        )
    }

    /// Vanilla `ChunkPos.getWorldPosition()`: the chunk origin block at
    /// Y 0 (`getMinBlockX/Z`, wrapping).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn world_position(self) -> BlockPos {
        BlockPos::new(self.min_block_x(), 0, self.min_block_z())
    }

    /// Vanilla `ChunkPos.getMiddleBlockPosition(int)`: the middle block
    /// column (`min + 8` on X/Z) at world height `y`.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn middle_block_position(self, y: i32) -> BlockPos {
        BlockPos::new(self.middle_block_x(), y, self.middle_block_z())
    }

    /// Vanilla `ChunkPos.getChessboardDistance(ChunkPos)`: Chebyshev
    /// distance, `max(abs(dx), abs(dz))`, with Java `int` subtraction
    /// and `Math.abs` wrapping at the extremes (`abs(i32::MIN)` stays
    /// negative, so it never wins the max against a non-negative term).
    /// Ticket/decoration ring ordering must not re-derive
    /// `(x - cx).abs().max((z - cz).abs())` locally; that form panics
    /// on overflow in debug builds where vanilla wraps.
    /// No production caller: `is_within_distance` below spells the
    /// equivalent per-axis test, so a candidate already rejected on
    /// X skips the Z subtraction/abs and the max entirely. This
    /// vanilla name is therefore gated to `test`/`test-support`
    /// like the rest of the unwired surface, where the equivalence
    /// assertions in its test pin the two forms together; re-promote
    /// it (ungated, keeping `#[inline]`) only with a real production
    /// caller.
    #[cfg(any(test, feature = "test-support"))]
    #[inline]
    pub(crate) const fn chessboard_distance(self, other: Self) -> i32 {
        let dx = self.x.wrapping_sub(other.x).wrapping_abs();
        let dz = self.z.wrapping_sub(other.z).wrapping_abs();
        if dx >= dz { dx } else { dz }
    }

    /// Vanilla `ChunkPos.distanceSquared(ChunkPos)`: each component
    /// difference is a Java `int` subtraction first (wrapping at the
    /// extremes) and only then
    /// widens to `double` for the squares and sum. Squaring in `i32`
    /// instead overflowed inside the world border: a chunk 50,000
    /// columns away (800,000 blocks) squares past `i32::MAX`, so the
    /// result went negative and the Euclidean
    /// `isWithinDistance(double)` overload reported that far chunk
    /// as within any radius.
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn distance_squared(self, other: Self) -> f64 {
        let dx = self.x.wrapping_sub(other.x) as f64;
        let dz = self.z.wrapping_sub(other.z) as f64;
        dx * dx + dz * dz
    }

    /// Vanilla `ChunkPos.isWithinDistance(ChunkPos, int)`: the *square*
    /// (Chebyshev) test `abs(dx) <= distance && abs(dz) <= distance`,
    /// i.e. chessboard distance inside or on the radius — not the
    /// Euclidean circle of the `double` overload. The corner chunk
    /// `(r, r)` is within `r` (view-distance tickets are squares);
    /// spelling this through `distance_squared` dropped the corners.
    /// Spelled per-axis, not through `chessboard_distance`: its
    /// signed max is `<= distance` exactly when both per-axis
    /// wrapping-abs terms are, and the `&&` short-circuit skips the
    /// Z subtraction/abs and the max whenever X alone already
    /// rejects the candidate (ticket-ring scans test many chunks
    /// outside the square). Java `int` subtraction/`Math.abs`
    /// wrapping is spelled here with `wrapping_sub`/`wrapping_abs`,
    /// exactly as in `chessboard_distance`. A negative `distance`
    /// therefore covers nothing at ordinary coordinates, but not
    /// universally:
    /// when both axis differences are exactly `i32::MIN`, vanilla
    /// `Math.abs` leaves them negative and the test passes — callers
    /// must not rely on a negative radius as an empty-set guard for
    /// untrusted/extreme coordinates. Production caller outside
    /// this crate: horizon-client-lib ticket levels (player-loading
    /// and viewed-area rings), so this stays `pub` and ungated.
    #[inline]
    pub const fn is_within_distance(self, other: Self, distance: i32) -> bool {
        self.x.wrapping_sub(other.x).wrapping_abs() <= distance
            && self.z.wrapping_sub(other.z).wrapping_abs() <= distance
    }

    /// Vanilla `ChunkPos.isWithinDistance(ChunkPos, double)`: the
    /// Euclidean overload, `distanceSquared <= distance * distance`
    /// (non-strict, unlike `BlockPos::closer_than`'s strict `<`).
    #[inline]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn is_within_distance_f64(self, other: Self, distance: f64) -> bool {
        self.distance_squared(other) <= distance * distance
    }

    /// Vanilla `ChunkPos.hashCode` (not the `Vec3i` formula): two LCG
    /// mixes, the Z one pre-xored, xored together. This decides
    /// `java.util.HashSet<ChunkPos>` bucket/iteration order, so it must
    /// not be re-derived locally; the Rust `Hash` below differs.
    // `#[inline]` for the same reason as `SectionPos::java_hash_code`
    // above: the generic `#[inline]` `JavaKey::java_hash` body is
    // instantiated in the caller's crate, and without it here that
    // body still called this helper across the crate boundary.
    #[inline]
    pub(crate) const fn java_hash_code(self) -> i32 {
        let x = 1_664_525i32
            .wrapping_mul(self.x)
            .wrapping_add(1_013_904_223);
        let z = 1_664_525i32
            .wrapping_mul(self.z ^ -559_038_737)
            .wrapping_add(1_013_904_223);
        x ^ z
    }
}

// Hand-written `Hash`, not derived: these are hot map keys
// (`FxHashMap<BlockPos, _>` tick/block-entity queues,
// `FxHashSet<ChunkPos>` tick scans, aquifer `FxHashMap<ChunkPos, _>`),
// and the derive fed every field as its own hasher step -- three
// serial `FxHasher` steps (two multiplies each: the step product
// and its parallel fold) for a `BlockPos`, two for a `ChunkPos`, on
// every lookup. The full-width X/Z pair packs into one `u64` word
// (the injective `ChunkPos::pack` layout, never the truncating
// 26/12/26-bit `BlockPos::pack`), and Y is folded into that same
// word by a 21-bit shift-xor, so a `BlockPos`/`SectionPos` costs
// one hasher step plus that one shift -- no multiply at all before
// the step (the Fibonacci multiply-xor this replaced needed a
// 64-bit constant load and an `imul` on x86_64, checked in
// emitted asm, on every lookup; the shift is one immediate
// instruction there). The shift is
// chosen so the fold's exact collisions stay far from any volume
// a map holds together: a one-bit Y difference lands on bit 21+
// of the word, so cancelling it needs an X/Z difference in the
// high bits (2^21 blocks in X for the lowest Y bit, a 2048-block
// Y difference to cancel a neighbouring column), never a nearby
// position. The fold is still lossy in principle (96 coordinate
// bits into a 64-bit word), which is acceptable here and only
// here: this is the Rust map hash, `Eq` still decides identity,
// and a collision costs one bucket probe, never a wrong hit. What
// must not degrade is the spread over coordinates a map actually
// holds together, so the test below pins the exact fed word,
// pairwise-distinct hashes over a full section, over a
// 17x17-column by full-height volume at the origin and far from
// it, and the section's bucket spread under the production
// `FxHasher` (measured 2574 of 4096 buckets, against the
// multiply fold's 2582 and the two-step form's 2578, and no exact
// collision in a 128x128-column by 384-height grid, as with the
// multiply fold). Bucket and iteration order of Java maps is
// `java_hash_code`'s job (above);
// Rust hash values are not a stable format.
macro_rules! position_hash {
    ($ty:ty) => {
        impl std::hash::Hash for $ty {
            #[inline]
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                state.write_u64(
                    ((self.x as u32 as u64) | ((self.z as u32 as u64) << 32))
                        ^ ((self.y as u32 as u64) << 21),
                );
            }
        }
    };
}
position_hash!(BlockPos);
position_hash!(SectionPos);
impl std::hash::Hash for ChunkPos {
    #[inline]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write_u64(self.pack() as u64);
    }
}

// Vanilla ordering, not field order: `Vec3i.compareTo` (inherited by
// `BlockPos` and `SectionPos`) compares Y, then Z, then X, and
// `ChunkPos.compareTo` compares Z, then X. Derived `Ord` compared X first,
// so `BTreeMap<BlockPos, _>` iteration (e.g. villager POI records) and any
// sorted position list came out in a different order from vanilla.
// Java subtracts the components, which overflows at the i32 extremes and is
// not transitive there; `cmp` keeps the same order everywhere else while
// remaining a total order Rust sorting can rely on. All three types are
// likewise `Comparable`, so a `JavaHashMap<_, _>` tree bin orders exactly
// as vanilla's does with no per-caller wrapper key; only the axis order
// differs per type, so `PartialOrd`/`Ord`/`JavaKey` share one expansion.
// The comparison is spelled as an axis `if`-chain, not the
// `cmp(..).then_with(..)` chain it replaces: `then_with` materialized an
// `Ordering` per axis (setl/setg/sub/test on every level, including the
// equal-prefix path a `BTreeMap` search walks most), while the `if`-chain
// is one compare-and-branch per axis with a single shared
// setl/setg/sub tail for the first differing axis. Same order either
// way; the exhaustive equivalence test below pins that.
macro_rules! position_ord_java_key {
    ($ty:ty, [$($axis:ident),+ $(,)?]) => {
        impl PartialOrd for $ty {
            #[inline]
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for $ty {
            #[inline]
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                $(
                    if self.$axis != other.$axis {
                        return self.$axis.cmp(&other.$axis);
                    }
                )+
                std::cmp::Ordering::Equal
            }
        }
        impl crate::java_hash_map::JavaKey for $ty {
            #[inline]
            fn java_hash(&self) -> i32 {
                self.java_hash_code()
            }
            #[inline]
            fn comparable_compare(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
            #[inline]
            fn tie_break(&self, other: &Self) -> std::cmp::Ordering {
                // JavaKey contract: never Equal. Same class, so vanilla
                // falls to identity hashes (not reproducible); `cmp` is the
                // deterministic stand-in, and equal positions break to Less,
                // as equal identity hashes do.
                self.cmp(other).then(std::cmp::Ordering::Less)
            }
        }
    };
}
position_ord_java_key!(BlockPos, [y, z, x]);
position_ord_java_key!(SectionPos, [y, z, x]);
position_ord_java_key!(ChunkPos, [z, x]);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_boundaries_use_floor_division() {
        for (block, section, local) in [
            (-17, -2, 15),
            (-16, -1, 0),
            (-1, -1, 15),
            (0, 0, 0),
            (16, 1, 0),
        ] {
            let p = BlockPos::new(block, block, block);
            assert_eq!(p.section(), SectionPos::new(section, section, section));
            assert_eq!(p.section_relative(), local * 0x111);
            assert_eq!(p.section().relative_to_block(p.section_relative()), p);
        }
        assert_eq!(ChunkPos::new(-1, -33).region(), ChunkPos::new(-1, -2));
        assert_eq!(ChunkPos::new(-1, -33).region_local(), (31, 31));
    }

    #[test]
    fn section_containing_floors_like_block_containing() {
        use crate::geometry::Vec3;
        // Negative coordinates floor into the section below, never
        // truncate toward zero; exact section faces start the next one.
        assert_eq!(
            SectionPos::containing(Vec3::new(-0.5, 15.9, 16.0)),
            SectionPos::new(-1, 0, 1)
        );
        assert_eq!(
            SectionPos::containing(Vec3::new(-16.0, -16.1, 0.0)),
            SectionPos::new(-1, -2, 0)
        );
        // Same Java floor owner as BlockPos::containing: NaN is block 0.
        assert_eq!(
            SectionPos::containing(Vec3::new(f64::NAN, 64.0, -1.0)),
            BlockPos::containing(Vec3::new(f64::NAN, 64.0, -1.0)).section()
        );
        // Section origin is section << 4, wrapping at the extremes.
        let s = SectionPos::new(-2, 4, 3);
        assert_eq!((s.min_block_x(), s.min_block_y(), s.min_block_z()), (-32, 64, 48));
        assert_eq!(SectionPos::new(i32::MAX, 0, 0).min_block_x(), -16);
        assert_eq!(
            SectionPos::new(i32::MAX, 0, 0).relative_to_block(0xf00),
            BlockPos::new(-1, 0, 0)
        );
    }

    #[test]
    fn coordinate_formats_are_distinct_and_bijective_in_range() {
        let mut packet_indices = [false; 4096];
        let mut storage_indices = [false; 4096];
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    let p = BlockPos::new(x, y, z);
                    packet_indices[p.section_relative() as usize] = true;
                    storage_indices[p.section_index()] = true;
                    assert_eq!(
                        SectionPos::default().relative_to_block(p.section_relative()),
                        p
                    );
                }
            }
        }
        assert!(packet_indices.into_iter().all(|x| x));
        assert!(storage_indices.into_iter().all(|x| x));
        assert_ne!(
            BlockPos::new(1, 2, 3).section_relative() as usize,
            BlockPos::new(1, 2, 3).section_index()
        );
    }

    #[test]
    fn packed_signed_limits_and_java_overflow() {
        let block = BlockPos::new(-33_554_432, -2048, 33_554_431);
        assert_eq!(BlockPos::unpack(block.pack()), block);
        let section = SectionPos::new(-2_097_152, -524_288, 2_097_151);
        assert_eq!(SectionPos::unpack(section.pack()), section);
        let chunk = ChunkPos::new(i32::MIN, i32::MAX);
        assert_eq!(ChunkPos::unpack(chunk.pack()), chunk);
        assert_eq!(BlockPos::new(i32::MAX, 0, 0).offset(1, 0, 0).x, i32::MIN);
    }
    #[test]
    fn java_hash_code_is_vec3i_formula() {
        use crate::java_hash_map::JavaKey;
        assert_eq!(BlockPos::new(0, 0, 0).java_hash_code(), 0);
        assert_eq!(BlockPos::new(1, 2, 3).java_hash_code(), 2946);
        assert_eq!(BlockPos::new(0, 64, 0).java_hash_code(), 1984);
        assert_eq!(BlockPos::new(-1, -1, -1).java_hash_code(), -993);
        // Wrapping at the extremes, as Java int arithmetic does.
        assert_eq!(
            BlockPos::new(i32::MAX, i32::MAX, i32::MAX).java_hash_code(),
            i32::MAX
                .wrapping_add(i32::MAX.wrapping_mul(31))
                .wrapping_mul(31)
                .wrapping_add(i32::MAX)
        );
        assert_eq!(
            SectionPos::new(1, 2, 3).java_hash_code(),
            BlockPos::new(1, 2, 3).java_hash_code()
        );
        // JavaKey: hash is the Vec3i code, comparable order is Y/Z/X, and
        // tie_break never returns Equal.
        let a = BlockPos::new(100, 0, 100);
        let b = BlockPos::new(-100, 1, -100);
        assert_eq!(a.java_hash(), a.java_hash_code());
        assert_eq!(a.comparable_compare(&b), Some(std::cmp::Ordering::Less));
        assert_eq!(a.tie_break(&a), std::cmp::Ordering::Less);
        assert_eq!(
            SectionPos::new(1, 2, 3).java_hash(),
            SectionPos::new(1, 2, 3).java_hash_code()
        );
    }
    #[test]
    fn chunk_java_hash_code_is_lcg_mix_not_vec3i() {
        use crate::java_hash_map::JavaKey;
        assert_eq!(ChunkPos::new(0, 0).java_hash_code(), 1_455_762_653);
        assert_eq!(ChunkPos::new(1, 0).java_hash_code(), 1_445_168_878);
        assert_eq!(ChunkPos::new(0, 1).java_hash_code(), 1_459_391_018);
        assert_eq!(ChunkPos::new(-1, -1).java_hash_code(), 843_918_461);
        assert_eq!(ChunkPos::new(16, -16).java_hash_code(), 831_573_981);
        let a = ChunkPos::new(100, 0);
        let b = ChunkPos::new(-100, 1);
        assert_eq!(a.java_hash(), a.java_hash_code());
        assert_eq!(a.comparable_compare(&b), Some(std::cmp::Ordering::Less));
        assert_eq!(a.tie_break(&a), std::cmp::Ordering::Less);
    }
    #[test]
    fn ordering_is_vanilla_y_z_x_not_field_order() {
        // Y decides before Z before X, even when X disagrees.
        assert!(BlockPos::new(100, 0, 100) < BlockPos::new(-100, 1, -100));
        assert!(BlockPos::new(100, 0, 0) < BlockPos::new(-100, 0, 1));
        assert!(BlockPos::new(0, 0, 0) < BlockPos::new(1, 0, 0));
        assert!(SectionPos::new(100, 0, 100) < SectionPos::new(-100, 1, -100));
        // ChunkPos compares Z before X.
        assert!(ChunkPos::new(100, 0) < ChunkPos::new(-100, 1));
        assert!(ChunkPos::new(0, 0) < ChunkPos::new(1, 0));
        // Extremes stay a total order (Java's subtraction overflows here).
        assert!(BlockPos::new(0, i32::MIN, 0) < BlockPos::new(0, i32::MAX, 0));
        let mut sorted = [
            BlockPos::new(0, 1, 0),
            BlockPos::new(5, 0, 9),
            BlockPos::new(-5, 0, 9),
            BlockPos::new(9, 0, -1),
        ];
        sorted.sort_unstable();
        assert_eq!(
            sorted,
            [
                BlockPos::new(9, 0, -1),
                BlockPos::new(-5, 0, 9),
                BlockPos::new(5, 0, 9),
                BlockPos::new(0, 1, 0),
            ]
        );
        // The axis `if`-chain in `position_ord_java_key` must stay
        // exactly the lexicographic tuple order it replaced, on
        // every axis pairing and at the extremes (where Java's
        // subtraction order is not transitive): exhaustive over a
        // value set hitting equal prefixes at each level.
        let values = [i32::MIN, -1, 0, 1, i32::MAX];
        for &ax in &values {
            for &ay in &values {
                for &az in &values {
                    for &bx in &values {
                        for &by in &values {
                            for &bz in &values {
                                let a = BlockPos::new(ax, ay, az);
                                let b = BlockPos::new(bx, by, bz);
                                assert_eq!(a.cmp(&b), (ay, az, ax).cmp(&(by, bz, bx)));
                                assert_eq!(
                                    SectionPos::new(ax, ay, az).cmp(&SectionPos::new(bx, by, bz)),
                                    (ay, az, ax).cmp(&(by, bz, bx))
                                );
                                assert_eq!(
                                    ChunkPos::new(ax, az).cmp(&ChunkPos::new(bx, bz)),
                                    (az, ax).cmp(&(bz, bx))
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn relative_steps_use_vanilla_axis_signs_and_wrap() {
        let p = BlockPos::new(10, 64, -3);
        assert_eq!(p.above(), BlockPos::new(10, 65, -3));
        assert_eq!(p.below(), BlockPos::new(10, 63, -3));
        // North is -Z, south +Z, east +X, west -X.
        assert_eq!(p.north(), BlockPos::new(10, 64, -4));
        assert_eq!(p.south(), BlockPos::new(10, 64, -2));
        assert_eq!(p.east(), BlockPos::new(11, 64, -3));
        assert_eq!(p.west(), BlockPos::new(9, 64, -3));
        for direction in Direction::ALL {
            assert_eq!(p.relative(direction), p.relative_steps(direction, 1));
            assert_eq!(p.relative_steps(direction, 0), p);
            // A negative step count walks the opposite way.
            assert_eq!(
                p.relative_steps(direction, -2),
                p.relative_steps(direction.opposite(), 2)
            );
        }
        assert_eq!(p.above_steps(3), BlockPos::new(10, 67, -3));
        assert_eq!(p.below_steps(3), BlockPos::new(10, 61, -3));
        assert_eq!(p.north_steps(3), BlockPos::new(10, 64, -6));
        assert_eq!(p.south_steps(3), BlockPos::new(10, 64, 0));
        assert_eq!(p.east_steps(3), BlockPos::new(13, 64, -3));
        assert_eq!(p.west_steps(3), BlockPos::new(7, 64, -3));
        // Java int wrapping, not saturation or panic.
        assert_eq!(BlockPos::new(i32::MAX, 0, 0).east().x, i32::MIN);
        assert_eq!(
            BlockPos::new(0, 0, 0).east_steps(i32::MIN).x,
            i32::MIN
        );
        assert_eq!(BlockPos::ZERO, BlockPos::default());
    }

    #[test]
    fn vec3i_arithmetic_and_distances_are_vanilla() {
        let a = BlockPos::new(1, 2, 3);
        let b = BlockPos::new(4, -1, 3);
        assert_eq!(a.subtract(b), BlockPos::new(-3, 3, 0));
        assert_eq!(a.multiply(-2), BlockPos::new(-2, -4, -6));
        assert_eq!(
            BlockPos::new(1, 0, 0).cross(BlockPos::new(0, 1, 0)),
            BlockPos::new(0, 0, 1)
        );
        assert_eq!(a.cross(b), BlockPos::new(9, 9, -9));
        // Vanilla distSqr shifts only `self` by +0.5 (centre of self
        // to corner of other): self-distance is 0.75, not 0, swapping
        // the operands changes the result, and the plain 3-4-5
        // component difference (25) is not this function.
        let origin = BlockPos::ZERO;
        let far = BlockPos::new(3, 4, 0);
        assert_eq!(origin.dist_sqr(origin), 0.75);
        assert_eq!(origin.dist_sqr(far), 18.75);
        assert_eq!(far.dist_sqr(origin), 32.75);
        // closerThan inherits the asymmetric form, strictly inside.
        assert!(!origin.closer_than(far, 4.0));
        assert!(origin.closer_than(far, 4.5));
        assert!(!far.closer_than(origin, 4.5));
        // Coordinates widen to double before subtracting, so the
        // extremes do not wrap to distance 1; the mob
        // `dist_sqr_guarded` traits exist precisely to avoid this
        // asymmetric form, and must not be named `dist_sqr` or this
        // method shadows them.
        let dx = f64::from(i32::MAX) + 0.5 - f64::from(i32::MIN);
        assert_eq!(
            BlockPos::new(i32::MAX, 0, 0).dist_sqr(BlockPos::new(i32::MIN, 0, 0)),
            dx * dx + 0.25 + 0.25
        );
        // Centres: +0.5 everywhere, bottom centre leaves Y alone.
        assert_eq!(a.center(), Vec3::new(1.5, 2.5, 3.5));
        assert_eq!(a.bottom_center(), Vec3::new(1.5, 2.0, 3.5));
        assert_eq!(a.dist_to_center_sqr(a.center()), 0.0);
        assert_eq!(origin.dist_to_center_sqr(Vec3::ZERO), 0.75);
        assert!(origin.closer_to_center_than(Vec3::new(0.5, 0.5, 0.5), 0.1));
        assert!(!origin.closer_to_center_than(Vec3::ZERO, 0.5));
        // `dist_to_center_sqr` has no production caller, so it stays
        // gated like `dist_sqr`/`closer_to_center_than` above; no
        // value test can see a lost gate (the values are unchanged
        // either way), so pin it in source (the `format!` pieces
        // keep the literal from matching itself). Re-promoting it
        // with a real production caller updates this pin in the
        // same change.
        let source = include_str!("position.rs");
        assert!(
            source.contains(&format!(
                "#[cfg(any(test, feature = \"test-support\"))]\n    pub(crate) const fn {}",
                "dist_to_center_sqr"
            )),
            "dist_to_center_sqr lost its test/test-support gate;              dead pub surface is back without a production caller"
        );
    }

    #[test]
    fn section_and_chunk_block_bounds_share_one_scale() {
        let s = SectionPos::new(-2, 4, 3);
        assert_eq!(s.min_block_pos(), BlockPos::new(-32, 64, 48));
        assert_eq!(
            (s.max_block_x(), s.max_block_y(), s.max_block_z()),
            (-17, 79, 63)
        );
        assert_eq!(s.center(), BlockPos::new(-24, 72, 56));
        assert_eq!(s.chunk(), ChunkPos::new(-2, 3));
        assert_eq!(s.offset(1, -1, 2), SectionPos::new(-1, 3, 5));
        // Every block of the section lies inside [min, max] and the
        // section of the centre is the section itself.
        assert_eq!(s.center().section(), s);
        assert_eq!(s.min_block_pos().section(), s);
        assert_eq!(
            BlockPos::new(s.max_block_x(), s.max_block_y(), s.max_block_z()).section(),
            s
        );

        let c = ChunkPos::new(-2, 3);
        assert_eq!((c.min_block_x(), c.min_block_z()), (-32, 48));
        assert_eq!((c.max_block_x(), c.max_block_z()), (-17, 63));
        assert_eq!((c.middle_block_x(), c.middle_block_z()), (-24, 56));
        assert_eq!(c.block_at(0, 64, 0), BlockPos::new(-32, 64, 48));
        assert_eq!(c.block_at(15, 64, 15), BlockPos::new(-17, 64, 63));
        assert_eq!(c.block_at(8, 64, 8).chunk(), c);
        // Chunk bounds agree with the section bounds of the same column.
        assert_eq!(c.min_block_x(), s.min_block_x());
        assert_eq!(c.max_block_z(), s.max_block_z());
        // distanceSquared / isWithinDistance(double) (non-strict, unlike closerThan).
        assert_eq!(ChunkPos::new(0, 0).distance_squared(ChunkPos::new(3, 4)), 25.0);
        assert!(ChunkPos::new(0, 0).is_within_distance_f64(ChunkPos::new(3, 4), 5.0));
        assert!(!ChunkPos::new(0, 0).is_within_distance_f64(ChunkPos::new(3, 4), 4.0));
        // The int difference widens to double before squaring, so a
        // far chunk's squared distance stays positive past the
        // i32-square boundary (46,341^2 > i32::MAX) and the Euclidean
        // isWithinDistance(double) does not pass at a small radius.
        assert_eq!(
            ChunkPos::new(50_000, 0).distance_squared(ChunkPos::new(0, 0)),
            2_500_000_000.0
        );
        assert!(!ChunkPos::new(50_000, 0).is_within_distance_f64(ChunkPos::new(0, 0), 5.0));
        assert_eq!(
            ChunkPos::new(46_341, 0).distance_squared(ChunkPos::new(0, 0)),
            2_147_488_281.0
        );
        // The subtraction itself still wraps as Java int arithmetic
        // (unlike Vec3i.distSqr): opposite extremes are distance 1.
        assert_eq!(
            ChunkPos::new(i32::MAX, 0).distance_squared(ChunkPos::new(i32::MIN, 0)),
            1.0
        );
        // isWithinDistance(int) is the Chebyshev square, not the circle:
        // (3, 4) is within 4 and the corner (4, 4) is within 4, where the
        // Euclidean form said no; (5, 0) is outside 4 either way.
        assert!(ChunkPos::new(0, 0).is_within_distance(ChunkPos::new(3, 4), 4));
        assert!(ChunkPos::new(0, 0).is_within_distance(ChunkPos::new(4, 4), 4));
        assert!(ChunkPos::new(0, 0).is_within_distance(ChunkPos::new(-4, -4), 4));
        assert!(!ChunkPos::new(0, 0).is_within_distance(ChunkPos::new(5, 0), 4));
        assert!(!ChunkPos::new(0, 0).is_within_distance(ChunkPos::new(0, 0), -1));
        // Wrapping at the extremes, as Java int << 4 does.
        assert_eq!(ChunkPos::new(i32::MAX, 0).min_block_x(), -16);
        assert_eq!(ChunkPos::new(i32::MAX, 0).max_block_x(), -1);
        assert_eq!(SectionPos::new(i32::MAX, 0, 0).max_block_x(), -1);
    }

    #[test]
    fn dist_manhattan_is_vanilla_float_accumulation() {
        assert_eq!(BlockPos::new(1, 2, 3).dist_manhattan(BlockPos::new(4, 0, 3)), 5);
        assert_eq!(BlockPos::ZERO.dist_manhattan(BlockPos::ZERO), 0);
        // f32 accumulation: 2^24+1 rounds down to 2^24 as a float, so
        // integer math (16777217) would disagree with vanilla here.
        assert_eq!(
            BlockPos::new(16_777_217, 0, 0).dist_manhattan(BlockPos::ZERO),
            16_777_216
        );
        // Java Math.abs(i32::MIN) is i32::MIN: the term stays negative.
        assert_eq!(
            BlockPos::new(i32::MIN, 0, 0).dist_manhattan(BlockPos::ZERO),
            i32::MIN
        );
        // Fast-path boundary: a term sum of exactly 2^24 is the
        // largest the integer path may take (every term and partial
        // sum is then f32-exact); just above it the float rounding
        // must still show (5_592_406 + 11_184_811 = 16_777_217
        // rounds to 16_777_216 in f32, so an integer path with a
        // wider bound would return the unrounded sum), and a
        // negative i32::MIN term mixed with small terms must not be
        // taken as a small unsigned term.
        assert_eq!(
            BlockPos::new(5_592_405, 5_592_405, 5_592_405).dist_manhattan(BlockPos::ZERO),
            16_777_215
        );
        assert_eq!(
            BlockPos::new(5_592_406, 11_184_811, 0).dist_manhattan(BlockPos::ZERO),
            16_777_216
        );
        assert_eq!(
            BlockPos::new(i32::MIN, 1, 0).dist_manhattan(BlockPos::ZERO),
            i32::MIN
        );
        // Uneven terms summing to exactly 2^24, and a single axis
        // past the old per-term guard, stay exact; one past 2^24
        // the f32 sum rounds back down (ties to even), which an
        // over-wide integer path would miss. Three near-MAX terms
        // must not wrap the guard sum back under the bound either:
        // their f32 sum saturates the truncation at i32::MAX.
        assert_eq!(
            BlockPos::new(10_000_000, 6_777_216, 0).dist_manhattan(BlockPos::ZERO),
            16_777_216
        );
        assert_eq!(
            BlockPos::new(16_777_216, 0, 0).dist_manhattan(BlockPos::ZERO),
            16_777_216
        );
        assert_eq!(
            BlockPos::new(8_388_609, 8_388_608, 0).dist_manhattan(BlockPos::ZERO),
            16_777_216
        );
        assert_eq!(
            BlockPos::new(i32::MAX, i32::MAX, 2).dist_manhattan(BlockPos::ZERO),
            i32::MAX
        );
        // The widened guard is bit-identical by design, so no value
        // assertion can see it regress to the old stricter per-term
        // bound; pin the guard in source (the `format!` pieces keep
        // the literal from matching itself).
        let source = include_str!("position.rs");
        assert!(
            source.contains(&format!("if sum <= {}", "16_777_216")),
            "dist_manhattan fast path narrowed again; uneven terms \
             summing under 2^24 take the float conversions again"
        );
        // Equivalence with the plain float formula across the
        // boundary values and the extremes, on every axis pairing.
        let reference = |a: BlockPos, b: BlockPos| {
            let dx = a.x.wrapping_sub(b.x).wrapping_abs() as f32;
            let dy = a.y.wrapping_sub(b.y).wrapping_abs() as f32;
            let dz = a.z.wrapping_sub(b.z).wrapping_abs() as f32;
            (dx + dy + dz) as i32
        };
        for v in [
            i32::MIN,
            -16_777_217,
            -5_592_406,
            -1,
            0,
            1,
            5_592_405,
            5_592_406,
            10_000_000,
            11_184_811,
            16_777_216,
            16_777_217,
            i32::MAX,
        ] {
            for a in [
                BlockPos::new(v, 0, 0),
                BlockPos::new(v, v, v),
                BlockPos::new(v, 5_592_405, -1),
            ] {
                for b in [BlockPos::ZERO, BlockPos::new(1, -1, 2)] {
                    assert_eq!(a.dist_manhattan(b), reference(a, b), "{a:?} {b:?}");
                }
            }
        }
        // SectionPos inherits the same owner.
        assert_eq!(
            SectionPos::new(1, 2, 3).dist_manhattan(SectionPos::new(4, 0, 3)),
            5
        );
    }

    #[test]
    fn axis_steps_offset_pos_and_section_constructors() {
        let p = BlockPos::new(10, 64, -3);
        assert_eq!(p.relative_axis(Axis::X, 2), BlockPos::new(12, 64, -3));
        assert_eq!(p.relative_axis(Axis::Y, -1), BlockPos::new(10, 63, -3));
        assert_eq!(p.relative_axis(Axis::Z, 0), p);
        assert_eq!(p.offset_pos(BlockPos::new(1, -64, 3)), BlockPos::new(11, 0, 0));
        // atY keeps the column, replaces only the height.
        assert_eq!(p.at_y(0), BlockPos::new(10, 0, -3));
        assert_eq!(p.at_y(p.y), p);
        assert_eq!(p.at_y(i32::MIN).y, i32::MIN);
        assert_eq!(
            BlockPos::new(i32::MAX, 0, 0).offset_pos(BlockPos::new(1, 0, 0)).x,
            i32::MIN
        );
        assert_eq!(SectionPos::of_block(p), p.section());
        assert_eq!(
            SectionPos::of_chunk(ChunkPos::new(-2, 3), 4),
            SectionPos::new(-2, 4, 3)
        );
        assert_eq!(SectionPos::section_relative_coord(-1), 15);
        assert_eq!(SectionPos::section_relative_coord(16), 0);
        assert_eq!(
            ChunkPos::new(-2, 3).world_position(),
            BlockPos::new(-32, 0, 48)
        );
        assert_eq!(ChunkPos::new(-2, 3).world_position().chunk(), ChunkPos::new(-2, 3));
    }

    #[test]
    fn axis_get_and_section_scalar_coords_are_vanilla() {
        let p = BlockPos::new(10, 64, -3);
        assert_eq!(p.get(Axis::X), 10);
        assert_eq!(p.get(Axis::Y), 64);
        assert_eq!(p.get(Axis::Z), -3);
        assert_eq!(SectionPos::new(1, 4, -1).get(Axis::Y), 4);
        // blockToSectionCoord floors negatives (arithmetic shift).
        for (block, section) in [(-17, -2), (-16, -1), (-1, -1), (0, 0), (15, 0), (16, 1)] {
            assert_eq!(SectionPos::block_to_section_coord(block), section);
            assert_eq!(
                BlockPos::new(block, block, block).section(),
                SectionPos::new(section, section, section)
            );
        }
        // sectionToBlockCoord is the wrapping << 4, offset unmasked.
        assert_eq!(SectionPos::section_to_block_coord(-2), -32);
        assert_eq!(SectionPos::section_to_block_coord(i32::MAX), -16);
        assert_eq!(SectionPos::section_to_block_coord_with_offset(-2, 15), -17);
        assert_eq!(SectionPos::section_to_block_coord_with_offset(1, 16), 32);
        assert_eq!(
            SectionPos::section_to_block_coord_with_offset(i32::MAX, 15),
            -1
        );
        // The scalar owner agrees with the min/max block owners.
        let s = SectionPos::new(-2, 4, 3);
        assert_eq!(s.min_block_x(), SectionPos::section_to_block_coord(s.x));
        assert_eq!(
            s.max_block_z(),
            SectionPos::section_to_block_coord_with_offset(s.z, 15)
        );
        assert_eq!(
            ChunkPos::new(-2, 3).min_block_x(),
            SectionPos::section_to_block_coord(-2)
        );
    }

    #[test]
    fn chunk_chessboard_and_middle_block_position_are_vanilla() {
        let c = ChunkPos::new(-2, 3);
        assert_eq!(c.middle_block_position(64), BlockPos::new(-24, 64, 56));
        assert_eq!(c.middle_block_position(64).chunk(), c);
        assert_eq!(c.chessboard_distance(c), 0);
        assert_eq!(ChunkPos::new(0, 0).chessboard_distance(ChunkPos::new(3, -5)), 5);
        assert_eq!(ChunkPos::new(0, 0).chessboard_distance(ChunkPos::new(-3, 5)), 5);
        // Ring membership: chessboard <= r is the (2r+1)^2 square.
        assert_eq!(ChunkPos::new(10, 10).chessboard_distance(ChunkPos::new(12, 8)), 2);
        // Java wrapping: abs(i32::MIN) stays negative and loses the max.
        assert_eq!(
            ChunkPos::new(i32::MIN, 0).chessboard_distance(ChunkPos::new(0, 7)),
            7
        );
        // `is_within_distance` no longer delegates here (it spells
        // the per-axis short-circuit), so this helper is gated to
        // `test`/`test-support`; it stays `const` (the const pin
        // below) and `#[inline]`, so re-promoting it with a real
        // production caller does not silently lose the attribute a
        // cross-crate inline chain needs. No value test can see the
        // attribute, so pin it in source (the escaped `\n` keeps
        // this literal from matching itself).
        const DIST: i32 = ChunkPos::new(0, 0).chessboard_distance(ChunkPos::new(3, -5));
        const WITHIN: bool = ChunkPos::new(0, 0).is_within_distance(ChunkPos::new(3, -5), 5);
        assert_eq!(DIST, 5);
        assert!(WITHIN);
        let source = include_str!("position.rs");
        assert!(
            source.contains(&format!(
                "#[inline]\n    pub(crate) const fn {}",
                "chessboard_distance"
            )),
            "chessboard_distance lost #[inline]; re-promoting it \
             would degrade to a per-call helper call cross-crate"
        );
        // The per-axis short-circuit in `is_within_distance` must
        // agree with `chessboard_distance(..) <= distance` on every
        // boundary pairing, including the wrapping `i32::MIN` term
        // (negative, so it passes even a negative radius when both
        // axes produce it) and negative/zero/extreme radii.
        for a in [
            ChunkPos::new(0, 0),
            ChunkPos::new(i32::MIN, i32::MIN),
            ChunkPos::new(i32::MAX, 0),
            ChunkPos::new(-3, 7),
        ] {
            for v in [
                i32::MIN,
                i32::MIN + 1,
                -100,
                -5,
                -1,
                0,
                1,
                5,
                100,
                i32::MAX - 1,
                i32::MAX,
            ] {
                for b in [ChunkPos::new(v, 0), ChunkPos::new(0, v), ChunkPos::new(v, v)] {
                    for distance in [i32::MIN, -1, 0, 1, 5, 100, i32::MAX] {
                        assert_eq!(
                            a.is_within_distance(b, distance),
                            a.chessboard_distance(b) <= distance,
                            "{a:?} {b:?} distance={distance}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn offset_coordinates_are_not_section_relative() {
        // ProtoChunk packOffsetCoordinates: x | y<<4 | z<<8. The
        // section-update packet short is x<<8 | z<<4 | y. Same block,
        // different short on every axis; swapping them transposes the
        // post-processing mark.
        let p = BlockPos::new(1, 2, 3);
        assert_eq!(p.pack_offset_coordinates(), 1 | (2 << 4) | (3 << 8));
        assert_eq!(p.section_relative(), (1 << 8) | (3 << 4) | 2);
        assert_ne!(p.pack_offset_coordinates(), p.section_relative());
        // Round-trip through the owning section, negatives included:
        // only the low nibble of each coordinate is packed.
        for p in [
            BlockPos::new(0, 0, 0),
            BlockPos::new(15, 15, 15),
            BlockPos::new(-1, -17, 31),
            BlockPos::new(100, 64, -100),
        ] {
            assert_eq!(
                p.section()
                    .unpack_offset_coordinates(p.pack_offset_coordinates()),
                p
            );
        }
        // Unpacking with the packet layout would land elsewhere.
        let s = SectionPos::new(0, 4, 0);
        assert_eq!(
            s.unpack_offset_coordinates(p.pack_offset_coordinates()),
            BlockPos::new(1, 66, 3)
        );
        assert_ne!(
            s.relative_to_block(p.pack_offset_coordinates()),
            BlockPos::new(1, 66, 3)
        );
    }

    #[test]
    fn packed_formats_truncate_and_negative_radius_wraps_like_vanilla() {
        // Out-of-range coordinates alias in the Java packed longs:
        // x/z keep 26 bits, y keeps 12, so a Bedrock coordinate past
        // the Java packed range must never round-trip through pack().
        let aliased = BlockPos::new(33_554_432, 2048, -33_554_433);
        assert_eq!(
            BlockPos::unpack(aliased.pack()),
            BlockPos::new(-33_554_432, -2048, 33_554_431)
        );
        // SectionPos keeps 22/20/22 bits the same way.
        let section = SectionPos::new(2_097_152, 524_288, -2_097_153);
        assert_eq!(
            SectionPos::unpack(section.pack()),
            SectionPos::new(-2_097_152, -524_288, 2_097_151)
        );
        // ChunkPos::pack is x in the low word, z in the high word
        // (little-endian bytes are x then z); it carries no Bedrock
        // dimension/record suffix, so it is not a complete chunk key.
        assert_eq!(
            ChunkPos::new(1, -2).pack().to_le_bytes(),
            [1, 0, 0, 0, 254, 255, 255, 255]
        );
        // Negative radius: empty at ordinary coordinates, but the
        // double-i32::MIN difference wraps negative under vanilla
        // Math.abs and passes, exactly as Java does.
        assert!(!ChunkPos::new(0, 0).is_within_distance(ChunkPos::new(0, 0), -1));
        assert!(ChunkPos::new(i32::MIN, i32::MIN)
            .is_within_distance(ChunkPos::new(0, 0), -1));
        assert_eq!(
            ChunkPos::new(i32::MIN, i32::MIN).chessboard_distance(ChunkPos::new(0, 0)),
            i32::MIN
        );
    }

    #[test]
    fn pack_shift_spelling_matches_masked_reference() {
        // `pack` is spelled sign-extend-then-shift so aarch64 emits
        // a single `bfi` for the `z` field; that spelling must stay
        // bit-identical to the mask-then-shift vanilla form for
        // every coordinate, including the out-of-range values whose
        // high bits the shift drops (the aliasing pinned above) --
        // a mask placed one nibble off would pass every in-range
        // round-trip and only corrupt aliased/extreme positions.
        let block_ref = |p: BlockPos| {
            (((p.x as u64 & 0x3ff_ffff) << 38)
                | ((p.z as u64 & 0x3ff_ffff) << 12)
                | (p.y as u64 & 0xfff)) as i64
        };
        let section_ref = |p: SectionPos| {
            (((p.x as u64 & 0x3f_ffff) << 42)
                | ((p.z as u64 & 0x3f_ffff) << 20)
                | (p.y as u64 & 0xf_ffff)) as i64
        };
        let values = [
            i32::MIN,
            i32::MIN + 1,
            -33_554_433,
            -33_554_432,
            -2_097_153,
            -2_097_152,
            -2049,
            -2048,
            -524_289,
            -524_288,
            -1,
            0,
            1,
            2047,
            2048,
            524_287,
            524_288,
            2_097_151,
            2_097_152,
            33_554_431,
            33_554_432,
            i32::MAX - 1,
            i32::MAX,
        ];
        for &x in &values {
            for &y in &values {
                for &z in &values {
                    assert_eq!(BlockPos::new(x, y, z).pack(), block_ref(BlockPos::new(x, y, z)));
                    assert_eq!(
                        SectionPos::new(x, y, z).pack(),
                        section_ref(SectionPos::new(x, y, z))
                    );
                }
            }
        }
        // Deterministic sweep over arbitrary bit patterns, so field
        // bits above each width are exercised in combination, not
        // only one axis at a time.
        let mut state = 0x9e37_79b9u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as i32
        };
        for _ in 0..65_536 {
            let (x, y, z) = (next(), next(), next());
            assert_eq!(BlockPos::new(x, y, z).pack(), block_ref(BlockPos::new(x, y, z)));
            assert_eq!(
                SectionPos::new(x, y, z).pack(),
                section_ref(SectionPos::new(x, y, z))
            );
        }
        // Both stay const-evaluable with the shift spelling.
        const BLOCK_PACKED: i64 = BlockPos::new(-1, -1, -1).pack();
        const SECTION_PACKED: i64 = SectionPos::new(-1, -1, -1).pack();
        assert_eq!(BLOCK_PACKED, -1);
        assert_eq!(SECTION_PACKED, -1);
    }

    #[test]
    fn chunk_pack_is_injective_key_for_tick_queues() {
        // `ticks` keys per-chunk tick queues by ChunkPos::pack and
        // decodes with unpack, so unlike BlockPos::pack (26/12/26-bit
        // truncation) this packing must be exact and injective over
        // the full i32 pair, extremes and sign included.
        assert_eq!(ChunkPos::new(0, 0).pack(), 0);
        assert_eq!(ChunkPos::new(-1, -1).pack(), -1);
        assert_eq!(ChunkPos::new(0, -1).pack(), -4_294_967_296);
        assert_eq!(ChunkPos::new(-1, 0).pack(), 4_294_967_295);
        assert_eq!(
            ChunkPos::new(i32::MIN, i32::MAX).pack(),
            0x7fff_ffff_8000_0000u64 as i64
        );
        // Transposed and sign-flipped columns never share a key.
        assert_ne!(ChunkPos::new(1, 2).pack(), ChunkPos::new(2, 1).pack());
        assert_ne!(ChunkPos::new(-1, 1).pack(), ChunkPos::new(1, -1).pack());
        for x in [i32::MIN, -33_554_433, -1, 0, 1, 33_554_432, i32::MAX] {
            for z in [i32::MIN, -1, 0, 1, i32::MAX] {
                let chunk = ChunkPos::new(x, z);
                assert_eq!(ChunkPos::unpack(chunk.pack()), chunk);
            }
        }
    }

    #[test]
    fn section_pack_aliases_like_vanilla_and_is_not_a_unique_key() {
        // Unlike ChunkPos::pack (injective, tick-queue key), the
        // SectionPos long keeps 22/20/22 bits: sections a full field
        // width apart share one packed value, so pack() alone must
        // never key a cache/map that has to tell them apart (the
        // bulk-section caller preserves this vanilla aliasing
        // deliberately; a new caller must not rediscover it).
        assert_eq!(
            SectionPos::new(2_097_152, 0, 0).pack(),
            SectionPos::new(-2_097_152, 0, 0).pack()
        );
        assert_eq!(
            SectionPos::new(0, 524_288, 0).pack(),
            SectionPos::new(0, -524_288, 0).pack()
        );
        assert_eq!(
            SectionPos::new(0, 0, 2_097_152).pack(),
            SectionPos::new(0, 0, -2_097_152).pack()
        );
        // Inside the signed field ranges, neighbours still differ.
        assert_ne!(
            SectionPos::new(1, 2, 3).pack(),
            SectionPos::new(2, 2, 3).pack()
        );
        assert_ne!(
            SectionPos::new(1, 2, 3).pack(),
            SectionPos::new(1, 3, 3).pack()
        );
        assert_ne!(
            SectionPos::new(1, 2, 3).pack(),
            SectionPos::new(1, 2, 4).pack()
        );
    }

    #[test]
    fn hash_feeds_packed_words_not_one_write_per_field() {
        use std::hash::{Hash, Hasher};

        // Records the hasher writes a key makes: the derived impl fed
        // one `write_i32` per field (three serial hasher rounds for a
        // BlockPos on every hot-map lookup), and feeding Y as its own
        // second write still cost a second full `FxHasher` step; the
        // hand-written impl must stay at a single fed word per key,
        // Y folded in by the 21-bit shift-xor (no multiply before
        // the hasher step; see the impl comment for the measured
        // spread this spelling must keep).
        #[derive(Default)]
        struct WriteCounter {
            u64_writes: Vec<u64>,
            i32_writes: Vec<i32>,
        }
        impl Hasher for WriteCounter {
            fn finish(&self) -> u64 {
                0
            }
            fn write(&mut self, _bytes: &[u8]) {
                panic!("position hash must not fall back to byte writes");
            }
            fn write_u64(&mut self, value: u64) {
                self.u64_writes.push(value);
            }
            fn write_i32(&mut self, value: i32) {
                self.i32_writes.push(value);
            }
        }

        let folded = (ChunkPos::new(1, -3).pack() as u64) ^ (2u64 << 21);
        let mut counter = WriteCounter::default();
        BlockPos::new(1, 2, -3).hash(&mut counter);
        assert_eq!(counter.u64_writes, vec![folded]);
        assert!(counter.i32_writes.is_empty());

        let mut counter = WriteCounter::default();
        SectionPos::new(1, 2, -3).hash(&mut counter);
        assert_eq!(counter.u64_writes, vec![folded]);
        assert!(counter.i32_writes.is_empty());

        let mut counter = WriteCounter::default();
        ChunkPos::new(1, -3).hash(&mut counter);
        assert_eq!(counter.u64_writes, vec![ChunkPos::new(1, -3).pack() as u64]);
        assert!(counter.i32_writes.is_empty());

        // Positions that alias through the 26/12/26-bit packed long,
        // transposes, neighbours and the i32 extremes all hash
        // distinctly under the production FxHasher (the Y fold must
        // not reintroduce the packed long's aliasing at any of these
        // offsets), and equal positions hash equally.
        fn fx_hash<T: Hash>(value: &T) -> u64 {
            let mut hasher = crate::fast_hash::FxHasher::default();
            value.hash(&mut hasher);
            hasher.finish()
        }
        let blocks = [
            BlockPos::new(0, 0, 0),
            BlockPos::new(1, 0, 0),
            BlockPos::new(0, 1, 0),
            BlockPos::new(0, 0, 1),
            BlockPos::new(-1, -1, -1),
            BlockPos::new(100, 64, -100),
            BlockPos::new(-100, 64, 100),
            BlockPos::new(33_554_432, 2048, -33_554_433),
            BlockPos::new(-33_554_432, -2048, 33_554_431),
            BlockPos::new(i32::MAX, i32::MAX, i32::MAX),
            BlockPos::new(i32::MIN, i32::MIN, i32::MIN),
        ];
        let mut hashes: Vec<u64> = blocks.iter().map(fx_hash).collect();
        hashes.sort_unstable();
        hashes.dedup();
        assert_eq!(hashes.len(), blocks.len());
        assert_eq!(fx_hash(&blocks[5]), fx_hash(&BlockPos::new(100, 64, -100)));
        // A whole section's blocks spread over the low bucket bits
        // instead of clustering (4096 blocks, 2574 of 4096 buckets;
        // the multiply fold this replaced measured 2582).
        let mut buckets = [false; 4096];
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    buckets[(fx_hash(&BlockPos::new(x, y, z)) & 4095) as usize] = true;
                }
            }
        }
        assert!(buckets.into_iter().filter(|used| *used).count() > 2400);
        // No exact collision over a realistic held-together volume
        // either: 17x17 columns through the full build height. The
        // Y fold is lossy in principle, so this volume (not just the
        // single section above) is the spread contract it must keep.
        let mut volume: Vec<u64> = Vec::new();
        for x in -8..=8 {
            for z in -8..=8 {
                for y in -64..320 {
                    volume.push(fx_hash(&BlockPos::new(x, y, z)));
                }
            }
        }
        let volume_len = volume.len();
        volume.sort_unstable();
        volume.dedup();
        assert_eq!(volume.len(), volume_len);
        // The same volume far from the origin, where the shift
        // fold's Y bits overlap set X/Z high bits instead of zero
        // ones: still no exact collision. And a single column
        // through the full build height (the Y-only varying case
        // the fold exists for) still spreads over the low bucket
        // bits: 359 of 4096 buckets for 384 heights, near the
        // ~367 a uniform hash gives.
        let mut far_volume: Vec<u64> = Vec::new();
        for x in 1000..1017 {
            for z in -2000..-1983 {
                for y in -64..320 {
                    far_volume.push(fx_hash(&BlockPos::new(x, y, z)));
                }
            }
        }
        let far_volume_len = far_volume.len();
        far_volume.sort_unstable();
        far_volume.dedup();
        assert_eq!(far_volume.len(), far_volume_len);
        let mut column_buckets = [false; 4096];
        for y in -64..320 {
            column_buckets[(fx_hash(&BlockPos::new(3, y, -7)) & 4095) as usize] = true;
        }
        assert!(column_buckets.into_iter().filter(|used| *used).count() > 340);

        let chunks = [
            ChunkPos::new(0, 0),
            ChunkPos::new(1, 0),
            ChunkPos::new(0, 1),
            ChunkPos::new(-1, 1),
            ChunkPos::new(1, -1),
            ChunkPos::new(i32::MAX, i32::MIN),
            ChunkPos::new(i32::MIN, i32::MAX),
        ];
        let mut hashes: Vec<u64> = chunks.iter().map(fx_hash).collect();
        hashes.sort_unstable();
        hashes.dedup();
        assert_eq!(hashes.len(), chunks.len());
    }

    #[test]
    fn hot_position_constructors_stay_const_evaluable() {
        // The hot pub constructors/accessors above carry #[inline] for
        // cross-crate callers in non-LTO builds; pin that they remain
        // const fns with unchanged values (a const context is the one
        // place a lost `const` or a changed shift/mask cannot hide).
        const P: BlockPos = BlockPos::new(-17, 64, 33);
        const S: SectionPos = P.section();
        const C: ChunkPos = ChunkPos::new(-2, 2);
        const BLOCK_PACKED: i64 = P.pack();
        const SECTION_PACKED: i64 = S.pack();
        const CHUNK_PACKED: i64 = C.pack();
        assert_eq!(S, SectionPos::new(-2, 4, 2));
        assert_eq!(P.chunk(), C);
        assert_eq!(BlockPos::unpack(BLOCK_PACKED), P);
        assert_eq!(SectionPos::unpack(SECTION_PACKED), S);
        assert_eq!(ChunkPos::unpack(CHUNK_PACKED), C);
        assert_eq!(P.section_index(), 31);
        assert_eq!(P.pack_offset_coordinates(), 271);
        assert_eq!(P.java_hash_code(), 33_680);
        assert_eq!((S.min_block_x(), S.min_block_z()), (-32, 32));
        assert_eq!(C.region(), ChunkPos::new(-1, 0));
        assert_eq!(C.region_local(), (30, 2));
        // The scalar scale owners under `section`/`chunk`/
        // `min_block_*` stay const with floor/wrap semantics...
        const SECTION_COORD: i32 = SectionPos::block_to_section_coord(-17);
        const BLOCK_COORD: i32 = SectionPos::section_to_block_coord(-2);
        assert_eq!(SECTION_COORD, -2);
        assert_eq!(BLOCK_COORD, -32);
        assert_eq!(SectionPos::section_to_block_coord(i32::MAX), -16);
        // The distance/centre surface is const too: its widening
        // was spelled with `From`, which is not const-stable, so
        // constant positions could not evaluate it at compile
        // time even though every constructor above could. The
        // `as`-cast spelling must keep both paths of
        // `dist_manhattan` const-evaluable with unchanged values:
        // the integer fast path, the f32-accumulation path past
        // 2^24 (16_777_217 rounds down, as vanilla), and the
        // negative `wrapping_abs(i32::MIN)` term.
        const MANH_FAST: i32 =
            BlockPos::new(1, 2, 3).dist_manhattan(BlockPos::new(4, 0, 3));
        const MANH_FLOAT: i32 =
            BlockPos::new(16_777_217, 0, 0).dist_manhattan(BlockPos::ZERO);
        const MANH_MIN: i32 =
            BlockPos::new(i32::MIN, 0, 0).dist_manhattan(BlockPos::ZERO);
        const SECTION_MANH: i32 =
            SectionPos::new(1, 2, 3).dist_manhattan(SectionPos::new(4, 0, 3));
        assert_eq!(MANH_FAST, 5);
        assert_eq!(MANH_FLOAT, 16_777_216);
        assert_eq!(MANH_MIN, i32::MIN);
        assert_eq!(SECTION_MANH, 5);
        const CENTER: Vec3 = BlockPos::new(1, 2, 3).center();
        const BOTTOM_CENTER: Vec3 = BlockPos::new(1, 2, 3).bottom_center();
        const DIST_CENTER_SQR: f64 = BlockPos::ZERO.dist_to_center_sqr(Vec3::ZERO);
        const DIST_SQR: f64 = BlockPos::ZERO.dist_sqr(BlockPos::ZERO);
        const CLOSER: bool = BlockPos::ZERO.closer_than(BlockPos::new(3, 4, 0), 4.5);
        const CLOSER_CENTER: bool =
            BlockPos::ZERO.closer_to_center_than(Vec3::new(0.5, 0.5, 0.5), 0.1);
        assert_eq!(CENTER, Vec3::new(1.5, 2.5, 3.5));
        assert_eq!(BOTTOM_CENTER, Vec3::new(1.5, 2.0, 3.5));
        assert_eq!(DIST_CENTER_SQR, 0.75);
        assert_eq!(DIST_SQR, 0.75);
        assert!(CLOSER);
        assert!(CLOSER_CENTER);
        const CHUNK_DIST_SQR: f64 =
            ChunkPos::new(0, 0).distance_squared(ChunkPos::new(3, 4));
        const CHUNK_WITHIN_F64: bool =
            ChunkPos::new(0, 0).is_within_distance_f64(ChunkPos::new(3, 4), 5.0);
        assert_eq!(CHUNK_DIST_SQR, 25.0);
        assert!(CHUNK_WITHIN_F64);
        // ...and stay `#[inline]`: they were the one missing link in
        // the inline chain, so the `#[inline]` pub wrappers above
        // inlined cross-crate into per-axis calls to these helpers
        // instead of plain shifts. No value test can see that, so
        // pin the attribute in source (the escaped `\n` below keeps
        // this literal from matching itself).
        let source = include_str!("position.rs");
        for helper in ["block_to_section_coord", "section_to_block_coord"] {
            assert!(
                source.contains(&format!("#[inline]\n    pub(crate) const fn {helper}")),
                "{helper} lost #[inline]; section()/chunk()/min_block_* \
                 become per-axis calls cross-crate again"
            );
        }
    }

    #[test]
    fn production_helpers_stay_inline_for_their_callers() {
        // The three production `pub(crate)` helpers whose callers sit
        // behind an inlined/generic boundary: `ticks` decodes packed
        // chunk keys with `ChunkPos::unpack` in drain/scan loops, and
        // the generic `#[inline]` `JavaKey::java_hash` impl reaches
        // both `java_hash_code`s from the caller's crate. They were
        // the only production helpers in this file without
        // `#[inline]`, so those bodies degraded to per-call helper
        // calls. Values stay const-evaluable and unchanged...
        const CHUNK: ChunkPos = ChunkPos::unpack(-4_294_967_295);
        const SECTION_HASH: i32 = SectionPos::new(1, 2, 3).java_hash_code();
        const CHUNK_HASH: i32 = ChunkPos::new(0, 0).java_hash_code();
        assert_eq!(CHUNK, ChunkPos::new(1, -1));
        assert_eq!(SECTION_HASH, 2946);
        assert_eq!(CHUNK_HASH, 1_455_762_653);
        // ...and the attribute itself is pinned in source, since no
        // value test can see it (the `format!` pieces keep each
        // literal from matching itself, and the body line in each
        // pattern keeps the two `unpack`/`java_hash_code` namesakes
        // from satisfying each other's pin).
        let source = include_str!("position.rs");
        for (pattern, helper) in [
            (
                format!(
                    "#[inline]\n    pub(crate) const fn {}(value: i64) -> Self {{\n        Self::new(value as i32, (value >> 32) as i32)",
                    "unpack"
                ),
                "ChunkPos::unpack",
            ),
            (
                format!(
                    "#[inline]\n    pub(crate) const fn {}(self) -> i32 {{\n        BlockPos::new(self.x, self.y, self.z).java_hash_code()",
                    "java_hash_code"
                ),
                "SectionPos::java_hash_code",
            ),
            (
                format!(
                    "#[inline]\n    pub(crate) const fn {}(self) -> i32 {{\n        let x = 1_664_525i32",
                    "java_hash_code"
                ),
                "ChunkPos::java_hash_code",
            ),
        ] {
            assert!(
                source.contains(&pattern),
                "{helper} lost #[inline]; its production callers \
                 become per-call helper calls again"
            );
        }
    }

    #[test]
    fn between_constructors_return_nameable_reexported_types() {
        // The `pub(crate)` re-export above is the only way intra-crate
        // callers can name these types (`iter` is private); pin that
        // contract so removing the re-export as "unused" fails here
        // instead of silently un-naming the constructors' types.
        let iter: BlockBoxIter =
            BlockPos::between_closed(BlockPos::ZERO, BlockPos::new(1, 0, 0)).unwrap();
        assert_eq!(iter.collect::<Vec<_>>(), vec![BlockPos::ZERO, BlockPos::new(1, 0, 0)]);
        let err: BlockIterationTooLarge =
            BlockPos::between_closed(BlockPos::new(i32::MIN, 0, 0), BlockPos::new(i32::MAX, 0, 0))
                .unwrap_err();
        assert_eq!(err, BlockIterationTooLarge);
    }
}
