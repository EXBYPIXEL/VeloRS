//! Moving-piston collision selection and interpolation over immutable state IDs.
//! Tick progression, entity pushing and world mutation belong to the world loop.
//!
//! Copied from Horizon (`PistonMovingBlockEntity.getCollisionShape` and its
//! `getCollisionRelatedBlockState` sibling), then harmonized to Bedrock:
//! [`PistonBlockBindings::new`] also reads a Bedrock-shaped registry, where
//! the head is split by name into `piston_arm_collision` /
//! `sticky_piston_arm_collision` with a `facing_direction` integer
//! (0=down .. 5=east, the same order as [`DIRECTION_NAMES`]) and no `short`
//! property (both short slots resolve to the one arm state), and the base
//! has no `extended` property, so the stationary base queried while
//! retracting is the normal piston facing the entity's direction. That
//! base is Horizon's unconditional `Blocks.PISTON` extended state facing
//! the entity direction: it is not the moved state, so a sticky, mis-faced
//! or non-piston moved state still collides with the same stationary base.
//! Java-shaped registries resolve exactly as the Horizon copy did.
//! [`plain_collision_shape`] is the same selection over caller-supplied
//! shapes, for live callers that hold shapes rather than a registry (the
//! level's support queries).
use crate::{
    block_collision::bare_name,
    compression::invalid,
    registry::{BlockRegistry, BlockStateId},
};
use horizon_core::geometry::{Direction, ShapeError, ShapeOp, Vec3, VoxelShape};
use std::io;
#[derive(Clone, Copy, Debug)]
pub struct MovingPistonState {
    pub moved_state: BlockStateId,
    pub direction: Direction,
    pub extending: bool,
    pub source: bool,
    pub progress: f32,
    pub previous_progress: f32,
}
impl MovingPistonState {
    pub fn movement_direction(self) -> Direction {
        if self.extending {
            self.direction
        } else {
            self.direction.opposite()
        }
    }
    /// Horizon's noclip shortcut condition in `getCollisionShape`: while
    /// still moving, an entity that may pass along the movement direction
    /// collides only with the stationary base.
    fn noclip_applies(self, noclip: Option<Direction>) -> bool {
        self.progress < 1.0 && noclip == Some(self.movement_direction())
    }
    pub fn interpolated_progress(self, partial: f32) -> f32 {
        let partial = partial.clamp(0.0, 1.0);
        self.previous_progress + partial * (self.progress - self.previous_progress)
    }
    pub fn interpolated_offset(self, partial: f32) -> [f32; 3] {
        self.offset(self.interpolated_progress(partial))
    }
    fn offset(self, progress: f32) -> [f32; 3] {
        let extended = if self.extending {
            progress - 1.0
        } else {
            1.0 - progress
        };
        self.direction.normal().map(|step| step as f32 * extended)
    }
}
/// Whether the source head is the short variant at this progress:
/// Horizon's `extending != (1.0 - progress < 0.25)`.
pub fn source_head_short(extending: bool, progress: f32) -> bool {
    extending != (1.0f32 - progress < 0.25f32)
}

/// `PistonMovingBlockEntity.getCollisionShape` over plain shapes: `base` is
/// the stationary extended-base shape (only read while retracting a source;
/// the caller queries it before the noclip shortcut, as Horizon does),
/// `moving` is the moved block's (or source head's) own collision shape,
/// offset by the extended progress along the piston direction and joined
/// onto the base. `noclip` is the direction the colliding entity may pass
/// through, when the context grants one.
pub fn plain_collision_shape(
    base: Option<VoxelShape>,
    moving: VoxelShape,
    piston: MovingPistonState,
    noclip: Option<Direction>,
) -> Result<VoxelShape, ShapeError> {
    let base = if !piston.extending && piston.source {
        base.unwrap_or_else(VoxelShape::empty)
    } else {
        VoxelShape::empty()
    };
    if piston.noclip_applies(noclip) {
        return Ok(base);
    }
    let offset = piston.offset(piston.progress).map(f64::from);
    let moving = moving.moved(Vec3::new(offset[0], offset[1], offset[2]));
    // OR with an empty side is the other side, but `join` still runs its
    // `optimized` reconstruction (a `from_box` plus a grid join per box)
    // on every query — the common extending / non-source case here, where
    // the base is discarded above. Skip it only when the surviving shape
    // is empty or a single box, where reconstruction cannot merge
    // anything and the returned shape is exactly the join's result;
    // multi-box survivors keep the optimized join, as Horizon does.
    if base.is_empty() && moving.boxes().len() <= 1 {
        return Ok(moving);
    }
    if moving.is_empty() && base.boxes().len() <= 1 {
        return Ok(base);
    }
    base.join(&moving, ShapeOp::OR)
}

