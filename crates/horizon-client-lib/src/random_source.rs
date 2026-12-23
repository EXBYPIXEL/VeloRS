//! The randoms vanilla creates unseeded: `RandomSource.create()` and an
//! entity's own random (`Entity.random`). The shared
//! `RandomSupport.generateUniqueSeed` uniquifier has one owner,
//! `horizon_core::random`; this Bedrock shim only names the entity/level
//! creation points and carries no second counter.
use horizon_core::random::{LegacyRandom, LevelRandom};

/// `RandomSource.create()`. Dropping the result draws nothing and only
/// burns a uniquifier step, so the compiler warns on a discarded call
/// instead of letting it pass as a reseed; `#[inline]` exposes this
/// one-call shim to cross-crate callers in non-LTO builds.
#[inline]
#[must_use]
pub fn create() -> LegacyRandom {
    horizon_core::random::create_random()
}

/// An entity's own random (`Entity.random`), `RandomSource.create()` as
/// vanilla's is. Draws from an entity's own random never touch the level's.
#[inline]
#[must_use]
pub fn entity() -> LegacyRandom {
    create()
}

/// The level's random (`Level.random`), unseeded like vanilla's: it is
/// not derived from the world seed, so two levels on the same seed do
/// not replay the same gameplay draws, and its draws never touch an
/// entity's own random. Returned already owner-typed, so a level stream
/// cannot be wrapped as an entity's by mistake. This creation point was
/// missing while the module docs named it, which left callers seeding
/// the level random from the world seed instead.
#[inline]
#[must_use]
pub fn level() -> LevelRandom {
    LevelRandom::for_level(create())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_random_is_unseeded_and_independent_of_entity_random() {
        // Successive unseeded streams draw on the shared uniquifier, so
        // no two start from the same state: a level random seeded from
        // the world seed would start identically for every level on
        // that seed, and one aliased to an entity's would match it.
        let mut first_level = level();
        let second_level = level();
        let mut entity = entity();
        assert_ne!(first_level.state(), second_level.state());
        assert_ne!(first_level.state(), entity.state());

        // Drawing from one owner never advances the other.
        let entity_state = entity.state();
        let _ = first_level.next_int();
        assert_eq!(entity.state(), entity_state);
        let level_state = first_level.state();
        let _ = entity.next_int();
        assert_eq!(first_level.state(), level_state);
    }

    #[test]
    fn successive_create_and_entity_streams_never_share_a_start_state() {
        // Regression guard against caching or cloning one unseeded
        // stream to save the uniquifier step: every `create()` /
        // `entity()` call must start from its own state, or entities
        // spawned back to back would replay identical draws.
        let mut states = std::collections::HashSet::new();
        for _ in 0..64 {
            assert!(states.insert(create().state()));
            assert!(states.insert(entity().state()));
        }
    }
}
