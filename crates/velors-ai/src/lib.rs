//! Mob AI for Velors: a goal-based behavior system, A* pathfinding, mob
//! definitions, and spawn rules.
//!
//! Phase 8 delivers the AI foundation: [`GoalSelector`] with priority + control
//! exclusivity ([`goal`]), reusable [`goals`] composed per mob in
//! [`behavior`], A* [`pathfind`]ing over a [`pathfind::NavGrid`], the first mob
//! set ([`mob`]), and spawn-eligibility rules ([`spawn`]). All AI is gated by
//! `[entities]` config at the tick-loop level; the loop (Phase 8 wiring) reads
//! each mob's intents after ticking its selector and applies them through
//! `velors-physics`.

#![deny(missing_docs)]

pub mod behavior;
pub mod goal;
pub mod goals;
pub mod mob;
pub mod pathfind;
pub mod spawn;

pub use behavior::{MobAi, build_ai, tick_ai};
pub use goal::{Control, Goal, GoalSelector};
pub use mob::{MobDef, MobKind, MobState, MoveIntent, Temperament};
pub use pathfind::{NavGrid, Node, Path, PathLimits, find_path};
pub use spawn::{SpawnCaps, SpawnCategory, SpawnConditions, can_spawn};
