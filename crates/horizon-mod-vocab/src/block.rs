//! Block state values, metadata, predicates, and content declarations.
//!
//! `BlockState`/`BlockMetadata`/`StatePredicate` copied from Horizon
//! `horizon-mod-vocab` (`block/block_state.rs`, `block/block_metadata.rs`,
//! `state_predicate.rs`, `block/block_states.rs` StateConstraint) with Wire
//! derives removed; the `Tags` service behind `StatePredicate::tag` is not
//! in the Bedrock shim (no mod host), so only the block constructor and the
//! transport record remain. Content declarations (`Block`, `Item`, …)
//! mirror the upstream record shapes `horizon-gameplay`'s conversions read,
//! field for field against `horizon-mod-package`'s content records.

use crate::arm_pose::ArmPose;
use crate::{BlockKey, Tag, TagKey};
use std::collections::BTreeMap;

/// Transport form for a process-local state. Mods use the BlockState facade,
/// not this record.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct BlockStateRecord {
    /// Process-local block key, not a saved block name.
    pub block: BlockKey,
    /// State ordinal within the block's definition.
    pub state: u16,
}
impl BlockStateRecord {
    /// Construct transport data; registry-dependent bounds belong to the receiving boundary.
    pub const fn new(block: BlockKey, state: u16) -> Self {
        Self { block, state }
    }
}

/// A refused metadata read or state operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BlockStateError {
    /// Metadata is unavailable in this context.
    Unavailable,
    /// The context does not contain the block key.
    UnknownBlock,
    /// The ordinal is outside the block definition.
    UnknownState,
    /// Constraint index naming a missing property.
    UnknownProperty(u32),
    /// Constraint index naming an invalid value.
    InvalidValue(u32),
    /// Constraint index repeating a property.
    DuplicateProperty(u32),
    /// The requested combination is not a registered state.
    InvalidCombination,
}
impl From<horizon_mod_runtime::block_definitions::StateError> for BlockStateError {
    fn from(error: horizon_mod_runtime::block_definitions::StateError) -> Self {
        use horizon_mod_runtime::block_definitions::StateError;
        match error {
            StateError::UnknownState => Self::UnknownState,
            StateError::UnknownProperty(index) => Self::UnknownProperty(index as u32),
            StateError::InvalidValue(index) => Self::InvalidValue(index as u32),
            StateError::DuplicateProperty(index) => Self::DuplicateProperty(index as u32),
            StateError::InvalidCombination => Self::InvalidCombination,
        }
    }
}

/// A property constraint used when matching a state.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct StateConstraint {
    /// Property name.
    pub name: String,
    /// Required serialized value.
    pub value: String,
}
impl StateConstraint {
    /// Construct a property constraint.
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self { name: name.into(), value: value.into() }
    }
}

/// Read-only metadata, lent by a host's block-states service or a tint worker.
#[doc(hidden)]
pub trait BlockMetadata {
    /// Borrow the canonical block name from this context's retained registry.
    fn name(&self, block: BlockKey) -> Result<&str, BlockStateError>;
    /// Borrow a property's serialized value; a missing property returns None.
    fn property(
        &self,
        state: BlockStateRecord,
        name: &str,
    ) -> Result<Option<&str>, BlockStateError>;
    /// Visit each property name and serialized value of `state` in name order.
    fn visit_properties(
        &self,
        state: BlockStateRecord,
        visit: &mut dyn FnMut(&str, &str),
    ) -> Result<(), BlockStateError>;
    /// Change one property while retaining the others.
    fn with(
        &self,
        state: BlockStateRecord,
        name: &str,
        value: &str,
    ) -> Result<BlockStateRecord, BlockStateError>;
    /// Apply partial constraints to the block's default state.
    fn of(
        &self,
        block: BlockKey,
        properties: &[StateConstraint],
    ) -> Result<BlockStateRecord, BlockStateError>;
}

/// The definition for `block`, refusing a key present in only one of the
/// parallel name/definition tables: such a half-published block is not a
/// known block, so every metadata read must agree on `UnknownBlock`
/// instead of `name` succeeding where `property` (or vice versa) refuses.
fn definition(
    blocks: &horizon_mod_runtime::block_definitions::Blocks,
    block: BlockKey,
) -> Result<&horizon_mod_runtime::block_definitions::BlockDefinition, BlockStateError> {
    let index = block.0 as usize;
    if blocks.names.entries.get(index).is_none() {
        return Err(BlockStateError::UnknownBlock);
    }
    blocks
        .definitions
        .get(index)
        .ok_or(BlockStateError::UnknownBlock)
}

