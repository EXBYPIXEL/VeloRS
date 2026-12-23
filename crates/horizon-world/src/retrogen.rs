//! Below-zero upgrade metadata and resident block transformations.
//!
//! The metadata, bedrock replacement/mask and biome policy are the Horizon
//! copy. Bedrock harmonization is deliberately narrow: biome keys may use
//! Bedrock's bare spelling (`lush_caves`) as well as Horizon's namespaced
//! spelling (`minecraft:lush_caves`), and the chunk-root NBT key has one
//! owner here. Generation scheduling remains owned by the caller.
//!
//! Honest liveness limit: `TerrainChunk` can retain this metadata and the
//! feature region observes its target/height, but no production old-chunk
//! loader currently installs it, calls the two resident transforms, or
//! fills biomes through `fill_with_retrogen`. The Bedrock root generator
//! also does not yet run the Horizon generator pipeline. Do not add a
//! synthetic caller merely to make this module look live; the integrator
//! must connect the real saved-chunk upgrade path and delete any duplicate
//! upgrade logic in that same change.
use std::io;
use {
    crate::{chunk_status::ChunkStatus, compression::invalid},
    horizon_core::nbt::Tag,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BelowZeroRetrogen {
    target: ChunkStatus,
    missing_bedrock: Vec<u64>,
}
impl BelowZeroRetrogen {
    pub fn new(target: ChunkStatus, mut missing_bedrock: Vec<u64>) -> io::Result<Self> {
        if target == ChunkStatus::Empty {
            return Err(invalid("retrogen target status cannot be empty"));
        }
        // Keep every word, as Horizon's/vanilla's `BitSet` does: bits past
        // the 16x16 footprint (word 4 and beyond) name no column that
        // `has_bedrock_hole` can see, but they still make
        // `has_bedrock_holes` true and must survive re-encoding, so only
        // trailing zero words are canonicalized away.
        while missing_bedrock.last() == Some(&0) {
            missing_bedrock.pop();
        }
        Ok(Self {
            target,
            missing_bedrock,
        })
    }
    /// Build the missing-bedrock mask from local columns. Coordinates wrap
    /// to the chunk's 16x16 grid, matching `has_bedrock_hole`.
    pub fn from_missing_columns(
        target: ChunkStatus,
        columns: impl IntoIterator<Item = (i32, i32)>,
    ) -> io::Result<Self> {
        let mut words = [0_u64; 4];
        for (x, z) in columns {
            let index = ((z & 15) * 16 + (x & 15)) as usize;
            words[index / 64] |= 1_u64 << (index % 64);
        }
        Self::new(target, words.to_vec())
    }
    pub fn target_status(&self) -> ChunkStatus {
        self.target
    }
    /// The canonical `BitSet.toLongArray` words: trailing zero words are
    /// already removed by construction.
    pub fn missing_bedrock_words(&self) -> &[u64] {
        &self.missing_bedrock
    }
    pub fn has_bedrock_holes(&self) -> bool {
        !self.missing_bedrock.is_empty()
    }
    pub fn has_bedrock_hole(&self, x: i32, z: i32) -> bool {
        let index = ((z & 15) * 16 + (x & 15)) as usize;
        self.missing_bedrock
            .get(index / 64)
            .is_some_and(|word| word & (1_u64 << (index % 64)) != 0)
    }
    pub fn from_nbt(tag: &Tag) -> io::Result<Self> {
        if !matches!(tag, Tag::Compound(_)) {
            return Err(invalid("retrogen is not a compound"));
        }
        let target = ChunkStatus::from_nbt(
            tag.get("target_status")
                .ok_or_else(|| invalid("missing retrogen target status"))?,
        )?;
        // The native optional field is lenient: an invalid stream is absent.
        let words = tag
            .get("missing_bedrock")
            .and_then(long_stream)
            .unwrap_or_default();
        Self::new(target, words)
    }
    pub fn to_nbt(&self) -> Tag {
        let mut fields = vec![("target_status", self.target.to_nbt())];
        if self.has_bedrock_holes() {
            fields.push((
                "missing_bedrock",
                Tag::LongArray(
                    self.missing_bedrock
                        .iter()
                        .map(|word| *word as i64)
                        .collect(),
                ),
            ));
        }
        Tag::compound(fields)
    }
    /// Read this metadata from a saved chunk root, if present. This is the
    /// sole owner of the `below_zero_retrogen` root key for the resident
    /// upgrade path; datafix rewrites of legacy target spellings remain in
    /// the datafix layer because they run before current statuses exist.
    pub fn from_chunk_nbt(root: &Tag) -> io::Result<Option<Self>> {
        if !matches!(root, Tag::Compound(_)) {
            return Err(invalid("chunk root is not a compound"));
        }
        root.get("below_zero_retrogen")
            .map(Self::from_nbt)
            .transpose()
    }
    /// Store this metadata in a saved chunk root. Test-only until
    /// the real saved-chunk upgrade path installs it (see the module
    /// header): `Tag::insert` is `pub` only under horizon-core's
    /// `test-support`, which this crate enables in dev-dependencies.
    #[cfg(test)]
    pub fn write_chunk_nbt(&self, root: &mut Tag) -> io::Result<()> {
        if !matches!(root, Tag::Compound(_)) {
            return Err(invalid("chunk root is not a compound"));
        }
        root.insert("below_zero_retrogen", self.to_nbt());
        Ok(())
    }
    /// Remove this metadata from a saved chunk root, returning the old tag.
    /// Test-only for the same reason as `write_chunk_nbt`.
    #[cfg(test)]
    pub fn remove_chunk_nbt(root: &mut Tag) -> io::Result<Option<Tag>> {
        if !matches!(root, Tag::Compound(_)) {
            return Err(invalid("chunk root is not a compound"));
        }
        Ok(root.remove("below_zero_retrogen"))
    }
}
fn long_stream(tag: &Tag) -> Option<Vec<u64>> {
    match tag {
        Tag::LongArray(words) => Some(words.iter().map(|v| *v as u64).collect()),
        Tag::IntArray(words) => Some(words.iter().map(|v| i64::from(*v) as u64).collect()),
        Tag::ByteArray(words) => Some(words.iter().map(|v| i64::from(*v as i8) as u64).collect()),
        Tag::List(words) => words
            .iter()
            .map(|word| {
                Some(match word {
                    Tag::Byte(v) => i64::from(*v) as u64,
                    Tag::Short(v) => i64::from(*v) as u64,
                    Tag::Int(v) => i64::from(*v) as u64,
                    Tag::Long(v) => *v as u64,
                    Tag::Float(v) => (f32::from_bits(*v) as i64) as u64,
                    Tag::Double(v) => (f64::from_bits(*v) as i64) as u64,
                    _ => return None,
                })
            })
            .collect(),
        _ => None,
    }
}

impl BelowZeroRetrogen {
    /// Replace the legacy five-layer bedrock band in a resident proto-chunk.
    /// Local X/Z positions and native X-fastest traversal preserve write order.
    pub fn replace_old_bedrock<B: crate::worldgen::terrain::TerrainBlockStates>(
        chunk: &mut crate::worldgen::terrain::TerrainChunk<'_, B>,
    ) -> Result<(), crate::worldgen::terrain::TerrainError> {
        use crate::worldgen::terrain::TerrainError;
        // Intersect the legacy band with this chunk's storage bounds: a
        // chunk that does not span y 0..5 has nothing to replace and must
        // not fail on registry entries it never needs.
        let start = chunk.min_y().max(0);
        let end = chunk.min_y().saturating_add(chunk.height()).min(5);
        if start >= end {
            return Ok(());
        }
        // The registry gives every registered block name a default state,
        // so no bedrock default means no bedrock state exists to replace:
        // the transform is a no-op, not a failure on an entry it never
        // needs (the same rule the band intersection above applies).
        let Some(bedrock) = chunk.registry().default_state("minecraft:bedrock") else {
            return Ok(());
        };
        // Resolved on first use: no bedrock in the band, no deepslate needed.
        let mut deepslate = None;
        // `same_block` resolves both states in the registry and compares
        // their names, yet the band is long runs of one state (the solid
        // bedrock floor, then mostly stone): cache the last checked state
        // so a run costs one id comparison per cell. The exact default
        // state also short-circuits the name comparison when a run breaks;
        // a non-default bedrock variant still goes through `same_block`,
        // so which cells are replaced is unchanged.
        let mut last_checked = None;
        for z in 0..16 {
            for y in start..end {
                for x in 0..16 {
                    let cell = chunk.block(x, y, z);
                    let is_bedrock = match last_checked {
                        Some((checked, result)) if checked == cell => result,
                        _ => {
                            let result = cell == bedrock || chunk.same_block(cell, bedrock);
                            last_checked = Some((cell, result));
                            result
                        }
                    };
                    if is_bedrock {
                        let deepslate = match deepslate {
                            Some(state) => state,
                            None => {
                                let state = chunk
                                    .registry()
                                    .default_state("minecraft:deepslate")
                                    .ok_or(TerrainError::InvalidState)?;
                                deepslate = Some(state);
                                state
                            }
                        };
                        chunk.set_block_worldgen(x, y, z, deepslate)?;
                    }
                }
            }
        }
        Ok(())
    }
    /// Clear marked columns through the below-zero portion of the supplied
    /// chunk's storage. The y=0 cap is a property of this mask, not of
    /// whatever upgrade metadata happens to be installed on the chunk:
    /// applying the mask before installing it (or after completion cleared
    /// it) must never clear the retained old terrain at or above y=0, which
    /// the chunk's full generation height would otherwise span. The lower
    /// bound is the storage minimum itself, not vanilla's -64 and not the
    /// installed-upgrade generation height (fixed at -64): a chunk stored
    /// from below -64 still has below-zero columns to clear there, whether
    /// or not this metadata is currently installed on it.
    pub fn apply_bedrock_mask<B: crate::worldgen::terrain::TerrainBlockStates>(
        &self,
        chunk: &mut crate::worldgen::terrain::TerrainChunk<'_, B>,
    ) -> Result<(), crate::worldgen::terrain::TerrainError> {
        use crate::worldgen::terrain::TerrainError;
        if !self.has_bedrock_holes() {
            return Ok(());
        }
        // Storage bounds, not `height_for_generation`: that returns the
        // fixed (-64, 64) while upgrade metadata is installed, which would
        // leave masked columns below -64 uncleared in a chunk stored from
        // lower down. i64 arithmetic: a degenerate height must yield an
        // empty band, never wrap into clearing the whole column.
        let start = i64::from(chunk.min_y());
        let end = (i64::from(chunk.min_y()) + i64::from(chunk.height())).min(0);
        if start >= end {
            return Ok(());
        }
        // Resolved on first use, like deepslate in `replace_old_bedrock`:
        // preserved BitSet words past the 16x16 footprint make
        // `has_bedrock_holes` true while masking no column, and that state
        // must not fail on an air entry the transform never needs.
        let mut air = None;
        for x in 0..16 {
            for z in 0..16 {
                if self.has_bedrock_hole(x, z) {
                    let air = match air {
                        Some(state) => state,
                        None => {
                            let state = chunk
                                .registry()
                                .default_state("minecraft:air")
                                .ok_or(TerrainError::MissingAir)?;
                            air = Some(state);
                            state
                        }
                    };
                    // Column path: the heightmap bounds are read once per
                    // masked column, so clearing the (up to) 64 below-zero
                    // cells skips the per-cell heightmap update the general
                    // path runs for every write at or below a map's bound.
                    // `None` (a stage map not yet primed) keeps the first
                    // write on the general path, which primes the missing
                    // maps exactly as before; a stored air-family variant
                    // is still overwritten, as the column path's uniform-air
                    // shortcut checks the stored state, not just the count.
                    let mut bounds = chunk.worldgen_column_bounds(x, z);
                    for y in start..end {
                        chunk.set_block_worldgen_column(x, y as i32, z, air, &mut bounds)?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// The native decoration decision is captured when the resolver is created.
/// Removing upgrade metadata afterwards does not unwrap an existing resolver.
/// Candidate sampling runs before deciding whether to read an old column biome.
pub struct RetrogenBiomeResolver<F> {
    upgrading: bool,
    resolve: F,
}
impl<F> RetrogenBiomeResolver<F> {
    pub fn new<T, E>(upgrading: bool, resolve: F) -> Self
    where
        F: FnMut([i32; 3]) -> Result<T, E>,
    {
        Self { upgrading, resolve }
    }
    pub fn sample<T, E>(
        &mut self,
        quart: [i32; 3],
        biome_key: impl FnOnce(&T) -> Option<&str>,
        old_biome: impl FnOnce([i32; 3]) -> Result<T, E>,
    ) -> Result<T, E>
    where
        F: FnMut([i32; 3]) -> Result<T, E>,
    {
        let candidate = (self.resolve)(quart)?;
        if !self.upgrading || biome_key(&candidate).is_some_and(is_cave_biome_key) {
            Ok(candidate)
        } else {
            old_biome([quart[0], 0, quart[2]])
        }
    }
}

/// Horizon keys are namespaced; Bedrock biome tables commonly use the bare
/// path. A foreign namespace is a different biome and must not be guessed
/// into the vanilla cave set.
fn is_cave_biome_key(key: &str) -> bool {
    let path = match key.split_once(':') {
        Some(("minecraft", path)) => path,
        Some(_) => return false,
        None => key,
    };
    matches!(path, "lush_caves" | "dripstone_caves" | "deep_dark")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heightmap::HeightmapState,
        registry::{BlockRegistry, BlockStateId},
        worldgen::terrain::{PreLightChunkStage, TerrainBlockStates, TerrainChunk},
    };
    use horizon_core::position::ChunkPos;

    #[test]
    fn metadata_round_trips_through_chunk_root_and_mask_columns() {
        let retrogen = BelowZeroRetrogen::from_missing_columns(
            ChunkStatus::Full,
            [(0, 0), (15, 15), (16, -1)],
        )
        .unwrap();
        assert!(retrogen.has_bedrock_hole(0, 0));
        assert!(retrogen.has_bedrock_hole(15, 15));
        // Wrapped local coordinates address the same column as (0, 15).
        assert!(retrogen.has_bedrock_hole(16, -1));
        assert!(!retrogen.has_bedrock_hole(1, 0));
        assert_eq!(retrogen.missing_bedrock_words().len(), 4);

        let mut root = Tag::compound([("Status", Tag::String("minecraft:empty".into()))]);
        retrogen.write_chunk_nbt(&mut root).unwrap();
        assert_eq!(
            BelowZeroRetrogen::from_chunk_nbt(&root).unwrap(),
            Some(retrogen.clone())
        );
        assert!(BelowZeroRetrogen::remove_chunk_nbt(&mut root)
            .unwrap()
            .is_some());
        assert_eq!(BelowZeroRetrogen::from_chunk_nbt(&root).unwrap(), None);
        assert!(BelowZeroRetrogen::from_chunk_nbt(&Tag::Int(1)).is_err());
    }

    #[test]
    fn metadata_rejects_empty_target_and_tolerates_invalid_mask_stream() {
        assert!(BelowZeroRetrogen::new(ChunkStatus::Empty, Vec::new()).is_err());
        let tag = Tag::compound([
            ("target_status", Tag::String("terrain".into())),
            ("missing_bedrock", Tag::String("not-a-stream".into())),
        ]);
        let retrogen = BelowZeroRetrogen::from_nbt(&tag).unwrap();
        assert_eq!(retrogen.target_status(), ChunkStatus::Terrain);
        assert!(!retrogen.has_bedrock_holes());
        assert!(retrogen.to_nbt().get("missing_bedrock").is_none());

        // Words past the fourth address no 16x16 column, but Horizon's/
        // vanilla's `BitSet` retains them: a set bit beyond the footprint
        // still counts for `has_bedrock_holes` and must round-trip through
        // the persisted tag instead of being silently dropped.
        let retrogen =
            BelowZeroRetrogen::new(ChunkStatus::Full, vec![0, 0, 0, 0, u64::MAX]).unwrap();
        assert!(retrogen.has_bedrock_holes());
        assert_eq!(retrogen.missing_bedrock_words(), &[0, 0, 0, 0, u64::MAX]);
        assert!(!retrogen.has_bedrock_hole(0, 0));
        assert!(!retrogen.has_bedrock_hole(15, 15));
        assert_eq!(
            BelowZeroRetrogen::from_nbt(&retrogen.to_nbt()).unwrap(),
            retrogen
        );
        let tag = Tag::compound([
            ("target_status", Tag::String("minecraft:full".into())),
            ("missing_bedrock", Tag::LongArray(vec![1, 0, 0, 0, -1])),
        ]);
        let retrogen = BelowZeroRetrogen::from_nbt(&tag).unwrap();
        assert_eq!(retrogen.missing_bedrock_words(), &[1, 0, 0, 0, u64::MAX]);
        assert!(retrogen.has_bedrock_hole(0, 0));

        // The copied native stream reader sign-extends narrower integers.
        let tag = Tag::compound([
            ("target_status", Tag::String("minecraft:full".into())),
            ("missing_bedrock", Tag::IntArray(vec![-1])),
        ]);
        let retrogen = BelowZeroRetrogen::from_nbt(&tag).unwrap();
        assert_eq!(retrogen.missing_bedrock_words(), &[u64::MAX]);
    }

    #[test]
    fn biome_resolver_accepts_bedrock_bare_cave_keys_and_samples_candidate_first() {
        for key in ["lush_caves", "minecraft:dripstone_caves", "deep_dark"] {
            let mut resolver = RetrogenBiomeResolver::new(true, |_| Ok::<_, ()>(key));
            let sampled = resolver
                .sample([4, -8, -8], |candidate| Some(*candidate), |_| Ok("old"))
                .unwrap();
            assert_eq!(sampled, key);
        }

        // A non-cave candidate (or a foreign namespace) retains the old
        // biome at quart Y 0, exactly where Horizon reads it.
        for key in ["plains", "example:lush_caves"] {
            let mut resolver = RetrogenBiomeResolver::new(true, |_| Ok::<_, ()>(key));
            let sampled = resolver
                .sample(
                    [4, -8, -8],
                    |candidate| Some(*candidate),
                    |old| {
                        assert_eq!(old, [4, 0, -8]);
                        Ok("old")
                    },
                )
                .unwrap();
            assert_eq!(sampled, "old");
        }

        // Candidate sampling happens even when its error means the old
        // biome is never consulted.
        let mut resolver = RetrogenBiomeResolver::new(true, |_| Err::<&str, _>("sample failed"));
        assert_eq!(
            resolver.sample([0, 0, 0], |candidate| Some(*candidate), |_| Ok("old")),
            Err("sample failed")
        );
    }

    #[derive(Clone, Copy)]
    struct State(u32);
    impl HeightmapState for State {
        fn is_air(self) -> bool {
            self.0 < 2
        }
        fn is_air_block(self) -> bool {
            self.0 == 0
        }
        fn has_fluid(self) -> bool {
            false
        }
        fn blocks_motion_in_heightmap(self) -> bool {
            self.0 >= 2
        }
        fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
            self.0 >= 2
        }
    }
    struct Properties;
    impl TerrainBlockStates for Properties {
        type State = State;
        fn heightmap_state(&self, id: BlockStateId) -> Self::State {
            State(id.0)
        }
    }

    fn test_registry() -> BlockRegistry {
        test_registry_with(&[
            "minecraft:air",
            "minecraft:void_air",
            "minecraft:stone",
            "minecraft:bedrock",
            "minecraft:deepslate",
        ])
    }

    fn test_registry_with(names: &[&str]) -> BlockRegistry {
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(
                    names
                        .iter()
                        .map(|name| Tag::compound([("id", Tag::String((*name).into()))]))
                        .collect(),
                ),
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
        .unwrap()
    }

    #[test]
    fn resident_transforms_replace_old_band_and_clear_only_masked_below_zero_columns() {
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let bedrock = registry.default_state("minecraft:bedrock").unwrap();
        let deepslate = registry.default_state("minecraft:deepslate").unwrap();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), -64, 384, &registry, Properties).unwrap();

        for y in [-1, 0, 4, 5] {
            chunk.set_block_raw(1, y, 2, bedrock).unwrap();
        }
        chunk.set_block_raw(1, 2, 2, stone).unwrap();
        BelowZeroRetrogen::replace_old_bedrock(&mut chunk).unwrap();
        assert_eq!(chunk.block(1, -1, 2), bedrock);
        assert_eq!(chunk.block(1, 0, 2), deepslate);
        assert_eq!(chunk.block(1, 2, 2), stone);
        assert_eq!(chunk.block(1, 4, 2), deepslate);
        assert_eq!(chunk.block(1, 5, 2), bedrock);

        let retrogen =
            BelowZeroRetrogen::from_missing_columns(ChunkStatus::Terrain, [(1, 2)]).unwrap();
        chunk.set_below_zero_retrogen(Some(retrogen.clone()));
        for (x, y, z) in [(1, -64, 2), (1, -1, 2), (1, 0, 2), (2, -64, 2)] {
            chunk.set_block_raw(x, y, z, stone).unwrap();
        }
        retrogen.apply_bedrock_mask(&mut chunk).unwrap();
        assert_eq!(chunk.block(1, -64, 2), air);
        assert_eq!(chunk.block(1, -1, 2), air);
        // The installed upgrade generation height is -64..0; retained
        // terrain at and above zero is not cleared by the mask.
        assert_eq!(chunk.block(1, 0, 2), stone);
        assert_eq!(chunk.block(2, -64, 2), stone);

        // Regression: applying the mask while no upgrade metadata is
        // installed (before installation, or after completion cleared it)
        // must still clear only the below-zero band. The chunk's full
        // generation height spans the retained old terrain, so deriving
        // the band from installed state wiped the column up to build height.
        chunk.set_below_zero_retrogen(None);
        for y in [-1, 0, 319] {
            chunk.set_block_raw(1, y, 2, stone).unwrap();
        }
        retrogen.apply_bedrock_mask(&mut chunk).unwrap();
        assert_eq!(chunk.block(1, -1, 2), air);
        assert_eq!(chunk.block(1, 0, 2), stone);
        assert_eq!(chunk.block(1, 319, 2), stone);
    }

    #[test]
    fn apply_bedrock_mask_clears_below_zero_generation_below_vanilla_minimum() {
        // Generation starting below vanilla's -64 minimum: the masked
        // column must clear through the whole below-zero generation band,
        // not stop at -64 and leave stale blocks underneath it, while
        // retained terrain at y=0 and unmasked columns stay untouched.
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), -128, 192, &registry, Properties).unwrap();
        let retrogen =
            BelowZeroRetrogen::from_missing_columns(ChunkStatus::Terrain, [(1, 2)]).unwrap();
        // Installed metadata is the real upgrade path: its generation
        // height is fixed at -64, but the mask must still clear the whole
        // below-zero storage band underneath it.
        chunk.set_below_zero_retrogen(Some(retrogen.clone()));
        for (x, y, z) in [(1, -128, 2), (1, -65, 2), (1, -1, 2), (1, 0, 2), (2, -65, 2)] {
            chunk.set_block_raw(x, y, z, stone).unwrap();
        }
        retrogen.apply_bedrock_mask(&mut chunk).unwrap();
        assert_eq!(chunk.block(1, -128, 2), air);
        assert_eq!(chunk.block(1, -65, 2), air);
        assert_eq!(chunk.block(1, -1, 2), air);
        assert_eq!(chunk.block(1, 0, 2), stone);
        assert_eq!(chunk.block(2, -65, 2), stone);

        // The same band clears when the metadata is not installed.
        chunk.set_below_zero_retrogen(None);
        chunk.set_block_raw(1, -65, 2, stone).unwrap();
        retrogen.apply_bedrock_mask(&mut chunk).unwrap();
        assert_eq!(chunk.block(1, -65, 2), air);
        assert_eq!(chunk.block(1, 0, 2), stone);
    }

    #[test]
    fn replace_old_bedrock_is_noop_without_bedrock_in_registry() {
        // No bedrock default means no bedrock state exists (the registry
        // defaults every registered name), so a band intersecting storage
        // must not fail on an entry the transform never needs.
        let registry = test_registry_with(&[
            "minecraft:air",
            "minecraft:void_air",
            "minecraft:stone",
            "minecraft:deepslate",
        ]);
        let stone = registry.default_state("minecraft:stone").unwrap();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), -64, 384, &registry, Properties).unwrap();
        chunk.set_block_raw(1, 0, 2, stone).unwrap();
        BelowZeroRetrogen::replace_old_bedrock(&mut chunk).unwrap();
        assert_eq!(chunk.block(1, 0, 2), stone);
    }

    #[test]
    fn replace_old_bedrock_replaces_non_default_bedrock_variant() {
        // The exact-default fast path must not narrow replacement to the
        // default state alone: a bedrock state carrying different
        // properties is the same block and is replaced too, while the
        // variant above the legacy band and other blocks stay untouched.
        let state = |name: &str, variant: Option<&str>| {
            let mut fields = vec![("id", Tag::String(name.into()))];
            if let Some(variant) = variant {
                fields.push((
                    "properties",
                    Tag::compound([("variant", Tag::String(variant.into()))]),
                ));
            }
            Tag::compound(fields)
        };
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    state("minecraft:air", None),
                    state("minecraft:void_air", None),
                    state("minecraft:stone", None),
                    state("minecraft:bedrock", Some("a")),
                    state("minecraft:bedrock", Some("b")),
                    state("minecraft:deepslate", None),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:void_air", Tag::Int(1)),
                    ("minecraft:stone", Tag::Int(2)),
                    ("minecraft:bedrock", Tag::Int(3)),
                    ("minecraft:deepslate", Tag::Int(5)),
                ]),
            ),
        ]))
        .unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let bedrock = registry.default_state("minecraft:bedrock").unwrap();
        let variant = BlockStateId(4);
        assert_ne!(variant, bedrock);
        let deepslate = registry.default_state("minecraft:deepslate").unwrap();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), -64, 384, &registry, Properties).unwrap();
        // Adjacent default/variant/stone cells also break the run cache
        // between every check, and the repeated variant after the stone
        // must be rechecked rather than reuse the stone result.
        for (x, y, state) in [
            (1, 0, bedrock),
            (2, 0, variant),
            (3, 0, stone),
            (4, 0, variant),
            (2, 5, variant),
        ] {
            chunk.set_block_raw(x, y, 2, state).unwrap();
        }
        BelowZeroRetrogen::replace_old_bedrock(&mut chunk).unwrap();
        assert_eq!(chunk.block(1, 0, 2), deepslate);
        assert_eq!(chunk.block(2, 0, 2), deepslate);
        assert_eq!(chunk.block(3, 0, 2), stone);
        assert_eq!(chunk.block(4, 0, 2), deepslate);
        assert_eq!(chunk.block(2, 5, 2), variant);
    }

    #[test]
    fn apply_bedrock_mask_with_only_beyond_footprint_holes_clears_nothing() {
        // Preserved words past the 16x16 footprint make `has_bedrock_holes`
        // true while masking no column: applying such a mask is a no-op
        // (and resolves air only if a real column is ever masked).
        let registry = test_registry();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), -64, 384, &registry, Properties).unwrap();
        chunk.set_block_raw(1, -1, 2, stone).unwrap();
        let retrogen =
            BelowZeroRetrogen::new(ChunkStatus::Full, vec![0, 0, 0, 0, u64::MAX]).unwrap();
        assert!(retrogen.has_bedrock_holes());
        retrogen.apply_bedrock_mask(&mut chunk).unwrap();
        assert_eq!(chunk.block(1, -1, 2), stone);
    }

    #[test]
    fn apply_bedrock_mask_column_writes_prime_and_update_stage_heightmaps() {
        // Regression for the column-write fast path: taking the heightmap
        // bounds once per masked column must preserve the general path's
        // observable behavior — missing stage maps are primed by the first
        // write, cleared columns drop to the storage minimum, retained
        // terrain at y=0 keeps its height, and a stored air-family variant
        // in a masked column is overwritten with plain air rather than
        // surviving under the uniform-air shortcut.
        let registry = test_registry();
        let air = registry.default_state("minecraft:air").unwrap();
        let void_air = registry.default_state("minecraft:void_air").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), -64, 384, &registry, Properties).unwrap();
        chunk.set_generation_stage(PreLightChunkStage::Terrain);
        for &kind in PreLightChunkStage::Terrain.heightmaps() {
            assert!(chunk.heightmap(kind).is_none());
        }
        // (1, 2) keeps retained stone at y=0; (3, 2) is below-zero only,
        // with a stored void-air cell the mask must overwrite.
        for (x, y, z, state) in [
            (1, -10, 2, stone),
            (1, -1, 2, stone),
            (1, 0, 2, stone),
            (3, -5, 2, stone),
            (3, -20, 2, void_air),
        ] {
            chunk.set_block_raw(x, y, z, state).unwrap();
        }
        let retrogen =
            BelowZeroRetrogen::from_missing_columns(ChunkStatus::Terrain, [(1, 2), (3, 2)])
                .unwrap();
        retrogen.apply_bedrock_mask(&mut chunk).unwrap();
        assert_eq!(chunk.block(1, -1, 2), air);
        assert_eq!(chunk.block(1, 0, 2), stone);
        assert_eq!(chunk.block(3, -5, 2), air);
        // Expose the section holding the overwritten variant: it must read
        // back as the air that was written, not the stored void air.
        chunk.set_block_raw(4, -20, 2, stone).unwrap();
        assert_eq!(chunk.block(3, -20, 2), air);
        for &kind in PreLightChunkStage::Terrain.heightmaps() {
            let map = chunk.heightmap(kind).expect("stage heightmap primed");
            assert_eq!(map.first_available(1, 2).unwrap(), 1, "kind {kind:?}");
            assert_eq!(map.first_available(3, 2).unwrap(), -64, "kind {kind:?}");
        }

        // Second application takes the bounds-present path from the first
        // cell: re-placed below-zero stone clears and the maps follow.
        chunk.set_block_raw(1, -2, 2, stone).unwrap();
        chunk.set_block_raw(3, -3, 2, stone).unwrap();
        retrogen.apply_bedrock_mask(&mut chunk).unwrap();
        assert_eq!(chunk.block(1, -2, 2), air);
        assert_eq!(chunk.block(3, -3, 2), air);
        for &kind in PreLightChunkStage::Terrain.heightmaps() {
            let map = chunk.heightmap(kind).expect("stage heightmap kept");
            assert_eq!(map.first_available(1, 2).unwrap(), 1, "kind {kind:?}");
            assert_eq!(map.first_available(3, 2).unwrap(), -64, "kind {kind:?}");
        }
    }
}
