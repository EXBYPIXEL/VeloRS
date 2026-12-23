//! Block-entity output-signal neighbour notifications.
//!
//! Horizon copy first: [`BlockEntityNeighbors`] is the copied subscriber
//! surface used by `Level.updateNeighbourForOutputSignal`, with vanilla
//! defaults when no subscriber is installed. Bedrock harmonization below
//! gives the live Bedrock redstone engine the same four-horizontal-side
//! comparator walk (direct reader, or reader behind one conductor) over
//! plain stored block facts, so that walk has one owner instead of a
//! second scan in the Bedrock caller.

use super::{BlockPos, BlockStateId};
use horizon_core::neighbour_update::NeighbourUpdate;

/// Notifications from the block entity comparator-invalidation walk.
/// Worlds without subscribers retain vanilla behaviour through these defaults.
pub trait BlockEntityNeighbors {
    /// A block entity changed beside this cell, after vanilla comparator processing.
    fn observe_block_entity_neighbor(
        &self,
        _pos: BlockPos,
        _state: BlockStateId,
        _neighbor: BlockPos,
    ) {
    }
    /// Whether this cell receives changes through an intervening conductor.
    fn receives_weak_changes(&self, _pos: BlockPos, _state: BlockStateId) -> bool {
        false
    }
}

/// Plain Bedrock facts about one cell in the output-signal walk, read
/// relative to the cell whose output it may be reading (`source`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BedrockOutputSignalCell {
    /// This cell is a comparator (any facing). Horizon/vanilla never
    /// follows the through-conductor step past a comparator, even one
    /// the caller's solid-block verdict calls solid: the far comparator
    /// re-reads only when this comparator's own output changes, after
    /// its delay, not when the container behind it changes.
    pub comparator: bool,
    /// This cell is a comparator whose back/input cell is `source`.
    pub comparator_reads_source: bool,
    /// This cell conducts an output signal through to the cell behind it
    /// (the Bedrock caller's solid-block verdict for the intervening cell).
    pub conductor: bool,
}

/// `origin` moved `steps` along a horizontal normal, or `None` past the
/// i32 coordinate edge (never wrapped).
fn stepped(
    origin: (i32, i32, i32),
    normal: [i32; 3],
    steps: i32,
) -> Option<(i32, i32, i32)> {
    Some((
        origin.0.checked_add(normal[0].checked_mul(steps)?)?,
        origin.1.checked_add(normal[1].checked_mul(steps)?)?,
        origin.2.checked_add(normal[2].checked_mul(steps)?)?,
    ))
}

