//! Small API-owned records `horizon-gameplay`'s conversions name.
//!
//! Shapes copied from Horizon `horizon-mod-vocab` (`content/jar_inputs_error.rs`,
//! `command/suggestion.rs`, `world/game_rule_value.rs`, `client/key_mapping.rs`,
//! `world/phase.rs`, `content/declarations.rs`, `item/types.rs` ItemDisplayContext,
//! `content/resource.rs` ItemBar/ItemResource, `client/types.rs` boss bars,
//! `world/inside_write.rs`, `world/landing_write.rs`, `game.rs` BlockEdit),
//! with the Wire derives removed. Records only; no host behind them.

use crate::item::item_stack::ItemStack;
use crate::text::Text;
use crate::{BlockState, ItemKey, StatePredicate};

/// An accepted root's original-jar inputs could not be checked.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum JarInputsError {
    /// An exact original is unavailable, with every requiring mod retained.
    Missing(Box<MissingJar>),
    /// The accepted inputs or cache metadata could not be read.
    Io {
        /// The input file or cache directory.
        path: String,
        /// The filesystem diagnostic.
        message: String,
    },
    /// The accepted input record failed schema validation.
    Invalid {
        /// The accepted input record.
        path: String,
        /// The decoding or validation diagnostic.
        message: String,
    },
}
/// One missing original file and its owners.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct MissingJar {
    /// Every mod requiring this exact file, in load order.
    pub owners: Vec<String>,
    /// The original jar's id.
    pub id: String,
    /// The original jar's version.
    pub version: String,
    /// The exact file's SHA-512.
    pub sha512: String,
    /// Its expected cache path.
    pub path: String,
}
impl std::fmt::Display for JarInputsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(m) => write!(
                f,
                "{}: {} {}: {}",
                m.owners.join(", "),
                m.id,
                m.version,
                m.path
            ),
            Self::Io { path, message } | Self::Invalid { path, message } => {
                write!(f, "{path}: {message}")
            }
        }
    }
}
impl std::error::Error for JarInputsError {}
impl MissingJar {
    /// A missing exact file, retaining its requiring mods and original identity.
    pub fn new(
        owners: Vec<String>,
        id: String,
        version: String,
        sha512: String,
        path: String,
    ) -> Self {
        Self { owners, id, version, sha512, path }
    }
}

/// A command completion replacing a byte range of the input.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Suggestion {
    /// Start (inclusive) and end (exclusive) byte offsets.
    pub range: (usize, usize),
    /// Replacement text.
    pub text: String,
    /// Optional explanation of the completion.
    pub tooltip: Option<String>,
    /// Numeric sort value for integer completions.
    pub int_value: Option<i32>,
}
impl Suggestion {
    /// Construct a completion without a tooltip or numeric sort value.
    pub fn new(range: (usize, usize), text: impl Into<String>) -> Self {
        Self { range, text: text.into(), tooltip: None, int_value: None }
    }
}

/// A registered game rule's typed value. Case order is part of the wasm link contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum GameRuleValue {
    /// Boolean game rule value.
    Bool(bool),
    /// Signed integer game rule value.
    Int(i32),
}
impl std::fmt::Display for GameRuleValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bool(value) => write!(f, "{value}"),
            Self::Int(value) => write!(f, "{value}"),
        }
    }
}

/// A game rule declared by a mod during registration.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct GameRuleDecl {
    /// Namespaced rule identifier.
    pub name: String,
    /// Category identifier, resolved after every mod registers.
    pub category: String,
    /// The rule's type and its initial value in a new world.
    pub default: GameRuleDefault,
}

/// A declared rule's type and initial value, as vanilla's `GameRuleType` (`BOOL` or `INT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GameRuleDefault {
    /// An on/off rule.
    Bool(bool),
    /// An integer rule: values outside `min..=max` are refused.
    Int {
        /// Initial value, within `min..=max`.
        default: i32,
        /// Smallest accepted value.
        min: i32,
        /// Largest accepted value.
        max: i32,
    },
}

/// A declared block entity type and the block identifiers it supports.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct BlockEntityTypeDecl {
    /// Namespaced type identifier validated during registration.
    pub id: String,
    /// Supported block identifiers, in declaration order.
    pub blocks: Vec<String>,
}

impl BlockEntityTypeDecl {
    /// A declaration for `id` supporting `blocks`, in declaration order.
    pub fn new(id: String, blocks: Vec<String>) -> Self {
        Self { id, blocks }
    }
}

/// The screens in which two mappings can conflict.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyConflictContext {
    /// Conflicts on every screen.
    #[default]
    Universal,
    /// Conflicts while playing.
    InGame,
    /// Conflicts in a GUI.
    Gui,
}
impl KeyConflictContext {
    /// Whether these screen contexts overlap.
    pub fn conflicts(self, other: Self) -> bool {
        self == Self::Universal || other == Self::Universal || self == other
    }
}

