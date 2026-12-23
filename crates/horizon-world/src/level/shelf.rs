//! `ShelfBlock` power changes and its `SideChainPartBlock` linking: up to
//! three powered wooden shelves facing the same way join into one chain.
//!
//! Horizon copy, harmonized at the Bedrock boundary: wooden shelves
//! postdate the Bedrock 1.21.50 block catalog, so there is no native
//! Bedrock shelf state or duplicate chain logic in `src/`. When the
//! prepared Horizon resources are attached, this module is reached
//! through the level hooks (`neighborChanged`, `onPlace`, and
//! `affectNeighborsAfterRemoval`) and its state writes, sounds, and game
//! events are the output. Without those resources no shelf state can be
//! represented, so no synthetic Bedrock caller is wired here.
use super::{
    LevelAccess, Sim,
    classes::Class,
    query::{clockwise, counter_clockwise, is_horizontal},
};
use crate::registry::BlockStateId;
use horizon_core::{geometry::Direction, position::BlockPos};
use std::collections::HashMap;

/// `SideChainPart`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Unconnected,
    Right,
    Center,
    Left,
}

impl Part {
    fn parse(text: &str) -> Self {
        match text {
            "right" => Self::Right,
            "center" => Self::Center,
            "left" => Self::Left,
            _ => Self::Unconnected,
        }
    }
    const fn name(self) -> &'static str {
        match self {
            Self::Unconnected => "unconnected",
            Self::Right => "right",
            Self::Center => "center",
            Self::Left => "left",
        }
    }
    const fn is_connection_towards(self, end: Self) -> bool {
        matches!(self, Self::Center) || self as u8 == end as u8
    }
    const fn is_chain_end(self) -> bool {
        !matches!(self, Self::Center)
    }
    const fn connected_to_the_right(self) -> Self {
        match self {
            Self::Unconnected | Self::Left => Self::Left,
            Self::Right | Self::Center => Self::Center,
        }
    }
    const fn connected_to_the_left(self) -> Self {
        match self {
            Self::Unconnected | Self::Right => Self::Right,
            Self::Center | Self::Left => Self::Center,
        }
    }
    const fn disconnected_from_the_right(self) -> Self {
        match self {
            Self::Unconnected | Self::Left => Self::Unconnected,
            Self::Right | Self::Center => Self::Right,
        }
    }
    const fn disconnected_from_the_left(self) -> Self {
        match self {
            Self::Unconnected | Self::Right => Self::Unconnected,
            Self::Center | Self::Left => Self::Left,
        }
    }
    /// This neighbour's part after linking to the shelf on the side
    /// `end` names. Idempotent: a neighbour already connected towards
    /// that shelf (the centre shelf was replaced, or removed without
    /// neighbour updates, while the ends kept their parts) must stay
    /// an end — applying `connected_to_the_*` again would promote it
    /// to `Center`, claiming a far-side connection that does not exist.
    const fn link_towards(self, end: Self) -> Self {
        if self.is_connection_towards(end) {
            self
        } else if matches!(end, Self::Left) {
            self.connected_to_the_right()
        } else {
            self.connected_to_the_left()
        }
    }
}

/// `SideChainPartBlock.Neighbors`: neighbours along the chain are read once
/// (the part is captured when first seen, as vanilla's cache does).
struct Neighbors {
    facing: Direction,
    center: BlockPos,
    cache: HashMap<BlockPos, Option<Part>>,
}

const MAX_CHAIN_LENGTH: usize = 3;

/// The cell `steps` along the chain from `center`, or `None` when that
/// step would leave the representable world. `BlockPos::offset` wraps
/// (Java `int` arithmetic), so a shelf on the `i32` edge would
/// otherwise chain to — and rewrite — a shelf on the opposite edge.
fn chain_pos(center: BlockPos, dir: Direction, steps: i32) -> Option<BlockPos> {
    let [dx, dy, dz] = dir.normal();
    let mut pos = center;
    for _ in 0..steps {
        pos = BlockPos::new(
            pos.x.checked_add(dx)?,
            pos.y.checked_add(dy)?,
            pos.z.checked_add(dz)?,
        );
    }
    Some(pos)
}

