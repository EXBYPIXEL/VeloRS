//! Content declaration records, with upstream shapes
//! (`horizon-mod-package/src/content.rs`). Only the declarations
//! `horizon-gameplay`'s conversions and `horizon-items` name; the content
//! loader/validator that consumes them upstream is not in the shim.

use serde::Deserialize;
use std::collections::BTreeMap;

pub use horizon_core::arm_pose::ArmPose;

/// Vanilla's `DyeColor` names, by id. (Verbatim from upstream.)
pub const DYE_COLORS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// A block entity type declared in code, with the blocks it supports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockEntityType {
    pub id: String,
    pub blocks: Vec<String>,
}

/// What a declared block changes from its template; unset keeps the
/// template's value.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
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
    #[serde(default)]
    pub push_reaction: Option<PushReaction>,
    pub occludes: Option<bool>,
    pub destroy_overlay: Option<bool>,
    #[serde(default)]
    pub instrument: Option<NoteInstrument>,
    pub ignited_by_lava: Option<bool>,
    pub replaceable: Option<bool>,
    pub skip_same_block_faces: Option<bool>,
}

/// Vanilla's `NoteBlockInstrument`, by its constant's name.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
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
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PushReaction {
    PushPull,
    Push,
    Popped,
    Immoveable,
    IgnoreEntity,
}

/// Vanilla's `RenderShape`, by its constant's name.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RenderShape {
    Model,
    EntityblockAnimated,
    Invisible,
}

/// Which of a block's states get random ticks.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum RandomTicks {
    All(bool),
    States {
        property: String,
        values: Vec<String>,
    },
}

impl RandomTicks {
    pub fn applies(&self, combo: &[(String, String)]) -> bool {
        match self {
            RandomTicks::All(all) => *all,
            RandomTicks::States { property, values } => combo
                .iter()
                .any(|(name, value)| name == property && values.contains(value)),
        }
    }
}

/// Values selected by one property or an ordered tuple of state properties.
#[derive(Clone, Debug, PartialEq)]
pub struct StateValues<T> {
    pub property: String,
    pub properties: Vec<String>,
    pub values: BTreeMap<String, T>,
    pub default: Option<T>,
}

impl<'de, T> Deserialize<'de> for StateValues<T>
where
    T: Deserialize<'de>,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, bound(deserialize = "T: Deserialize<'de>"))]
        struct Raw<T> {
            #[serde(default)]
            property: String,
            #[serde(default)]
            properties: Vec<String>,
            #[serde(default)]
            values: BTreeMap<String, T>,
            default: Option<T>,
        }
        let mut raw = Raw::deserialize(deserializer)?;
        // The singular form names the same selector as a one-element
        // tuple; fold it into `properties`, the field consumers read,
        // so a `"property"`-only declaration does not lose its selector.
        if raw.properties.is_empty() && !raw.property.is_empty() {
            raw.properties.push(raw.property.clone());
        }
        Ok(Self {
            property: raw.property,
            properties: raw.properties,
            values: raw.values,
            default: raw.default,
        })
    }
}

/// Block-local boxes selected by one state property or an ordered tuple.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct BlockShapes(pub StateValues<Vec<[f64; 6]>>);

impl std::ops::Deref for BlockShapes {
    type Target = StateValues<Vec<[f64; 6]>>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for BlockShapes {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Light emitted by a state, as an integer from 0 to 15.
pub type StateLight = StateValues<u8>;

/// The querying entity class, captured by the real caller.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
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
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct VanillaBlockShapes {
    pub blocks: Vec<String>,
    #[serde(default)]
    pub outline_context_shapes: BTreeMap<ShapeEntityKind, VanillaShape>,
    #[serde(default)]
    pub collision_context_shapes: BTreeMap<ShapeEntityKind, VanillaShape>,
}

impl<'de> Deserialize<'de> for VanillaShape {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Clip {
            clip: [f64; 6],
        }
        let value = serde_json::Value::deserialize(d)?;
        if value.get("clip").is_some() {
            let Clip { clip } = serde_json::from_value(value).map_err(serde::de::Error::custom)?;
            Ok(Self::Clip(clip))
        } else {
            serde_json::from_value(value)
                .map(Self::Table)
                .map_err(serde::de::Error::custom)
        }
    }
}

/// A state property a block declares on its own, beside its template's.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum StateProperty {
    Boolean,
    Enum { values: Vec<String> },
}

