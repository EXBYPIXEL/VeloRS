//! Bedrock adaptation shim for Horizon's `horizon-mod-vocab`
//! (121,265 lines upstream plus a build-time code generator over the whole
//! Horizon repo, which cannot be vendored into a Bedrock server).
//!
//! This crate keeps the upstream crate/lib names (`horizon-mod-vocab`,
//! lib `mod_vocab`, depended on as `mod_api`) and provides **only the API
//! surface the vendored Horizon crates actually name**, with the upstream
//! record shapes (field names/types and enum variants, including
//! `#[non_exhaustive]` where upstream has it, which is why vendored
//! conversions carry `_ => unreachable!(..)` arms). It is a vocabulary:
//! plain records and small pure helpers, no mod loading, no dispatch, no
//! wasm/native host. Bedrock plugin support lives in `src/plugins.rs`;
//! wiring these records to it is future work, recorded in PROVENANCE.md.
//!
//! Types are grouped as upstream groups them where that is cheap; the
//! module paths vendored code names (`mod_api::item::item_stack`,
//! `mod_api::client::hud_layout`, `mod_api::text`, `mod_api::wire`,
//! `mod_api::world::snapshots`, `mod_api::__private`) are preserved.
#![forbid(unsafe_code)]
extern crate self as mod_api;

pub mod arm_pose;
pub mod block;
pub mod client;
pub mod crafting;
pub mod health;
pub mod item_model_context;
pub mod keys;
pub mod merchant;
pub mod small;
pub mod snapshots;
pub mod text;
pub mod wire;
pub use arm_pose::{ArmAngles, ArmPose, CustomArmPose};
pub use block::{
    Block, BlockMetadata, BlockProperties, BlockShapes, BlockState, BlockStateError,
    BlockStateProperty, BlockStateRecord, Item, NoteInstrument, PushReaction, RandomTicks,
    Rarity, RenderShape, ShapeEntityKind, StateConstraint, StatePredicate, StatePredicateRecord,
    StatePredicateTarget, StateValues, VanillaBlockShapes, VanillaShape, WorldFluid,
};
pub use client::particles::{FireworkExplosion, FireworksRequest, ParticleOptions};
pub use crafting::{
    FireworkShape, FireworkShapeIngredient, Ingredient, IngredientKeysError, IngredientRule,
    Recipe, RecipeRule, RecipeTemplate, RecipeTrimPattern, Shape,
};
pub use health::{DamageContainer, DamageValues, Reduction, ReductionChange};
pub use item_model_context::{ItemModelLevel, ItemModelOwner};
pub use keys::{
    BlockKey, DimensionKey, EntityRef, GlobalPos, Identifier, ItemKey, ParticleKey, Tag, TagKey,
};
pub use horizon_core::geometry::Direction;
pub use horizon_core::position::BlockPos;
pub use merchant::{ItemCost, MerchantOffer};
pub use small::{
    BlockEdit, BlockEntityTypeDecl, BlockRun, BossBarColor, BossBarOverlay, ClientBossBar,
    DataLoadOrigin, GameRuleDecl, GameRuleDefault, GameRuleValue, Heightmap, InsideWrite,
    ItemBar, ItemDisplayContext, ItemResource, JarInputsError, KeyConflictContext, LandingWrite,
    LoopSide, MissingJar, Suggestion,
};
pub use snapshots::PlacementContext;
pub use text::Text;
// `ItemStack` is defined once, in `item::item_stack`; the two re-exports
// below (`item::ItemStack` and the crate-root `ItemStack`) are aliases of
// that one type, matching upstream's module and root export paths. Neither
// is a duplicate definition, and removing either breaks a named path. The
// engine's own `horizon-items` stack type is a separate type, converted at
// the API boundary, not this record.
pub mod item {
    pub mod containers;
    pub mod item_stack;
    pub mod menu;
    pub mod stations;
    pub use containers::ModBlockEntity;
    pub use item_stack::{Components, ItemStack, StackError, StackWriteError};
}
pub use item::{ItemStack, ModBlockEntity, StackError, StackWriteError};
pub mod world {
    pub use crate::snapshots;
}

/// Which installations must carry a package, not the executing host's side.
/// (Upstream: `content/package_side.rs`, verbatim minus the Wire derive.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Side {
    /// Local content, not compared with the server's mods when joining.
    #[default]
    Client,
    /// Both installations; the server tells clients which version it expects.
    Both,
    /// Only the server needs it.
    Server,
}

