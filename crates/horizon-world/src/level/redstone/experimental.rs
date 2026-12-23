//! `ExperimentalRedstoneWireEvaluator`: calculate first, then write and notify in
//! first-discovery order. A wire retains the orientation with which it was found.
//!
//! Bedrock harmonization: Bedrock 1.21.50 has no `redstone_experiments`
//! feature flag, so the production bridge leaves the gate off and the default
//! evaluator runs; this evaluator stays the Horizon copy for feature-enabled
//! worlds. The one piece both evaluators share — the incoming-signal scan —
//! is owned here (`incoming_signal`) and the default evaluator delegates to
//! it, so the live Bedrock wire path runs this module's scan. Wire power is
//! clamped to the Bedrock `redstone_signal` range 0..=15 at this boundary: a
//! corrupt stored value can never propagate or be written back out of range.
use super::*;
use crate::level::orientation::{Orientation, SideBias};
use std::collections::{HashMap, HashSet, VecDeque};

/// Incoming wire signal at `pos`: strongest neighbouring wire power (flat,
/// up over a conductor, or down past a non-conductor), minus one. Single
/// owner for both the default and experimental evaluators; `power` reads a
/// cell's wire power (0 for non-wire) and `conductor` its redstone-conductor
/// verdict. Result is clamped to 0..=14 (a 15-power neighbour feeds 14).
pub(super) fn incoming_signal(
    pos: BlockPos,
    power: impl Fn(BlockPos) -> i32,
    conductor: impl Fn(BlockPos) -> bool,
) -> i32 {
    let mut signal = 0;
    for direction in HORIZONTAL {
        let neighbor_pos = rel(pos, direction);
        signal = signal.max(power(neighbor_pos));
        let above_pos = above(pos);
        if conductor(neighbor_pos) && !conductor(above_pos) {
            signal = signal.max(power(above(neighbor_pos)));
        } else if !conductor(neighbor_pos) {
            signal = signal.max(power(below(neighbor_pos)));
        }
    }
    (signal - 1).clamp(0, 14)
}

