//! The chunk shaper hook, alone in its module: a `[[native.mixin]]` copy of a replaceable
//! function takes its module's imports with it, so this one imports nothing a mod's copy can't
//! reach.
//!
//! Bedrock harmonization: the Bedrock server names a dimension by its bare wire id
//! (0 overworld, 1 nether, 2 end), not by the Java level name the copied hook is keyed
//! on. The `bedrock_*` entry points below are the one bridge from that id to the hook,
//! resolving the name through `horizon_core::level_name::LevelName` (the single owner
//! of the id/name table) instead of each caller restating a name literal or its own
//! id-to-name fold. They add no `use` imports, keeping the module copy-reachable as
//! above. Vanilla's hook still answers `None` for every dimension, so vanilla chunks
//! are unchanged; a mod shaper is selected under its own dimension's level name,
//! never another dimension's. The bridge also memoizes the hook's answer per
//! (dimension, seed): the hook's contract is to be asked once per level generator,
//! but the Bedrock callers ask per finished chunk and again per structure overlay,
//! so without the memo a mod shaper would be rebuilt for every chunk and the
//! overlay's `keeps_piece` gate would judge with a different instance than the one
//! laid over the chunk.

use std::sync::Arc;

/// What level `dimension`'s generator lays over each chunk as it finishes it, before the chunk
/// is lit, saved or sent (`horizon_core::chunk_shape::ChunkShaper`): nothing, in vanilla. A mod
/// that reshapes its terrain, such as a ringworld's void and rim walls, replaces this with a
/// `[[native.mixin]]`, so a player never sees a chunk before its shape. Asked once each time a
/// level's generator is built.
#[horizon_mod_api_macros::replaceable]
pub fn chunk_shaper_for(
    dimension: &str,
    seed: i64,
) -> Option<Arc<dyn horizon_core::chunk_shape::ChunkShaper>> {
    let _ = (dimension, seed);
    None
}

/// The level name a Bedrock dimension id selects its chunk shaper under:
/// `minecraft:overworld` / `minecraft:the_nether` / `minecraft:the_end` for ids
/// 0/1/2, and `None` for any other id — an unknown dimension is never guessed to be
/// a vanilla one.
pub fn bedrock_dimension_name(dimension_id: i32) -> Option<&'static str> {
    horizon_core::level_name::LevelName::from_bedrock_id(dimension_id)
        .map(|name| name.as_str())
}

/// How many (dimension, seed) answers [`cached_bedrock_shaper`] keeps: the three
/// vanilla dimensions under a seed or two (a reseeded level beside its predecessor),
/// bounded so asking under ever-new seeds cannot grow it without limit; the least
/// recently used answer is dropped first and simply asked again if it is wanted
/// later.
const SHAPER_CACHE_CAPACITY: usize = 8;

/// `make`'s answer for (`dimension_id`, `seed`), memoized: the first ask builds it,
/// later asks clone the same `Arc` (or repeat the same `None`) instead of rebuilding
/// a mod shaper per chunk. A hit counts as a use, so the level being generated
/// chunk after chunk is never the entry a burst of reseeded asks evicts — evicting
/// it between a chunk's fill and its structure overlay would hand the overlay a
/// freshly built instance instead of the one laid over the chunk. `make` runs
/// outside the cache lock, so a hook that asks back into this bridge cannot
/// deadlock on it; if two threads race the first ask, both may build, but every
/// caller is handed the one instance that was kept.
fn cached_bedrock_shaper(
    dimension_id: i32,
    seed: i64,
    make: impl FnOnce() -> Option<Arc<dyn horizon_core::chunk_shape::ChunkShaper>>,
) -> Option<Arc<dyn horizon_core::chunk_shape::ChunkShaper>> {
    static CACHE: std::sync::Mutex<
        Vec<(
            i32,
            i64,
            Option<Arc<dyn horizon_core::chunk_shape::ChunkShaper>>,
        )>,
    > = std::sync::Mutex::new(Vec::new());
    // Only plain `Vec` work happens under the lock, so poisoning cannot carry a
    // half-built answer; recover the cache rather than panic on every later chunk.
    let lock = || CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // Entries are ordered least to most recently used, so the hot level sits at
    // the back: search from there, and a hit already at the back (the same level
    // asked chunk after chunk) needs no reordering at all.
    let hit = |cache: &mut Vec<(
        i32,
        i64,
        Option<Arc<dyn horizon_core::chunk_shape::ChunkShaper>>,
    )>| {
        let index = cache.iter().rposition(|(dimension, cached_seed, _)| {
            *dimension == dimension_id && *cached_seed == seed
        })?;
        let shaper = cache[index].2.clone();
        if index + 1 < cache.len() {
            cache[index..].rotate_left(1);
        }
        Some(shaper)
    };
    if let Some(shaper) = hit(&mut lock()) {
        return shaper;
    }
    let made = make();
    let mut cache = lock();
    if let Some(shaper) = hit(&mut cache) {
        return shaper;
    }
    cache.push((dimension_id, seed, made.clone()));
    if cache.len() > SHAPER_CACHE_CAPACITY {
        cache.remove(0);
    }
    made
}

