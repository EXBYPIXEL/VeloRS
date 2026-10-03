//! Concrete goals for the first mob set.
//!
//! Each goal maps onto a vanilla behavior (Paper/Pumpkin names in comments):
//! random wander, look-at-target, nearest-player target selection, and melee
//! attack. Goals write intents into [`MobState`]; the tick loop turns those
//! into motion/attacks via `velors-physics`.

use velors_entity::Position;

use crate::goal::{Control, Goal};
use crate::mob::{MobState, MoveIntent};

/// Picks a random nearby point and walks to it (vanilla `WanderAroundGoal`).
/// Passive mobs idle-wander with this.
pub struct WanderGoal {
    radius: f64,
    /// Ticks left before choosing a new destination.
    cooldown: u32,
    interval: u32,
}

impl WanderGoal {
    /// A wander goal roaming within `radius` blocks, re-rolling every `interval`
    /// ticks.
    pub fn new(radius: f64, interval: u32) -> Self {
        Self {
            radius,
            cooldown: 0,
            interval,
        }
    }
}

impl Goal for WanderGoal {
    fn controls(&self) -> Control {
        Control::MOVE
    }

    fn can_start(&mut self, mob: &MobState) -> bool {
        // Idle mobs wander; don't wander while chasing a target.
        mob.target.is_none()
    }

    fn should_continue(&mut self, mob: &MobState) -> bool {
        mob.target.is_none()
    }

    fn tick(&mut self, mob: &mut MobState) {
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return;
        }
        self.cooldown = self.interval;
        let angle = mob.next_random() * std::f64::consts::TAU;
        let distance = mob.next_random() * self.radius;
        let target = Position::new(
            mob.position.x + angle.cos() * distance,
            mob.position.y,
            mob.position.z + angle.sin() * distance,
        );
        mob.move_intent = Some(MoveIntent {
            target,
            speed_multiplier: 1.0,
        });
        mob.look_at = Some(target);
    }
}

/// Selects the nearest visible player as the target, within follow range
/// (vanilla `NearestAttackableTargetGoal`). Hostile mobs only.
pub struct TargetNearestPlayerGoal;

impl Goal for TargetNearestPlayerGoal {
    fn controls(&self) -> Control {
        Control::TARGET
    }

    fn can_start(&mut self, mob: &MobState) -> bool {
        if !mob.kind.is_hostile() {
            return false;
        }
        match mob.visible_player {
            Some((_, pos)) => {
                let range = mob.def().follow_range;
                mob.position.distance_sq(&pos) <= range * range
            }
            None => false,
        }
    }

    fn should_continue(&mut self, mob: &MobState) -> bool {
        // Keep the target while it exists and stays within an extended range.
        match mob.target {
            Some((_, pos)) => {
                let range = mob.def().follow_range + 4.0;
                mob.position.distance_sq(&pos) <= range * range
            }
            None => false,
        }
    }

    fn start(&mut self, mob: &mut MobState) {
        mob.target = mob.visible_player;
    }

    fn tick(&mut self, mob: &mut MobState) {
        // Refresh the target position from the latest sighting.
        if let Some(seen) = mob.visible_player {
            mob.target = Some(seen);
        }
    }

    fn stop(&mut self, mob: &mut MobState) {
        mob.target = None;
    }
}

/// Walks to and melee-attacks the current target (vanilla `MeleeAttackGoal`).
pub struct MeleeAttackGoal {
    /// Ticks between swings (vanilla ~20).
    cooldown: u32,
    swing_interval: u32,
}

impl MeleeAttackGoal {
    /// A melee goal swinging every `swing_interval` ticks.
    pub fn new(swing_interval: u32) -> Self {
        Self {
            cooldown: 0,
            swing_interval,
        }
    }

    /// Reach at which the mob can land a melee hit (box-dependent; ~2 blocks).
    const ATTACK_REACH_SQ: f64 = 4.0;
}

impl Goal for MeleeAttackGoal {
    fn controls(&self) -> Control {
        Control::MOVE
    }