#[derive(Default)]
struct Evaluator {
    off: VecDeque<BlockPos>,
    on: VecDeque<BlockPos>,
    // Membership mirrors of the two queues. `enqueue` runs for up to
    // twelve neighbours of every wire in the network this evaluator
    // recalculates in one pass, so testing membership with
    // `VecDeque::contains` made a whole-network update quadratic in
    // the number of queued wires. The sets preserve the exact queue
    // semantics: first-discovery order, a wire may sit in both queues
    // at once, and a wire popped from a queue may be queued again.
    off_queued: HashSet<BlockPos>,
    on_queued: HashSet<BlockPos>,
    indices: HashMap<BlockPos, usize>,
    wires: Vec<(BlockPos, i32, Orientation)>,
}
impl Evaluator {
    /// Queue `pos` to turn off unless already queued; true if queued.
    fn queue_off(&mut self, pos: BlockPos) -> bool {
        if self.off_queued.insert(pos) {
            self.off.push_back(pos);
            true
        } else {
            false
        }
    }
    /// Queue `pos` to turn on unless already queued; true if queued.
    fn queue_on(&mut self, pos: BlockPos) -> bool {
        if self.on_queued.insert(pos) {
            self.on.push_back(pos);
            true
        } else {
            false
        }
    }
    fn pop_off(&mut self) -> Option<BlockPos> {
        let pos = self.off.pop_front()?;
        self.off_queued.remove(&pos);
        Some(pos)
    }
    fn pop_on(&mut self) -> Option<BlockPos> {
        let pos = self.on.pop_front()?;
        self.on_queued.remove(&pos);
        Some(pos)
    }
    fn set_power(&mut self, pos: BlockPos, power: i32, orientation: Orientation) {
        // Bedrock `redstone_signal` range; corrupt stored power is clamped
        // here so it can neither propagate nor be written back out of range.
        let power = power.clamp(0, 15);
        if let Some(&index) = self.indices.get(&pos) {
            self.wires[index].1 = power;
        } else {
            self.indices.insert(pos, self.wires.len());
            self.wires.push((pos, power, orientation));
        }
    }
    fn power<L: LevelAccess + ?Sized>(&self, sim: &Sim<'_, L>, pos: BlockPos) -> i32 {
        self.indices
            .get(&pos)
            .map_or_else(|| sim.wire_power_of(sim.state(pos)), |&i| self.wires[i].1)
    }
    fn incoming<L: LevelAccess + ?Sized>(&self, sim: &Sim<'_, L>, pos: BlockPos) -> i32 {
        incoming_signal(
            pos,
            |p| self.power(sim, p),
            |p| sim.is_redstone_conductor(sim.state(p), p),
        )
    }
    fn enqueue<L: LevelAccess + ?Sized>(
        &mut self,
        sim: &Sim<'_, L>,
        pos: BlockPos,
        from_power: i32,
        orientation: Orientation,
        turn_off: bool,
    ) {
        if !sim.b.is_block(sim.state(pos), sim.b.named.redstone_wire) {
            return;
        }
        let power = self.power(sim, pos);
        if power < from_power - 1 && self.queue_on(pos) {
            self.set_power(pos, power, orientation);
        }
        if turn_off && power > from_power && self.queue_off(pos) {
            self.set_power(pos, power, orientation);
        }
    }
    fn propagate<L: LevelAccess + ?Sized>(
        &mut self,
        sim: &Sim<'_, L>,
        pos: BlockPos,
        power: i32,
        orientation: Orientation,
        turn_off: bool,
    ) {
        for direction in orientation.horizontal_directions() {
            self.enqueue(
                sim,
                rel(pos, direction),
                power,
                orientation.with_front(direction),
                turn_off,
            );
        }
        for vertical in orientation.vertical_directions() {
            let offset = rel(pos, vertical);
            let solid = sim.is_redstone_conductor(sim.state(offset), offset);
            for direction in orientation.horizontal_directions() {
                let neighbor = rel(pos, direction);
                if (vertical == Direction::Up && !solid)
                    || (vertical == Direction::Down
                        && !sim.is_redstone_conductor(sim.state(neighbor), neighbor))
                {
                    self.enqueue(
                        sim,
                        rel(offset, direction),
                        power,
                        orientation.with_front(direction),
                        turn_off,
                    );
                }
            }
        }
    }
    fn calculate<L: LevelAccess + ?Sized>(
        &mut self,
        sim: &Sim<'_, L>,
        initial: BlockPos,
        orientation: Orientation,
    ) {
        let state = sim.state(initial);
        if sim.b.is_block(state, sim.b.named.redstone_wire) {
            self.set_power(initial, sim.wire_power_of(state), orientation);
            self.queue_off(initial);
        } else {
            self.propagate(sim, initial, 0, orientation, true);
        }
        while let Some(pos) = self.pop_off() {
            let (_, old, orientation) = self.wires[self.indices[&pos]];
            let block = sim.wire_block_signal(pos);
            let new = block.max(self.incoming(sim, pos));
            let power = if new < old {
                if block > 0 {
                    self.queue_on(pos);
                }
                0
            } else {
                new
            };
            if power != old {
                self.set_power(pos, power, orientation);
            }
            self.propagate(sim, pos, power, orientation, old > new);
        }
        while let Some(pos) = self.pop_on() {
            let (_, old, orientation) = self.wires[self.indices[&pos]];
            let new = sim.wire_block_signal(pos).max(self.incoming(sim, pos));
            if new > old {
                self.set_power(pos, new, orientation);
            } else {
                assert_eq!(new, old, "Turning off wire while trying to turn it on");
            }
            self.propagate(sim, pos, new, orientation, false);
        }
    }
}

