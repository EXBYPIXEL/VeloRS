//! Output-signal notifications for block entities the caller owns.
//!
//! Horizon copy first: [`Behaviours::container_changed`] is
//! `BlockEntity.setChanged` and [`Behaviours::notify_written`] is the
//! update half of `Level.setBlock` for a state the caller already wrote
//! to storage. Bedrock harmonization: the live Bedrock server writes
//! cells into its own store first and then reports the changed cells, so
//! `notify_written` is the production entry point (`src/block_tick.rs`
//! drives it with `UPDATE_ALL` for queued changes and immediate source
//! flips); it must therefore run the whole `setBlock` update half that
//! the written state still determines — client notice, neighbour notice,
//! analog-output comparator notice, and neighbour/indirect shape
//! updates — in vanilla order. The replaced (old) state is gone by then, so the old-state
//! indirect shape pass and the old block as neighbour-notice source
//! cannot be replayed here; callers that know the old state must use
//! `set_block` instead. Container contents changes on the Bedrock side
//! drain through the redstone engine's comparator walk
//! (`block_entity_neighbors::bedrock_comparator_targets`), which is the
//! same `updateNeighbourForOutputSignal` scan `container_changed` runs
//! on a Horizon-shaped level.
use super::{Behaviours, LevelAccess, Ticks, flags};
use horizon_core::position::BlockPos;

impl Behaviours {
    /// `BlockEntity.setChanged`: a container at `pos` changed its contents, so
    /// comparators reading it (`Level.updateNeighbourForOutputSignal`) update.
    pub fn container_changed<L: LevelAccess + ?Sized>(
        &self,
        level: &mut L,
        ticks: &mut Ticks,
        pos: BlockPos,
    ) {
        let state = level.block_state(pos);
        if !self.is_air(state) {
            let block = self.block(state);
            self.sim(level, ticks)
                .update_neighbour_for_output_signal(pos, block);
        }
    }
}

/// Which parts of the `Level.setBlock` update half a written cell runs,
/// decided from the update flags alone (plus the level/state facts
/// vanilla gates on: side, analog output, bounds/loaded), in the order
/// vanilla runs them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WrittenUpdatePlan {
    /// `sendBlockUpdated`: `UPDATE_CLIENTS` set, and not a client-side
    /// write carrying `UPDATE_INVISIBLE` (the server still sends then).
    notify_clients: bool,
    /// `updateNeighborsAt`: server side only, `UPDATE_NEIGHBORS` set.
    notify_neighbors: bool,
    /// `updateNeighbourForOutputSignal` for a written state with an
    /// analog output, under the same gate as the neighbour notice.
    notify_output_signal: bool,
    /// Neighbour shape updates (direct, then indirect for the written
    /// state): both sides, unless `UPDATE_KNOWN_SHAPE` is set.
    update_shapes: bool,
    /// Flags the shape passes propagate: the caller's flags minus
    /// `UPDATE_NEIGHBORS | UPDATE_SUPPRESS_DROPS`, as in `setBlock`.
    neighbour_flags: i32,
}

fn written_update_plan(
    update_flags: i32,
    client_side: bool,
    analog_output: bool,
    admissible: bool,
) -> WrittenUpdatePlan {
    // `setBlock` refuses an out-of-bounds or unloaded cell before any
    // update runs; a caller-written cell there gets no update half
    // either, so neighbours inside the world are not woken by a write
    // vanilla would never have made.
    let notify_neighbors =
        admissible && update_flags & flags::UPDATE_NEIGHBORS != 0 && !client_side;
    WrittenUpdatePlan {
        notify_clients: admissible
            && update_flags & flags::UPDATE_CLIENTS != 0
            && (!client_side || update_flags & flags::UPDATE_INVISIBLE == 0),
        notify_neighbors,
        notify_output_signal: notify_neighbors && analog_output,
        update_shapes: admissible && update_flags & flags::UPDATE_KNOWN_SHAPE == 0,
        neighbour_flags: update_flags & !(flags::UPDATE_NEIGHBORS | flags::UPDATE_SUPPRESS_DROPS),
    }
}

