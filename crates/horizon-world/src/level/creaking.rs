//! The creaking heart block (`CreakingHeartBlock`): its state follows the
//! pale oak logs on both ends of its axis and the `creaking_active`
//! environment attribute. The block entity (protector, particles, resin)
//! lives with the entities in the client.
use super::{Behaviours, LevelAccess, Sim, Ticks, update::rel, vanilla_environment};
use crate::registry::BlockStateId;
use horizon_core::{geometry::Direction, position::BlockPos};

/// `Direction.Axis.getDirections()`.
fn axis_directions(axis: &str) -> [Direction; 2] {
    match axis {
        "x" => [Direction::West, Direction::East],
        "z" => [Direction::North, Direction::South],
        _ => [Direction::Down, Direction::Up],
    }
}

/// Bedrock harmonization of `EnvironmentAttributes.CREAKING_ACTIVE`:
/// the day-timeline window itself is owned by
/// `environment_system::day_timeline` (sampled through the cached
/// vanilla system, as eyeblossom already does) — this adapter only
/// adds the Bedrock terms the Java attribute has no counterpart for:
/// a thunderstorm wakes hearts in the overworld at any hour, and
/// dimensions without the day timeline never wake them.
pub fn bedrock_creaking_active(overworld: bool, day_time: i64, thunder: bool) -> bool {
    overworld && (thunder || vanilla_environment(true).creaking_active(day_time))
}

/// The `#pale_oak_logs` tag members by Bedrock name (bare or
/// namespaced); a foreign namespace is not guessed vanilla.
pub fn bedrock_is_pale_oak_log(name: &str) -> bool {
    let short = match name.split_once(':') {
        Some(("minecraft", rest)) => rest,
        Some(_) => return false,
        None => name,
    };
    matches!(
        short,
        "pale_oak_log" | "pale_oak_wood" | "stripped_pale_oak_log" | "stripped_pale_oak_wood"
    )
}

/// `CreakingHeartBlock.hasRequiredLogs` over plain Bedrock facts:
/// `axis` is the heart's `pillar_axis`, `ends` the two neighbours on
/// that axis as (block name, their `pillar_axis`).
pub fn bedrock_heart_has_logs(axis: &str, ends: [(&str, &str); 2]) -> bool {
    let axis = match axis {
        "x" | "z" => axis,
        _ => "y",
    };
    ends.into_iter()
        .all(|(name, end_axis)| bedrock_is_pale_oak_log(name) && end_axis == axis)
}

/// The Bedrock heart `active` state: required logs on both ends and
/// `CREAKING_ACTIVE` (night window or thunderstorm, overworld only).
pub fn bedrock_heart_active(
    axis: &str,
    ends: [(&str, &str); 2],
    overworld: bool,
    day_time: i64,
    thunder: bool,
) -> bool {
    bedrock_heart_has_logs(axis, ends) && bedrock_creaking_active(overworld, day_time, thunder)
}

/// `CreakingHeartBlock.updateState`'s state choice: without its logs
/// the heart is `uprooted` whatever the hour; with them it is `awake`
/// while `CREAKING_ACTIVE` holds and `dormant` otherwise. This is a
/// full recompute, not a one-way exit from `uprooted`: losing a log
/// uproots an awake/dormant heart, and dawn/nightfall flip it between
/// `dormant` and `awake`.
pub fn bedrock_heart_state(has_logs: bool, active: bool) -> &'static str {
    match (has_logs, active) {
        (true, true) => "awake",
        (true, false) => "dormant",
        (false, _) => "uprooted",
    }
}