impl BlockMetadata for horizon_mod_runtime::block_definitions::Blocks {
    fn name(&self, block: BlockKey) -> Result<&str, BlockStateError> {
        definition(self, block)?;
        self.names
            .entries
            .get(block.0 as usize)
            .map(|entry| entry.id.as_str())
            .ok_or(BlockStateError::UnknownBlock)
    }
    fn property(
        &self,
        state: BlockStateRecord,
        name: &str,
    ) -> Result<Option<&str>, BlockStateError> {
        definition(self, state.block)?
            .property(state.state, name)
            .map_err(Into::into)
    }
    fn visit_properties(
        &self,
        state: BlockStateRecord,
        visit: &mut dyn FnMut(&str, &str),
    ) -> Result<(), BlockStateError> {
        definition(self, state.block)?
            .visit_properties(state.state, visit)
            .map_err(Into::into)
    }
    fn with(
        &self,
        state: BlockStateRecord,
        name: &str,
        value: &str,
    ) -> Result<BlockStateRecord, BlockStateError> {
        let ordinal = definition(self, state.block)?.with(state.state, name, value)?;
        Ok(BlockStateRecord::new(state.block, ordinal))
    }
    fn of(
        &self,
        block: BlockKey,
        properties: &[StateConstraint],
    ) -> Result<BlockStateRecord, BlockStateError> {
        let definition = definition(self, block)?;
        // Typical blocks carry few properties: resolve on a stack buffer
        // instead of heap-allocating a tuple Vec per call; only wider
        // constraint lists take the heap path. Semantics and error
        // indices are identical on both paths.
        let ordinal = if properties.len() <= 8 {
            let mut buffer = [("", ""); 8];
            for (slot, property) in buffer.iter_mut().zip(properties) {
                *slot = (property.name.as_str(), property.value.as_str());
            }
            definition.of(&buffer[..properties.len()])?
        } else {
            let constraints: Vec<_> = properties
                .iter()
                .map(|p| (p.name.as_str(), p.value.as_str()))
                .collect();
            definition.of(&constraints)?
        };
        Ok(BlockStateRecord::new(block, ordinal))
    }
}

/// A block and its local state ordinal. Persist canonical names and
/// properties, not this value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct BlockState {
    block: BlockKey,
    state: u16,
}
impl BlockState {
    /// The block this state belongs to, without needing a host or metadata lookup.
    pub const fn block(self) -> BlockKey {
        self.block
    }
    /// Its process-local ordinal, not the game's numeric state identifier.
    pub const fn ordinal(self) -> u16 {
        self.state
    }
    /// Borrow a property from the supplied immutable metadata; a missing
    /// property is `None`.
    pub fn property<'a>(
        self,
        metadata: &'a dyn BlockMetadata,
        name: &str,
    ) -> Result<Option<&'a str>, BlockStateError> {
        metadata.property((&self).into(), name)
    }
    /// Visit each property name and serialized value of this state in name order.
    pub fn visit_properties(
        self,
        metadata: &dyn BlockMetadata,
        mut visit: impl FnMut(&str, &str),
    ) -> Result<(), BlockStateError> {
        metadata.visit_properties((&self).into(), &mut visit)
    }
    /// Return a state with one property changed.
    pub fn with(
        self,
        metadata: &dyn BlockMetadata,
        name: &str,
        value: &str,
    ) -> Result<Self, BlockStateError> {
        metadata.with((&self).into(), name, value).map(Into::into)
    }
    /// Start at the block's default and apply partial property constraints.
    pub fn of(
        metadata: &dyn BlockMetadata,
        block: BlockKey,
        properties: &[StateConstraint],
    ) -> Result<Self, BlockStateError> {
        metadata.of(block, properties).map(Into::into)
    }
}
impl From<BlockStateRecord> for BlockState {
    fn from(value: BlockStateRecord) -> Self {
        Self { block: value.block, state: value.state }
    }
}
impl From<&BlockState> for BlockStateRecord {
    fn from(value: &BlockState) -> Self {
        Self::new(value.block, value.state)
    }
}

/// A block or tag filter, with unspecified properties left as wildcards.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct StatePredicate {
    target: StatePredicateTarget,
    constraints: Vec<StateConstraint>,
}

