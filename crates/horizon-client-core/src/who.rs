//! Who an action came from or is aimed at: the player or a mob by id.

/// Who caused damage or is being targeted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    Player,
    Mob(u32),
}

/// Who a player's hurt record names: a mob by id, or a player by UUID.
///
/// `Who::Player` alone cannot tell the player a record names from any other
/// player in the level, so a record that must name one (`LivingEntity.
/// getLastHurtByMob`, `getLastHurtMob`) carries the UUID instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HurtWho {
    /// A player, by UUID.
    Player([i32; 4]),
    /// A mob, by id.
    Mob(u32),
}

impl HurtWho {
    /// The targeting form, when this record names `player` or a mob.
    ///
    /// `Who::Player` means that one player, not any player, so a record
    /// naming a different player has no `Who`: folding it to `Who::Player`
    /// would aim the hurt record (targeting, anger, gossip) at `player`
    /// for another player's hit. `None` keeps the record unrepresented
    /// instead of misattributed; callers that must keep it stay on
    /// `HurtWho`, which carries the UUID.
    #[inline]
    pub const fn who(self, player: [i32; 4]) -> Option<Who> {
        match self {
            // Word-wise `i32` compares: array `==` is not const-stable,
            // and this exits on the first differing word instead of
            // always comparing all four.
            Self::Player(uuid)
                if uuid[0] == player[0]
                    && uuid[1] == player[1]
                    && uuid[2] == player[2]
                    && uuid[3] == player[3] =>
            {
                Some(Who::Player)
            }
            Self::Player(_) => None,
            Self::Mob(id) => Some(Who::Mob(id)),
        }
    }
}

/// A game event can originate from any entity, including non-living ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventSource {
    Player,
    Mob(u32),
    Entity(u32),
}

impl EventSource {
    /// Only players and mobs can participate in living-entity targeting.
    #[inline]
    pub const fn actor(self) -> Option<Who> {
        match self {
            Self::Player => Some(Who::Player),
            Self::Mob(id) => Some(Who::Mob(id)),
            Self::Entity(_) => None,
        }
    }
}

impl From<Who> for EventSource {
    #[inline]
    fn from(who: Who) -> Self {
        match who {
            Who::Player => Self::Player,
            Who::Mob(id) => Self::Mob(id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hurt_who_only_folds_the_named_player_to_who_player() {
        let player = [1, 2, 3, 4];
        let other = [5, 6, 7, 8];
        assert_eq!(HurtWho::Player(player).who(player), Some(Who::Player));
        // Another player's hit must not become this player's: `Who`
        // cannot name them, so it stays unrepresented, never `Player`.
        assert_eq!(HurtWho::Player(other).who(player), None);
        assert_eq!(HurtWho::Mob(42).who(player), Some(Who::Mob(42)));
    }

    #[test]
    fn hurt_who_wordwise_compare_rejects_any_single_word_difference() {
        // Guards the manual word-wise chain in `who`: a typo comparing
        // the wrong index would fold one of these to `Who::Player`.
        let player = [1, 2, 3, 4];
        for i in 0..4 {
            let mut other = player;
            other[i] += 1;
            assert_eq!(HurtWho::Player(other).who(player), None, "word {i}");
        }
        assert_eq!(HurtWho::Mob(0).who(player), Some(Who::Mob(0)));
        assert_eq!(HurtWho::Mob(u32::MAX).who(player), Some(Who::Mob(u32::MAX)));
    }

    #[test]
    fn who_and_actor_are_const_evaluable() {
        // Compile-time regression: losing `const` on either fails here.
        const NAMED: Option<Who> = HurtWho::Player([1, 2, 3, 4]).who([1, 2, 3, 4]);
        const OTHER: Option<Who> = HurtWho::Player([1, 2, 3, 5]).who([1, 2, 3, 4]);
        const MOB: Option<Who> = EventSource::Mob(7).actor();
        const ENTITY: Option<Who> = EventSource::Entity(7).actor();
        assert_eq!(NAMED, Some(Who::Player));
        assert_eq!(OTHER, None);
        assert_eq!(MOB, Some(Who::Mob(7)));
        assert_eq!(ENTITY, None);
    }

    #[test]
    fn event_source_actor_and_from_who_round_trip() {
        assert_eq!(EventSource::Player.actor(), Some(Who::Player));
        assert_eq!(EventSource::Mob(0).actor(), Some(Who::Mob(0)));
        assert_eq!(EventSource::Mob(u32::MAX).actor(), Some(Who::Mob(u32::MAX)));
        // A non-living entity never becomes a targeting actor, even
        // with an id a mob could also carry.
        assert_eq!(EventSource::Entity(0).actor(), None);
        assert_eq!(EventSource::from(Who::Player), EventSource::Player);
        assert_eq!(EventSource::from(Who::Mob(42)), EventSource::Mob(42));
        assert_eq!(EventSource::from(Who::Mob(42)).actor(), Some(Who::Mob(42)));
    }
}