pub trait PistonCollisionWorld {
    type Error;
    /// The no-entity-context BlockState collision query at the supplied position.
    fn collision_shape(
        &mut self,
        state: BlockStateId,
        position: [i32; 3],
    ) -> Result<VoxelShape, Self::Error>;
}
#[derive(Debug)]
pub enum PistonShapeError<E> {
    World(E),
    Shape(ShapeError),
    Registry(io::Error),
}
impl<E: std::fmt::Display> std::fmt::Display for PistonShapeError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Shape(e) => e.fmt(f),
            Self::Registry(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for PistonShapeError<E> {}
pub struct PistonBlockBindings<'r> {
    registry: &'r BlockRegistry,
    /// Horizon's stationary retracting-source base per entity direction:
    /// the normal piston, extended, facing that direction.
    stationary_bases: [BlockStateId; 6],
    heads: [[[BlockStateId; 2]; 6]; 2],
}
const DIRECTION_NAMES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

/// Default states under the Java `minecraft:<name>` spelling, the Bedrock
/// bare `<name>` spelling, and the empty-namespace `:<name>` shorthand, in
/// that order — the same name boundary [`bare_name`] applies to the moved
/// base, so a registry storing only `:<name>` states still binds instead
/// of failing while its bases are recognized. Every spelling is a
/// candidate, not just the first present: a spelling whose variants are
/// incomplete (a lone `minecraft:piston` beside a complete bare `piston`)
/// must not fail the whole binding when a later spelling resolves, the
/// same fallback the head selection already makes to the arm split.
fn registry_defaults<'r>(
    registry: &'r BlockRegistry,
    name: &str,
) -> Vec<&'r crate::chunk::BlockState> {
    let mut defaults: Vec<&crate::chunk::BlockState> = Vec::new();
    for spelling in [format!("minecraft:{name}"), name.to_string(), format!(":{name}")] {
        if let Some(state) = registry
            .default_state(&spelling)
            .and_then(|id| registry.state(id))
            && !defaults.iter().any(|seen| seen.name == state.name)
        {
            defaults.push(state);
        }
    }
    defaults
}

/// Java-shaped heads: one `piston_head` split by type/facing/short.
/// `None` when any variant is absent, so the caller can try the Bedrock
/// arm split. A `facing_direction` mirror on the default state is kept
/// consistent with the direction, as in [`stationary_bases`], so a
/// harmonized registry carrying both spellings still matches.
fn java_heads(registry: &BlockRegistry) -> Option<[[[BlockStateId; 2]; 6]; 2]> {
    registry_defaults(registry, "piston_head")
        .into_iter()
        .find_map(|default| java_heads_from(registry, default))
}

fn java_heads_from(
    registry: &BlockRegistry,
    default: &crate::chunk::BlockState,
) -> Option<[[[BlockStateId; 2]; 6]; 2]> {
    let mut heads = [[[BlockStateId(0); 2]; 6]; 2];
    // One scratch clone reused for every variant instead of cloning the
    // default (name plus property map) 24 times: each iteration overwrites
    // every key it inserts, and a mirror key absent from the default is
    // never inserted, so the state looked up is exactly the per-variant
    // clone's.
    let mut state = default.clone();
    for (kind, type_heads) in heads.iter_mut().enumerate() {
        for (direction, variants) in type_heads.iter_mut().enumerate() {
            for (short, id) in variants.iter_mut().enumerate() {
                state.properties.insert(
                    "type".into(),
                    if kind == 0 { "normal" } else { "sticky" }.into(),
                );
                state
                    .properties
                    .insert("facing".into(), DIRECTION_NAMES[direction].into());
                if state.properties.contains_key("facing_direction") {
                    state
                        .properties
                        .insert("facing_direction".into(), direction.to_string());
                }
                state
                    .properties
                    .insert("short".into(), (short != 0).to_string());
                *id = registry.id(&state)?;
            }
        }
    }
    Some(heads)
}

/// Bedrock-shaped heads: split by name into the arm blocks, with a
/// `facing_direction` integer and no `short` property, so both short
/// slots resolve to the one arm state per facing. A `facing` mirror on
/// the default state is kept consistent with the direction, as in
/// [`stationary_bases`].
fn bedrock_heads(registry: &BlockRegistry) -> io::Result<[[[BlockStateId; 2]; 6]; 2]> {
    let mut heads = [[[BlockStateId(0); 2]; 6]; 2];
    for (kind, type_heads) in heads.iter_mut().enumerate() {
        let name = if kind == 0 {
            "piston_arm_collision"
        } else {
            "sticky_piston_arm_collision"
        };
        let defaults = registry_defaults(registry, name);
        if defaults.is_empty() {
            return Err(invalid("missing piston head"));
        }
        *type_heads = defaults
            .into_iter()
            .find_map(|default| bedrock_head_from(registry, default))
            .ok_or_else(|| invalid("missing piston head variant"))?;
    }
    Ok(heads)
}

fn bedrock_head_from(
    registry: &BlockRegistry,
    default: &crate::chunk::BlockState,
) -> Option<[[BlockStateId; 2]; 6]> {
    let mut variants = [[BlockStateId(0); 2]; 6];
    // Scratch clone reused across directions, as in `java_heads_from`:
    // `facing_direction` (and the `facing` mirror, when present) is
    // overwritten every iteration.
    let mut state = default.clone();
    for (direction, slot) in variants.iter_mut().enumerate() {
        state
            .properties
            .insert("facing_direction".into(), direction.to_string());
        if state.properties.contains_key("facing") {
            state
                .properties
                .insert("facing".into(), DIRECTION_NAMES[direction].into());
        }
        let id = registry.id(&state)?;
        *slot = [id, id];
    }
    Some(variants)
}

