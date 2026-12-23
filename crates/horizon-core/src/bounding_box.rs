use crate::geometry::Direction;

/// Inclusive integer box: vanilla `BoundingBox`
/// (`net.minecraft.world.level.levelgen.structure.BoundingBox`), harmonized
/// to Bedrock as `[i32; 3]` corners instead of six `int` fields.
///
/// Invariant: `min[i] <= max[i]` on every axis. Both constructors establish
/// it the way the vanilla constructor does — by ordering the two corners
/// per axis, so an inverted pair (e.g. a negative padding or a zero width)
/// is put in order rather than kept as an empty box. The fields stay public
/// for the many structure callers that read/write them directly, and a
/// direct write can invert an axis again (negative padding applied to the
/// fields); the internal `ordered` normalization restores the invariant,
/// and every method below reads its box(es) through that normalization
/// (the hot predicates per axis, on demand — see `axis_lo_hi`), so
/// an inverted box behaves exactly as its ordered form instead of as an
/// empty/undefined one.
///
/// Arithmetic is saturating/clamping where vanilla `int` arithmetic would
/// wrap: identical for every in-range coordinate, and at the `i32` edge (a
/// full-range box such as `[i32::MIN; 3]..=[i32::MAX; 3]` is a real
/// production value) it clamps instead of wrapping inside-out or panicking
/// in debug builds — [`BoundingBox::moved`] saturates each corner, the
/// same edge rule the `BoundingBox3::moved` wrapper in `src/jigsaw.rs`
/// documents and pins. There is deliberately no `Default`
/// impl: grep over `src/` and `crates/` finds no production (or test,
/// outside this file) caller of `BoundingBox::default`, no `..Default`
/// construction, and no `#[derive(Default)]` struct containing a
/// `BoundingBox`, so the one-block-at-origin box is spelled
/// `BoundingBox::new([0; 3], [0; 3])` at the (test-only) call site.
///
/// Caller status (grep over `src/` and `crates/`, excluding this file):
/// every `pub` method below has a production caller in `src/` or
/// `crates/horizon-world` structure placement, directly or through
/// another method here, except five. Two of the five have only
/// production-compiled `pub` wrappers with test-only callers of
/// their own — [`BoundingBox::encapsulating`] (blocked by
/// `assembly_bounds` in `src/jigsaw.rs` and `overlay_bounds` in
/// `src/structures.rs`) and [`BoundingBox::volume`] (blocked by
/// `BoundingBox3::volume`). Those two cannot be `cfg(test)`-demoted
/// from this file alone without breaking the root crate's
/// production build, so they stay
/// `pub` until the wrappers themselves are demoted there; each also
/// carries the note at its definition. The other three,
/// [`BoundingBox::make_bounding_box`],
/// [`BoundingBox::intersection`] and
/// [`BoundingBox::midpoint_xz`], have no external caller at
/// all — only this file's tests — so none is live today: their
/// production paths are the duplicates below, and they stay `pub`
/// as the canonical owners the integrator reroutes those duplicates
/// to (the equivalence tests at the bottom pin that the reroute is
/// behaviour-preserving for every in-range input). Exact remaining
/// duplicate:
/// `union` in `crates/horizon-world` `worldgen/structure/temple.rs`
/// re-derives [`BoundingBox::encapsulating`] over a slice (panicking
/// on empty instead of returning `None`) and is its production caller
/// path, so this file is not yet the one output owner for that
/// operation; the integrator must reroute `union` here (handling the
/// empty case) in the same change that demotes the wrappers above.
/// Second exact duplicate: `make_bounding_box` in
/// `crates/horizon-world` `worldgen/structure/legacy.rs` re-derives
/// [`BoundingBox::make_bounding_box`] with raw `x + width - 1`
/// arithmetic (panics in debug, wraps in release at the `i32` edge,
/// where the ordering constructor then flips the wrapped far face
/// into a near-full-range box); its production callers are
/// fortress/monument/simple/stronghold piece placement, so this file
/// is not yet the one output owner for that operation either — the
/// integrator must reroute those callers here and delete the legacy
/// copy in the same change.
/// Third exact duplicate: the writable-area chunk box is still
/// re-derived once outside this file — plain `center.x * 16`
/// arithmetic in `crates/horizon-world`
/// `worldgen/generator_decoration.rs` (panics in debug, wraps in
/// release for a chunk past `i32::MAX / 16`, flipping the wrapped
/// column into a near-full-range box through the ordering
/// constructor). The former wrapping duplicate in
/// `src/live48/generator_structures.rs` has been rerouted here:
/// its `writable_chunk_box` is now only a `ChunkPos` adapter over
/// [`BoundingBox::writable_chunk_box`] below, with production
/// callers in that module's chunk placement and in
/// `stamp_structure_cells` in `src/structures.rs`, so this file
/// is the live owner on that path. The integrator must still
/// reroute the `generator_decoration.rs` caller here and delete
/// that copy in the same change (the PlaceCommand clip box in
/// `level/growth.rs` is a different Y range and is not this
/// duplicate).
/// Fourth exact duplicate: `MineshaftPiece::invalid` in
/// `crates/horizon-world` `worldgen/structure/mineshaft.rs`
/// re-derives the intersection of the piece box inflated by one
/// with the chunk box as raw `(b.min[i] - 1).max(k.min[i])` /
/// `(b.max[i] + 1).min(k.max[i])` corners (panics in debug, wraps
/// in release for a face on the `i32` edge; reads a box inverted
/// by a field write as its raw fields; and keeps inverted
/// `lo > hi` corners when the boxes are disjoint instead of an
/// empty result). The canonical owner is
/// [`BoundingBox::intersection`] below (composed with
/// [`BoundingBox::inflated`]); the integrator must reroute that
/// caller here, handling the disjoint `None` case, and delete
/// the raw corners in the same change.
/// Fifth exact duplicate: the vanilla jigsaw-start XZ midpoint
/// `(min + max) / 2` is re-derived in raw `i32` in
/// `crates/horizon-world` `worldgen/structure/jigsaw.rs`,
/// `worldgen/structure/piece_limited.rs` and
/// `worldgen/structure/formations.rs` (the sum panics in debug
/// and wraps in release for a box face near the `i32` edge,
/// landing the midpoint on the opposite side of the world; and
/// it is not [`BoundingBox::center`], which sits one block
/// higher on an even span, so rerouting to `center` instead
/// would move every even-span start). The canonical owner is
/// [`BoundingBox::midpoint_xz`] below; the integrator must
/// reroute those three callers here and delete the raw sums in
/// the same change.
/// Sixth exact duplicate: the asymmetric terrain-adaptation
/// padding in `crates/horizon-world`
/// `worldgen/structure/enhanced_terrain.rs` (`piece_box`) is
/// re-derived as raw field writes (`b.min[0] -= px`,
/// `b.max[1] += top`, `b.min[1] -= bottom`, ...; panics in
/// debug, wraps in release for a padding near the `i32` edge —
/// the padding comes from unvalidated JSON, so a huge or
/// negative value reaches it — and a negative padding past
/// the centre leaves the returned box inverted, `min > max`,
/// for any direct field reader, where every method here reads
/// the ordered form). The canonical owner is
/// [`BoundingBox::padded_by`] below (the band arm there
/// already composes it for its X/Z padding and
/// [`BoundingBox::with_y_band`] for the Y faces it
/// replaces outright, so this file is the live owner on
/// that arm; only the no-band arm's raw writes remain);
/// the integrator must reroute that arm here and delete
/// the raw field writes in the same change.
#[derive(Clone, Copy)]
pub struct BoundingBox {
    pub min: [i32; 3],
    pub max: [i32; 3],
}

// Equality and hashing read the ordered form, like every method: a box
// inverted by a direct field write is the same box as its ordered form
// (vanilla cannot represent the inverted one at all), so the two must
// compare and hash alike instead of as distinct boxes.
impl PartialEq for BoundingBox {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        // Per axis through `axis_lo_hi`, like the hot
        // predicates: normalizing both boxes up front paid
        // twelve min/max selections before the first
        // comparison, even when the X axis alone already
        // settles inequality — the common case for a set/map
        // probe that misses. A settled axis now short-circuits
        // the rest, and a read axis costs one predictable
        // `min <= max` branch per side instead of two
        // selections. Identical result: `axis_lo_hi(i)` is
        // exactly `(ordered().min[i], ordered().max[i])`,
        // pinned against the whole-box normalization in the
        // tests.
        self.axis_lo_hi(0) == other.axis_lo_hi(0)
            && self.axis_lo_hi(1) == other.axis_lo_hi(1)
            && self.axis_lo_hi(2) == other.axis_lo_hi(2)
    }
}

impl Eq for BoundingBox {}

// Debug also reads the ordered form: the derived impl printed the raw
// fields, so two boxes that compare and hash equal (one inverted by a
// direct field write) printed differently, with a `min` above its
// `max` contradicting the invariant every method maintains. The
// format is unchanged for an already-ordered box.
impl std::fmt::Debug for BoundingBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let this = self.ordered();
        f.debug_struct("BoundingBox")
            .field("min", &this.min)
            .field("max", &this.max)
            .finish()
    }
}

impl std::hash::Hash for BoundingBox {
    #[inline]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        // Fast path, the production shape (an ordered box):
        // `ordered()` is the identity there, so normalizing
        // first re-selected all six faces only to hash the
        // same values. Three predictable compares replace
        // those six min/max selections, the same trade
        // `moved`'s fast path makes; any inverted axis takes
        // the general path, so equal boxes still hash alike.
        let this = if self.is_ordered() {
            *self
        } else {
            self.ordered()
        };
        // One `write_u64` per axis, packing that axis's two
        // faces, instead of hashing the two `[i32; 3]` arrays:
        // each array hash first feeds a length prefix (the
        // constant 3, as a `usize`) that distinguishes no box
        // from any other, so the hasher processed 40 bytes
        // (16 of constant prefix) where the six faces are 24.
        // The packing is injective — each face keeps its own
        // 32 bits — and the face count is fixed, so dropping
        // the prefixes loses no distinguishing information;
        // equal (ordered-form) boxes still hash alike, pinned
        // in the tests along with every face distinguishing.
        for i in 0..3 {
            state.write_u64(
                (u64::from(this.min[i] as u32) << 32) | u64::from(this.max[i] as u32),
            );
        }
    }
}