    fn can_start(&mut self, mob: &MobState) -> bool {
        mob.target.is_some() && mob.def().attack_damage > 0.0
    }

    fn should_continue(&mut self, mob: &MobState) -> bool {
        mob.target.is_some()
    }

    fn tick(&mut self, mob: &mut MobState) {
        let Some((target_id, target_pos)) = mob.target else {
            return;
        };
        mob.look_at = Some(target_pos);
        mob.move_intent = Some(MoveIntent {
            target: target_pos,
            speed_multiplier: 1.0,
        });

        if self.cooldown > 0 {
            self.cooldown -= 1;
        }
        if mob.position.distance_sq(&target_pos) <= Self::ATTACK_REACH_SQ && self.cooldown == 0 {
            mob.attack = Some(target_id);
            self.cooldown = self.swing_interval;
        }
    }
}

/// Always looks at the current target or wander destination (vanilla
/// `LookAtEntityGoal`); a cheap cosmetic goal on the LOOK control.
pub struct LookAtTargetGoal;

impl Goal for LookAtTargetGoal {
    fn controls(&self) -> Control {
        Control::LOOK
    }

    fn can_start(&mut self, mob: &MobState) -> bool {
        mob.target.is_some()
    }

    fn tick(&mut self, mob: &mut MobState) {
        if let Some((_, pos)) = mob.target {
            mob.look_at = Some(pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob::MobKind;
    use velors_entity::NetworkId;

    fn hostile() -> MobState {
        MobState::new(MobKind::Zombie, Position::new(0.0, 64.0, 0.0))
    }

    #[test]
    fn wander_only_when_untargeted_and_produces_a_move() {
        let mut goal = WanderGoal::new(8.0, 0);
        let mut mob = MobState::new(MobKind::Cow, Position::new(0.0, 64.0, 0.0));
        assert!(goal.can_start(&mob));
        goal.tick(&mut mob);
        assert!(mob.move_intent.is_some(), "wander picks a destination");

        mob.target = Some((
            NetworkId {
                unique: 1,
                runtime: 1,
            },
            Position::new(5.0, 64.0, 5.0),
        ));
        assert!(!goal.can_start(&mob), "no wander while targeting");
    }

    #[test]
    fn targeting_picks_a_nearby_player_only_for_hostiles() {
        let mut goal = TargetNearestPlayerGoal;
        let id = NetworkId {
            unique: 9,
            runtime: 9,
        };

        let mut zombie = hostile();
        zombie.visible_player = Some((id, Position::new(3.0, 64.0, 0.0)));
        assert!(goal.can_start(&zombie));
        goal.start(&mut zombie);
        assert_eq!(zombie.target.map(|(i, _)| i), Some(id));

        // A far player is out of follow range.
        let mut far = hostile();
        far.visible_player = Some((id, Position::new(100.0, 64.0, 0.0)));
        assert!(!goal.can_start(&far));

        // Passive mobs never target.
        let mut cow = MobState::new(MobKind::Cow, Position::new(0.0, 64.0, 0.0));
        cow.visible_player = Some((id, Position::new(1.0, 64.0, 0.0)));
        assert!(!goal.can_start(&cow));
    }

    #[test]
    fn melee_attacks_only_within_reach_and_respects_cooldown() {
        let mut goal = MeleeAttackGoal::new(20);
        let id = NetworkId {
            unique: 2,
            runtime: 2,
        };
        let mut mob = hostile();

        // Target far away: approaches, no swing.
        mob.target = Some((id, Position::new(10.0, 64.0, 0.0)));
        goal.tick(&mut mob);
        assert!(mob.move_intent.is_some());
        assert!(mob.attack.is_none(), "too far to hit");

        // Target adjacent: swings once, then cools down.
        mob.clear_intents();
        mob.target = Some((id, Position::new(1.0, 64.0, 0.0)));
        goal.tick(&mut mob);
        assert_eq!(mob.attack, Some(id), "in reach, swings");
        mob.clear_intents();
        goal.tick(&mut mob);
        assert!(mob.attack.is_none(), "cooling down");
    }
}