impl<L: LevelAccess + ?Sized> Sim<'_, L> {
    fn shelf_part(&self, state: BlockStateId) -> Part {
        Part::parse(self.b.table.text(state, self.b.props.side_chain))
    }
    /// `ShelfBlock.isConnectable`.
    fn shelf_connectable(&self, state: BlockStateId) -> bool {
        let b = self.b;
        // The open world's tag is authoritative once live features are
        // installed: a datapack may empty or extend
        // `#minecraft:wooden_shelves`, and reading only the prepared
        // vanilla tag here would silently ignore that override (the
        // single owner for that merge is `in_world_tag`). Without live
        // features the prepared tag is authoritative when present,
        // including an intentionally empty one. Only a wholly absent
        // tag export falls back to the copied `ShelfBlock` class
        // identity; otherwise a resource bundle without that one tag
        // would make every shelf silently unconnectable.
        let wooden_shelf = if b.live_features().is_some() {
            b.in_world_tag(state, "minecraft:wooden_shelves")
        } else {
            match b.tag("minecraft:wooden_shelves") {
                Some(tag) => b.in_set(state, tag),
                None => b.data(state).is(Class::Shelf),
            }
        };
        wooden_shelf
            && b.table.has(state, b.props.powered)
            && b.table.bool(state, b.props.powered)
    }
    fn chain_neighbor(
        &mut self,
        n: &mut Neighbors,
        left: bool,
        steps: i32,
    ) -> (BlockPos, Option<Part>) {
        // `ShelfBlock` is a horizontal-facing block: a corrupt
        // vertical facing has no left/right chain axis
        // (`clockwise(Up) == Up` would chain shelves vertically).
        if !is_horizontal(n.facing) {
            return (n.center, None);
        }
        let dir = if left {
            clockwise(n.facing)
        } else {
            counter_clockwise(n.facing)
        };
        let Some(pos) = chain_pos(n.center, dir, steps) else {
            return (n.center, None);
        };
        let part = *n.cache.entry(pos).or_insert_with(|| {
            let state = self.state(pos);
            (self.shelf_connectable(state) && self.b.facing(state) == n.facing)
                .then(|| self.shelf_part(state))
        });
        (pos, part)
    }
    /// `SideChainPartBlock.setPart`.
    fn shelf_set_part(&mut self, pos: BlockPos, part: Part) {
        let state = self.state(pos);
        if self.shelf_part(state) != part {
            let next = self
                .b
                .table
                .set_text(state, self.b.props.side_chain, part.name());
            self.set_block_and_update(pos, next);
        }
    }
    /// `SideChainPartBlock.getAllBlocksConnectedTo(...).size()`.
    fn shelf_chain_size(&mut self, pos: BlockPos) -> usize {
        let state = self.state(pos);
        if !self.shelf_connectable(state) {
            return 0;
        }
        let mut n = Neighbors {
            facing: self.b.facing(state),
            center: pos,
            cache: HashMap::new(),
        };
        let mut size = 1;
        for (left, end) in [(true, Part::Left), (false, Part::Right)] {
            for steps in 1..MAX_CHAIN_LENGTH as i32 {
                let (_, part) = self.chain_neighbor(&mut n, left, steps);
                if part.is_some_and(|p| p.is_connection_towards(end)) {
                    size += 1;
                }
                if part.is_none_or(Part::is_chain_end) {
                    break;
                }
            }
        }
        size
    }
    /// `SideChainPartBlock.updateNeighborsAfterPoweringDown`.
    pub(crate) fn shelf_after_powering_down(&mut self, pos: BlockPos, state: BlockStateId) {
        let mut n = Neighbors {
            facing: self.b.facing(state),
            center: pos,
            cache: HashMap::new(),
        };
        if let (at, Some(part)) = self.chain_neighbor(&mut n, true, 1) {
            self.shelf_set_part(at, part.disconnected_from_the_right());
        }
        if let (at, Some(part)) = self.chain_neighbor(&mut n, false, 1) {
            self.shelf_set_part(at, part.disconnected_from_the_left());
        }
    }
    /// `SideChainPartBlock.updateSelfAndNeighborsOnPoweringUp`.
    fn shelf_on_powering_up(&mut self, pos: BlockPos, state: BlockStateId, old: BlockStateId) {
        if !self.shelf_connectable(state) {
            return;
        }
        let updated_by_neighbor = self.shelf_part(state) != Part::Unconnected
            || self.shelf_connectable(old) && self.shelf_part(old) != Part::Unconnected;
        if updated_by_neighbor {
            return;
        }
        let mut n = Neighbors {
            facing: self.b.facing(state),
            center: pos,
            cache: HashMap::new(),
        };
        let (left_pos, left) = self.chain_neighbor(&mut n, true, 1);
        let (right_pos, right) = self.chain_neighbor(&mut n, false, 1);
        let on_left = if left.is_some() {
            self.shelf_chain_size(left_pos)
        } else {
            0
        };
        let on_right = if right.is_some() {
            self.shelf_chain_size(right_pos)
        } else {
            0
        };
        let mut own = Part::Unconnected;
        let mut length = 1;
        if on_left > 0 && length + on_left <= MAX_CHAIN_LENGTH {
            own = own.connected_to_the_left();
            if let Some(part) = left {
                self.shelf_set_part(left_pos, part.link_towards(Part::Left));
            }
            length += on_left;
        }
        if on_right > 0 && length + on_right <= MAX_CHAIN_LENGTH {
            own = own.connected_to_the_right();
            if let Some(part) = right {
                self.shelf_set_part(right_pos, part.link_towards(Part::Right));
            }
        }
        self.shelf_set_part(pos, own);
    }
    /// `ShelfBlock.onPlace`.
    pub(crate) fn shelf_on_place(&mut self, pos: BlockPos, state: BlockStateId, old: BlockStateId) {
        if self.b.table.bool(state, self.b.props.powered) {
            self.shelf_on_powering_up(pos, state, old);
        } else {
            self.shelf_after_powering_down(pos, state);
        }
    }
    /// `ShelfBlock.neighborChanged`.
    pub(crate) fn shelf_neighbor_changed(&mut self, pos: BlockPos, state: BlockStateId) {
        let b = self.b;
        let signal = self.has_neighbor_signal(pos);
        if b.table.bool(state, b.props.powered) == signal {
            return;
        }
        let mut next = b.table.set_bool(state, b.props.powered, signal);
        if !signal {
            next = b
                .table
                .set_text(next, b.props.side_chain, Part::Unconnected.name());
        }
        self.set_block_and_update(pos, next);
        let (sound, event) = if signal {
            ("minecraft:block.shelf.activate", "minecraft:block_activate")
        } else {
            (
                "minecraft:block.shelf.deactivate",
                "minecraft:block_deactivate",
            )
        };
        self.sound(pos, &sound.into(), 1.0, 1.0);
        self.game_event_state(pos, event, next);
    }
}