// `#[inline]` on the small hot methods below (the constructors,
// the per-block/per-piece predicates, the delegating wrappers
// such as `inflated` -> `inflated_by` and `intersects_chunk` ->
// `is_close_to_chunk`, and the private per-axis helpers they all
// read through): this type lives in `horizon-core` and its
// callers are in other crates, so without it a build without
// fat LTO (dev/test profiles, or any non-release profile) pays
// a cross-crate call per clip/collision test, the wrapper
// chains pay one call per layer, and `axis_lo_hi`'s `usize`
// indexing keeps its bounds checks instead of folding to the
// constant axis each caller passes. The larger `i64`-clamping
// constructors (`orient_box`, `make_bounding_box`,
// `writable_chunk_box`, `padded_by`, `with_y_band`) deliberately
// stay un-inlined: they run once per piece/chunk, and inlining
// their clamp bodies at every caller would bloat more than the
// one call saves. The generic folds (`encapsulating`,
// `encapsulating_positions`) need no attribute; they already
// codegen in the caller.
impl BoundingBox {
    /// Vanilla `BoundingBox(x0, y0, z0, x1, y1, z1)`: corners are ordered
    /// per axis (`minX = Math.min(x0, x1)`, etc.).
    #[must_use]
    #[inline]
    pub fn new(a: [i32; 3], b: [i32; 3]) -> Self {
        Self {
            min: [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])],
            max: [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])],
        }
    }

    /// Same ordering as [`Self::new`] (vanilla has the one ordering
    /// constructor); kept under this name for corner-pair call sites.
    #[must_use]
    #[inline]
    pub fn from_corners(a: [i32; 3], b: [i32; 3]) -> Self {
        Self::new(a, b)
    }

    /// Vanilla `infinite()`: the full-range box covering every block
    /// position, used as the unbounded clip box when placing a structure
    /// piece outside any chunk. This is the one canonical owner; callers
    /// must not re-derive the `i32::MIN..=i32::MAX` corners locally.
    #[must_use]
    #[inline]
    pub fn infinite() -> Self {
        Self {
            min: [i32::MIN; 3],
            max: [i32::MAX; 3],
        }
    }

    /// Vanilla `orientBox(x, y, z, offsetX, offsetY, offsetZ, width,
    /// height, depth, direction)`: the box of `size` (`[width, height,
    /// depth]`) anchored at `origin + offset`, extending away from the
    /// anchor opposite `direction` — north/west grow toward negative
    /// Z/X from the anchor face, south/east (and the vanilla default,
    /// up/down) toward positive Z/X; west/east swap width and depth
    /// between the X and Z axes. A zero or negative size flips through
    /// the ordering constructor exactly as in vanilla. This is the one
    /// canonical copy; structure code must not re-derive it locally.
    #[must_use]
    pub fn orient_box(
        origin: [i32; 3],
        offset: [i32; 3],
        size: [i32; 3],
        direction: Direction,
    ) -> Self {
        let [x, y, z] = origin;
        let [ox, oy, oz] = offset;
        let [w, h, d] = size;
        // Vanilla's `start + off`, `start + len - 1 + off` (far face) and
        // `start - len + 1 + off` (near face when growing backwards),
        // computed in `i64` and clamped once at the end: identical for
        // in-range coordinates, and exact (not sequentially saturated)
        // when an intermediate sum crosses the `i32` edge but the final
        // face comes back in range via the offset.
        let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        let at = |start: i32, off: i32| clamp(i64::from(start) + i64::from(off));
        let end = |start: i32, len: i32, off: i32| {
            clamp(i64::from(start) + i64::from(len) - 1 + i64::from(off))
        };
        let back = |start: i32, len: i32, off: i32| {
            clamp(i64::from(start) - i64::from(len) + 1 + i64::from(off))
        };
        let (min, max) = match direction {
            Direction::North => (
                [at(x, ox), at(y, oy), back(z, d, oz)],
                [end(x, w, ox), end(y, h, oy), at(z, oz)],
            ),
            Direction::West => (
                [back(x, d, oz), at(y, oy), at(z, ox)],
                [at(x, oz), end(y, h, oy), end(z, w, ox)],
            ),
            Direction::East => (
                [at(x, oz), at(y, oy), at(z, ox)],
                [end(x, d, oz), end(y, h, oy), end(z, w, ox)],
            ),
            // South, and vanilla's default arm (up/down).
            _ => (
                [at(x, ox), at(y, oy), at(z, oz)],
                [end(x, w, ox), end(y, h, oy), end(z, d, oz)],
            ),
        };
        // Fast path, the production shape (a positive size): on
        // every axis the far face sits `len - 1 >= 0` past the
        // near face before clamping (`end` vs `at`, or `at` vs
        // `back` on the axis growing backwards), and `clamp` is
        // monotonic, so the corners above already come out
        // ordered — even when a column past the `i32` edge
        // collapses both faces onto it. Routing them through
        // the ordering constructor re-selected all six faces on
        // every structure piece placement; three predictable
        // compares replace those six min/max selections, the
        // same trade `moved`'s fast path makes. A zero or
        // negative size takes the general path below, flip and
        // all, exactly as in vanilla.
        if w > 0 && h > 0 && d > 0 {
            Self { min, max }
        } else {
            Self::new(min, max)
        }
    }

    /// Vanilla `StructurePiece.makeBoundingBox(x, y, z, orientation,
    /// width, height, depth)`: the box of `size` (`[width, height,
    /// depth]`) anchored at `origin`, growing toward positive X/Z;
    /// north/south put width on X and depth on Z, every other
    /// direction (west/east and the vanilla default, up/down) swaps
    /// width and depth between the axes. Unlike [`Self::orient_box`]
    /// the anchor corner never moves — only the axis assignment
    /// changes. A zero or negative size flips through the ordering
    /// constructor exactly as in vanilla. Far faces are computed in
    /// `i64` and clamped once: identical for in-range coordinates,
    /// and at the `i32` edge the face clamps onto the edge instead
    /// of wrapping past it, where the ordering constructor would
    /// flip the wrapped face into a near-full-range box (the raw
    /// `x + width - 1` duplicate in `legacy.rs` does exactly that
    /// in release builds and panics in debug builds). This is the
    /// one canonical copy; structure code must not re-derive it
    /// locally (see the struct docs for the remaining duplicate).
    ///
    /// Caller status: no external caller yet, only this file's
    /// tests; the production path is still the `legacy.rs`
    /// duplicate, so this is not live until the integrator
    /// reroutes it here.
    #[must_use]
    pub fn make_bounding_box(origin: [i32; 3], size: [i32; 3], direction: Direction) -> Self {
        let [w, h, d] = size;
        let [sx, sz] = match direction {
            Direction::North | Direction::South => [w, d],
            _ => [d, w],
        };
        let far = |start: i32, len: i32| {
            (i64::from(start) + i64::from(len) - 1)
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        };
        let far_corner = [far(origin[0], sx), far(origin[1], h), far(origin[2], sz)];
        // Fast path, the production shape (a positive size,
        // on whichever axes width/depth landed): each far
        // face sits `len - 1 >= 0` past its anchor face
        // before clamping, and clamping a value at or past
        // the anchor never lands below it (the anchor itself
        // is in `i32` range), so the corners already come
        // out ordered — even when a face past the `i32` edge
        // collapses onto it. Routing them through the
        // ordering constructor re-selected all six faces on
        // every piece placement; three predictable compares
        // replace those six min/max selections, the same
        // trade `orient_box`'s fast path makes. A zero or
        // negative size takes the general path below, flip
        // and all, exactly as in vanilla.
        if w > 0 && h > 0 && d > 0 {
            Self {
                min: origin,
                max: far_corner,
            }
        } else {
            Self::new(origin, far_corner)
        }
    }

    /// This box with each axis put in order (`min[i] <= max[i]`), the
    /// normalization the vanilla constructor applies to its corners.
    /// Identity on an already-ordered box; an axis inverted by writing the
    /// public fields directly (e.g. a negative padding) is swapped back
    /// rather than treated as empty.
    #[inline]
    fn ordered(self) -> Self {
        Self::new(self.min, self.max)
    }

    /// Whether every axis already satisfies `min[i] <= max[i]`,
    /// i.e. [`Self::ordered`] would be the identity. The fast
    /// paths that only need that fact (hashing, the
    /// [`Self::encapsulating`] fold) pay these three
    /// predictable compares instead of `ordered()`'s six
    /// min/max selections to rebuild the same box.
    #[inline]
    fn is_ordered(&self) -> bool {
        self.min[0] <= self.max[0]
            && self.min[1] <= self.max[1]
            && self.min[2] <= self.max[2]
    }

    /// One axis of [`Self::ordered`]: `(lo, hi)` with `lo <= hi`,
    /// swapping the faces when a direct field write inverted this
    /// axis. The hot predicates below read their boxes through
    /// this instead of normalizing the whole box up front:
    /// `ordered()` pays all six min/max selections (plus, for the
    /// XZ forms, two on the Y axis that never decides) before the
    /// first comparison, even when the X axis alone already
    /// settles the answer — the common case for the per-block
    /// clip test and for collision tests against a box disjoint
    /// on X. Per axis, a settled axis short-circuits the rest,
    /// and an axis that is read costs one predictable
    /// `min <= max` branch instead of two selections. The result
    /// is identical: `axis_lo_hi(i)` is exactly
    /// `(ordered().min[i], ordered().max[i])`, pinned against the
    /// whole-box normalization in the tests.
    #[inline]
    fn axis_lo_hi(&self, i: usize) -> (i32, i32) {
        if self.min[i] <= self.max[i] {
            (self.min[i], self.max[i])
        } else {
            (self.max[i], self.min[i])
        }
    }

    /// Vanilla `move(dx, dy, dz)`, returning the moved box. Each corner
    /// saturates independently at the `i32` edge — the harmonization
    /// every other arithmetic method here uses, and the one the
    /// production wrapper `BoundingBox3::moved` in `src/jigsaw.rs`
    /// documents ("saturating at the coordinate edge") and its tests
    /// pin: a box pushed against the edge collapses onto that face
    /// instead of wrapping inside-out (vanilla `int` move) or silently
    /// refusing the part of the delta past the edge, which left the
    /// box where the caller did not put it and disagreed with the
    /// wrapper. Identical to vanilla for every move that stays in
    /// range, which is every production move (structure pieces are
    /// translated by chunk/height offsets, never near the edge); the
    /// unbounded [`Self::infinite`] clip box is never moved by a
    /// production caller (grep: its only production use is the
    /// unmoved clip box in `crates/horizon-world` `level/growth.rs`).
    #[must_use]
    #[inline]
    pub fn moved(self, d: [i32; 3]) -> Self {
        // Fast path, the production shape (an ordered box):
        // `ordered()` is the identity there, and `saturating_add`
        // is monotonic, so the moved faces come out ordered and
        // the normalization would only re-select the same six
        // faces before the same six saturating adds. Three
        // predictable compares replace those six min/max
        // selections, the same trade `padded_by`'s fast path
        // makes. Any inverted axis takes the general path below.
        if self.min[0] <= self.max[0]
            && self.min[1] <= self.max[1]
            && self.min[2] <= self.max[2]
        {
            return Self {
                min: [
                    self.min[0].saturating_add(d[0]),
                    self.min[1].saturating_add(d[1]),
                    self.min[2].saturating_add(d[2]),
                ],
                max: [
                    self.max[0].saturating_add(d[0]),
                    self.max[1].saturating_add(d[1]),
                    self.max[2].saturating_add(d[2]),
                ],
            };
        }
        let this = self.ordered();
        Self {
            min: [
                this.min[0].saturating_add(d[0]),
                this.min[1].saturating_add(d[1]),
                this.min[2].saturating_add(d[2]),
            ],
            max: [
                this.max[0].saturating_add(d[0]),
                this.max[1].saturating_add(d[1]),
                this.max[2].saturating_add(d[2]),
            ],
        }
    }

    /// Vanilla `isInside(pos)`: inclusive on both faces.
    #[must_use]
    #[inline]
    pub fn is_inside(&self, p: [i32; 3]) -> bool {
        let axis = |i: usize| {
            let (lo, hi) = self.axis_lo_hi(i);
            p[i] >= lo && p[i] <= hi
        };
        axis(0) && axis(1) && axis(2)
    }

    /// The XZ-column form of [`Self::is_inside`]: whether `p`'s column
    /// lies in this box, inclusive on both faces; Y never decides (the
    /// chunk-clip test placement processors apply per block). This is
    /// the one canonical owner; callers must not re-derive the raw
    /// `min`/`max` comparisons locally — reading the public fields
    /// directly treats a box inverted by a field write as empty (every
    /// column outside it), while every method here reads the ordered
    /// form vanilla's constructor would have produced.
    #[must_use]
    #[inline]
    pub fn is_inside_xz(&self, p: [i32; 3]) -> bool {
        // XZ only: the Y faces are never read, let alone ordered.
        let (x_lo, x_hi) = self.axis_lo_hi(0);
        if p[0] < x_lo || p[0] > x_hi {
            return false;
        }
        let (z_lo, z_hi) = self.axis_lo_hi(2);
        p[2] >= z_lo && p[2] <= z_hi
    }

    /// Vanilla `intersects(other)`: inclusive, so touching faces intersect.
    #[must_use]
    #[inline]
    pub fn intersects(&self, other: &Self) -> bool {
        let axis = |i: usize| {
            let (lo, hi) = self.axis_lo_hi(i);
            let (other_lo, other_hi) = other.axis_lo_hi(i);
            hi >= other_lo && lo <= other_hi
        };
        axis(0) && axis(1) && axis(2)
    }

    /// The box common to both boxes, or `None` when they are
    /// disjoint: per axis `max(min) ..= min(max)`, inclusive, so
    /// touching faces intersect in the shared face (span 1 on that
    /// axis) and `intersection(..).is_some()` is exactly
    /// [`Self::intersects`]. Both boxes are read ordered like every
    /// other method, and no arithmetic is done on the faces, so a
    /// face on the `i32` edge needs no clamping. The disjoint case
    /// must not go through the ordering constructor: that would
    /// flip the inverted `max(min) > min(max)` corners back into a
    /// non-empty box covering the gap between the two boxes. This
    /// is the one canonical owner; callers must not re-derive the
    /// `max`/`min` corners locally (see the struct docs for the
    /// remaining duplicate).
    ///
    /// Caller status: no external caller yet, only this file's
    /// tests; the production path is still the raw-corner
    /// duplicate in `mineshaft.rs`, so this is not live until the
    /// integrator reroutes it here.
    #[must_use]
    #[inline]
    pub fn intersection(&self, other: &Self) -> Option<Self> {
        // Per axis, returning `None` on the first disjoint axis
        // instead of normalizing both boxes and computing all
        // three axes before the emptiness test.
        let axis = |i: usize| {
            let (lo, hi) = self.axis_lo_hi(i);
            let (other_lo, other_hi) = other.axis_lo_hi(i);
            let (min, max) = (lo.max(other_lo), hi.min(other_hi));
            (min <= max).then_some((min, max))
        };
        let (x_min, x_max) = axis(0)?;
        let (y_min, y_max) = axis(1)?;
        let (z_min, z_max) = axis(2)?;
        Some(Self {
            min: [x_min, y_min, z_min],
            max: [x_max, y_max, z_max],
        })
    }

    /// Vanilla `intersects(minX, minZ, maxX, maxZ)`: the XZ-column form
    /// (chunk-overlap tests), inclusive so touching faces intersect; Y
    /// never decides. The column bounds are taken as given; this box is
    /// read ordered like every other method. Bounds inverted on either
    /// axis describe an empty column, which intersects nothing — the
    /// raw vanilla comparison formula alone would still report a box
    /// spanning both inverted faces (e.g. the [`Self::infinite`] clip
    /// box) as intersecting that empty column. The production caller
    /// (monument piece hits) passes ordered bounds, so the guard only
    /// fixes the degenerate case.
    #[must_use]
    #[inline]
    pub fn intersects_xz(&self, min_x: i32, min_z: i32, max_x: i32, max_z: i32) -> bool {
        // Direct `i32` form of `intersects_xz_i64`: every bound and
        // face here is already an `i32`, so widening all four bounds
        // (and both faces) to `i64` bought nothing — the `i64` form
        // exists only for `is_close_to_chunk`, whose chunk-column
        // bounds can lie past the `i32` block edge. Same inverted-
        // column guard, same X-first short-circuit, Y never read.
        if min_x > max_x || min_z > max_z {
            return false;
        }
        let (x_lo, x_hi) = self.axis_lo_hi(0);
        if x_hi < min_x || x_lo > max_x {
            return false;
        }
        let (z_lo, z_hi) = self.axis_lo_hi(2);
        z_hi >= min_z && z_lo <= max_z
    }

    /// The XZ-column comparison behind [`Self::is_close_to_chunk`],
    /// in `i64` so chunk-column bounds past
    /// the `i32` block edge stay exact instead of saturating back onto
    /// it. Bounds inverted on either axis are an empty column and
    /// intersect nothing.
    #[inline]
    fn intersects_xz_i64(&self, min_x: i64, min_z: i64, max_x: i64, max_z: i64) -> bool {
        // XZ only: the Y faces are never read, let alone ordered,
        // and an empty (inverted) column or an X miss settles the
        // answer before the Z faces are touched.
        if min_x > max_x || min_z > max_z {
            return false;
        }
        let (x_lo, x_hi) = self.axis_lo_hi(0);
        if i64::from(x_hi) < min_x || i64::from(x_lo) > max_x {
            return false;
        }
        let (z_lo, z_hi) = self.axis_lo_hi(2);
        i64::from(z_hi) >= min_z && i64::from(z_lo) <= max_z
    }

    /// Vanilla `StructurePiece.isCloseToChunk(chunkPos, range)`, whose
    /// whole body is `boundingBox.intersects(chunkPos.getMinBlockX() -
    /// range, chunkPos.getMinBlockZ() - range, chunkPos.getMaxBlockX() +
    /// range, chunkPos.getMaxBlockZ() + range)`: whether this box comes
    /// within `range` blocks (XZ only) of the chunk column `chunk`
    /// (`[chunk_x, chunk_z]`). This is the one canonical owner; structure
    /// code must not re-derive the `bx - range ..= bx + 15 + range`
    /// comparisons locally. The column bounds are computed in `i64` and
    /// compared unclamped: sequentially saturating `chunk * 16` first
    /// would pull a chunk column lying wholly past the `i32` block edge
    /// back onto that edge and report a box there as close, and a large
    /// `range` pulling the near bound back into range would land it one
    /// block off. Identical to vanilla for in-range chunks. A `range`
    /// of -8 or below inverts the widened column bounds
    /// (`bx - range > bx + 15 + range`); that empty column is close to
    /// no box, not even [`Self::infinite`] — the raw vanilla formula
    /// alone would report a box spanning both inverted faces as
    /// close. Production callers pass positive ranges (12 for the
    /// beardifier, the enhanced-terrain reach), so the guard only
    /// fixes the degenerate case; `range == -7` still leaves the
    /// two-column-wide strip `bx + 7 ..= bx + 8`.
    #[must_use]
    #[inline]
    pub fn is_close_to_chunk(&self, chunk: [i32; 2], range: i32) -> bool {
        // No explicit `range < -7` guard: at -8 or below the widened
        // bounds below invert, and the shared comparison treats an
        // inverted column as empty (see the docs above).
        let (bx, bz, range) = (
            i64::from(chunk[0]) * 16,
            i64::from(chunk[1]) * 16,
            i64::from(range),
        );
        self.intersects_xz_i64(bx - range, bz - range, bx + 15 + range, bz + 15 + range)
    }

    /// Vanilla `intersects(chunkPos.getMinBlockX(), chunkPos
    /// .getMinBlockZ(), chunkPos.getMaxBlockX(), chunkPos
    /// .getMaxBlockZ())`: whether this box intersects the XZ column of
    /// chunk `chunk` (`[chunk_x, chunk_z]`), inclusive so touching the
    /// column face counts; Y never decides. This is the one canonical
    /// owner; callers must not re-derive `chunk * 16 ..= chunk * 16 + 15`
    /// locally — in `i32` that product overflows (panics in debug, wraps
    /// in release) for a chunk past `i32::MAX / 16`, pulling its column
    /// back into range and reporting far-away boxes as intersecting it.
    /// Delegates to [`Self::is_close_to_chunk`] with range 0, whose
    /// `i64` column bounds stay exact at the edge.
    #[must_use]
    #[inline]
    pub fn intersects_chunk(&self, chunk: [i32; 2]) -> bool {
        self.is_close_to_chunk(chunk, 0)
    }

    /// Vanilla `ChunkGenerator.getWritableArea(chunk)`: the chunk
    /// column of `chunk` (`[chunk_x, chunk_z]`) over the writable Y
    /// range `min_y + 1 ..= min_y + height - 1` (the chunk's minimum
    /// Y + 1 to its maximum Y) — the clip box structure placement
    /// applies per chunk. This is the one canonical owner; placement
    /// code must not re-derive `chunk * 16 ..= chunk * 16 + 15`
    /// locally (see the struct docs for the two remaining
    /// duplicates). Faces are computed in `i64` and clamped once,
    /// like [`Self::orient_box`]: identical for in-range chunks, and
    /// a chunk column past the `i32` block edge collapses onto that
    /// edge face instead of wrapping back into range (plain `i32`
    /// `chunk * 16` panics in debug and wraps in release, and the
    /// ordering constructor then flips the wrapped column into a
    /// near-full-range box). A `height` of 1 or below inverts the Y
    /// faces and flips back into order exactly as in vanilla.
    ///
    /// Caller status: live — the `ChunkPos` adapter
    /// `writable_chunk_box` in `src/live48/generator_structures.rs`
    /// delegates here and has production callers in that module's
    /// chunk placement and in `stamp_structure_cells` in
    /// `src/structures.rs`. One duplicate remains, the plain
    /// `center.x * 16` box in `generator_decoration.rs` (see the
    /// struct docs); this file is not yet the one output owner
    /// until the integrator reroutes that caller here.
    #[must_use]
    pub fn writable_chunk_box(chunk: [i32; 2], min_y: i32, height: i32) -> Self {
        let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        // Only the Y faces can be inverted (a `height` of 1 or
        // below): `bx < bx + 15` and `bz < bz + 15`, and `clamp`
        // is monotonic, so the X/Z faces come out ordered even
        // when a column past the `i32` edge collapses onto it.
        // Routing all three axes through the ordering
        // constructor re-selected those four faces on every
        // per-chunk clip box; order Y alone and construct
        // directly. Identical result, Y flip included, pinned
        // against the ordering-constructor form in the tests.
        let (y_a, y_b) = (
            clamp(i64::from(min_y) + 1),
            clamp(i64::from(min_y) + i64::from(height) - 1),
        );
        // Fast path, the production shape (a chunk column
        // inside the `i32` block range, i.e. each chunk
        // coordinate in `-134_217_728..=134_217_727`): there
        // `chunk * 16` and `chunk * 16 + 15` already fit an
        // `i32`, so the four `i64` clamps on the X/Z faces
        // below are the identity — eight min/max selections
        // and two `i64` multiplies paid on every per-chunk
        // clip box to recompute the input. The range test is
        // one OR: shifting each coordinate up by `2^27` maps
        // the in-range interval onto `0..2^28`, and the OR of
        // the two shifted values stays below `2^28` exactly
        // when both do (a coordinate outside the interval
        // sets a bit at or above `2^28` in the OR). The
        // `i32` faces cannot overflow on this path:
        // `-134_217_728 * 16` is `i32::MIN` and
        // `134_217_727 * 16 + 15` is `i32::MAX`. A column
        // past either edge takes the general path below,
        // collapse onto the edge face included.
        if ((chunk[0] as u32).wrapping_add(134_217_728)
            | (chunk[1] as u32).wrapping_add(134_217_728))
            <= 268_435_455
        {
            let (bx, bz) = (chunk[0] * 16, chunk[1] * 16);
            return Self {
                min: [bx, y_a.min(y_b), bz],
                max: [bx + 15, y_a.max(y_b), bz + 15],
            };
        }
        let (bx, bz) = (i64::from(chunk[0]) * 16, i64::from(chunk[1]) * 16);
        Self {
            min: [clamp(bx), y_a.min(y_b), clamp(bz)],
            max: [clamp(bx + 15), y_a.max(y_b), clamp(bz + 15)],
        }
    }

    /// Whether `other` lies wholly inside this box (the container half of
    /// jigsaw `Free.fits`); inclusive on both faces.
    #[must_use]
    #[inline]
    pub fn contains(&self, other: &Self) -> bool {
        let axis = |i: usize| {
            let (lo, hi) = self.axis_lo_hi(i);
            let (other_lo, other_hi) = other.axis_lo_hi(i);
            other_lo >= lo && other_hi <= hi
        };
        axis(0) && axis(1) && axis(2)
    }

    /// Vanilla `encapsulate(other)`: grow in place to also cover `other`.
    #[inline]
    pub fn encapsulate(&mut self, other: &Self) {
        // Fast path, the production shape (both boxes ordered):
        // both `ordered()` calls are the identity there, so
        // normalizing first re-selects all twelve faces before
        // the six-selection merge. Six predictable compares
        // replace those twelve min/max selections, the same
        // trade `padded_by`'s fast path makes. Any inverted
        // axis on either side takes the general path below.
        if self.min[0] <= self.max[0]
            && self.min[1] <= self.max[1]
            && self.min[2] <= self.max[2]
            && other.min[0] <= other.max[0]
            && other.min[1] <= other.max[1]
            && other.min[2] <= other.max[2]
        {
            self.encapsulate_ordered(*other);
            return;
        }
        *self = self.ordered();
        self.encapsulate_ordered(other.ordered());
    }

    /// [`Self::encapsulate`] for boxes already known ordered: `self`
    /// by the caller, `other` by construction. The fold accumulators
    /// in [`Self::encapsulating`] / [`Self::encapsulating_positions`]
    /// start ordered and only ever move `min` down / `max` up, so
    /// they stay ordered across every step; routing each step back
    /// through `encapsulate` re-ordered that accumulator (and, for a
    /// position, built and ordered a one-block box) on every element
    /// — 24 min/max selections per extra position (one-block
    /// constructor, two `ordered` normalizations, the merge) where
    /// the merge alone needs 6, and 18 per extra box where 12 do.
    #[inline]
    fn encapsulate_ordered(&mut self, other: Self) {
        self.min = [
            self.min[0].min(other.min[0]),
            self.min[1].min(other.min[1]),
            self.min[2].min(other.min[2]),
        ];
        self.max = [
            self.max[0].max(other.max[0]),
            self.max[1].max(other.max[1]),
            self.max[2].max(other.max[2]),
        ];
    }

    /// Vanilla `encapsulate(pos)`: grow in place to also cover the
    /// single block position `p` (the `BlockPos` overload of
    /// [`Self::encapsulate`]: `minX = Math.min(minX, pos.getX())`, etc.).
    ///
    /// Test-only: the production fold
    /// ([`Self::encapsulating_positions`]) grows its already-ordered
    /// accumulator through `encapsulate_position_ordered` directly,
    /// so this re-ordering form has no production caller and was
    /// dead code (a `dead_code` warning) in non-test builds. The
    /// tests keep it as the naive per-step reference fold.
    #[cfg(test)]
    fn encapsulate_position(&mut self, p: [i32; 3]) {
        *self = self.ordered();
        self.encapsulate_position_ordered(p);
    }

    /// `encapsulate_position` for a `self` already known
    /// ordered (see [`Self::encapsulate_ordered`]): exactly vanilla's
    /// per-axis min/max against the point, with no one-block box
    /// built or ordered.
    #[inline]
    fn encapsulate_position_ordered(&mut self, p: [i32; 3]) {
        self.min = [
            self.min[0].min(p[0]),
            self.min[1].min(p[1]),
            self.min[2].min(p[2]),
        ];
        self.max = [
            self.max[0].max(p[0]),
            self.max[1].max(p[1]),
            self.max[2].max(p[2]),
        ];
    }

    /// The smallest box covering every box in `boxes`, or `None` when
    /// there are none (vanilla `encapsulatingPositions`, over boxes).
    ///
    /// Caller status (grep over `src/` and `crates/`): the only external
    /// callers are the `pub fn assembly_bounds` wrapper in
    /// `src/jigsaw.rs` and the `pub fn overlay_bounds` wrapper in
    /// `src/structures.rs`, whose own callers are test-only, so this
    /// has no production output effect today; the production union of
    /// piece boxes is the duplicate `union` in `crates/horizon-world`
    /// `worldgen/structure/temple.rs` (see the struct docs). It cannot
    /// be `cfg(test)`-demoted from this file alone — those wrappers are
    /// production-compiled code in another crate and would stop
    /// compiling — so it stays `pub` until they are demoted there and
    /// `union` is rerouted here. (The position form,
    /// [`Self::encapsulating_positions`], does have a production caller
    /// in `crates/horizon-world` structure placement.)
    #[must_use]
    pub fn encapsulating(boxes: impl IntoIterator<Item = Self>) -> Option<Self> {
        let mut iter = boxes.into_iter();
        let first = iter.next()?;
        // `out` starts ordered and stays ordered across the
        // fold; an element a field write inverted is the
        // only one that needs normalizing. The production
        // element is already ordered, where `ordered()` is
        // the identity and only re-selects the same six
        // faces before the six-selection merge — three
        // predictable compares per box replace those six
        // min/max selections, the same trade `encapsulate`'s
        // fast path makes.
        let mut out = if first.is_ordered() {
            first
        } else {
            first.ordered()
        };
        for b in iter {
            out.encapsulate_ordered(if b.is_ordered() { b } else { b.ordered() });
        }
        Some(out)
    }

    /// Vanilla `encapsulatingPositions(positions)`: smallest box covering
    /// every position, or `None` when there are none — vanilla's own body:
    /// seed with the one-block box at the first position (its
    /// `BoundingBox(BlockPos)` constructor), then `encapsulate(pos)` each
    /// remaining position. This is the one canonical owner; placement code
    /// must not re-derive min/max locally.
    #[must_use]
    pub fn encapsulating_positions(
        positions: impl IntoIterator<Item = [i32; 3]>,
    ) -> Option<Self> {
        let mut iter = positions.into_iter();
        let first = iter.next()?;
        // The one-block seed is already ordered, and stays so.
        let mut out = Self {
            min: first,
            max: first,
        };
        for p in iter {
            out.encapsulate_position_ordered(p);
        }
        Some(out)
    }

    /// Vanilla `inflatedBy(x, y, z)`. A negative amount shrinks the box
    /// and, past the centre, the ordering constructor flips it back —
    /// exactly the vanilla result.
    ///
    /// Caller status (grep over `src/` and `crates/`): no direct
    /// external production caller — the only external caller is the
    /// `pub` three-argument `BoundingBox3::inflated` wrapper in
    /// `src/jigsaw.rs`, whose own callers are test-only. It is live
    /// indirectly all the same: [`Self::inflated`], which delegates
    /// here, has production callers in `crates/horizon-world`
    /// structure placement (`enhanced_terrain.rs`, `start.rs`), so
    /// this does have a production output effect today and cannot
    /// be demoted while `inflated` stays `pub` and live; demoting
    /// it would also break that production-compiled wrapper in
    /// another crate, so it stays `pub`.
    #[must_use]
    #[inline]
    pub fn inflated_by(self, d: [i32; 3]) -> Self {
        self.padded_by(d, d)
    }

    /// Asymmetric [`Self::inflated_by`]: the min face moves down
    /// by `low`, the max face up by `high`, per axis — the
    /// terrain-adaptation padding shape (`[px, bottom, pz]` /
    /// `[px, top, pz]`), where the Y padding differs above and
    /// below the piece and no single `inflatedBy` amount spells
    /// it. A negative amount shrinks that face and, past the
    /// centre, the ordering constructor flips it back, exactly
    /// as in [`Self::inflated_by`]; faces saturate at the `i32`
    /// edge instead of wrapping (the raw field-write duplicate
    /// in `enhanced_terrain.rs` panics in debug and wraps in
    /// release there, and leaves a negative-padding box
    /// inverted). This is the one canonical owner;
    /// [`Self::inflated_by`] delegates here, so the live
    /// [`Self::inflated`] path runs through it, and placement
    /// code must not re-derive the raw `min -=`/`max +=` field
    /// writes locally (see the struct docs for the remaining
    /// duplicate; the band arm there, which replaces the Y
    /// faces outright instead of padding them, is
    /// [`Self::with_y_band`]).
    #[must_use]
    pub fn padded_by(self, low: [i32; 3], high: [i32; 3]) -> Self {
        // Fast path, the production shape (an ordered box, a
        // non-negative padding — every `inflated` amount and the
        // terrain-adaptation padding): `ordered()` is the identity
        // on an ordered box, and a non-negative padding only moves
        // the min face down and the max face up (saturating ops
        // included), so the result is already ordered and the
        // ordering constructor would only re-select the same faces
        // — 12 min/max selections to recompute the input. The sign
        // test is one OR: the result is negative iff any amount is.
        // Any negative amount or inverted axis takes the general
        // path below, flip and all.
        if (low[0] | low[1] | low[2] | high[0] | high[1] | high[2]) >= 0
            && self.min[0] <= self.max[0]
            && self.min[1] <= self.max[1]
            && self.min[2] <= self.max[2]
        {
            return Self {
                min: [
                    self.min[0].saturating_sub(low[0]),
                    self.min[1].saturating_sub(low[1]),
                    self.min[2].saturating_sub(low[2]),
                ],
                max: [
                    self.max[0].saturating_add(high[0]),
                    self.max[1].saturating_add(high[1]),
                    self.max[2].saturating_add(high[2]),
                ],
            };
        }
        let this = self.ordered();
        Self::new(
            [
                this.min[0].saturating_sub(low[0]),
                this.min[1].saturating_sub(low[1]),
                this.min[2].saturating_sub(low[2]),
            ],
            [
                this.max[0].saturating_add(high[0]),
                this.max[1].saturating_add(high[1]),
                this.max[2].saturating_add(high[2]),
            ],
        )
    }

    /// This box with its Y faces replaced outright by the band
    /// `min_y + bottom ..= min_y + top` above its own floor —
    /// the terrain-adaptation band shape, where the kernel
    /// measures from a fixed slice of the piece instead of its
    /// whole height and no padding amount spells it (the X/Z
    /// faces are untouched; compose with [`Self::padded_by`]
    /// for those). A band with `bottom > top` flips back
    /// into order instead of leaving the box inverted, and
    /// the faces are computed in `i64` and
    /// clamped once, like [`Self::orient_box`]: identical for
    /// in-range bands, and at the `i32` edge a face clamps
    /// onto the edge instead of wrapping (the former raw
    /// field-write duplicate in `enhanced_terrain.rs`
    /// panicked in debug and wrapped in release there, the
    /// band coming from unvalidated JSON). This is the one
    /// canonical owner; placement code must not re-derive
    /// the raw `min[1] = floor + bottom` /
    /// `max[1] = floor + top` field writes locally.
    ///
    /// Caller status: live — the band arm of `piece_box` in
    /// `crates/horizon-world`
    /// `worldgen/structure/enhanced_terrain.rs` composes
    /// `moved`, [`Self::padded_by`] and this, exactly the
    /// reroute the struct docs prescribed; only that
    /// function's no-band arm still writes fields raw (the
    /// sixth duplicate there).
    #[must_use]
    pub fn with_y_band(self, bottom: i32, top: i32) -> Self {
        // Only the floor and the untouched X/Z faces are read,
        // so normalize just those: `axis_lo_hi` per untouched
        // axis and the low Y face, then order the two band
        // faces alone. The previous form normalized the whole
        // box with `ordered()` (six min/max selections,
        // including the Y high face nothing reads) and routed
        // the result through the ordering constructor (six
        // more, re-selecting the already-ordered X/Z faces) on
        // every band piece. Identical raw fields: the X/Z
        // faces come out ordered from `axis_lo_hi`, the floor
        // is `ordered().min[1]`, and ordering the band faces
        // here is the constructor's Y selection, flip and
        // clamp included — pinned against that form in the
        // tests.
        let (x_lo, x_hi) = self.axis_lo_hi(0);
        let (z_lo, z_hi) = self.axis_lo_hi(2);
        let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        let floor = i64::from(self.min[1].min(self.max[1]));
        let (y_a, y_b) = (
            clamp(floor + i64::from(bottom)),
            clamp(floor + i64::from(top)),
        );
        Self {
            min: [x_lo, y_a.min(y_b), z_lo],
            max: [x_hi, y_a.max(y_b), z_hi],
        }
    }

    /// Vanilla `inflatedBy(xz, y)`: one amount for X/Z, one for Y.
    #[must_use]
    #[inline]
    pub fn inflated(self, xz: i32, y: i32) -> Self {
        self.inflated_by([xz, y, xz])
    }

    /// Vanilla `getXSpan`/`getYSpan`/`getZSpan`: inclusive size per axis.
    /// Saturates at `i32::MAX` for a near-full-range axis, whose true
    /// span does not fit an `i32`.
    #[must_use]
    #[inline]
    pub fn span(&self) -> [i32; 3] {
        // Per axis through `axis_lo_hi` (one predictable
        // `min <= max` branch on the always-ordered production
        // box) instead of `ordered()`'s six min/max selections
        // to rebuild a box whose faces are then only subtracted;
        // many callers read only `span()[1]`, so the saved
        // selections are paid on every height gate. Identical
        // result, saturation included: `axis_lo_hi(i)` is
        // `(ordered().min[i], ordered().max[i])`. The span
        // itself is one `u32` subtraction plus one `min`
        // selection, like [`Self::center`]'s exact `u32` face
        // difference: with `lo <= hi`, `diff = hi - lo` is exact
        // in `0..=2^32 - 1` as a wrapping `u32` subtraction, and
        // the saturating span `min(diff + 1, i32::MAX)` is
        // `min(diff, i32::MAX - 1) + 1` (the `+ 1` then tops
        // out at `i32::MAX`, so the cast back is exact) —
        // where `hi.saturating_sub(lo).saturating_add(1)` paid
        // a saturating selection for each of the two steps.
        let axis = |i: usize| {
            let (lo, hi) = self.axis_lo_hi(i);
            ((hi as u32).wrapping_sub(lo as u32).min(i32::MAX as u32 - 1) + 1) as i32
        };
        [axis(0), axis(1), axis(2)]
    }

    /// Inclusive block count (`span` product over the three axes).
    /// Computed from exact `i64` axis lengths rather than [`Self::span`]
    /// (which saturates each axis at `i32::MAX`), and saturating at
    /// `i64::MAX` for a near-full-range box whose true volume does not
    /// fit an `i64`; exact for every in-range box.
    ///
    /// Caller status (grep over `src/` and `crates/`): the only external
    /// caller is the `pub` wrapper `BoundingBox3::volume` in
    /// `src/jigsaw.rs`, whose own callers are test-only, so this has no
    /// production output effect today. It cannot be `cfg(test)`-demoted
    /// from this file alone — that wrapper is production-compiled code in
    /// another crate and would stop compiling — so it stays `pub` until
    /// the wrapper itself is demoted there.
    #[must_use]
    #[inline]
    pub fn volume(&self) -> i64 {
        // No ordering normalization is needed (or paid for):
        // an axis length `|max - min| + 1` is symmetric under
        // swapping an inverted axis's faces, like
        // [`Self::midpoint_xz`]'s face sum, so the raw fields
        // give the ordered form's lengths exactly and
        // `ordered()`'s six selections (plus the range fold's
        // indexing) are dropped. The `i64` difference's
        // magnitude is at most `2^32 - 1`, so `abs` cannot
        // overflow.
        let len = |i: usize| {
            (i64::from(self.max[i]) - i64::from(self.min[i])).abs() + 1
        };
        len(0).saturating_mul(len(1)).saturating_mul(len(2))
    }

    /// Vanilla `getCenter()`: `min + span / 2` per axis (truncating, so
    /// an even span centres one block above the geometric middle).
    /// Exact at the `i32` edge (a full-range box centres at 0) without
    /// overflowing; identical to vanilla for in-range boxes.
    #[must_use]
    #[inline]
    pub fn center(&self) -> [i32; 3] {
        // Per axis through `axis_lo_hi`, like [`Self::span`]:
        // the centre needs the low face (it is not
        // swap-symmetric on an even span), but not a rebuilt
        // ordered box. No `i64` division either: with
        // `diff = hi - lo` in `0..=2^32 - 1` (exact as a wrapping
        // `u32` subtraction once `lo <= hi`), `span / 2` is
        // `(diff + 1) / 2 = (diff >> 1) + (diff & 1)` — the
        // `diff + 1` form would overflow `u32` on a full-range
        // axis, this one tops out at `2^31`, whose `as i32` bit
        // pattern `wrapping_add` applies exactly (`i32::MIN`
        // centre-shifted by `2^31` is 0).
        let axis = |i: usize| {
            let (lo, hi) = self.axis_lo_hi(i);
            let diff = (hi as u32).wrapping_sub(lo as u32);
            lo.wrapping_add(((diff >> 1) + (diff & 1)) as i32)
        };
        [axis(0), axis(1), axis(2)]
    }

    /// The XZ midpoint vanilla jigsaw start placement derives from
    /// the start piece's box, `(minX + maxX) / 2` and
    /// `(minZ + maxZ) / 2` (truncating toward zero, as Java `int`
    /// division does), for the column whose height/biome the start
    /// is placed against; Y never decides. This is deliberately
    /// not [`Self::center`]: `getCenter` is `min + span / 2`, one
    /// block above this midpoint on an even span, so the two
    /// disagree exactly where a start box has an even width or
    /// depth. Computed in `i64` so the face sum stays exact at
    /// the `i32` edge, where the raw `i32` duplicates (see the
    /// struct docs) panic in debug and wrap the midpoint to the
    /// opposite side of the world in release; identical to
    /// vanilla for every in-range box. No ordering normalization
    /// is needed (or paid for) here: the face sum is symmetric
    /// under swapping an inverted axis's faces, so the raw
    /// fields give the ordered form's midpoint exactly, and the
    /// Y faces are never read. This is the one canonical owner;
    /// placement code must not re-derive the raw sums locally.
    ///
    /// Caller status: no external caller yet, only this file's
    /// tests; the production paths are still the three raw-sum
    /// duplicates in the struct docs, so this is not live until
    /// the integrator reroutes them here.
    #[must_use]
    #[inline]
    pub fn midpoint_xz(&self) -> [i32; 2] {
        let axis = |i: usize| ((i64::from(self.min[i]) + i64::from(self.max[i])) / 2) as i32;
        [axis(0), axis(2)]
    }

    /// The eight corners, min/max per axis in X-major order.
    #[must_use]
    #[inline]
    pub fn corners(&self) -> [[i32; 3]; 8] {
        // Per axis through `axis_lo_hi`, like [`Self::span`],
        // instead of rebuilding the ordered box first.
        let (x_lo, x_hi) = self.axis_lo_hi(0);
        let (y_lo, y_hi) = self.axis_lo_hi(1);
        let (z_lo, z_hi) = self.axis_lo_hi(2);
        [
            [x_lo, y_lo, z_lo],
            [x_lo, y_lo, z_hi],
            [x_lo, y_hi, z_lo],
            [x_lo, y_hi, z_hi],
            [x_hi, y_lo, z_lo],
            [x_hi, y_lo, z_hi],
            [x_hi, y_hi, z_lo],
            [x_hi, y_hi, z_hi],
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::BoundingBox;
    use crate::geometry::Direction;

    #[test]
    fn constructors_order_corners_per_axis() {
        let b = BoundingBox::new([5, -1, 10], [-2, 3, 10]);
        assert_eq!(b.min, [-2, -1, 10]);
        assert_eq!(b.max, [5, 3, 10]);
        assert_eq!(BoundingBox::from_corners(b.max, b.min), b);
        // No `Default` impl (see the struct docs): the origin box is
        // spelled through the ordering constructor.
        assert_eq!(BoundingBox::new([0; 3], [0; 3]).span(), [1; 3]);
    }

    #[test]
    fn orient_box_matches_vanilla_per_direction() {
        // Vanilla orientBox(100, 64, 200, 1, 2, 3, 5, 4, 7, dir).
        let (origin, offset, size) = ([100, 64, 200], [1, 2, 3], [5, 4, 7]);
        let cases = [
            (Direction::North, [101, 66, 197], [105, 69, 203], [5, 4, 7]),
            (Direction::South, [101, 66, 203], [105, 69, 209], [5, 4, 7]),
            // West/east swap width/depth between X and Z.
            (Direction::West, [97, 66, 201], [103, 69, 205], [7, 4, 5]),
            (Direction::East, [103, 66, 201], [109, 69, 205], [7, 4, 5]),
            // Vanilla's default arm: up/down orient like south.
            (Direction::Up, [101, 66, 203], [105, 69, 209], [5, 4, 7]),
            (Direction::Down, [101, 66, 203], [105, 69, 209], [5, 4, 7]),
        ];
        for (dir, min, max, span) in cases {
            let b = BoundingBox::orient_box(origin, offset, size, dir);
            assert_eq!((b.min, b.max), (min, max), "{dir:?}");
            assert_eq!(b.span(), span, "{dir:?}");
        }
        // Negative offsets (stronghold's [-1, -1, 0] collision probe).
        let b = BoundingBox::orient_box([10, 20, 30], [-1, -1, 0], [5, 5, 4], Direction::North);
        assert_eq!((b.min, b.max), ([9, 19, 27], [13, 23, 30]));
        // Zero width flips through the ordering constructor, as vanilla.
        let b = BoundingBox::orient_box([0; 3], [0; 3], [0, 1, 1], Direction::South);
        assert_eq!((b.min, b.max, b.span()), ([-1, 0, 0], [0, 0, 0], [2, 1, 1]));
        // Saturating at the i32 edge: clamps instead of wrapping inverted.
        let b = BoundingBox::orient_box(
            [i32::MAX, 0, 0],
            [1, 0, 0],
            [5, 1, 1],
            Direction::South,
        );
        assert_eq!((b.min[0], b.max[0]), (i32::MAX, i32::MAX));
        // Intermediate overflow pulled back in range by the offset stays
        // exact: [MAX - 10, MAX - 6], span 5 (sequential saturation
        // would collapse it to span 2).
        let b = BoundingBox::orient_box(
            [i32::MAX, 0, i32::MIN],
            [-10, 0, 10],
            [5, 1, 5],
            Direction::North,
        );
        assert_eq!(
            (b.min, b.max, b.span()),
            ([i32::MAX - 10, 0, i32::MIN + 6], [i32::MAX - 6, 0, i32::MIN + 10], [5, 1, 5])
        );
    }

    #[test]
    fn orient_box_positive_size_fast_path_matches_the_ordering_constructor() {
        // Regression for the positive-size fast path: it
        // constructs the box directly instead of routing the
        // corners through the ordering constructor, on the
        // claim that a positive size leaves every axis's near
        // face at or below its far face (clamp included). Pin
        // the raw fields — `PartialEq` reads the ordered form
        // and would hide an inverted fast-path result —
        // against the previous form spelled out (the vanilla
        // corners through `BoundingBox::new`), over every
        // direction, origins/offsets on the `i32` edge where
        // both faces collapse onto it, and sizes crossing zero
        // on each axis in turn (the general path's flip),
        // including a size on the edge itself.
        let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        for dir in Direction::ALL {
            for origin in [
                [0, 64, 0],
                [100, 64, 200],
                [i32::MAX - 2, i32::MIN + 2, i32::MAX - 2],
                [i32::MIN + 2, i32::MAX - 2, i32::MIN + 2],
            ] {
                for offset in [[0, 0, 0], [-1, 2, -3], [3, -2, 1]] {
                    for size in [
                        [1, 1, 1],
                        [5, 4, 7],
                        [0, 1, 1],
                        [1, 0, 1],
                        [1, 1, 0],
                        [-2, 3, 4],
                        [3, -2, 4],
                        [3, 4, -2],
                        [i32::MAX, 1, 1],
                        [1, i32::MIN, 1],
                    ] {
                        let [x, y, z] = origin;
                        let [ox, oy, oz] = offset;
                        let [w, h, d] = size;
                        let at = |start: i32, off: i32| {
                            clamp(i64::from(start) + i64::from(off))
                        };
                        let end = |start: i32, len: i32, off: i32| {
                            clamp(i64::from(start) + i64::from(len) - 1 + i64::from(off))
                        };
                        let back = |start: i32, len: i32, off: i32| {
                            clamp(i64::from(start) - i64::from(len) + 1 + i64::from(off))
                        };
                        let (a, b) = match dir {
                            Direction::North => (
                                [at(x, ox), at(y, oy), back(z, d, oz)],
                                [end(x, w, ox), end(y, h, oy), at(z, oz)],
                            ),
                            Direction::West => (
                                [back(x, d, oz), at(y, oy), at(z, ox)],
                                [at(x, oz), end(y, h, oy), end(z, w, ox)],
                            ),
                            Direction::East => (
                                [at(x, oz), at(y, oy), at(z, ox)],
                                [end(x, d, oz), end(y, h, oy), end(z, w, ox)],
                            ),
                            _ => (
                                [at(x, ox), at(y, oy), at(z, oz)],
                                [end(x, w, ox), end(y, h, oy), end(z, d, oz)],
                            ),
                        };
                        let expected = BoundingBox::new(a, b);
                        let got = BoundingBox::orient_box(origin, offset, size, dir);
                        assert_eq!(
                            (got.min, got.max),
                            (expected.min, expected.max),
                            "{dir:?} {origin:?} {offset:?} {size:?}"
                        );
                        // The fast path's own claim, raw: a
                        // positive size never leaves an axis
                        // inverted, edge collapse included.
                        if size.iter().all(|&len| len > 0) {
                            assert!(
                                got.min[0] <= got.max[0]
                                    && got.min[1] <= got.max[1]
                                    && got.min[2] <= got.max[2],
                                "{dir:?} {origin:?} {offset:?} {size:?} {got:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn make_bounding_box_matches_vanilla_per_direction() {
        // Vanilla makeBoundingBox(100, 64, 200, dir, 5, 4, 7): the
        // anchor corner is fixed; only width/depth swap axes.
        let (origin, size) = ([100, 64, 200], [5, 4, 7]);
        for dir in [Direction::North, Direction::South] {
            let b = BoundingBox::make_bounding_box(origin, size, dir);
            assert_eq!((b.min, b.max, b.span()), (origin, [104, 67, 206], size), "{dir:?}");
        }
        // West/east and vanilla's default arm (up/down) swap width/depth.
        for dir in [
            Direction::West,
            Direction::East,
            Direction::Up,
            Direction::Down,
        ] {
            let b = BoundingBox::make_bounding_box(origin, size, dir);
            assert_eq!(
                (b.min, b.max, b.span()),
                (origin, [106, 67, 204], [7, 4, 5]),
                "{dir:?}"
            );
        }
        // Zero width flips through the ordering constructor, as vanilla.
        let b = BoundingBox::make_bounding_box([0; 3], [0, 1, 1], Direction::South);
        assert_eq!((b.min, b.max, b.span()), ([-1, 0, 0], [0, 0, 0], [2, 1, 1]));
        // At the i32 edge the far face clamps onto the edge; the raw
        // `x + width - 1` duplicate wraps it negative and the ordering
        // constructor flips that into a near-full-range box.
        let b = BoundingBox::make_bounding_box(
            [i32::MAX - 1, 0, i32::MIN],
            [5, 1, 5],
            Direction::South,
        );
        assert_eq!(
            (b.min, b.max),
            ([i32::MAX - 1, 0, i32::MIN], [i32::MAX, 0, i32::MIN + 4])
        );
    }

    #[test]
    fn ordered_normalizes_an_inverted_box() {
        // Direct field writes (negative padding) can invert axes; ordered()
        // swaps each back, and every method reads the box that way.
        let inverted = BoundingBox {
            min: [5, 3, 10],
            max: [-2, -1, 10],
        };
        let b = BoundingBox::new([-2, -1, 10], [5, 3, 10]);
        assert_eq!(inverted.ordered(), b);
        assert_eq!(b.ordered(), b);
        assert_eq!(inverted.ordered().ordered(), b);
        assert!(inverted.is_inside([0, 0, 10]) && !inverted.is_inside([6, 0, 10]));
        assert!(inverted.intersects(&b) && inverted.contains(&b) && b.contains(&inverted));
        assert_eq!(inverted.span(), b.span());
        assert_eq!(inverted.center(), b.center());
        // Equality and hashing also read the ordered form.
        assert_eq!(inverted, b);
        let hash = |b: &BoundingBox| {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            b.hash(&mut h);
            h.finish()
        };
        assert_eq!(hash(&inverted), hash(&b));
        // The packed per-axis hash still distinguishes every
        // face: moving any one of the six by one block (the
        // box staying ordered) changes the hash.
        for i in 0..3 {
            let mut lo = b;
            lo.min[i] += 1;
            assert_ne!(hash(&lo), hash(&b), "min[{i}]");
            let mut hi = b;
            hi.max[i] += 1;
            assert_ne!(hash(&hi), hash(&b), "max[{i}]");
        }
        assert_ne!(inverted, BoundingBox::new([-2, -1, 10], [5, 3, 11]));
        // Debug reads the ordered form too, in the derived format.
        assert_eq!(format!("{inverted:?}"), format!("{b:?}"));
        assert_eq!(
            format!("{b:?}"),
            "BoundingBox { min: [-2, -1, 10], max: [5, 3, 10] }"
        );
        assert_eq!(inverted.corners(), b.corners());
        assert_eq!(inverted.moved([1, 1, 1]), b.moved([1, 1, 1]));
        assert_eq!(inverted.inflated(1, 1), b.inflated(1, 1));
        let mut grown = inverted;
        grown.encapsulate(&BoundingBox::new([10, 10, 10], [10, 10, 10]));
        assert_eq!(grown, BoundingBox::new([-2, -1, 10], [10, 10, 10]));
        assert_eq!(BoundingBox::encapsulating([inverted]), Some(b));
    }

    #[test]
    fn inclusive_predicates_touching_faces_count() {
        // Structure collision callers (end_city/fortress) rely on a shared
        // face counting as an intersection, not a miss.
        let a = BoundingBox::new([0, 0, 0], [4, 4, 4]);
        let touching = BoundingBox::new([4, 1, 1], [8, 3, 3]);
        let apart = BoundingBox::new([5, 0, 0], [8, 4, 4]);
        assert!(a.intersects(&touching) && touching.intersects(&a));
        assert!(!a.intersects(&apart));
        assert!(a.is_inside([0, 4, 2]) && !a.is_inside([5, 4, 2]));
        // XZ-column form: faces inclusive, Y never decides, and an
        // inverted box reads ordered instead of as empty.
        assert!(a.is_inside_xz([0, 999, 4]) && a.is_inside_xz([4, -999, 0]));
        assert!(!a.is_inside_xz([5, 0, 2]) && !a.is_inside_xz([2, 0, -1]));
        let inverted = BoundingBox {
            min: [4, 4, 4],
            max: [0, 0, 0],
        };
        assert!(inverted.is_inside_xz([2, 999, 2]) && !inverted.is_inside_xz([5, 0, 2]));
        assert!(a.contains(&BoundingBox::new([0, 1, 1], [4, 4, 4])));
        assert!(!a.contains(&touching));
        // XZ-column form: touching the chunk face counts, Y never decides.
        assert!(a.intersects_xz(4, 4, 19, 19) && a.intersects_xz(-15, -15, 0, 0));
        assert!(!a.intersects_xz(5, 0, 20, 15) && !a.intersects_xz(0, 5, 15, 20));
        assert!(BoundingBox::new([0, 100, 0], [4, 104, 4]).intersects_xz(0, 0, 15, 15));
        // Inverted column bounds are an empty column: not even the
        // infinite clip box, which spans both inverted faces and so
        // satisfied the raw comparison formula, intersects it. A
        // degenerate single-column bound still intersects.
        assert!(!BoundingBox::infinite().intersects_xz(8, 0, 2, 15));
        assert!(!BoundingBox::infinite().intersects_xz(0, 8, 15, 2));
        assert!(BoundingBox::infinite().intersects_xz(8, 8, 8, 8));
        // isCloseToChunk: chunk [1, -1] spans x 16..=31, z -16..=-1;
        // range 12 (beardifier reach) widens it to x 4..=43, z -28..=11.
        let near = BoundingBox::new([4, 0, 11], [4, 0, 11]);
        assert!(near.is_close_to_chunk([1, -1], 12));
        assert!(!BoundingBox::new([3, 0, 0], [3, 0, 0]).is_close_to_chunk([1, -1], 12));
        assert!(!BoundingBox::new([20, 0, 12], [20, 0, 12]).is_close_to_chunk([1, -1], 12));
        // Zero range is the chunk column itself; Y never decides.
        assert!(BoundingBox::new([31, 300, -1], [31, 300, -1]).is_close_to_chunk([1, -1], 0));
        assert!(!BoundingBox::new([32, 0, -1], [32, 0, -1]).is_close_to_chunk([1, -1], 0));
        // A reach of -8 or below inverts the column bounds; the empty
        // column is close to nothing, it does not flip back through
        // the ordering constructor the way an inflated chunk box
        // would — not even for the infinite box spanning both
        // inverted faces. Reach -7 leaves the bx + 7 ..= bx + 8 strip.
        assert!(!BoundingBox::new([7, 0, 7], [7, 0, 7]).is_close_to_chunk([0, 0], -20));
        assert!(!BoundingBox::infinite().is_close_to_chunk([0, 0], -8));
        assert!(!BoundingBox::infinite().is_close_to_chunk([0, 0], i32::MIN));
        assert!(BoundingBox::new([7, 0, 7], [7, 0, 7]).is_close_to_chunk([0, 0], -7));
        assert!(BoundingBox::new([8, 0, 8], [8, 0, 8]).is_close_to_chunk([0, 0], -7));
        assert!(!BoundingBox::new([9, 0, 7], [9, 0, 7]).is_close_to_chunk([0, 0], -7));
        // A chunk column wholly past the i32 block edge stays exact
        // in i64: chunk x 134_217_728 starts at block 2_147_483_648,
        // one past i32::MAX, so the box on the edge is exactly one
        // block from it — range 0 misses it (saturating `chunk * 16`
        // to i32::MAX would pull the column onto the box and hit),
        // and any range of 1 or more reaches it, as the exact
        // near-bound arithmetic below pins at range i32::MAX. The
        // mirror chunk x -134_217_729 ends one below i32::MIN.
        let edge = BoundingBox::new([i32::MAX, 0, 0], [i32::MAX, 0, 0]);
        assert!(!edge.is_close_to_chunk([134_217_728, 0], 0));
        assert!(edge.is_close_to_chunk([134_217_728, 0], 1));
        assert!(edge.is_close_to_chunk([134_217_728, 0], 100));
        let low_edge = BoundingBox::new([i32::MIN, 0, 0], [i32::MIN, 0, 0]);
        assert!(!low_edge.is_close_to_chunk([-134_217_729, 0], 0));
        assert!(low_edge.is_close_to_chunk([-134_217_729, 0], 1));
        assert!(low_edge.is_close_to_chunk([-134_217_729, 0], 16));
        // A range large enough to pull that column's near bound back
        // into range lands it exactly: 2_147_483_648 - i32::MAX = 1, so
        // the box at x 1 is close and the box at x 0 is not.
        assert!(BoundingBox::new([1, 0, 0], [1, 0, 0])
            .is_close_to_chunk([134_217_728, 0], i32::MAX));
        assert!(!BoundingBox::new([0, 0, 0], [0, 0, 0])
            .is_close_to_chunk([134_217_728, 0], i32::MAX));
        // intersects_chunk is the range-0 column test: chunk [0, -1]
        // spans x 0..=15, z -16..=-1, touching faces count, Y ignored.
        assert!(a.intersects_chunk([0, 0]));
        assert!(!a.intersects_chunk([1, 0]) && !a.intersects_chunk([-1, -1]));
        assert!(BoundingBox::new([15, 0, -16], [16, 0, -1]).intersects_chunk([1, -1]));
        assert!(BoundingBox::new([0, 300, 0], [4, 304, 4]).intersects_chunk([0, 0]));
        // A chunk column wholly past the i32 block edge intersects no
        // box: deriving `chunk * 16` in i32 would overflow/wrap it back
        // onto the edge (chunk 134_217_728 starts at block
        // 2_147_483_648; chunk -134_217_729 ends below i32::MIN).
        assert!(!edge.intersects_chunk([134_217_728, 0]));
        assert!(!low_edge.intersects_chunk([-134_217_729, 0]));
        // The last in-range chunk column still reaches the edge box.
        assert!(edge.intersects_chunk([134_217_727, 0]));
        assert!(low_edge.intersects_chunk([-134_217_728, 0]));
    }

    #[test]
    fn intersection_is_some_exactly_when_intersects() {
        let a = BoundingBox::new([0, 0, 0], [4, 4, 4]);
        // Overlap, containment, and the unbounded clip box.
        assert_eq!(
            a.intersection(&BoundingBox::new([2, -1, 3], [9, 2, 9])),
            Some(BoundingBox::new([2, 0, 3], [4, 2, 4]))
        );
        let inner = BoundingBox::new([1, 1, 1], [2, 3, 2]);
        assert_eq!(a.intersection(&inner), Some(inner));
        assert_eq!(BoundingBox::infinite().intersection(&a), Some(a));
        // Touching faces intersect in the shared face, span 1 on X.
        let touching = a.intersection(&BoundingBox::new([4, 1, 1], [8, 3, 3])).unwrap();
        assert_eq!(
            (touching.min, touching.max, touching.span()),
            ([4, 1, 1], [4, 3, 3], [1, 3, 3])
        );
        // Disjoint on any axis is None, never the ordering
        // constructor's flip of the inverted corners into a box
        // covering the gap (the raw-corner duplicate in
        // mineshaft.rs keeps those inverted lo > hi corners).
        assert_eq!(a.intersection(&BoundingBox::new([5, 0, 0], [8, 4, 4])), None);
        assert_eq!(a.intersection(&BoundingBox::new([0, 5, 0], [4, 8, 4])), None);
        assert_eq!(a.intersection(&BoundingBox::new([0, 0, -8], [4, 4, -1])), None);
        // Boxes inverted by a field write read ordered, both sides.
        let inverted = BoundingBox {
            min: [4, 4, 4],
            max: [0, 0, 0],
        };
        assert_eq!(inverted.intersection(&inner), Some(inner));
        assert_eq!(a.intersection(&inverted), Some(a));
        // The mineshaft duplicate's shape, at the i32 edge its raw
        // `b.max[i] + 1` wraps/panics on: piece box inflated by one
        // against the chunk box, faces clamped by `inflated`.
        let edge = BoundingBox::new([i32::MAX - 2, 60, i32::MIN], [i32::MAX, 70, i32::MIN + 2]);
        assert_eq!(
            edge.inflated(1, 1).intersection(&BoundingBox::infinite()),
            Some(BoundingBox::new(
                [i32::MAX - 3, 59, i32::MIN],
                [i32::MAX, 71, i32::MIN + 3]
            ))
        );
        // Rerouting the mineshaft duplicate here changes nothing
        // for in-range inputs: its raw lo/hi corners are exactly
        // this intersection when the inflated piece box meets the
        // chunk box, and inverted on some axis exactly when this
        // returns None.
        for (b, k) in [
            (a, BoundingBox::new([2, 2, 2], [15, 15, 15])),
            (a, BoundingBox::new([5, 0, 0], [20, 15, 15])),
            (inner, BoundingBox::new([-16, 0, -16], [-1, 15, -1])),
            (
                BoundingBox::new([-3, 60, -3], [3, 66, 3]),
                BoundingBox::new([0, 0, 0], [15, 319, 15]),
            ),
        ] {
            let lo: [i32; 3] = std::array::from_fn(|i| (b.min[i] - 1).max(k.min[i]));
            let hi: [i32; 3] = std::array::from_fn(|i| (b.max[i] + 1).min(k.max[i]));
            match b.inflated(1, 1).intersection(&k) {
                Some(common) => assert_eq!((common.min, common.max), (lo, hi), "{b:?} {k:?}"),
                None => assert!((0..3).any(|i| lo[i] > hi[i]), "{b:?} {k:?}"),
            }
        }
        // is_some() is exactly intersects(), and a Some result lies
        // inside both boxes, over intersecting and disjoint pairs.
        let boxes = [
            a,
            inner,
            inverted,
            BoundingBox::infinite(),
            BoundingBox::new([5, 0, 0], [8, 4, 4]),
            BoundingBox::new([-9, -9, -9], [-5, -5, -5]),
            edge,
        ];
        for x in boxes {
            for y in boxes {
                assert_eq!(x.intersection(&y).is_some(), x.intersects(&y), "{x:?} {y:?}");
                if let Some(common) = x.intersection(&y) {
                    assert!(x.contains(&common) && y.contains(&common), "{x:?} {y:?}");
                }
            }
        }
    }

    #[test]
    fn writable_chunk_box_matches_get_writable_area() {
        // Vanilla getWritableArea for chunk [2, -3], minY -64,
        // height 384: x 32..=47, y -63..=319, z -48..=-33.
        let b = BoundingBox::writable_chunk_box([2, -3], -64, 384);
        assert_eq!((b.min, b.max), ([32, -63, -48], [47, 319, -33]));
        assert_eq!(b.span(), [16, 383, 16]);
        // A chunk column past the i32 block edge collapses onto the
        // edge face; plain `chunk * 16` wraps it back into range and
        // the ordering constructor flips it near-full-range (chunk
        // 134_217_728 starts at block 2_147_483_648; the mirror
        // chunk -134_217_729 ends below i32::MIN).
        let b = BoundingBox::writable_chunk_box([134_217_728, -134_217_729], -64, 384);
        assert_eq!((b.min, b.max), ([i32::MAX, -63, i32::MIN], [i32::MAX, 319, i32::MIN]));
        // The last in-range chunk column still spans its full 16.
        let b = BoundingBox::writable_chunk_box([134_217_727, -134_217_728], 0, 16);
        assert_eq!(
            (b.min, b.max),
            ([i32::MAX - 15, 1, i32::MIN], [i32::MAX, 15, i32::MIN + 15])
        );
        // Height 1 inverts the Y faces (min_y + 1 ..= min_y) and
        // flips through the ordering constructor, as vanilla.
        let b = BoundingBox::writable_chunk_box([0, 0], 64, 1);
        assert_eq!((b.min[1], b.max[1]), (64, 65));
        // min_y at the edge clamps instead of wrapping to i32::MIN
        // (the former wrapping duplicate's pinned behaviour; the
        // live48 adapter now delegates here).
        let b = BoundingBox::writable_chunk_box([0, 0], i32::MAX, 384);
        assert_eq!((b.min[1], b.max[1]), (i32::MAX, i32::MAX));
        // The direct construction (only Y ordered; the X/Z faces
        // are provably ordered) matches the ordering-constructor
        // form over edge chunks, edge `min_y`, and heights that
        // invert the Y faces. The chunk grid mixes the last
        // in-range column with a past-the-edge one on each axis
        // independently (and the first column past each edge
        // with an ordinary one): the in-range fast path decides
        // both axes in one OR-ed range test, so a slip there
        // (an AND, an off-by-one bound) would take the `i32`
        // faces for a column that must collapse onto the edge
        // only when exactly one axis is out of range, which
        // the paired in/in and out/out corners cannot catch.
        let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        for chunk in [
            [0, 0],
            [2, -3],
            [-1, 1],
            [134_217_727, -134_217_728],
            [134_217_728, -134_217_729],
            [134_217_727, 134_217_728],
            [134_217_728, -134_217_728],
            [-134_217_728, -134_217_729],
            [-134_217_729, 134_217_727],
            [0, i32::MAX],
            [i32::MIN, 0],
            [i32::MAX, i32::MIN],
        ] {
            for min_y in [-64, 0, i32::MAX, i32::MIN] {
                for height in [384, 2, 1, 0, -5, i32::MAX, i32::MIN] {
                    let (bx, bz) = (i64::from(chunk[0]) * 16, i64::from(chunk[1]) * 16);
                    let reference = BoundingBox::new(
                        [clamp(bx), clamp(i64::from(min_y) + 1), clamp(bz)],
                        [
                            clamp(bx + 15),
                            clamp(i64::from(min_y) + i64::from(height) - 1),
                            clamp(bz + 15),
                        ],
                    );
                    let b = BoundingBox::writable_chunk_box(chunk, min_y, height);
                    assert_eq!(
                        (b.min, b.max),
                        (reference.min, reference.max),
                        "{chunk:?} {min_y} {height}"
                    );
                    assert!(b.is_ordered(), "{chunk:?} {min_y} {height} {b:?}");
                }
            }
        }
    }

    #[test]
    fn encapsulate_and_encapsulating_cover_all_or_none() {
        let mut a = BoundingBox::new([0, 0, 0], [2, 2, 2]);
        a.encapsulate(&BoundingBox::new([-3, 1, 5], [1, 9, 6]));
        assert_eq!((a.min, a.max), ([-3, 0, 0], [2, 9, 6]));
        assert_eq!(BoundingBox::encapsulating([]), None);
        assert_eq!(
            BoundingBox::encapsulating([a, BoundingBox::new([10, -1, 0], [10, -1, 0])]),
            Some(BoundingBox::new([-3, -1, 0], [10, 9, 6]))
        );
        // Vanilla encapsulate(BlockPos): grows to cover the point only.
        let mut point_grown = BoundingBox::new([0, 0, 0], [2, 2, 2]);
        point_grown.encapsulate_position([5, -1, 1]);
        assert_eq!((point_grown.min, point_grown.max), ([0, -1, 0], [5, 2, 2]));
        point_grown.encapsulate_position([1, 1, 1]); // inside: no change
        assert_eq!((point_grown.min, point_grown.max), ([0, -1, 0], [5, 2, 2]));
        // An inverted box grows from its ordered form, like encapsulate.
        let mut inverted_grown = BoundingBox {
            min: [2, 2, 2],
            max: [0, 0, 0],
        };
        inverted_grown.encapsulate_position([5, -1, 1]);
        assert_eq!(
            (inverted_grown.min, inverted_grown.max),
            ([0, -1, 0], [5, 2, 2])
        );
        assert_eq!(BoundingBox::encapsulating_positions([]), None);
        let placed = BoundingBox::encapsulating_positions([[3, 64, -2], [-1, 70, 5], [3, 64, 5]])
            .unwrap();
        assert_eq!((placed.min, placed.max, placed.span()), ([-1, 64, -2], [3, 70, 5], [5, 7, 8]));
    }

    #[test]
    fn encapsulating_folds_match_the_reordering_fold() {
        // The folds skip re-ordering their accumulator (it starts
        // ordered and only grows), so pin them against the naive
        // fold through `encapsulate` / `encapsulate_position`,
        // which re-orders both sides on every step — including
        // boxes inverted by a field write and faces on the i32
        // edge, where the two must still agree exactly.
        let boxes = [
            BoundingBox {
                min: [4, 4, 4],
                max: [0, 0, 0],
            },
            BoundingBox::new([i32::MAX, -5, 2], [i32::MAX, 5, 2]),
            BoundingBox::new([1, 1, i32::MIN], [3, 3, i32::MIN + 9]),
            BoundingBox {
                min: [9, -9, 9],
                max: [-9, 9, -9],
            },
        ];
        for n in 0..=boxes.len() {
            let naive = boxes[..n].iter().copied().reduce(|mut acc, b| {
                acc.encapsulate(&b);
                acc
            });
            assert_eq!(BoundingBox::encapsulating(boxes[..n].iter().copied()), naive);
        }
        let positions = [
            [3, 64, -2],
            [i32::MIN, 0, i32::MAX],
            [3, 64, -2],
            [-1, 70, 5],
            [i32::MAX, i32::MIN, 0],
        ];
        for n in 0..=positions.len() {
            let mut acc: Option<BoundingBox> = None;
            for p in &positions[..n] {
                match &mut acc {
                    None => acc = Some(BoundingBox::new(*p, *p)),
                    Some(b) => b.encapsulate_position(*p),
                }
            }
            assert_eq!(
                BoundingBox::encapsulating_positions(positions[..n].iter().copied()),
                acc,
                "n={n}"
            );
        }
    }

    #[test]
    fn moved_and_encapsulate_fast_paths_match_the_general_path_on_raw_fields() {
        // The ordered-box fast paths skip the `ordered()`
        // normalizations, so pin both against the general path
        // spelled out (order first, then saturate / merge) over
        // boxes with each axis independently inverted by a field
        // write and faces on the `i32` edge. Compare the raw
        // fields, not `PartialEq`: equality reads the ordered
        // form and would mask a fast path that returned (or
        // left) its faces inverted.
        let base = BoundingBox::new([-2, 10, 3], [4, 14, 9]);
        let mut boxes = vec![
            base,
            BoundingBox::infinite(),
            BoundingBox::new([i32::MAX - 2, 60, i32::MIN], [i32::MAX, 70, i32::MIN + 2]),
            BoundingBox::new([0, 0, 0], [0, 0, 0]),
        ];
        for mask in 0..8 {
            let mut b = base;
            for i in 0..3 {
                if mask & (1 << i) != 0 {
                    std::mem::swap(&mut b.min[i], &mut b.max[i]);
                }
            }
            boxes.push(b);
        }
        for &b in &boxes {
            for d in [
                [0, 0, 0],
                [-3, 2, 7],
                [4, -100, -4],
                [i32::MAX, i32::MIN, 1],
                [i32::MIN, i32::MAX, -1],
            ] {
                let t = b.ordered();
                let expected = BoundingBox {
                    min: [
                        t.min[0].saturating_add(d[0]),
                        t.min[1].saturating_add(d[1]),
                        t.min[2].saturating_add(d[2]),
                    ],
                    max: [
                        t.max[0].saturating_add(d[0]),
                        t.max[1].saturating_add(d[1]),
                        t.max[2].saturating_add(d[2]),
                    ],
                };
                let got = b.moved(d);
                assert_eq!(
                    (got.min, got.max),
                    (expected.min, expected.max),
                    "{b:?} {d:?}"
                );
            }
            for &other in &boxes {
                let mut expected = b.ordered();
                expected.encapsulate_ordered(other.ordered());
                let mut got = b;
                got.encapsulate(&other);
                assert_eq!(
                    (got.min, got.max),
                    (expected.min, expected.max),
                    "{b:?} {other:?}"
                );
            }
        }
    }

    #[test]
    fn encapsulate_position_normalizes_even_when_point_is_inside() {
        // Regression pin for the `#[cfg(test)]` demotion above:
        // `encapsulate_position` stays available to the tests as
        // the naive reference fold, with its exact semantics —
        // it re-orders `self` first, so even a point already
        // inside the ordered form leaves the raw fields ordered
        // (not merely equal under the ordered-reading `PartialEq`),
        // and a point on the `i32` edge grows the face onto it.
        let mut inverted = BoundingBox {
            min: [4, 4, 4],
            max: [0, 0, 0],
        };
        inverted.encapsulate_position([2, 2, 2]);
        assert_eq!((inverted.min, inverted.max), ([0, 0, 0], [4, 4, 4]));
        inverted.encapsulate_position([i32::MAX, -1, i32::MIN]);
        assert_eq!(
            (inverted.min, inverted.max),
            ([0, -1, i32::MIN], [i32::MAX, 4, 4])
        );
    }

    #[test]
    fn inflated_shrink_past_centre_flips_like_vanilla() {
        let b = BoundingBox::new([0, 10, 0], [4, 14, 4]);
        assert_eq!(b.inflated(1, 2), BoundingBox::new([-1, 8, -1], [5, 16, 5]));
        // Shrinking by more than half the span re-orders via the constructor
        // instead of producing an inverted/empty box.
        assert_eq!(b.inflated_by([-3, 0, 0]), BoundingBox::new([1, 10, 0], [3, 14, 4]));
        // The live `inflated(xz, y)` path delegates here with
        // `[xz, y, xz]` (production callers in horizon-world
        // structure placement), including a shrink past the
        // centre and saturation at the i32 edge.
        for (xz, y) in [(1, 2), (-3, 0), (0, -10)] {
            assert_eq!(b.inflated(xz, y), b.inflated_by([xz, y, xz]), "{xz} {y}");
        }
        let edge = BoundingBox::new(
            [i32::MAX - 2, 60, i32::MIN],
            [i32::MAX, 70, i32::MIN + 2],
        );
        assert_eq!(edge.inflated(1, 1), edge.inflated_by([1, 1, 1]));
        assert_eq!(edge.inflated(1, 1).max[0], i32::MAX);
        assert_eq!(edge.inflated(1, 1).min[2], i32::MIN);
    }

    #[test]
    fn padded_by_is_asymmetric_inflated_by() {
        let b = BoundingBox::new([0, 10, 0], [4, 14, 4]);
        // Min face down by `low`, max face up by `high`, per axis:
        // the terrain-adaptation shape, Y padding differing above
        // and below, which no single inflatedBy amount spells.
        assert_eq!(
            b.padded_by([1, 2, 3], [5, 0, 1]),
            BoundingBox::new([-1, 8, -3], [9, 14, 5])
        );
        // inflated_by is the symmetric case, including a shrink
        // past the centre flipping through the ordering constructor.
        for d in [[0, 0, 0], [1, 2, 3], [-3, 0, -1], [10, -10, 10]] {
            assert_eq!(b.inflated_by(d), b.padded_by(d, d), "{d:?}");
        }
        // Rerouting the enhanced_terrain raw field writes here
        // changes nothing for in-range padding (its no-band arm:
        // min -= [px, bottom, pz], max += [px, top, pz]).
        for (px, top, bottom, pz) in [(2, 3, 1, 4), (0, 0, 0, 0), (1, -2, -1, 1)] {
            let mut raw = b;
            raw.min[0] -= px;
            raw.max[0] += px;
            raw.min[2] -= pz;
            raw.max[2] += pz;
            raw.max[1] += top;
            raw.min[1] -= bottom;
            assert_eq!(b.padded_by([px, bottom, pz], [px, top, pz]), raw);
        }
        // A negative padding past the centre flips back ordered
        // instead of leaving the returned box inverted the way
        // the raw field writes do (min 0 - -3 = 3 > max 4 + -3 = 1
        // on X; here the faces swap to 1..=3).
        let shrunk = b.padded_by([-3, 0, 0], [-3, 0, 0]);
        assert_eq!((shrunk.min, shrunk.max), ([1, 10, 0], [3, 14, 4]));
        // An inverted box pads from its ordered form.
        let inverted = BoundingBox {
            min: [4, 14, 4],
            max: [0, 10, 0],
        };
        assert_eq!(
            inverted.padded_by([1, 2, 3], [5, 0, 1]),
            b.padded_by([1, 2, 3], [5, 0, 1])
        );
        // Faces clamp at the i32 edge instead of wrapping: the
        // unbounded box is unchanged, and an edge box grows only
        // inward. A low padding of i32::MIN (unvalidated JSON in
        // the duplicate) clamps the min face onto i32::MAX and
        // flips ordered instead of panicking/wrapping.
        assert_eq!(
            BoundingBox::infinite().padded_by([1, 1, 1], [1, 1, 1]),
            BoundingBox::infinite()
        );
        let edge = BoundingBox::new([i32::MAX - 2, 60, i32::MIN], [i32::MAX, 70, i32::MIN + 2]);
        assert_eq!(
            edge.padded_by([1, 1, 1], [1, 1, 1]),
            BoundingBox::new([i32::MAX - 3, 59, i32::MIN], [i32::MAX, 71, i32::MIN + 3])
        );
        assert_eq!(
            BoundingBox::new([0, 0, 0], [0, 0, 0]).padded_by([i32::MIN, 0, 0], [0, 0, 0]),
            BoundingBox::new([0, 0, 0], [i32::MAX, 0, 0])
        );
    }

    #[test]
    fn padded_by_fast_path_matches_the_general_path_on_raw_fields() {
        // The non-negative-padding fast path skips both
        // normalizations, so pin it against the general path
        // spelled out (order, saturate, order again) over ordered
        // and inverted boxes, every padding sign combination, and
        // faces on the i32 edge. Compare the raw fields, not
        // `PartialEq`: equality reads the ordered form and would
        // mask a fast path that returned its faces inverted.
        let boxes = [
            BoundingBox::new([0, 10, 0], [4, 14, 4]),
            BoundingBox {
                min: [4, 14, 4],
                max: [0, 10, 0],
            },
            BoundingBox::infinite(),
            BoundingBox::new([i32::MAX - 2, 60, i32::MIN], [i32::MAX, 70, i32::MIN + 2]),
            BoundingBox::new([0, 0, 0], [0, 0, 0]),
        ];
        let paddings = [
            ([0, 0, 0], [0, 0, 0]),
            ([1, 2, 3], [5, 0, 1]),
            ([i32::MAX, 1, 0], [0, i32::MAX, 1]),
            ([-3, 0, 0], [-3, 0, 0]),
            ([1, -1, 0], [0, 1, -1]),
            ([i32::MIN, 0, 0], [0, 0, i32::MIN]),
        ];
        for b in boxes {
            for (low, high) in paddings {
                let t = b.ordered();
                let expected = BoundingBox::new(
                    [
                        t.min[0].saturating_sub(low[0]),
                        t.min[1].saturating_sub(low[1]),
                        t.min[2].saturating_sub(low[2]),
                    ],
                    [
                        t.max[0].saturating_add(high[0]),
                        t.max[1].saturating_add(high[1]),
                        t.max[2].saturating_add(high[2]),
                    ],
                );
                let got = b.padded_by(low, high);
                assert_eq!(
                    (got.min, got.max),
                    (expected.min, expected.max),
                    "{b:?} {low:?} {high:?}"
                );
            }
        }
    }

    #[test]
    fn with_y_band_replaces_y_faces_above_the_floor() {
        // The enhanced_terrain band shape: piece y 30..=53, band
        // 17..=23 above its floor, is y 47..=53; X/Z untouched.
        let tall = BoundingBox::new([0, 30, 0], [9, 53, 9]);
        assert_eq!(
            tall.with_y_band(17, 23),
            BoundingBox::new([0, 47, 0], [9, 53, 9])
        );
        // Rerouting the piece_box band arm here changes nothing
        // for in-range inputs: moved by the offset, X/Z padded,
        // then the band above the moved floor is exactly its
        // raw field writes, and the height gate is `span()[1]`.
        for (original, offset, px, pz, bottom, top) in [
            (tall, 0, 0, 0, 17, 23),
            (BoundingBox::new([0, 10, 0], [9, 19, 9]), 2, 2, 5, 3, 6),
            (BoundingBox::new([-4, -64, 7], [3, -40, 15]), -3, 1, 0, 0, 24),
        ] {
            let mut raw = original.moved([0, offset, 0]);
            raw.min[0] -= px;
            raw.max[0] += px;
            raw.min[2] -= pz;
            raw.max[2] += pz;
            let floor = original.min[1] + offset;
            raw.min[1] = floor + bottom;
            raw.max[1] = floor + top;
            assert_eq!(
                original
                    .moved([0, offset, 0])
                    .padded_by([px, 0, pz], [px, 0, pz])
                    .with_y_band(bottom, top),
                raw,
                "{original:?} {offset} {px} {pz} {bottom} {top}"
            );
            assert_eq!(original.span()[1], original.max[1] - original.min[1] + 1);
        }
        // A band with bottom > top (unvalidated JSON in the
        // duplicate) flips back ordered instead of leaving the
        // returned box inverted the way the raw field writes do.
        let flipped = tall.with_y_band(23, 17);
        assert_eq!((flipped.min[1], flipped.max[1]), (47, 53));
        // An inverted box bands from its ordered floor.
        let inverted = BoundingBox {
            min: [9, 53, 9],
            max: [0, 30, 0],
        };
        assert_eq!(inverted.with_y_band(17, 23), tall.with_y_band(17, 23));
        // Faces clamp at the i32 edge instead of wrapping: a
        // huge band above a floor near the top lands on the
        // edge face, and a band below a floor at the bottom
        // likewise, where the raw writes wrap to the opposite
        // side of the world.
        assert_eq!(
            BoundingBox::new([0, i32::MAX - 10, 0], [9, i32::MAX, 9])
                .with_y_band(5, i32::MAX)
                .max[1],
            i32::MAX
        );
        assert_eq!(
            BoundingBox::new([0, i32::MIN, 0], [9, i32::MIN + 10, 9])
                .with_y_band(i32::MIN, 5)
                .min[1],
            i32::MIN
        );
    }

    #[test]
    fn with_y_band_matches_the_whole_box_normalization_on_raw_fields() {
        // Regression for the per-axis form: it normalizes only
        // the floor and the untouched X/Z faces and orders the
        // two band faces alone, where the previous form ran
        // `ordered()` over the whole box and routed the result
        // through the ordering constructor. Pin the raw fields
        // — `PartialEq` reads the ordered form and would hide
        // an inverted result — against that previous form
        // spelled out, over boxes with each axis independently
        // inverted by a field write (including Y-only, whose
        // floor is the low face, and X/Z-only, which the band
        // must still order), faces on the `i32` edge, and
        // bands that flip (`bottom > top`) or clamp.
        let base = BoundingBox::new([-2, 30, 3], [4, 53, 9]);
        let mut boxes = vec![
            base,
            BoundingBox::infinite(),
            BoundingBox::new(
                [i32::MAX - 2, i32::MAX - 10, i32::MIN],
                [i32::MAX, i32::MAX, i32::MIN + 2],
            ),
            BoundingBox::new([0, i32::MIN, 0], [9, i32::MIN + 10, 9]),
        ];
        for mask in 0..8 {
            let mut b = base;
            for i in 0..3 {
                if mask & (1 << i) != 0 {
                    std::mem::swap(&mut b.min[i], &mut b.max[i]);
                }
            }
            boxes.push(b);
        }
        let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        for b in boxes {
            for (bottom, top) in [
                (17, 23),
                (23, 17),
                (0, 0),
                (-5, -1),
                (5, i32::MAX),
                (i32::MIN, 5),
                (i32::MAX, i32::MIN),
            ] {
                let t = b.ordered();
                let floor = i64::from(t.min[1]);
                let expected = BoundingBox::new(
                    [t.min[0], clamp(floor + i64::from(bottom)), t.min[2]],
                    [t.max[0], clamp(floor + i64::from(top)), t.max[2]],
                );
                let got = b.with_y_band(bottom, top);
                assert_eq!(
                    (got.min, got.max),
                    (expected.min, expected.max),
                    "{b:?} {bottom} {top}"
                );
                assert!(
                    got.min[0] <= got.max[0]
                        && got.min[1] <= got.max[1]
                        && got.min[2] <= got.max[2],
                    "{b:?} {bottom} {top} {got:?}"
                );
            }
        }
    }

    #[test]
    fn span_center_and_corners() {
        let b = BoundingBox::new([-2, 0, 3], [1, 4, 3]);
        assert_eq!(b.span(), [4, 5, 1]);
        assert_eq!(b.volume(), 4 * 5);
        assert_eq!(b.center(), [0, 2, 3]); // even X span: min + span/2
        assert_eq!(b.corners()[0], b.min);
        assert_eq!(b.corners()[7], b.max);
    }

    #[test]
    fn midpoint_xz_is_the_jigsaw_formula_not_get_center() {
        // Even spans: (min + max) / 2 sits one block below
        // getCenter's min + span / 2 on each such axis, so
        // rerouting the jigsaw-start duplicates to `center`
        // would move the start column.
        let even = BoundingBox::new([0, 0, 0], [3, 9, 5]);
        assert_eq!(even.midpoint_xz(), [1, 2]);
        assert_eq!([even.center()[0], even.center()[2]], [2, 3]);
        // Odd spans: the two formulas agree.
        let odd = BoundingBox::new([0, 0, 0], [4, 9, 6]);
        assert_eq!(odd.midpoint_xz(), [2, 3]);
        assert_eq!(odd.midpoint_xz(), [odd.center()[0], odd.center()[2]]);
        // Truncation is toward zero (Java int division), not
        // floor: (-3 + 0) / 2 == -1 and (-4 + -1) / 2 == -2.
        assert_eq!(
            BoundingBox::new([-3, 0, -4], [0, 0, -1]).midpoint_xz(),
            [-1, -2]
        );
        // Y never decides, and an inverted box reads ordered.
        assert_eq!(
            BoundingBox::new([0, -64, 0], [3, 319, 5]).midpoint_xz(),
            even.midpoint_xz()
        );
        let inverted = BoundingBox {
            min: [3, 9, 5],
            max: [0, 0, 0],
        };
        assert_eq!(inverted.midpoint_xz(), even.midpoint_xz());
        // At the i32 edge the face sum stays exact in i64; the
        // raw i32 duplicates wrap it negative/positive and land
        // the midpoint on the opposite side of the world.
        assert_eq!(
            BoundingBox::new([i32::MAX - 1, 0, i32::MIN], [i32::MAX, 0, i32::MIN + 1])
                .midpoint_xz(),
            [i32::MAX - 1, i32::MIN + 1]
        );
        assert_eq!(BoundingBox::infinite().midpoint_xz(), [0, 0]);
        // Rerouting the three raw-sum duplicates here changes
        // nothing for in-range boxes.
        for b in [
            even,
            odd,
            BoundingBox::new([-100, -64, 250], [-81, 0, 269]),
            BoundingBox::new([10_000, 300, -10_000], [10_018, 310, -9_983]),
            BoundingBox::new([-7, 0, -7], [-7, 0, -7]),
        ] {
            assert_eq!(
                b.midpoint_xz(),
                [(b.min[0] + b.max[0]) / 2, (b.min[2] + b.max[2]) / 2],
                "{b:?}"
            );
        }
    }

    #[test]
    fn full_range_unbounded_box_never_overflows() {
        // Production value: the unbounded clip box in level/growth.rs.
        let full = BoundingBox::infinite();
        assert_eq!(full, BoundingBox::new([i32::MIN; 3], [i32::MAX; 3]));
        assert!(full.is_inside([i32::MAX, 0, i32::MIN]));
        assert_eq!(full.span(), [i32::MAX; 3]);
        assert_eq!(full.volume(), i64::MAX);
        assert_eq!(full.center(), [0; 3]);
        // Corners saturate independently at the edge (the wrapper's
        // pinned rule): the unbounded box moved by [1, -1, 0] loses
        // exactly the face it moved away from on each axis instead of
        // wrapping inside-out (vanilla `int` move). No production
        // caller moves the unbounded clip box.
        assert_eq!(
            full.moved([1, -1, 0]),
            BoundingBox::new(
                [i32::MIN + 1, i32::MIN, i32::MIN],
                [i32::MAX, i32::MAX - 1, i32::MAX],
            )
        );
        assert_eq!(full.inflated(1, 1), full);
        // A box moved against the edge collapses onto that face, as
        // `BoundingBox3::moved`'s tests pin (min and max both
        // `i32::MAX` after moving [MAX-2..=MAX] by +4 on X).
        let edge = BoundingBox::new([i32::MAX - 2, 60, 0], [i32::MAX, 70, 2]);
        assert_eq!(edge.moved([4, 0, 0]).min[0], i32::MAX);
        assert_eq!(edge.moved([4, 0, 0]).max[0], i32::MAX);
        let near = BoundingBox::new(
            [i32::MAX - 5, 0, i32::MIN],
            [i32::MAX - 1, 3, i32::MIN + 4],
        );
        let moved = near.moved([10, -2, -10]);
        assert_eq!(
            (moved.min, moved.max),
            ([i32::MAX, -2, i32::MIN], [i32::MAX, 1, i32::MIN])
        );
        // An in-range move is the plain vanilla translation.
        assert_eq!(
            BoundingBox::new([0, 0, 0], [4, 4, 4]).moved([-3, 2, 7]),
            BoundingBox::new([-3, 2, 7], [1, 6, 11])
        );
    }

    #[test]
    fn per_axis_predicates_match_the_whole_box_normalization() {
        // The hot predicates read each axis through `axis_lo_hi`
        // on demand (short-circuiting on the first settled axis,
        // never touching Y in the XZ forms) and `midpoint_xz`
        // reads the raw faces (the sum is swap-symmetric), where
        // they used to normalize the whole box with `ordered()`
        // up front. Pin every one against that whole-box
        // reference spelled out, over boxes with each axis
        // independently inverted by a field write — including
        // Y-only inversion, which the XZ forms must ignore —
        // faces on the i32 edge, and pairs disjoint on each
        // axis in turn (the short-circuit exits).
        let base = BoundingBox::new([-2, 10, 3], [4, 14, 9]);
        let mut boxes = vec![base, BoundingBox::infinite()];
        for mask in 0..8 {
            let mut b = base;
            for i in 0..3 {
                if mask & (1 << i) != 0 {
                    std::mem::swap(&mut b.min[i], &mut b.max[i]);
                }
            }
            boxes.push(b);
        }
        boxes.push(BoundingBox {
            min: [i32::MAX, i32::MIN, 0],
            max: [i32::MAX - 3, i32::MIN + 2, -1],
        });
        let others = [
            base,
            BoundingBox::new([5, 10, 3], [8, 14, 9]), // disjoint on X
            BoundingBox::new([-2, 15, 3], [4, 20, 9]), // disjoint on Y
            BoundingBox::new([-2, 10, 10], [4, 14, 12]), // disjoint on Z
            BoundingBox::new([4, 14, 9], [8, 20, 12]), // touching corner
            BoundingBox::new([-1, 11, 4], [3, 13, 8]), // strictly inside
            BoundingBox::infinite(),
        ];
        let points = [
            [-2, 10, 3],
            [4, 14, 9],
            [0, 12, 6],
            [5, 12, 6],
            [0, 9, 6],
            [0, 12, 10],
            [i32::MAX, 0, i32::MIN],
        ];
        for b in &boxes {
            let t = b.ordered();
            for i in 0..3 {
                assert_eq!(b.axis_lo_hi(i), (t.min[i], t.max[i]), "{b:?} axis {i}");
            }
            assert_eq!(
                b.midpoint_xz(),
                [
                    ((i64::from(t.min[0]) + i64::from(t.max[0])) / 2) as i32,
                    ((i64::from(t.min[2]) + i64::from(t.max[2])) / 2) as i32,
                ],
                "{b:?}"
            );
            for p in points {
                assert_eq!(
                    b.is_inside(p),
                    (0..3).all(|i| p[i] >= t.min[i] && p[i] <= t.max[i]),
                    "{b:?} {p:?}"
                );
                assert_eq!(
                    b.is_inside_xz(p),
                    p[0] >= t.min[0] && p[0] <= t.max[0] && p[2] >= t.min[2] && p[2] <= t.max[2],
                    "{b:?} {p:?}"
                );
            }
            // XZ column bounds, including inverted (empty) ones.
            for (min_x, min_z, max_x, max_z) in
                [(-16, 0, -1, 15), (4, 9, 19, 24), (5, 0, 20, 15), (8, 0, 2, 15), (0, 8, 15, 2)]
            {
                assert_eq!(
                    b.intersects_xz(min_x, min_z, max_x, max_z),
                    min_x <= max_x
                        && min_z <= max_z
                        && t.max[0] >= min_x
                        && t.min[0] <= max_x
                        && t.max[2] >= min_z
                        && t.min[2] <= max_z,
                    "{b:?} {min_x} {min_z} {max_x} {max_z}"
                );
            }
            for other in &others {
                let o = other.ordered();
                assert_eq!(
                    b.intersects(other),
                    (0..3).all(|i| t.max[i] >= o.min[i] && t.min[i] <= o.max[i]),
                    "{b:?} {other:?}"
                );
                assert_eq!(
                    b.contains(other),
                    (0..3).all(|i| o.min[i] >= t.min[i] && o.max[i] <= t.max[i]),
                    "{b:?} {other:?}"
                );
                // Raw fields, not `PartialEq` (which reads the
                // ordered form): a `Some` result's faces must be
                // the ordered max-of-mins / min-of-maxes exactly.
                let (lo, hi) = (
                    [t.min[0].max(o.min[0]), t.min[1].max(o.min[1]), t.min[2].max(o.min[2])],
                    [t.max[0].min(o.max[0]), t.max[1].min(o.max[1]), t.max[2].min(o.max[2])],
                );
                let expected = (0..3).all(|i| lo[i] <= hi[i]).then_some((lo, hi));
                assert_eq!(
                    b.intersection(other).map(|c| (c.min, c.max)),
                    expected,
                    "{b:?} {other:?}"
                );
            }
        }
    }

    #[test]
    fn canonical_owners_match_their_duplicates_in_range() {
        // `make_bounding_box` has no production caller yet and
        // `writable_chunk_box` is live only through the live48
        // adapter (see the struct docs); the remaining live paths
        // are the raw-arithmetic duplicates in
        // `crates/horizon-world` `legacy.rs` and
        // `generator_decoration.rs`. Rerouting those callers here
        // must change nothing for in-range inputs — only the `i32`
        // edge, pinned in the tests above, differs — so spell the
        // duplicates' formulas out and compare over a grid that
        // includes zero/negative sizes and heights.
        for dir in Direction::ALL {
            for origin in [[0, 64, 0], [-100, -64, 250], [10_000, 300, -10_000]] {
                for size in [[1, 1, 1], [5, 4, 7], [0, 3, 2], [-2, 0, 9], [19, 10, 19]] {
                    let [x, y, z] = origin;
                    let [w, h, d] = size;
                    let legacy = if matches!(dir, Direction::North | Direction::South) {
                        BoundingBox::new([x, y, z], [x + w - 1, y + h - 1, z + d - 1])
                    } else {
                        BoundingBox::new([x, y, z], [x + d - 1, y + h - 1, z + w - 1])
                    };
                    assert_eq!(
                        BoundingBox::make_bounding_box(origin, size, dir),
                        legacy,
                        "{dir:?} {origin:?} {size:?}"
                    );
                }
            }
        }
        for chunk in [[0, 0], [2, -3], [-625, 625], [1875, -1875]] {
            for (min_y, height) in [(-64, 384), (0, 256), (64, 1), (64, 0), (-64, -5)] {
                let plain = BoundingBox::new(
                    [chunk[0] * 16, min_y + 1, chunk[1] * 16],
                    [chunk[0] * 16 + 15, min_y + height - 1, chunk[1] * 16 + 15],
                );
                assert_eq!(
                    BoundingBox::writable_chunk_box(chunk, min_y, height),
                    plain,
                    "{chunk:?} {min_y} {height}"
                );
            }
        }
    }

    #[test]
    fn derived_measures_match_the_whole_box_normalization() {
        // `span`/`center`/`corners` read each axis through
        // `axis_lo_hi` and `volume` reads the raw faces (its
        // axis lengths are swap-symmetric), where all four
        // used to normalize the whole box with `ordered()`
        // up front. Pin every one against that whole-box
        // reference spelled out, over boxes with each axis
        // independently inverted by a field write and faces
        // on the `i32` edge.
        let base = BoundingBox::new([-2, 10, 3], [4, 14, 9]);
        let mut boxes = vec![
            base,
            BoundingBox::infinite(),
            BoundingBox {
                min: [i32::MAX; 3],
                max: [i32::MIN; 3],
            },
            BoundingBox {
                min: [i32::MAX, i32::MIN, 0],
                max: [i32::MAX - 3, i32::MIN + 2, -1],
            },
        ];
        for mask in 0..8 {
            let mut b = base;
            for i in 0..3 {
                if mask & (1 << i) != 0 {
                    std::mem::swap(&mut b.min[i], &mut b.max[i]);
                }
            }
            boxes.push(b);
        }
        for b in &boxes {
            let t = b.ordered();
            let span = [0, 1, 2]
                .map(|i| t.max[i].saturating_sub(t.min[i]).saturating_add(1));
            assert_eq!(b.span(), span, "{b:?}");
            let volume = (0..3).fold(1i64, |acc, i| {
                acc.saturating_mul(i64::from(t.max[i]) - i64::from(t.min[i]) + 1)
            });
            assert_eq!(b.volume(), volume, "{b:?}");
            let center = [0, 1, 2].map(|i| {
                let len = i64::from(t.max[i]) - i64::from(t.min[i]) + 1;
                (i64::from(t.min[i]) + len / 2) as i32
            });
            assert_eq!(b.center(), center, "{b:?}");
            let (a, c) = (t.min, t.max);
            assert_eq!(
                b.corners(),
                [
                    [a[0], a[1], a[2]],
                    [a[0], a[1], c[2]],
                    [a[0], c[1], a[2]],
                    [a[0], c[1], c[2]],
                    [c[0], a[1], a[2]],
                    [c[0], a[1], c[2]],
                    [c[0], c[1], a[2]],
                    [c[0], c[1], c[2]],
                ],
                "{b:?}"
            );
        }
        // Exact values the reference alone would not pin: a
        // full-range axis saturates `span` at `i32::MAX` but
        // `volume` stays exact (`2^32`, not derived from the
        // saturated span), inverted or not; and an inverted
        // even span still centres one block above the
        // geometric middle (the low face, not the raw `min`).
        let wide = BoundingBox {
            min: [i32::MAX, 0, 0],
            max: [i32::MIN, 0, 0],
        };
        assert_eq!(wide.span(), [i32::MAX, 1, 1]);
        assert_eq!(wide.volume(), 1i64 << 32);
        assert_eq!(wide.center(), [0, 0, 0]);
        let inverted_even = BoundingBox {
            min: [3, 5, 7],
            max: [0, 0, 0],
        };
        assert_eq!(inverted_even.span(), [4, 6, 8]);
        assert_eq!(inverted_even.volume(), 4 * 6 * 8);
        assert_eq!(inverted_even.center(), [2, 3, 4]);
    }

    #[test]
    fn span_matches_the_saturating_reference_at_the_edges() {
        // Regression for the `u32`-difference form: `span` no
        // longer saturates twice per axis (`saturating_sub`
        // then `saturating_add(1)`), it caps the exact `u32`
        // face difference at `i32::MAX - 1` before the `+ 1`.
        // Pin it against that previous formula spelled out,
        // over face pairs on/near the `i32` edge with axes
        // independently inverted — the cases a cap off by one
        // (span `i32::MAX - 1` or a wrapped negative on a
        // near-full-range axis) would break while in-range
        // boxes still passed.
        let faces = [
            i32::MIN,
            i32::MIN + 1,
            -3,
            -1,
            0,
            1,
            3,
            i32::MAX - 2,
            i32::MAX - 1,
            i32::MAX,
        ];
        for &a in &faces {
            for &b in &faces {
                // X ordered-or-inverted as (a, b), Y as (b, a),
                // Z as (a, b): every inversion mix occurs.
                let bx = BoundingBox {
                    min: [a, b, a],
                    max: [b, a, b],
                };
                let t = bx.ordered();
                let expected =
                    [0, 1, 2].map(|i| t.max[i].saturating_sub(t.min[i]).saturating_add(1));
                assert_eq!(bx.span(), expected, "{bx:?}");
            }
        }
        // Exact values at the cap boundary the grid also
        // covers, spelled out so a failure names the case:
        // a difference of `i32::MAX - 2` spans `i32::MAX - 1`
        // (not yet saturated), a difference of `i32::MAX - 1`
        // spans exactly `i32::MAX`, and anything wider —
        // full range included, inverted or not — saturates
        // there instead of wrapping.
        assert_eq!(
            BoundingBox::new([0, 0, 0], [i32::MAX - 2, 0, 0]).span()[0],
            i32::MAX - 1
        );
        assert_eq!(
            BoundingBox::new([0, 0, 0], [i32::MAX - 1, 0, 0]).span()[0],
            i32::MAX
        );
        assert_eq!(BoundingBox::infinite().span(), [i32::MAX; 3]);
        assert_eq!(
            BoundingBox {
                min: [i32::MAX; 3],
                max: [i32::MIN; 3],
            }
            .span(),
            [i32::MAX; 3]
        );
    }

    #[test]
    fn center_and_intersects_xz_match_the_i64_reference_at_the_edges() {
        // Regression for the two hot-path rewrites: `center` no
        // longer divides in `i64` (it shifts the exact `u32`
        // face difference) and `intersects_xz` no longer widens
        // its already-`i32` bounds to `i64`. Pin both against
        // the previous `i64` formulas spelled out, over face
        // pairs on/near the `i32` edge with axes independently
        // inverted, and XZ bounds including inverted (empty)
        // columns — the cases a wrapping/shift slip or a dropped
        // guard would break while in-range boxes still passed.
        let faces = [
            i32::MIN,
            i32::MIN + 1,
            -3,
            -1,
            0,
            1,
            3,
            i32::MAX - 1,
            i32::MAX,
        ];
        let bounds = [i32::MIN, -16, -1, 0, 15, 16, i32::MAX];
        for &a in &faces {
            for &b in &faces {
                // X ordered-or-inverted as (a, b), Y as (b, a),
                // Z as (a, b): every inversion mix occurs.
                let bx = BoundingBox {
                    min: [a, b, a],
                    max: [b, a, b],
                };
                let t = bx.ordered();
                let expected_center = [0, 1, 2].map(|i| {
                    let span = i64::from(t.max[i]) - i64::from(t.min[i]) + 1;
                    (i64::from(t.min[i]) + span / 2) as i32
                });
                assert_eq!(bx.center(), expected_center, "{bx:?}");
                for &min_x in &bounds {
                    for &max_x in &bounds {
                        for &min_z in &bounds {
                            for &max_z in &bounds {
                                let expected = min_x <= max_x
                                    && min_z <= max_z
                                    && i64::from(t.max[0]) >= i64::from(min_x)
                                    && i64::from(t.min[0]) <= i64::from(max_x)
                                    && i64::from(t.max[2]) >= i64::from(min_z)
                                    && i64::from(t.min[2]) <= i64::from(max_z);
                                assert_eq!(
                                    bx.intersects_xz(min_x, min_z, max_x, max_z),
                                    expected,
                                    "{bx:?} {min_x} {min_z} {max_x} {max_z}"
                                );
                            }
                        }
                    }
                }
            }
        }
        // Exact edge values the reference grid also covers,
        // spelled out so a failure names the broken case:
        // full-range centre is 0, and the unbounded box does
        // not intersect an inverted (empty) column.
        assert_eq!(BoundingBox::infinite().center(), [0; 3]);
        assert!(!BoundingBox::infinite().intersects_xz(8, 0, 2, 15));
        assert!(
            BoundingBox::infinite().intersects_xz(i32::MIN, i32::MIN, i32::MAX, i32::MAX)
        );
    }

    #[test]
    fn eq_hash_make_and_encapsulating_fast_paths_match_the_general_path() {
        // Regression for the four fast paths that skip a
        // whole-box `ordered()` / ordering constructor: `eq`
        // compares per axis through `axis_lo_hi`, `hash` and
        // the `encapsulating` fold check `is_ordered` first,
        // and `make_bounding_box` constructs directly for a
        // positive size. Pin each against the general path
        // spelled out, over axes independently inverted by a
        // field write and faces on the `i32` edge. Raw fields
        // are asserted wherever a result box is produced:
        // `eq` itself reads the ordered form, so comparing
        // boxes with `==` alone could not catch a fast path
        // that left a result inverted.
        use std::hash::{Hash, Hasher};
        let hash = |b: &BoundingBox| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            b.hash(&mut h);
            h.finish()
        };
        let base = BoundingBox::new([-2, 10, 3], [4, 14, 9]);
        let mut boxes = vec![
            base,
            BoundingBox::infinite(),
            BoundingBox {
                min: [i32::MAX; 3],
                max: [i32::MIN; 3],
            },
        ];
        for mask in 0..8 {
            let mut b = base;
            for i in 0..3 {
                if mask & (1 << i) != 0 {
                    std::mem::swap(&mut b.min[i], &mut b.max[i]);
                }
            }
            boxes.push(b);
        }
        for a in &boxes {
            // Hash: the ordered box's hash, fast path or not.
            assert_eq!(hash(a), hash(&a.ordered()), "{a:?}");
            for b in &boxes {
                let (ta, tb) = (a.ordered(), b.ordered());
                assert_eq!(*a == *b, ta.min == tb.min && ta.max == tb.max, "{a:?} {b:?}");
                if a == b {
                    assert_eq!(hash(a), hash(b), "{a:?} {b:?}");
                }
            }
            // A one-face difference on any single axis is
            // inequality, whichever axis settles it.
            for i in 0..3 {
                let mut other = a.ordered();
                other.max[i] = other.max[i].saturating_add(1);
                if other != a.ordered() {
                    assert_ne!(*a, other, "{a:?} axis {i}");
                }
            }
        }
        // `encapsulating`: the naive re-ordering fold
        // (`encapsulate` per element) is the reference.
        for boxes in [
            vec![base],
            boxes.clone(),
            boxes.iter().rev().copied().collect(),
        ] {
            let mut reference = boxes[0];
            for b in &boxes[1..] {
                reference.encapsulate(b);
            }
            let got = BoundingBox::encapsulating(boxes).unwrap();
            assert_eq!((got.min, got.max), (reference.min, reference.max));
            assert!(got.is_ordered());
        }
        assert_eq!(BoundingBox::encapsulating([]), None);
        // `make_bounding_box`: the ordering-constructor form
        // with `i64`-clamped far faces is the reference, for
        // positive (fast path), zero and negative sizes, at
        // in-range and edge anchors, in every direction.
        let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        for dir in Direction::ALL {
            for origin in [[100, 64, 200], [i32::MAX - 1, i32::MIN, 0], [i32::MIN; 3]] {
                for size in [[5, 4, 7], [1, 1, 1], [0, 1, 1], [-3, 2, 0], [i32::MAX, 1, 5]] {
                    let [sx, sz] = match dir {
                        Direction::North | Direction::South => [size[0], size[2]],
                        _ => [size[2], size[0]],
                    };
                    let far = [
                        clamp(i64::from(origin[0]) + i64::from(sx) - 1),
                        clamp(i64::from(origin[1]) + i64::from(size[1]) - 1),
                        clamp(i64::from(origin[2]) + i64::from(sz) - 1),
                    ];
                    let reference = BoundingBox::new(origin, far);
                    let got = BoundingBox::make_bounding_box(origin, size, dir);
                    assert_eq!(
                        (got.min, got.max),
                        (reference.min, reference.max),
                        "{dir:?} {origin:?} {size:?}"
                    );
                    assert!(got.is_ordered(), "{dir:?} {origin:?} {size:?}");
                }
            }
        }
    }
}