impl<L: LevelAccess + ?Sized> Sim<'_, L> {
    pub(super) fn experimental_wire_update(
        &mut self,
        pos: BlockPos,
        incoming: Option<Orientation>,
        update_shape: bool,
    ) {
        let orientation = incoming
            .unwrap_or_else(|| Orientation::random(self.random()))
            .with_up(Direction::Up)
            .with_side_bias(SideBias::Left);
        let mut evaluator = Evaluator::default();
        evaluator.calculate(self, pos, orientation);
        let mut changed = Vec::new();
        for (index, (pos, power, orientation)) in evaluator.wires.into_iter().enumerate() {
            let state = self.state(pos);
            if self.b.is_block(state, self.b.named.redstone_wire)
                && self.wire_power_of(state) != power
            {
                let flags = if update_shape && index == 0 {
                    2
                } else {
                    2 | 128
                };
                self.set_block(
                    pos,
                    self.b.table.set_int(state, self.b.props.power, power),
                    flags,
                );
                changed.push((pos, orientation));
            }
        }
        let wire = self.b.named.redstone_wire;
        for (pos, orientation) in changed {
            let state = self.state(pos);
            for direction in orientation.directions() {
                let connected = if axis_of(direction) == Axis::Y {
                    direction == Direction::Down
                } else {
                    self.wire_connected(state, direction)
                };
                if !connected {
                    continue;
                }
                let neighbor = rel(pos, direction);
                let neighbor_state = self.state(neighbor);
                let next = orientation.with_front_preserve_up(direction);
                self.neighbor_changed_full_oriented(
                    neighbor_state,
                    neighbor,
                    wire,
                    Some(next),
                    false,
                );
                if self.is_redstone_conductor(neighbor_state, neighbor) {
                    for other in next.directions() {
                        if other != direction.opposite() {
                            self.neighbor_changed_at_oriented(
                                rel(neighbor, other),
                                wire,
                                Some(next.with_front_preserve_up(other)),
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(
        powers: &[(BlockPos, i32)],
        conductors: &[BlockPos],
    ) -> i32 {
        incoming_signal(
            BlockPos::new(0, 64, 0),
            |p| {
                powers
                    .iter()
                    .find(|(pos, _)| *pos == p)
                    .map_or(0, |(_, power)| *power)
            },
            |p| conductors.contains(&p),
        )
    }

    #[test]
    fn incoming_signal_flat_up_down_and_clamp() {
        // Flat neighbour at full power feeds 14; nothing feeds 0.
        assert_eq!(scan(&[(BlockPos::new(1, 64, 0), 15)], &[]), 14);
        assert_eq!(scan(&[], &[]), 0);
        // Wire above a conductor neighbour is read when the cell above
        // the target is not a conductor...
        assert_eq!(
            scan(
                &[(BlockPos::new(1, 65, 0), 10)],
                &[BlockPos::new(1, 64, 0)]
            ),
            9
        );
        // ...but not when it is.
        assert_eq!(
            scan(
                &[(BlockPos::new(1, 65, 0), 10)],
                &[BlockPos::new(1, 64, 0), BlockPos::new(0, 65, 0)]
            ),
            0
        );
        // Wire below a non-conductor neighbour is read; below a
        // conductor it is not.
        assert_eq!(scan(&[(BlockPos::new(0, 63, 1), 7)], &[]), 6);
        assert_eq!(
            scan(
                &[(BlockPos::new(0, 63, 1), 7)],
                &[BlockPos::new(0, 64, 1)]
            ),
            0
        );
        // Corrupt stored power cannot push the result past 14.
        assert_eq!(scan(&[(BlockPos::new(-1, 64, 0), 99)], &[]), 14);
    }

    #[test]
    fn evaluator_power_is_clamped_and_first_orientation_kept() {
        let mut evaluator = Evaluator::default();
        let pos = BlockPos::new(0, 64, 0);
        let first = Orientation::random(&mut horizon_core::random::LegacyRandom::new(1));
        evaluator.set_power(pos, 99, first);
        assert_eq!(evaluator.wires[0].1, 15);
        evaluator.set_power(pos, -3, Orientation::random(&mut horizon_core::random::LegacyRandom::new(2)));
        assert_eq!(evaluator.wires.len(), 1);
        assert_eq!(evaluator.wires[0].1, 0);
        assert_eq!(evaluator.wires[0].2, first);
    }

    #[test]
    fn evaluator_queues_dedupe_in_order_and_allow_requeue_after_pop() {
        // Membership used to be a linear `VecDeque::contains` scan per
        // enqueue (quadratic over a whole wire network). The hash-set
        // mirrors must keep the queue semantics exactly: duplicates
        // are rejected without disturbing first-discovery order, the
        // on/off queues are independent (a wire turning off can also
        // be queued to turn back on), and a popped wire can be queued
        // again, as `calculate` relies on when a later neighbour
        // re-enqueues an already-processed wire.
        let mut evaluator = Evaluator::default();
        let a = BlockPos::new(0, 64, 0);
        let b = BlockPos::new(1, 64, 0);
        assert!(evaluator.queue_on(a));
        assert!(evaluator.queue_on(b));
        assert!(!evaluator.queue_on(a));
        assert!(evaluator.queue_off(a));
        assert!(!evaluator.queue_off(a));
        assert_eq!(evaluator.pop_on(), Some(a));
        assert!(evaluator.queue_on(a), "popped wire must re-queue");
        assert_eq!(evaluator.pop_on(), Some(b));
        assert_eq!(evaluator.pop_on(), Some(a));
        assert_eq!(evaluator.pop_on(), None);
        assert_eq!(evaluator.pop_off(), Some(a));
        assert!(evaluator.queue_off(a));
        assert_eq!(evaluator.pop_off(), Some(a));
        assert_eq!(evaluator.pop_off(), None);
    }
}