/// Derived transport selector, not an engine predicate.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatePredicateTarget {
    Block(BlockKey),
    Tag(TagKey),
}
/// Derived transport. The game validates its constraints before compiling any edit.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct StatePredicateRecord {
    pub target: StatePredicateTarget,
    pub constraints: Vec<StateConstraint>,
}
impl StatePredicateRecord {
    /// Construct the derived transport record.
    pub fn new(target: StatePredicateTarget, constraints: Vec<StateConstraint>) -> Self {
        Self { target, constraints }
    }
}
impl StatePredicate {
    /// A block filter; unknown properties, illegal values and duplicate
    /// properties refuse.
    pub fn block(
        metadata: &dyn BlockMetadata,
        block: BlockKey,
        constraints: &[StateConstraint],
    ) -> Result<Self, BlockStateError> {
        let target = StatePredicateTarget::Block(block);
        validate(metadata, target, constraints)?;
        Ok(Self { target, constraints: constraints.to_vec() })
    }
    /// The exact block this predicate selects, if it is not a tag filter.
    pub fn block_key(&self) -> Option<BlockKey> {
        match self.target {
            StatePredicateTarget::Block(key) => Some(key),
            _ => None,
        }
    }
    /// The tag this predicate selects, if it is not an exact block filter.
    pub fn tag_key(&self) -> Option<TagKey> {
        match self.target {
            StatePredicateTarget::Tag(key) => Some(key),
            _ => None,
        }
    }
    /// Explicit property requirements; all must match.
    pub fn constraints(&self) -> &[StateConstraint] {
        &self.constraints
    }
}
fn validate(
    metadata: &dyn BlockMetadata,
    target: StatePredicateTarget,
    constraints: &[StateConstraint],
) -> Result<(), BlockStateError> {
    let default = match target {
        StatePredicateTarget::Block(block) => Some(BlockState::of(metadata, block, &[])?),
        StatePredicateTarget::Tag(_) => None,
    };
    for (input, constraint) in constraints.iter().enumerate() {
        if constraints[..input]
            .iter()
            .any(|previous| previous.name == constraint.name)
        {
            return Err(BlockStateError::DuplicateProperty(input as u32));
        }
        if let Some(default) = default {
            match default.with(metadata, &constraint.name, &constraint.value) {
                Ok(_) | Err(BlockStateError::InvalidCombination) => {}
                Err(BlockStateError::UnknownProperty(_)) => {
                    return Err(BlockStateError::UnknownProperty(input as u32));
                }
                Err(BlockStateError::InvalidValue(_)) => {
                    return Err(BlockStateError::InvalidValue(input as u32));
                }
                Err(error) => return Err(error),
            }
        }
    }
    Ok(())
}
/// Validate unknown decoded transport at the owning game boundary.
#[doc(hidden)]
pub fn validate_state_predicate(
    metadata: &dyn BlockMetadata,
    predicate: &StatePredicate,
) -> Result<(), BlockStateError> {
    validate(metadata, predicate.target, &predicate.constraints)
}
impl From<StatePredicateRecord> for StatePredicate {
    fn from(value: StatePredicateRecord) -> Self {
        Self { target: value.target, constraints: value.constraints }
    }
}
impl From<&StatePredicate> for StatePredicateRecord {
    fn from(value: &StatePredicate) -> Self {
        Self { target: value.target, constraints: value.constraints.clone() }
    }
}

// ---- Content declarations (records only; the loader/validator is not in
// the shim). Field shapes mirror `horizon-mod-package`'s content records,
// which `horizon-gameplay` converts these into.

/// Vanilla's `NoteBlockInstrument`, by its constant's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NoteInstrument {
    Harp,
    Basedrum,
    Snare,
    Hat,
    Bass,
    Flute,
    Bell,
    Guitar,
    Chime,
    Xylophone,
    IronXylophone,
    CowBell,
    Didgeridoo,
    Bit,
    Banjo,
    Pling,
    Trumpet,
    TrumpetExposed,
    TrumpetOxidized,
    TrumpetWeathered,
    Zombie,
    Skeleton,
    Creeper,
    Dragon,
    WitherSkeleton,
    Piglin,
    CustomHead,
}

/// Vanilla's `PushReaction`, by its constant's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushReaction {
    PushPull,
    Push,
    Popped,
    Immoveable,
    IgnoreEntity,
}

