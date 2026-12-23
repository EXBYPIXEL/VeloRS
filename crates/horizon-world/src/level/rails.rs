//! Rails (`BaseRailBlock`, `RailState`, powered/activator rails) and
//! tripwires (`TripWireBlock`, `TripWireHookBlock`).
//!
//! The `Sim` implementation below is the Horizon copy. Bedrock's live
//! block-tick path stores only a short block name plus the integer
//! `rail_direction` state, so the plain-data entry points beside
//! [`RailShape`] harmonize that boundary onto the same shape vocabulary;
//! they are the sole owner of the Bedrock connection decision.
use super::{
    LevelAccess, LevelEvent, Sim,
    classes::Class,
    states::BlockId,
    update::{above, below, rel},
};
use crate::registry::BlockStateId;
use horizon_core::{
    geometry::{Aabb, Direction, Vec3},
    position::BlockPos,
    random::RandomSource,
};

/// `RailShape`: the track a rail lays, its `shape` property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailShape {
    NorthSouth,
    EastWest,
    AscendingEast,
    AscendingWest,
    AscendingNorth,
    AscendingSouth,
    SouthEast,
    SouthWest,
    NorthWest,
    NorthEast,
}
impl RailShape {
    /// The shape whose `shape` property value is `text`; north-south for any other.
    pub fn parse(text: &str) -> Self {
        match text {
            "east_west" => Self::EastWest,
            "ascending_east" => Self::AscendingEast,
            "ascending_west" => Self::AscendingWest,
            "ascending_north" => Self::AscendingNorth,
            "ascending_south" => Self::AscendingSouth,
            "south_east" => Self::SouthEast,
            "south_west" => Self::SouthWest,
            "north_west" => Self::NorthWest,
            "north_east" => Self::NorthEast,
            _ => Self::NorthSouth,
        }
    }
    /// The `shape` property value.
    pub fn name(self) -> &'static str {
        match self {
            Self::NorthSouth => "north_south",
            Self::EastWest => "east_west",
            Self::AscendingEast => "ascending_east",
            Self::AscendingWest => "ascending_west",
            Self::AscendingNorth => "ascending_north",
            Self::AscendingSouth => "ascending_south",
            Self::SouthEast => "south_east",
            Self::SouthWest => "south_west",
            Self::NorthWest => "north_west",
            Self::NorthEast => "north_east",
        }
    }
    fn is_slope(self) -> bool {
        matches!(
            self,
            Self::AscendingEast | Self::AscendingWest | Self::AscendingNorth | Self::AscendingSouth
        )
    }
    /// Bedrock `rail_direction` integer for this shape.
    pub fn bedrock_direction(self) -> i32 {
        match self {
            Self::NorthSouth => 0,
            Self::EastWest => 1,
            Self::AscendingEast => 2,
            Self::AscendingWest => 3,
            Self::AscendingNorth => 4,
            Self::AscendingSouth => 5,
            Self::SouthEast => 6,
            Self::SouthWest => 7,
            Self::NorthWest => 8,
            Self::NorthEast => 9,
        }
    }
}

fn bedrock_short_name(name: &str) -> Option<&str> {
    // Live Bedrock cell names may carry their state inline
    // (`minecraft:rail[rail_direction=6]`); identity is the name before
    // the state, while a foreign namespace stays foreign with or
    // without one.
    let name = name.split('[').next().unwrap_or(name);
    match name.split_once(':') {
        None => Some(name),
        Some(("minecraft", short)) => Some(short),
        Some(_) => None,
    }
}

/// Whether a Bedrock block name is one of the four rail blocks. Bare and
/// `minecraft:` spellings are accepted; a foreign namespace is never
/// guessed to be vanilla. Bedrock's powered rail is `golden_rail`, with
/// `powered_rail` retained as its Java/legacy alias.
pub fn bedrock_is_rail(name: &str) -> bool {
    matches!(
        bedrock_short_name(name),
        Some("rail" | "golden_rail" | "powered_rail" | "detector_rail" | "activator_rail")
    )
}

