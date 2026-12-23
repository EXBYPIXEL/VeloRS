//! The two gameplay randoms vanilla keeps apart by owner: an entity's own
//! (`Entity.random`) and the level's (`Level.random`). Both are plain
//! `LegacyRandom`s, both made by `RandomSource.create()`. The types change no
//! draw. They make a function that names one owner refuse the other.
//!
//! Vanilla has more owners than these two, and none of them is ever wrapped as
//! `EntityRandom` or `LevelRandom`: the fishing hook's synchronized random
//! (`FishingHook.syncronizedRandom`, reseeded every tick), `ShufflingList`'s,
//! `Raid`'s, `EnchantmentMenu`'s, `EnderDragonFight`'s, `WanderingTraderSpawner`'s
//! and `MinecraftServer`'s. Typing the hook's as `EntityRandom` would make its
//! two randoms interchangeable again.
//!
//! Both types implement `RandomSource`, so generic helpers take either. Each
//! is `Clone`: a clone is a copy of the owner's state, not a second owner, so
//! code that clones one to get around a borrow must write the copy back. Their
//! `fork` and `fork_positional` return randoms typed as the owner that are not
//! it. Nothing in vanilla's entity or level code forks these owners; don't
//! store a fork as one.
//!
//! Until every parameter that wants an owner names it, both also deref to
//! `LegacyRandom`, so code that takes a bare `&mut LegacyRandom` still
//! compiles. That guard is off until the `Deref` goes.
use super::{InvalidBound, LegacyPositionalRandom, LegacyRandom, PositionalRandom, RandomSource};
use crate::position::BlockPos;