/// Vanilla's `RenderShape`, by its constant's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderShape {
    Model,
    EntityblockAnimated,
    Invisible,
}

/// Which of a block's states get random ticks.
#[derive(Clone, Debug, PartialEq)]
pub enum RandomTicks {
    All(bool),
    States { property: String, values: Vec<String> },
}

/// What a declared block changes from its template; unset keeps the
/// template's value.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct BlockProperties {
    pub hardness: Option<f32>,
    pub explosion_resistance: Option<f32>,
    pub light: Option<u8>,
    pub dynamic_light: Option<bool>,
    pub requires_tool: Option<bool>,
    pub friction: Option<f32>,
    pub map_color: Option<u8>,
    pub sounds: Option<String>,
    pub random_ticks: Option<RandomTicks>,
    pub render_shape: Option<RenderShape>,
    pub push_reaction: Option<PushReaction>,
    pub occludes: Option<bool>,
    pub destroy_overlay: Option<bool>,
    pub instrument: Option<NoteInstrument>,
    pub ignited_by_lava: Option<bool>,
    pub replaceable: Option<bool>,
    pub skip_same_block_faces: Option<bool>,
}

/// Values selected by one property or an ordered tuple of state properties.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct StateValues<T> {
    pub properties: Vec<String>,
    pub values: BTreeMap<String, T>,
    pub default: Option<T>,
}

/// Block-local boxes selected by state properties.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct BlockShapes {
    pub properties: Vec<String>,
    pub values: BTreeMap<String, Vec<[f64; 6]>>,
    pub default: Option<Vec<[f64; 6]>>,
}

/// The querying entity class, captured by the real caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ShapeEntityKind {
    Item,
    Player,
    Living,
    Other,
}

/// A vanilla block's shape for one entity class.
#[derive(Clone, Debug, PartialEq)]
pub enum VanillaShape {
    Clip([f64; 6]),
    Table(BlockShapes),
}

/// Entity-context outlines and collisions for vanilla blocks.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct VanillaBlockShapes {
    pub blocks: Vec<String>,
    pub outline_context_shapes: BTreeMap<ShapeEntityKind, VanillaShape>,
    pub collision_context_shapes: BTreeMap<ShapeEntityKind, VanillaShape>,
}

/// A state property a block declares on its own, beside its template's.
#[derive(Clone, Debug, PartialEq)]
pub enum BlockStateProperty {
    Boolean,
    Enum { values: Vec<String> },
}

/// A block the mod adds: a vanilla template's behaviour, states and shapes
/// under a new id, with `properties` applied.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Block {
    pub id: String,
    pub template: String,
    pub properties: BlockProperties,
    pub shapes: Option<BlockShapes>,
    pub collision_shapes: Option<BlockShapes>,
    pub outline_context_shapes: BTreeMap<ShapeEntityKind, BlockShapes>,
    pub collision_context_shapes: BTreeMap<ShapeEntityKind, BlockShapes>,
    pub interaction_shapes: Option<BlockShapes>,
    pub state_light: Option<StateValues<u8>>,
    pub state_properties: BTreeMap<String, BlockStateProperty>,
    pub default_state: BTreeMap<String, String>,
    pub item: bool,
    pub use_block_description_prefix: bool,
    pub open_sound: Option<String>,
    pub close_sound: Option<String>,
    pub block_item: Option<String>,
    pub pick_item: Option<String>,
    /// Ordered component patch; `None` removes a component.
    pub components: Vec<(String, Option<Tag>)>,
    pub connects_to: Option<String>,
    pub thickness: Option<f32>,
    pub wood_type: Option<String>,
    pub wall_block: Option<String>,
    pub attachment_direction: Option<String>,
    pub sign_text_color: Option<String>,
    pub sign_text_glow: Option<bool>,
    pub base_block: Option<String>,
    pub scaffolding_collision: bool,
}

/// What makes a fluid exist in the world. Each value defaults to water's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct WorldFluid {
    pub tick_delay: i32,
    pub drop_off: i32,
    pub slope_find_distance: i32,
    pub source_conversion: bool,
    pub bucket: bool,
}
impl Default for WorldFluid {
    fn default() -> Self {
        Self {
            tick_delay: 5,
            drop_off: 1,
            slope_find_distance: 4,
            source_conversion: false,
            bucket: true,
        }
    }
}

/// An item rarity (`Rarity`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

