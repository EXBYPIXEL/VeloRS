//! Packed column heights and the six Java 26.3 heightmap predicates.
//!
//! Block behavior supplies air/fluid facts and resolved block-tag membership.
//! Heightmaps do not infer those facts from collision shapes or block names.
use horizon_core::storage::{PackedStorage, StorageError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum HeightmapType {
    WorldSurfaceWg,
    WorldSurface,
    OceanFloorWg,
    OceanFloor,
    MotionBlocking,
    MotionBlockingNoLeaves,
}

impl HeightmapType {
    pub const ALL: [Self; 6] = [
        Self::WorldSurfaceWg,
        Self::WorldSurface,
        Self::OceanFloorWg,
        Self::OceanFloor,
        Self::MotionBlocking,
        Self::MotionBlockingNoLeaves,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::WorldSurfaceWg => "WORLD_SURFACE_WG",
            Self::WorldSurface => "WORLD_SURFACE",
            Self::OceanFloorWg => "OCEAN_FLOOR_WG",
            Self::OceanFloor => "OCEAN_FLOOR",
            Self::MotionBlocking => "MOTION_BLOCKING",
            Self::MotionBlockingNoLeaves => "MOTION_BLOCKING_NO_LEAVES",
        }
    }

    /// The one name lookup (`Types` codec): datapack/structure decoding
    /// resolves through here instead of scanning `ALL` at each call site.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    pub(crate) fn send_to_client(self) -> bool {
        // Vanilla `Usage.CLIENT` is exactly these two: the chunk packet
        // carries WORLD_SURFACE and MOTION_BLOCKING. OCEAN_FLOOR and
        // MOTION_BLOCKING_NO_LEAVES are `Usage.LIVE_WORLD` (kept after
        // worldgen, server-only), so including the no-leaves map here
        // would ship a heightmap the client never maintains.
        matches!(self, Self::WorldSurface | Self::MotionBlocking)
    }

    pub(crate) fn keep_after_worldgen(self) -> bool {
        !matches!(self, Self::WorldSurfaceWg | Self::OceanFloorWg)
    }

    pub fn is_opaque(self, state: impl HeightmapState) -> bool {
        self.is_opaque_facts(
            || state.is_air(),
            || state.blocks_motion_in_heightmap(),
            || state.has_fluid(),
            || state.blocks_motion_in_heightmap_no_leaves(),
        )
    }

    /// The one predicate definition, over lazily-asked facts: `prime`
    /// passes caches shared with its inert test and the other pending
    /// maps, so each fact is asked at most once per scanned block
    /// instead of once per map that reads it. Short-circuiting is the
    /// predicate's own: a fact the match arm never reaches (the fluid
    /// of a motion-tagged block) is never asked.
    fn is_opaque_facts(
        self,
        mut air: impl FnMut() -> bool,
        mut motion: impl FnMut() -> bool,
        mut fluid: impl FnMut() -> bool,
        mut no_leaves: impl FnMut() -> bool,
    ) -> bool {
        match self {
            Self::WorldSurfaceWg | Self::WorldSurface => !air(),
            Self::OceanFloorWg | Self::OceanFloor => motion(),
            Self::MotionBlocking => motion() || fluid(),
            // Horizon/vanilla 26.3 tests the no-leaves tag itself, then
            // the fluid: `is(BLOCKS_MOTION_IN_HEIGHTMAP_NO_LEAVES) ||
            // !fluid.isEmpty()`. It is not `(motion || fluid) && !leaves`
            // -- waterlogged leaves count through their fluid, and a
            // block a datapack put only in the no-leaves tag counts
            // even though it is absent from the motion tag.
            Self::MotionBlockingNoLeaves => no_leaves() || fluid(),
        }
    }
}

pub trait HeightmapState: Copy {
    fn is_air(self) -> bool;
    /// Exact AIR block identity, distinct from cave/void air.
    fn is_air_block(self) -> bool;
    fn has_fluid(self) -> bool;
    fn blocks_motion_in_heightmap(self) -> bool;
    fn blocks_motion_in_heightmap_no_leaves(self) -> bool;
}

pub trait HeightmapChunk {
    type State: HeightmapState;
    fn min_y(&self) -> i32;
    fn height(&self) -> i32;
    /// Base Y of the highest section that may contain a non-air block
    /// (reporting a higher section only costs scan time). Above that
    /// section `block_state` must return one uniform air state in every
    /// column (the empty-section default air): `prime` probes that state
    /// once instead of scanning it, because a datapack tag can make even
    /// the default air opaque to the motion maps. An adapter that cannot
    /// promise the uniform air above its bound reports a value below
    /// `min_y`, meaning no usable bound; `prime` then scans the full
    /// height.
    fn highest_section_y(&self) -> i32;
    fn block_state(&self, x: i32, y: i32, z: i32) -> Self::State;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeightmapError {
    InvalidBounds,
    MismatchedChunk,
    Storage(StorageError),
}
impl From<StorageError> for HeightmapError {
    fn from(value: StorageError) -> Self {
        Self::Storage(value)
    }
}
impl std::fmt::Display for HeightmapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for HeightmapError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heightmap {
    kind: HeightmapType,
    min_y: i32,
    height: i32,
    data: PackedStorage,
}

impl Heightmap {
    /// The heap bytes of its packed heights.
    pub fn heap_bytes(&self) -> usize {
        self.data.heap_bytes()
    }
    /// Bounded to the vanilla codec's positive, aligned vertical ranges.
    pub fn new(kind: HeightmapType, min_y: i32, height: i32) -> Result<Self, HeightmapError> {
        if !(-2032..=2031).contains(&min_y)
            || !(16..=4064).contains(&height)
            || min_y % 16 != 0
            || height % 16 != 0
            || min_y + height > 2032
        {
            return Err(HeightmapError::InvalidBounds);
        }
        let bits = (32 - (height as u32).leading_zeros()) as u8;
        Ok(Self {
            kind,
            min_y,
            height,
            data: PackedStorage::new(bits, 256)?,
        })
    }

    pub(crate) fn kind(&self) -> HeightmapType {
        self.kind
    }
    pub fn raw_data(&self) -> &[u64] {
        self.data.words()
    }

    fn index(x: i32, z: i32) -> Option<usize> {
        // Bedrock callers hand over chunk-local columns. Rejecting anything
        // else prevents (16, 0) or (-1, 1) from silently aliasing another
        // column through the packed index arithmetic. The closure form is
        // load-bearing: `then_some` would evaluate `x + z * 16` eagerly,
        // overflow-panicking (debug) on extreme rejected coordinates such
        // as (i32::MAX, i32::MAX) instead of returning `None`.
        ((0..16).contains(&x) && (0..16).contains(&z)).then(|| (x + z * 16) as usize)
    }

    /// Whether `update` at (`x`, `y`, `z`) returns at once, whatever the
    /// state: the block is two or more below the first available one. `x`
    /// and `z` are within 0..16. Most generation writes are (the surface
    /// rule turns every stone under y 8 to deepslate), and this skips the
    /// checks `update` does first.
    #[inline]
    pub fn below_update(&self, chunk: &impl HeightmapChunk, x: i32, y: i32, z: i32) -> bool {
        let Some(index) = Self::index(x, z) else {
            return false;
        };
        let first = (self.data.read(index) as i32).wrapping_add(self.min_y);
        (self.min_y..self.min_y + self.height).contains(&y)
            && y <= first.wrapping_sub(2)
            && self.check_chunk(chunk).is_ok()
    }

    pub fn first_available(&self, x: i32, z: i32) -> Result<i32, HeightmapError> {
        let index = Self::index(x, z).ok_or(HeightmapError::InvalidBounds)?;
        // `index` validated the column, so it is below the 256 entries:
        // the unchecked read, as in `below_update`, instead of `get`'s
        // second bounds check and `Result` on this per-column hot path.
        Ok((self.data.read(index) as i32).wrapping_add(self.min_y))
    }

    /// Whether any column of the local square `x0..=x1` by `z0..=z1` (each
    /// within 0..16) has its first available y at or above `y`.
    pub fn any_first_available_at_least(
        &self,
        [x0, x1]: [i32; 2],
        [z0, z1]: [i32; 2],
        y: i32,
    ) -> bool {
        if !(0 <= x0 && x0 <= x1 && x1 < 16 && 0 <= z0 && z0 <= z1 && z1 < 16) {
            return false;
        }
        // The square is non-empty and every first-available y is
        // `min_y` plus an unsigned packed offset, so a threshold at or
        // below `min_y` is met by its first column without any read.
        if y <= self.min_y {
            return true;
        }
        // Mirror image at the top: no first-available y exceeds the
        // ceiling (`min_y` plus an offset of at most `height`, which
        // `new` keeps at or below 2032, so the sum cannot overflow),
        // so a threshold above it is met by no column. Answering here
        // skips the packed read of every cell in the square, which
        // the scan below used to do only to return `false`.
        if y > self.min_y + self.height {
            return false;
        }
        // Compare packed offsets against the threshold offset instead
        // of rebuilding each first-available y: `min_y + offset >= y`
        // iff `offset >= y - min_y`, and widening to `i64` keeps that
        // exact even for `y` near `i32::MAX`, where the `i32`
        // subtraction would overflow. The square was validated above,
        // so each column index is `x + z * 16` directly -- routing it
        // back through `index` re-ran the range checks (and an
        // `expect` panic branch) for every cell of the square.
        let threshold = y as i64 - self.min_y as i64;
        (z0..=z1).any(|z| {
            let row = (z * 16) as usize;
            (x0..=x1).any(|x| self.data.read(row + x as usize) as i64 >= threshold)
        })
    }