/// Level `dimension_id`'s chunk shaper, asked under its Bedrock-resolved level name
/// ([`bedrock_dimension_name`]) and memoized per (dimension, seed) by
/// [`cached_bedrock_shaper`], so every Bedrock caller for a level — chunk fill,
/// structure overlay, flat fallback — shares the one instance the hook built for
/// it. An unknown id has no shaper (`None`) rather than silently inheriting
/// another dimension's, and is never cached, so stray ids cannot evict a real
/// dimension's answer.
pub fn bedrock_chunk_shaper_for(
    dimension_id: i32,
    seed: i64,
) -> Option<Arc<dyn horizon_core::chunk_shape::ChunkShaper>> {
    let dimension = bedrock_dimension_name(dimension_id)?;
    cached_bedrock_shaper(dimension_id, seed, || chunk_shaper_for(dimension, seed))
}

/// The overworld's chunk shaper: [`bedrock_chunk_shaper_for`] for the overworld id,
/// so overworld callers state no level-name literal of their own.
pub fn bedrock_overworld_chunk_shaper(
    seed: i64,
) -> Option<Arc<dyn horizon_core::chunk_shape::ChunkShaper>> {
    bedrock_chunk_shaper_for(
        horizon_core::dimension::Dimension::OVERWORLD_BEDROCK_ID,
        seed,
    )
}

/// The level name a nether/end-only Bedrock entry point selects its chunk shaper
/// under: `minecraft:the_nether` / `minecraft:the_end` for ids 1/2, and `None`
/// for the overworld or any unknown id. Those entries' legacy fold asked under
/// `minecraft:the_end` for every non-nether id, so a stray overworld or unknown
/// id reaching them would have had the End's mod shaper laid over its chunk;
/// like [`bedrock_dimension_name`], an id is never guessed to be a dimension it
/// is not.
pub fn bedrock_nether_end_dimension_name(dimension_id: i32) -> Option<&'static str> {
    horizon_core::level_name::LevelName::from_bedrock_id(dimension_id)
        .filter(|name| *name != horizon_core::level_name::LevelName::OVERWORLD)
        .map(|name| name.as_str())
}