#[cfg(test)]
mod tests {
    use super::{Part, chain_pos};
    use horizon_core::{geometry::Direction, position::BlockPos};

    #[test]
    fn chain_steps_never_wrap_past_the_world_edge() {
        let edge = BlockPos::new(i32::MAX, 64, i32::MIN);
        assert_eq!(chain_pos(edge, Direction::East, 1), None);
        assert_eq!(chain_pos(edge, Direction::North, 1), None);
        assert_eq!(
            chain_pos(edge, Direction::West, 2),
            Some(BlockPos::new(i32::MAX - 2, 64, i32::MIN))
        );
        assert_eq!(
            chain_pos(BlockPos::new(0, 64, 0), Direction::South, 2),
            Some(BlockPos::new(0, 64, 2))
        );
    }

    #[test]
    fn part_names_round_trip_and_unknown_is_unconnected() {
        for part in [
            Part::Unconnected,
            Part::Right,
            Part::Center,
            Part::Left,
        ] {
            assert_eq!(Part::parse(part.name()), part);
        }
        assert_eq!(Part::parse(""), Part::Unconnected);
        assert_eq!(Part::parse("middle"), Part::Unconnected);
    }

    #[test]
    fn connecting_and_disconnecting_preserve_the_other_side() {
        // Building a three-shelf chain from either end promotes the
        // middle shelf to Center; removing either neighbour demotes it
        // to the end still connected on the other side.
        assert_eq!(Part::Unconnected.connected_to_the_left(), Part::Right);
        assert_eq!(Part::Right.connected_to_the_right(), Part::Center);
        assert_eq!(Part::Center.disconnected_from_the_left(), Part::Left);
        assert_eq!(Part::Center.disconnected_from_the_right(), Part::Right);

        assert_eq!(Part::Unconnected.connected_to_the_right(), Part::Left);
        assert_eq!(Part::Left.connected_to_the_left(), Part::Center);
        assert_eq!(Part::Left.disconnected_from_the_right(), Part::Unconnected);
        assert_eq!(Part::Right.disconnected_from_the_left(), Part::Unconnected);
    }

    #[test]
    fn chain_scan_connection_and_end_semantics() {
        assert!(Part::Center.is_connection_towards(Part::Left));
        assert!(Part::Center.is_connection_towards(Part::Right));
        assert!(Part::Left.is_connection_towards(Part::Left));
        assert!(!Part::Left.is_connection_towards(Part::Right));
        assert!(!Part::Unconnected.is_connection_towards(Part::Left));

        assert!(!Part::Center.is_chain_end());
        assert!(Part::Left.is_chain_end());
        assert!(Part::Right.is_chain_end());
        assert!(Part::Unconnected.is_chain_end());
    }

    #[test]
    fn relinking_an_already_connected_neighbour_keeps_it_an_end() {
        // Fresh links still promote as before.
        assert_eq!(Part::Unconnected.link_towards(Part::Left), Part::Left);
        assert_eq!(Part::Right.link_towards(Part::Left), Part::Center);
        assert_eq!(Part::Unconnected.link_towards(Part::Right), Part::Right);
        assert_eq!(Part::Left.link_towards(Part::Right), Part::Center);

        // Ends already pointing at the (replaced) centre shelf must
        // not be promoted to Center by linking to it again.
        assert_eq!(Part::Left.link_towards(Part::Left), Part::Left);
        assert_eq!(Part::Right.link_towards(Part::Right), Part::Right);
        assert_eq!(Part::Center.link_towards(Part::Left), Part::Center);
        assert_eq!(Part::Center.link_towards(Part::Right), Part::Center);
    }
}