/// Dispatch ordering of one package dependency against its owner.
/// (Upstream: `world/package_details.rs`.)
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum DependencyOrder {
    /// The dependency dispatches before its owner (the default).
    #[default]
    After,
    /// The owner dispatches before the dependency.
    Before,
    /// Do not impose a dispatch edge.
    None,
}

/// How a code package runs. (Upstream: `world/package_details.rs`.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PackageRuntime {
    Native,
    Wasm,
}

/// The meaning of one manifest declaration about another package.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DependencyKind {
    Required,
    Optional,
    Incompatible,
    Discouraged,
    LoadBefore,
}

/// One dependency, incompatibility, discouragement or ordering declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PackageDependency {
    pub(crate) id: String,
    pub(crate) version: String,
    pub(crate) kind: DependencyKind,
    pub(crate) order: DependencyOrder,
    pub(crate) side: Side,
    pub(crate) reason: Option<String>,
    pub(crate) url: Option<String>,
}

impl PackageDependency {
    pub fn new(
        id: String,
        version: String,
        kind: DependencyKind,
        order: DependencyOrder,
        side: Side,
        reason: Option<String>,
        url: Option<String>,
    ) -> Self {
        Self { id, version, kind, order, side, reason, url }
    }
    pub fn id(&self) -> &str { &self.id }
    pub fn version(&self) -> &str { &self.version }
    pub fn kind(&self) -> DependencyKind { self.kind }
    pub fn order(&self) -> DependencyOrder { self.order }
    pub fn side(&self) -> Side { self.side }
    pub fn reason(&self) -> Option<&str> { self.reason.as_deref() }
    pub fn url(&self) -> Option<&str> { self.url.as_deref() }
}

/// One value of a manifest's `[properties]` table.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum PropertyValue {
    String(String),
    Integer(i64),
    Float(f64),
    Boolean(bool),
}

/// The descriptive part of a package's manifest.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct PackageDetails {
    pub name: String,
    pub description: String,
    pub authors: Vec<String>,
    pub license: String,
    pub homepage: Option<String>,
    pub issues: Option<String>,
    pub icon_path: Option<String>,
    pub runtime: Option<PackageRuntime>,
    pub properties: std::collections::BTreeMap<String, PropertyValue>,
}

/// Whether a package contains compiled code or content alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PackageKind {
    Code,
    Content,
}

/// Read-only package metadata available during registration.
/// (Upstream: `world/phase.rs`, methods verbatim.)
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PackageInfo {
    pub(crate) id: String,
    pub(crate) version: String,
    pub(crate) kind: PackageKind,
    pub(crate) side: Side,
    pub(crate) namespaces: Vec<String>,
    pub(crate) dependencies: Vec<PackageDependency>,
    pub(crate) details: PackageDetails,
}

impl PackageInfo {
    pub fn new(
        id: String,
        version: String,
        kind: PackageKind,
        side: Side,
        namespaces: Vec<String>,
        dependencies: Vec<PackageDependency>,
    ) -> Self {
        Self {
            id,
            version,
            kind,
            side,
            namespaces,
            dependencies,
            details: PackageDetails::default(),
        }
    }
    pub fn with_details(mut self, details: PackageDetails) -> Self {
        self.details = details;
        self
    }
    pub fn id(&self) -> &str { &self.id }
    pub fn version(&self) -> &str { &self.version }
    pub fn kind(&self) -> PackageKind { self.kind }
    pub fn side(&self) -> Side { self.side }
    pub fn namespaces(&self) -> impl Iterator<Item = &str> {
        self.namespaces.iter().map(String::as_str)
    }
    pub fn depends_on(&self, id: &str) -> bool {
        self.dependencies.iter().any(|d| d.id() == id)
    }
    pub fn dependencies(&self) -> &[PackageDependency] { &self.dependencies }
    pub fn name(&self) -> &str { &self.details.name }
    pub fn description(&self) -> &str { &self.details.description }
    pub fn authors(&self) -> &[String] { &self.details.authors }
    pub fn license(&self) -> &str { &self.details.license }
    pub fn homepage(&self) -> Option<&str> { self.details.homepage.as_deref() }
    pub fn issues(&self) -> Option<&str> { self.details.issues.as_deref() }
    pub fn icon_path(&self) -> Option<&str> { self.details.icon_path.as_deref() }
    pub fn runtime(&self) -> Option<PackageRuntime> { self.details.runtime }
    pub fn property(&self, key: &str) -> Option<&PropertyValue> {
        self.details.properties.get(key)
    }
}

