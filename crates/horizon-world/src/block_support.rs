//! Block support (`isFaceSturdy`): the native support tests over an
//! already-selected support shape, the cached per-state flags derived from
//! the exported support table, and the unified cached/dynamic dispatch.
//! Selecting a dynamic shape from block/world/entity behavior stays with
//! `dynamic_support` and the caller.
//!
//! Live production path: `worldgen::generator_blocks` loads
//! `BlockSupportRegistry` from `cached-support.nbt` (or restores it via the
//! snapshot in `generator_blocks::snapshot`), and
//! `worldgen::generator_decoration` plus `block_survival` query it while
//! placing/checking blocks, so its answers affect generated output. The
//! exported-facts sturdy bits on `level::Behaviours` are a parallel cache
//! for the level path, not this registry; the two are not merged here.
use std::{
    collections::{
        hash_map::{Entry, RandomState},
        HashMap,
    },
    hash::{BuildHasher, Hasher},
    io,
    sync::OnceLock,
};

use horizon_core::{
    geometry::{Aabb, Axis, Direction, ShapeError, ShapeOp, Vec3, VoxelShape},
    nbt::Tag,
};

use crate::{
    collision::CachedCollisionRegistry,
    compression::invalid,
    dynamic_support::{DynamicSupport, DynamicSupportError, DynamicSupportWorld},
    registry::{BlockRegistry, BlockStateId, BlockTable},
};

/// Hasher for this file's internal maps, whose keys need no second
/// SipHash: the grid-count map is keyed by `grid_hash` output, already a
/// randomly keyed SipHash of the grid (so rehashing it with the default
/// `RandomState` only paid SipHash again per shape for no extra
/// collision resistance), and the flag caches are keyed by shape
/// identity pointers, whose values a table/snapshot cannot choose. A
/// `u64` key therefore passes through unchanged, while a pointer key
/// runs through the splitmix64 finalizer so aligned addresses (zero low
/// bits) still spread over buckets and control bytes. The byte-wise
/// fallback is never taken by either key type; it only keeps the
/// `Hasher` contract total.
#[derive(Clone, Copy, Default)]
struct IdentityKeyHasher(u64);
impl Hasher for IdentityKeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
    fn write_usize(&mut self, value: usize) {
        let mut x = value as u64;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        self.0 = x ^ (x >> 31);
    }
}
#[derive(Clone, Copy, Default)]
struct IdentityKeyBuildHasher;
impl BuildHasher for IdentityKeyBuildHasher {
    type Hasher = IdentityKeyHasher;
    fn build_hasher(&self) -> IdentityKeyHasher {
        IdentityKeyHasher(0)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupportType {
    Full,
    Center,
    Rigid,
}
impl SupportType {
    const ALL: [Self; 3] = [Self::Full, Self::Center, Self::Rigid];

    /// Slot of this type in the cached per-state flag triples below.
    fn index(self) -> usize {
        match self {
            Self::Full => 0,
            Self::Center => 1,
            Self::Rigid => 2,
        }
    }

    pub fn is_supporting(
        self,
        shape: &VoxelShape,
        direction: Direction,
    ) -> Result<bool, ShapeError> {
        self.supported_by(&shape.face_shape(direction)?)
    }
    /// [`Self::is_supporting`] given the shape's face in that direction.
    /// Horizon `SupportType.isSupporting`, operand order included: FULL asks
    /// whether anything of the unit block is left uncovered by the face
    /// (`joinIsNotEmpty(block, face, ONLY_FIRST)`), so a face covering the
    /// whole block face supports even when the shape extends past the cell
    /// (moving piston, extended piston head); CENTER and RIGID ask whether
    /// anything of their required shape is left uncovered by the face
    /// (`joinIsNotEmpty(face, required, ONLY_SECOND)`).
    fn supported_by(self, face: &VoxelShape) -> Result<bool, ShapeError> {
        // Identity fast paths: the empty face leaves every required shape
        // uncovered and the block face covers all of them, so the joins
        // below (each allocating a merged grid) would only re-derive
        // `false`/`true`. These are the two most common faces (air-like
        // and full-cube states, powder snow's full-cube support shape),
        // on both the dynamic query path and the flag derivation below.
        // A fresh-identity empty/block shape misses the shortcut and
        // still gets the same answer from the joins.
        if face.is_empty_identity() {
            return Ok(false);
        }
        if face.is_block() {
            return Ok(true);
        }
        match self {
            Self::Full => Ok(!VoxelShape::block().join_is_not_empty(face, ShapeOp::ONLY_FIRST)?),
            Self::Center => {
                static CENTER: OnceLock<VoxelShape> = OnceLock::new();
                let required = CENTER.get_or_init(|| {
                    // Block.column(2.0, 0.0, 10.0)
                    VoxelShape::from_box(Aabb::new(
                        Vec3::new(0.4375, 0.0, 0.4375),
                        Vec3::new(0.5625, 0.625, 0.5625),
                    ))
                    .expect("valid support shape")
                });
                Ok(!face.join_is_not_empty(required, ShapeOp::ONLY_SECOND)?)
            }
            Self::Rigid => {
                static RIGID: OnceLock<VoxelShape> = OnceLock::new();
                let required = RIGID.get_or_init(|| {
                    // join(block, box(2, 0, 2, 14, 16, 14), ONLY_FIRST): the ring.
                    VoxelShape::block()
                        .join(
                            &VoxelShape::from_box(Aabb::new(
                                Vec3::new(0.125, 0.0, 0.125),
                                Vec3::new(0.875, 1.0, 0.875),
                            ))
                            .expect("valid support inset"),
                            ShapeOp::ONLY_FIRST,
                        )
                        .expect("valid support ring")
                });
                Ok(!face.join_is_not_empty(required, ShapeOp::ONLY_SECOND)?)
            }
        }
    }
}

/// The one owner of the per-state flag computation: every direction's face
/// of `shape` tested against every support type, one bit per direction.
/// The table loader builds the flags with this and the snapshot restore
/// path re-derives them with it, so the two can never drift into separate
/// answers.
fn support_flags(shape: &VoxelShape) -> io::Result<[u8; 3]> {
    // Same identity fast paths as `supported_by`, one level up: an empty
    // shape supports nothing on any face and the block shape supports
    // every type on every face, so deriving either would pay six
    // transient face shapes plus eighteen joins for a known answer.
    // Table load and snapshot re-derivation both run this per distinct
    // shape, and empty/block are the shapes most states share.
    if shape.is_empty_identity() {
        return Ok([0; 3]);
    }
    if shape.is_block() {
        return Ok([0b11_1111; 3]);
    }
    let mut flags = [0; 3];
    // Faces repeat by identity: `face_shape_transient` returns the shape
    // itself on every cube-like axis (a bottom slab's four sides are all
    // the slab) and the canonical empty/block singletons elsewhere, so
    // without this memo one derivation paid the same three joins up to
    // four times for one face. The faces are kept only in this fixed
    // local array for the call -- not on the shape, whose retained faces
    // the transient path exists to avoid -- which also keeps a complex
    // face's identity alive so `same_identity` cannot alias a freed one.
    let mut seen: [Option<(VoxelShape, [bool; 3])>; 6] = std::array::from_fn(|_| None);
    let mut seen_len = 0;
    for direction in Direction::ALL {
        // Not kept on the shape: only these flags are.
        let face = shape
            .face_shape_transient(direction)
            .map_err(|e| invalid(e.to_string()))?;
        let bit = 1 << direction as u8;
        // Copy the memo hit out first: holding the reference into `seen`
        // across the match would block inserting the miss below.
        let memo = seen[..seen_len]
            .iter()
            .flatten()
            .find(|(seen_face, _)| seen_face.same_identity(&face))
            .map(|(_, answers)| *answers);
        let answers = match memo {
            Some(answers) => answers,
            None => {
                let mut answers = [false; 3];
                // A face passing FULL covers the whole unit block, and
                // the CENTER column and RIGID ring are both subsets of
                // that block, so their `required \ face` joins are empty
                // by monotonicity: set all three answers from the one
                // join instead of paying two more merged-grid joins per
                // full face (a slab's underside, a stair's back, ...).
                // The transient face is a fresh identity, so it misses
                // the `is_block` shortcut in `supported_by` even when
                // its geometry is the full block.
                if SupportType::Full
                    .supported_by(&face)
                    .map_err(|e| invalid(e.to_string()))?
                {
                    answers = [true; 3];
                } else {
                    for support in [SupportType::Center, SupportType::Rigid] {
                        if support
                            .supported_by(&face)
                            .map_err(|e| invalid(e.to_string()))?
                        {
                            answers[support.index()] = true;
                        }
                    }
                }
                seen[seen_len] = Some((face, answers));
                seen_len += 1;
                answers
            }
        };
        for support in SupportType::ALL {
            // Slot by `index()`, the same mapping the query side reads,
            // so reordering `ALL` cannot misalign the flag triples.
            if answers[support.index()] {
                flags[support.index()] |= bit;
            }
        }
    }
    Ok(flags)
}
/// Cached branch of BlockState.isFaceSturdy. Dynamic support-shape selection
/// stays explicit as None, even when a context-free approximation looks obvious.
/// Crate-internal: production callers query the unified
/// [`BlockSupportRegistry`], which owns this branch plus the dynamic rules;
/// only the snapshot restore constructs it directly.
pub(crate) struct CachedBlockSupportRegistry<'r> {
    pub(crate) shapes: CachedCollisionRegistry<'r>,
    pub(crate) states: Vec<Option<[u8; 3]>>,
}
impl<'r> CachedBlockSupportRegistry<'r> {
    #[cfg(test)]
    fn from_nbt(tag: &Tag, registry: &'r BlockRegistry) -> io::Result<Self> {
        Self::from_table(BlockTable::check(tag, registry, "support")?)
    }
    fn from_table(table: BlockTable<'_, 'r>) -> io::Result<Self> {
        if table.get("Kind") != Some(&Tag::String("block_support".into())) {
            return Err(invalid("wrong cached support data kind"));
        }
        // The shape parser below is shared with the collision table, whose
        // schema also carries per-context shape rows and the
        // scaffolding-collision state list. Support has no per-context or
        // scaffolding-collision answer -- the dynamic branch owns the
        // context-dependent families -- so either field in a support table
        // declares data this registry would silently drop while publishing
        // the cached shape as the unconditional support shape. Refuse it
        // instead of harmonizing it away.
        if table.get("context_shapes").is_some()
            || table.get("scaffolding_collision").is_some()
        {
            return Err(invalid("collision-only field in cached support data"));
        }
        let registry = table.registry();
        let shapes = CachedCollisionRegistry::from_table(table)?;
        // At most one entry per distinct cached shape: pre-size so the
        // load does not rehash the pointer keys as the cache grows.
        let mut cache: HashMap<*const VoxelShape, [u8; 3], IdentityKeyBuildHasher> =
            HashMap::with_capacity_and_hasher(
                shapes.shapes.len().min(registry.len()),
                IdentityKeyBuildHasher,
            );
        let mut states = Vec::with_capacity(registry.len());
        for id in 0..registry.len() {
            let Some(shape) = shapes.cached_shape(BlockStateId(id as u32))? else {
                states.push(None);
                continue;
            };
            let identity = std::ptr::from_ref(shape);
            // `entry` probes once: get + insert hashed a first-seen
            // shape's pointer twice.
            let flags = match cache.entry(identity) {
                Entry::Occupied(entry) => *entry.get(),
                Entry::Vacant(entry) => *entry.insert(support_flags(shape)?),
            };
            states.push(Some(flags));
        }
        Ok(Self { shapes, states })
    }
    fn registry(&self) -> &'r BlockRegistry {
        self.shapes.registry()
    }
    fn cached_shape(&self, state: BlockStateId) -> io::Result<Option<&VoxelShape>> {
        self.shapes.cached_shape(state)
    }
    pub(crate) fn is_face_sturdy(
        &self,
        state: BlockStateId,
        direction: Direction,
        support: SupportType,
    ) -> io::Result<Option<bool>> {
        let flags = self
            .states
            .get(state.0 as usize)
            .ok_or_else(|| invalid("support state outside registry"))?;
        Ok(flags.map(|flags| flags[support.index()] & (1 << direction as u8) != 0))
    }
}