/// The stationary base Horizon queries for a retracting source, per entity
/// direction: `Blocks.PISTON` (never the sticky or moved state), extended
/// and facing the entity direction. Java-shaped registries spell that
/// `facing` + `extended=true`; Bedrock-shaped ones have no `extended`, so
/// the normal piston at that `facing_direction` is the base. A mirror
/// property present on the default state is kept consistent with the
/// direction so harmonized registries carrying both spellings still match.
fn stationary_bases(registry: &BlockRegistry) -> io::Result<[BlockStateId; 6]> {
    let defaults = registry_defaults(registry, "piston");
    if defaults.is_empty() {
        return Err(invalid("missing piston base"));
    }
    defaults
        .into_iter()
        .find_map(|default| stationary_bases_from(registry, default))
        .ok_or_else(|| invalid("missing piston base variant"))
}

fn stationary_bases_from(
    registry: &BlockRegistry,
    default: &crate::chunk::BlockState,
) -> Option<[BlockStateId; 6]> {
    let mut bases = [BlockStateId(0); 6];
    // Scratch clones reused across directions, as in `java_heads_from`:
    // every inserted key is overwritten each iteration, and removing
    // `extended` from the Bedrock scratch is idempotent (it is never
    // reinserted), so each lookup sees the per-direction clone's state.
    let mut java = default.clone();
    let mut bedrock = default.clone();
    for (direction, id) in bases.iter_mut().enumerate() {
        java.properties
            .insert("facing".into(), DIRECTION_NAMES[direction].into());
        java.properties.insert("extended".into(), "true".into());
        if java.properties.contains_key("facing_direction") {
            java.properties
                .insert("facing_direction".into(), direction.to_string());
        }
        bedrock
            .properties
            .insert("facing_direction".into(), direction.to_string());
        if bedrock.properties.contains_key("facing") {
            bedrock
                .properties
                .insert("facing".into(), DIRECTION_NAMES[direction].into());
        }
        bedrock.properties.remove("extended");
        *id = registry.id(&java).or_else(|| registry.id(&bedrock))?;
    }
    Some(bases)
}