/// The owning boundary that starts a data load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DataLoadOrigin {
    /// Server data loading, including a reload.
    ServerDataLoad,
    /// Client resource preloading.
    ClientPreload,
}

/// The side that owns a resource-generation loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoopSide {
    /// A server loop.
    Server,
    /// A client loop.
    Client,
}

/// `ItemDisplayContext`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ItemDisplayContext {
    /// No transform; the model as authored.
    None,
    /// Held in the left hand, seen from outside.
    ThirdPersonLeftHand,
    /// Held in the right hand, seen from outside.
    ThirdPersonRightHand,
    /// Held in the left hand, seen by its owner.
    FirstPersonLeftHand,
    /// Held in the right hand, seen by its owner.
    FirstPersonRightHand,
    /// Worn on the head.
    Head,
    /// Drawn in an inventory slot.
    Gui,
    /// Dropped as an item entity.
    Ground,
    /// Hung in an item frame.
    Fixed,
    /// Standing on a shelf.
    OnShelf,
}

/// A visible item bar: its width out of thirteen pixels and its RGB colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemBar {
    /// Width out of thirteen pixels.
    pub width: i32,
    /// RGB color of the filled bar.
    pub color: u32,
}

/// An item and its components, without a count, as NeoForge's `ItemResource`:
/// what a slot holds. An empty slot holds none.
#[derive(Clone, Debug)]
pub struct ItemResource(pub(crate) ItemStack);
// A resource is an item with its components, without a count, so equality
// is `matches` on the other resource's stack. Deriving it from the inner
// stack would also compare that stack's count, making two resources for
// the same item and components unequal whenever the stored count was not
// normalized to one.
impl PartialEq for ItemResource {
    fn eq(&self, other: &Self) -> bool {
        self.matches(other.as_stack())
    }
}
impl Eq for ItemResource {}
impl ItemResource {
    /// What `stack` is, whatever its count.
    pub fn of(stack: &ItemStack) -> Self {
        let mut stack = stack.clone();
        stack.set_count(1).expect("one item is nonempty");
        // The bundle selection is runtime state of the source stack's
        // snapshot, not part of the item or its components: equality and
        // `matches` ignore it, so the resource must not carry a stale
        // index into `as_stack`/`to_stack`, where it would resurface on
        // a stack materialized from an otherwise equal resource.
        stack.set_bundle_selected(-1);
        Self(stack)
    }
    /// The item's process-local identity.
    pub fn item(&self) -> ItemKey {
        self.0.item()
    }
    /// Borrow the resource's single-item stack without cloning its component patch.
    pub fn as_stack(&self) -> &ItemStack {
        &self.0
    }
    /// `count` of it as a stack, or none for an empty result.
    pub fn to_stack(&self, count: u32) -> Option<ItemStack> {
        // Refuse the empty result before cloning the stored stack.
        if count == 0 {
            return None;
        }
        let mut stack = self.0.clone();
        stack.set_count(count).ok()?;
        // As in `of`: a materialized stack starts with no bundle
        // selection, even if this resource was built around a stack
        // that still carried one.
        stack.set_bundle_selected(-1);
        Some(stack)
    }
    /// Whether `stack` is this item with these components.
    pub fn matches(&self, stack: &ItemStack) -> bool {
        self.0.is_stackable_with(stack)
    }
}

/// A boss bar's colour (`BossBarColor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BossBarColor {
    Pink,
    Blue,
    Red,
    Green,
    Yellow,
    Purple,
    White,
}
impl BossBarColor {
    /// Every color, in ordinal order.
    pub const ALL: [Self; 7] = [
        Self::Pink,
        Self::Blue,
        Self::Red,
        Self::Green,
        Self::Yellow,
        Self::Purple,
        Self::White,
    ];
    /// `BossBarColor.getName`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pink => "pink",
            Self::Blue => "blue",
            Self::Red => "red",
            Self::Green => "green",
            Self::Yellow => "yellow",
            Self::Purple => "purple",
            Self::White => "white",
        }
    }
}

/// A boss bar's overlay (`BossBarOverlay`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BossBarOverlay {
    Progress,
    Notched6,
    Notched10,
    Notched12,
    Notched20,
}
impl BossBarOverlay {
    /// Every overlay, in ordinal order.
    pub const ALL: [Self; 5] = [
        Self::Progress,
        Self::Notched6,
        Self::Notched10,
        Self::Notched12,
        Self::Notched20,
    ];
    /// `BossBarOverlay.getName`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Progress => "progress",
            Self::Notched6 => "notched_6",
            Self::Notched10 => "notched_10",
            Self::Notched12 => "notched_12",
            Self::Notched20 => "notched_20",
        }
    }
}