impl Behaviours {
    /// The update half of `Level.setBlock` for a state the caller already
    /// wrote to storage (entity landing rules write blocks directly):
    /// the client notice, neighbour updates, the analog-output
    /// comparator notice, then neighbour shape updates, per `flags`.
    pub fn notify_written<L: LevelAccess + ?Sized>(
        &self,
        level: &mut L,
        ticks: &mut Ticks,
        pos: BlockPos,
        update_flags: i32,
    ) {
        let state = level.block_state(pos);
        let mut sim = self.sim(level, ticks);
        let plan = written_update_plan(
            update_flags,
            sim.level.is_client_side(),
            sim.has_analog_output(state),
            sim.is_in_valid_bounds(pos) && sim.level.is_loaded(pos),
        );
        // `setBlock` sends the client notice before any neighbour
        // notice, so clients see the written cell before its effects.
        if plan.notify_clients {
            sim.level.send_block_updated(pos);
        }
        if plan.notify_neighbors {
            let block = self.block(state);
            sim.update_neighbors_at(pos, block);
            if plan.notify_output_signal {
                sim.update_neighbour_for_output_signal(pos, block);
            }
        }
        if plan.update_shapes {
            sim.update_neighbour_shapes(
                state,
                pos,
                plan.neighbour_flags,
                flags::UPDATE_LIMIT - 1,
            );
            // `setBlock` also runs the written state's indirect shape
            // pass (only redstone wire overrides it); the replaced
            // state's pass is unrecoverable once the caller has written.
            sim.update_indirect_neighbour_shapes(
                state,
                pos,
                plan.neighbour_flags,
                flags::UPDATE_LIMIT - 1,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_all_notifies_neighbours_output_and_shapes() {
        // The live Bedrock drive: UPDATE_ALL (neighbours + clients).
        let plan = written_update_plan(flags::UPDATE_ALL, false, true, true);
        assert!(plan.notify_neighbors);
        assert!(plan.notify_output_signal);
        assert!(plan.update_shapes);
        // UPDATE_CLIENTS propagates into shape updates; UPDATE_NEIGHBORS
        // and UPDATE_SUPPRESS_DROPS never do.
        assert_eq!(plan.neighbour_flags, flags::UPDATE_CLIENTS);
        let plan = written_update_plan(
            flags::UPDATE_ALL | flags::UPDATE_SUPPRESS_DROPS | flags::UPDATE_MOVE_BY_PISTON,
            false,
            false,
            true,
        );
        assert!(!plan.notify_output_signal);
        assert_eq!(
            plan.neighbour_flags,
            flags::UPDATE_CLIENTS | flags::UPDATE_MOVE_BY_PISTON
        );
    }

    #[test]
    fn client_side_and_known_shape_gate_their_halves() {
        // A client's copy never runs neighbour/output notices, but
        // shape updates still run on both sides.
        let plan = written_update_plan(flags::UPDATE_ALL, true, true, true);
        assert!(!plan.notify_neighbors);
        assert!(!plan.notify_output_signal);
        assert!(plan.update_shapes);
        // UPDATE_KNOWN_SHAPE suppresses only the shape half.
        let plan = written_update_plan(
            flags::UPDATE_ALL | flags::UPDATE_KNOWN_SHAPE,
            false,
            true,
            true,
        );
        assert!(plan.notify_neighbors);
        assert!(plan.notify_output_signal);
        assert!(!plan.update_shapes);
        // No UPDATE_NEIGHBORS: no notices at all, shapes still update.
        let plan = written_update_plan(flags::UPDATE_CLIENTS, false, true, true);
        assert!(!plan.notify_neighbors);
        assert!(!plan.notify_output_signal);
        assert!(plan.update_shapes);
    }

    #[test]
    fn inadmissible_cell_runs_no_update_half() {
        // Out of bounds or unloaded: `setBlock` would have refused the
        // write, so even UPDATE_ALL on an analog-output state on the
        // server notifies nobody and updates no shapes.
        let plan = written_update_plan(flags::UPDATE_ALL, false, true, false);
        assert!(!plan.notify_clients);
        assert!(!plan.notify_neighbors);
        assert!(!plan.notify_output_signal);
        assert!(!plan.update_shapes);
    }

    #[test]
    fn update_clients_sends_client_notice_like_set_block() {
        // UPDATE_ALL carries UPDATE_CLIENTS: the written cell itself is
        // sent to clients, as `setBlock` does before neighbour notices.
        let plan = written_update_plan(flags::UPDATE_ALL, false, false, true);
        assert!(plan.notify_clients);
        // No UPDATE_CLIENTS: no client notice, neighbours still notified.
        let plan = written_update_plan(flags::UPDATE_NEIGHBORS, false, false, true);
        assert!(!plan.notify_clients);
        assert!(plan.notify_neighbors);
        // UPDATE_INVISIBLE suppresses the notice only on a client; the
        // server still sends it (mirrors `set_block_limit`).
        let plan = written_update_plan(
            flags::UPDATE_CLIENTS | flags::UPDATE_INVISIBLE,
            false,
            false,
            true,
        );
        assert!(plan.notify_clients);
        let plan = written_update_plan(
            flags::UPDATE_CLIENTS | flags::UPDATE_INVISIBLE,
            true,
            false,
            true,
        );
        assert!(!plan.notify_clients);
        // A plain client-side UPDATE_CLIENTS write still notifies.
        let plan = written_update_plan(flags::UPDATE_CLIENTS, true, false, true);
        assert!(plan.notify_clients);
    }
}
