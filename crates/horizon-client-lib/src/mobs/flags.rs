//! Copied verbatim from upstream `horizon-client/src/mobs/flags.rs`; see PROVENANCE.md.
/// Per-type behaviour switches derived from vanilla classes and tags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// WaterAnimal / fish: not affected by fluid physics (swims with its own control).
    pub aquatic_swimmer: bool,
    pub fall_immune: bool,
    /// FlyingMob-style travel (ghast, phantom): travelFlying without gravity.
    pub flying: bool,
    /// Spiders: onClimbable while colliding horizontally.
    pub climber: bool,
    /// Striders stand on lava.
    pub lava_walker: bool,
    /// EntityTypeTags.POWDER_SNOW_WALKABLE_MOBS, resolved at load.
    pub powder_snow_walkable: bool,
    /// EntityTypeTags.NO_ANGER_FROM_WIND_CHARGE, resolved at load: a wind
    /// charge's hit does not name its shooter as the mob's attacker.
    pub no_anger_from_wind_charge: bool,
    /// EntityTypeTags.CANNOT_BE_DISMOUNTED_BY_ITEM_USAGE, resolved at load:
    /// a kinetic spear's stab does not dismount this type (the struck
    /// passenger stays on its vehicle; damage and knockback still apply).
    pub cannot_be_dismounted_by_item_usage: bool,
    /// LivingEntity.omnidirectionalAirMover (bees and parrots).
    pub omnidirectional: bool,
    pub fire_immune: bool,
    pub undead: bool,
    pub breathes_water: bool,
    /// Drowns out of water (fish, squid, dolphins after their air runs out).
    pub needs_water: bool,
    /// Hurt by water (endermen, blazes, striders out of lava, snow golems).
    pub water_sensitive: bool,
    pub animal: bool,
}

#[cfg(test)]
mod tests {
    use super::Flags;

    /// Regression: `Flags` is a plain value type of booleans, but derived
    /// no `PartialEq`, so equality/change checks had to enumerate fields
    /// by hand and would silently miss a newly added switch. Every field
    /// must participate in equality.
    #[test]
    fn equality_covers_every_switch() {
        let base = Flags::default();
        assert_eq!(base, Flags::default());
        let toggled = [
            Flags { aquatic_swimmer: true, ..base },
            Flags { fall_immune: true, ..base },
            Flags { flying: true, ..base },
            Flags { climber: true, ..base },
            Flags { lava_walker: true, ..base },
            Flags { powder_snow_walkable: true, ..base },
            Flags { no_anger_from_wind_charge: true, ..base },
            Flags { cannot_be_dismounted_by_item_usage: true, ..base },
            Flags { omnidirectional: true, ..base },
            Flags { fire_immune: true, ..base },
            Flags { undead: true, ..base },
            Flags { breathes_water: true, ..base },
            Flags { needs_water: true, ..base },
            Flags { water_sensitive: true, ..base },
            Flags { animal: true, ..base },
        ];
        for (i, flags) in toggled.iter().enumerate() {
            assert_ne!(*flags, base, "switch {i} ignored by equality");
            assert_eq!(*flags, *flags);
        }
    }
}