impl<'r> PistonBlockBindings<'r> {
    pub fn new(registry: &'r BlockRegistry) -> io::Result<Self> {
        // No scan of the whole registry for piston bases: the only fact
        // ever read from the moved base state is its stickiness (for the
        // collision-related head), and that is its name, checked where it
        // is read in `collision_related_state`. The stationary base and
        // the head selections read the piston entity's direction, as
        // Horizon does, never the moved state's own facing.
        // A registry may carry a `piston_head` default without the Java
        // type/facing/short variants (Bedrock-shaped or mixed): fall back
        // to the arm split instead of failing the whole binding.
        let heads = java_heads(registry)
            .map(Ok)
            .unwrap_or_else(|| bedrock_heads(registry))?;
        Ok(Self {
            registry,
            stationary_bases: stationary_bases(registry)?,
            heads,
        })
    }
    fn validate(&self, state: BlockStateId) -> io::Result<&'r crate::chunk::BlockState> {
        self.registry
            .state(state)
            .ok_or_else(|| invalid("piston moved state outside registry"))
    }
    /// The collision-related state used by the native entity-pushing path.
    /// Its sticky/short/facing rules differ from the entity's own collision head.
    pub fn collision_related_state(&self, piston: MovingPistonState) -> io::Result<BlockStateId> {
        let moved = self.validate(piston.moved_state)?;
        // Horizon: any retracting source reads a head facing the piston
        // entity's own direction (not the base state's facing property),
        // sticky only when the moved state is the sticky piston, short
        // only past 0.25 progress. Bedrock-shaped registries may store
        // bare names; a foreign namespace is a different block
        // (`bare_name` rejects it), exactly as the old prebuilt base map
        // classified every state in the registry.
        if !piston.extending && piston.source {
            let sticky = bare_name(&moved.name) == Some("sticky_piston");
            return Ok(self.heads[usize::from(sticky)][piston.direction as usize]
                [usize::from(piston.progress > 0.25)]);
        }
        Ok(piston.moved_state)
    }
    pub fn collision_shape<W: PistonCollisionWorld>(
        &self,
        world: &mut W,
        position: [i32; 3],
        piston: MovingPistonState,
        noclip: Option<Direction>,
    ) -> Result<VoxelShape, PistonShapeError<W::Error>> {
        self.validate(piston.moved_state)
            .map_err(PistonShapeError::Registry)?;
        // The stationary base is queried before the noclip shortcut inside
        // `plain_collision_shape`, as Horizon queries it. It is the normal
        // extended piston facing the entity direction, whatever state is
        // being moved, so it is present even for a non-piston moved state.
        let base = if !piston.extending && piston.source {
            Some(
                world
                    .collision_shape(
                        self.stationary_bases[piston.direction as usize],
                        position,
                    )
                    .map_err(PistonShapeError::World)?,
            )
        } else {
            None
        };
        if piston.noclip_applies(noclip) {
            return plain_collision_shape(base, VoxelShape::empty(), piston, noclip)
                .map_err(PistonShapeError::Shape);
        }
        let state = if piston.source {
            let short = source_head_short(piston.extending, piston.progress);
            self.heads[0][piston.direction as usize][usize::from(short)]
        } else {
            piston.moved_state
        };
        let moving = world
            .collision_shape(state, position)
            .map_err(PistonShapeError::World)?;
        plain_collision_shape(base, moving, piston, noclip).map_err(PistonShapeError::Shape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::{
        geometry::Axis,
        nbt::{Compound, JavaString, Tag},
    };

    fn state(name: &str, properties: &[(&str, &str)]) -> Tag {
        let mut map = Compound::new();
        map.insert(JavaString::from("id"), Tag::String(name.into()));
        if !properties.is_empty() {
            let mut props = Compound::new();
            for (key, value) in properties {
                props.insert(JavaString::from(*key), Tag::String((*value).into()));
            }
            map.insert(JavaString::from("properties"), Tag::Compound(props));
        }
        Tag::Compound(map)
    }

    fn registry(states: Vec<(String, Tag)>) -> BlockRegistry {
        let mut defaults: Vec<(String, i32)> = Vec::new();
        for (index, (name, _)) in states.iter().enumerate() {
            if !defaults.iter().any(|(seen, _)| seen == name) {
                defaults.push((name.clone(), index as i32));
            }
        }
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(states.into_iter().map(|(_, tag)| tag).collect()),
            ),
            (
                "defaults",
                Tag::compound(
                    defaults
                        .into_iter()
                        .map(|(name, id)| (name, Tag::Int(id))),
                ),
            ),
        ]))
        .unwrap()
    }

    fn java_registry() -> BlockRegistry {
        let mut states = vec![
            ("minecraft:air".into(), state("minecraft:air", &[])),
            ("minecraft:stone".into(), state("minecraft:stone", &[])),
        ];
        for name in ["minecraft:piston", "minecraft:sticky_piston"] {
            for facing in DIRECTION_NAMES {
                for extended in ["false", "true"] {
                    states.push((
                        name.into(),
                        state(name, &[("facing", facing), ("extended", extended)]),
                    ));
                }
            }
        }
        for kind in ["normal", "sticky"] {
            for facing in DIRECTION_NAMES {
                for short in ["false", "true"] {
                    states.push((
                        "minecraft:piston_head".into(),
                        state(
                            "minecraft:piston_head",
                            &[("type", kind), ("facing", facing), ("short", short)],
                        ),
                    ));
                }
            }
        }
        registry(states)
    }

    fn bedrock_registry() -> BlockRegistry {
        let mut states = vec![
            ("minecraft:air".into(), state("minecraft:air", &[])),
            ("minecraft:stone".into(), state("minecraft:stone", &[])),
        ];
        for name in ["minecraft:piston", "minecraft:sticky_piston"] {
            for direction in 0..6 {
                states.push((
                    name.into(),
                    state(name, &[("facing_direction", &direction.to_string())]),
                ));
            }
        }
        for name in [
            "minecraft:piston_arm_collision",
            "minecraft:sticky_piston_arm_collision",
        ] {
            for direction in 0..6 {
                states.push((
                    name.into(),
                    state(name, &[("facing_direction", &direction.to_string())]),
                ));
            }
        }
        registry(states)
    }

    struct World<'r> {
        registry: &'r BlockRegistry,
        queried: Vec<String>,
    }
    impl PistonCollisionWorld for World<'_> {
        type Error = std::convert::Infallible;
        fn collision_shape(
            &mut self,
            state: BlockStateId,
            _position: [i32; 3],
        ) -> Result<VoxelShape, Self::Error> {
            let state = self.registry.state(state).unwrap();
            let properties: Vec<String> = state
                .properties
                .iter()
                .map(|(key, value)| format!("{key}={value}"))
                .collect();
            self.queried
                .push(format!("{} {}", state.name, properties.join(",")));
            Ok(VoxelShape::block())
        }
    }

    fn piston(
        moved_state: BlockStateId,
        extending: bool,
        source: bool,
        progress: f32,
    ) -> MovingPistonState {
        MovingPistonState {
            moved_state,
            direction: Direction::East,
            extending,
            source,
            progress,
            previous_progress: progress,
        }
    }

    fn bounds(shape: &VoxelShape) -> (f64, f64) {
        let bounds = shape.bounds().unwrap();
        (bounds.min(Axis::X), bounds.max(Axis::X))
    }

    #[test]
    fn java_bindings_select_base_head_and_offsets() {
        let registry = java_registry();
        let bindings = PistonBlockBindings::new(&registry).unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();
        let base = registry.default_state("minecraft:piston").unwrap();
        let sticky = registry.default_state("minecraft:sticky_piston").unwrap();

        // Extending source at half progress: the head sits half a block back.
        let mut world = World {
            registry: &registry,
            queried: Vec::new(),
        };
        let shape = bindings
            .collision_shape(&mut world, [0, 0, 0], piston(base, true, true, 0.5), None)
            .unwrap();
        assert_eq!(bounds(&shape), (-0.5, 0.5));
        assert!(world.queried[0].contains("piston_head"));

        // Retracting source: stationary extended base plus the head half a
        // block out.
        let mut world = World {
            registry: &registry,
            queried: Vec::new(),
        };
        let shape = bindings
            .collision_shape(&mut world, [0, 0, 0], piston(base, false, true, 0.5), None)
            .unwrap();
        assert_eq!(bounds(&shape), (0.0, 1.5));
        assert!(world.queried[0].contains("extended"));

        // Noclip along the movement direction returns the base alone and
        // never queries the moving head.
        let mut world = World {
            registry: &registry,
            queried: Vec::new(),
        };
        let shape = bindings
            .collision_shape(
                &mut world,
                [0, 0, 0],
                piston(base, false, true, 0.5),
                Some(Direction::West),
            )
            .unwrap();
        assert_eq!(bounds(&shape), (0.0, 1.0));
        assert_eq!(world.queried.len(), 1);

        // A pushed block at progress 0 sits a whole block back.
        let mut world = World {
            registry: &registry,
            queried: Vec::new(),
        };
        let shape = bindings
            .collision_shape(&mut world, [0, 0, 0], piston(stone, true, false, 0.0), None)
            .unwrap();
        assert_eq!(bounds(&shape), (-1.0, 0.0));

        // Collision-related state: sticky head, short only past 0.25.
        let related = bindings
            .collision_related_state(piston(sticky, false, true, 0.5))
            .unwrap();
        let related = registry.state(related).unwrap();
        assert_eq!(related.properties.get("type").map(String::as_str), Some("sticky"));
        assert_eq!(related.properties.get("short").map(String::as_str), Some("true"));
        let related = bindings
            .collision_related_state(piston(sticky, false, true, 0.25))
            .unwrap();
        let related = registry.state(related).unwrap();
        assert_eq!(related.properties.get("short").map(String::as_str), Some("false"));

        // The head faces the piston entity's direction, not the base
        // state's facing property (the fixture default base faces down).
        let mut north = piston(sticky, false, true, 0.5);
        north.direction = Direction::North;
        let related = bindings.collision_related_state(north).unwrap();
        let related = registry.state(related).unwrap();
        assert_eq!(
            related.properties.get("facing").map(String::as_str),
            Some("north")
        );
        assert_eq!(related.properties.get("type").map(String::as_str), Some("sticky"));

        // A retracting source whose moved state is not a piston base still
        // reads a (normal) head, as Horizon's unconditional selection does.
        let related = bindings
            .collision_related_state(piston(stone, false, true, 0.5))
            .unwrap();
        let related = registry.state(related).unwrap();
        assert_eq!(related.name, "minecraft:piston_head");
        assert_eq!(related.properties.get("type").map(String::as_str), Some("normal"));
    }

    #[test]
    fn bedrock_bindings_read_facing_direction_and_arm_split() {
        let registry = bedrock_registry();
        let bindings = PistonBlockBindings::new(&registry).unwrap();
        let sticky = registry.default_state("minecraft:sticky_piston").unwrap();

        let mut world = World {
            registry: &registry,
            queried: Vec::new(),
        };
        let shape = bindings
            .collision_shape(&mut world, [0, 0, 0], piston(sticky, false, true, 0.5), None)
            .unwrap();
        assert_eq!(bounds(&shape), (0.0, 1.5));
        // No `extended` property on a Bedrock base: the stationary shape
        // is the normal piston at the entity's facing (east = 5), not the
        // sticky moved state, and the moving head is the normal arm.
        assert_eq!(world.queried[0], "minecraft:piston facing_direction=5");
        assert!(world.queried[1].starts_with("minecraft:piston_arm_collision "));

        let related = bindings
            .collision_related_state(piston(sticky, false, true, 0.5))
            .unwrap();
        assert_eq!(
            registry.state(related).unwrap().name,
            "minecraft:sticky_piston_arm_collision"
        );
    }

    #[test]
    fn bare_bedrock_names_and_incomplete_piston_head_fall_back_to_arms() {
        // Bare (unprefixed) Bedrock names, plus a lone `piston_head`
        // default with no Java variants: bindings must still resolve
        // through the arm split instead of failing outright.
        let mut states = vec![
            ("air".into(), state("air", &[])),
            ("piston_head".into(), state("piston_head", &[])),
        ];
        for name in ["piston", "sticky_piston"] {
            for direction in 0..6 {
                states.push((
                    name.into(),
                    state(name, &[("facing_direction", &direction.to_string())]),
                ));
            }
        }
        for name in ["piston_arm_collision", "sticky_piston_arm_collision"] {
            for direction in 0..6 {
                states.push((
                    name.into(),
                    state(name, &[("facing_direction", &direction.to_string())]),
                ));
            }
        }
        let registry = registry(states);
        let bindings = PistonBlockBindings::new(&registry).unwrap();
        let sticky = registry.default_state("sticky_piston").unwrap();

        let mut world = World {
            registry: &registry,
            queried: Vec::new(),
        };
        let shape = bindings
            .collision_shape(&mut world, [0, 0, 0], piston(sticky, false, true, 0.5), None)
            .unwrap();
        assert_eq!(bounds(&shape), (0.0, 1.5));
        assert_eq!(world.queried[0], "piston facing_direction=5");
        assert!(world.queried[1].starts_with("piston_arm_collision "));

        let related = bindings
            .collision_related_state(piston(sticky, false, true, 0.5))
            .unwrap();
        assert_eq!(
            registry.state(related).unwrap().name,
            "sticky_piston_arm_collision"
        );
    }

    #[test]
    fn empty_namespace_bedrock_names_bind_like_bare_names() {
        // The empty-namespace shorthand (`:piston`) is the same vanilla
        // name boundary `bare_name` applies to the moved base and the
        // registry applies to its lookups, so a registry storing only
        // `:<name>` states must bind, not fail as "missing piston head"
        // while its sticky base is recognized.
        let mut states = vec![(":air".into(), state(":air", &[]))];
        for name in [":piston", ":sticky_piston"] {
            for direction in 0..6 {
                states.push((
                    name.into(),
                    state(name, &[("facing_direction", &direction.to_string())]),
                ));
            }
        }
        for name in [":piston_arm_collision", ":sticky_piston_arm_collision"] {
            for direction in 0..6 {
                states.push((
                    name.into(),
                    state(name, &[("facing_direction", &direction.to_string())]),
                ));
            }
        }
        let registry = registry(states);
        let bindings = PistonBlockBindings::new(&registry).unwrap();
        let sticky = registry.default_state(":sticky_piston").unwrap();

        let mut world = World {
            registry: &registry,
            queried: Vec::new(),
        };
        let shape = bindings
            .collision_shape(&mut world, [0, 0, 0], piston(sticky, false, true, 0.5), None)
            .unwrap();
        assert_eq!(bounds(&shape), (0.0, 1.5));
        assert_eq!(world.queried[0], ":piston facing_direction=5");
        assert!(world.queried[1].starts_with(":piston_arm_collision "));

        let related = bindings
            .collision_related_state(piston(sticky, false, true, 0.5))
            .unwrap();
        assert_eq!(
            registry.state(related).unwrap().name,
            ":sticky_piston_arm_collision"
        );
    }

    #[test]
    fn retracting_source_base_is_normal_piston_facing_entity_direction() {
        // Horizon queries `Blocks.PISTON` extended facing the entity
        // direction as the stationary base, whatever state is moved: a
        // sticky moved state facing elsewhere (the fixture default faces
        // down) must not lend the base its kind or facing, and a
        // non-piston moved state must not lose the base entirely.
        let registry = java_registry();
        let bindings = PistonBlockBindings::new(&registry).unwrap();
        let sticky = registry.default_state("minecraft:sticky_piston").unwrap();
        let stone = registry.default_state("minecraft:stone").unwrap();

        let mut north = piston(sticky, false, true, 0.5);
        north.direction = Direction::North;
        let mut world = World {
            registry: &registry,
            queried: Vec::new(),
        };
        bindings
            .collision_shape(&mut world, [0, 0, 0], north, None)
            .unwrap();
        assert!(world.queried[0].starts_with("minecraft:piston "));
        assert!(world.queried[0].contains("extended=true"));
        assert!(world.queried[0].contains("facing=north"));

        let mut world = World {
            registry: &registry,
            queried: Vec::new(),
        };
        let shape = bindings
            .collision_shape(&mut world, [0, 0, 0], piston(stone, false, true, 0.5), None)
            .unwrap();
        // Stationary base in the cell plus the head half a block out,
        // exactly as for a piston moved state.
        assert_eq!(bounds(&shape), (0.0, 1.5));
        assert_eq!(world.queried.len(), 2);
        assert!(world.queried[0].starts_with("minecraft:piston "));
        assert!(world.queried[0].contains("extended=true"));
        assert!(world.queried[0].contains("facing=east"));
        assert!(world.queried[1].contains("piston_head"));
    }

    #[test]
    fn head_bindings_sync_mirror_facing_property() {
        // Harmonized registries may carry both facing spellings on the
        // head/arm states (the stationary base already syncs its mirror).
        // Leaving the mirror at the default's value makes every
        // non-default direction miss, failing the whole binding.
        let mut states = vec![("minecraft:air".into(), state("minecraft:air", &[]))];
        for name in ["minecraft:piston", "minecraft:sticky_piston"] {
            for facing in DIRECTION_NAMES {
                for extended in ["false", "true"] {
                    states.push((
                        name.into(),
                        state(name, &[("facing", facing), ("extended", extended)]),
                    ));
                }
            }
        }
        for kind in ["normal", "sticky"] {
            for (direction, facing) in DIRECTION_NAMES.iter().enumerate() {
                for short in ["false", "true"] {
                    states.push((
                        "minecraft:piston_head".into(),
                        state(
                            "minecraft:piston_head",
                            &[
                                ("type", kind),
                                ("facing", facing),
                                ("short", short),
                                ("facing_direction", &direction.to_string()),
                            ],
                        ),
                    ));
                }
            }
        }
        let registry = registry(states);
        let bindings = PistonBlockBindings::new(&registry).unwrap();
        let base = registry.default_state("minecraft:piston").unwrap();
        let mut world = World {
            registry: &registry,
            queried: Vec::new(),
        };
        bindings
            .collision_shape(&mut world, [0, 0, 0], piston(base, false, true, 0.5), None)
            .unwrap();
        assert!(world.queried[1].contains("facing=east"));
        assert!(world.queried[1].contains("facing_direction=5"));

        // Same for the Bedrock arm split carrying a `facing` mirror.
        let mut states = vec![("minecraft:air".into(), state("minecraft:air", &[]))];
        for name in ["minecraft:piston", "minecraft:sticky_piston"] {
            for direction in 0..6 {
                states.push((
                    name.into(),
                    state(name, &[("facing_direction", &direction.to_string())]),
                ));
            }
        }
        for name in [
            "minecraft:piston_arm_collision",
            "minecraft:sticky_piston_arm_collision",
        ] {
            for (direction, facing) in DIRECTION_NAMES.iter().enumerate() {
                states.push((
                    name.into(),
                    state(
                        name,
                        &[
                            ("facing_direction", &direction.to_string()),
                            ("facing", facing),
                        ],
                    ),
                ));
            }
        }
        let registry = registry(states);
        let bindings = PistonBlockBindings::new(&registry).unwrap();
        let sticky = registry.default_state("minecraft:sticky_piston").unwrap();
        let mut world = World {
            registry: &registry,
            queried: Vec::new(),
        };
        bindings
            .collision_shape(&mut world, [0, 0, 0], piston(sticky, false, true, 0.5), None)
            .unwrap();
        assert!(world.queried[1].starts_with("minecraft:piston_arm_collision "));
        assert!(world.queried[1].contains("facing=east"));
        assert!(world.queried[1].contains("facing_direction=5"));
    }

    #[test]
    fn incomplete_minecraft_spelling_falls_back_to_complete_bare_spelling() {
        // A lone `minecraft:piston` / `minecraft:piston_arm_collision`
        // beside complete bare Bedrock states must not fail the binding:
        // every spelling is a candidate, as the head selection already
        // falls back from an incomplete `piston_head` to the arm split.
        let mut states = vec![
            (
                "minecraft:piston".into(),
                state("minecraft:piston", &[("facing_direction", "0")]),
            ),
            (
                "minecraft:piston_arm_collision".into(),
                state("minecraft:piston_arm_collision", &[("facing_direction", "0")]),
            ),
        ];
        for name in ["piston", "sticky_piston"] {
            for direction in 0..6 {
                states.push((
                    name.into(),
                    state(name, &[("facing_direction", &direction.to_string())]),
                ));
            }
        }
        for name in ["piston_arm_collision", "sticky_piston_arm_collision"] {
            for direction in 0..6 {
                states.push((
                    name.into(),
                    state(name, &[("facing_direction", &direction.to_string())]),
                ));
            }
        }
        let registry = registry(states);
        let bindings = PistonBlockBindings::new(&registry).unwrap();
        let sticky = registry.default_state("sticky_piston").unwrap();

        let mut world = World {
            registry: &registry,
            queried: Vec::new(),
        };
        let shape = bindings
            .collision_shape(&mut world, [0, 0, 0], piston(sticky, false, true, 0.5), None)
            .unwrap();
        assert_eq!(bounds(&shape), (0.0, 1.5));
        assert_eq!(world.queried[0], "piston facing_direction=5");
        assert!(world.queried[1].starts_with("piston_arm_collision "));
    }

    #[test]
    fn bindings_resolve_every_direction_without_stale_variant_values() {
        // The binding builders reuse one scratch clone per spelling
        // instead of cloning the default per variant; no direction, kind
        // or short value may leak from the previous variant into the next.
        let registry = java_registry();
        let bindings = PistonBlockBindings::new(&registry).unwrap();
        let sticky = registry.default_state("minecraft:sticky_piston").unwrap();
        for (direction, facing) in Direction::ALL.into_iter().zip(DIRECTION_NAMES) {
            let mut retracting = piston(sticky, false, true, 0.5);
            retracting.direction = direction;
            let mut world = World {
                registry: &registry,
                queried: Vec::new(),
            };
            bindings
                .collision_shape(&mut world, [0, 0, 0], retracting, None)
                .unwrap();
            assert!(world.queried[0].starts_with("minecraft:piston "), "{facing}");
            assert!(world.queried[0].contains(&format!("facing={facing}")), "{facing}");
            assert!(world.queried[0].contains("extended=true"), "{facing}");
            assert!(world.queried[1].contains("piston_head"), "{facing}");
            assert!(world.queried[1].contains("type=normal"), "{facing}");
            assert!(world.queried[1].contains(&format!("facing={facing}")), "{facing}");

            let related = bindings.collision_related_state(retracting).unwrap();
            let related = registry.state(related).unwrap();
            assert_eq!(related.properties.get("type").map(String::as_str), Some("sticky"));
            assert_eq!(
                related.properties.get("facing").map(String::as_str),
                Some(facing)
            );
            assert_eq!(related.properties.get("short").map(String::as_str), Some("true"));
            let mut early = piston(sticky, false, true, 0.25);
            early.direction = direction;
            let related = bindings.collision_related_state(early).unwrap();
            let related = registry.state(related).unwrap();
            assert_eq!(
                related.properties.get("facing").map(String::as_str),
                Some(facing)
            );
            assert_eq!(related.properties.get("short").map(String::as_str), Some("false"));
        }

        let registry = bedrock_registry();
        let bindings = PistonBlockBindings::new(&registry).unwrap();
        let sticky = registry.default_state("minecraft:sticky_piston").unwrap();
        for (index, direction) in Direction::ALL.into_iter().enumerate() {
            let mut retracting = piston(sticky, false, true, 0.5);
            retracting.direction = direction;
            let mut world = World {
                registry: &registry,
                queried: Vec::new(),
            };
            bindings
                .collision_shape(&mut world, [0, 0, 0], retracting, None)
                .unwrap();
            assert_eq!(
                world.queried[0],
                format!("minecraft:piston facing_direction={index}")
            );
            assert_eq!(
                world.queried[1],
                format!("minecraft:piston_arm_collision facing_direction={index}")
            );
            let related = bindings.collision_related_state(retracting).unwrap();
            let related = registry.state(related).unwrap();
            assert_eq!(related.name, "minecraft:sticky_piston_arm_collision");
            assert_eq!(
                related.properties.get("facing_direction").map(String::as_str),
                Some(index.to_string().as_str())
            );
        }
    }

    #[test]
    fn plain_shape_empty_side_returns_survivor_without_rejoin() {
        // Extending non-source: the base is discarded, so the result is
        // the moved shape itself, not a join/optimize reconstruction.
        let shape = plain_collision_shape(
            None,
            VoxelShape::block(),
            piston(BlockStateId(0), true, false, 0.5),
            None,
        )
        .unwrap();
        assert_eq!(bounds(&shape), (-0.5, 0.5));
        assert_eq!(shape.boxes().len(), 1);

        // Retracting source whose head shape is empty: the stationary
        // base survives as itself.
        let base = VoxelShape::block();
        let shape = plain_collision_shape(
            Some(base.clone()),
            VoxelShape::empty(),
            piston(BlockStateId(0), false, true, 0.5),
            None,
        )
        .unwrap();
        assert_eq!(bounds(&shape), (0.0, 1.0));
        assert!(shape.same_identity(&base));
    }

    #[test]
    fn collision_related_stickiness_reads_moved_state_name() {
        // Stickiness comes from the moved state's name at read time, not
        // a prebuilt scan of every registry state, so a non-default
        // sticky variant (east, extended) is still sticky, a non-default
        // normal variant and a non-piston state are not.
        let registry = java_registry();
        let bindings = PistonBlockBindings::new(&registry).unwrap();
        let variant = |name: &str| {
            (0..registry.len())
                .map(|id| BlockStateId(id as u32))
                .find(|&id| {
                    let state = registry.state(id).unwrap();
                    state.name == name
                        && state.properties.get("facing").map(String::as_str) == Some("east")
                        && state.properties.get("extended").map(String::as_str) == Some("true")
                })
                .unwrap()
        };
        let related = bindings
            .collision_related_state(piston(variant("minecraft:sticky_piston"), false, true, 0.5))
            .unwrap();
        assert_eq!(
            registry.state(related).unwrap().properties.get("type").map(String::as_str),
            Some("sticky")
        );
        let related = bindings
            .collision_related_state(piston(variant("minecraft:piston"), false, true, 0.5))
            .unwrap();
        assert_eq!(
            registry.state(related).unwrap().properties.get("type").map(String::as_str),
            Some("normal")
        );
        let stone = registry.default_state("minecraft:stone").unwrap();
        let related = bindings
            .collision_related_state(piston(stone, false, true, 0.5))
            .unwrap();
        assert_eq!(
            registry.state(related).unwrap().properties.get("type").map(String::as_str),
            Some("normal")
        );

        // Same on the Bedrock arm split, for a non-default direction.
        let registry = bedrock_registry();
        let bindings = PistonBlockBindings::new(&registry).unwrap();
        let sticky_east = (0..registry.len())
            .map(|id| BlockStateId(id as u32))
            .find(|&id| {
                let state = registry.state(id).unwrap();
                state.name == "minecraft:sticky_piston"
                    && state.properties.get("facing_direction").map(String::as_str) == Some("5")
            })
            .unwrap();
        let related = bindings
            .collision_related_state(piston(sticky_east, false, true, 0.5))
            .unwrap();
        assert_eq!(
            registry.state(related).unwrap().name,
            "minecraft:sticky_piston_arm_collision"
        );
    }

    #[test]
    fn interpolation_clamps_partial_above_one() {
        let mut state = piston(BlockStateId(0), true, false, 1.0);
        state.previous_progress = 0.0;
        assert_eq!(state.interpolated_progress(2.0), 1.0);
        assert_eq!(state.interpolated_progress(-1.0), 0.0);
        assert_eq!(state.interpolated_offset(0.5), [-0.5, 0.0, 0.0]);
        assert!(source_head_short(true, 0.5));
        assert!(!source_head_short(true, 0.8));
        assert!(!source_head_short(false, 0.5));
    }
}
