//! The 48 update contexts of vanilla `Orientation` and `ExperimentalRedstoneUtils`.
//!
//! Horizon copy, harmonized to Bedrock: Bedrock 1.21.50 has no
//! `minecraft:redstone_experiments` datapack feature, so no production
//! `LevelAccess` enables it and every production update context is `None`
//! (the non-experimental neighbour order Bedrock clients observe). The
//! orientation itself is only constructed when a level reports the
//! experiment enabled; [`Orientation::initial`] is the single owner of
//! that construction (random context, left side bias, then up/front
//! overrides in vanilla order) for both `Sim::initial_orientation` and
//! the collecting neighbour updater.
use super::{LevelAccess, Sim, query::axis_of};
use horizon_core::{
    geometry::{Axis, Direction},
    random::RandomSource,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideBias {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Orientation {
    up: Direction,
    front: Direction,
    side_bias: SideBias,
}

impl Orientation {
    pub fn new(up: Direction, front: Direction, side_bias: SideBias) -> Self {
        assert_ne!(axis_of(up), axis_of(front));
        Self {
            up,
            front,
            side_bias,
        }
    }
    pub fn index(self) -> usize {
        // Vanilla `ALL` iterates the front axis in `Axis` declaration
        // order (X, Y, Z), skipping the up axis: the first remaining
        // axis is bit 0, the second is bit 1. (The previous encoding
        // swapped the two for up on the X or Y axis, so `random`
        // mapped a given draw to a different context than vanilla
        // even though `index`/`from_index` round-tripped.)
        let front_axis = match (axis_of(self.up), axis_of(self.front)) {
            (Axis::X, Axis::Y) | (Axis::Y, Axis::X) | (Axis::Z, Axis::X) => 0,
            _ => 1,
        };
        // Direction.AxisDirection declares POSITIVE before NEGATIVE.
        let negative = usize::from(matches!(
            self.front,
            Direction::Down | Direction::North | Direction::West
        ));
        ((self.up as usize * 4 + ((front_axis * 2) | negative)) * 2)
            + usize::from(self.side_bias == SideBias::Right)
    }
    pub fn from_index(index: usize) -> Self {
        assert!(index < 48);
        let up = Direction::ALL[index / 8];
        // Front axes in `Axis` declaration order (X, Y, Z) with the
        // up axis skipped, matching vanilla `ALL` construction.
        let axis = match (axis_of(up), (index / 4) % 2) {
            (Axis::X, 0) => Axis::Y,
            (Axis::Y, 0) | (Axis::Z, 0) => Axis::X,
            (Axis::Z, _) => Axis::Y,
            _ => Axis::Z,
        };
        let negative = index & 2 != 0;
        let front = match (axis, negative) {
            (Axis::X, false) => Direction::East,
            (Axis::X, true) => Direction::West,
            (Axis::Y, false) => Direction::Up,
            (Axis::Y, true) => Direction::Down,
            (Axis::Z, false) => Direction::South,
            (Axis::Z, true) => Direction::North,
        };
        Self::new(
            up,
            front,
            if index & 1 == 0 {
                SideBias::Left
            } else {
                SideBias::Right
            },
        )
    }
    pub fn up(self) -> Direction {
        self.up
    }
    pub fn front(self) -> Direction {
        self.front
    }
    pub fn side_bias(self) -> SideBias {
        self.side_bias
    }
    pub fn side(self) -> Direction {
        let [x, y, z] = self.front.normal();
        let [u, v, w] = self.up.normal();
        // `front x up` is the right-hand side; front and up are
        // perpendicular unit axes (enforced by `new`), so the cross
        // product is always exactly one direction normal. Match it
        // directly instead of scanning `Direction::ALL` and unwrapping
        // on every call: `directions`/`horizontal_directions` sit on
        // the experimental evaluator's per-wire propagation path.
        let right = match [y * w - z * v, z * u - x * w, x * v - y * u] {
            [1, 0, 0] => Direction::East,
            [-1, 0, 0] => Direction::West,
            [0, 1, 0] => Direction::Up,
            [0, -1, 0] => Direction::Down,
            [0, 0, 1] => Direction::South,
            _ => Direction::North,
        };
        if self.side_bias == SideBias::Right {
            right
        } else {
            right.opposite()
        }
    }
    pub fn with_front(self, front: Direction) -> Self {
        let up = if front == self.up {
            self.front.opposite()
        } else if front == self.up.opposite() {
            self.front
        } else {
            self.up
        };
        Self::new(up, front, self.side_bias)
    }
    pub fn with_up(self, up: Direction) -> Self {
        let front = if up == self.front {
            self.up.opposite()
        } else if up == self.front.opposite() {
            self.up
        } else {
            self.front
        };
        Self::new(up, front, self.side_bias)
    }
    pub fn with_front_preserve_up(self, front: Direction) -> Self {
        if axis_of(front) == axis_of(self.up) {
            self
        } else {
            self.with_front(front)
        }
    }
    pub fn with_front_adjust_side_bias(self, front: Direction) -> Self {
        let next = self.with_front(front);
        if self.front == next.side() {
            next.with_mirror()
        } else {
            next
        }
    }
    pub fn with_side_bias(self, side_bias: SideBias) -> Self {
        Self { side_bias, ..self }
    }
    pub fn with_mirror(self) -> Self {
        self.with_side_bias(if self.side_bias == SideBias::Left {
            SideBias::Right
        } else {
            SideBias::Left
        })
    }
    pub fn directions(self) -> [Direction; 6] {
        let side = self.side();
        [
            self.front.opposite(),
            self.front,
            side,
            side.opposite(),
            self.up.opposite(),
            self.up,
        ]
    }
    pub fn horizontal_directions(self) -> [Direction; 4] {
        let side = self.side();
        [self.front.opposite(), self.front, side, side.opposite()]
    }
    pub fn vertical_directions(self) -> [Direction; 2] {
        [self.up.opposite(), self.up]
    }
    pub fn random(random: &mut impl RandomSource) -> Self {
        Self::from_index(random.next_int_bound(48).unwrap() as usize)
    }
    /// Vanilla initial context: a random orientation forced to the left
    /// side bias, then the caller's up and front overrides applied in
    /// that order. The one construction owner; callers must not rebuild
    /// this sequence locally.
    pub fn initial(
        random: &mut impl RandomSource,
        front: Option<Direction>,
        up: Option<Direction>,
    ) -> Self {
        let mut orientation = Self::random(random).with_side_bias(SideBias::Left);
        if let Some(up) = up {
            orientation = orientation.with_up(up);
        }
        if let Some(front) = front {
            orientation = orientation.with_front(front);
        }
        orientation
    }
    /// Bedrock boundary: without the redstone-experiments feature there
    /// is no orientation context at all, and no random draw is consumed.
    pub fn bedrock_initial(
        redstone_experiments: bool,
        random: &mut impl RandomSource,
        front: Option<Direction>,
        up: Option<Direction>,
    ) -> Option<Self> {
        redstone_experiments.then(|| Self::initial(random, front, up))
    }
}

impl<L: LevelAccess + ?Sized> Sim<'_, L> {
    pub fn initial_orientation(
        &mut self,
        front: Option<Direction>,
        up: Option<Direction>,
    ) -> Option<Orientation> {
        Orientation::bedrock_initial(self.level.redstone_experiments(), self.random(), front, up)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::random::LegacyRandom;

    #[test]
    fn all_48_contexts_round_trip_and_permute_directions() {
        for index in 0..48 {
            let orientation = Orientation::from_index(index);
            assert_eq!(orientation.index(), index);
            let mut directions = orientation.directions();
            directions.sort_by_key(|d| *d as usize);
            assert_eq!(directions, Direction::ALL);
            assert_eq!(
                orientation.horizontal_directions()[0],
                orientation.front().opposite()
            );
            assert_eq!(
                orientation.vertical_directions(),
                [orientation.up().opposite(), orientation.up()]
            );
            assert_eq!(orientation.with_mirror().with_mirror(), orientation);
        }
    }

    #[test]
    fn index_order_matches_vanilla_all_construction() {
        // Vanilla builds ALL as: up in Direction order, front axis in
        // Axis order (X, Y, Z) skipping the up axis, AxisDirection
        // POSITIVE before NEGATIVE, SideBias Left before Right. Pin
        // the first context of every front-axis block so a swapped
        // front-axis bit (which still round-trips) cannot regress:
        // `random` must map each draw to vanilla's context.
        let blocks = [
            (0, Direction::Down, Direction::East),
            (4, Direction::Down, Direction::South),
            (8, Direction::Up, Direction::East),
            (12, Direction::Up, Direction::South),
            (16, Direction::North, Direction::East),
            (20, Direction::North, Direction::Up),
            (24, Direction::South, Direction::East),
            (28, Direction::South, Direction::Up),
            (32, Direction::West, Direction::Up),
            (36, Direction::West, Direction::South),
            (40, Direction::East, Direction::Up),
            (44, Direction::East, Direction::South),
        ];
        for (index, up, front) in blocks {
            let orientation = Orientation::new(up, front, SideBias::Left);
            assert_eq!(orientation.index(), index, "{up:?}/{front:?}");
            assert_eq!(Orientation::from_index(index), orientation);
            // Within a block: +1 mirrors the bias, +2 negates front.
            assert_eq!(
                Orientation::from_index(index + 1).side_bias(),
                SideBias::Right
            );
            assert_eq!(Orientation::from_index(index + 2).front(), front.opposite());
        }
    }

    #[test]
    fn side_is_the_biased_hand_and_directions_keep_vanilla_order() {
        // Facing north with up up: right hand is east, left is west.
        let left = Orientation::new(Direction::Up, Direction::North, SideBias::Left);
        assert_eq!(left.side(), Direction::West);
        assert_eq!(
            left.directions(),
            [
                Direction::South,
                Direction::North,
                Direction::West,
                Direction::East,
                Direction::Down,
                Direction::Up,
            ]
        );
        assert_eq!(
            left.horizontal_directions(),
            [
                Direction::South,
                Direction::North,
                Direction::West,
                Direction::East,
            ]
        );
        let right = left.with_mirror();
        assert_eq!(right.side(), Direction::East);
        // Every context: side is perpendicular to front and up, and
        // mirroring the bias flips exactly the side.
        for index in 0..48 {
            let orientation = Orientation::from_index(index);
            let side = orientation.side();
            assert_ne!(axis_of(side), axis_of(orientation.front()));
            assert_ne!(axis_of(side), axis_of(orientation.up()));
            assert_eq!(orientation.with_mirror().side(), side.opposite());
        }
    }

    #[test]
    fn bedrock_gate_off_consumes_no_random_and_on_forces_left_bias() {
        let mut random = LegacyRandom::new(42);
        let state = random.state();
        assert_eq!(
            Orientation::bedrock_initial(
                false,
                &mut random,
                Some(Direction::North),
                Some(Direction::Up)
            ),
            None
        );
        assert_eq!(random.state(), state, "disabled experiments must not draw");
        let orientation = Orientation::bedrock_initial(
            true,
            &mut random,
            Some(Direction::North),
            Some(Direction::Up),
        )
        .unwrap();
        assert_eq!(orientation.side_bias(), SideBias::Left);
        assert_eq!(orientation.front(), Direction::North);
        assert_eq!(orientation.up(), Direction::Up);
    }
}