/// A hook identifier. Upstream this is a generated enum over the whole
/// hook catalog; the shim keeps it an opaque slot index because vendored
/// code only passes it to `__private::has_scoped_hook`-style queries,
/// which answer `false` without a mod host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HookId(pub u32);

/// One native mod entry. Upstream carries the mod's hook trait object;
/// the shim has no mod host, so an entry is only its id and wasm marker.
pub struct ModEntry {
    pub(crate) id: &'static str,
    pub(crate) wasm: bool,
}

impl ModEntry {
    pub fn new(id: &'static str) -> Self {
        assert!(!id.is_empty(), "native mod id must not be empty");
        Self { id, wasm: false }
    }
    pub fn id(&self) -> &'static str { self.id }
    pub fn is_wasm(&self) -> bool { self.wasm }
}

/// What a mod's dimension is made of. Only named in the engine-slots
/// platform callback signature by vendored code; the full upstream field
/// set is not reproduced.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DimensionSettings {
    pub min_y: i32,
    pub height: i32,
    pub logical_height: i32,
    pub has_skylight: bool,
    pub has_ceiling: bool,
    pub generator: String,
    pub noise_settings: String,
    pub biome: String,
    pub coordinate_scale: f64,
    pub ambient_light: f32,
}

/// Engine-internal surface vendored code names. Without a mod host these
/// queries answer "nothing registered", which is the truth for a Bedrock
/// server that loads no Horizon mods.
pub mod __private {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    /// The registries and settings registration reads, captured once.
    /// (Upstream shape: sorted registry name -> names in ID order, and
    /// mod id -> settings; instance/runtime handles are not reproduced.)
    #[derive(Clone, Default)]
    pub struct RegistrationData {
        pub(crate) registries: Arc<[(String, Arc<[String]>)]>,
        pub(crate) settings: Arc<[(String, Arc<[(String, String)]>)]>,
    }

    impl RegistrationData {
        pub fn new(
            registries: BTreeMap<String, Vec<String>>,
            settings: BTreeMap<String, BTreeMap<String, String>>,
        ) -> Self {
            Self {
                registries: registries
                    .into_iter()
                    .map(|(name, ids)| (name, ids.into()))
                    .collect(),
                settings: settings
                    .into_iter()
                    .map(|(id, values)| (id, values.into_iter().collect()))
                    .collect(),
            }
        }
        pub fn registry_names(&self, name: &str) -> Option<Arc<[String]>> {
            let at = self
                .registries
                .binary_search_by(|(known, _)| known.as_str().cmp(name));
            Some(self.registries[at.ok()?].1.clone())
        }
        pub fn setting(&self, mod_id: &str, key: &str) -> Option<String> {
            let mod_at = self
                .settings
                .binary_search_by(|(known, _)| known.as_str().cmp(mod_id))
                .ok()?;
            let values = &self.settings[mod_at].1;
            let at = values
                .binary_search_by(|(known, _)| known.as_str().cmp(key))
                .ok()?;
            Some(values[at].1.clone())
        }
    }