/// Bedrock rail shape from neighbour connections in `[north, south, west,
/// east]` order and which of those neighbours sit one block higher.
///
/// Only the plain rail can curve. Like Horizon's `rail_place`, the base
/// shape (curve, straight axis, or the retained junction axis) is chosen
/// first and `rail_slopes` then slopes only within that axis: a raised
/// neighbour perpendicular to the chosen axis, or beside a curve, does
/// not bend the rail toward it. When both ends of the chosen axis are
/// raised, Horizon's `rail_slopes` checks north then south (east then
/// west) and the second check overwrites the first, so the rail ascends
/// south (west) rather than flattening between the two raised ends. At a
/// junction the current straight axis is retained when it still connects;
/// an isolated rail likewise retains a straight current direction and
/// otherwise falls back to north-south. `current` is the stored Bedrock
/// `rail_direction`.
pub fn bedrock_rail_shape(
    name: &str,
    connected: [bool; 4],
    raised: [bool; 4],
    current: i32,
) -> RailShape {
    let count = connected.iter().filter(|&&c| c).count();
    if count == 0 {
        return if current == 1 {
            RailShape::EastWest
        } else {
            RailShape::NorthSouth
        };
    }
    let raised_connected = [
        raised[0] && connected[0],
        raised[1] && connected[1],
        raised[2] && connected[2],
        raised[3] && connected[3],
    ];
    // Base shape first, as in Horizon's `rail_place`: a plain rail with
    // exactly two perpendicular connections curves, a junction retains
    // the current straight axis, and anything else takes the axis it
    // connects along.
    let curve = if bedrock_short_name(name) == Some("rail") && count == 2 {
        match connected {
            [false, true, false, true] => Some(RailShape::SouthEast),
            [false, true, true, false] => Some(RailShape::SouthWest),
            [true, false, true, false] => Some(RailShape::NorthWest),
            [true, false, false, true] => Some(RailShape::NorthEast),
            _ => None,
        }
    } else {
        None
    };
    let mut shape = match curve {
        Some(curve) => curve,
        None if connected[0] || connected[1] => {
            if (connected[2] || connected[3]) && current == 1 {
                RailShape::EastWest
            } else {
                RailShape::NorthSouth
            }
        }
        None => RailShape::EastWest,
    };
    // Horizon's `rail_slopes` then slopes only within the base axis,
    // overwriting within it: north then south, east then west. A rail
    // raised at both ends therefore ascends south/west; it does not
    // flatten (the old opposite-raised guard disconnected it from both
    // raised ends), and a raised perpendicular neighbour or a curve's
    // raised end never bends the rail off its base shape.
    if shape == RailShape::NorthSouth {
        if raised_connected[0] {
            shape = RailShape::AscendingNorth;
        }
        if raised_connected[1] {
            shape = RailShape::AscendingSouth;
        }
    }
    if shape == RailShape::EastWest {
        if raised_connected[3] {
            shape = RailShape::AscendingEast;
        }
        if raised_connected[2] {
            shape = RailShape::AscendingWest;
        }
    }
    shape
}

/// Bedrock `rail_direction` integer from neighbour connections; see
/// [`bedrock_rail_shape`] for the decision.
pub fn bedrock_rail_direction(
    name: &str,
    connected: [bool; 4],
    raised: [bool; 4],
    current: i32,
) -> i32 {
    bedrock_rail_shape(name, connected, raised, current).bedrock_direction()
}

/// Exits a powered/activator rail conducts through, as `(offset,
/// also-check-one-below)` pairs. This is the Bedrock-integer form of
/// Horizon's `powered_rail_find`: flat exits check the same level and one
/// below (descending track); an ascending rail's low exit does the same,
/// while its high exit is one up with no below check. Curve ids (plain
/// rail only) and corrupt ids conduct nowhere.
pub fn bedrock_rail_power_exits(direction: i64) -> &'static [((i32, i32, i32), bool)] {
    match direction {
        0 => &[((0, 0, -1), true), ((0, 0, 1), true)],
        1 => &[((-1, 0, 0), true), ((1, 0, 0), true)],
        2 => &[((-1, 0, 0), true), ((1, 1, 0), false)],
        3 => &[((1, 0, 0), true), ((-1, 1, 0), false)],
        4 => &[((0, 0, 1), true), ((0, 1, -1), false)],
        5 => &[((0, 0, -1), true), ((0, 1, 1), false)],
        _ => &[],
    }
}

/// Axis of a Bedrock `rail_direction`: `Some(true)` is east-west
/// (including ascending east/west), `Some(false)` is north-south
/// (including ascending north/south), and `None` is a curve/corrupt id.
/// Horizon's `powered_rail_same_with_power` refuses a neighbour on the
/// perpendicular axis.
pub fn bedrock_rail_direction_axis(direction: i64) -> Option<bool> {
    match direction {
        1 | 2 | 3 => Some(true),
        0 | 4 | 5 => Some(false),
        _ => None,
    }
}

