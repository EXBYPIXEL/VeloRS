//! Pinned generation-status identities and ordering. A status describes progress;
//! assigning one does not execute its generation task or implement lighting.
//!
//! Live production consumers: `PreLightChunkStage::status`/`name`/`heightmaps`
//! and `TerrainChunk::set_generation_stage` (`is_or_after`) in
//! `worldgen::terrain`, the `Biomes` gates in `worldgen::feature_region` and
//! `worldgen::generator_decoration`, `Terrain.heightmaps()` priming in
//! `worldgen::generator`, and retrogen target `from_nbt`/`to_nbt` in
//! `retrogen`. Honest limits: no producer assigns `InitializeLight`..=`Full`
//! yet (`PreLightChunkStage` stops at `Features`), and no saved-chunk loader
//! installs retrogen metadata, so those paths are wired in code, not proven
//! end-to-end. Members with no caller outside this file are private or
//! `#[cfg(test)]` rather than dead `pub` surface.
use std::{cmp::Ordering, io};
use {
    crate::{compression::invalid, heightmap::HeightmapType},
    horizon_core::{identifier::Identifier, nbt::Tag},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ChunkStatus {
    // Discriminants are Horizon's registration index and are load-bearing:
    // `index`/`is_or_after`, the derived ordering, and
    // `PreLightChunkStage::status` indexing `ALL` by stage discriminant all
    // assume these exact values. Pinning them makes inserting or reordering
    // a variant a compile error (duplicate discriminant) or a test failure
    // instead of silently renumbering every later status.
    #[default]
    Empty = 0,
    StructureStarts = 1,
    StructureReferences = 2,
    Biomes = 3,
    Terrain = 4,
    Features = 5,
    InitializeLight = 6,
    Light = 7,
    Spawn = 8,
    Full = 9,
}
// Ordering is the registration index, single-owned by `index` below:
// Horizon's `isOrAfter` is an integer comparison on that index, and the
// biome gates compare statuses with `<`/`max`. A derived `Ord` would
// instead follow variant declaration order, so reordering the variants
// (keeping their pinned discriminants) would silently make `<` disagree
// with `is_or_after` and with `ALL` indexing.
impl PartialOrd for ChunkStatus {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ChunkStatus {
    fn cmp(&self, other: &Self) -> Ordering {
        self.index().cmp(&other.index())
    }
}
impl ChunkStatus {
    /// Horizon's structure-search radius; no live caller yet.
    #[cfg(test)]
    pub const MAX_STRUCTURE_DISTANCE: i32 = 8;
    /// Horizon's per-status generation range (`ChunkStatus.getRange`):
    /// how many chunks around the target must already hold the parent
    /// status before this status's task may run. Copied per status,
    /// not derived from ordering — only `StructureReferences` (the
    /// structure search, `MAX_STRUCTURE_DISTANCE`), `Features`
    /// (decoration spills into neighbours) and `Light` (light
    /// propagation) look past the target chunk, and `Empty`'s `-1`
    /// marks it as having no parent task to depend on. No scheduler
    /// consumes this yet, so it stays `#[cfg(test)]` like `parent`
    /// rather than dead `pub` surface; the integrator's generation
    /// scheduler is the caller that promotes it.
    #[cfg(test)]
    pub const fn range(self) -> i32 {
        match self {
            Self::Empty => -1,
            Self::StructureStarts | Self::Biomes | Self::Terrain | Self::InitializeLight => 0,
            Self::StructureReferences => Self::MAX_STRUCTURE_DISTANCE,
            Self::Features | Self::Light => 1,
            Self::Spawn | Self::Full => 0,
        }
    }
    const FINAL_HEIGHTMAPS: [HeightmapType; 4] = [
        HeightmapType::WorldSurface,
        HeightmapType::OceanFloor,
        HeightmapType::MotionBlocking,
        HeightmapType::MotionBlockingNoLeaves,
    ];
    pub const ALL: [Self; 10] = [
        Self::Empty,
        Self::StructureStarts,
        Self::StructureReferences,
        Self::Biomes,
        Self::Terrain,
        Self::Features,
        Self::InitializeLight,
        Self::Light,
        Self::Spawn,
        Self::Full,
    ];
    const fn index(self) -> usize {
        self as usize
    }
    /// Horizon's parent link: `Empty`'s parent is null, so the chain
    /// terminates there. Returning `Empty` as its own parent would make
    /// a parent walk from any status loop forever at `Empty` (and read
    /// as `Empty` depending on itself) once a caller wires this up.
    #[cfg(test)]
    pub const fn parent(self) -> Option<Self> {
        match self.index() {
            0 => None,
            index => Some(Self::ALL[index - 1]),
        }
    }
    pub const fn name(self) -> &'static str {
        match self {
            Self::Empty => "minecraft:empty",
            Self::StructureStarts => "minecraft:structure_starts",
            Self::StructureReferences => "minecraft:structure_references",
            Self::Biomes => "minecraft:biomes",
            Self::Terrain => "minecraft:terrain",
            Self::Features => "minecraft:features",
            Self::InitializeLight => "minecraft:initialize_light",
            Self::Light => "minecraft:light",
            Self::Spawn => "minecraft:spawn",
            Self::Full => "minecraft:full",
        }
    }
    /// Horizon's `Identifier.parse` split and validation, delegated to
    /// the single canonical owner in `horizon_core::identifier` instead
    /// of a local charset copy: a missing or empty namespace defaults to
    /// `minecraft`, the lone `..` namespace is refused (so `..:full`
    /// throws rather than reading as a well-formed unregistered name),
    /// a trailing `:` is refused, and the empty string is the
    /// well-formed `minecraft:` (empty path), merely unregistered.
    /// `None` is a malformed identifier, which Horizon throws on —
    /// distinct from a well-formed identifier that simply is not a
    /// registered status, and the two must not be conflated: only the
    /// latter gets `by_name`'s `Empty` fallback.
    fn identifier(name: &str) -> Option<(&str, &str)> {
        Identifier::borrowed_parse_parts(name)
    }
    /// Registry-codec lookup: unknown or invalid identifiers are errors.
    fn parse(name: &str) -> io::Result<Self> {
        let (namespace, path) = Self::identifier(name)
            .ok_or_else(|| invalid("invalid chunk status identifier"))?;
        if namespace != "minecraft" {
            return Err(invalid("unknown chunk status namespace"));
        }
        // Direct path dispatch instead of scanning `ALL` and
        // re-stripping the `minecraft:` prefix from every candidate's
        // `name()` until one matches (the last status paid ten of
        // those, an unknown name all ten before erroring). The arms
        // restate `name()`'s paths, so the roundtrip test below —
        // `parse` of both the full name and the bare path for every
        // status in `ALL` — is what pins the two spellings together:
        // renaming a status in only one place fails there instead of
        // silently making the saved name unparseable.
        match path {
            "empty" => Ok(Self::Empty),
            "structure_starts" => Ok(Self::StructureStarts),
            "structure_references" => Ok(Self::StructureReferences),
            "biomes" => Ok(Self::Biomes),
            "terrain" => Ok(Self::Terrain),
            "features" => Ok(Self::Features),
            "initialize_light" => Ok(Self::InitializeLight),
            "light" => Ok(Self::Light),
            "spawn" => Ok(Self::Spawn),
            "full" => Ok(Self::Full),
            _ => Err(invalid("unknown chunk status")),
        }
    }
    /// Direct native `byName` lookup: `Identifier.parse` throws on a
    /// malformed identifier before the registry is consulted, so only a
    /// well-formed but unregistered name falls back to `Empty`.
    ///
    /// # Panics
    /// On a malformed identifier, mirroring Horizon's
    /// `IdentifierException`; silently returning `Empty` there would
    /// alias corrupt saved data to a real status.
    #[cfg(test)]
    pub fn by_name(name: &str) -> Self {
        assert!(
            Self::identifier(name).is_some(),
            "invalid chunk status identifier: {name:?}"
        );
        Self::parse(name).unwrap_or_default()
    }
    /// Statuses whose canonical `name()` is `len` UTF-16 units long
    /// (names are ASCII, so byte length is unit length). Only the
    /// three 15-unit and two 26-unit statuses share a length; every
    /// other length names at most one status. This grouping is a
    /// dispatch hint for `from_nbt`, never an authority: the exact
    /// unit comparison there plus the allocating parse fallback mean
    /// a stale grouping (a renamed status landing in the wrong arm)
    /// can only lose the fast path, never alias one status to
    /// another — and the coverage test below pins the grouping to
    /// `name()` so it cannot go stale silently.
    const fn canonical_candidates(len: usize) -> &'static [Self] {
        match len {
            14 => &[Self::Full],
            15 => &[Self::Empty, Self::Light, Self::Spawn],
            16 => &[Self::Biomes],
            17 => &[Self::Terrain],
            18 => &[Self::Features],
            26 => &[Self::StructureStarts, Self::InitializeLight],
            30 => &[Self::StructureReferences],
            _ => &[],
        }
    }
    pub fn from_nbt(tag: &Tag) -> io::Result<Self> {
        let Tag::String(name) = tag else {
            return Err(invalid("chunk status is not a string"));
        };
        // `to_nbt` writes exactly `name()`, and that canonical form is
        // what a saved retrogen target carries, so match its UTF-16
        // units directly instead of allocating a `String` and
        // re-validating the identifier on every read. Dispatching on
        // unit length first means a unique-length status compares
        // against its one candidate instead of scanning `ALL` and
        // calling `name()` on every earlier status (`Full`, the last
        // entry, paid nine of those); `name()` stays the single owner
        // of the spellings, no second table. The shared ten-unit
        // prefix is compared once, directly between the input and
        // the candidate, and only after a candidate suffix matches
        // (below): not once per same-length candidate (the 15-unit
        // arm paid it three times), not before a near miss whose
        // suffix already differs is rejected on that suffix, and
        // not twice against a `minecraft:` literal (candidate
        // prefix, then input prefix — twenty compares where the
        // direct input-versus-candidate compare needs ten, and the
        // direct compare is the exact-match condition either way).
        // Each candidate's path suffix compares unit-to-byte
        // instead of driving `encode_utf16`'s UTF-8 decode per
        // candidate: canonical names are ASCII, and the
        // byte-length equality guard keeps the zip exact (never a
        // truncated prefix match) even if a name stops being ASCII —
        // such a name then simply misses the fast path. The suffix
        // is compared before the prefix, so a same-length
        // candidate whose first path unit already differs (`spawn`
        // against `empty`/`light`) is rejected on that unit
        // instead of first scanning a ten-unit prefix; only a
        // suffix match pays the prefix compare, which is still
        // required so a wrong-prefix input can never alias to the
        // suffix's status, nor a `minecraft:` input to a status
        // whose canonical name was renamed to another namespace.
        // A canonical hit compares each unit exactly once, just
        // in suffix-first order.
        // Anything non-canonical (bare `full`, `:full`, a bare name whose
        // length collides with a canonical length such as
        // `initialize_light`, unknown, malformed, lone surrogate)
        // falls through to the allocating parse below, preserving its
        // exact accept/error behaviour.
        // An empty candidate slice finds nothing and falls through
        // to the parse below, so no separate emptiness guard.
        if let Some(status) = Self::canonical_candidates(name.0.len())
            .iter()
            .copied()
            .find(|status| {
                let canonical = status.name().as_bytes();
                // The length guard runs first, so every slice below
                // is in bounds (a candidate exists only at a
                // canonical length, at least 14, and the guard makes
                // `canonical` that same length); suffix before
                // prefix, per the comment above. Suffix and prefix
                // together cover every unit, so a hit is an exact
                // canonical match; a prefix mismatch finds no
                // candidate and falls through to the parse below,
                // preserving its error.
                canonical.len() == name.0.len()
                    && name.0[10..]
                        .iter()
                        .zip(&canonical[10..])
                        .all(|(&unit, &byte)| unit == u16::from(byte))
                    && name.0[..10]
                        .iter()
                        .zip(&canonical[..10])
                        .all(|(&unit, &byte)| unit == u16::from(byte))
            })
        {
            return Ok(status);
        }
        Self::parse(
            &name
                .to_string()
                .map_err(|error| invalid(error.to_string()))?,
        )
    }
    pub fn to_nbt(self) -> Tag {
        Tag::String(self.name().into())
    }
    #[cfg(test)]
    pub const fn is_level_chunk(self) -> bool {
        matches!(self, Self::Full)
    }
    /// Horizon's `ChunkStatus.isOrAfter`: this status has reached `other`
    /// in generation order. The single owner for reach comparisons, so
    /// callers (retrogen-target clearing in `TerrainChunk::set_generation_stage`)
    /// do not restate the ordering threshold.
    pub const fn is_or_after(self, other: Self) -> bool {
        self.index() >= other.index()
    }
    /// Heightmap set carried by the pre-terrain statuses (`ChunkStatus`'s
    /// worldgen heightmap set in Horizon); writes at those statuses update
    /// exactly these maps.
    const WORLDGEN_HEIGHTMAPS: [HeightmapType; 2] = [
        HeightmapType::WorldSurfaceWg,
        HeightmapType::OceanFloorWg,
    ];
    /// The heightmap set each status carries in Horizon, copied per status
    /// rather than derived from ordering: `Empty` through `Biomes` update
    /// the worldgen maps, `Terrain` onward the final maps. Bedrock has no
    /// wire/persistence counterpart for the status itself, so this set —
    /// consumed by `TerrainChunk::set_block_worldgen` — is its output.
    pub const fn heightmaps(self) -> &'static [HeightmapType] {
        match self {
            Self::Empty | Self::StructureStarts | Self::StructureReferences | Self::Biomes => {
                &Self::WORLDGEN_HEIGHTMAPS
            }
            Self::Terrain
            | Self::Features
            | Self::InitializeLight
            | Self::Light
            | Self::Spawn
            | Self::Full => &Self::FINAL_HEIGHTMAPS,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering_parent_and_names_match_horizon() {
        // The live biome gates compare against `Biomes`; the terrain
        // stage table indexes `ALL` by discriminant.
        assert!(ChunkStatus::Empty < ChunkStatus::Biomes);
        assert!(ChunkStatus::Biomes < ChunkStatus::Terrain);
        assert!(ChunkStatus::Features < ChunkStatus::Full);
        // `Empty` has no parent (Horizon's null), so a parent walk
        // terminates instead of looping on `Empty` as its own parent.
        assert_eq!(ChunkStatus::Empty.parent(), None);
        assert_eq!(ChunkStatus::Full.parent(), Some(ChunkStatus::Spawn));
        let mut walked = Vec::new();
        let mut cursor = Some(ChunkStatus::Full);
        while let Some(status) = cursor {
            walked.push(status);
            cursor = status.parent();
        }
        assert_eq!(walked.len(), ChunkStatus::ALL.len());
        assert_eq!(walked.last(), Some(&ChunkStatus::Empty));
        // The whole chain, not just its ends: each status's discriminant is
        // its pinned Horizon index, ordering follows that index, and its
        // parent is the previous status. A reordered variant list would
        // keep the end checks above green while breaking this.
        for index in 1..ChunkStatus::ALL.len() {
            let (previous, status) = (ChunkStatus::ALL[index - 1], ChunkStatus::ALL[index]);
            assert!(previous < status, "{previous:?} < {status:?}");
            assert_eq!(status.parent(), Some(previous), "{status:?}");
            assert_eq!(status as u8, index as u8, "{status:?}");
        }
        // Pin the persisted spellings literally: a roundtrip through
        // `name()` alone would still pass if a name were typo'd, while
        // saved retrogen targets (and datafix's literal rewrites to
        // `minecraft:terrain`/`minecraft:biomes`) would stop parsing.
        let expected_names = [
            "minecraft:empty",
            "minecraft:structure_starts",
            "minecraft:structure_references",
            "minecraft:biomes",
            "minecraft:terrain",
            "minecraft:features",
            "minecraft:initialize_light",
            "minecraft:light",
            "minecraft:spawn",
            "minecraft:full",
        ];
        for (index, status) in ChunkStatus::ALL.into_iter().enumerate() {
            assert_eq!(status.index(), index);
            assert_eq!(status.name(), expected_names[index], "{status:?}");
            assert_eq!(ChunkStatus::parse(status.name()).unwrap(), status);
            assert_eq!(
                ChunkStatus::parse(status.name().strip_prefix("minecraft:").unwrap()).unwrap(),
                status
            );
            assert_eq!(ChunkStatus::from_nbt(&status.to_nbt()).unwrap(), status);
        }
        assert!(ChunkStatus::Terrain.is_or_after(ChunkStatus::Terrain));
        assert!(ChunkStatus::Features.is_or_after(ChunkStatus::Terrain));
        assert!(!ChunkStatus::Biomes.is_or_after(ChunkStatus::Terrain));
        assert!(ChunkStatus::Full.is_level_chunk());
        assert!(!ChunkStatus::Spawn.is_level_chunk());
        assert_eq!(ChunkStatus::MAX_STRUCTURE_DISTANCE, 8);
    }

    #[test]
    fn generation_ranges_match_horizon() {
        // Pin every status's range literally: deriving it from the
        // ordering (or defaulting the unlisted statuses to 0 in a
        // catch-all) would still pass a spot check while letting
        // `Features`/`Light` lose their neighbour dependency or
        // `Empty` lose its no-parent `-1` — the scheduler that
        // promotes `range()` would then run those tasks before
        // their inputs exist.
        let expected = [-1, 0, 8, 0, 0, 1, 0, 1, 0, 0];
        for (index, status) in ChunkStatus::ALL.into_iter().enumerate() {
            assert_eq!(status.range(), expected[index], "{status:?}");
        }
        // The structure-search radius is the one named constant, not
        // a second literal that can drift from it.
        assert_eq!(
            ChunkStatus::StructureReferences.range(),
            ChunkStatus::MAX_STRUCTURE_DISTANCE
        );
        // Only `Empty` is parentless, and it is exactly the status
        // whose range is negative.
        for status in ChunkStatus::ALL {
            assert_eq!(status.range() < 0, status.parent().is_none(), "{status:?}");
        }
    }

    #[test]
    fn pre_light_stage_mapping_matches_status_identity() {
        // `PreLightChunkStage::status` indexes `ALL` by the stage's
        // discriminant, but that enum (in `worldgen::terrain`, outside
        // this file's ownership) pins no discriminants: inserting or
        // reordering a stage variant would silently shift every later
        // stage's status, name, and heightmap set — and with them the
        // biome gates and retrogen clearing that compare statuses.
        // Pin the live mapping literally so such an edit fails here.
        use crate::worldgen::terrain::PreLightChunkStage as Stage;
        let expected = [
            (Stage::Empty, ChunkStatus::Empty, "empty"),
            (
                Stage::StructureStarts,
                ChunkStatus::StructureStarts,
                "structure_starts",
            ),
            (
                Stage::StructureReferences,
                ChunkStatus::StructureReferences,
                "structure_references",
            ),
            (Stage::Biomes, ChunkStatus::Biomes, "biomes"),
            (Stage::Terrain, ChunkStatus::Terrain, "terrain"),
            (Stage::Features, ChunkStatus::Features, "features"),
        ];
        assert_eq!(Stage::ALL.len(), expected.len());
        for (stage, status, name) in expected {
            assert_eq!(stage as usize, status.index(), "{stage:?}");
            assert_eq!(stage.status(), status, "{stage:?}");
            assert_eq!(stage.name(), name, "{stage:?}");
            assert_eq!(stage.heightmaps(), status.heightmaps(), "{stage:?}");
        }
        // The stage table is exactly the pre-light prefix of `ALL`:
        // no stage may alias a lighting-or-later status.
        for (index, stage) in Stage::ALL.into_iter().enumerate() {
            assert_eq!(stage.status(), ChunkStatus::ALL[index], "{stage:?}");
            assert!(stage.status() < ChunkStatus::InitializeLight, "{stage:?}");
        }
    }

    #[test]
    fn heightmap_sets_switch_at_terrain() {
        // `TerrainChunk::set_block_worldgen` primes/updates exactly
        // these maps per stage, so the switch point is output-visible.
        // Pin the sets literally, not via the same constants
        // `heightmaps()` returns: comparing against
        // `FINAL_HEIGHTMAPS`/`WORLDGEN_HEIGHTMAPS` would still pass
        // if a map were dropped from or added to either set.
        let worldgen: &[HeightmapType] = &[
            HeightmapType::WorldSurfaceWg,
            HeightmapType::OceanFloorWg,
        ];
        let final_maps: &[HeightmapType] = &[
            HeightmapType::WorldSurface,
            HeightmapType::OceanFloor,
            HeightmapType::MotionBlocking,
            HeightmapType::MotionBlockingNoLeaves,
        ];
        for status in ChunkStatus::ALL {
            let expected = if status >= ChunkStatus::Terrain {
                final_maps
            } else {
                worldgen
            };
            assert_eq!(status.heightmaps(), expected, "{status:?}");
        }
    }

    #[test]
    fn unknown_names_fall_back_only_for_by_name() {
        assert_eq!(ChunkStatus::by_name("minecraft:nope"), ChunkStatus::Empty);
        assert_eq!(ChunkStatus::by_name("other:full"), ChunkStatus::Empty);
        assert!(ChunkStatus::parse("minecraft:nope").is_err());
        assert!(ChunkStatus::parse("other:full").is_err());
        // Empty namespace defaults to `minecraft`, as in Horizon's
        // identifier parsing; extra separators and case do not match.
        assert_eq!(ChunkStatus::parse(":full").unwrap(), ChunkStatus::Full);
        assert!(ChunkStatus::parse("minecraft:full:extra").is_err());
        assert!(ChunkStatus::parse("minecraft:FULL").is_err());
        assert!(ChunkStatus::parse("minecraft:").is_err());
        assert!(ChunkStatus::from_nbt(&Tag::Int(9)).is_err());
    }

    #[test]
    fn ordering_agrees_with_index_and_is_or_after_for_every_pair() {
        // The biome gates use `<`, retrogen clearing uses `is_or_after`,
        // and `highest_generated_status` uses `max`: all three must be
        // the one registration-index order, for every pair, not just
        // the consecutive chain.
        for left in ChunkStatus::ALL {
            for right in ChunkStatus::ALL {
                assert_eq!(
                    left.cmp(&right),
                    left.index().cmp(&right.index()),
                    "{left:?} vs {right:?}"
                );
                assert_eq!(
                    left.is_or_after(right),
                    left >= right,
                    "{left:?} vs {right:?}"
                );
                assert_eq!(
                    left.max(right),
                    if left.is_or_after(right) { left } else { right },
                    "{left:?} vs {right:?}"
                );
            }
        }
    }
    #[test]
    fn legacy_and_malformed_statuses_never_alias_a_current_status() {
        // Pre-merge statuses are rewritten by datafix (which also clears
        // the stale terrain/heightmaps); this registry must not alias
        // them itself, or a retrogen target read without datafix would
        // silently become `Terrain`/`Biomes` over un-cleared terrain.
        // Horizon's registry likewise has no such entries: the codec
        // path errors and `by_name` falls back to `Empty`.
        for legacy in ["minecraft:noise", "minecraft:surface", "minecraft:carvers"] {
            assert!(ChunkStatus::parse(legacy).is_err(), "{legacy}");
            assert_eq!(ChunkStatus::by_name(legacy), ChunkStatus::Empty, "{legacy}");
            assert!(
                ChunkStatus::from_nbt(&Tag::String(legacy.into())).is_err(),
                "{legacy}"
            );
        }
        // The persisted codec path never falls back: an unknown or
        // malformed target_status is an error, not `Empty` (which
        // retrogen would then reject for the wrong reason, or a direct
        // caller would silently accept as a real status).
        for malformed in ["", ":", "minecraft:", "minecraft:nope", "other:full"] {
            assert!(
                ChunkStatus::from_nbt(&Tag::String(malformed.into())).is_err(),
                "{malformed:?}"
            );
        }
        // Only the well-formed-but-unregistered names above get
        // `by_name`'s `Empty` fallback; the malformed ones (`":"`,
        // `"minecraft:"`) panic there instead, as `Identifier.parse`
        // throws before the registry lookup (see the should-panic tests
        // below). A path separator is well-formed, just unregistered.
        for unregistered in ["minecraft:nope", "other:full", "minecraft:full/extra"] {
            assert_eq!(
                ChunkStatus::by_name(unregistered),
                ChunkStatus::Empty,
                "{unregistered:?}"
            );
            assert!(ChunkStatus::parse(unregistered).is_err(), "{unregistered:?}");
        }
        // A lone surrogate is not a valid identifier character either;
        // it must error rather than lossy-decode into a status name.
        let lone = Tag::String(horizon_core::nbt::JavaString(vec![0xd800]));
        assert!(ChunkStatus::from_nbt(&lone).is_err());
    }

    #[test]
    fn from_nbt_canonical_fast_path_never_aliases_near_misses() {
        // The allocation-free canonical match in `from_nbt` must be an
        // exact unit-for-unit match, not a length or prefix match:
        // same-length one-char-off spellings and prefix extensions of
        // a real status are unknown statuses, never that status.
        for status in ChunkStatus::ALL {
            assert_eq!(ChunkStatus::from_nbt(&status.to_nbt()).unwrap(), status);
        }
        for near_miss in [
            "minecraft:fulL",
            "minecraft:spawm",
            "minecraft:emptx",
            "minecraft:lighu",
            "minecraft:fullx",
            "minecraft:ful",
            "minecraft:full ",
            "minecraft:structure_start",
            "minecraft:structure_startsx",
            "minecraft:initialize_ligh",
            // Same canonical length as a real status, sharing its
            // whole path but the last unit: the suffix-first
            // candidate check must compare every unit, not stop at
            // the distinguishing first unit.
            "minecraft:spawx",
            "minecraft:structure_startx",
            "minecraft:initialize_lighx",
        ] {
            assert!(
                ChunkStatus::from_nbt(&Tag::String(near_miss.into())).is_err(),
                "{near_miss:?}"
            );
        }
        // Non-canonical but well-formed spellings still take the parse
        // fallback and resolve, instead of the fast path rejecting
        // everything it does not recognise.
        assert_eq!(
            ChunkStatus::from_nbt(&Tag::String("full".into())).unwrap(),
            ChunkStatus::Full
        );
        assert_eq!(
            ChunkStatus::from_nbt(&Tag::String(":full".into())).unwrap(),
            ChunkStatus::Full
        );
        // Regression for the prefix-once fast path: a bare name whose
        // length collides with a canonical length (`initialize_light`
        // and `structure_starts` are 16 units, `minecraft:biomes`'s
        // length) fails the shared-prefix check but must still resolve
        // through the parse fallback, not error or alias to the
        // same-length candidate.
        assert_eq!(
            ChunkStatus::from_nbt(&Tag::String("initialize_light".into())).unwrap(),
            ChunkStatus::InitializeLight
        );
        assert_eq!(
            ChunkStatus::from_nbt(&Tag::String("structure_starts".into())).unwrap(),
            ChunkStatus::StructureStarts
        );
        // A same-length name with a wrong prefix is not the canonical
        // form: the prefix is part of the exact match, so these error
        // instead of aliasing to a same-length status.
        // The shared-length arms too: these suffixes match a
        // same-length candidate exactly, so the prefix compare
        // (after the suffix match) is all that keeps them from
        // aliasing to that candidate. The `minecrafx:` entries
        // differ only near the end of the prefix, pinning that
        // the deferred prefix compare checks every unit, not
        // just the first.
        for wrong_prefix in [
            "xinecraft:full",
            "minecraftXfull",
            "othercraft:full",
            "xinecraft:empty",
            "xinecraft:light",
            "xinecraft:spawn",
            "xinecraft:structure_starts",
            "xinecraft:initialize_light",
            "minecrafx:full",
            "minecrafx:empty",
            "minecrafx:structure_starts",
            // The other shared-length candidates too: their suffix
            // matches exactly, so the single direct prefix compare
            // (input against candidate, all ten units) is all that
            // keeps these from aliasing — a prefix compare that
            // stopped early or skipped the shared arms would pass
            // the `xinecraft:` entries above only by luck of the
            // first unit.
            "minecrafx:light",
            "minecrafx:spawn",
            "minecrafx:initialize_light",
        ] {
            assert!(
                ChunkStatus::from_nbt(&Tag::String(wrong_prefix.into())).is_err(),
                "{wrong_prefix:?}"
            );
        }
        // A valid surrogate pair / embedded NUL after a real name is
        // not the canonical form and must error, not truncate-match.
        for malformed in ["minecraft:full\u{1f600}", "minecraft:full\0"] {
            assert!(
                ChunkStatus::from_nbt(&Tag::String(malformed.into())).is_err(),
                "{malformed:?}"
            );
        }
    }

    #[test]
    fn canonical_candidates_cover_every_status_by_name_length() {
        // The length dispatch in `from_nbt` is only a hint — a status
        // missing from its length arm would still resolve through the
        // allocating parse fallback, so no roundtrip test can catch
        // the omission; it would just silently lose the fast path for
        // that status. Pin the grouping to `name()` directly: every
        // status is a candidate at its own canonical length, and no
        // arm holds a status whose name has a different length.
        for status in ChunkStatus::ALL {
            let candidates = ChunkStatus::canonical_candidates(status.name().len());
            assert!(candidates.contains(&status), "{status:?}");
            for candidate in candidates {
                assert_eq!(candidate.name().len(), status.name().len(), "{candidate:?}");
            }
        }
        // Lengths no canonical name has dispatch to no candidate, so
        // same-length near misses and prefix extensions go straight
        // to the parse fallback instead of unit-comparing.
        for len in [0, 13, 19, 25, 27, 31] {
            assert!(ChunkStatus::canonical_candidates(len).is_empty(), "{len}");
        }
    }

    #[test]
    fn identifier_parsing_matches_canonical_identifier_parse() {
        // Regression: the local charset copy this replaced required a
        // non-empty path and accepted the lone `..` namespace, so
        // `by_name("")` panicked and `by_name("..:full")` silently fell
        // back to `Empty` — both opposite to `Identifier.parse`.
        // `parse("")` is the well-formed `minecraft:` (empty path is
        // valid), merely unregistered: codec paths error, `by_name`
        // falls back, neither aliases it to a real status.
        assert_eq!(ChunkStatus::identifier(""), Some(("minecraft", "")));
        assert_eq!(ChunkStatus::by_name(""), ChunkStatus::Empty);
        assert!(ChunkStatus::parse("").is_err());
        assert!(ChunkStatus::from_nbt(&Tag::String("".into())).is_err());
        // `..` is refused only as a namespace: as a bare path it is
        // well-formed and unregistered, and `...` stays a valid
        // (unregistered) namespace.
        assert_eq!(ChunkStatus::identifier(".."), Some(("minecraft", "..")));
        assert_eq!(ChunkStatus::by_name(".."), ChunkStatus::Empty);
        assert_eq!(ChunkStatus::by_name("...:full"), ChunkStatus::Empty);
        assert!(ChunkStatus::parse("...:full").is_err());
        // The lone `..` namespace is malformed, not unregistered.
        assert_eq!(ChunkStatus::identifier("..:full"), None);
        assert!(ChunkStatus::parse("..:full").is_err());
        assert!(ChunkStatus::from_nbt(&Tag::String("..:full".into())).is_err());
    }

    #[test]
    #[should_panic(expected = "invalid chunk status identifier")]
    fn by_name_panics_on_dot_dot_namespace_like_identifier_parse() {
        // `isValidNamespace("..")` is false, so `Identifier.parse`
        // throws before the registry fallback that returns `Empty`.
        let _ = ChunkStatus::by_name("..:full");
    }

    #[test]
    #[should_panic(expected = "invalid chunk status identifier")]
    fn by_name_panics_on_trailing_separator_like_identifier_parse() {
        // A trailing `:` makes no split, leaving the whole text as a
        // path containing `:`, which `Identifier.parse` throws on.
        let _ = ChunkStatus::by_name("minecraft:");
    }

    #[test]
    #[should_panic(expected = "invalid chunk status identifier")]
    fn by_name_panics_on_uppercase_identifier_like_identifier_parse() {
        let _ = ChunkStatus::by_name("minecraft:FULL");
    }

    #[test]
    #[should_panic(expected = "invalid chunk status identifier")]
    fn by_name_panics_on_extra_separator_like_identifier_parse() {
        // The second `:` lands in the path, where it is not a valid
        // path character.
        let _ = ChunkStatus::by_name("minecraft:full:extra");
    }
}