    pub(crate) fn highest_taken(&self, x: i32, z: i32) -> Result<i32, HeightmapError> {
        Ok(self.first_available(x, z)?.wrapping_sub(1))
    }

    /// Writes a column the caller has already proved: `index` is a
    /// validated 0..256 packed column, and `offset` is 0 (empty
    /// column), `height` (the ceiling), or `y + 1 - min_y` for a `y`
    /// below the ceiling -- always within `0..=height`, which the
    /// width `new` chose (`floor(log2(height)) + 1` bits) holds
    /// untruncated. `prime` proves both from its scan bounds and
    /// `update` from the column/y checks it runs before reading the
    /// column, so routing their writes through a checked setter
    /// re-ran those range checks plus the storage bounds and mask
    /// checks (256 per primed map per chunk, and again on every
    /// height-changing block write) to re-decide settled facts.
    #[inline]
    fn write_proved(&mut self, index: usize, offset: u32) {
        debug_assert!(index < 256);
        debug_assert!(offset <= self.height as u32);
        self.data.write(index, offset);
    }

    fn check_chunk(&self, chunk: &impl HeightmapChunk) -> Result<(), HeightmapError> {
        if chunk.min_y() != self.min_y || chunk.height() != self.height {
            return Err(HeightmapError::MismatchedChunk);
        }
        Ok(())
    }

    /// The caller writes the new state to the chunk before updating its maps.
    pub fn update<C: HeightmapChunk>(
        &mut self,
        chunk: &C,
        x: i32,
        y: i32,
        z: i32,
        state: C::State,
    ) -> Result<bool, HeightmapError> {
        self.check_chunk(chunk)?;
        if !(self.min_y..self.min_y + self.height).contains(&y) {
            return Err(HeightmapError::InvalidBounds);
        }
        // Validate the column once and keep its packed index: the
        // read below and any write it leads to share it, instead of
        // `first_available` validating it and a checked setter
        // validating it (and the already-checked y) again. Every
        // offset written is `write_proved`-safe: `y` is in range, so
        // `y + 1 - min_y` is in `1..=height`; the rescan only writes
        // `scan_y + 1 - min_y` for `min_y <= scan_y < y`, or 0.
        let index = Self::index(x, z).ok_or(HeightmapError::InvalidBounds)?;
        let first = (self.data.read(index) as i32).wrapping_add(self.min_y);
        if y <= first.wrapping_sub(2) {
            return Ok(false);
        }
        if self.kind.is_opaque(state) {
            if y >= first {
                self.write_proved(index, (y + 1 - self.min_y) as u32);
                return Ok(true);
            }
        } else if y == first.wrapping_sub(1) {
            let mut scan_y = y.wrapping_sub(1);
            while scan_y >= self.min_y {
                if self.kind.is_opaque(chunk.block_state(x, scan_y, z)) {
                    self.write_proved(index, (scan_y + 1 - self.min_y) as u32);
                    return Ok(true);
                }
                scan_y -= 1;
            }
            self.write_proved(index, 0);
            return Ok(true);
        }
        Ok(false)
    }

    /// Matching lengths preserve all bits, including padding and unused slots,
    /// when every column is a possible first-available offset (`0..=height`).
    /// A length mismatch or an impossible column value primes this registered
    /// map from the chunk instead of retaining a height above the ceiling.
    pub(crate) fn set_raw_data(
        &mut self,
        chunk: &impl HeightmapChunk,
        words: &[u64],
    ) -> Result<(), HeightmapError> {
        self.check_chunk(chunk)?;
        if words.len() == self.data.words().len() {
            let loaded = PackedStorage::from_words(self.data.bits(), 256, words.to_vec())?;
            if (0..256).all(|index| loaded.read(index) <= self.height as u32) {
                self.data = loaded;
                return Ok(());
            }
            Self::prime(chunk, &mut [self])
        } else {
            Self::prime(chunk, &mut [self])
        }
    }

    /// Which state facts the inert test in `prime` may ask for, as
    /// `[air, motion, fluid, no_leaves]`: only the ones some kind in
    /// `mask` reads. Narrowing the mask as maps resolve in a column
    /// stays exact -- a state is inert for the remaining maps iff
    /// every remaining predicate rejects it, and those predicates read
    /// exactly these facts -- so a fact only a resolved kind read
    /// (say `is_air` after the world-surface map resolved at the
    /// leaves, while no-leaves scans on to the water) stops being
    /// asked for every block below.
    fn needed_facts(maps: &[&mut Self], mask: u64) -> [bool; 4] {
        let mut need = [false; 4];
        let mut pending = mask;
        while pending != 0 {
            let index = pending.trailing_zeros() as usize;
            pending &= pending - 1;
            match maps[index].kind {
                HeightmapType::WorldSurfaceWg | HeightmapType::WorldSurface => {
                    need[0] = true;
                }
                HeightmapType::OceanFloorWg | HeightmapType::OceanFloor => {
                    need[1] = true;
                }
                HeightmapType::MotionBlocking => {
                    need[1] = true;
                    need[2] = true;
                }
                HeightmapType::MotionBlockingNoLeaves => {
                    need[3] = true;
                    need[2] = true;
                }
            }
        }
        need
    }