impl StateProperty {
    pub fn values(&self) -> Vec<&str> {
        match self {
            StateProperty::Boolean => vec!["false", "true"],
            StateProperty::Enum { values } => values.iter().map(String::as_str).collect(),
        }
    }
}

/// The paired blocks and vertical direction of a content growing plant.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GrowingPlant {
    pub head: String,
    pub body: String,
    pub direction: GrowingPlantDirection,
    #[serde(default)]
    pub kelp: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GrowingPlantDirection {
    Up,
    Down,
}

/// A block the mod adds: a vanilla template's behaviour, states and shapes
/// under a new id, with `properties` applied. (Upstream field set.)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    pub id: String,
    pub template: String,
    pub growing_plant: Option<GrowingPlant>,
    pub properties: BlockProperties,
    pub shapes: Option<BlockShapes>,
    pub collision_shapes: Option<BlockShapes>,
    pub outline_context_shapes: BTreeMap<ShapeEntityKind, BlockShapes>,
    pub collision_context_shapes: BTreeMap<ShapeEntityKind, BlockShapes>,
    pub interaction_shapes: Option<BlockShapes>,
    pub state_light: Option<StateLight>,
    pub state_properties: BTreeMap<String, StateProperty>,
    pub default_state: BTreeMap<String, String>,
    pub item: bool,
    pub own_item_name: bool,
    pub open_sound: Option<String>,
    pub close_sound: Option<String>,
    pub block_item: Option<String>,
    pub pick_item: Option<String>,
    pub components: BTreeMap<String, serde_json::Value>,
    pub menu: Option<String>,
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
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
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
impl WorldFluid {
    pub fn check(&self) -> Result<(), String> {
        if self.tick_delay < 1 {
            return Err("tick_delay is 1 or more".into());
        }
        if !(1..=7).contains(&self.drop_off) {
            return Err("drop_off is 1 to 7".into());
        }
        if !(1..=4).contains(&self.slope_find_distance) {
            return Err("slope_find_distance is 1 to 4".into());
        }
        Ok(())
    }
}

/// How a fluid the mod names looks on the client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FluidLook {
    pub id: String,
    pub sprite: Option<String>,
    pub tint: Option<u32>,
    pub world: Option<WorldFluid>,
}
impl FluidLook {
    pub fn flowing_id(&self) -> String {
        match self.id.split_once(':') {
            Some((namespace, path)) => format!("{namespace}:flowing_{path}"),
            None => format!("flowing_{}", self.id),
        }
    }
    pub fn bucket_id(&self) -> Option<String> {
        self.world
            .filter(|world| world.bucket)
            .map(|_| format!("{}_bucket", self.id))
    }
    pub fn world_block(&self) -> Option<Block> {
        self.world.map(|_| Block {
            id: self.id.clone(),
            template: "minecraft:water".into(),
            ..Block::default()
        })
    }
    pub fn world_bucket(&self) -> Option<Item> {
        self.bucket_id().map(|id| Item {
            id,
            template: "minecraft:water_bucket".into(),
            crafting_remainder: Some("minecraft:bucket".into()),
            ..Item::default()
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

/// An item the mod adds: a vanilla template item's components under a new
/// id, with these changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub id: String,
    pub template: String,
    pub max_stack_size: Option<u8>,
    pub rarity: Option<Rarity>,
    pub components: BTreeMap<String, serde_json::Value>,
    pub crafting_remainder: Option<String>,
    pub block: Option<String>,
    pub arm_pose: Option<ArmPose>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn singular_property_is_folded_into_properties() {
        let light: StateLight =
            serde_json::from_str(r#"{"property":"lit","values":{"true":15},"default":0}"#)
                .unwrap();
        assert_eq!(light.property, "lit");
        assert_eq!(light.properties, ["lit"]);
        assert_eq!(light.values.get("true"), Some(&15));
        assert_eq!(light.default, Some(0));

        // The tuple form is left as declared.
        let tuple: StateLight = serde_json::from_str(
            r#"{"properties":["facing","lit"],"values":{"north,true":15}}"#,
        )
        .unwrap();
        assert_eq!(tuple.properties, ["facing", "lit"]);
        assert_eq!(tuple.default, None);
    }
}
