//! Per-mob goal composition: builds the AI for each mob kind.
//!
//! Follows vanilla's *two selector* design (Paper/Pumpkin): a **target
//! selector** picks/keeps the mob's target first, then a **goal selector**
//! decides how to act on it. Splitting them means targeting resolves before
//! movement goals evaluate, so a mob acquires a player and chases it in the
//! same tick instead of wandering for one more. Priority is lower = more
//! important, matching vanilla registration order.

use crate::goal::GoalSelector;
use crate::goals::{LookAtTargetGoal, MeleeAttackGoal, TargetNearestPlayerGoal, WanderGoal};
use crate::mob::{MobKind, MobState};

/// A mob's complete AI: the target selector and the goal selector.
///
/// Thread affinity: owned by the mob entity; ticked on the AI/tick thread.
pub struct MobAi {
    /// Chooses and maintains the mob's target.
    pub targets: GoalSelector,
    /// Acts on the target (move, attack, wander, look).
    pub goals: GoalSelector,
}

impl MobAi {
    /// Ticks the AI: targeting first, then behavior — so a goal sees the
    /// target chosen this same tick.
    pub fn tick(&mut self, mob: &mut MobState) {
        self.targets.tick(mob);
        self.goals.tick(mob);
    }
}

/// Builds the AI for a mob of `kind`.
pub fn build_ai(kind: MobKind) -> MobAi {
    let mut targets = GoalSelector::new();
    let mut goals = GoalSelector::new();

    match kind {
        MobKind::Zombie | MobKind::Skeleton | MobKind::Creeper => {
            targets.add(1, Box::new(TargetNearestPlayerGoal));
            if kind.def().attack_damage > 0.0 {
                goals.add(2, Box::new(MeleeAttackGoal::new(20)));
            }
            goals.add(3, Box::new(LookAtTargetGoal));
            goals.add(7, Box::new(WanderGoal::new(10.0, 40)));
        }
        MobKind::Cow | MobKind::Pig => {
            goals.add(6, Box::new(LookAtTargetGoal));
            goals.add(7, Box::new(WanderGoal::new(8.0, 60)));
        }
    }
    MobAi { targets, goals }
}

/// Ticks a mob's whole AI for one tick (convenience for the tick loop).
pub fn tick_ai(ai: &mut MobAi, mob: &mut MobState) {
    ai.tick(mob);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal::Control;
    use velors_entity::{NetworkId, Position};

    #[test]
    fn hostile_mobs_get_targeting_and_attack_goals() {
        let zombie = build_ai(MobKind::Zombie);
        assert_eq!(zombie.targets.len(), 1, "nearest-player targeting");
        assert_eq!(zombie.goals.len(), 3, "melee + look + wander");
        let creeper = build_ai(MobKind::Creeper);
        assert_eq!(creeper.goals.len(), 2, "look + wander (no melee)");
    }

    #[test]
    fn passive_mobs_only_wander_and_look() {
        let cow = build_ai(MobKind::Cow);
        assert!(cow.targets.is_empty());
        assert_eq!(cow.goals.len(), 2);
    }

    #[test]
    fn a_zombie_chases_a_visible_player_end_to_end() {
        let mut ai = build_ai(MobKind::Zombie);
        let mut mob = MobState::new(MobKind::Zombie, Position::new(0.0, 64.0, 0.0));
        // No player: wanders, no target.
        ai.tick(&mut mob);
        assert!(mob.target.is_none());

        // A player appears in range: this same tick targets and chases.
        mob.clear_intents();
        let id = NetworkId {
            unique: 1,
            runtime: 1,
        };
        mob.visible_player = Some((id, Position::new(4.0, 64.0, 0.0)));
        ai.tick(&mut mob);
        assert_eq!(mob.target.map(|(i, _)| i), Some(id), "acquired target");
        assert!(mob.move_intent.is_some(), "moving toward the player");
        assert!(ai.targets.active_controls().intersects(Control::TARGET));
        assert!(ai.goals.active_controls().intersects(Control::MOVE));
    }

    #[test]
    fn losing_the_player_returns_a_hostile_to_wandering() {
        let mut ai = build_ai(MobKind::Zombie);
        let mut mob = MobState::new(MobKind::Zombie, Position::new(0.0, 64.0, 0.0));
        let id = NetworkId {
            unique: 1,
            runtime: 1,
        };
        mob.visible_player = Some((id, Position::new(3.0, 64.0, 0.0)));
        ai.tick(&mut mob);
        assert!(mob.target.is_some());

        // Player vanishes and moves out of range.
        mob.visible_player = None;
        mob.target = Some((id, Position::new(200.0, 64.0, 0.0)));
        mob.clear_intents();
        ai.tick(&mut mob);
        assert!(mob.target.is_none(), "dropped the far/gone target");
    }
}