    /// Preserves caller map order and scans X, then Z, then descending Y.
    /// A column with no opaque block primes to `min_y`, including during
    /// re-priming after its blocks were removed (no stale retained height).
    pub fn prime(
        chunk: &impl HeightmapChunk,
        maps: &mut [&mut Self],
    ) -> Result<(), HeightmapError> {
        if maps.is_empty() {
            return Ok(());
        }
        // The chunk's range is fixed for the whole prime, so read it
        // once and check every map against that pair: `check_chunk`
        // per map asked the chunk for its range again for each of
        // the (usually six) maps, and the scan below then read it
        // once more -- seven trait-call pairs to re-decide one fact.
        let chunk_min_y = chunk.min_y();
        let chunk_height = chunk.height();
        if maps
            .iter()
            .any(|map| map.min_y != chunk_min_y || map.height != chunk_height)
        {
            return Err(HeightmapError::MismatchedChunk);
        }
        // The pending set below is a 64-bit mask, so wider calls (only
        // duplicate kinds can exceed the six real maps) prime in batches
        // of 64 instead of allocating a pending list per call: production
        // primes one to six maps per chunk, and a heap allocation there
        // was pure overhead on the worldgen path.
        if maps.len() > 64 {
            for batch in maps.chunks_mut(64) {
                Self::prime(chunk, batch)?;
            }
            return Ok(());
        }
        // Horizon starts at the highest section; Bedrock dimensions have a
        // hard ceiling, so never scan (or prime from) above it if a chunk
        // adapter reports a section outside its own declared range. A
        // report below the chunk is no usable bound at all (an empty-chunk
        // sentinel, not proof the bottom section is empty): clamping it to
        // `min_y` would prime every column to `min_y` without scanning, so
        // fall back to the full column instead.
        // The scan loop below uses the range read once above (which
        // every map just matched): it used to ask `chunk.min_y()` in
        // its condition for every block it visited -- over sixteen
        // thousand trait calls for one empty 64-high chunk -- and
        // again for each resolving block's offset, to re-decide a
        // settled fact.
        let ceiling = chunk_min_y + chunk_height;
        let highest = chunk.highest_section_y();
        let upper = if highest < chunk_min_y {
            ceiling
        } else {
            highest.saturating_add(16).clamp(chunk_min_y, ceiling)
        };
        let mut full_mask = if maps.len() == 64 {
            u64::MAX
        } else {
            (1u64 << maps.len()) - 1
        };
        // The bound above only promises non-air blocks live at or below
        // it; the uniform air above it can still be opaque when a
        // datapack puts the default air block in a motion tag (the case
        // the inert-air test below already honors inside the scan).
        // Such a map's first available y is the ceiling in every column,
        // exactly where `update` raises it for that state -- stopping
        // the scan at the bound primed it to the bound instead, so the
        // same column primed differently depending on how high its
        // highest non-air block sat. One probe of the air above the
        // bound resolves those maps; inert air costs that single read.
        if upper < ceiling {
            let above = chunk.block_state(0, ceiling - 1, 0);
            // The probe predicates read the same facts of this one
            // state, so they share one lazy cache per fact as the
            // scan below does: asking each map separately re-asked
            // the air fact for both world-surface maps and the
            // motion tag for both ocean-floor maps and again for
            // motion-blocking, on every prime whose bound sits
            // below the ceiling. Laziness keeps each predicate's
            // short-circuiting exact.
            let mut air = None;
            let mut motion = None;
            let mut fluid = None;
            let mut no_leaves = None;
            for (index, map) in maps.iter_mut().enumerate() {
                if map.kind.is_opaque_facts(
                    || *air.get_or_insert_with(|| above.is_air()),
                    || *motion.get_or_insert_with(|| above.blocks_motion_in_heightmap()),
                    || *fluid.get_or_insert_with(|| above.has_fluid()),
                    || {
                        *no_leaves
                            .get_or_insert_with(|| above.blocks_motion_in_heightmap_no_leaves())
                    },
                ) {
                    // The ceiling's offset is the full height.
                    let offset = map.height as u32;
                    for column in 0..256 {
                        map.write_proved(column, offset);
                    }
                    full_mask &= !(1u64 << index);
                }
            }
        }
        // The probe can resolve every map (a motion-only prime under
        // tagged default air): scanning then still reads every column
        // with an empty pending mask, discarding each state (down
        // through any inert-air run at its top). Nothing is left.
        if full_mask == 0 {
            return Ok(());
        }
        // Which state facts the inert test below may ask for: only the
        // ones some still-pending kind's predicate reads. Stage priming
        // commonly primes a subset (one or two kinds), and asking every
        // air block in the scan for its fluid and both motion tags --
        // facts no pending predicate uses -- was pure per-block overhead
        // on that path. Each column starts from this full set and
        // narrows it as its maps resolve (`needed_facts`): the set used
        // to stay at the full width for the whole column, so below the
        // leaves that resolved world-surface, every block on the way
        // down to the water no-leaves was still scanning for was asked
        // for its air and motion facts no remaining predicate reads.
        let base_need = Self::needed_facts(maps, full_mask);
        for x in 0..16 {
            for z in 0..16 {
                // The packed column every map resolving here writes,
                // computed once instead of per map.
                let column = (x + z * 16) as usize;
                // Bit `i` is set while `maps[i]` is still unresolved in
                // this column; each map resolves independently, so the
                // pending order carries no output.
                let mut remaining = full_mask;
                let mut need = base_need;
                let mut y = upper.wrapping_sub(1);
                while y >= chunk_min_y {
                    let state = chunk.block_state(x, y, z);
                    // Skip only a state every pending predicate rejects:
                    // air (for world-surface), in neither motion tag and
                    // with no fluid, asking only for the facts some
                    // pending kind reads (`need_*` above). Skipping the
                    // exact AIR block outright (as before) disagreed with
                    // `update`, which honors the resolved tag facts -- a
                    // datapack that puts `minecraft:air` in a motion tag
                    // raised the map on update but primed past it. The
                    // inert test also covers cave/void air, which the
                    // exact-air shortcut used to predicate-test per map.
                    // The inert test and the pending predicates read
                    // the same facts, so they share one lazy cache per
                    // fact: each is asked at most once for this block,
                    // not once per map that reads it (`is_air` for
                    // both world-surface maps, the motion tag for both
                    // ocean-floor maps and again for motion-blocking).
                    // Laziness keeps the short-circuiting exact -- a
                    // fact no test reaches is never asked.
                    let mut air = None;
                    let mut motion = None;
                    let mut fluid = None;
                    let mut no_leaves = None;
                    let [need_air, need_motion, need_fluid, need_no_leaves] = need;
                    let inert_air = (!need_air
                        || *air.get_or_insert_with(|| state.is_air()))
                        && (!need_motion
                            || !*motion
                                .get_or_insert_with(|| state.blocks_motion_in_heightmap()))
                        && (!need_fluid
                            || !*fluid.get_or_insert_with(|| state.has_fluid()))
                        && (!need_no_leaves
                            || !*no_leaves.get_or_insert_with(|| {
                                state.blocks_motion_in_heightmap_no_leaves()
                            }));
                    if !inert_air {
                        // Every map resolving at this block stores the
                        // same first-available offset (`check_chunk`
                        // already matched each map's range to the
                        // chunk's), so it is computed once here.
                        let offset = (y + 1 - chunk_min_y) as u32;
                        let unresolved = remaining;
                        let mut pending = remaining;
                        while pending != 0 {
                            let index = pending.trailing_zeros() as usize;
                            pending &= pending - 1;
                            let opaque = maps[index].kind.is_opaque_facts(
                                || *air.get_or_insert_with(|| state.is_air()),
                                || {
                                    *motion.get_or_insert_with(|| {
                                        state.blocks_motion_in_heightmap()
                                    })
                                },
                                || *fluid.get_or_insert_with(|| state.has_fluid()),
                                || {
                                    *no_leaves.get_or_insert_with(|| {
                                        state.blocks_motion_in_heightmap_no_leaves()
                                    })
                                },
                            );
                            if opaque {
                                maps[index].write_proved(column, offset);
                                remaining &= !(1u64 << index);
                            }
                        }
                        if remaining == 0 {
                            break;
                        }
                        if remaining != unresolved {
                            // A kind resolved at this block: facts only
                            // it read leave the inert test below.
                            need = Self::needed_facts(maps, remaining);
                        }
                    }
                    y -= 1;
                }
                while remaining != 0 {
                    let index = remaining.trailing_zeros() as usize;
                    remaining &= remaining - 1;
                    // An empty column's first available y is `min_y`,
                    // offset 0 -- written even on a re-prime, so no
                    // stale height survives.
                    maps[index].write_proved(column, 0);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Block {
        Air,
        CaveAir,
        Stone,
        Leaves,
        WaterloggedLeaves,
        Water,
        Glass,
        /// Leaves a tag override kept out of both motion tags.
        WaterloggedCustomLeaves,
        /// Leaves a tag override put in the no-leaves tag.
        TaggedLeaves,
        /// A dry block a datapack put only in the no-leaves tag.
        NoLeavesTagOnly,
        /// The exact AIR block a datapack put in both motion tags.
        TaggedAir,
    }
    impl HeightmapState for Block {
        fn is_air(self) -> bool {
            matches!(self, Self::Air | Self::CaveAir | Self::TaggedAir)
        }
        fn is_air_block(self) -> bool {
            matches!(self, Self::Air | Self::TaggedAir)
        }
        fn has_fluid(self) -> bool {
            matches!(
                self,
                Self::Water | Self::WaterloggedLeaves | Self::WaterloggedCustomLeaves
            )
        }
        fn blocks_motion_in_heightmap(self) -> bool {
            matches!(
                self,
                Self::Stone
                    | Self::Leaves
                    | Self::WaterloggedLeaves
                    | Self::TaggedLeaves
                    | Self::TaggedAir
            )
        }
        fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
            matches!(
                self,
                Self::Stone | Self::TaggedLeaves | Self::NoLeavesTagOnly | Self::TaggedAir
            )
        }
    }

    struct Chunk {
        blocks: Vec<Block>,
    }
    impl Chunk {
        fn new() -> Self {
            Self {
                blocks: vec![Block::Air; 16 * 64 * 16],
            }
        }
        fn set(&mut self, x: i32, y: i32, z: i32, block: Block) {
            self.blocks[((y + 16) * 256 + z * 16 + x) as usize] = block;
        }
    }
    impl HeightmapChunk for Chunk {
        type State = Block;
        fn min_y(&self) -> i32 {
            -16
        }
        fn height(&self) -> i32 {
            64
        }
        fn highest_section_y(&self) -> i32 {
            32
        }
        fn block_state(&self, x: i32, y: i32, z: i32) -> Block {
            self.blocks[((y + 16) * 256 + z * 16 + x) as usize]
        }
    }

    fn column_chunk() -> Chunk {
        let mut chunk = Chunk::new();
        chunk.set(3, 10, 5, Block::Stone);
        chunk.set(3, 15, 5, Block::Water);
        chunk.set(3, 20, 5, Block::Leaves);
        chunk.set(3, 30, 5, Block::CaveAir);
        chunk
    }

    #[test]
    fn names_flags_and_lookup_match_the_six_types() {
        let expected = [
            ("WORLD_SURFACE_WG", false, false),
            ("WORLD_SURFACE", true, true),
            ("OCEAN_FLOOR_WG", false, false),
            ("OCEAN_FLOOR", false, true),
            ("MOTION_BLOCKING", true, true),
            ("MOTION_BLOCKING_NO_LEAVES", false, true),
        ];
        for (kind, (name, client, keep)) in HeightmapType::ALL.into_iter().zip(expected) {
            assert_eq!(kind.name(), name);
            assert_eq!(kind.send_to_client(), client, "{name}");
            assert_eq!(kind.keep_after_worldgen(), keep, "{name}");
            assert_eq!(HeightmapType::from_name(name), Some(kind));
        }
        assert_eq!(HeightmapType::from_name("world_surface"), None);
        assert_eq!(HeightmapType::from_name("WORLD_SURFACE_IGNORE_SNOW"), None);
    }

    #[test]
    fn predicates_are_the_vanilla_tag_and_fluid_rules() {
        use Block::*;
        use HeightmapType::*;
        // (world surface, ocean floor, motion blocking, no leaves)
        let table = [
            (Air, [false, false, false, false]),
            (CaveAir, [false, false, false, false]),
            (Stone, [true, true, true, true]),
            (Leaves, [true, true, true, false]),
            // The NO_LEAVES predicate is `no_leaves_tag || fluid`, so
            // waterlogged leaves count there through their fluid even
            // though dry leaves do not.
            (WaterloggedLeaves, [true, true, true, true]),
            (Water, [true, false, true, true]),
            (Glass, [true, false, false, false]),
            // Leaves outside both motion tags still count for both
            // motion-blocking maps through their fluid alone.
            (WaterloggedCustomLeaves, [true, false, true, true]),
            // Leaves inside the no-leaves tag count: the tag, not
            // leaves identity, is what the predicate tests.
            (TaggedLeaves, [true, true, true, true]),
            // A dry block only in the no-leaves tag counts for
            // NO_LEAVES but for neither OCEAN_FLOOR nor MOTION_BLOCKING.
            (NoLeavesTagOnly, [true, false, false, true]),
        ];
        for (block, [ws, of, mb, mbnl]) in table {
            assert_eq!(WorldSurfaceWg.is_opaque(block), ws, "{block:?}");
            assert_eq!(WorldSurface.is_opaque(block), ws, "{block:?}");
            assert_eq!(OceanFloorWg.is_opaque(block), of, "{block:?}");
            assert_eq!(OceanFloor.is_opaque(block), of, "{block:?}");
            assert_eq!(MotionBlocking.is_opaque(block), mb, "{block:?}");
            assert_eq!(MotionBlockingNoLeaves.is_opaque(block), mbnl, "{block:?}");
        }
    }

    #[test]
    fn bounds_are_the_aligned_codec_ranges() {
        assert!(Heightmap::new(HeightmapType::WorldSurface, -2032, 4064).is_ok());
        assert!(Heightmap::new(HeightmapType::WorldSurface, -64, 384).is_ok());
        for (min_y, height) in [(1, 64), (-16, 15), (-16, 4080), (2048, 16), (2032, 16)] {
            assert_eq!(
                Heightmap::new(HeightmapType::WorldSurface, min_y, height),
                Err(HeightmapError::InvalidBounds),
                "{min_y}/{height}"
            );
        }
    }

    #[test]
    fn prime_scans_down_past_cave_air_and_empty_columns_prime_to_min_y() {
        let chunk = column_chunk();
        let mut maps: Vec<Heightmap> = HeightmapType::ALL
            .into_iter()
            .map(|kind| Heightmap::new(kind, -16, 64).unwrap())
            .collect();
        let mut refs: Vec<&mut Heightmap> = maps.iter_mut().collect();
        Heightmap::prime(&chunk, &mut refs).unwrap();
        let first = |kind: HeightmapType| maps[kind as usize].first_available(3, 5).unwrap();
        assert_eq!(first(HeightmapType::WorldSurfaceWg), 21);
        assert_eq!(first(HeightmapType::WorldSurface), 21);
        assert_eq!(first(HeightmapType::OceanFloorWg), 21);
        assert_eq!(first(HeightmapType::OceanFloor), 21);
        assert_eq!(first(HeightmapType::MotionBlocking), 21);
        // Leaves do not count; the water below them does.
        assert_eq!(first(HeightmapType::MotionBlockingNoLeaves), 16);
        assert_eq!(maps[0].highest_taken(3, 5).unwrap(), 20);
        // An all-air column primes to min_y.
        assert_eq!(maps[0].first_available(0, 0).unwrap(), -16);
        assert!(maps[0].any_first_available_at_least([0, 15], [0, 15], 21));
        assert!(!maps[0].any_first_available_at_least([0, 2], [0, 4], 0));
    }

    #[test]
    fn update_raises_lowers_and_ignores_below_the_top() {
        let mut chunk = column_chunk();
        let mut map = Heightmap::new(HeightmapType::WorldSurface, -16, 64).unwrap();
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        assert_eq!(map.first_available(3, 5).unwrap(), 21);
        assert!(map.below_update(&chunk, 3, 19, 5));
        assert!(!map.below_update(&chunk, 3, 20, 5));
        // Outside the build range `update` errors, so it is not a no-op skip.
        assert!(!map.below_update(&chunk, 3, -17, 5));
        assert!(!map.below_update(&chunk, 3, 48, 5));
        // Below first_available - 2: no-op even for an opaque write.
        assert!(!map.update(&chunk, 3, 19, 5, Block::Stone).unwrap());
        // Opaque at/above the top raises to y + 1.
        chunk.set(3, 25, 5, Block::Stone);
        assert!(map.update(&chunk, 3, 25, 5, Block::Stone).unwrap());
        assert_eq!(map.first_available(3, 5).unwrap(), 26);
        // Clearing the top block rescans down to the leaves.
        chunk.set(3, 25, 5, Block::Air);
        assert!(map.update(&chunk, 3, 25, 5, Block::Air).unwrap());
        assert_eq!(map.first_available(3, 5).unwrap(), 21);
        // Non-opaque away from the top changes nothing.
        assert!(!map.update(&chunk, 3, 12, 5, Block::Glass).unwrap());
        assert_eq!(map.first_available(3, 5).unwrap(), 21);
    }

    #[test]
    fn update_writes_proved_offsets_at_the_ceiling_floor_and_own_column() {
        // `update` writes through `write_proved` with the packed index
        // it validated for the read, so pin its offset arithmetic at
        // the edges: raising to the ceiling stores the full-height
        // offset (64, past the 6 bits a width one narrower would
        // hold), the lowering rescan stores floor + 1, and clearing
        // the floor block stores 0 -- all in the asymmetric column
        // (15, 0), whose transposed index would land in (0, 15).
        let mut chunk = Chunk::new();
        chunk.set(15, -16, 0, Block::Stone);
        let mut map = Heightmap::new(HeightmapType::WorldSurface, -16, 64).unwrap();
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        assert_eq!(map.first_available(15, 0).unwrap(), -15);
        chunk.set(15, 47, 0, Block::Stone);
        assert!(map.update(&chunk, 15, 47, 0, Block::Stone).unwrap());
        assert_eq!(map.first_available(15, 0).unwrap(), 48);
        assert_eq!(map.first_available(0, 15).unwrap(), -16);
        chunk.set(15, 47, 0, Block::Air);
        assert!(map.update(&chunk, 15, 47, 0, Block::Air).unwrap());
        assert_eq!(map.first_available(15, 0).unwrap(), -15);
        chunk.set(15, -16, 0, Block::Air);
        assert!(map.update(&chunk, 15, -16, 0, Block::Air).unwrap());
        assert_eq!(map.first_available(15, 0).unwrap(), -16);
        assert_eq!(map.first_available(0, 15).unwrap(), -16);
    }

    #[test]
    fn raw_data_round_trips_and_a_length_mismatch_reprimes() {
        let chunk = column_chunk();
        let mut map = Heightmap::new(HeightmapType::MotionBlocking, -16, 64).unwrap();
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        let words = map.raw_data().to_vec();
        let mut loaded = Heightmap::new(HeightmapType::MotionBlocking, -16, 64).unwrap();
        loaded.set_raw_data(&chunk, &words).unwrap();
        assert_eq!(loaded.raw_data(), words.as_slice());
        assert_eq!(loaded.first_available(3, 5).unwrap(), 21);
        let mut stale = Heightmap::new(HeightmapType::MotionBlocking, -16, 64).unwrap();
        stale.set_raw_data(&chunk, &[0; 3]).unwrap();
        assert_eq!(stale.first_available(3, 5).unwrap(), 21);
        // Matching length but every column impossible (> height): reprime,
        // never retain a first-available above the ceiling (48).
        let impossible = vec![u64::MAX; words.len()];
        let mut corrupt = Heightmap::new(HeightmapType::MotionBlocking, -16, 64).unwrap();
        corrupt.set_raw_data(&chunk, &impossible).unwrap();
        assert_eq!(corrupt.first_available(3, 5).unwrap(), 21);
        assert_eq!(corrupt.first_available(0, 0).unwrap(), -16);
    }

    #[test]
    fn out_of_chunk_columns_and_y_do_not_alias_or_store_impossible_heights() {
        let chunk = column_chunk();
        let mut map = Heightmap::new(HeightmapType::WorldSurface, -16, 64).unwrap();
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        // (16, 0) and (-1, 1) used to alias columns (0, 1) and (15, 0).
        assert_eq!(map.first_available(16, 0), Err(HeightmapError::InvalidBounds));
        assert_eq!(map.first_available(-1, 1), Err(HeightmapError::InvalidBounds));
        assert!(!map.below_update(&chunk, 16, -100, 0));
        assert!(!map.any_first_available_at_least([0, 16], [0, 15], -16));
        assert_eq!(
            map.update(&chunk, 16, 21, 0, Block::Stone),
            Err(HeightmapError::InvalidBounds)
        );
        // Above the ceiling (48) and below min_y (-16) are not block writes,
        // even though the 7-bit packed value could retain the former.
        assert_eq!(
            map.update(&chunk, 3, 48, 5, Block::Stone),
            Err(HeightmapError::InvalidBounds)
        );
        assert_eq!(
            map.update(&chunk, 3, -17, 5, Block::Air),
            Err(HeightmapError::InvalidBounds)
        );
        assert_eq!(map.first_available(3, 5).unwrap(), 21);
    }

    #[test]
    fn extreme_columns_are_rejected_without_overflowing_the_index() {
        // `index` used `then_some((x + z * 16) as usize)`, which evaluates
        // the arithmetic even for rejected columns: extreme coordinates
        // overflow-panicked in debug builds instead of being rejected.
        let chunk = column_chunk();
        let mut map = Heightmap::new(HeightmapType::WorldSurface, -16, 64).unwrap();
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        let extremes = [
            (i32::MAX, i32::MAX),
            (i32::MIN, i32::MIN),
            (i32::MAX, 0),
            (0, i32::MIN),
        ];
        for (x, z) in extremes {
            assert_eq!(
                map.first_available(x, z),
                Err(HeightmapError::InvalidBounds),
                "{x}/{z}"
            );
            assert_eq!(
                map.highest_taken(x, z),
                Err(HeightmapError::InvalidBounds),
                "{x}/{z}"
            );
            assert!(!map.below_update(&chunk, x, 0, z), "{x}/{z}");
            assert_eq!(
                map.update(&chunk, x, 0, z, Block::Stone),
                Err(HeightmapError::InvalidBounds),
                "{x}/{z}"
            );
        }
        // The rejected writes stored nothing.
        assert_eq!(map.first_available(3, 5).unwrap(), 21);
    }

    #[test]
    fn repriming_after_clearing_a_column_drops_the_stale_height() {
        let mut chunk = column_chunk();
        let mut map = Heightmap::new(HeightmapType::WorldSurface, -16, 64).unwrap();
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        assert_eq!(map.first_available(3, 5).unwrap(), 21);
        for y in [10, 15, 20, 30] {
            chunk.set(3, y, 5, Block::Air);
        }
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        assert_eq!(map.first_available(3, 5).unwrap(), -16);
    }

    #[test]
    fn prime_batches_more_maps_than_the_pending_mask_holds() {
        // 70 maps exceed the 64-bit pending mask: priming must batch
        // instead of dropping or aliasing the maps past bit 63. Kinds
        // cycle through all six, so the last batch holds every predicate.
        let chunk = column_chunk();
        let mut maps: Vec<Heightmap> = (0..70)
            .map(|i| {
                Heightmap::new(HeightmapType::ALL[i % 6], -16, 64).unwrap()
            })
            .collect();
        let mut refs: Vec<&mut Heightmap> = maps.iter_mut().collect();
        Heightmap::prime(&chunk, &mut refs).unwrap();
        for (i, map) in maps.iter().enumerate() {
            // Leaves at y 20 stop every kind except NO_LEAVES, which
            // falls through to the water at y 15.
            let expected = if HeightmapType::ALL[i % 6]
                == HeightmapType::MotionBlockingNoLeaves
            {
                16
            } else {
                21
            };
            assert_eq!(map.first_available(3, 5).unwrap(), expected, "map {i}");
            assert_eq!(map.first_available(0, 0).unwrap(), -16, "map {i}");
        }
    }

    #[test]
    fn prime_scans_the_full_column_when_the_highest_section_is_below_the_chunk() {
        struct BelowChunk(Chunk);
        impl HeightmapChunk for BelowChunk {
            type State = Block;
            fn min_y(&self) -> i32 {
                self.0.min_y()
            }
            fn height(&self) -> i32 {
                self.0.height()
            }
            fn highest_section_y(&self) -> i32 {
                i32::MIN
            }
            fn block_state(&self, x: i32, y: i32, z: i32) -> Block {
                self.0.block_state(x, y, z)
            }
        }
        // The below-chunk report used to clamp the scan to `min_y`, priming
        // every column to `min_y` and discarding the leaves at y 20.
        let chunk = BelowChunk(column_chunk());
        let mut map = Heightmap::new(HeightmapType::WorldSurface, -16, 64).unwrap();
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        assert_eq!(map.first_available(3, 5).unwrap(), 21);
        assert_eq!(map.first_available(0, 0).unwrap(), -16);
    }

    #[test]
    fn ceiling_and_floor_columns_prime_and_update_at_the_edges() {
        struct AboveCeiling(Chunk);
        impl HeightmapChunk for AboveCeiling {
            type State = Block;
            fn min_y(&self) -> i32 {
                self.0.min_y()
            }
            fn height(&self) -> i32 {
                self.0.height()
            }
            fn highest_section_y(&self) -> i32 {
                i32::MAX
            }
            fn block_state(&self, x: i32, y: i32, z: i32) -> Block {
                self.0.block_state(x, y, z)
            }
        }
        let mut chunk = Chunk::new();
        // Topmost block of the dimension (ceiling is 48) and a floor block.
        chunk.set(1, 47, 2, Block::Stone);
        chunk.set(1, 46, 2, Block::Leaves);
        chunk.set(4, -16, 4, Block::Stone);
        // A highest-section report past the ceiling clamps to the ceiling
        // instead of scanning (or priming from) above the dimension.
        let chunk = AboveCeiling(chunk);
        let mut map = Heightmap::new(HeightmapType::WorldSurface, -16, 64).unwrap();
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        assert_eq!(map.first_available(1, 2).unwrap(), 48);
        assert_eq!(map.highest_taken(1, 2).unwrap(), 47);
        assert_eq!(map.first_available(4, 4).unwrap(), -15);
        // Clearing the ceiling block rescans to the leaves below it.
        let mut chunk = chunk.0;
        chunk.set(1, 47, 2, Block::Air);
        assert!(map.update(&chunk, 1, 47, 2, Block::Air).unwrap());
        assert_eq!(map.first_available(1, 2).unwrap(), 47);
        // Clearing the only floor block drops the column to min_y.
        chunk.set(4, -16, 4, Block::Air);
        assert!(map.update(&chunk, 4, -16, 4, Block::Air).unwrap());
        assert_eq!(map.first_available(4, 4).unwrap(), -16);
        // A non-opaque write above the top changes nothing.
        assert!(!map.update(&chunk, 4, 40, 4, Block::Air).unwrap());
        assert_eq!(map.first_available(4, 4).unwrap(), -16);
    }

    #[test]
    fn raw_data_padding_is_preserved_and_one_impossible_column_reprimes() {
        let chunk = column_chunk();
        let mut map = Heightmap::new(HeightmapType::MotionBlocking, -16, 64).unwrap();
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        // 7-bit entries, 9 per word: the last word holds entries 252..=255
        // in its low 28 bits; the rest is padding, preserved as loaded.
        let mut words = map.raw_data().to_vec();
        *words.last_mut().unwrap() |= !0u64 << 28;
        let mut loaded = Heightmap::new(HeightmapType::MotionBlocking, -16, 64).unwrap();
        loaded.set_raw_data(&chunk, &words).unwrap();
        assert_eq!(loaded.raw_data(), words.as_slice());
        assert_eq!(loaded.first_available(3, 5).unwrap(), 21);
        // One column past the ceiling (offset 65 > height 64) reprimes the
        // whole map from the chunk instead of retaining that height.
        let mut impossible = vec![0u64; words.len()];
        impossible[0] = 65;
        let mut corrupt = Heightmap::new(HeightmapType::MotionBlocking, -16, 64).unwrap();
        corrupt.set_raw_data(&chunk, &impossible).unwrap();
        assert_eq!(corrupt.first_available(0, 0).unwrap(), -16);
        assert_eq!(corrupt.first_available(3, 5).unwrap(), 21);
    }

    #[test]
    fn prime_honors_motion_tags_on_the_exact_air_block_like_update() {
        // `prime` used to skip the exact AIR block without testing the
        // predicates, so air a datapack put in the motion tags primed
        // past (to the stone below) even though `update` raises the
        // motion maps for that same state. World-surface still rejects
        // it: that predicate is `!is_air`, tag membership aside.
        let mut chunk = Chunk::new();
        chunk.set(3, 10, 5, Block::Stone);
        chunk.set(3, 20, 5, Block::TaggedAir);
        let mut maps: Vec<Heightmap> = HeightmapType::ALL
            .into_iter()
            .map(|kind| Heightmap::new(kind, -16, 64).unwrap())
            .collect();
        let mut refs: Vec<&mut Heightmap> = maps.iter_mut().collect();
        Heightmap::prime(&chunk, &mut refs).unwrap();
        let first = |kind: HeightmapType| maps[kind as usize].first_available(3, 5).unwrap();
        assert_eq!(first(HeightmapType::WorldSurfaceWg), 11);
        assert_eq!(first(HeightmapType::WorldSurface), 11);
        assert_eq!(first(HeightmapType::OceanFloorWg), 21);
        assert_eq!(first(HeightmapType::OceanFloor), 21);
        assert_eq!(first(HeightmapType::MotionBlocking), 21);
        assert_eq!(first(HeightmapType::MotionBlockingNoLeaves), 21);
        // The height `update` reaches for the same write on an empty
        // column is the one prime now finds.
        let empty = Chunk::new();
        let mut updated = Heightmap::new(HeightmapType::MotionBlocking, -16, 64).unwrap();
        Heightmap::prime(&empty, &mut [&mut updated]).unwrap();
        assert!(updated.update(&chunk, 3, 20, 5, Block::TaggedAir).unwrap());
        assert_eq!(updated.first_available(3, 5).unwrap(), 21);
    }

    #[test]
    fn prime_resolves_tagged_default_air_above_the_scan_bound_to_the_ceiling() {
        // Every air block is the tagged default air, and the reported
        // highest non-air section sits well below the ceiling (48):
        // the motion maps must still prime to the ceiling, because the
        // air above the scan bound is opaque to them, while the
        // world-surface maps prime from the stone inside the bound.
        struct TaggedAirChunk(Chunk);
        impl HeightmapChunk for TaggedAirChunk {
            type State = Block;
            fn min_y(&self) -> i32 {
                self.0.min_y()
            }
            fn height(&self) -> i32 {
                self.0.height()
            }
            fn highest_section_y(&self) -> i32 {
                0
            }
            fn block_state(&self, x: i32, y: i32, z: i32) -> Block {
                match self.0.block_state(x, y, z) {
                    Block::Air => Block::TaggedAir,
                    other => other,
                }
            }
        }
        let mut inner = Chunk::new();
        inner.set(3, 10, 5, Block::Stone);
        let chunk = TaggedAirChunk(inner);
        let mut maps: Vec<Heightmap> = HeightmapType::ALL
            .into_iter()
            .map(|kind| Heightmap::new(kind, -16, 64).unwrap())
            .collect();
        let mut refs: Vec<&mut Heightmap> = maps.iter_mut().collect();
        Heightmap::prime(&chunk, &mut refs).unwrap();
        let first = |kind: HeightmapType| maps[kind as usize].first_available(3, 5).unwrap();
        assert_eq!(first(HeightmapType::WorldSurfaceWg), 11);
        assert_eq!(first(HeightmapType::WorldSurface), 11);
        assert_eq!(first(HeightmapType::OceanFloorWg), 48);
        assert_eq!(first(HeightmapType::OceanFloor), 48);
        assert_eq!(first(HeightmapType::MotionBlocking), 48);
        assert_eq!(first(HeightmapType::MotionBlockingNoLeaves), 48);
        // An all-air column primes the same way, not to the bound.
        assert_eq!(maps[4].first_available(0, 0).unwrap(), 48);
        assert_eq!(maps[1].first_available(0, 0).unwrap(), -16);
    }

    #[test]
    fn prime_stops_after_the_probe_resolves_every_map() {
        // Motion-only prime under tagged default air: the probe resolves
        // all three maps to the ceiling, so the column scan must not run
        // at all. It used to read every column anyway with an empty
        // pending mask, discarding each state it read. The probe also
        // used to ask each map's predicate separately, re-asking the
        // motion tag for MOTION_BLOCKING after OCEAN_FLOOR had just
        // asked it of the same state; like the scan, it must share one
        // lazy cache per fact, so each fact is asked at most once and
        // the fluid of a tag-resolved map is never asked.
        #[derive(Clone, Copy)]
        struct Counting<'a> {
            block: Block,
            air: &'a std::cell::Cell<usize>,
            motion: &'a std::cell::Cell<usize>,
            fluid: &'a std::cell::Cell<usize>,
            no_leaves: &'a std::cell::Cell<usize>,
        }
        impl HeightmapState for Counting<'_> {
            fn is_air(self) -> bool {
                self.air.set(self.air.get() + 1);
                self.block.is_air()
            }
            fn is_air_block(self) -> bool {
                self.block.is_air_block()
            }
            fn has_fluid(self) -> bool {
                self.fluid.set(self.fluid.get() + 1);
                self.block.has_fluid()
            }
            fn blocks_motion_in_heightmap(self) -> bool {
                self.motion.set(self.motion.get() + 1);
                self.block.blocks_motion_in_heightmap()
            }
            fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
                self.no_leaves.set(self.no_leaves.get() + 1);
                self.block.blocks_motion_in_heightmap_no_leaves()
            }
        }
        struct CountingTaggedAir<'a> {
            inner: Chunk,
            reads: std::cell::Cell<usize>,
            air: &'a std::cell::Cell<usize>,
            motion: &'a std::cell::Cell<usize>,
            fluid: &'a std::cell::Cell<usize>,
            no_leaves: &'a std::cell::Cell<usize>,
        }
        impl<'a> HeightmapChunk for CountingTaggedAir<'a> {
            type State = Counting<'a>;
            fn min_y(&self) -> i32 {
                self.inner.min_y()
            }
            fn height(&self) -> i32 {
                self.inner.height()
            }
            fn highest_section_y(&self) -> i32 {
                0
            }
            fn block_state(&self, x: i32, y: i32, z: i32) -> Counting<'a> {
                self.reads.set(self.reads.get() + 1);
                Counting {
                    block: match self.inner.block_state(x, y, z) {
                        Block::Air => Block::TaggedAir,
                        other => other,
                    },
                    air: self.air,
                    motion: self.motion,
                    fluid: self.fluid,
                    no_leaves: self.no_leaves,
                }
            }
        }
        let mut inner = Chunk::new();
        inner.set(3, 10, 5, Block::Stone);
        let air = std::cell::Cell::new(0);
        let motion = std::cell::Cell::new(0);
        let fluid = std::cell::Cell::new(0);
        let no_leaves = std::cell::Cell::new(0);
        let chunk = CountingTaggedAir {
            inner,
            reads: std::cell::Cell::new(0),
            air: &air,
            motion: &motion,
            fluid: &fluid,
            no_leaves: &no_leaves,
        };
        let mut maps: Vec<Heightmap> = [
            HeightmapType::OceanFloor,
            HeightmapType::MotionBlocking,
            HeightmapType::MotionBlockingNoLeaves,
        ]
        .into_iter()
        .map(|kind| Heightmap::new(kind, -16, 64).unwrap())
        .collect();
        let mut refs: Vec<&mut Heightmap> = maps.iter_mut().collect();
        Heightmap::prime(&chunk, &mut refs).unwrap();
        for map in &maps {
            assert_eq!(map.first_available(3, 5).unwrap(), 48);
            assert_eq!(map.first_available(0, 0).unwrap(), 48);
        }
        // The single probe read; no column scan followed it. Of that
        // one state, the motion tag was asked once for both maps that
        // read it, the no-leaves tag once, and neither the air nor
        // the fluid fact at all.
        assert_eq!(chunk.reads.get(), 1);
        assert_eq!(
            [air.get(), motion.get(), fluid.get(), no_leaves.get()],
            [0, 1, 0, 1]
        );
    }

    #[test]
    fn prime_only_asks_for_facts_the_primed_kinds_use() {
        // Stage priming primes a subset of kinds, but the inert test
        // used to ask every scanned block for all four facts -- fluid
        // and both motion tags included -- even when no pending
        // predicate reads them. Count the fact calls per kind: each
        // prime below must ask only for its own predicate's facts, and
        // still land on the same height as the full-fact scan.
        #[derive(Clone, Copy)]
        struct Counting<'a> {
            block: Block,
            fluid: &'a std::cell::Cell<usize>,
            motion: &'a std::cell::Cell<usize>,
            no_leaves: &'a std::cell::Cell<usize>,
        }
        impl HeightmapState for Counting<'_> {
            fn is_air(self) -> bool {
                self.block.is_air()
            }
            fn is_air_block(self) -> bool {
                self.block.is_air_block()
            }
            fn has_fluid(self) -> bool {
                self.fluid.set(self.fluid.get() + 1);
                self.block.has_fluid()
            }
            fn blocks_motion_in_heightmap(self) -> bool {
                self.motion.set(self.motion.get() + 1);
                self.block.blocks_motion_in_heightmap()
            }
            fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
                self.no_leaves.set(self.no_leaves.get() + 1);
                self.block.blocks_motion_in_heightmap_no_leaves()
            }
        }
        struct CountingChunk<'a> {
            inner: Chunk,
            fluid: &'a std::cell::Cell<usize>,
            motion: &'a std::cell::Cell<usize>,
            no_leaves: &'a std::cell::Cell<usize>,
        }
        impl<'a> HeightmapChunk for CountingChunk<'a> {
            type State = Counting<'a>;
            fn min_y(&self) -> i32 {
                self.inner.min_y()
            }
            fn height(&self) -> i32 {
                self.inner.height()
            }
            fn highest_section_y(&self) -> i32 {
                self.inner.highest_section_y()
            }
            fn block_state(&self, x: i32, y: i32, z: i32) -> Counting<'a> {
                Counting {
                    block: self.inner.block_state(x, y, z),
                    fluid: self.fluid,
                    motion: self.motion,
                    no_leaves: self.no_leaves,
                }
            }
        }
        // (kind, expected first available at (3, 5), fluid/motion/
        // no-leaves fact asked at all)
        let cases = [
            (HeightmapType::WorldSurface, 21, [false, false, false]),
            (HeightmapType::OceanFloor, 21, [false, true, false]),
            (
                HeightmapType::MotionBlockingNoLeaves,
                16,
                [true, false, true],
            ),
        ];
        for (kind, expected, asked) in cases {
            let fluid = std::cell::Cell::new(0);
            let motion = std::cell::Cell::new(0);
            let no_leaves = std::cell::Cell::new(0);
            let chunk = CountingChunk {
                inner: column_chunk(),
                fluid: &fluid,
                motion: &motion,
                no_leaves: &no_leaves,
            };
            let mut map = Heightmap::new(kind, -16, 64).unwrap();
            Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
            assert_eq!(map.first_available(3, 5).unwrap(), expected, "{kind:?}");
            assert_eq!(map.first_available(0, 0).unwrap(), -16, "{kind:?}");
            assert_eq!(
                [fluid.get() > 0, motion.get() > 0, no_leaves.get() > 0],
                asked,
                "{kind:?}"
            );
        }
    }

    #[test]
    fn prime_asks_each_fact_once_per_scanned_block() {
        // Every column is stone at the first scanned y, so priming all
        // six maps reads exactly one block per column (256 total) and
        // every map resolves there. The inert test and each pending
        // predicate used to re-ask the same facts for that block --
        // `is_air` three times (inert plus both world-surface maps),
        // the motion tag three times (both ocean-floor maps plus
        // motion-blocking) -- even though the state cannot change
        // between asks. Each fact must be asked at most once per
        // block, and short-circuiting must survive: motion-blocking
        // and no-leaves both resolve on their tag, so the fluid fact
        // is never asked at all.
        #[derive(Clone, Copy)]
        struct Counting<'a> {
            air: &'a std::cell::Cell<usize>,
            motion: &'a std::cell::Cell<usize>,
            fluid: &'a std::cell::Cell<usize>,
            no_leaves: &'a std::cell::Cell<usize>,
        }
        impl HeightmapState for Counting<'_> {
            fn is_air(self) -> bool {
                self.air.set(self.air.get() + 1);
                Block::Stone.is_air()
            }
            fn is_air_block(self) -> bool {
                Block::Stone.is_air_block()
            }
            fn has_fluid(self) -> bool {
                self.fluid.set(self.fluid.get() + 1);
                Block::Stone.has_fluid()
            }
            fn blocks_motion_in_heightmap(self) -> bool {
                self.motion.set(self.motion.get() + 1);
                Block::Stone.blocks_motion_in_heightmap()
            }
            fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
                self.no_leaves.set(self.no_leaves.get() + 1);
                Block::Stone.blocks_motion_in_heightmap_no_leaves()
            }
        }
        struct StoneChunk<'a> {
            air: &'a std::cell::Cell<usize>,
            motion: &'a std::cell::Cell<usize>,
            fluid: &'a std::cell::Cell<usize>,
            no_leaves: &'a std::cell::Cell<usize>,
        }
        impl<'a> HeightmapChunk for StoneChunk<'a> {
            type State = Counting<'a>;
            fn min_y(&self) -> i32 {
                -16
            }
            fn height(&self) -> i32 {
                64
            }
            fn highest_section_y(&self) -> i32 {
                32
            }
            fn block_state(&self, _x: i32, _y: i32, _z: i32) -> Counting<'a> {
                Counting {
                    air: self.air,
                    motion: self.motion,
                    fluid: self.fluid,
                    no_leaves: self.no_leaves,
                }
            }
        }
        let air = std::cell::Cell::new(0);
        let motion = std::cell::Cell::new(0);
        let fluid = std::cell::Cell::new(0);
        let no_leaves = std::cell::Cell::new(0);
        let chunk = StoneChunk {
            air: &air,
            motion: &motion,
            fluid: &fluid,
            no_leaves: &no_leaves,
        };
        let mut maps: Vec<Heightmap> = HeightmapType::ALL
            .into_iter()
            .map(|kind| Heightmap::new(kind, -16, 64).unwrap())
            .collect();
        let mut refs: Vec<&mut Heightmap> = maps.iter_mut().collect();
        Heightmap::prime(&chunk, &mut refs).unwrap();
        for map in &maps {
            assert_eq!(map.first_available(0, 0).unwrap(), 48);
            assert_eq!(map.first_available(15, 15).unwrap(), 48);
        }
        assert_eq!(
            [air.get(), motion.get(), fluid.get(), no_leaves.get()],
            [256, 256, 0, 256]
        );
    }

    #[test]
    fn a_mismatched_chunk_is_refused() {
        struct Other;
        impl HeightmapChunk for Other {
            type State = Block;
            fn min_y(&self) -> i32 {
                0
            }
            fn height(&self) -> i32 {
                64
            }
            fn highest_section_y(&self) -> i32 {
                48
            }
            fn block_state(&self, _x: i32, _y: i32, _z: i32) -> Block {
                Block::Air
            }
        }
        let mut map = Heightmap::new(HeightmapType::WorldSurface, -16, 64).unwrap();
        assert_eq!(
            map.update(&Other, 0, 0, 0, Block::Stone),
            Err(HeightmapError::MismatchedChunk)
        );
        assert_eq!(
            Heightmap::prime(&Other, &mut [&mut map]),
            Err(HeightmapError::MismatchedChunk)
        );
    }

    #[test]
    fn prime_stops_asking_facts_of_kinds_resolved_in_the_column() {
        // World-surface and ocean-floor resolve at the leaves (y 20);
        // no-leaves scans on through the air below to the water
        // (y 15). The inert test used to keep the full fact set for
        // the whole column, asking every one of those blocks for
        // `is_air` and the motion tag even though the only remaining
        // predicate reads the no-leaves tag and the fluid. Count both
        // facts over the whole prime: the 255 empty columns ask each
        // once per scanned block (64 blocks, y 47 down to -16), and
        // column (3, 5) asks each for the 27 air blocks above the
        // leaves plus once at the leaves themselves (`is_air` in the
        // inert test, the motion tag for ocean-floor) -- not for the
        // four air blocks or the water below them.
        #[derive(Clone, Copy)]
        struct Counting<'a> {
            block: Block,
            air: &'a std::cell::Cell<usize>,
            motion: &'a std::cell::Cell<usize>,
        }
        impl HeightmapState for Counting<'_> {
            fn is_air(self) -> bool {
                self.air.set(self.air.get() + 1);
                self.block.is_air()
            }
            fn is_air_block(self) -> bool {
                self.block.is_air_block()
            }
            fn has_fluid(self) -> bool {
                self.block.has_fluid()
            }
            fn blocks_motion_in_heightmap(self) -> bool {
                self.motion.set(self.motion.get() + 1);
                self.block.blocks_motion_in_heightmap()
            }
            fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
                self.block.blocks_motion_in_heightmap_no_leaves()
            }
        }
        struct CountingChunk<'a> {
            inner: Chunk,
            air: &'a std::cell::Cell<usize>,
            motion: &'a std::cell::Cell<usize>,
        }
        impl<'a> HeightmapChunk for CountingChunk<'a> {
            type State = Counting<'a>;
            fn min_y(&self) -> i32 {
                self.inner.min_y()
            }
            fn height(&self) -> i32 {
                self.inner.height()
            }
            fn highest_section_y(&self) -> i32 {
                self.inner.highest_section_y()
            }
            fn block_state(&self, x: i32, y: i32, z: i32) -> Counting<'a> {
                Counting {
                    block: self.inner.block_state(x, y, z),
                    air: self.air,
                    motion: self.motion,
                }
            }
        }
        let air = std::cell::Cell::new(0);
        let motion = std::cell::Cell::new(0);
        let chunk = CountingChunk {
            inner: column_chunk(),
            air: &air,
            motion: &motion,
        };
        let mut maps: Vec<Heightmap> = [
            HeightmapType::WorldSurface,
            HeightmapType::OceanFloor,
            HeightmapType::MotionBlockingNoLeaves,
        ]
        .into_iter()
        .map(|kind| Heightmap::new(kind, -16, 64).unwrap())
        .collect();
        let mut refs: Vec<&mut Heightmap> = maps.iter_mut().collect();
        Heightmap::prime(&chunk, &mut refs).unwrap();
        assert_eq!(maps[0].first_available(3, 5).unwrap(), 21);
        assert_eq!(maps[1].first_available(3, 5).unwrap(), 21);
        assert_eq!(maps[2].first_available(3, 5).unwrap(), 16);
        assert_eq!(maps[0].first_available(0, 0).unwrap(), -16);
        assert_eq!(maps[2].first_available(0, 0).unwrap(), -16);
        assert_eq!([air.get(), motion.get()], [255 * 64 + 28, 255 * 64 + 28]);
    }

    #[test]
    fn prime_writes_each_column_at_its_own_index_and_offset() {
        // `prime` writes through `write_proved` -- the packed column
        // index and first-available offset it computed itself, with
        // no checked-setter re-validation. Pin that arithmetic
        // over all 256 columns: asymmetric columns catch a transposed
        // index, the ceiling column catches the full-height offset
        // (64, past the 6 bits a width one narrower would hold)
        // truncating, the floor column the offset-1 write, and the
        // re-prime after clearing catches the offset-0 write leaving
        // a stale height behind.
        let mut chunk = Chunk::new();
        chunk.set(15, 47, 0, Block::Stone);
        chunk.set(0, -16, 15, Block::Stone);
        chunk.set(2, 0, 13, Block::Stone);
        let mut map = Heightmap::new(HeightmapType::WorldSurface, -16, 64).unwrap();
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        for x in 0..16 {
            for z in 0..16 {
                let expected = match (x, z) {
                    (15, 0) => 48,
                    (0, 15) => -15,
                    (2, 13) => 1,
                    _ => -16,
                };
                assert_eq!(map.first_available(x, z).unwrap(), expected, "{x}/{z}");
            }
        }
        for (x, y, z) in [(15, 47, 0), (0, -16, 15), (2, 0, 13)] {
            chunk.set(x, y, z, Block::Air);
        }
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        for x in 0..16 {
            for z in 0..16 {
                assert_eq!(map.first_available(x, z).unwrap(), -16, "{x}/{z}");
            }
        }
    }

    #[test]
    fn any_first_available_at_least_matches_first_available_on_every_square() {
        // The square scan compares packed offsets against a threshold
        // offset (with a no-read shortcut at or below `min_y`) instead
        // of rebuilding each column's first-available y through
        // `index`. Pin it against `first_available` itself over every
        // local square of a map whose columns all prime to different
        // heights, at thresholds below, inside, and above the range --
        // including the extremes, where an `i32` threshold subtraction
        // would overflow.
        let mut chunk = Chunk::new();
        for x in 0..16 {
            for z in 0..16 {
                chunk.set(x, -16 + (x * 7 + z * 13) % 64, z, Block::Stone);
            }
        }
        let mut map = Heightmap::new(HeightmapType::WorldSurface, -16, 64).unwrap();
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        for y in [i32::MIN, -17, -16, -15, 0, 21, 47, 48, 49, i32::MAX] {
            for x0 in 0..16 {
                for x1 in x0..16 {
                    for z0 in 0..16 {
                        for z1 in z0..16 {
                            let expected = (z0..=z1).any(|z| {
                                (x0..=x1)
                                    .any(|x| map.first_available(x, z).unwrap() >= y)
                            });
                            assert_eq!(
                                map.any_first_available_at_least([x0, x1], [z0, z1], y),
                                expected,
                                "[{x0}..={x1}]x[{z0}..={z1}] at {y}"
                            );
                        }
                    }
                }
            }
        }
        // Invalid squares stay rejected at every threshold, including
        // the at-or-below-`min_y` shortcut.
        for ([x0, x1], [z0, z1]) in [
            ([0, 16], [0, 15]),
            ([-1, 15], [0, 15]),
            ([5, 4], [0, 15]),
            ([0, 15], [0, 16]),
            ([0, 15], [-1, 15]),
            ([0, 15], [5, 4]),
        ] {
            assert!(!map.any_first_available_at_least([x0, x1], [z0, z1], i32::MIN));
            assert!(!map.any_first_available_at_least([x0, x1], [z0, z1], 0));
        }
    }

    #[test]
    fn any_first_available_at_least_is_false_above_the_ceiling_but_true_at_it() {
        // A threshold above the ceiling (48) is now answered without
        // scanning the square, mirroring the at-or-below-`min_y`
        // shortcut. Pin the boundary so the shortcut cannot creep
        // down to the ceiling itself: at exactly 48 the scan still
        // runs and only the column that reaches the ceiling meets
        // it, while 49 and `i32::MAX` meet no column at all -- and
        // an invalid square stays rejected above the ceiling too.
        let mut chunk = Chunk::new();
        chunk.set(15, 47, 0, Block::Stone);
        let mut map = Heightmap::new(HeightmapType::WorldSurface, -16, 64).unwrap();
        Heightmap::prime(&chunk, &mut [&mut map]).unwrap();
        assert_eq!(map.first_available(15, 0).unwrap(), 48);
        assert!(map.any_first_available_at_least([15, 15], [0, 0], 48));
        assert!(!map.any_first_available_at_least([0, 14], [0, 15], 48));
        assert!(!map.any_first_available_at_least([0, 15], [0, 15], 49));
        assert!(!map.any_first_available_at_least([0, 15], [0, 15], i32::MAX));
        assert!(!map.any_first_available_at_least([0, 16], [0, 15], 49));
    }

    #[test]
    fn prime_reads_the_chunk_range_once_not_once_per_scanned_block() {
        // The scan loop's condition used to ask `chunk.min_y()` for
        // every block it visited (65 checks per column here: y 47
        // down past -16, times 256 columns), and the resolving
        // block's offset asked again, even though the range cannot
        // change during a prime. The mismatch check then asked once
        // more per map (`check_chunk` in a loop) and the scan cached
        // yet another pair: seven pairs for the usual six maps.
        // Count both range calls over a six-map prime: exactly one
        // pair in total -- independent of how many maps prime and
        // how many blocks the scan visits -- and the primed heights
        // are unchanged.
        struct CountingRange {
            inner: Chunk,
            min_y_calls: std::cell::Cell<usize>,
            height_calls: std::cell::Cell<usize>,
        }
        impl HeightmapChunk for CountingRange {
            type State = Block;
            fn min_y(&self) -> i32 {
                self.min_y_calls.set(self.min_y_calls.get() + 1);
                self.inner.min_y()
            }
            fn height(&self) -> i32 {
                self.height_calls.set(self.height_calls.get() + 1);
                self.inner.height()
            }
            fn highest_section_y(&self) -> i32 {
                self.inner.highest_section_y()
            }
            fn block_state(&self, x: i32, y: i32, z: i32) -> Block {
                self.inner.block_state(x, y, z)
            }
        }
        let chunk = CountingRange {
            inner: column_chunk(),
            min_y_calls: std::cell::Cell::new(0),
            height_calls: std::cell::Cell::new(0),
        };
        let mut maps: Vec<Heightmap> = HeightmapType::ALL
            .into_iter()
            .map(|kind| Heightmap::new(kind, -16, 64).unwrap())
            .collect();
        let mut refs: Vec<&mut Heightmap> = maps.iter_mut().collect();
        Heightmap::prime(&chunk, &mut refs).unwrap();
        // Leaves at y 20 stop every kind except NO_LEAVES, which
        // falls through to the water at y 15.
        for (i, map) in maps.iter().enumerate() {
            let expected = if HeightmapType::ALL[i]
                == HeightmapType::MotionBlockingNoLeaves
            {
                16
            } else {
                21
            };
            assert_eq!(map.first_available(3, 5).unwrap(), expected, "map {i}");
            assert_eq!(map.first_available(0, 0).unwrap(), -16, "map {i}");
        }
        assert_eq!([chunk.min_y_calls.get(), chunk.height_calls.get()], [1, 1]);
    }
}