/// One boss bar the client shows (vanilla's `LerpingBossEvent`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientBossBar {
    /// The bar's UUID, as the server's boss event packets name it.
    pub uuid: u128,
    /// The title drawn above the bar.
    pub name: Text,
    /// The fill drawn this frame, 0 to 1.
    pub progress: f32,
    /// The bar's color.
    pub color: BossBarColor,
    /// The notches drawn over it.
    pub overlay: BossBarOverlay,
    /// Whether it darkens the sky (`shouldDarkenScreen`).
    pub darken_screen: bool,
    /// Whether it plays the boss music (`shouldPlayBossMusic`).
    pub play_boss_music: bool,
    /// Whether it thickens the fog (`shouldCreateWorldFog`).
    pub create_world_fog: bool,
}

/// A write at the block an entity is inside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsideWrite {
    /// `Level.setBlockAndUpdate(pos, state)`, notifying neighbors and clients.
    SetBlock(BlockState),
    /// `Level.destroyBlock(pos, drop)`, with or without resource drops.
    DestroyBlock {
        /// Whether the destroyed block drops its resources.
        drop: bool,
    },
}

/// A write at the block an entity landed on (`Block.fallOn`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandingWrite {
    /// `Level.setBlockAndUpdate(pos, state)`, notifying neighbors and clients.
    SetBlock(BlockState),
    /// `Level.destroyBlock(pos, drop)`, with or without resource drops.
    DestroyBlock {
        /// Whether the destroyed block drops its resources.
        drop: bool,
    },
}

/// Which of a column's heights (`Heightmap.Types`) a run's `y` counts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Heightmap {
    WorldSurface,
    MotionBlocking,
    MotionBlockingNoLeaves,
    OceanFloor,
}
/// A run: `height` blocks up a column from `y`, set to palette entry `block`,
/// only where filter `only` matches when one is given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockRun {
    pub x: i32,
    pub z: i32,
    pub y: i32,
    pub height: u32,
    pub surface: Option<Heightmap>,
    pub block: u32,
    pub only: Option<u32>,
}
/// A bulk edit of complete typed states and partial predicates, named by run
/// indices; NBT is not supported.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct BlockEdit {
    /// Complete states to write; properties are never parsed from command strings.
    pub palette: Vec<BlockState>,
    /// Partial block or tag predicates; omitted properties are wildcards.
    pub filters: Vec<StatePredicate>,
    pub runs: Vec<BlockRun>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_resource_equality_ignores_count_but_not_components() {
        let key = ItemKey::intern("minecraft:iron_sword");
        let one = ItemResource::of(&ItemStack::new(key, 1).unwrap());
        let many = ItemResource::of(&ItemStack::new(key, 64).unwrap());
        assert_eq!(one, many);
        // Even a resource whose stored stack was never normalized to a
        // single item is the same resource: it carries no count.
        let unnormalized = ItemResource(ItemStack::new(key, 64).unwrap());
        assert_eq!(one, unnormalized);
        assert!(one.matches(unnormalized.as_stack()));

        let mut damaged_stack = ItemStack::new(key, 1).unwrap();
        damaged_stack.set_damage(5);
        let damaged = ItemResource::of(&damaged_stack);
        assert_ne!(one, damaged);
        assert!(!one.matches(damaged.as_stack()));

        let other_key = ItemKey::intern("minecraft:golden_sword");
        let other = ItemResource::of(&ItemStack::new(other_key, 1).unwrap());
        assert_ne!(one, other);
    }

    #[test]
    fn item_resource_does_not_carry_bundle_selection() {
        let key = ItemKey::intern("minecraft:bundle");
        let mut selected = ItemStack::new(key, 4).unwrap();
        selected.set_bundle_selected(2);

        // The selection is snapshot state, not identity: the resource
        // equals one built from an unselected stack, and neither its
        // borrowed stack nor a materialized one may resurrect the
        // stale index.
        let resource = ItemResource::of(&selected);
        assert_eq!(resource, ItemResource::of(&ItemStack::new(key, 1).unwrap()));
        assert_eq!(resource.as_stack().bundle_selected(), -1);
        assert_eq!(resource.as_stack().count(), 1);
        let materialized = resource.to_stack(3).unwrap();
        assert_eq!(materialized.bundle_selected(), -1);
        assert_eq!(materialized.count(), 3);
        assert!(resource.matches(&materialized));

        // Even a resource built directly around a selected stack
        // materializes without the selection.
        let unnormalized = ItemResource(selected);
        let materialized = unnormalized.to_stack(2).unwrap();
        assert_eq!(materialized.bundle_selected(), -1);
        assert_eq!(materialized.count(), 2);

        // An empty result is still refused.
        assert!(resource.to_stack(0).is_none());
    }
}