/// Bedrock form of the `updateNeighbourForOutputSignal` comparator walk:
/// the comparators that must re-read when the block entity at `origin`
/// changed — a comparator directly beside it reading it, or a comparator
/// two cells away reading through one conductor. Only the four horizontal
/// sides are scanned (never above/below), in Horizon's output-signal
/// order; the result is sorted and deduplicated, matching the live
/// Bedrock engine's deterministic recompute order.
///
/// `cell(pos, source)` supplies the facts for the cell at `pos` relative
/// to the cell it would read from (`origin` for the adjacent cell, the
/// intervening cell for the far cell). The far cell is only queried when
/// the intervening cell is a non-comparator conductor.
pub fn bedrock_comparator_targets(
    origin: (i32, i32, i32),
    mut cell: impl FnMut((i32, i32, i32), (i32, i32, i32)) -> BedrockOutputSignalCell,
) -> Vec<(i32, i32, i32)> {
    let mut targets = Vec::new();
    for &direction in NeighbourUpdate::OutputSignal.directions() {
        // Checked steps: a cell past the i32 edge does not exist, so it
        // must not wrap around and query (or notify) the opposite side
        // of the world.
        let Some(near) = stepped(origin, direction.normal(), 1) else {
            continue;
        };
        let near_facts = cell(near, origin);
        if near_facts.comparator_reads_source {
            targets.push(near);
        }
        // `comparator_reads_source` by definition means this cell is a
        // comparator, so it must close the through-conductor branch
        // even if the redundant `comparator` flag was left unset:
        // vanilla's walk is comparator-branch XOR conductor-branch,
        // never both, or the far comparator would re-read through
        // the near one before the near one's own output changes.
        let near_is_comparator =
            near_facts.comparator || near_facts.comparator_reads_source;
        if !near_is_comparator && near_facts.conductor {
            let Some(far) = stepped(origin, direction.normal(), 2) else {
                continue;
            };
            let far_facts = cell(far, near);
            if far_facts.comparator_reads_source {
                targets.push(far);
            }
        }
    }
    targets.sort_unstable();
    targets.dedup();
    targets
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(
        comparator_reads_source: bool,
        conductor: bool,
    ) -> BedrockOutputSignalCell {
        BedrockOutputSignalCell {
            comparator: comparator_reads_source,
            comparator_reads_source,
            conductor,
        }
    }

    #[test]
    fn bedrock_walk_reads_direct_and_through_conductor_only_horizontally() {
        let origin = (10, 64, -3);
        let mut queried = Vec::new();
        let targets = bedrock_comparator_targets(origin, |pos, source| {
            queried.push((pos, source));
            match pos {
                // East: direct comparator reading the origin.
                (11, 64, -3) => cell(true, false),
                // North: conductor, comparator behind it reading it.
                (10, 64, -4) => cell(false, true),
                (10, 64, -6) => cell(true, false),
                // South: conductor, but the far comparator reads elsewhere.
                (10, 64, -2) => cell(false, true),
                (10, 64, -1) => cell(false, false),
                // West: neither reader nor conductor; far cell unqueried.
                (-1, 64, -3) | (9, 64, -3) => cell(false, false),
                other => panic!("unexpected query {other:?}"),
            }
        });
        // Sorted output, direct east + through-conductor north.
        assert_eq!(targets, vec![(10, 64, -6), (11, 64, -3)]);
        // No vertical cells, and no far query behind a non-conductor.
        assert!(queried.iter().all(|&(pos, _)| pos.1 == 64));
        assert!(!queried.iter().any(|&(pos, _)| pos == (8, 64, -3)));
        // Far cells are read relative to the intervening conductor.
        assert!(queried.contains(&((10, 64, -6), (10, 64, -4))));
    }

    #[test]
    fn bedrock_walk_never_reads_through_a_comparator() {
        // East of the origin sits a comparator the caller's solid
        // verdict calls a conductor, with another comparator behind it
        // reading it. Vanilla stops at the first comparator (reading
        // the origin or not): the far one must not be queried, let
        // alone notified, until the near one's own output changes.
        for reads_source in [true, false] {
            let mut queried = Vec::new();
            let targets = bedrock_comparator_targets((0, 64, 0), |pos, _| {
                queried.push(pos);
                if pos == (1, 64, 0) {
                    BedrockOutputSignalCell {
                        comparator: true,
                        comparator_reads_source: reads_source,
                        conductor: true,
                    }
                } else {
                    cell(false, false)
                }
            });
            assert_eq!(
                targets,
                if reads_source { vec![(1, 64, 0)] } else { vec![] }
            );
            assert!(!queried.contains(&(2, 64, 0)));
        }
    }

    #[test]
    fn bedrock_walk_reader_without_comparator_flag_still_blocks_through_read() {
        // Regression: a near cell reported as reading the source is a
        // comparator by definition, so even with the redundant
        // `comparator` flag unset and a conductor verdict set, the
        // walk must take the comparator branch only — the far
        // comparator behind it is neither queried nor notified.
        let mut queried = Vec::new();
        let targets = bedrock_comparator_targets((0, 64, 0), |pos, _| {
            queried.push(pos);
            if pos == (1, 64, 0) {
                BedrockOutputSignalCell {
                    comparator: false,
                    comparator_reads_source: true,
                    conductor: true,
                }
            } else {
                cell(true, true)
            }
        });
        assert!(targets.contains(&(1, 64, 0)));
        assert!(!targets.contains(&(2, 64, 0)));
        assert!(!queried.contains(&(2, 64, 0)));
    }

    #[test]
    fn bedrock_walk_at_coordinate_edge_does_not_wrap() {
        // East/north neighbours past i32::MAX / below i32::MIN do not
        // exist; the walk must not query the wrapped opposite side.
        let mut queried = Vec::new();
        let targets =
            bedrock_comparator_targets((i32::MAX, 64, i32::MIN), |pos, _| {
                queried.push(pos);
                cell(true, true)
            });
        assert!(targets
            .iter()
            .all(|&(x, _, z)| x != i32::MIN && z != i32::MAX));
        assert!(queried
            .iter()
            .all(|&(x, _, z)| x != i32::MIN && z != i32::MAX));
    }

    #[test]
    fn bedrock_walk_without_readers_notifies_nobody() {
        let targets = bedrock_comparator_targets((0, 0, 0), |_, _| cell(false, true));
        assert!(targets.is_empty());
    }
}