impl<L: LevelAccess + ?Sized> Sim<'_, L> {
    /// `EnvironmentAttributes.CREAKING_ACTIVE`: the overworld day timeline
    /// turns it on from 12600 to 23400.
    pub(crate) fn creaking_active(&self) -> bool {
        bedrock_creaking_active(
            self.level.dimension_type().has_timeline("minecraft:day"),
            self.level.day_time(),
            false,
        )
    }
    /// `CreakingHeartBlock.hasRequiredLogs`: pale oak logs along the axis.
    pub(crate) fn heart_has_required_logs(&self, state: BlockStateId, pos: BlockPos) -> bool {
        let b = self.b;
        let axis = b.table.text(state, b.props.axis);
        axis_directions(axis).into_iter().all(|d| {
            let neighbour = self.state(rel(pos, d));
            b.in_set(neighbour, &b.tags.pale_oak_logs)
                && b.table.text(neighbour, b.props.axis) == axis
        })
    }
    /// `CreakingHeartBlock.updateState`: recompute the state from the
    /// logs and the hour — `uprooted` without logs, else `awake` at
    /// night / `dormant` by day, in both directions.
    pub(crate) fn heart_update_state(&self, state: BlockStateId, pos: BlockPos) -> BlockStateId {
        let b = self.b;
        let next = bedrock_heart_state(
            self.heart_has_required_logs(state, pos),
            self.creaking_active(),
        );
        if b.table.text(state, b.props.creaking_heart_state) == next {
            state
        } else {
            b.table.set_text(state, b.props.creaking_heart_state, next)
        }
    }
    /// `CreakingHeartBlock.tick` (scheduled by `updateShape`).
    pub(crate) fn heart_tick(&mut self, state: BlockStateId, pos: BlockPos) {
        let next = self.heart_update_state(state, pos);
        if next != state {
            self.set_block_and_update(pos, next);
        }
    }
    /// `CreakingHeartBlock.getStateForPlacement` after the axis is set.
    pub(crate) fn heart_placement(&self, state: BlockStateId, pos: BlockPos) -> BlockStateId {
        self.heart_update_state(state, pos)
    }
}

impl Behaviours {
    /// `EnvironmentAttributes.CREAKING_ACTIVE` at the level's time.
    pub fn creaking_active<L: LevelAccess + ?Sized>(
        &self,
        level: &mut L,
        ticks: &mut Ticks,
    ) -> bool {
        self.sim(level, ticks).creaking_active()
    }
    /// `CreakingHeartBlock.hasRequiredLogs`.
    pub fn creaking_heart_has_logs<L: LevelAccess + ?Sized>(
        &self,
        level: &mut L,
        ticks: &mut Ticks,
        pos: BlockPos,
        state: BlockStateId,
    ) -> bool {
        self.sim(level, ticks).heart_has_required_logs(state, pos)
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn active_window_thunder_and_dimension() {
        assert!(!bedrock_creaking_active(true, 12599, false));
        assert!(bedrock_creaking_active(true, 12600, false));
        assert!(bedrock_creaking_active(true, 23400, false));
        assert!(!bedrock_creaking_active(true, 23401, false));
        assert!(bedrock_creaking_active(true, 6000, true));
        assert!(!bedrock_creaking_active(false, 18000, true));
        assert!(bedrock_creaking_active(true, 18000 + 24000, false));
        assert!(bedrock_creaking_active(true, -6000, false));
    }

    #[test]
    fn heart_state_recomputes_both_ways() {
        // With its logs: night wakes it, day puts it back to dormant.
        assert_eq!(bedrock_heart_state(true, true), "awake");
        assert_eq!(bedrock_heart_state(true, false), "dormant");
        // Losing a log uproots it even at night; logless never wakes.
        assert_eq!(bedrock_heart_state(false, true), "uprooted");
        assert_eq!(bedrock_heart_state(false, false), "uprooted");
    }

    #[test]
    fn logs_tag_axis_and_namespaces() {
        let log = ("minecraft:pale_oak_log", "y");
        assert!(bedrock_heart_has_logs("y", [log, ("stripped_pale_oak_wood", "y")]));
        assert!(bedrock_heart_has_logs(
            "x",
            [("pale_oak_wood", "x"), ("minecraft:stripped_pale_oak_log", "x")]
        ));
        assert!(!bedrock_heart_has_logs("y", [log, ("minecraft:pale_oak_log", "x")]));
        assert!(!bedrock_heart_has_logs("y", [log, ("minecraft:oak_log", "y")]));
        assert!(!bedrock_heart_has_logs("y", [log, ("custom:pale_oak_log", "y")]));
        // Unknown heart axis falls back to y, like `axis_directions`.
        assert!(bedrock_heart_has_logs("bogus", [log, log]));
        assert!(bedrock_heart_active("y", [log, log], true, 18000, false));
        assert!(!bedrock_heart_active("y", [log, log], true, 6000, false));
        assert!(bedrock_heart_active("y", [log, log], true, 6000, true));
    }
}