    /// The vanilla rule metadata supplied once by the owning game at
    /// registration. (Upstream: `content/declarations.rs`.)
    #[doc(hidden)]
    pub struct RuleSchema<'a> {
        pub category: &'a dyn Fn(&str) -> bool,
        pub position: &'a dyn Fn(&str) -> Option<u32>,
        pub rule_count: u32,
    }

    use crate::item::item_stack::ItemStack;
    use crate::{BlockKey, DimensionKey, HookId, ItemKey, ModEntry, ParticleKey, StatePredicate, TagKey};
    use horizon_core::provenance::StackId;

    /// Intern an item id as a key. The shim has no registry load, so any id
    /// interns; membership is refused where vendored code checks the real
    /// registry (e.g. against `Items` on stack writes).
    pub fn item_key(id: &str) -> Option<ItemKey> {
        Some(ItemKey::intern(id))
    }
    /// The id a key was interned from.
    pub fn item_key_id(key: ItemKey) -> Option<&'static str> {
        key.id()
    }
    /// Intern a block id as a key (same shim rule as `item_key`).
    pub fn block_key(id: &str) -> Option<BlockKey> {
        Some(BlockKey::intern(id))
    }
    /// The dimension key for an id (vanilla's three are constants).
    pub fn dimension_key(id: &str) -> DimensionKey {
        DimensionKey::intern(id)
    }
    /// The id a dimension key names.
    pub fn dimension_id(key: DimensionKey) -> Option<&'static str> {
        Some(key.id())
    }
    /// Installed mods. None: the Bedrock shim loads no Horizon mods.
    pub fn mods() -> &'static [ModEntry] {
        &[]
    }
    /// Whether any mod subscribed to a scoped hook. None are loaded.
    pub fn has_scoped_hook(_hook: HookId) -> bool {
        false
    }
    /// Whether a block key listens to a hook. No mods, so never.
    pub fn block_key_listens(_hook: HookId, _block: BlockKey) -> bool {
        false
    }
    /// Worldgen variant of `block_key_listens`; likewise never.
    pub fn worldgen_block_key_listens(_hook: HookId, _block: BlockKey) -> bool {
        false
    }
    /// Whether a block's explosion-resistance answer is declared pure.
    /// No declarations are loaded, so false.
    pub fn explosion_resistance_key_pure(_block: BlockKey) -> bool {
        false
    }
    /// The installed block-definitions table. None is installed in the
    /// shim, so metadata reads answer `Unavailable` at their callers.
    pub fn block_definitions()
    -> Option<&'static horizon_mod_runtime::block_definitions::Blocks> {
        None
    }
    /// Validate a decoded state predicate against metadata.
    pub fn validate_state_predicate(
        metadata: &dyn crate::BlockMetadata,
        predicate: &StatePredicate,
    ) -> Result<(), crate::BlockStateError> {
        crate::block::validate_state_predicate(metadata, predicate)
    }
    /// Run `f` with a tag key's name, when it has one.
    pub fn with_tag_name<T>(key: TagKey, f: impl FnOnce(Option<&str>) -> T) -> T {
        f(key.id())
    }
    /// Stamp an API stack with its engine provenance id.
    pub fn set_item_stack_origin(stack: &mut ItemStack, origin: StackId) {
        stack.set_origin(origin);
    }
    /// The engine provenance id an API stack carries.
    pub fn item_stack_origin(stack: &ItemStack) -> StackId {
        stack.origin()
    }
    /// Stamp nested provenance ids and the held/quarantine flag.
    pub fn set_item_stack_provenance(stack: &mut ItemStack, nested: Vec<StackId>, flagged: bool) {
        stack.set_nested(nested);
        stack.set_flagged(flagged);
    }
    /// Nested provenance ids an API stack carries.
    pub fn item_stack_nested(stack: &ItemStack) -> &[StackId] {
        stack.nested()
    }

    /// Which provider a particle key names.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ParticleKind {
        /// A vanilla particle type, by its index in the engine's table.
        Vanilla(u32),
        /// A mod-named particle.
        Custom,
    }
    /// The key for vanilla particle type `index`. Shim encoding: interned
    /// under a reserved `vanilla:` name no mod id can collide with in
    /// practice (documented; there is no load-resolved provider table).
    pub fn particle_vanilla_key(index: u32) -> Option<ParticleKey> {
        Some(ParticleKey::intern(&format!("vanilla:{index}")))
    }
    /// The key for a mod-named particle.
    pub fn particle_named_key(name: &str) -> Option<ParticleKey> {
        Some(ParticleKey::intern(name))
    }
    /// Which provider a key names.
    pub fn particle_kind(key: ParticleKey) -> Option<ParticleKind> {
        let id = key.id()?;
        match id.strip_prefix("vanilla:").and_then(|n| n.parse().ok()) {
            Some(index) => Some(ParticleKind::Vanilla(index)),
            None => Some(ParticleKind::Custom),
        }
    }
    /// A custom particle's name; None for a vanilla key.
    pub fn particle_name(key: ParticleKey) -> Option<&'static str> {
        let id = key.id()?;
        (!id.starts_with("vanilla:")).then_some(id)
    }
}