/// An item the mod adds: a vanilla template item's components under a new
/// id, with these changed.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Item {
    pub id: String,
    pub template: String,
    pub max_stack_size: Option<u8>,
    pub rarity: Option<Rarity>,
    /// Ordered component patch; `None` removes a component.
    pub components: Vec<(String, Option<Tag>)>,
    pub crafting_remainder: Option<String>,
    pub block: Option<String>,
    pub arm_pose: Option<ArmPose>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_mod_runtime::block_definitions::{BlockDefinition, Blocks};
    use horizon_mod_runtime::registry_keys::{Names, Request};

    fn one_definition() -> BlockDefinition {
        let state = BTreeMap::from([("facing".to_owned(), "north".to_owned())]);
        BlockDefinition::new(&[&state], 0).expect("one-state definition")
    }

    fn one_name() -> Names {
        Names {
            entries: vec![Request { id: "minecraft:stone".to_owned(), mods: Vec::new() }],
            ..Names::default()
        }
    }

    #[test]
    fn half_published_block_is_unknown_to_every_metadata_read() {
        let key = BlockKey(0);
        let record = BlockStateRecord::new(key, 0);
        // Name without a definition, and definition without a name: both
        // are half-published, so no read may treat the key as known.
        for blocks in [
            Blocks { names: one_name(), definitions: Vec::new() },
            Blocks { names: Names::default(), definitions: vec![one_definition()] },
        ] {
            assert_eq!(blocks.name(key), Err(BlockStateError::UnknownBlock));
            assert_eq!(
                blocks.property(record, "facing"),
                Err(BlockStateError::UnknownBlock)
            );
            assert_eq!(
                blocks.visit_properties(record, &mut |_, _| {}),
                Err(BlockStateError::UnknownBlock)
            );
            assert_eq!(
                blocks.with(record, "facing", "north"),
                Err(BlockStateError::UnknownBlock)
            );
            assert_eq!(blocks.of(key, &[]), Err(BlockStateError::UnknownBlock));
        }
        // The fully published pair still answers every read.
        let blocks = Blocks { names: one_name(), definitions: vec![one_definition()] };
        assert_eq!(blocks.name(key), Ok("minecraft:stone"));
        assert_eq!(blocks.property(record, "facing"), Ok(Some("north")));
        assert_eq!(blocks.of(key, &[]), Ok(record));
    }

    #[test]
    fn of_resolves_across_stack_and_heap_constraint_paths() {
        // Ten boolean properties with every combination registered, so the
        // ordinal is the bitmask: the <=8 stack-buffer path and the >8 heap
        // path in `of` must resolve identically, error indices included.
        let states: Vec<BTreeMap<String, String>> = (0..1024u16)
            .map(|mask| {
                (0..10)
                    .map(|bit| {
                        (
                            format!("p{bit:02}"),
                            if (mask >> bit) & 1 == 1 { "true" } else { "false" }.to_owned(),
                        )
                    })
                    .collect()
            })
            .collect();
        let refs: Vec<&BTreeMap<String, String>> = states.iter().collect();
        let blocks = Blocks {
            names: one_name(),
            definitions: vec![BlockDefinition::new(&refs, 0).expect("all combinations")],
        };
        let key = BlockKey(0);
        let constraints = |count: usize| -> Vec<StateConstraint> {
            (0..count)
                .map(|bit| StateConstraint::new(format!("p{bit:02}"), "true"))
                .collect()
        };
        assert_eq!(blocks.of(key, &[]), Ok(BlockStateRecord::new(key, 0)));
        assert_eq!(
            blocks.of(key, &constraints(8)),
            Ok(BlockStateRecord::new(key, 255))
        );
        assert_eq!(
            blocks.of(key, &constraints(9)),
            Ok(BlockStateRecord::new(key, 511))
        );
        assert_eq!(
            blocks.of(key, &constraints(10)),
            Ok(BlockStateRecord::new(key, 1023))
        );
        let mut unknown = constraints(10);
        unknown[9] = StateConstraint::new("nope", "true");
        assert_eq!(
            blocks.of(key, &unknown),
            Err(BlockStateError::UnknownProperty(9))
        );
        let mut duplicate = constraints(3);
        duplicate[2] = StateConstraint::new("p00", "false");
        assert_eq!(
            blocks.of(key, &duplicate),
            Err(BlockStateError::DuplicateProperty(2))
        );
    }
}