/// The chunk shaper for a nether/end-only Bedrock entry point (the dimension chunk
/// generator and its structure overlay, which are never entered for the overworld),
/// asked under [`bedrock_nether_end_dimension_name`]. The overworld and unknown
/// ids have no shaper (`None`) rather than inheriting the End's.
pub fn bedrock_nether_end_chunk_shaper_for(
    dimension_id: i32,
    seed: i64,
) -> Option<Arc<dyn horizon_core::chunk_shape::ChunkShaper>> {
    let dimension = bedrock_nether_end_dimension_name(dimension_id)?;
    // Through the memoized bridge, not the hook directly: the nether/end overlay
    // must judge `keeps_piece` with the same instance the chunk fill lays over
    // the chunk, not a second build of the same dimension's shaper. The name
    // resolved above is the one asked under, rather than resolving the id a
    // second time inside `bedrock_chunk_shaper_for`.
    cached_bedrock_shaper(dimension_id, seed, || chunk_shaper_for(dimension, seed))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The memoized bridge is one process-wide cache, so tests that ask it must
    /// not interleave: an eviction test filling the cache would otherwise evict
    /// a parallel test's entry mid-assert and rebuild it.
    static CACHE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn cache_test_guard() -> std::sync::MutexGuard<'static, ()> {
        CACHE_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[test]
    fn bedrock_ids_resolve_to_their_level_names() {
        assert_eq!(bedrock_dimension_name(0), Some("minecraft:overworld"));
        assert_eq!(bedrock_dimension_name(1), Some("minecraft:the_nether"));
        assert_eq!(bedrock_dimension_name(2), Some("minecraft:the_end"));
        // Unknown ids are refused, never folded onto a vanilla dimension.
        assert_eq!(bedrock_dimension_name(3), None);
        assert_eq!(bedrock_dimension_name(-1), None);
    }

    #[test]
    fn nether_end_entry_never_folds_other_ids_onto_the_end() {
        assert_eq!(
            bedrock_nether_end_dimension_name(1),
            Some("minecraft:the_nether")
        );
        assert_eq!(
            bedrock_nether_end_dimension_name(2),
            Some("minecraft:the_end")
        );
        // The overworld and unknown ids select no shaper here; the legacy
        // non-nether fold would have asked for the End's.
        assert_eq!(bedrock_nether_end_dimension_name(0), None);
        assert_eq!(bedrock_nether_end_dimension_name(3), None);
        assert_eq!(bedrock_nether_end_dimension_name(-1), None);
    }

    /// A shaper that shapes nothing; only its identity matters here.
    #[derive(Debug)]
    struct CountingShaper;

    impl horizon_core::chunk_shape::ChunkShaper for CountingShaper {
        fn shape(
            &self,
            _chunk_x: i32,
            _chunk_z: i32,
            _fill: &mut dyn FnMut(horizon_core::chunk_shape::ShapedRun<'_>),
        ) {
        }
    }

    #[test]
    fn bedrock_bridge_builds_a_shaper_once_per_dimension_and_seed() {
        let _guard = cache_test_guard();
        // Dimension ids no production caller uses, so this test's cache entries
        // cannot collide with the vanilla-hook test's (0/1/2, seed 42).
        let builds = std::sync::atomic::AtomicUsize::new(0);
        let make = || {
            builds.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Some(Arc::new(CountingShaper)
                as Arc<dyn horizon_core::chunk_shape::ChunkShaper>)
        };
        let first = cached_bedrock_shaper(777_001, 7, make).expect("a shaper");
        // Asked again — as the per-chunk and per-overlay Bedrock callers do —
        // the same instance comes back and the hook is not rebuilt.
        let again = cached_bedrock_shaper(777_001, 7, make).expect("a shaper");
        assert!(Arc::ptr_eq(&first, &again));
        assert_eq!(builds.load(std::sync::atomic::Ordering::SeqCst), 1);
        // Another seed or another dimension is another level: built afresh,
        // never handed the first level's instance.
        let reseeded = cached_bedrock_shaper(777_001, 8, make).expect("a shaper");
        let other_dimension =
            cached_bedrock_shaper(777_002, 7, make).expect("a shaper");
        assert!(!Arc::ptr_eq(&first, &reseeded));
        assert!(!Arc::ptr_eq(&first, &other_dimension));
        assert_eq!(builds.load(std::sync::atomic::Ordering::SeqCst), 3);
    }

    #[test]
    fn a_hit_keeps_the_active_level_from_being_evicted() {
        let _guard = cache_test_guard();
        // Dimension ids no production caller (or other test) uses.
        let base = 777_100;
        let builds = std::sync::atomic::AtomicUsize::new(0);
        let make = || {
            builds.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Some(Arc::new(CountingShaper)
                as Arc<dyn horizon_core::chunk_shape::ChunkShaper>)
        };
        // Fill the cache with this test's entries alone: inserting a full
        // capacity of fresh ids evicts whatever earlier tests left behind, in
        // insertion order, so `base` is the least recently used entry.
        let active = cached_bedrock_shaper(base, 7, make).expect("a shaper");
        for offset in 1..SHAPER_CACHE_CAPACITY as i32 {
            cached_bedrock_shaper(base + offset, 7, make).expect("a shaper");
        }
        assert_eq!(
            builds.load(std::sync::atomic::Ordering::SeqCst),
            SHAPER_CACHE_CAPACITY
        );
        // The active level is asked again, chunk after chunk: that hit makes
        // it the most recently used entry, not the next eviction victim.
        let again = cached_bedrock_shaper(base, 7, make).expect("a shaper");
        assert!(Arc::ptr_eq(&active, &again));
        // One fresh ask overflows the cache and drops the now-least-recently
        // used entry (`base + 1`), never the active level: asking for the
        // active level again still returns the same instance, unrebuilt,
        // while the evicted neighbour is built afresh.
        cached_bedrock_shaper(base + SHAPER_CACHE_CAPACITY as i32, 7, make)
            .expect("a shaper");
        let still_active = cached_bedrock_shaper(base, 7, make).expect("a shaper");
        assert!(Arc::ptr_eq(&active, &still_active));
        assert_eq!(
            builds.load(std::sync::atomic::Ordering::SeqCst),
            SHAPER_CACHE_CAPACITY + 1
        );
        cached_bedrock_shaper(base + 1, 7, make).expect("a shaper");
        assert_eq!(
            builds.load(std::sync::atomic::Ordering::SeqCst),
            SHAPER_CACHE_CAPACITY + 2
        );
    }

    #[test]
    fn vanilla_hook_answers_no_shaper_for_any_bedrock_dimension() {
        let _guard = cache_test_guard();
        for dimension_id in [0, 1, 2, 3, -1] {
            assert!(bedrock_chunk_shaper_for(dimension_id, 42).is_none());
            assert!(bedrock_nether_end_chunk_shaper_for(dimension_id, 42).is_none());
        }
        assert!(bedrock_overworld_chunk_shaper(42).is_none());
        assert!(chunk_shaper_for("minecraft:overworld", 42).is_none());
    }
}
