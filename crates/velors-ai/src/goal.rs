//! The goal-based AI system: a priority-ordered set of behaviors with
//! mutually-exclusive control flags.
//!
//! Model mirrors vanilla's `GoalSelector` (Paper/Pumpkin): each goal declares
//! which controls it needs (movement, look, jump, target) and a priority.
//! Each tick the selector, in priority order, starts a goal whose controls are
//! all free and stops running goals whose controls a higher-priority goal has
//! claimed or that no longer want to run. Lower priority number = more
//! important (vanilla convention).

use crate::mob::MobState;

/// The mutually-exclusive controls a goal can hold (a small bitset).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Control(u8);

impl Control {
    /// Movement / pathfinding.
    pub const MOVE: Self = Self(0b0001);
    /// Head/body look direction.
    pub const LOOK: Self = Self(0b0010);
    /// Jump control.
    pub const JUMP: Self = Self(0b0100);
    /// Target selection.
    pub const TARGET: Self = Self(0b1000);

    /// The empty control set.
    pub const fn empty() -> Self {
        Self(0)
    }

    /// True when no controls are set.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// True when `self` and `other` share any control.
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

impl std::ops::BitOr for Control {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for Control {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// One AI behavior.
///
/// A goal is a small state machine driven by the selector: `can_start` gates
/// entry, `should_continue` gates staying active, and `tick` runs the behavior,
/// mutating the [`MobState`]. Implementors are `Send` so mobs can tick across
/// worker threads.
pub trait Goal: Send {
    /// The controls this goal needs while active.
    fn controls(&self) -> Control;
    /// Whether the goal may begin this tick.
    fn can_start(&mut self, mob: &MobState) -> bool;
    /// Whether an active goal should keep running (defaults to `can_start`).
    fn should_continue(&mut self, mob: &MobState) -> bool {
        // The default re-checks entry conditions; most goals override with a
        // cheaper "still valid" check.
        self.can_start(mob)
    }
    /// Called once when the goal becomes active.
    fn start(&mut self, _mob: &mut MobState) {}
    /// Called each tick while active.
    fn tick(&mut self, mob: &mut MobState);
    /// Called once when the goal stops.
    fn stop(&mut self, _mob: &mut MobState) {}
}

struct Entry {
    priority: u8,
    goal: Box<dyn Goal>,
    active: bool,
}

/// A mob's prioritized goal set.
///
/// Thread affinity: owned by the mob's entity; ticked on the AI/tick thread.
pub struct GoalSelector {
    entries: Vec<Entry>,
}

impl GoalSelector {
    /// An empty selector.
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Adds a goal at the given priority (lower = more important). Entries are
    /// kept sorted by priority so ticking is a single ordered pass.
    pub fn add(&mut self, priority: u8, goal: Box<dyn Goal>) {
        let at = self.entries.partition_point(|e| e.priority <= priority);
        self.entries.insert(
            at,
            Entry {
                priority,
                goal,
                active: false,
            },
        );
    }

    /// Number of goals.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when no goals are registered.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The controls currently held by active goals (for tests/introspection).
    pub fn active_controls(&self) -> Control {
        self.entries
            .iter()
            .filter(|e| e.active)
            .fold(Control::empty(), |acc, e| acc | e.goal.controls())
    }

    /// Runs one AI tick: resolves which goals are active (respecting control
    /// exclusivity and priority), then ticks the active ones.
    pub fn tick(&mut self, mob: &mut MobState) {
        // Stop active goals that no longer want to run.
        for entry in &mut self.entries {
            if entry.active && !entry.goal.should_continue(mob) {
                entry.goal.stop(mob);
                entry.active = false;
            }
        }

        // Controls held by still-active goals.
        let mut held = Control::empty();
        for entry in &self.entries {
            if entry.active {
                held |= entry.goal.controls();
            }
        }

        // Start higher-priority goals whose controls are free (preempting
        // lower-priority active goals that share a control).
        for i in 0..self.entries.len() {
            let controls = self.entries[i].goal.controls();
            if self.entries[i].active {
                continue;
            }
            if held.intersects(controls) {
                continue;
            }
            if self.entries[i].goal.can_start(mob) {
                // Preempt any lower-priority active goal sharing a control.
                for j in (i + 1)..self.entries.len() {
                    if self.entries[j].active
                        && self.entries[j].goal.controls().intersects(controls)
                    {
                        self.entries[j].goal.stop(mob);
                        self.entries[j].active = false;
                    }
                }
                self.entries[i].goal.start(mob);
                self.entries[i].active = true;
                held |= controls;
            }
        }

        // Tick active goals in priority order.
        for entry in &mut self.entries {
            if entry.active {
                entry.goal.tick(mob);
            }
        }
    }
}

impl Default for GoalSelector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A goal that is always allowed and counts its ticks.
    struct Counting {
        control: Control,
        can: bool,
        ticks: Arc<AtomicU32>,
    }

    impl Goal for Counting {
        fn controls(&self) -> Control {
            self.control
        }
        fn can_start(&mut self, _mob: &MobState) -> bool {
            self.can
        }
        fn tick(&mut self, _mob: &mut MobState) {
            self.ticks.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn mob() -> MobState {
        MobState::new(
            crate::mob::MobKind::Cow,
            velors_entity::Position::new(0.0, 64.0, 0.0),
        )
    }

    #[test]
    fn higher_priority_goal_wins_a_shared_control() {
        let high = Arc::new(AtomicU32::new(0));
        let low = Arc::new(AtomicU32::new(0));
        let mut selector = GoalSelector::new();
        selector.add(
            5,
            Box::new(Counting {
                control: Control::MOVE,
                can: true,
                ticks: Arc::clone(&low),
            }),
        );
        selector.add(
            1,
            Box::new(Counting {
                control: Control::MOVE,
                can: true,
                ticks: Arc::clone(&high),
            }),
        );
        let mut m = mob();
        selector.tick(&mut m);
        assert_eq!(high.load(Ordering::Relaxed), 1, "priority 1 runs");
        assert_eq!(low.load(Ordering::Relaxed), 0, "priority 5 blocked on MOVE");
        assert_eq!(selector.active_controls(), Control::MOVE);
    }

    #[test]
    fn goals_with_disjoint_controls_run_together() {
        let mover = Arc::new(AtomicU32::new(0));
        let looker = Arc::new(AtomicU32::new(0));
        let mut selector = GoalSelector::new();
        selector.add(
            1,
            Box::new(Counting {
                control: Control::MOVE,
                can: true,
                ticks: Arc::clone(&mover),
            }),
        );
        selector.add(
            2,
            Box::new(Counting {
                control: Control::LOOK,
                can: true,
                ticks: Arc::clone(&looker),
            }),
        );
        let mut m = mob();
        selector.tick(&mut m);
        assert_eq!(mover.load(Ordering::Relaxed), 1);
        assert_eq!(looker.load(Ordering::Relaxed), 1);
        assert_eq!(selector.active_controls(), Control::MOVE | Control::LOOK);
    }

    #[test]
    fn a_goal_that_cannot_start_stays_idle() {
        let ticks = Arc::new(AtomicU32::new(0));
        let mut selector = GoalSelector::new();
        selector.add(
            1,
            Box::new(Counting {
                control: Control::MOVE,
                can: false,
                ticks: Arc::clone(&ticks),
            }),
        );
        let mut m = mob();
        selector.tick(&mut m);
        selector.tick(&mut m);
        assert_eq!(ticks.load(Ordering::Relaxed), 0);
        assert_eq!(selector.active_controls(), Control::empty());
    }
}