/// Whether powered-rail power can conduct between two Bedrock
/// `rail_direction` values. Same axis only; curve/corrupt conducts nowhere.
pub fn bedrock_rail_directions_conduct(a: i64, b: i64) -> bool {
    match (
        bedrock_rail_direction_axis(a),
        bedrock_rail_direction_axis(b),
    ) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// `RailState`.
struct Rail {
    pos: BlockPos,
    state: BlockStateId,
    straight: bool,
    connections: Vec<BlockPos>,
}

impl<L: LevelAccess + ?Sized> Sim<'_, L> {
    pub(crate) fn rail_shape(&self, state: BlockStateId) -> &str {
        self.b.table.text(state, self.b.props.shape)
    }
    fn is_rail(&self, state: BlockStateId) -> bool {
        self.b.in_set(state, &self.b.tags.rails) && self.b.instance_of(state, Class::BaseRail)
    }
    fn is_rail_at(&self, pos: BlockPos) -> bool {
        self.is_rail(self.state(pos))
    }
    fn rail_connections(pos: BlockPos, shape: RailShape) -> Vec<BlockPos> {
        let (n, s, w, e) = (
            rel(pos, Direction::North),
            rel(pos, Direction::South),
            rel(pos, Direction::West),
            rel(pos, Direction::East),
        );
        match shape {
            RailShape::NorthSouth => vec![n, s],
            RailShape::EastWest => vec![w, e],
            RailShape::AscendingEast => vec![w, above(e)],
            RailShape::AscendingWest => vec![above(w), e],
            RailShape::AscendingNorth => vec![above(n), s],
            RailShape::AscendingSouth => vec![n, above(s)],
            RailShape::SouthEast => vec![e, s],
            RailShape::SouthWest => vec![w, s],
            RailShape::NorthWest => vec![w, n],
            RailShape::NorthEast => vec![e, n],
        }
    }
    fn rail_new(&self, pos: BlockPos, state: BlockStateId) -> Rail {
        let shape = RailShape::parse(self.rail_shape(state));
        let flexible = self.b.data(state).is(Class::Rail);
        let (shape, flexible) = if self.level.has_rail_hook() {
            (
                self.level.adjust_rail_direction(pos, state, shape),
                self.level.adjust_rail_flexible(pos, state, flexible),
            )
        } else {
            (shape, flexible)
        };
        Rail {
            pos,
            state,
            straight: !flexible,
            connections: Self::rail_connections(pos, shape),
        }
    }
    fn rail_get(&self, pos: BlockPos) -> Option<Rail> {
        for test in [pos, above(pos), below(pos)] {
            let state = self.state(test);
            if self.is_rail(state) {
                return Some(self.rail_new(test, state));
            }
        }
        None
    }
    fn rail_has_connection(rail: &Rail, pos: BlockPos) -> bool {
        rail.connections
            .iter()
            .any(|c| c.x == pos.x && c.z == pos.z)
    }
    fn rail_remove_soft_connections(&self, rail: &mut Rail) {
        let mut i = 0;
        while i < rail.connections.len() {
            match self.rail_get(rail.connections[i]) {
                Some(other) if Self::rail_has_connection(&other, rail.pos) => {
                    rail.connections[i] = other.pos;
                    i += 1;
                }
                _ => {
                    rail.connections.remove(i);
                }
            }
        }
    }
    fn rail_can_connect_to(rail: &Rail, other: &Rail) -> bool {
        Self::rail_has_connection(rail, other.pos) || rail.connections.len() != 2
    }
    fn rail_has_neighbor_rail(&self, rail: &Rail, pos: BlockPos) -> bool {
        match self.rail_get(pos) {
            Some(mut neighbour) => {
                self.rail_remove_soft_connections(&mut neighbour);
                Self::rail_can_connect_to(&neighbour, rail)
            }
            None => false,
        }
    }
    fn rail_count_potential_connections(&self, pos: BlockPos) -> i32 {
        super::update::HORIZONTAL
            .into_iter()
            .filter(|d| {
                let p = rel(pos, *d);
                self.is_rail_at(p) || self.is_rail_at(above(p)) || self.is_rail_at(below(p))
            })
            .count() as i32
    }
    /// `RailState`'s slope step for the rail `state` at `pos`, unless it can't make slopes
    /// (`IBaseRailBlockExtension.canMakeSlopes`).
    fn rail_slopes(
        &self,
        pos: BlockPos,
        state: BlockStateId,
        shape: Option<RailShape>,
    ) -> Option<RailShape> {
        if self.level.has_rail_hook() && !self.level.adjust_rail_can_make_slopes(pos, state, true) {
            return shape;
        }
        let (n, s, w, e) = (
            rel(pos, Direction::North),
            rel(pos, Direction::South),
            rel(pos, Direction::West),
            rel(pos, Direction::East),
        );
        let mut shape = shape;
        if shape == Some(RailShape::NorthSouth) {
            if self.is_rail_at(above(n)) {
                shape = Some(RailShape::AscendingNorth);
            }
            if self.is_rail_at(above(s)) {
                shape = Some(RailShape::AscendingSouth);
            }
        }
        if shape == Some(RailShape::EastWest) {
            if self.is_rail_at(above(e)) {
                shape = Some(RailShape::AscendingEast);
            }
            if self.is_rail_at(above(w)) {
                shape = Some(RailShape::AscendingWest);
            }
        }
        shape
    }
    /// `state` with `shape` (`state` itself when its `shape` property lacks that value), or none
    /// when the rail refuses the shape (`IBaseRailBlockExtension.isValidRailShape`): the caller
    /// then keeps the rail's state and connections as they were.
    fn rail_set_shape(&self, state: BlockStateId, shape: RailShape) -> Option<BlockStateId> {
        let shaped = self
            .b
            .table
            .with_text(state, self.b.props.shape, shape.name());
        if self.level.has_rail_hook()
            && !self
                .level
                .adjust_rail_valid_shape(state, shape, shaped.is_some())
        {
            return None;
        }
        Some(shaped.unwrap_or(state))
    }
    fn rail_connect_to(&mut self, rail: &mut Rail, other_pos: BlockPos) {
        rail.connections.push(other_pos);
        let pos = rail.pos;
        let n = Self::rail_has_connection(rail, rel(pos, Direction::North));
        let s = Self::rail_has_connection(rail, rel(pos, Direction::South));
        let w = Self::rail_has_connection(rail, rel(pos, Direction::West));
        let e = Self::rail_has_connection(rail, rel(pos, Direction::East));
        let mut shape = None;
        if n || s {
            shape = Some(RailShape::NorthSouth);
        }
        if w || e {
            shape = Some(RailShape::EastWest);
        }
        if !rail.straight {
            if s && e && !n && !w {
                shape = Some(RailShape::SouthEast);
            }
            if s && w && !n && !e {
                shape = Some(RailShape::SouthWest);
            }
            if n && w && !s && !e {
                shape = Some(RailShape::NorthWest);
            }
            if n && e && !s && !w {
                shape = Some(RailShape::NorthEast);
            }
        }
        let shape = self
            .rail_slopes(pos, rail.state, shape)
            .unwrap_or(RailShape::NorthSouth);
        let Some(state) = self.rail_set_shape(rail.state, shape) else {
            // A refused shape keeps the rail as it was, without the new connection.
            rail.connections.pop();
            return;
        };
        rail.state = state;
        self.set_block_and_update(pos, rail.state);
    }
    /// `RailState.place`; returns the resulting state.
    fn rail_place(
        &mut self,
        pos: BlockPos,
        state: BlockStateId,
        has_signal: bool,
        first: bool,
        default: RailShape,
    ) -> BlockStateId {
        let mut rail = self.rail_new(pos, state);
        let n = self.rail_has_neighbor_rail(&rail, rel(pos, Direction::North));
        let s = self.rail_has_neighbor_rail(&rail, rel(pos, Direction::South));
        let w = self.rail_has_neighbor_rail(&rail, rel(pos, Direction::West));
        let e = self.rail_has_neighbor_rail(&rail, rel(pos, Direction::East));
        let mut shape = None;
        let ns = n || s;
        let we = w || e;
        if ns && !we {
            shape = Some(RailShape::NorthSouth);
        }
        if we && !ns {
            shape = Some(RailShape::EastWest);
        }
        let (se, sw, ne, nw) = (s && e, s && w, n && e, n && w);
        if !rail.straight {
            if se && !n && !w {
                shape = Some(RailShape::SouthEast);
            }
            if sw && !n && !e {
                shape = Some(RailShape::SouthWest);
            }
            if nw && !s && !e {
                shape = Some(RailShape::NorthWest);
            }
            if ne && !s && !w {
                shape = Some(RailShape::NorthEast);
            }
        }
        if shape.is_none() {
            if ns && we {
                shape = Some(default);
            } else if ns {
                shape = Some(RailShape::NorthSouth);
            } else if we {
                shape = Some(RailShape::EastWest);
            }
            if !rail.straight {
                if has_signal {
                    for (cond, s) in [
                        (se, RailShape::SouthEast),
                        (sw, RailShape::SouthWest),
                        (ne, RailShape::NorthEast),
                        (nw, RailShape::NorthWest),
                    ] {
                        if cond {
                            shape = Some(s);
                        }
                    }
                } else {
                    for (cond, s) in [
                        (nw, RailShape::NorthWest),
                        (ne, RailShape::NorthEast),
                        (sw, RailShape::SouthWest),
                        (se, RailShape::SouthEast),
                    ] {
                        if cond {
                            shape = Some(s);
                        }
                    }
                }
            }
        }
        let shape = self.rail_slopes(pos, rail.state, shape).unwrap_or(default);
        // A refused shape keeps the state and the connections the rail already lays.
        if let Some(state) = self.rail_set_shape(rail.state, shape) {
            rail.connections = Self::rail_connections(pos, shape);
            rail.state = state;
        }
        if first || self.state(pos) != rail.state {
            self.set_block_and_update(pos, rail.state);
            for i in 0..rail.connections.len() {
                if let Some(mut neighbour) = self.rail_get(rail.connections[i]) {
                    self.rail_remove_soft_connections(&mut neighbour);
                    if Self::rail_can_connect_to(&neighbour, &rail) {
                        self.rail_connect_to(&mut neighbour, rail.pos);
                    }
                }
            }
        }
        rail.state
    }
    fn rail_update_dir(&mut self, pos: BlockPos, state: BlockStateId, first: bool) -> BlockStateId {
        // BaseRailBlock.updateDir: a client keeps the shape the server sent.
        if self.level.is_client_side() {
            return state;
        }
        let current = RailShape::parse(self.rail_shape(state));
        let signal = self.has_neighbor_signal(pos);
        self.rail_place(pos, state, signal, first, current)
    }
    /// `BaseRailBlock.updateState(state, level, pos, movedByPiston)`.
    pub(crate) fn rail_update_state(
        &mut self,
        pos: BlockPos,
        state: BlockStateId,
        moved: bool,
    ) -> BlockStateId {
        let state = self.rail_update_dir(pos, state, true);
        if !self.b.data(state).is(Class::Rail) {
            let block = self.b.block(state);
            self.neighbor_changed_full(state, pos, block, moved);
        }
        state
    }
    pub(crate) fn rail_neighbor_changed(
        &mut self,
        pos: BlockPos,
        state: BlockStateId,
        changed: BlockId,
        moved: bool,
    ) {
        let b = self.b;
        // BaseRailBlock.neighborChanged: only the server bends, drops or powers a rail.
        if self.level.is_client_side() || !b.is_block(self.state(pos), b.block(state)) {
            return;
        }
        let shape = RailShape::parse(self.rail_shape(state));
        let support = |sim: &Self, p: BlockPos| sim.can_support_rigid_block(p);
        let remove = !support(self, below(pos))
            || match shape {
                RailShape::AscendingEast => !support(self, rel(pos, Direction::East)),
                RailShape::AscendingWest => !support(self, rel(pos, Direction::West)),
                RailShape::AscendingNorth => !support(self, rel(pos, Direction::North)),
                RailShape::AscendingSouth => !support(self, rel(pos, Direction::South)),
                _ => false,
            };
        if remove {
            self.drop_resources(state, pos);
            self.remove_block(pos, moved);
            return;
        }
        let data = b.data(state);
        if data.is(Class::PoweredRail) {
            self.powered_rail_update(pos, state);
        } else if data.is(Class::Rail) {
            let changed_default = b.default_of(changed);
            if self.is_signal_source_default(changed_default)
                && self.rail_count_potential_connections(pos) == 3
            {
                self.rail_update_dir(pos, state, false);
            }
        }
    }
    fn is_signal_source_default(&self, state: BlockStateId) -> bool {
        self.b
            .has_flag(state, super::data::state_flags::SIGNAL_SOURCE)
    }
    fn powered_rail_update(&mut self, pos: BlockPos, state: BlockStateId) {
        let b = self.b;
        let powered = b.table.bool(state, b.props.powered);
        let should = self.has_neighbor_signal(pos)
            || self.powered_rail_find(pos, state, true, 0)
            || self.powered_rail_find(pos, state, false, 0);
        if should != powered {
            self.set_block_and_update(pos, b.table.set_bool(state, b.props.powered, should));
            let block = b.block(state);
            self.update_neighbors_at(below(pos), block);
            if RailShape::parse(self.rail_shape(state)).is_slope() {
                self.update_neighbors_at(above(pos), block);
            }
        }
    }
    fn powered_rail_find(
        &self,
        pos: BlockPos,
        state: BlockStateId,
        forward: bool,
        depth: i32,
    ) -> bool {
        if depth >= 8 {
            return false;
        }
        let (mut x, mut y, mut z) = (pos.x, pos.y, pos.z);
        let mut check_below = true;
        let mut shape = RailShape::parse(self.rail_shape(state));
        match shape {
            RailShape::NorthSouth => z += if forward { 1 } else { -1 },
            RailShape::EastWest => x += if forward { -1 } else { 1 },
            RailShape::AscendingEast => {
                if forward {
                    x -= 1;
                } else {
                    x += 1;
                    y += 1;
                    check_below = false;
                }
                shape = RailShape::EastWest;
            }
            RailShape::AscendingWest => {
                if forward {
                    x -= 1;
                    y += 1;
                    check_below = false;
                } else {
                    x += 1;
                }
                shape = RailShape::EastWest;
            }
            RailShape::AscendingNorth => {
                if forward {
                    z += 1;
                } else {
                    z -= 1;
                    y += 1;
                    check_below = false;
                }
                shape = RailShape::NorthSouth;
            }
            RailShape::AscendingSouth => {
                if forward {
                    z += 1;
                    y += 1;
                    check_below = false;
                } else {
                    z -= 1;
                }
                shape = RailShape::NorthSouth;
            }
            _ => {}
        }
        let block = self.b.block(state);
        self.powered_rail_same_with_power(BlockPos::new(x, y, z), block, forward, depth, shape)
            || (check_below
                && self.powered_rail_same_with_power(
                    BlockPos::new(x, y - 1, z),
                    block,
                    forward,
                    depth,
                    shape,
                ))
    }
    fn powered_rail_same_with_power(
        &self,
        pos: BlockPos,
        block: BlockId,
        forward: bool,
        depth: i32,
        dir: RailShape,
    ) -> bool {
        let b = self.b;
        let state = self.state(pos);
        if !b.is_block(state, block) {
            return false;
        }
        let mine = RailShape::parse(self.rail_shape(state));
        if dir == RailShape::EastWest
            && matches!(
                mine,
                RailShape::NorthSouth | RailShape::AscendingNorth | RailShape::AscendingSouth
            )
        {
            return false;
        }
        if dir == RailShape::NorthSouth
            && matches!(
                mine,
                RailShape::EastWest | RailShape::AscendingEast | RailShape::AscendingWest
            )
        {
            return false;
        }
        if !b.table.bool(state, b.props.powered) {
            return false;
        }
        self.has_neighbor_signal(pos) || self.powered_rail_find(pos, state, forward, depth + 1)
    }

    // ---- tripwire ----

    /// `TripWireBlock.updateSource`.
    pub(crate) fn tripwire_update_source(&mut self, pos: BlockPos, state: BlockStateId) {
        let b = self.b;
        for direction in [Direction::South, Direction::West] {
            for i in 1..42 {
                let [dx, dy, dz] = direction.normal();
                let test = pos.offset(dx * i, dy * i, dz * i);
                let block = self.state(test);
                if b.is_block(block, b.named.tripwire_hook) {
                    if b.facing(block) == direction.opposite() {
                        self.tripwire_hook_calculate(test, block, false, true, i, Some(state));
                    }
                    break;
                }
                if !b.is_block(block, b.named.tripwire) {
                    break;
                }
            }
        }
    }
    /// `DetectorRailBlock.checkPressed`.
    pub(crate) fn detector_rail_check_pressed(&mut self, pos: BlockPos, state: BlockStateId) {
        let b = self.b;
        if !self.can_survive(state, pos) || !b.is_block(self.state(pos), b.block(state)) {
            return;
        }
        let was = b.table.bool(state, b.props.powered);
        // getInteractingMinecartOfType: the 0.2-inset search box.
        let (x, y, z) = (f64::from(pos.x), f64::from(pos.y), f64::from(pos.z));
        let area = Aabb::new(
            Vec3::new(x + 0.2, y, z + 0.2),
            Vec3::new(x + 0.8, y + 0.8, z + 0.8),
        );
        let pressed = self
            .level
            .count_entities(area, super::EntityQuery::Minecart)
            > 0;
        let block = b.block(state);
        if pressed != was {
            let next = b.table.set_bool(state, b.props.powered, pressed);
            self.set_block_and_update(pos, next);
            let rail = self.rail_new(pos, next);
            for connection in rail.connections {
                let at = self.state(connection);
                self.neighbor_changed_full(at, connection, b.block(at), false);
            }
            self.update_neighbors_at(pos, block);
            self.update_neighbors_at(below(pos), block);
        }
        if pressed {
            self.schedule_tick(pos, block, 20);
        }
        self.update_neighbour_for_output_signal(pos, block);
    }
    pub(crate) fn tripwire_tick(&mut self, pos: BlockPos) {
        let b = self.b;
        let state = self.state(pos);
        if b.table.bool(state, b.props.powered) {
            self.tripwire_check_pressed(pos);
        }
    }
    /// `TripWireBlock.checkPressed` with the entities currently inside.
    pub(crate) fn tripwire_check_pressed(&mut self, pos: BlockPos) {
        let b = self.b;
        let state = self.state(pos);
        let was = b.table.bool(state, b.props.powered);
        let top = if b.table.bool(state, b.props.attached) {
            2.5 / 16.0
        } else {
            8.0 / 16.0
        };
        let area = Aabb::new(
            Vec3::new(
                f64::from(pos.x),
                f64::from(pos.y) + 1.0 / 16.0,
                f64::from(pos.z),
            ),
            Vec3::new(
                f64::from(pos.x) + 1.0,
                f64::from(pos.y) + top,
                f64::from(pos.z) + 1.0,
            ),
        );
        let pressed = self
            .level
            .count_entities(area, super::EntityQuery::Everything)
            > 0;
        let block = b.block(state);
        if pressed != was {
            let next = b.table.set_bool(state, b.props.powered, pressed);
            self.set_block_and_update(pos, next);
            self.tripwire_update_source(pos, next);
        }
        if pressed {
            self.schedule_tick(pos, block, 10);
        } else if was {
            self.schedule_tick(pos, block, 1);
        }
    }
    fn tripwire_hook_notify(&mut self, block: BlockId, pos: BlockPos, direction: Direction) {
        let front = direction.opposite();
        let orientation = self.initial_orientation(Some(front), Some(Direction::Up));
        self.update_neighbors_at_oriented(pos, block, orientation);
        self.update_neighbors_at_oriented(rel(pos, front), block, orientation);
    }
    fn tripwire_emit(
        &mut self,
        pos: BlockPos,
        attached: bool,
        powered: bool,
        was_attached: bool,
        was_powered: bool,
    ) {
        let (sound, volume, pitch, event) = if powered && !was_powered {
            (
                "minecraft:block.tripwire.click_on",
                0.4,
                0.6,
                "minecraft:block_activate",
            )
        } else if !powered && was_powered {
            (
                "minecraft:block.tripwire.click_off",
                0.4,
                0.5,
                "minecraft:block_deactivate",
            )
        } else if attached && !was_attached {
            (
                "minecraft:block.tripwire.attach",
                0.4,
                0.7,
                "minecraft:block_attach",
            )
        } else if !attached && was_attached {
            let pitch = 1.2 / (self.random().next_float() * 0.2 + 0.9);
            (
                "minecraft:block.tripwire.detach",
                0.4,
                pitch,
                "minecraft:block_detach",
            )
        } else {
            return;
        };
        self.emit(LevelEvent::Sound {
            pos,
            sound: sound.into(),
            volume,
            pitch,
        });
        self.game_event(pos, event);
    }
    /// `TripWireHookBlock.calculateState`.
    pub(crate) fn tripwire_hook_calculate(
        &mut self,
        pos: BlockPos,
        state: BlockStateId,
        destroyed: bool,
        can_update: bool,
        wire_source: i32,
        wire_source_state: Option<BlockStateId>,
    ) {
        let b = self.b;
        let p = b.props;
        let Some(direction) = b.table.dir(state, p.facing) else {
            return;
        };
        let was_attached = b.table.bool(state, p.attached);
        let was_powered = b.table.bool(state, p.powered);
        let block = b.block(state);
        let mut attached = !destroyed;
        let mut powered = false;
        let mut receiver = 0;
        let mut wires: Vec<Option<BlockStateId>> = vec![None; 42];
        let [dx, dy, dz] = direction.normal();
        for i in 1..42 {
            let test = pos.offset(dx * i, dy * i, dz * i);
            let mut wire = self.state(test);
            if b.is_block(wire, b.named.tripwire_hook) {
                if b.facing(wire) == direction.opposite() {
                    receiver = i;
                }
                break;
            }
            if !b.is_block(wire, b.named.tripwire) && i != wire_source {
                wires[i as usize] = None;
                attached = false;
            } else {
                if i == wire_source {
                    wire = wire_source_state.unwrap_or(wire);
                }
                let armed = !b.table.bool(wire, p.disarmed);
                let wire_powered = b.table.bool(wire, p.powered);
                powered |= armed && wire_powered;
                wires[i as usize] = Some(wire);
                if i == wire_source {
                    self.schedule_tick(pos, block, 10);
                    attached &= armed;
                }
            }
        }
        attached &= receiver > 1;
        powered &= attached;
        let new_state = b.table.set_bool(
            b.table.set_bool(b.default_of(block), p.attached, attached),
            p.powered,
            powered,
        );
        if receiver > 0 {
            let test = pos.offset(dx * receiver, dy * receiver, dz * receiver);
            let opposite = direction.opposite();
            self.set_block_and_update(test, b.table.set_dir(new_state, p.facing, opposite));
            self.tripwire_hook_notify(block, test, opposite);
            if !b.is_block(self.state(pos), b.named.tripwire_hook) {
                self.tripwire_hook_removed(pos, new_state);
                return;
            }
            self.tripwire_emit(test, attached, powered, was_attached, was_powered);
        }
        self.tripwire_emit(pos, attached, powered, was_attached, was_powered);
        if !destroyed {
            self.set_block_and_update(pos, b.table.set_dir(new_state, p.facing, direction));
            if can_update {
                self.tripwire_hook_notify(block, pos, direction);
            }
        }
        if was_attached != attached {
            for i in 1..receiver {
                let test = pos.offset(dx * i, dy * i, dz * i);
                if let Some(wire) = wires[i as usize] {
                    let current = self.state(test);
                    if b.is_block(current, b.named.tripwire)
                        || b.is_block(current, b.named.tripwire_hook)
                    {
                        let next = b
                            .table
                            .with_bool(wire, p.attached, attached)
                            .unwrap_or(wire);
                        self.set_block_and_update(test, next);
                    }
                }
            }
        }
    }
    /// `TripWireHookBlock.onRemoved`.
    pub(crate) fn tripwire_hook_removed(&mut self, pos: BlockPos, state: BlockStateId) {
        let b = self.b;
        let attached = b.table.bool(state, b.props.attached);
        let powered = b.table.bool(state, b.props.powered);
        if attached || powered {
            self.tripwire_hook_calculate(pos, state, true, false, -1, None);
        }
        if powered {
            let facing = b.facing(state);
            self.tripwire_hook_notify(b.block(state), pos, facing);
        }
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn bedrock_names_and_directions_round_trip() {
        for (shape, direction) in [
            (RailShape::NorthSouth, 0),
            (RailShape::EastWest, 1),
            (RailShape::AscendingEast, 2),
            (RailShape::AscendingWest, 3),
            (RailShape::AscendingNorth, 4),
            (RailShape::AscendingSouth, 5),
            (RailShape::SouthEast, 6),
            (RailShape::SouthWest, 7),
            (RailShape::NorthWest, 8),
            (RailShape::NorthEast, 9),
        ] {
            assert_eq!(RailShape::parse(shape.name()), shape);
            assert_eq!(shape.bedrock_direction(), direction);
        }
        assert!(bedrock_is_rail("rail"));
        assert!(bedrock_is_rail("minecraft:golden_rail"));
        assert!(bedrock_is_rail("minecraft:powered_rail"));
        assert!(bedrock_is_rail("minecraft:rail[rail_direction=6]"));
        assert!(!bedrock_is_rail("custom:rail"));
        assert!(!bedrock_is_rail("custom:rail[rail_direction=6]"));
        assert!(!bedrock_is_rail("minecraft:stone"));
    }

    #[test]
    fn bedrock_connection_decision_preserves_live_rules() {
        let flat = [false; 4];
        assert_eq!(
            bedrock_rail_direction("rail", [true, true, false, false], flat, 1),
            0
        );
        assert_eq!(
            bedrock_rail_shape("minecraft:rail", [false, true, false, true], flat, 0),
            RailShape::SouthEast
        );
        assert_eq!(
            bedrock_rail_direction("golden_rail", [false, true, false, true], flat, 0),
            0
        );
        assert_eq!(
            bedrock_rail_direction(
                "rail",
                [true, true, false, true],
                [true, false, false, false],
                0,
            ),
            4
        );
        assert_eq!(
            bedrock_rail_direction("rail", [true, true, true, false], flat, 1),
            1
        );
        // Both ends raised: Horizon's slope checks overwrite within
        // the axis (north then south, east then west), so the rail
        // ascends south/west instead of flattening between them.
        assert_eq!(
            bedrock_rail_direction(
                "rail",
                [true, true, false, false],
                [true, true, false, false],
                0,
            ),
            5
        );
        assert_eq!(
            bedrock_rail_direction(
                "golden_rail",
                [false, false, true, true],
                [false, false, true, true],
                1,
            ),
            3
        );
        // A state-carrying plain-rail name still curves.
        assert_eq!(
            bedrock_rail_shape(
                "minecraft:rail[rail_direction=0]",
                [false, true, false, true],
                flat,
                0,
            ),
            RailShape::SouthEast
        );
        assert_eq!(bedrock_rail_direction("rail", flat, flat, 1), 1);
        assert_eq!(bedrock_rail_direction("rail", flat, flat, 7), 0);
        assert_eq!(
            bedrock_rail_direction("detector_rail", [false, false, true, true], flat, 0),
            1
        );
        assert_eq!(
            bedrock_rail_power_exits(2),
            &[((-1, 0, 0), true), ((1, 1, 0), false)]
        );
        assert!(bedrock_rail_power_exits(6).is_empty());
        assert!(bedrock_rail_directions_conduct(1, 2));
        assert!(bedrock_rail_directions_conduct(0, 5));
        assert!(!bedrock_rail_directions_conduct(1, 0));
        assert!(!bedrock_rail_directions_conduct(2, 4));
    }

    #[test]
    fn bedrock_raised_perpendicular_neighbour_does_not_bend_rail() {
        // T-junction retaining north-south: the raised east neighbour is
        // perpendicular to the chosen axis, so `rail_slopes` leaves the
        // rail flat north-south instead of ascending east and
        // disconnecting both north and south.
        assert_eq!(
            bedrock_rail_direction(
                "rail",
                [true, true, false, true],
                [false, false, false, true],
                0,
            ),
            0
        );
        // A curve's raised end does not straighten it into a slope.
        assert_eq!(
            bedrock_rail_shape(
                "rail",
                [false, true, false, true],
                [false, false, false, true],
                0,
            ),
            RailShape::SouthEast
        );
        // A straight-only rail at the same corner slopes only when its
        // retained axis is the raised one.
        assert_eq!(
            bedrock_rail_direction(
                "golden_rail",
                [false, true, false, true],
                [false, false, false, true],
                0,
            ),
            0
        );
        assert_eq!(
            bedrock_rail_direction(
                "golden_rail",
                [false, true, false, true],
                [false, false, false, true],
                1,
            ),
            2
        );
        // Four-way junction retaining east-west ignores a raised north.
        assert_eq!(
            bedrock_rail_direction(
                "rail",
                [true, true, true, true],
                [true, false, false, false],
                1,
            ),
            1
        );
    }
}