/// Unified cached/dynamic support dispatch. The dynamic families own their
/// support answer whether or not the table also cached a static shape for
/// the state (a shulker's open plate, a moving piston's entity shape, a
/// bamboo/dripstone position offset, powder snow's full cube over its empty
/// collision shape), exactly as `block_collision` registers them; the
/// cached flags answer only the states no dynamic rule claims. Block-entity
/// queries remain owned by the world, including the moving-piston entity's
/// collision calculation.
pub struct BlockSupportRegistry<'r> {
    pub(crate) cached: CachedBlockSupportRegistry<'r>,
    /// One slot per registry state, indexed by state id like the cached
    /// flag rows: `is_face_sturdy` is a hot survival/decoration query, so
    /// dispatching it through a hash of the id paid a SipHash per call for
    /// what is a dense array index.
    pub(crate) dynamic: Vec<Option<DynamicSupport>>,
}
#[derive(Debug)]
pub enum SupportQueryError<E> {
    Data(io::Error),
    Dynamic(DynamicSupportError<E>),
    Unsupported(BlockStateId),
}
impl<E: std::fmt::Display> std::fmt::Display for SupportQueryError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Data(e) => e.fmt(f),
            Self::Dynamic(e) => e.fmt(f),
            Self::Unsupported(state) => write!(f, "unsupported block support state {}", state.0),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for SupportQueryError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Data(e) => Some(e),
            Self::Dynamic(e) => Some(e),
            Self::Unsupported(_) => None,
        }
    }
}
impl<'r> BlockSupportRegistry<'r> {
    #[cfg(test)]
    pub(crate) fn from_nbt(tag: &Tag, registry: &'r BlockRegistry) -> io::Result<Self> {
        Self::from_table(BlockTable::check(tag, registry, "support")?)
    }
    pub fn from_table(table: BlockTable<'_, 'r>) -> io::Result<Self> {
        // The table loader just derived every flag row from its shape with
        // `support_flags`, so publishing it must not re-derive them all a
        // second time to check them against themselves: that doubled the
        // face/join work of every table load. Only a restored snapshot,
        // whose flags arrive serialized beside the shapes, needs the
        // re-derivation check in `from_cached`.
        Self::build(CachedBlockSupportRegistry::from_table(table)?)
    }
    /// The cached faces, with every dynamic-family state answered by its
    /// dynamic support instead of any static shape the table cached for it.
    pub(crate) fn from_cached(cached: CachedBlockSupportRegistry<'r>) -> io::Result<Self> {
        let registry = cached.registry();
        // Owner-side invariants, so a restored snapshot cannot publish a
        // registry the table loader would never build: one flag row per
        // registry state, only the six direction bits per support type,
        // flags exactly for the states with a cached support shape (the
        // rest are the dynamic branch below), flag values equal to the
        // ones those shapes produce, and the shape-table bounds below.
        // The flags are serialized beside the shapes, so presence and mask
        // checks alone would let a stale or corrupt snapshot flip a sturdy
        // answer the shapes never gave.
        // The shape mapping itself is checked first, before the shape
        // validation and grid hashing below: `cached_shape` indexes the
        // shape table with it, so a corrupt mapping (a row per state is
        // not enough if an id points past the table) must refuse the
        // snapshot up front instead of after paying that bounded but
        // real work -- up to the validation cap -- for a snapshot that
        // is then discarded anyway, and a mapping longer than the
        // registry would publish a registry the snapshot round-trip
        // then rejects. The scan itself is the same one this check
        // always paid, so a valid snapshot's work is unchanged.
        if cached.states.len() != registry.len()
            || cached.shapes.state_shapes.len() != registry.len()
        {
            return Err(invalid("support state count differs from the registry"));
        }
        if cached
            .shapes
            .state_shapes
            .iter()
            .any(|id| *id < -1 || (*id >= 0 && *id as usize >= cached.shapes.shapes.len()))
        {
            return Err(invalid("support shape mapping outside the shape table"));
        }
        // The table loader refuses the collision-only fields (per-context
        // shape rows, the scaffolding-collision list, and the outline
        // edges derived from those rows) rather than dropping them; a
        // restored snapshot must not smuggle them back in beside the
        // support shapes, or it publishes a registry the loader would
        // never build and the next snapshot capture preserves the data.
        if !cached.shapes.contexts.is_empty()
            || !cached.shapes.scaffolding_collision.is_empty()
            || !cached.shapes.outline_edges.is_empty()
        {
            return Err(invalid("collision-only data in restored support shapes"));
        }
        // The loader bounds the shape table (at most ten entries per
        // registry state, plus the two canonical empty/block singletons
        // outside that per-state budget -- the same `+ 2` here, or a
        // table the loader built at its bound would have its snapshot
        // refused and be reread on every start), counts its distinct
        // grids into `grid_count` (never more than the entries, and
        // zero only for an empty table),
        // refuses a second canonical empty/block identity, and claims
        // canonical identities only when both singletons are present.
        // The claim is exact in the other direction too: a false claim
        // beside both singletons needs a further entry that could be the
        // untagged one (an untagged or zero-tagged entry is a fresh
        // identity, never a singleton), so both singletons as the only
        // entries must both have been tagged canonical and the loader
        // would have claimed the identities.
        // None of that is re-derived from the serialized shapes beside
        // them, so a snapshot violating it would publish a registry the
        // loader would never build and the next capture would preserve
        // the claim. The exact distinct-grid count is recomputed below,
        // once the coordinate checks have bounded every shape's grid.
        if cached.shapes.shapes.len() > registry.len().saturating_mul(10).saturating_add(2)
            || cached.shapes.grid_count > cached.shapes.shapes.len()
            || cached.shapes.shapes.is_empty() != (cached.shapes.grid_count == 0)
        {
            return Err(invalid("restored support shape table outside loader bounds"));
        }
        let (mut empty_identities, mut block_identities) = (0usize, 0usize);
        for shape in &cached.shapes.shapes {
            empty_identities += usize::from(shape.is_empty_identity());
            block_identities += usize::from(shape.is_block());
        }
        if empty_identities > 1
            || block_identities > 1
            || (cached.shapes.canonical_identities
                && (empty_identities == 0 || block_identities == 0))
            || (!cached.shapes.canonical_identities
                && empty_identities == 1
                && block_identities == 1
                && cached.shapes.shapes.len() == 2)
        {
            return Err(invalid("canonical support shape identities differ from the loader"));
        }
        // The loader likewise refuses, on every entry referenced or not,
        // coordinates VoxelShape itself accepts: a non-finite or repeated
        // coordinate, finite endpoints whose span overflows to infinity,
        // and a degenerate grid whose edge walk the occupancy does not
        // bound. None is re-derived from the serialized shapes beside
        // them, so without this a restored snapshot publishes (and the
        // next capture preserves) a shape whose bounds poison every
        // support join, or whose edge walk hangs its consumers.
        // The per-shape caps do not bound the total work below: a
        // repeated-grid snapshot entry is a few bytes (`FreshOf`), where
        // a loader entry carries its coordinates and occupancy in the
        // table file, so a small snapshot could otherwise amplify one
        // large grid into hundreds of thousands of coordinate scans and
        // grid hashes (each up to a million cells) and hang startup in
        // this validation. Bound what the validation and hashing walk:
        // a cell is hashed as one packed bit, but a coordinate is
        // hashed as a whole `u64`, so counting it as one unit let
        // fifteen fresh copies of a million-coordinate degenerate grid
        // (no cells at all) pass this bound and hash over a hundred
        // megabytes of coordinates from a few snapshot bytes. Weight
        // coordinates by their hashed bytes, plus a fixed per-entry
        // cost; the snapshot is a disposable cache, so refusing it
        // only rereads the tables.
        let mut validation_work = 0usize;
        for shape in &cached.shapes.shapes {
            let cells = shape
                .sizes()
                .iter()
                .try_fold(1usize, |acc, size| acc.checked_mul(*size));
            let coordinates = Axis::ALL
                .iter()
                .map(|axis| shape.coordinates(*axis).len())
                .sum::<usize>();
            let key_bytes = coordinates
                .checked_mul(8)
                .and_then(|bytes| bytes.checked_add(128));
            validation_work = match cells.zip(key_bytes).and_then(|(cells, key_bytes)| {
                validation_work
                    .checked_add(key_bytes)
                    .and_then(|work| work.checked_add(cells))
            }) {
                Some(work) if work <= 16_777_216 => work,
                _ => return Err(invalid("restored support shape table too large")),
            };
            let mut walk = 1usize;
            for axis in Axis::ALL {
                let coords = shape.coordinates(axis);
                // One pass instead of a finiteness scan plus a window
                // scan: `!(pair[0] < pair[1])` refuses a repeated or
                // decreasing coordinate and any NaN (every comparison
                // with it is false), and a non-finite interior value
                // breaks the strict increase on one side, so only the
                // endpoints need their own finiteness check (`-inf`
                // first or `+inf` last still increases strictly).
                if coords.first().is_some_and(|value| !value.is_finite())
                    || coords.last().is_some_and(|value| !value.is_finite())
                    || coords.windows(2).any(|pair| !(pair[0] < pair[1]))
                    || (coords.len() >= 2
                        && !(coords[coords.len() - 1] - coords[0]).is_finite())
                {
                    return Err(invalid(
                        "restored support shape coordinates differ from the loader",
                    ));
                }
                walk = match walk.checked_mul(coords.len().max(1)) {
                    Some(walk) if walk <= 16_777_216 => walk,
                    _ => return Err(invalid("restored support shape grid too large")),
                };
            }
        }
        // The loader's `grid_count` is the exact number of distinct
        // grids it keyed the entries by (coordinates, occupancy, cube
        // flag and coordinate axes, discrete extrema -- the same key
        // the snapshot capture dedupes repeated grids with), not merely
        // a number inside the bounds above: two distinct grids counted
        // as one, or one repeated grid counted twice, both pass those
        // bounds yet publish a count the loader would never build and
        // the next capture preserves. Recompute it from the shapes.
        // Bail out as soon as the count is unreachable either way, so a
        // corrupt count does not pay for hashing every remaining shape.
        // The count is recomputed without retaining a grid key per
        // distinct grid: each shape is hashed in one streaming pass
        // over exactly the key's fields (coordinate bit patterns, so
        // `-0.0` stays a distinct grid from `0.0`; occupancy packed a
        // word at a time), and only a hash match pays the exact
        // field-by-field comparison against the representative shape
        // already counted under that hash, so a collision can never
        // merge two grids the loader counted apart. Retaining the
        // keys instead allocated a coordinate vector and an occupancy
        // vector per shape, hashed both again on insert, and rehashed
        // every retained key on each table growth. The hasher is
        // randomly keyed per restore, as the retained-key set's was,
        // so a crafted snapshot cannot force the collisions that
        // would make the exact comparisons quadratic.
        fn same_grid(a: &VoxelShape, b: &VoxelShape) -> bool {
            a.is_cube() == b.is_cube()
                && a.cube_coordinate_axes() == b.cube_coordinate_axes()
                && a.discrete_bounds() == b.discrete_bounds()
                && a.sizes() == b.sizes()
                && Axis::ALL.into_iter().all(|axis| {
                    let (a, b) = (a.coordinates(axis), b.coordinates(axis));
                    a.len() == b.len()
                        && a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits())
                })
                && {
                    let sizes = a.sizes();
                    (0..sizes[0]).all(|x| {
                        (0..sizes[1]).all(|y| {
                            (0..sizes[2]).all(|z| {
                                a.is_full(x as i32, y as i32, z as i32)
                                    == b.is_full(x as i32, y as i32, z as i32)
                            })
                        })
                    })
                }
        }
        fn grid_hash(shape: &VoxelShape, state: &RandomState) -> u64 {
            let mut hasher = state.build_hasher();
            let (min, max) = shape.discrete_bounds();
            for value in min.iter().chain(&max) {
                hasher.write_i32(*value);
            }
            let axes = shape.cube_coordinate_axes();
            hasher.write_u8(
                u8::from(shape.is_cube())
                    | u8::from(axes[0]) << 1
                    | u8::from(axes[1]) << 2
                    | u8::from(axes[2]) << 3,
            );
            for axis in Axis::ALL {
                let coords = shape.coordinates(axis);
                hasher.write_usize(coords.len());
                for value in coords {
                    hasher.write_u64(value.to_bits());
                }
            }
            let sizes = shape.sizes();
            for size in sizes {
                hasher.write_usize(size);
            }
            let mut word = 0u64;
            let mut bits = 0u32;
            for x in 0..sizes[0] {
                for y in 0..sizes[1] {
                    for z in 0..sizes[2] {
                        if shape.is_full(x as i32, y as i32, z as i32) {
                            word |= 1 << bits;
                        }
                        bits += 1;
                        if bits == 64 {
                            hasher.write_u64(word);
                            word = 0;
                            bits = 0;
                        }
                    }
                }
            }
            if bits > 0 {
                hasher.write_u64(word);
            }
            hasher.finish()
        }
        let hash_state = RandomState::new();
        // Pre-sized to the count being verified (already bounded by
        // the entry count above): growing would rehash, and the
        // distinct count can pass the claimed count by at most the
        // one entry the bail below then refuses.
        let mut representatives: HashMap<u64, usize, IdentityKeyBuildHasher> =
            HashMap::with_capacity_and_hasher(
                cached
                    .shapes
                    .grid_count
                    .saturating_add(1)
                    .min(cached.shapes.shapes.len()),
                IdentityKeyBuildHasher,
            );
        // Further representatives sharing a hash with an earlier grid;
        // empty unless two distinct grids collide.
        let mut colliding: Vec<(u64, usize)> = Vec::new();
        let mut distinct = 0usize;
        for (index, shape) in cached.shapes.shapes.iter().enumerate() {
            if distinct > cached.shapes.grid_count
                || distinct + (cached.shapes.shapes.len() - index) < cached.shapes.grid_count
            {
                return Err(invalid("restored support grid count differs from the shapes"));
            }
            let hash = grid_hash(shape, &hash_state);
            match representatives.get(&hash) {
                None => {
                    representatives.insert(hash, index);
                    distinct += 1;
                }
                Some(&representative)
                    if same_grid(&cached.shapes.shapes[representative], shape) => {}
                Some(_) => {
                    if !colliding.iter().any(|&(colliding_hash, representative)| {
                        colliding_hash == hash
                            && same_grid(&cached.shapes.shapes[representative], shape)
                    }) {
                        colliding.push((hash, index));
                        distinct += 1;
                    }
                }
            }
        }
        if distinct != cached.shapes.grid_count {
            return Err(invalid("restored support grid count differs from the shapes"));
        }
        // Pre-sized like the table loader's cache: at most one entry
        // per distinct cached shape.
        let mut derived: HashMap<*const VoxelShape, [u8; 3], IdentityKeyBuildHasher> =
            HashMap::with_capacity_and_hasher(
                cached.shapes.shapes.len().min(registry.len()),
                IdentityKeyBuildHasher,
            );
        for (id, flags) in cached.states.iter().enumerate() {
            if flags.is_some_and(|flags| flags.iter().any(|mask| mask & !0b11_1111 != 0)) {
                return Err(invalid("support flag bits outside the direction mask"));
            }
            match (flags, cached.cached_shape(BlockStateId(id as u32))?) {
                (None, None) => {}
                (Some(flags), Some(shape)) => {
                    let identity = std::ptr::from_ref(shape);
                    let expected = match derived.entry(identity) {
                        Entry::Occupied(entry) => *entry.get(),
                        Entry::Vacant(entry) => *entry.insert(support_flags(shape)?),
                    };
                    if *flags != expected {
                        return Err(invalid("support flags differ from the support shapes"));
                    }
                }
                _ => {
                    return Err(invalid("support flags differ from the support shapes"));
                }
            }
        }
        Self::build(cached)
    }
    /// Register the dynamic families over an already-trusted cached branch:
    /// either the table loader's just-derived flags or a snapshot's flags
    /// after `from_cached` re-derived and matched them.
    fn build(cached: CachedBlockSupportRegistry<'r>) -> io::Result<Self> {
        let registry = cached.registry();
        let mut dynamic = Vec::with_capacity(registry.len());
        for id in 0..registry.len() {
            let id = BlockStateId(id as u32);
            let state = registry
                .state(id)
                .ok_or_else(|| invalid("support state outside registry"))?;
            // Register the dynamic rule whether or not a static shape was
            // cached for the state: the cached shape cannot see the block
            // entity or the position offset the rule answers from. A
            // descriptor the rule cannot read is a data error only when no
            // cached shape could answer instead (the `block_collision`
            // rule), so an unreadable shulker facing beside a cached shape
            // keeps the cached answer rather than failing the load.
            // Presence is already recorded in the flag row: the table
            // loader pushes `Some` exactly for the states with a cached
            // shape, and `from_cached` refused any snapshot whose rows
            // and shapes disagree, so reading it back here spares a
            // second shape-table lookup (mapping row plus shape index)
            // per state at load. A missing row is refused here rather
            // than published, so the hole cannot defer to a `Data`
            // error mid-query.
            let has_cached = cached
                .states
                .get(id.0 as usize)
                .ok_or_else(|| invalid("support state outside registry"))?
                .is_some();
            let behavior = match DynamicSupport::from_state(state) {
                Ok(behavior) => behavior,
                Err(error) => {
                    if !has_cached {
                        return Err(error);
                    }
                    None
                }
            };
            // Every state must be claimed by a branch: the exporter omits
            // the cached shape only for the dynamic families above, so a
            // plain state with neither shape nor rule is corrupt table or
            // snapshot data. Publishing it would defer the failure to an
            // `Unsupported` error mid-query in decoration/survival/fluid
            // placement instead of refusing the load (or, for a snapshot,
            // falling back to reading the tables).
            if behavior.is_none() && !has_cached {
                return Err(invalid(
                    "support state has no cached or dynamic support shape",
                ));
            }
            dynamic.push(behavior);
        }
        Ok(Self { cached, dynamic })
    }
    pub fn registry(&self) -> &'r BlockRegistry {
        self.cached.registry()
    }
    pub fn is_face_sturdy<W: DynamicSupportWorld>(
        &self,
        world: &mut W,
        state: BlockStateId,
        position: [i32; 3],
        direction: Direction,
        support: SupportType,
    ) -> Result<bool, SupportQueryError<W::Error>> {
        // A state outside the registry has no support answer:
        // `Unsupported`. Letting it fall through to the cached branch
        // leaked that branch's io error as `Data`, so a caller
        // distinguishing "no answer for this state" from "the loaded
        // table is corrupt" misclassified it as table corruption the
        // load-time validation already excluded. Construction claims
        // every in-registry state for a branch, so the `Unsupported`
        // below is only a defensive fallback.
        if state.0 as usize >= self.registry().len() {
            return Err(SupportQueryError::Unsupported(state));
        }
        if let Some(behavior) = self
            .dynamic
            .get(state.0 as usize)
            .and_then(Option::as_ref)
        {
            return behavior
                .is_face_sturdy(world, position, direction, support)
                .map_err(SupportQueryError::Dynamic);
        }
        self.cached
            .is_face_sturdy(state, direction, support)
            .map_err(SupportQueryError::Data)?
            .ok_or(SupportQueryError::Unsupported(state))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(min: [f64; 3], max: [f64; 3]) -> VoxelShape {
        VoxelShape::from_box(Aabb::new(
            Vec3::new(min[0], min[1], min[2]),
            Vec3::new(max[0], max[1], max[2]),
        ))
        .unwrap()
    }

    #[test]
    fn full_block_supports_every_type_on_every_face() {
        for direction in Direction::ALL {
            for support in SupportType::ALL {
                assert!(
                    support
                        .is_supporting(&VoxelShape::block(), direction)
                        .unwrap(),
                    "{support:?} {direction:?}"
                );
            }
        }
    }

    /// The identity fast paths in `supported_by`/`support_flags` must
    /// return exactly what the joins return: nothing for the empty
    /// shape, every type on every face for the block shape. Fresh
    /// identities miss the shortcut, so they pin the join answers the
    /// shortcut has to match.
    #[test]
    fn identity_shapes_match_the_join_answers() {
        assert_eq!(support_flags(&VoxelShape::empty()).unwrap(), [0; 3]);
        assert_eq!(
            support_flags(&VoxelShape::block()).unwrap(),
            [0b11_1111; 3]
        );
        assert_eq!(
            support_flags(&VoxelShape::empty().fresh_identity()).unwrap(),
            [0; 3]
        );
        assert_eq!(
            support_flags(&VoxelShape::block().fresh_identity()).unwrap(),
            [0b11_1111; 3]
        );
        for support in SupportType::ALL {
            assert!(!support.supported_by(&VoxelShape::empty()).unwrap());
            assert!(support.supported_by(&VoxelShape::block()).unwrap());
            assert!(!support
                .supported_by(&VoxelShape::empty().fresh_identity())
                .unwrap());
            assert!(support
                .supported_by(&VoxelShape::block().fresh_identity())
                .unwrap());
        }
    }

    #[test]
    fn full_is_block_minus_face_not_equality_with_the_block() {
        // A face covering the unit block and extending past the cell (the
        // moving-piston/extended-head case) still supports FULL: vanilla
        // tests ONLY_FIRST of (block, face), not XOR equality.
        let oversized = shape([-0.25, 0.0, -0.25], [1.25, 1.0, 1.25]);
        for support in SupportType::ALL {
            assert!(support.supported_by(&oversized).unwrap(), "{support:?}");
        }
        // Anything of the block left uncovered fails FULL.
        let slab_face = shape([0.0, 0.0, 0.0], [1.0, 0.5, 1.0]);
        assert!(!SupportType::Full.supported_by(&slab_face).unwrap());
        assert!(!SupportType::Full
            .supported_by(&VoxelShape::empty())
            .unwrap());
    }

    #[test]
    fn center_and_rigid_require_their_own_shapes() {
        // The 2px centre column supports CENTER only.
        let column = shape([0.4375, 0.0, 0.4375], [0.5625, 1.0, 0.5625]);
        assert!(SupportType::Center
            .is_supporting(&column, Direction::Up)
            .unwrap());
        assert!(!SupportType::Full
            .is_supporting(&column, Direction::Up)
            .unwrap());
        assert!(!SupportType::Rigid
            .is_supporting(&column, Direction::Up)
            .unwrap());
        // The ring outside the 2px inset supports RIGID only: its hole
        // leaves both the full face and the centre column uncovered.
        let ring = VoxelShape::block()
            .join(
                &shape([0.125, 0.0, 0.125], [0.875, 1.0, 0.875]),
                ShapeOp::ONLY_FIRST,
            )
            .unwrap();
        assert!(SupportType::Rigid.supported_by(&ring).unwrap());
        assert!(!SupportType::Full.supported_by(&ring).unwrap());
        assert!(!SupportType::Center.supported_by(&ring).unwrap());
    }

    /// A restored snapshot's flags are re-derived from its shapes: flipping
    /// one sturdy bit beside an empty support shape is refused, so the
    /// snapshot is ignored and the tables are read instead of publishing a
    /// sturdy answer the shape never gave.
    #[test]
    fn restored_flags_must_match_their_shapes() {
        let names = ["minecraft:air", "minecraft:stone"];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(names.iter().map(|n| Tag::String((*n).into())).collect()),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let states = (0..registry.len())
            .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
            .collect::<Vec<_>>();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let tag = Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("Kind", Tag::String("block_support".into())),
            ("states", Tag::List(states)),
            ("shapes", Tag::List(vec![empty])),
            ("cached_shapes", Tag::IntArray(vec![0; registry.len()])),
        ]);
        let restored = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        let support = BlockSupportRegistry::from_cached(restored).unwrap();
        assert_eq!(
            support
                .cached
                .is_face_sturdy(BlockStateId(1), Direction::Up, SupportType::Full)
                .unwrap(),
            Some(false)
        );
        let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        tampered.states[1] = Some([1 << Direction::Up as u8, 0, 0]);
        assert!(BlockSupportRegistry::from_cached(tampered).is_err());
        // A corrupt shape mapping is refused, not panicked on: an id past
        // the shape table, an id below the no-shape marker, and a mapping
        // with a row the registry does not have.
        for mapping in [999, -2] {
            let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
            tampered.shapes.state_shapes[1] = mapping;
            assert!(
                BlockSupportRegistry::from_cached(tampered).is_err(),
                "mapping {mapping}"
            );
        }
        let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        tampered.shapes.state_shapes.push(-1);
        assert!(BlockSupportRegistry::from_cached(tampered).is_err());
        // The shape table's loader bounds are restored with it: a canonical
        // claim without both singletons, a grid count the entries cannot
        // hold, more entries than the loader's bound, and a second
        // canonical empty identity are each refused instead of published
        // and preserved by the next snapshot capture.
        let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        tampered.shapes.canonical_identities = true;
        assert!(
            BlockSupportRegistry::from_cached(tampered).is_err(),
            "canonical claim without singletons"
        );
        for grid_count in [0, 2] {
            let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
            tampered.shapes.grid_count = grid_count;
            assert!(
                BlockSupportRegistry::from_cached(tampered).is_err(),
                "grid_count {grid_count}"
            );
        }
        // The count is exact, not just in bounds: a second distinct
        // (unreferenced) grid counted as one, and the one grid repeated
        // counted as two, are each refused, while the true counts --
        // two distinct grids, and a repeated grid still counting once
        // -- restore.
        let slab = shape([0.0, 0.0, 0.0], [1.0, 0.5, 1.0]);
        let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        tampered.shapes.shapes.push(slab.clone());
        assert!(
            BlockSupportRegistry::from_cached(tampered).is_err(),
            "two distinct grids counted as one"
        );
        let mut restored = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        restored.shapes.shapes.push(slab);
        restored.shapes.grid_count = 2;
        assert!(
            BlockSupportRegistry::from_cached(restored).is_ok(),
            "two distinct grids counted as two"
        );
        let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        let repeated = tampered.shapes.shapes[0].clone();
        tampered.shapes.shapes.push(repeated);
        tampered.shapes.grid_count = 2;
        assert!(
            BlockSupportRegistry::from_cached(tampered).is_err(),
            "one repeated grid counted as two"
        );
        let mut restored = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        let repeated = restored.shapes.shapes[0].clone();
        restored.shapes.shapes.push(repeated);
        assert!(
            BlockSupportRegistry::from_cached(restored).is_ok(),
            "one repeated grid counted as one"
        );
        // The recomputed count stays exact on the key fields a
        // streaming hash could silently merge: coordinate bit
        // patterns (`-0.0` is a distinct grid from `0.0`, as the
        // loader's key has it), occupancy alone (same coordinates
        // and discrete extrema, one interior cell differing), and
        // discrete extrema alone (same empty grid, different
        // retained range). Each pair beside the table's empty grid
        // is three distinct grids, never two, and a fresh copy of
        // one member still counts once.
        let grid_pairs: [(&str, VoxelShape, VoxelShape); 3] = [
            (
                "negative zero coordinate",
                VoxelShape::from_grid(
                    [vec![-0.0, 1.0], vec![0.0, 1.0], vec![0.0, 1.0]],
                    &[true],
                )
                .unwrap(),
                VoxelShape::from_grid(
                    [vec![0.0, 1.0], vec![0.0, 1.0], vec![0.0, 1.0]],
                    &[true],
                )
                .unwrap(),
            ),
            (
                "interior occupancy",
                VoxelShape::from_grid(
                    [vec![0.0, 0.25, 0.5, 0.75], vec![0.0, 1.0], vec![0.0, 1.0]],
                    &[true, false, true],
                )
                .unwrap(),
                VoxelShape::from_grid(
                    [vec![0.0, 0.25, 0.5, 0.75], vec![0.0, 1.0], vec![0.0, 1.0]],
                    &[true, true, true],
                )
                .unwrap(),
            ),
            (
                "discrete extrema",
                VoxelShape::from_grid([vec![0.0, 1.0], vec![0.0], vec![0.0]], &[])
                    .unwrap()
                    .with_discrete_bounds([0; 3], [0; 3])
                    .unwrap(),
                VoxelShape::from_grid([vec![0.0, 1.0], vec![0.0], vec![0.0]], &[])
                    .unwrap()
                    .with_discrete_bounds([0; 3], [1, 0, 0])
                    .unwrap(),
            ),
        ];
        for (label, first, second) in grid_pairs {
            let mut restored = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
            restored.shapes.shapes.push(first.fresh_identity());
            restored.shapes.shapes.push(second.fresh_identity());
            restored.shapes.shapes.push(first.fresh_identity());
            restored.shapes.grid_count = 3;
            assert!(
                BlockSupportRegistry::from_cached(restored).is_ok(),
                "{label}: three distinct grids with one repeat"
            );
            let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
            tampered.shapes.shapes.push(first.fresh_identity());
            tampered.shapes.shapes.push(second.fresh_identity());
            tampered.shapes.grid_count = 2;
            assert!(
                BlockSupportRegistry::from_cached(tampered).is_err(),
                "{label}: distinct grids counted as one"
            );
        }
        // The entry bound is the loader's exactly -- ten per registry
        // state plus the two canonical singletons outside that budget:
        // a table at the bound restores, since the loader built it and
        // refusing its snapshot would reread the tables on every start,
        // while one entry past the bound is refused.
        let mut restored = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        while restored.shapes.shapes.len() < registry.len() * 10 + 2 {
            let shape = restored.shapes.shapes[0].clone();
            restored.shapes.shapes.push(shape);
        }
        assert!(
            BlockSupportRegistry::from_cached(restored).is_ok(),
            "shape table at the loader bound"
        );
        let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        while tampered.shapes.shapes.len() <= registry.len() * 10 + 2 {
            let shape = tampered.shapes.shapes[0].clone();
            tampered.shapes.shapes.push(shape);
        }
        assert!(
            BlockSupportRegistry::from_cached(tampered).is_err(),
            "too many shapes"
        );
        let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        tampered.shapes.shapes[0] = VoxelShape::empty();
        tampered.shapes.shapes.push(VoxelShape::empty());
        assert!(
            BlockSupportRegistry::from_cached(tampered).is_err(),
            "duplicate canonical empty identity"
        );
        // The canonical claim is exact in the other direction too: both
        // singletons as the only entries must both have been tagged
        // canonical (an untagged or zero-tagged entry is a fresh
        // identity), so a false claim beside just those two is refused,
        // while the true claim, and a false claim with a third entry
        // that could be the untagged one, restore.
        let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        tampered.shapes.shapes = vec![VoxelShape::empty(), VoxelShape::block()];
        tampered.shapes.grid_count = 2;
        assert!(
            BlockSupportRegistry::from_cached(tampered).is_err(),
            "false canonical claim beside only the singletons"
        );
        let mut restored = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        restored.shapes.shapes = vec![VoxelShape::empty(), VoxelShape::block()];
        restored.shapes.grid_count = 2;
        restored.shapes.canonical_identities = true;
        assert!(
            BlockSupportRegistry::from_cached(restored).is_ok(),
            "true canonical claim beside only the singletons"
        );
        let mut restored = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        restored.shapes.shapes = vec![
            VoxelShape::empty(),
            VoxelShape::block(),
            VoxelShape::empty().fresh_identity(),
        ];
        restored.shapes.grid_count = 2;
        assert!(
            BlockSupportRegistry::from_cached(restored).is_ok(),
            "false canonical claim with a third entry"
        );
        // Coordinate invariants the loader enforces on every entry,
        // referenced or not: VoxelShape itself accepts an infinite or
        // repeated coordinate, finite endpoints whose span overflows,
        // and a degenerate grid whose edge walk its empty occupancy does
        // not bound, so each is refused as an unreferenced entry instead
        // of published and preserved by the next snapshot capture.
        let wide: Vec<f64> = (0..=4096).map(|i| i as f64).collect();
        for (label, shape) in [
            (
                "infinite coordinate",
                VoxelShape::from_grid(
                    [vec![0.0, f64::INFINITY], vec![0.0, 1.0], vec![0.0, 1.0]],
                    &[true],
                )
                .unwrap(),
            ),
            (
                // `-inf` first still increases strictly, so only the
                // endpoint finiteness check refuses it.
                "negative infinite first coordinate",
                VoxelShape::from_grid(
                    [vec![f64::NEG_INFINITY, 0.0], vec![0.0, 1.0], vec![0.0, 1.0]],
                    &[true],
                )
                .unwrap(),
            ),
            (
                "repeated coordinate",
                VoxelShape::from_grid(
                    [vec![0.0, 0.0, 1.0], vec![0.0, 1.0], vec![0.0, 1.0]],
                    &[false, true],
                )
                .unwrap(),
            ),
            (
                "span overflow",
                VoxelShape::from_grid(
                    [vec![-1e308, 1e308], vec![0.0, 1.0], vec![0.0, 1.0]],
                    &[true],
                )
                .unwrap(),
            ),
            (
                "edge walk too large",
                VoxelShape::from_grid([wide.clone(), wide, vec![0.0]], &[]).unwrap(),
            ),
        ] {
            let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
            tampered.shapes.shapes.push(shape);
            assert!(
                BlockSupportRegistry::from_cached(tampered).is_err(),
                "{label}"
            );
        }
        // The per-shape caps do not bound the summed validation work: a
        // repeated-grid snapshot entry is a few bytes, so seventeen
        // fresh copies of one million-cell grid -- each entry inside
        // every per-shape bound, the table inside ten entries per
        // state, the grid count exact -- must be refused for the total
        // coordinate/cell walk instead of hashing every copy.
        let axis: Vec<f64> = (0..=1024).map(|i| i as f64 / 1024.0).collect();
        let large = VoxelShape::from_grid(
            [axis.clone(), axis, vec![0.0, 1.0]],
            &vec![false; 1024 * 1024],
        )
        .unwrap();
        let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        for _ in 0..17 {
            tampered.shapes.shapes.push(large.fresh_identity());
        }
        tampered.shapes.grid_count = 2;
        assert!(
            BlockSupportRegistry::from_cached(tampered).is_err(),
            "repeated large grid amplifies validation work"
        );
        // The bound weights what the grid hash walks, not just the
        // entries it visits: a degenerate grid carries no cells, but
        // its million coordinates are hashed as whole `u64`s, so
        // three fresh copies of it -- a few snapshot bytes each, the
        // grid count exact -- must be refused instead of hashing
        // some 24 MB of coordinates, while one copy restores.
        let wide: Vec<f64> = (0..=1_048_576).map(|i| i as f64).collect();
        let wide = VoxelShape::from_grid([wide, vec![0.0], vec![0.0]], &[]).unwrap();
        let mut restored = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        restored.shapes.shapes.push(wide.fresh_identity());
        restored.shapes.grid_count = 2;
        assert!(
            BlockSupportRegistry::from_cached(restored).is_ok(),
            "one wide-coordinate grid"
        );
        let mut tampered = CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        for _ in 0..3 {
            tampered.shapes.shapes.push(wide.fresh_identity());
        }
        tampered.shapes.grid_count = 2;
        assert!(
            BlockSupportRegistry::from_cached(tampered).is_err(),
            "repeated wide-coordinate grid amplifies retained grid keys"
        );
    }

    struct NoEntities;
    impl DynamicSupportWorld for NoEntities {
        type Error = io::Error;
        fn shulker_is_closed(&mut self, _position: [i32; 3]) -> Result<Option<bool>, io::Error> {
            Ok(None)
        }
        fn moving_piston_shape(
            &mut self,
            _position: [i32; 3],
        ) -> Result<Option<VoxelShape>, io::Error> {
            Ok(None)
        }
    }

    /// A dynamic family owns its support answer even when the table cached
    /// a static shape for it: powder snow cached as its empty collision
    /// shape still supports as the full cube its support shape is. A
    /// descriptor the dynamic rule cannot read (a shulker box with no
    /// facing) beside a cached shape keeps the cached answer instead of
    /// failing the load.
    #[test]
    fn dynamic_support_overrides_a_cached_static_shape() {
        let names = [
            "minecraft:powder_snow",
            "minecraft:shulker_box",
            "minecraft:stone",
        ];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(names.iter().map(|n| Tag::String((*n).into())).collect()),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let states = (0..registry.len())
            .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
            .collect::<Vec<_>>();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let tag = Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("Kind", Tag::String("block_support".into())),
            ("states", Tag::List(states)),
            ("shapes", Tag::List(vec![empty])),
            ("cached_shapes", Tag::IntArray(vec![0; registry.len()])),
        ]);
        let support = BlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        // Dispatch is dense by state id: one slot per registry state, the
        // dynamic rule in its own state's slot, and no slot for the
        // unreadable-descriptor fallback or the plain cached state.
        assert_eq!(support.dynamic.len(), registry.len());
        assert!(support.dynamic[0].is_some(), "powder snow slot");
        assert!(support.dynamic[1].is_none(), "unreadable shulker slot");
        assert!(support.dynamic[2].is_none(), "stone slot");
        let sturdy = |support: &BlockSupportRegistry<'_>, id: u32| {
            support.is_face_sturdy(
                &mut NoEntities,
                BlockStateId(id),
                [0, 0, 0],
                Direction::Up,
                SupportType::Full,
            )
        };
        // The cached empty shape alone would answer false for all three.
        assert!(sturdy(&support, 0).unwrap(), "powder snow supports full");
        assert!(!sturdy(&support, 1).unwrap(), "unreadable shulker: cached");
        assert!(!sturdy(&support, 2).unwrap(), "stone: cached empty");
        // The table loader publishes its just-derived flags without the
        // snapshot re-derivation check; both paths must answer identically
        // for every state, direction, and support type.
        let restored = BlockSupportRegistry::from_cached(
            CachedBlockSupportRegistry::from_nbt(&tag, registry).unwrap(),
        )
        .unwrap();
        for id in 0..3 {
            for direction in Direction::ALL {
                for support_type in SupportType::ALL {
                    let answer = |support_registry: &BlockSupportRegistry<'_>| {
                        support_registry.is_face_sturdy(
                            &mut NoEntities,
                            BlockStateId(id),
                            [0, 0, 0],
                            direction,
                            support_type,
                        )
                    };
                    assert_eq!(
                        answer(&support).unwrap(),
                        answer(&restored).unwrap(),
                        "state {id} {direction:?} {support_type:?}"
                    );
                }
            }
        }
    }

    /// A plain state with neither a cached shape nor a dynamic rule is
    /// corrupt data, refused at construction: the exporter omits the
    /// cached shape only for dynamic families (powder snow here, which
    /// still answers through its rule), so publishing the plain state
    /// would defer the failure to an `Unsupported` error mid-query. The
    /// same hole arriving through a restored snapshot (shape and flags
    /// both dropped for the plain state) is refused too, so the snapshot
    /// is ignored and the tables are read instead.
    #[test]
    fn a_state_no_branch_claims_fails_construction() {
        let names = ["minecraft:powder_snow", "minecraft:stone"];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(names.iter().map(|n| Tag::String((*n).into())).collect()),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let states = (0..registry.len())
            .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
            .collect::<Vec<_>>();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let tag = |cached_shapes: Vec<i32>| {
            Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("Kind", Tag::String("block_support".into())),
                ("states", Tag::List(states.clone())),
                ("shapes", Tag::List(vec![empty.clone()])),
                ("cached_shapes", Tag::IntArray(cached_shapes)),
            ])
        };
        // Stone unclaimed fails the load; powder snow uncached beside a
        // cached stone loads and answers through its dynamic rule.
        assert!(BlockSupportRegistry::from_nbt(&tag(vec![-1, -1]), registry).is_err());
        let support = BlockSupportRegistry::from_nbt(&tag(vec![-1, 0]), registry).unwrap();
        let sturdy = |id: u32| {
            support.is_face_sturdy(
                &mut NoEntities,
                BlockStateId(id),
                [0, 0, 0],
                Direction::Up,
                SupportType::Full,
            )
        };
        assert!(sturdy(0).unwrap(), "powder snow: dynamic rule");
        assert!(!sturdy(1).unwrap(), "stone: cached empty shape");
        // The same split arriving through a restored snapshot builds
        // and answers identically: construction reads cached presence
        // from the flag rows (`None` for the dynamic state, `Some`
        // for the plain one), which `from_cached` has just matched
        // against the shapes, so neither branch claim is lost.
        let restored = BlockSupportRegistry::from_cached(
            CachedBlockSupportRegistry::from_nbt(&tag(vec![-1, 0]), registry).unwrap(),
        )
        .unwrap();
        let restored_sturdy = |id: u32| {
            restored.is_face_sturdy(
                &mut NoEntities,
                BlockStateId(id),
                [0, 0, 0],
                Direction::Up,
                SupportType::Full,
            )
        };
        assert!(restored_sturdy(0).unwrap(), "restored powder snow: dynamic");
        assert!(!restored_sturdy(1).unwrap(), "restored stone: cached empty");
        // Dropping stone's shape and flags together in a restored
        // snapshot is refused instead of publishing the hole.
        let mut tampered =
            CachedBlockSupportRegistry::from_nbt(&tag(vec![-1, 0]), registry).unwrap();
        tampered.shapes.state_shapes[1] = -1;
        tampered.states[1] = None;
        assert!(BlockSupportRegistry::from_cached(tampered).is_err());
    }

    /// A state outside the registry is `Unsupported`, not `Data`: the table
    /// was validated at load, so "no support answer for this state" must
    /// not be reported as corrupt table data.
    #[test]
    fn a_state_outside_the_registry_is_unsupported_not_data() {
        let names = ["minecraft:air"];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(names.iter().map(|n| Tag::String((*n).into())).collect()),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let states = (0..registry.len())
            .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
            .collect::<Vec<_>>();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let tag = Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("Kind", Tag::String("block_support".into())),
            ("states", Tag::List(states)),
            ("shapes", Tag::List(vec![empty])),
            ("cached_shapes", Tag::IntArray(vec![0; registry.len()])),
        ]);
        let support = BlockSupportRegistry::from_nbt(&tag, registry).unwrap();
        for id in [1, u32::MAX] {
            assert!(
                matches!(
                    support.is_face_sturdy(
                        &mut NoEntities,
                        BlockStateId(id),
                        [0, 0, 0],
                        Direction::Up,
                        SupportType::Full,
                    ),
                    Err(SupportQueryError::Unsupported(state)) if state == BlockStateId(id)
                ),
                "state {id}"
            );
        }
    }

    /// The shared shape parser also accepts the collision table's
    /// per-context rows and scaffolding-collision list; in a support
    /// table either would be silently dropped while the cached shape is
    /// published as unconditional, so both are refused at load. The
    /// snapshot restore path refuses the same data (plus the outline
    /// edges derived from context rows) instead of publishing a registry
    /// the loader would never build.
    #[test]
    fn collision_only_fields_are_refused_in_a_support_table() {
        let names = ["minecraft:air"];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(names.iter().map(|n| Tag::String((*n).into())).collect()),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let states = (0..registry.len())
            .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
            .collect::<Vec<_>>();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let base = vec![
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("Kind", Tag::String("block_support".into())),
            ("states", Tag::List(states)),
            ("shapes", Tag::List(vec![empty])),
            ("cached_shapes", Tag::IntArray(vec![0; registry.len()])),
        ];
        // The plain support table loads; adding either collision-only
        // field, even empty, is refused.
        assert!(BlockSupportRegistry::from_nbt(&Tag::compound(base.clone()), registry).is_ok());
        for extra in [
            ("context_shapes", Tag::List(Vec::new())),
            ("scaffolding_collision", Tag::IntArray(Vec::new())),
        ] {
            let mut fields = base.clone();
            let field = extra.0;
            fields.push(extra);
            assert!(
                BlockSupportRegistry::from_nbt(&Tag::compound(fields), registry).is_err(),
                "{field}"
            );
        }
        // The same data arriving through a restored snapshot is refused
        // too: tamper each collision-only collection in turn.
        let restored = || {
            CachedBlockSupportRegistry::from_nbt(&Tag::compound(base.clone()), registry).unwrap()
        };
        assert!(BlockSupportRegistry::from_cached(restored()).is_ok());
        let mut tampered = restored();
        tampered.shapes.contexts.insert(
            BlockStateId(0),
            [Some(0), None, None, None, None, None, None, None, None],
        );
        assert!(BlockSupportRegistry::from_cached(tampered).is_err(), "contexts");
        let mut tampered = restored();
        tampered.shapes.scaffolding_collision.insert(BlockStateId(0));
        assert!(
            BlockSupportRegistry::from_cached(tampered).is_err(),
            "scaffolding_collision"
        );
        let mut tampered = restored();
        tampered.shapes.outline_edges.insert(0, vec![[0.0; 6]]);
        assert!(
            BlockSupportRegistry::from_cached(tampered).is_err(),
            "outline_edges"
        );
    }

    /// `support_flags` derives CENTER/RIGID from a passing FULL join
    /// instead of running their joins (both required shapes are subsets
    /// of the unit block FULL proves covered). The derived flags must
    /// equal the brute-force per-direction, per-type answers for shapes
    /// mixing full, partial, and empty faces, so the shortcut can never
    /// set a bit a join would not -- or drop one it would.
    #[test]
    fn support_flags_match_brute_force_per_type_answers() {
        let ring = VoxelShape::block()
            .join(
                &shape([0.125, 0.0, 0.125], [0.875, 1.0, 0.875]),
                ShapeOp::ONLY_FIRST,
            )
            .unwrap();
        let shapes = [
            // Full underside, empty top, partial sides.
            shape([0.0, 0.0, 0.0], [1.0, 0.5, 1.0]),
            shape([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
            // Centre column: CENTER on the ends, nothing on the sides.
            shape([0.4375, 0.0, 0.4375], [0.5625, 1.0, 0.5625]),
            // Inset post and the ring around it.
            shape([0.125, 0.0, 0.125], [0.875, 1.0, 0.875]),
            ring,
            // Oversized on every side, and a small centred cube.
            shape([-0.25, -0.25, -0.25], [1.25, 1.25, 1.25]),
            shape([0.25, 0.25, 0.25], [0.75, 0.75, 0.75]),
        ];
        for (index, shape) in shapes.iter().enumerate() {
            let mut expected = [0u8; 3];
            for direction in Direction::ALL {
                for support in SupportType::ALL {
                    if support.is_supporting(shape, direction).unwrap() {
                        expected[support.index()] |= 1 << direction as u8;
                    }
                }
            }
            assert_eq!(support_flags(shape).unwrap(), expected, "shape {index}");
        }
        // The shortcut case pinned directly: a bottom slab's full
        // underside sets the Down bit for every type, and no other
        // face of it supports anything.
        let slab = shape([0.0, 0.0, 0.0], [1.0, 0.5, 1.0]);
        assert_eq!(
            support_flags(&slab).unwrap(),
            [1 << Direction::Down as u8; 3]
        );
    }

    /// Shapes whose faces repeat by identity (the shape itself on every
    /// cube-like axis) derive the same answers per repeated face as the
    /// per-direction brute force: a centre post supports CENTER only on
    /// its two cube-like ends, and a wall panel on the four faces that
    /// return the panel itself, never FULL or RIGID (its inset leaves
    /// the block and the ring uncovered) and never on the empty faces.
    #[test]
    fn support_flags_repeated_faces_keep_their_answers() {
        let post = shape([0.25, 0.0, 0.25], [0.75, 1.0, 0.75]);
        assert_eq!(
            support_flags(&post).unwrap(),
            [
                0,
                (1 << Direction::Down as u8) | (1 << Direction::Up as u8),
                0
            ]
        );
        let panel = shape([0.0, 0.0, 0.25], [1.0, 1.0, 0.75]);
        assert_eq!(
            support_flags(&panel).unwrap(),
            [
                0,
                (1 << Direction::Down as u8)
                    | (1 << Direction::Up as u8)
                    | (1 << Direction::West as u8)
                    | (1 << Direction::East as u8),
                0
            ]
        );
    }

    /// The internal maps skip the default SipHash only because their
    /// keys are already spread: a grid-hash `u64` must pass through
    /// unchanged (it is the randomly keyed hash itself), and aligned
    /// identity pointers -- zero low bits, the flag caches' keys --
    /// must still land in distinct buckets with varied control bytes,
    /// or the cheaper hasher would cluster the very keys it serves.
    #[test]
    fn identity_key_hasher_keeps_grid_hashes_and_spreads_pointers() {
        use std::hash::Hash;
        let hash_of = |value: &dyn Fn(&mut IdentityKeyHasher)| {
            let mut hasher = IdentityKeyBuildHasher.build_hasher();
            value(&mut hasher);
            hasher.finish()
        };
        for grid_hash in [0u64, 1, u64::MAX, 0x9e37_79b9_7f4a_7c15] {
            assert_eq!(hash_of(&|hasher| grid_hash.hash(hasher)), grid_hash);
        }
        let hashes: Vec<u64> = (0..64usize)
            .map(|index| {
                let pointer = (0x1000usize + index * 8) as *const VoxelShape;
                hash_of(&|hasher| pointer.hash(hasher))
            })
            .collect();
        let distinct = |values: Vec<u64>| {
            values
                .into_iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
        };
        assert_eq!(distinct(hashes.clone()), 64, "pointer hashes collide");
        assert!(
            distinct(hashes.iter().map(|hash| hash & 63).collect()) >= 32,
            "aligned pointers cluster in the low bucket bits"
        );
        assert!(
            distinct(hashes.iter().map(|hash| hash >> 57).collect()) >= 32,
            "aligned pointers cluster in the control-byte bits"
        );
        // And the maps keyed this way still answer exactly: every
        // inserted grid hash and shape pointer reads back its own row.
        let mut by_grid: HashMap<u64, usize, IdentityKeyBuildHasher> =
            HashMap::with_capacity_and_hasher(64, IdentityKeyBuildHasher);
        let mut by_pointer: HashMap<*const VoxelShape, usize, IdentityKeyBuildHasher> =
            HashMap::with_capacity_and_hasher(64, IdentityKeyBuildHasher);
        for index in 0..64usize {
            by_grid.insert((index as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15), index);
            by_pointer.insert((0x1000usize + index * 8) as *const VoxelShape, index);
        }
        for index in 0..64usize {
            assert_eq!(
                by_grid[&(index as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)],
                index
            );
            assert_eq!(
                by_pointer[&((0x1000usize + index * 8) as *const VoxelShape)],
                index
            );
        }
    }

    #[test]
    fn a_bottom_slab_supports_from_below_not_above() {
        let slab = shape([0.0, 0.0, 0.0], [1.0, 0.5, 1.0]);
        for support in SupportType::ALL {
            assert!(
                support.is_supporting(&slab, Direction::Down).unwrap(),
                "{support:?} down"
            );
            assert!(
                !support.is_supporting(&slab, Direction::Up).unwrap(),
                "{support:?} up"
            );
        }
    }
}
