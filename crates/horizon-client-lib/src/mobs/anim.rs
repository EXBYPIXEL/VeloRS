//! Shim: only the animation-family enum gameplay names. Upstream
//! `horizon-client/src/mobs/anim.rs` is the Java client's model animator;
//! the Bedrock server has no mob models. See PROVENANCE.md.

/// The setupAnim implementation a model uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Anim {
    Nautilus,
    HappyGhast,
    Sniffer,
    Breeze,
    Warden,
    Allay,
    Creaking,
    Camel,
    Wither,
    Vex,
    Ravager,
    Guardian,
    Shulker,
    Quadruped,
    Sheep,
    Chicken,
    Zombie,
    Drowned,
    ZombieVillager,
    Skeleton,
    Creeper,
    Spider,
    Enderman,
    Silverfish,
    Slime,
    MagmaCube,
    Witch,
    Villager,
    IronGolem,
    SnowGolem,
    CopperGolem,
    Illager,
    Piglin,
    ZombifiedPiglin,
    Hoglin,
    Wolf,
    Feline,
    Fox,
    Rabbit,
    Horse,
    Llama,
    Goat,
    Panda,
    PolarBear,
    Parrot,
    Bee,
    Turtle,
    Armadillo,
    Frog,
    Axolotl,
    Squid,
    Fish,
    Pufferfish,
    Dolphin,
    Bat,
    Phantom,
    Ghast,
    Blaze,
    Strider,
    /// The humanoid model of the earlier simple renderer.
    Humanoid {
        zombie_arms: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::Anim;
    use std::collections::HashSet;

    /// Regression: `Anim` derived `Eq` without `Hash` (unlike the paired
    /// `Species` classification), so it could not key a hash collection.
    /// Equal families must deduplicate, while the `zombie_arms` payload
    /// must keep the two humanoid families distinct.
    #[test]
    fn anim_hashes_consistently_with_equality() {
        let set: HashSet<Anim> = [
            Anim::Zombie,
            Anim::Zombie,
            Anim::Humanoid { zombie_arms: true },
            Anim::Humanoid { zombie_arms: false },
            Anim::Humanoid { zombie_arms: true },
        ]
        .into_iter()
        .collect();
        assert_eq!(set.len(), 3);
        assert!(set.contains(&Anim::Zombie));
        assert!(set.contains(&Anim::Humanoid { zombie_arms: true }));
        assert!(set.contains(&Anim::Humanoid { zombie_arms: false }));
        assert!(!set.contains(&Anim::Skeleton));
    }
}