macro_rules! owner_random {
    ($(#[$doc:meta])* $name:ident, $positional:ident, $make:ident) => {
        $(#[$doc])*
        #[repr(transparent)]
        #[derive(Clone, Debug)]
        pub struct $name(LegacyRandom);

        impl $name {
            /// The one way to make this owner's random, so every site that
            /// wraps one can be found.
            #[inline]
            pub const fn $make(random: LegacyRandom) -> Self { Self(random) }

            /// Inherent, shadowing the `LegacyRandom` one reached through
            /// `Deref`: without `RandomSource` in scope, `owner.fork()`
            /// otherwise resolves to the wrapped random's inherent `fork`
            /// and silently returns a bare `LegacyRandom`, stripping the
            /// owner typing this type exists to keep. Typed as this
            /// owner's, but not it (see the module docs).
            #[inline]
            pub fn fork(&mut self) -> Self { <Self as RandomSource>::fork(self) }

            /// Inherent for the same reason as [`fork`](Self::fork):
            /// through `Deref` it would return a bare
            /// `LegacyPositionalRandom` whose streams are untyped.
            #[inline]
            pub fn fork_positional(&mut self) -> $positional {
                <Self as RandomSource>::fork_positional(self)
            }
        }

        impl std::ops::Deref for $name {
            type Target = LegacyRandom;
            #[inline]
            fn deref(&self) -> &LegacyRandom { &self.0 }
        }
        impl std::ops::DerefMut for $name {
            #[inline]
            fn deref_mut(&mut self) -> &mut LegacyRandom { &mut self.0 }
        }

        impl RandomSource for $name {
            type Positional = $positional;
            #[inline]
            fn set_seed(&mut self, seed: i64) { self.0.set_seed(seed) }
            #[inline]
            fn next_int(&mut self) -> i32 { self.0.next_int() }
            #[inline]
            fn next_int_bound(&mut self, bound: i32) -> Result<i32, InvalidBound> { self.0.next_int_bound(bound) }
            #[inline]
            fn next_long(&mut self) -> i64 { self.0.next_long() }
            #[inline]
            fn next_boolean(&mut self) -> bool { self.0.next_boolean() }
            #[inline]
            fn next_float(&mut self) -> f32 { self.0.next_float() }
            #[inline]
            fn next_double(&mut self) -> f64 { self.0.next_double() }
            #[inline]
            fn next_gaussian(&mut self) -> f64 { self.0.next_gaussian() }
            /// Delegate, not the trait's discarded-`next_int` loop: the
            /// wrapped `LegacyRandom` skips `count` steps in O(log count)
            /// (and keeps its gated-lane / `rng-trace` contract), so an
            /// owner-typed caller must not silently lose that fast path.
            #[inline]
            fn consume_count(&mut self, count: i32) { self.0.consume_count(count) }
            /// Typed as this owner's, but not it (see the module docs).
            #[inline]
            fn fork_positional(&mut self) -> $positional { $positional(self.0.fork_positional()) }
            /// Typed as this owner's, but not it (see the module docs).
            #[inline]
            fn fork(&mut self) -> Self { Self(self.0.fork()) }
        }

        /// `fork_positional`'s factory: its randoms are typed as the owner's
        /// without being it.
        #[repr(transparent)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct $positional(LegacyPositionalRandom);

        impl PositionalRandom for $positional {
            type Source = $name;
            #[inline]
            fn at(&self, position: BlockPos) -> $name { $name(self.0.at(position)) }
            #[inline]
            fn from_seed(&self, seed: i64) -> $name { $name(self.0.from_seed(seed)) }
            #[inline]
            fn from_hash_of(&self, name: &str) -> $name { $name(self.0.from_hash_of(name)) }
            #[inline]
            fn from_hash_of_utf16(&self, name: &[u16]) -> $name { $name(self.0.from_hash_of_utf16(name)) }
        }
    };
}

owner_random!(
    /// An entity's own random, vanilla's `Entity.random`. The other owners
    /// (the module docs list them) are never wrapped as one.
    EntityRandom,
    EntityPositional,
    own
);
owner_random!(
    /// The level's random, vanilla's `Level.random`. The other owners
    /// (the module docs list them) are never wrapped as one.
    LevelRandom,
    LevelPositional,
    for_level
);

#[cfg(test)]
mod tests {
    use super::*;

    /// A wrapper draws exactly what the random it wraps would.
    #[test]
    fn owners_draw_as_the_wrapped_random() {
        fn draws(r: &mut impl RandomSource) -> [f64; 5] {
            let int = f64::from(r.next_int_bound(7).unwrap());
            [
                int,
                r.next_long() as f64,
                r.next_float().into(),
                r.next_double(),
                r.next_gaussian(),
            ]
        }
        let expected = draws(&mut LegacyRandom::new(42));
        assert_eq!(
            draws(&mut EntityRandom::own(LegacyRandom::new(42))),
            expected
        );
        assert_eq!(
            draws(&mut LevelRandom::for_level(LegacyRandom::new(42))),
            expected
        );
        let fork = LevelRandom::for_level(LegacyRandom::new(42)).fork();
        assert_eq!(fork.state(), LegacyRandom::new(42).fork().state());
    }

    /// `consume_count`, `set_seed` and `next_boolean` through either owner
    /// land on exactly the wrapped stream (non-positive counts draw
    /// nothing; a reseed also drops the cached gaussian).
    #[test]
    fn owners_consume_and_reseed_as_the_wrapped_random() {
        for count in [-3, 0, 1, 17_292] {
            let mut expected = LegacyRandom::new(42);
            expected.consume_count(count);
            let mut entity = EntityRandom::own(LegacyRandom::new(42));
            entity.consume_count(count);
            assert_eq!(entity.state(), expected.state(), "count {count}");
            let mut level = LevelRandom::for_level(LegacyRandom::new(42));
            level.consume_count(count);
            assert_eq!(level.state(), expected.state(), "count {count}");
        }
        let mut entity = EntityRandom::own(LegacyRandom::new(42));
        let _ = entity.next_gaussian();
        entity.set_seed(7);
        let mut expected = LegacyRandom::new(7);
        assert_eq!(entity.next_boolean(), expected.next_boolean());
        assert_eq!(entity.next_gaussian(), expected.next_gaussian());
        assert_eq!(entity.state(), expected.state());
    }

    /// An owner's positional factory derives exactly the wrapped factory's
    /// streams, typed as that owner.
    #[test]
    fn owner_positional_derives_as_the_wrapped_factory() {
        let mut bare = LegacyRandom::new(42);
        let factory = bare.fork_positional();
        let mut level = LevelRandom::for_level(LegacyRandom::new(42));
        let owner_factory = level.fork_positional();
        assert_eq!(level.state(), bare.state());
        assert_eq!(
            owner_factory.at(BlockPos::new(3, -5, 9)).state(),
            factory.at(BlockPos::new(3, -5, 9)).state()
        );
        assert_eq!(
            owner_factory.from_seed(-1).state(),
            factory.from_seed(-1).state()
        );
        assert_eq!(
            owner_factory.from_hash_of("minecraft:stone").state(),
            factory.from_hash_of("minecraft:stone").state()
        );
        let utf16: Vec<u16> = "minecraft:stone".encode_utf16().collect();
        assert_eq!(
            owner_factory.from_hash_of_utf16(&utf16).state(),
            factory.from_hash_of_utf16(&utf16).state()
        );
    }

    /// Without `RandomSource` in scope, `fork`/`fork_positional` on an
    /// owner still return owner-typed values: through `Deref` they would
    /// resolve to `LegacyRandom`'s inherent forms and return bare,
    /// untyped randoms. The inner module imports only the types, so the
    /// trait methods are not candidates there; the type annotations are
    /// the assertion (this did not compile before the inherent forms).
    #[test]
    fn owner_forks_stay_typed_without_the_trait_in_scope() {
        mod no_trait {
            use super::super::{EntityPositional, EntityRandom, LegacyRandom, LevelRandom};

            pub fn forks() -> (EntityRandom, EntityPositional, LevelRandom) {
                let mut entity = EntityRandom::own(LegacyRandom::new(42));
                let fork: EntityRandom = entity.fork();
                let mut entity = EntityRandom::own(LegacyRandom::new(42));
                let factory: EntityPositional = entity.fork_positional();
                let mut level = LevelRandom::for_level(LegacyRandom::new(42));
                let level_fork: LevelRandom = level.fork();
                (fork, factory, level_fork)
            }
        }

        let (fork, factory, level_fork) = no_trait::forks();
        assert_eq!(fork.state(), LegacyRandom::new(42).fork().state());
        assert_eq!(level_fork.state(), fork.state());
        let mut bare = LegacyRandom::new(42);
        let expected = EntityRandom::own(LegacyRandom::new(42)).fork_positional();
        assert_eq!(factory, expected);
        assert_eq!(
            factory.at(BlockPos::new(3, -5, 9)).state(),
            bare.fork_positional().at(BlockPos::new(3, -5, 9)).state()
        );
    }
}
