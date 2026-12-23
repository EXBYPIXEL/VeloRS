//! Cached/dynamic no-context collision queries and explicit contextual block rules.
//! Context-sensitive families override the no-context cache explicitly.
//!
//! Horizon copy (`BlockState.getCollisionShape` dispatch: cached shape,
//! else the block family's own rule), then harmonized to Bedrock: family
//! selection also accepts the Bedrock identifiers beside the Java-shaped
//! ones the internal registry carries — bare (namespace-less) and
//! empty-namespace (`:powder_snow`) names,
//! `moving_block` for the moving piston, `light_block` for the light
//! block, and scaffolding's `stability` for Java `distance` (see
//! [`ScaffoldingCollision::from_state`]). A
//! foreign namespace is a different block and never selects a rule. The
//! dynamic families (bamboo, pointed dripstone, shulker boxes, moving
//! pistons) own their shape outright: a Bedrock-cached static shape for
//! one of them never shadows the position/block-entity rule, exactly as
//! Horizon's `getCollisionShape` dispatch calls the block family instead
//! of the cache for those states.
//!
//! Live wiring (grep-verified 2026-12-17): production callers reach
//! [`BlockCollisionRegistry::collision_shape`] /
//! [`BlockCollisionRegistry::collision_shape_with_context`] from
//! `registry_collision_scan`, `block_survival`, `suffocation`,
//! `worldgen::generator_decoration`, and cross-crate from
//! horizon-client-lib (`collisions`, `arrows`, `motion`) and
//! horizon-gameplay (`wandering_trader`); `level::query` implements
//! [`DynamicCollisionWorld`]. The scan-flag accessors and
//! [`ScaffoldingCollision`] have no caller outside this file, so they
//! are `pub(crate)`, not public API. Not phone-proven.
use crate::{
    block_collision_scan::CollisionBlock,
    collision::CachedCollisionRegistry,
    collision_context::{CollisionContext, EntityContextKind},
    dynamic_support::{DynamicSupport, DynamicSupportError, DynamicSupportWorld},
    liquid_collision::{LiquidCollision, LiquidCollisionWorld},
    powder_snow_collision::{PowderSnowWorld, powder_snow_collision_shape},
    registry::{BlockRegistry, BlockStateId},
};
use horizon_core::geometry::{Aabb, Axis, Direction, Vec3, VoxelShape};
use std::{
    collections::HashMap,
    hash::{BuildHasherDefault, Hasher},
    io,
    sync::{Arc, OnceLock},
};

/// The vanilla name behind a registry identifier: Java-shaped
/// `minecraft:<name>`, Bedrock-shaped bare `<name>`, and the
/// empty-namespace shorthand `:<name>` all resolve (the same name
/// boundary the registry and fluid tables use: `:ice` is
/// `minecraft:ice` there, so a `:powder_snow` / `:water` /
/// `:shulker_box` state must select its family here too instead of
/// falling through to the cached shape); a foreign namespace is a
/// different block and resolves to `None`.
/// `pub(crate)` because `dynamic_support`, `liquid_collision`, and
/// `piston_shape` select their families through this same boundary.
pub(crate) fn bare_name(name: &str) -> Option<&str> {
    match name.split_once(':') {
        Some(("minecraft" | "", bare)) => Some(bare),
        Some(_) => None,
        None => Some(name),
    }
}

/// Java `light`, Bedrock `light_block` (the legacy per-level
/// `light_block_<0..=15>` spellings included): the one family whose
/// collision shape reads the held item (`LightBlock.getCollisionShape`
/// is a full cube only for a player holding the light item, empty
/// otherwise), so the cached empty shape must not answer for it.
fn is_light_block(name: &str) -> bool {
    is_light_bare(bare_name(name))
}

/// [`is_light_block`] on an already-resolved [`bare_name`], so registry
/// construction resolves each state's name once and reuses it for every
/// family check instead of rescanning for the namespace separator.
fn is_light_bare(bare: Option<&str>) -> bool {
    match bare {
        Some("light" | "light_block") => true,
        // Canonical legacy spellings only (`light_block_0..=15`): a
        // leading zero or sign (`light_block_05`, `light_block_+5`) is
        // not a registered id, so it must not select the light rule
        // and shadow that state's cached/declared shape. Plain
        // `parse::<u8>()` would accept both spellings.
        Some(bare) => bare.strip_prefix("light_block_").is_some_and(|level| {
            !level.is_empty()
                && level.bytes().all(|byte| byte.is_ascii_digit())
                && (level.len() == 1 || !level.starts_with('0'))
                && level.parse::<u8>().is_ok_and(|level| level <= 15)
        }),
        None => false,
    }
}

/// Whether the context's player holds the light item, in every
/// canonical spelling the block rule itself recognizes: Java
/// `minecraft:light`, Bedrock `minecraft:light_block`, and the legacy
/// per-level Bedrock item ids `minecraft:light_block_<0..=15>`, each
/// also bare (namespace-less) and with the empty-namespace shorthand,
/// exactly as [`is_light_block`] selects the block family. A player
/// holding `minecraft:light_block_7` holds the light item exactly as
/// a `light_block_7` state is the light block, so checking only the
/// two unlevelled spellings left that player passing through it, and
/// checking only the `minecraft:`-prefixed spellings did the same to
/// a player whose held item the registry carries bare (`light_block`,
/// `:light_block_7`). Non-canonical spellings (`light_block_05`, a
/// foreign namespace) are not registered ids and never count,
/// mirroring [`is_light_block`].
fn holding_light_item(context: &CollisionContext<'_>) -> bool {
    // Entity/kind gate first: `is_holding_item` is Horizon's
    // `entity instanceof Player && mainHand.is(item)`, so an
    // entity-less context (empty, or a position context even when
    // relabeled `Player` for declared-shape selection) and a captured
    // non-player kind (`Living`/`Item`/`Other`) answer false for
    // every spelling, and probing all 55 of them per light-block
    // query on the movement path was pure waste. Kind `None` is not
    // gated: an uncaptured class with a captured hand keeps the
    // hand-based holding answer `CollisionContext::for_entity`
    // preserves, so it falls through to the probes unchanged.
    if context.entity().is_none()
        || matches!(
            context.entity_kind(),
            EntityContextKind::Living | EntityContextKind::Item | EntityContextKind::Other
        )
    {
        return false;
    }
    // Empty-hand probe first: a player holding air -- including a
    // drained stack, whose stored item reads as air whatever it was
    // (see `CollisionItem::is_item`) -- holds no light item under any
    // spelling, so one probe answers what the 54 spelling checks
    // below would each answer false. Every other context reaching
    // here (a player holding something else, no captured hand)
    // probes false and falls through to the spelling checks.
    if context.is_holding_item("minecraft:air") {
        return false;
    }
    const LEGACY: [&str; 16] = [
        "minecraft:light_block_0",
        "minecraft:light_block_1",
        "minecraft:light_block_2",
        "minecraft:light_block_3",
        "minecraft:light_block_4",
        "minecraft:light_block_5",
        "minecraft:light_block_6",
        "minecraft:light_block_7",
        "minecraft:light_block_8",
        "minecraft:light_block_9",
        "minecraft:light_block_10",
        "minecraft:light_block_11",
        "minecraft:light_block_12",
        "minecraft:light_block_13",
        "minecraft:light_block_14",
        "minecraft:light_block_15",
    ];
    const LEGACY_BARE: [&str; 16] = [
        "light_block_0",
        "light_block_1",
        "light_block_2",
        "light_block_3",
        "light_block_4",
        "light_block_5",
        "light_block_6",
        "light_block_7",
        "light_block_8",
        "light_block_9",
        "light_block_10",
        "light_block_11",
        "light_block_12",
        "light_block_13",
        "light_block_14",
        "light_block_15",
    ];
    const LEGACY_EMPTY_NAMESPACE: [&str; 16] = [
        ":light_block_0",
        ":light_block_1",
        ":light_block_2",
        ":light_block_3",
        ":light_block_4",
        ":light_block_5",
        ":light_block_6",
        ":light_block_7",
        ":light_block_8",
        ":light_block_9",
        ":light_block_10",
        ":light_block_11",
        ":light_block_12",
        ":light_block_13",
        ":light_block_14",
        ":light_block_15",
    ];
    context.is_holding_item("minecraft:light")
        || context.is_holding_item("minecraft:light_block")
        || LEGACY.iter().any(|item| context.is_holding_item(item))
        || context.is_holding_item("light")
        || context.is_holding_item("light_block")
        || LEGACY_BARE.iter().any(|item| context.is_holding_item(item))
        || context.is_holding_item(":light")
        || context.is_holding_item(":light_block")
        || LEGACY_EMPTY_NAMESPACE
            .iter()
            .any(|item| context.is_holding_item(item))
}

#[derive(Clone, Copy, Debug)]
pub struct ShulkerCollisionState {
    pub previous_progress: f32,
    pub progress: f32,
}
impl ShulkerCollisionState {
    pub fn bounding_box(self, direction: Direction) -> Aabb {
        // Native getProgress(1) retains this interpolation, including rounding.
        let progress = 0.5f32 * (self.previous_progress + (self.progress - self.previous_progress));
        let maximum = if progress.is_nan() {
            progress
        } else {
            (-1.0f32).max(progress)
        } as f64;
        let minimum = if progress.is_nan() {
            progress
        } else {
            (-1.0f32).min(progress)
        } as f64;
        let [x, y, z] = direction.normal();
        Aabb::new(Vec3::new(-0.5, 0.0, -0.5), Vec3::new(0.5, 1.0, 0.5))
            .expand_towards(Vec3::new(
                f64::from(x) * maximum,
                f64::from(y) * maximum,
                f64::from(z) * maximum,
            ))
            .contract(Vec3::new(
                f64::from(-x) * (1.0 + minimum),
                f64::from(-y) * (1.0 + minimum),
                f64::from(-z) * (1.0 + minimum),
            ))
            .move_by(Vec3::new(0.5, 0.0, 0.5))
    }
}

pub trait DynamicCollisionWorld: DynamicSupportWorld {
    /// One block-entity lookup. None denotes absence or another entity type.
    fn shulker_collision_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<Option<ShulkerCollisionState>, Self::Error>;
}

#[derive(Debug)]
pub enum CollisionQueryError<E> {
    Data(io::Error),
    Dynamic(DynamicSupportError<E>),
    Context(E),
    Unsupported(BlockStateId),
}
impl<E: std::fmt::Display> std::fmt::Display for CollisionQueryError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Data(error) => error.fmt(f),
            Self::Dynamic(error) => error.fmt(f),
            Self::Context(error) => error.fmt(f),
            Self::Unsupported(state) => write!(f, "unsupported block collision state {}", state.0),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for CollisionQueryError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        // Keep the wrapped cause reachable: callers that log or report
        // the chain (not just `Display`, which delegates to the inner
        // error) must not lose why the query failed.
        match self {
            Self::Data(error) => Some(error),
            Self::Dynamic(error) => Some(error),
            Self::Context(error) => Some(error),
            Self::Unsupported(_) => None,
        }
    }
}

/// The stable scaffolding shape, built once: the no-context and
/// above-scaffolding query paths answer it on every call, so they
/// clone the cached shape instead of rebuilding it per query (the
/// same `OnceLock` caching the bottom plate in
/// [`ScaffoldingCollision::shape`] already uses).
fn scaffolding_stable_shape() -> VoxelShape {
    static STABLE: OnceLock<VoxelShape> = OnceLock::new();
    STABLE
        .get_or_init(crate::dynamic_support::scaffolding_stable_shape)
        .clone()
}


/// Hasher for the family-rule maps below. Their keys are sequential
/// internal registry ids, never untrusted strings, so the default
/// SipHash paid on every dynamic/contextual query (scaffolding,
/// liquids, powder snow, light, shulker boxes, moving pistons, ...)
/// bought hash-flooding resistance nothing here needs. One
/// multiplicative mix replaces it: the odd multiplier is a bijection
/// modulo any power-of-two table capacity, so sequential ids still
/// spread across every bucket instead of clustering.
#[derive(Default)]
struct BlockStateIdHasher(u64);
impl BlockStateIdHasher {
    fn mix(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}
impl Hasher for BlockStateIdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.mix(u64::from(byte));
        }
    }
    fn write_u32(&mut self, value: u32) {
        // `BlockStateId`'s derived `Hash` reaches the hasher here.
        self.mix(u64::from(value));
    }
    fn write_u64(&mut self, value: u64) {
        self.mix(value);
    }
    fn write_usize(&mut self, value: usize) {
        self.mix(value as u64);
    }
}
type BlockStateIdMap<V> = HashMap<BlockStateId, V, BuildHasherDefault<BlockStateIdHasher>>;

pub struct BlockCollisionRegistry<'r> {
    cached: Arc<CachedCollisionRegistry<'r>>,
    dynamic: BlockStateIdMap<DynamicSupport>,
    contextual: BlockStateIdMap<ContextualRule>,
    scan_flags: Vec<u8>,
}
enum ContextualRule {
    Scaffolding(ScaffoldingCollision),
    Liquid(LiquidCollision),
    PowderSnow,
    Light,
}
impl<'r> BlockCollisionRegistry<'r> {
    pub fn new(cached: Arc<CachedCollisionRegistry<'r>>) -> io::Result<Self> {
        let mut dynamic = BlockStateIdMap::default();
        let mut contextual = BlockStateIdMap::default();
        let mut scan_flags = Vec::with_capacity(cached.registry().len());
        for index in 0..cached.registry().len() {
            let id = BlockStateId(index as u32);
            let state = cached.registry().state(id).unwrap();
            // How many axes a shape reaches out of its cell on. One axis
            // is `large` (the scan keeps the cell on the query box's
            // outer layer); two or more is diagonal reach, which the
            // scan's edge-cell gate below must also keep. An empty
            // shape reaches nowhere whatever coordinate arrays it
            // carries (a wide-but-unoccupied cached/declared shape),
            // so it must not keep either layer: `empty` below already
            // answers it cannot collide, and `reaches_out` must not
            // disagree by keeping its cells around every query box.
            let out_axes = |shape: &VoxelShape| {
                if shape.is_empty() {
                    return 0;
                }
                Axis::ALL
                    .into_iter()
                    .filter(|&axis| shape.min(axis) < 0.0 || shape.max(axis) > 1.0)
                    .count()
            };
            // One cached-shape lookup per state: the scan-flag
            // derivation below asks it up to four times (reach,
            // diagonal, dynamic-descriptor fallback, emptiness).
            let cached_shape = cached.cached_shape(id)?;
            // One reach count answers both flags, and the bare name
            // is resolved once for every family check below, instead
            // of recounting the axis extrema and rescanning the name
            // for its namespace separator per check.
            let cached_axes = cached_shape.map(&out_axes);
            let mut large = cached_axes.is_none_or(|axes| axes > 0);
            let mut diagonal = cached_axes.is_some_and(|axes| axes >= 2);
            let bare = bare_name(&state.name);
            // A declared scaffolding-collision state keeps one shape
            // owner whatever family its name belongs to (dynamic,
            // liquid, powder snow, light all yield to the declaration
            // below); a state actually named `scaffolding` whose
            // descriptor carries no readable distance/bottom was the
            // one exception, failing construction of the whole
            // registry before the declared check ran. The declaration
            // is explicit opt-in, not a guess, so it rescues that
            // descriptor with the supported shape; without it the
            // invalid descriptor stays the data error construction
            // validates, and a readable descriptor still wins over
            // the declaration.
            let declared_scaffolding = cached.is_scaffolding_collision(id);
            let scaffolding = match ScaffoldingCollision::from_state(state) {
                Ok(rule) => rule,
                Err(error) if declared_scaffolding => None,
                Err(error) => return Err(error),
            };
            // Build the entry first so ownership is known without a
            // hash lookup back into the map just inserted into.
            let contextual_entry = if let Some(rule) = scaffolding {
                Some(ContextualRule::Scaffolding(rule))
            } else if declared_scaffolding {
                Some(ContextualRule::Scaffolding(
                    ScaffoldingCollision::supported(),
                ))
            } else if let Some(rule) = LiquidCollision::from_state(state)? {
                Some(ContextualRule::Liquid(rule))
            } else if bare == Some("powder_snow") {
                Some(ContextualRule::PowderSnow)
            } else if is_light_bare(bare) {
                Some(ContextualRule::Light)
            } else {
                None
            };
            let contextual_rule = contextual_entry.is_some();
            if let Some(rule) = contextual_entry {
                contextual.insert(id, rule);
            }
            // Dynamic families own their collision shape (see module
            // doc): register the rule whether or not the table also
            // cached a static shape for the state. A state a contextual
            // rule already owns is never dynamic here, so each state
            // keeps one shape owner: that covers scaffolding and
            // powder snow by name, and also a declared
            // scaffolding-collision state whose name is a dynamic
            // family (`bamboo`, `moving_block`, a shulker box) — the
            // contextual rule answers every query for it, so a dynamic
            // rule beside it would be dead code that still forced the
            // scan's outer layer (and an unreadable dynamic descriptor
            // could fail construction over a shape that never answers).
            // A descriptor the rule cannot read is a data error only
            // when no cached shape could answer instead.
            let dynamic_rule = if contextual_rule {
                None
            } else {
                match DynamicSupport::from_state(state) {
                    Ok(rule) => rule,
                    Err(error) => {
                        if cached_shape.is_none() {
                            return Err(error);
                        }
                        None
                    }
                }
            };
            // One shape owner, scan flags included: a family-owned
            // state's cached/declared shapes never answer a query (see
            // `collision_shape_with_context`), so they must not inflate
            // `large` either -- a missing or oversized cached shape for
            // powder snow, light, a liquid, or scaffolding (all of
            // whose family shapes stay inside the cell) otherwise kept
            // the scan's outer layer for a shape that never reaches
            // into it. Among dynamic families only shulker lids and
            // moving pistons reach past the cell; the offset bamboo
            // stalk (3/16 wide, offset at most 1/4) and speleothem
            // columns (at most 12/16 wide, offset at most 1/8) stay
            // inside, so they do not keep the outer layer either. An
            // unrecognized dynamic family stays large (conservative).
            let family_owned = contextual_rule || dynamic_rule.is_some();
            if family_owned {
                large = dynamic_rule.is_some()
                    && !matches!(
                        bare,
                        Some("bamboo" | "pointed_dripstone" | "sulfur_spike")
                    );
                // Family shapes reach out on at most one axis (a shulker
                // lid, a moving piston); a diagonal cached shape for
                // such a state never answers, so it must not keep the
                // scan's edge cells either.
                diagonal = false;
            }
            let mut declared_collision = false;
            let mut declared_nonempty = false;
            // A family-owned state's declared variants never answer a
            // query (the family rule does; see
            // `collision_shape_with_context`), and every flag they
            // could feed is already decided above: `large`/`diagonal`
            // by the family override, `empty` by the owner bits, and
            // bit 3 by `contextual_rule` -- for a dynamic-only state
            // bit 3 gates only the variant lookup the owner bits
            // already skip and the contextual lookup bit 5 already
            // excludes. Scanning the variants (a hash lookup plus
            // dedup per state) for such states was pure construction
            // churn, so only unowned states pay it.
            if !family_owned {
                for shape in cached.collision_variants(id) {
                    declared_collision = true;
                    declared_nonempty |= !shape.is_empty();
                    let axes = out_axes(shape);
                    large |= axes > 0;
                    diagonal |= axes >= 2;
                }
            }
            // No contextual rule and an empty cached shape: empty everywhere.
            let empty = dynamic_rule.is_none()
                && !declared_nonempty
                && !contextual_rule
                && cached_shape.is_some_and(VoxelShape::is_empty);
            scan_flags.push(
                u8::from(large)
                    // The scan reads an edge cell (two coordinates on
                    // the query box's outer layer) only for a moving
                    // piston: no vanilla cached shape reaches out of
                    // its cell on two axes, so nothing else can hit
                    // the box from there. Bedrock calls the moving
                    // piston `moving_block`; the scan must keep it
                    // either way, exactly as
                    // `DynamicSupport::from_state` selects its shape.
                    // Only when the dynamic rule owns the state,
                    // though: a declared scaffolding-collision
                    // `moving_block` answers the stable shape inside
                    // its cell, so the piston bit would keep edge
                    // cells no shape reaches into. A cached/declared
                    // shape that does reach out diagonally (a mod
                    // block) can hit the box from an edge cell, so
                    // it sets the same bit; without it the scan
                    // skipped that cell despite `large`. Corner
                    // cells stay unread, as in vanilla's cursor.
                    | (u8::from(
                        diagonal
                            || (dynamic_rule.is_some()
                                && matches!(bare, Some("moving_piston" | "moving_block"))),
                    ) << 1)
                    | (u8::from(empty) << 2)
                    | (u8::from(contextual_rule || declared_collision) << 3)
                    // Owner bits for the hot query paths: they spare the
                    // `dynamic`/`contextual` hash lookups for the states
                    // (almost all of them) no family owns. Bit 3 alone
                    // cannot say this, as declared variants set it too.
                    | (u8::from(dynamic_rule.is_some()) << 4)
                    | (u8::from(contextual_rule) << 5),
            );
            if let Some(rule) = dynamic_rule {
                dynamic.insert(id, rule);
            }
        }
        // No piston bindings are stored here: moving-piston shapes are
        // answered by the dynamic rule through the world's
        // `moving_piston_shape` (level::query owns the bindings), so
        // building `PistonBlockBindings` in every registry construction
        // was dead work with no caller.
        Ok(Self {
            cached,
            dynamic,
            contextual,
            scan_flags,
        })
    }
    pub fn registry(&self) -> &'r BlockRegistry {
        self.cached.registry()
    }
    pub fn cached_shapes(&self) -> &CachedCollisionRegistry<'r> {
        &self.cached
    }
    /// Immutable cursor-filter metadata, prepared once for this registry.
    pub fn collision_block(&self, state: BlockStateId) -> io::Result<CollisionBlock> {
        let flags = *self
            .scan_flags
            .get(state.0 as usize)
            .ok_or_else(|| crate::compression::invalid("collision scan state outside registry"))?;
        Ok(CollisionBlock {
            state,
            large_collision_shape: flags & 1 != 0,
            moving_piston: flags & 2 != 0,
            empty_shape: flags & 4 != 0,
        })
    }
    /// Whether `state` can have a collision shape: false for states whose shape is always
    /// empty, whatever the context. States outside the registry count.
    pub(crate) fn may_collide(&self, state: BlockStateId) -> bool {
        self.scan_flags
            .get(state.0 as usize)
            .is_none_or(|flags| flags & 4 == 0)
    }
    /// Whether `state` has a contextual collision rule (scaffolding, a liquid, powder snow, light):
    /// its shape with an entity's context may differ from the cached one. States outside the
    /// registry count.
    pub(crate) fn has_context_rule(&self, state: BlockStateId) -> bool {
        // Not scan-flag bit 3: that bit is also set for states with
        // declared context variants (it gates the context-shape lookup
        // in `collision_shape_with_context`), and a declared variant is
        // not a contextual rule. Bit 5 is the contextual owner bit.
        self.scan_flags
            .get(state.0 as usize)
            .is_none_or(|flags| flags & 32 != 0)
    }
    /// `BlockState.getCollisionShape(level, pos, CollisionContext.empty())` for states whose
    /// empty-context shape depends only on the state: the stable shape for scaffolding, empty for
    /// powder snow, liquids and light, and the cached shape when present. `None` for states whose shape
    /// depends on position or a block entity (bamboo, pointed dripstone, shulker boxes, moving
    /// pistons), and `None` for states with no cached shape at all
    /// (the unsupported states [`Self::collision_shape`] rejects).
    pub(crate) fn empty_context_shape(&self, state: BlockStateId) -> io::Result<Option<VoxelShape>> {
        let flags = self.scan_flags.get(state.0 as usize).copied();
        if flags.is_none_or(|flags| flags & 32 != 0)
            && let Some(rule) = self.contextual.get(&state)
        {
            match rule {
                ContextualRule::Scaffolding(_) => {
                    return Ok(Some(scaffolding_stable_shape()));
                }
                ContextualRule::PowderSnow
                | ContextualRule::Liquid(_)
                | ContextualRule::Light => {
                    return Ok(Some(VoxelShape::empty()));
                }
            }
        }
        if flags.is_none_or(|flags| flags & 16 != 0) && self.dynamic.contains_key(&state) {
            return Ok(None);
        }
        Ok(self.cached.cached_shape(state)?.cloned())
    }
    /// Whether a scan keeps `state` in the cells around its box: a large
    /// collision shape or a moving piston. States outside the registry count.
    pub(crate) fn reaches_out(&self, state: BlockStateId) -> bool {
        self.scan_flags
            .get(state.0 as usize)
            .is_none_or(|flags| flags & 3 != 0)
    }
    /// No-context query: Horizon's `getCollisionShape(level, pos)`, which
    /// delegates to the empty context. Contextual families therefore answer
    /// with their empty-context shape (stable scaffolding, empty liquid,
    /// powder snow and light) instead of whatever the cached table stored for them, so
    /// this path can never disagree with [`Self::empty_context_shape`].
    pub fn collision_shape<W: DynamicCollisionWorld>(
        &self,
        world: &mut W,
        state: BlockStateId,
        position: [i32; 3],
    ) -> Result<VoxelShape, CollisionQueryError<W::Error>> {
        // The owner bits spare both hash lookups for states no family
        // owns; a state outside the registry has no bits and falls
        // through the lookups to the cached-shape error, as before.
        let flags = self.scan_flags.get(state.0 as usize).copied();
        if flags.is_none_or(|flags| flags & 32 != 0)
            && let Some(rule) = self.contextual.get(&state)
        {
            // One lookup answers directly: routing through
            // `empty_context_shape` re-read the flags and re-hashed
            // the state for the same rule.
            return Ok(match rule {
                ContextualRule::Scaffolding(_) => scaffolding_stable_shape(),
                ContextualRule::PowderSnow
                | ContextualRule::Liquid(_)
                | ContextualRule::Light => VoxelShape::empty(),
            });
        }
        // Dynamic families answer before the cache: their shape depends
        // on position or a block entity, so a cached static shape for
        // the state is never the collision shape.
        if flags.is_none_or(|flags| flags & 16 != 0)
            && let Some(rule) = self.dynamic.get(&state)
        {
            return rule
                .collision_shape(world, position)
                .map_err(CollisionQueryError::Dynamic);
        }
        self.cached_or_unsupported(state)
    }

    /// The cached-shape tail both query paths end in once no family
    /// rule owns the state: the cached shape when present, else the
    /// unsupported-state error (a state outside the registry surfaces
    /// the cached table's data error instead).
    fn cached_or_unsupported<E>(
        &self,
        state: BlockStateId,
    ) -> Result<VoxelShape, CollisionQueryError<E>> {
        match self
            .cached
            .cached_shape(state)
            .map_err(CollisionQueryError::Data)?
        {
            Some(shape) => Ok(shape.clone()),
            None => Err(CollisionQueryError::Unsupported(state)),
        }
    }

    /// Ordinary entity/position/placement contexts. The remaining pinned block
    /// families share their no-context geometry; the native registry audit checks
    /// cached states with rejecting context/world providers before using that path.
    /// Experimental minecart position exclusions are a separate context layer.
    pub fn collision_shape_with_context<W, E>(
        &self,
        world: &mut W,
        state: BlockStateId,
        position: horizon_core::position::BlockPos,
        context: &CollisionContext<'_>,
    ) -> Result<VoxelShape, CollisionQueryError<E>>
    where
        W: DynamicCollisionWorld<Error = E>
            + LiquidCollisionWorld<Error = E>
            + PowderSnowWorld<Error = E>,
    {
        // Most states are not context-sensitive: their flag spares the
        // lookup. Bit 3 covers contextual rules and declared context
        // variants alike, which is exactly the set that can answer
        // differently under a context. A declared variant is still a
        // cached static shape, though: where a contextual or dynamic
        // family owns the state (light, powder snow, liquids,
        // scaffolding, shulker boxes, moving pistons, ...), Horizon's
        // dispatch calls the family, so the variant must not shadow it
        // any more than the no-context cache may. Declared variants
        // answer only for states no family owns (declared mod blocks).
        // The owner bits (4/5) answer family ownership without the two
        // hash lookups; only a state outside the registry, which has
        // no bits, still asks the maps (and misses, as before).
        let flags = self.scan_flags.get(state.0 as usize).copied();
        let context_sensitive = flags.is_none_or(|flags| flags & 8 != 0);
        let family_owned = match flags {
            Some(flags) => flags & 48 != 0,
            None => self.contextual.contains_key(&state) || self.dynamic.contains_key(&state),
        };
        if context_sensitive
            && !family_owned
            && let Some(shape) = self
                .cached
                .context_collision_shape(state, context.entity_kind())
        {
            return Ok(shape.clone());
        }
        match (context_sensitive && flags.is_none_or(|flags| flags & 32 != 0))
            .then(|| self.contextual.get(&state))
            .flatten()
        {
            Some(ContextualRule::Scaffolding(rule)) => Ok(rule.shape(context, position)),
            Some(ContextualRule::Liquid(rule)) => rule
                .shape(world, position, context)
                .map_err(CollisionQueryError::Context),
            Some(ContextualRule::PowderSnow) => {
                powder_snow_collision_shape(world, position, context)
                    .map_err(CollisionQueryError::Context)
            }
            // `LightBlock.getCollisionShape`: a full cube only while a
            // player holds the light item (see `holding_light_item`
            // for the Java/Bedrock/legacy spellings); every other
            // context passes through the cached-empty block.
            Some(ContextualRule::Light) => Ok(
                if holding_light_item(context) {
                    VoxelShape::block()
                } else {
                    VoxelShape::empty()
                },
            ),
            // No contextual rule answered and no family owns the state
            // (`family_owned` already proved it from the owner bits, or
            // from both map lookups for a state outside the registry),
            // so delegating to `collision_shape` would only re-read the
            // flags -- or repeat both hash lookups it just missed --
            // to reach the same cached tail. A dynamic-only state is
            // the one `None` left that still delegates, for its
            // position/block-entity shape.
            None if !family_owned => self.cached_or_unsupported(state),
            None => self.collision_shape(world, state, [position.x, position.y, position.z]),
        }
    }
}

/// Entity-context scaffold selection, independent of world queries. Construction
/// validates the descriptor so missing properties cannot silently change behavior.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ScaffoldingCollision {
    supported: bool,
    bottom: bool,
}
impl ScaffoldingCollision {
    /// Supported scaffolding collision (`supported = true, bottom = false`) for declared mod
    /// blocks that opt into scaffolding-style collision without vanilla `distance`/`bottom`
    /// properties.
    pub(crate) const fn supported() -> Self {
        Self {
            supported: true,
            bottom: false,
        }
    }

    pub(crate) fn from_state(state: &crate::chunk::BlockState) -> io::Result<Option<Self>> {
        if bare_name(&state.name) != Some("scaffolding") {
            return Ok(None);
        }
        // Java `distance`, Bedrock `stability` — the same 0..=7 support
        // distance (`ScaffoldingBlock.getDistance`); the Java spelling
        // wins when readable, and an unreadable one does not mask a
        // readable Bedrock spelling. A
        // readable but out-of-range Java distance is not "unreadable":
        // falling back to `stability` there would silently turn an
        // invalid descriptor into (possibly supported) scaffolding
        // instead of the data error construction is meant to raise.
        let parsed = |key: &str| {
            state
                .properties
                .get(key)
                .and_then(|v| crate::registry::java_integer(v))
        };
        let bedrock_value = parsed("stability");
        // Only a readable, in-range Bedrock spelling makes this a
        // Bedrock descriptor for the `bottom` default below; a bogus
        // `stability` key beside a Java `distance` must not waive the
        // `bottom` the Java spelling requires.
        let bedrock = bedrock_value.is_some_and(|v| (0..=7).contains(&v));
        let distance = match parsed("distance").or(bedrock_value) {
            Some(v) if (0..=7).contains(&v) => v,
            _ => return Err(crate::compression::invalid("invalid scaffold distance")),
        };
        let bottom = match state.properties.get("bottom").map(String::as_str) {
            Some("true" | "1") => true,
            Some("false" | "0") => false,
            // Bedrock carries no `bottom`: Horizon's `isBottom` also
            // reads the block below (`distance > 0` and below is not
            // scaffolding), which a registry descriptor cannot answer.
            // Defaulting to false keeps the supported/above/descending
            // selection exact and only drops the unstable bottom
            // plate, instead of inventing it under stacked columns
            // where descending must pass through.
            None if bedrock => false,
            _ => return Err(crate::compression::invalid("invalid scaffold bottom")),
        };
        Ok(Some(Self {
            supported: distance == 0,
            bottom,
        }))
    }

    pub(crate) fn shape(
        &self,
        context: &crate::collision_context::CollisionContext<'_>,
        position: horizon_core::position::BlockPos,
    ) -> VoxelShape {
        if context.is_placement() {
            return VoxelShape::empty();
        }
        // Descending first: it is pure and short-circuits the probe
        // below, which a descending context can never pass. The probe
        // shape is the cached unit cube by reference, not
        // `VoxelShape::block()` per query: `is_above` only reads its
        // top (`max(Y) == 1.0`, the same 1.0e-5 threshold), so the
        // owned clone paid two atomic refcount updates on the shared
        // cube for a shape that is dropped unread.
        if !context.is_descending() {
            static BLOCK: OnceLock<VoxelShape> = OnceLock::new();
            if context.is_above(BLOCK.get_or_init(VoxelShape::block), position, true) {
                return scaffolding_stable_shape();
            }
        }
        if !self.supported && self.bottom {
            static BELOW: OnceLock<VoxelShape> = OnceLock::new();
            let below = BELOW.get_or_init(|| {
                VoxelShape::block()
                    .moved(Vec3::new(0.0, -1.0, 0.0))
                    .optimized()
                    .expect("bounded scaffold below shape")
            });
            if context.is_above(below, position, true) {
                static BOTTOM: OnceLock<VoxelShape> = OnceLock::new();
                return BOTTOM
                    .get_or_init(|| {
                        VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 0.125, 1.0)))
                            .expect("bounded scaffold bottom")
                    })
                    .clone();
            }
        }
        VoxelShape::empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision_context::CollisionContext;
    use horizon_core::position::BlockPos;

    #[test]
    fn block_state_id_hasher_spreads_sequential_ids_and_round_trips() {
        // Regression guard for the family-rule maps' hasher: dropping
        // SipHash must not cluster the sequential registry ids into a
        // few buckets (which would make dynamic/contextual lookups
        // slower, not faster) or lose entries. The odd multiplier is
        // a bijection modulo 1024, so 1024 sequential ids land in
        // 1024 distinct buckets at that capacity.
        use std::{
            collections::HashSet,
            hash::{Hash, Hasher},
        };
        let mut buckets = HashSet::new();
        let mut rules = BlockStateIdMap::default();
        for id in 0..1024u32 {
            let mut hasher = BlockStateIdHasher::default();
            BlockStateId(id).hash(&mut hasher);
            assert!(buckets.insert(hasher.finish() & 1023), "id {id} bucket");
            rules.insert(BlockStateId(id), id);
        }
        for id in 0..1024u32 {
            assert_eq!(rules.get(&BlockStateId(id)), Some(&id), "id {id}");
        }
        assert_eq!(rules.get(&BlockStateId(1024)), None);
        // The byte-wise fallback stays deterministic and input-sensitive.
        let hash_bytes = |bytes: &[u8]| {
            let mut hasher = BlockStateIdHasher::default();
            hasher.write(bytes);
            hasher.finish()
        };
        assert_eq!(hash_bytes(b"scaffolding"), hash_bytes(b"scaffolding"));
        assert_ne!(hash_bytes(b"scaffolding"), hash_bytes(b"powder_snow"));
    }

    #[test]
    fn collision_query_error_keeps_its_wrapped_cause_as_source() {
        use std::error::Error as _;
        let data = CollisionQueryError::<io::Error>::Data(io::Error::other("bad table"));
        assert_eq!(data.source().unwrap().to_string(), "bad table");
        let dynamic = CollisionQueryError::Dynamic(DynamicSupportError::World(io::Error::other(
            "no block entity",
        )));
        assert_eq!(dynamic.source().unwrap().to_string(), "no block entity");
        let context = CollisionQueryError::Context(io::Error::other("no fluid"));
        assert_eq!(context.source().unwrap().to_string(), "no fluid");
        let unsupported = CollisionQueryError::<io::Error>::Unsupported(BlockStateId(9));
        assert!(unsupported.source().is_none());
    }

    #[test]
    fn supported_scaffolding_collision_supports_from_above_and_opens_when_descending() {
        let rule = ScaffoldingCollision::supported();
        let pos = BlockPos::new(0, 64, 0);
        let standing_above = CollisionContext::position(65.0);
        assert!(
            !rule.shape(&standing_above, pos).is_empty(),
            "standing above non-descending should be supported"
        );
        let descending = standing_above.with_descending(true);
        assert!(
            rule.shape(&descending, pos).is_empty(),
            "descending from above should pass through"
        );
        let inside = CollisionContext::position(64.2);
        assert!(
            rule.shape(&inside, pos).is_empty(),
            "climbing inside should have empty collision"
        );
        assert!(
            rule.shape(&CollisionContext::placement(None), pos)
                .is_empty(),
            "placement context should have empty collision"
        );
    }

    #[test]
    fn unstable_bottom_scaffolding_only_supports_from_below_cell() {
        // Horizon ScaffoldingBlock: unstable (distance > 0) bottom scaffolding
        // answers the 2/16 bottom plate only to a context above the cell
        // below it, and empty otherwise.
        let rule = ScaffoldingCollision {
            supported: false,
            bottom: true,
        };
        let pos = BlockPos::new(0, 64, 0);
        let from_below_cell = CollisionContext::position(64.0);
        let plate = rule.shape(&from_below_cell, pos);
        assert!(!plate.is_empty(), "bottom plate should collide");
        assert_eq!(plate.max(horizon_core::geometry::Axis::Y), 0.125);
        // Horizon returns the plate to any context above the cell below,
        // even inside the block; the plate itself sits at the block's foot.
        let inside = CollisionContext::position(64.2);
        assert_eq!(
            rule.shape(&inside, pos).max(horizon_core::geometry::Axis::Y),
            0.125
        );
        let below = CollisionContext::position(63.9);
        assert!(
            rule.shape(&below, pos).is_empty(),
            "below the unstable bottom cell should have empty collision"
        );
        let stable_bottom = ScaffoldingCollision {
            supported: true,
            bottom: true,
        };
        assert!(
            stable_bottom.shape(&inside, pos).is_empty(),
            "stable bottom scaffolding has no bottom plate"
        );
    }

    #[test]
    fn scaffolding_above_probe_keeps_block_threshold_and_descending_fallthrough() {
        // Regression guard for the cached-cube probe and the
        // descending-first order in `ScaffoldingCollision::shape`:
        // the probe must stay the unit cube (top at 1.0), so feet
        // exactly at `y + 1.0 - 1.0e-5` are not above it and feet a
        // hair higher are; and descending must still fall through to
        // the unstable bottom plate instead of answering empty.
        let rule = ScaffoldingCollision::supported();
        let pos = BlockPos::new(0, 64, 0);
        assert!(
            rule.shape(&CollisionContext::position(65.0 - 1.0e-5), pos)
                .is_empty(),
            "feet exactly at the block-top threshold are not above"
        );
        let just_above = rule.shape(&CollisionContext::position(65.0 - 0.5e-5), pos);
        assert!(!just_above.is_empty(), "feet above the threshold stand");
        assert_eq!(just_above.max(horizon_core::geometry::Axis::Y), 1.0);
        let unstable_bottom = ScaffoldingCollision {
            supported: false,
            bottom: true,
        };
        let descending_above = CollisionContext::position(65.0).with_descending(true);
        assert_eq!(
            unstable_bottom
                .shape(&descending_above, pos)
                .max(horizon_core::geometry::Axis::Y),
            0.125,
            "descending still reaches the bottom-plate branch"
        );
    }

    #[test]
    fn shulker_bounding_box_follows_lid_progress_and_facing() {
        // Closed lid (progress 0): the full block, whatever the facing.
        let closed = ShulkerCollisionState {
            previous_progress: 0.0,
            progress: 0.0,
        };
        for direction in Direction::ALL {
            let box_ = closed.bounding_box(direction);
            assert_eq!(box_.min_position(), Vec3::ZERO);
            assert_eq!(box_.max_position(), Vec3::new(1.0, 1.0, 1.0));
        }
        // Fully open facing up: the box grows half a block upward
        // (getProgress(1) * 0.5) and keeps the full footprint.
        let open = ShulkerCollisionState {
            previous_progress: 1.0,
            progress: 1.0,
        };
        let up = open.bounding_box(Direction::Up);
        assert_eq!(up.min_position(), Vec3::ZERO);
        assert_eq!(up.max_position(), Vec3::new(1.0, 1.5, 1.0));
        // Fully open facing north: grows toward -z only.
        let north = open.bounding_box(Direction::North);
        assert_eq!(north.min_position(), Vec3::new(0.0, 0.0, -0.5));
        assert_eq!(north.max_position(), Vec3::new(1.0, 1.0, 1.0));
        // Mid-animation uses the current progress, not the previous one.
        let mid = ShulkerCollisionState {
            previous_progress: 0.0,
            progress: 0.5,
        };
        assert_eq!(
            mid.bounding_box(Direction::Up).max_position().y,
            1.25,
            "half-open lid extends a quarter block"
        );
    }

    #[test]
    fn bedrock_names_select_the_same_collision_families() {
        // Java-shaped and Bedrock-shaped identifiers resolve; a foreign
        // namespace is a different block, never guessed vanilla.
        assert_eq!(bare_name("minecraft:powder_snow"), Some("powder_snow"));
        assert_eq!(bare_name("powder_snow"), Some("powder_snow"));
        assert_eq!(bare_name("moving_block"), Some("moving_block"));
        // The empty namespace is the vanilla shorthand, not foreign:
        // `:powder_snow` selects the same family as the bare spelling.
        assert_eq!(bare_name(":powder_snow"), Some("powder_snow"));
        assert_eq!(bare_name(":moving_block"), Some("moving_block"));
        assert_eq!(bare_name("mod:powder_snow"), None);
        assert_eq!(bare_name("mod:scaffolding"), None);
        // Legacy light levels are canonical spellings only: a leading
        // zero or sign is not a registered id and must not select the
        // held-item light rule over the state's own cached shape.
        for name in [
            "light",
            "minecraft:light",
            "light_block",
            "light_block_0",
            "light_block_15",
            "minecraft:light_block_7",
            ":light_block_7",
        ] {
            assert!(is_light_block(name), "{name}");
        }
        for name in [
            "light_block_16",
            "light_block_05",
            "light_block_00",
            "light_block_+5",
            "light_block_",
            "mod:light_block_5",
        ] {
            assert!(!is_light_block(name), "{name}");
        }
    }

    #[test]
    fn bedrock_scaffolding_stability_selects_the_horizon_rule() {
        let state = |name: &str, properties: &[(&str, &str)]| crate::chunk::BlockState {
            name: name.to_owned(),
            properties: properties
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        };
        let pos = BlockPos::new(0, 64, 0);
        // Bedrock `stability` is Java `distance`: 0 is supported, so a
        // context above the block stands on the stable shape.
        for name in ["minecraft:scaffolding", "scaffolding"] {
            let rule = ScaffoldingCollision::from_state(&state(
                name,
                &[("stability", "0"), ("stability_check", "0")],
            ))
            .unwrap()
            .unwrap();
            assert!(rule.supported, "{name}");
            assert!(
                !rule.shape(&CollisionContext::position(65.0), pos).is_empty(),
                "{name}: standing above supported scaffolding collides"
            );
        }
        // Unstable Bedrock scaffolding has no `bottom` to read: inside
        // it stays open (no invented bottom plate), above it still
        // supports, and an out-of-range stability is a data error.
        let unstable =
            ScaffoldingCollision::from_state(&state("scaffolding", &[("stability", "3")]))
                .unwrap()
                .unwrap();
        assert!(!unstable.supported && !unstable.bottom);
        assert!(
            unstable
                .shape(&CollisionContext::position(64.2), pos)
                .is_empty(),
            "climbing inside unstable scaffolding stays open"
        );
        assert!(
            !unstable
                .shape(&CollisionContext::position(65.0), pos)
                .is_empty(),
            "standing above unstable scaffolding still supports"
        );
        assert!(
            ScaffoldingCollision::from_state(&state("scaffolding", &[("stability", "8")]))
                .is_err()
        );
        // An unreadable Java spelling does not mask a readable Bedrock
        // one (mirroring `DynamicSupport::from_state`), and a harmonized
        // descriptor carrying both spellings but no `bottom` reads as
        // Bedrock instead of failing registry construction. Both
        // spellings unreadable still errors, never guesses.
        let fallback = ScaffoldingCollision::from_state(&state(
            "scaffolding",
            &[("distance", "bogus"), ("stability", "0")],
        ))
        .unwrap()
        .unwrap();
        assert!(fallback.supported && !fallback.bottom);
        let harmonized = ScaffoldingCollision::from_state(&state(
            "scaffolding",
            &[("distance", "3"), ("stability", "3")],
        ))
        .unwrap()
        .unwrap();
        assert!(!harmonized.supported && !harmonized.bottom);
        assert!(
            ScaffoldingCollision::from_state(&state(
                "scaffolding",
                &[("distance", "8"), ("stability", "9")],
            ))
            .is_err()
        );
        // A readable but out-of-range Java distance is invalid data,
        // not an unreadable spelling: the Bedrock fallback must not
        // silently turn it into supported scaffolding. Likewise a
        // bogus `stability` key does not make a Java descriptor
        // Bedrock, so it cannot waive the required `bottom` (with
        // `bottom` present the Java descriptor still reads normally).
        assert!(
            ScaffoldingCollision::from_state(&state(
                "scaffolding",
                &[("distance", "8"), ("stability", "0"), ("bottom", "false")],
            ))
            .is_err()
        );
        assert!(
            ScaffoldingCollision::from_state(&state(
                "scaffolding",
                &[("distance", "0"), ("stability", "bogus")],
            ))
            .is_err()
        );
        let java_with_bogus_stability = ScaffoldingCollision::from_state(&state(
            "scaffolding",
            &[
                ("distance", "0"),
                ("stability", "bogus"),
                ("bottom", "true"),
            ],
        ))
        .unwrap()
        .unwrap();
        assert!(java_with_bogus_stability.supported && java_with_bogus_stability.bottom);
        // The Java spelling still requires its `bottom`; a foreign
        // namespace never selects the rule.
        assert!(
            ScaffoldingCollision::from_state(&state(
                "minecraft:scaffolding",
                &[("distance", "0")],
            ))
            .is_err()
        );
        assert!(
            ScaffoldingCollision::from_state(&state(
                "mod:scaffolding",
                &[("distance", "0"), ("bottom", "false")],
            ))
            .unwrap()
            .is_none()
        );
    }

    #[test]
    fn cached_static_shape_never_shadows_a_dynamic_family() {
        // Bedrock tables may cache a static shape for a dynamic family
        // (empty for `moving_block`, a full cube for a shulker box);
        // Horizon's dispatch still calls the family rule, so the scan
        // must keep the cell and the query must ask the block entity.
        use crate::{collision::CachedCollisionRegistry, registry::BlockRegistry};
        use horizon_core::nbt::Tag;
        let names = ["moving_block", "minecraft:stone", "bamboo", "powder_snow"];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(
                        names
                            .iter()
                            .map(|name| Tag::String((*name).into()))
                            .collect(),
                    ),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let states = (0..registry.len())
            .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
            .collect::<Vec<_>>();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        // A declared player variant reaching out on two axes for the
        // dynamic `moving_block` and the contextual `powder_snow`:
        // construction no longer scans declared variants for
        // family-owned states, so neither state's flags or answers
        // may move -- the variant never answers for either family.
        let coords = |axis: [f64; 2]| {
            Tag::LongArray(axis.iter().map(|value| value.to_bits() as i64).collect())
        };
        let diagonal = Tag::compound([
            ("x", coords([-0.5, 1.5])),
            ("y", coords([0.0, 1.0])),
            ("z", coords([-0.5, 1.5])),
            ("occupied", Tag::ByteArray(vec![1])),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![1; 3])),
        ]);
        let cached = CachedCollisionRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("shapes", Tag::List(vec![empty, diagonal])),
                ("cached_shapes", Tag::IntArray(vec![0, 0, -1, -1])),
                (
                    "context_shapes",
                    Tag::List(vec![
                        Tag::compound([
                            ("state", Tag::Int(0)),
                            ("collision_player", Tag::Int(1)),
                        ]),
                        Tag::compound([
                            ("state", Tag::Int(3)),
                            ("collision_player", Tag::Int(1)),
                        ]),
                    ]),
                ),
            ]),
            registry,
        )
        .unwrap();
        let collisions = BlockCollisionRegistry::new(Arc::new(cached)).unwrap();
        let moving = BlockStateId(0);
        let block = collisions.collision_block(moving).unwrap();
        assert!(!block.empty_shape, "moving piston is never scan-empty");
        assert!(block.large_collision_shape && block.moving_piston);
        assert!(collisions.may_collide(moving) && collisions.reaches_out(moving));
        // Neither fixture state carries a contextual rule; a state
        // outside the registry counts as having one (conservative).
        assert!(!collisions.has_context_rule(moving));
        assert!(!collisions.has_context_rule(BlockStateId(1)));
        assert!(collisions.has_context_rule(BlockStateId(999)));
        assert!(collisions.empty_context_shape(moving).unwrap().is_none());
        // Family-owned states whose shapes stay inside the cell do not
        // keep the scan's outer layer, even with no cached shape: the
        // offset bamboo stalk and every powder-snow shape are in-cell,
        // so a missing cached shape must not inflate `large` for them
        // the way it does for an unsupported state.
        assert!(!collisions.has_context_rule(BlockStateId(2)));
        assert!(collisions.has_context_rule(BlockStateId(3)));
        for state in [BlockStateId(2), BlockStateId(3)] {
            let block = collisions.collision_block(state).unwrap();
            assert!(!block.large_collision_shape, "in-cell family shape");
            assert!(!block.moving_piston && !block.empty_shape);
            assert!(collisions.may_collide(state) && !collisions.reaches_out(state));
        }
        assert!(collisions.empty_context_shape(BlockStateId(2)).unwrap().is_none());
        assert!(
            collisions
                .empty_context_shape(BlockStateId(3))
                .unwrap()
                .unwrap()
                .is_empty()
        );

        struct World;
        impl DynamicSupportWorld for World {
            type Error = std::io::Error;
            fn shulker_is_closed(&mut self, _: [i32; 3]) -> Result<Option<bool>, Self::Error> {
                Ok(None)
            }
            fn moving_piston_shape(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<VoxelShape>, Self::Error> {
                Ok(Some(VoxelShape::block()))
            }
        }
        impl DynamicCollisionWorld for World {
            fn shulker_collision_state(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<ShulkerCollisionState>, Self::Error> {
                Ok(None)
            }
        }
        let shape = collisions
            .collision_shape(&mut World, moving, [0, 64, 0])
            .unwrap();
        assert!(shape.is_block(), "block-entity shape, not the cached empty");
    }

    #[test]
    fn holding_light_item_empty_hand_probe_keeps_every_spelling_answer() {
        // Regression guard for the empty-hand probe in
        // `holding_light_item`: it may only shortcut the contexts
        // whose effective held item is air; every other answer must
        // stay exactly what the spelling checks give.
        use crate::{
            collision_context::{CollisionEntity, CollisionItem, EntityContextKind},
            entity_obstruction::EntityIdentity,
        };
        let holding = |kind, item, count| {
            CollisionContext::for_entity(
                CollisionEntity {
                    identity: EntityIdentity(7),
                    kind,
                    y: 64.0,
                    descending: false,
                    main_hand: Some(CollisionItem { item, count }),
                },
                false,
            )
        };
        // The probe's own cases: air in hand, and a drained light
        // stack (count <= 0 reads as air, stored item notwithstanding).
        assert!(!holding_light_item(&holding(EntityContextKind::Player, "minecraft:air", 1)));
        assert!(!holding_light_item(&holding(
            EntityContextKind::Player,
            "minecraft:light_block_7",
            0
        )));
        assert!(!holding_light_item(&holding(EntityContextKind::Player, "minecraft:light", -1)));
        // Falling through the probe keeps the spelling answers: the
        // legacy and empty-namespace light items still count, an
        // unrelated item and a non-player holding light still do not,
        // and an entity-less context holds nothing.
        assert!(holding_light_item(&holding(
            EntityContextKind::Player,
            "minecraft:light_block_7",
            1
        )));
        assert!(holding_light_item(&holding(EntityContextKind::Player, ":light_block", 1)));
        assert!(!holding_light_item(&holding(EntityContextKind::Player, "minecraft:stone", 1)));
        assert!(!holding_light_item(&holding(EntityContextKind::Living, "minecraft:light", 1)));
        assert!(!holding_light_item(&CollisionContext::position(64.0)));
        // The entity/kind gate in front of the probes keeps the same
        // answers: a position context relabeled Player still holds
        // nothing, an empty context holds nothing, and non-player
        // kinds never hold the light item -- while the
        // uncaptured-class (None) hand fallback still answers true
        // for a captured light stack and false for anything else.
        assert!(!holding_light_item(
            &CollisionContext::position(64.0).with_entity_kind(EntityContextKind::Player)
        ));
        assert!(!holding_light_item(&CollisionContext::empty(false)));
        for kind in [EntityContextKind::Item, EntityContextKind::Other] {
            assert!(!holding_light_item(&holding(kind, "minecraft:light", 1)));
        }
        assert!(holding_light_item(&holding(
            EntityContextKind::None,
            "minecraft:light",
            1
        )));
        assert!(holding_light_item(&holding(
            EntityContextKind::None,
            "light_block_7",
            1
        )));
        assert!(!holding_light_item(&holding(
            EntityContextKind::None,
            "minecraft:stone",
            1
        )));
    }

    #[test]
    fn light_block_collides_only_for_a_player_holding_the_light_item() {
        // Horizon `LightBlock.getCollisionShape` reads the held item, so
        // the cached empty shape cannot answer a player context; the
        // scan must also keep the cell (it is not always-empty).
        use crate::{
            collision::CachedCollisionRegistry,
            collision_context::{CollisionEntity, CollisionItem, EntityContextKind},
            entity_obstruction::EntityIdentity,
            fluid::FluidState,
            powder_snow_collision::PowderSnowEntity,
            registry::BlockRegistry,
        };
        use horizon_core::nbt::Tag;
        let names = [
            "minecraft:light",
            "light_block",
            "mod:light",
            "minecraft:stone",
            "mymod:unknown",
        ];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(
                        names
                            .iter()
                            .map(|name| Tag::String((*name).into()))
                            .collect(),
                    ),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let states = (0..registry.len())
            .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
            .collect::<Vec<_>>();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let block = Tag::compound([
            ("x", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("y", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("z", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("occupied", Tag::ByteArray(vec![1])),
            ("cube", Tag::Byte(1)),
            ("cube_axes", Tag::Byte(7)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![1; 3])),
        ]);
        let cached = CachedCollisionRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("shapes", Tag::List(vec![empty, block])),
                // Cached empty for the first four states; the plain
                // `mymod:unknown` has no cached shape at all.
                ("cached_shapes", Tag::IntArray(vec![0, 0, 0, 0, -1])),
                // Declared player variants: empty for `light`, a full
                // cube for `light_block` and for the foreign state. The
                // light family owns the first two, so neither variant
                // may shadow the held-item rule; the foreign state has
                // no family, so its declared variant still answers.
                (
                    "context_shapes",
                    Tag::List(vec![
                        Tag::compound([
                            ("state", Tag::Int(0)),
                            ("collision_player", Tag::Int(0)),
                        ]),
                        Tag::compound([
                            ("state", Tag::Int(1)),
                            ("collision_player", Tag::Int(1)),
                        ]),
                        Tag::compound([
                            ("state", Tag::Int(2)),
                            ("collision_player", Tag::Int(1)),
                        ]),
                    ]),
                ),
            ]),
            registry,
        )
        .unwrap();
        let collisions = BlockCollisionRegistry::new(Arc::new(cached)).unwrap();
        let (light, light_block, foreign) =
            (BlockStateId(0), BlockStateId(1), BlockStateId(2));
        assert!(collisions.has_context_rule(light));
        assert!(collisions.has_context_rule(light_block));
        assert!(!collisions.has_context_rule(foreign));
        assert!(!collisions.collision_block(light).unwrap().empty_shape);
        assert!(collisions.may_collide(light));
        assert!(
            collisions
                .empty_context_shape(light)
                .unwrap()
                .unwrap()
                .is_empty()
        );

        struct World;
        impl DynamicSupportWorld for World {
            type Error = std::io::Error;
            fn shulker_is_closed(&mut self, _: [i32; 3]) -> Result<Option<bool>, Self::Error> {
                Ok(None)
            }
            fn moving_piston_shape(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<VoxelShape>, Self::Error> {
                Ok(None)
            }
        }
        impl DynamicCollisionWorld for World {
            fn shulker_collision_state(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<ShulkerCollisionState>, Self::Error> {
                Ok(None)
            }
        }
        impl LiquidCollisionWorld for World {
            type Error = std::io::Error;
            fn entity_liquid_shape(
                &mut self,
                _: EntityIdentity,
            ) -> Result<VoxelShape, Self::Error> {
                Err(std::io::Error::other("unused"))
            }
            fn fluid(&mut self, _: BlockPos) -> Result<FluidState, Self::Error> {
                Err(std::io::Error::other("unused"))
            }
            fn entity_can_stand(
                &mut self,
                _: EntityIdentity,
                _: FluidState,
            ) -> Result<bool, Self::Error> {
                Err(std::io::Error::other("unused"))
            }
        }
        impl PowderSnowWorld for World {
            type Error = std::io::Error;
            fn powder_snow_entity(
                &mut self,
                _: EntityIdentity,
            ) -> Result<PowderSnowEntity, Self::Error> {
                Err(std::io::Error::other("unused"))
            }
            fn powder_snow_walkable_tag(
                &mut self,
                _: EntityIdentity,
            ) -> Result<bool, Self::Error> {
                Err(std::io::Error::other("unused"))
            }
            fn feet_are_leather_boots(
                &mut self,
                _: EntityIdentity,
            ) -> Result<bool, Self::Error> {
                Err(std::io::Error::other("unused"))
            }
        }
        let holding = |kind, item| {
            CollisionContext::for_entity(
                CollisionEntity {
                    identity: EntityIdentity(7),
                    kind,
                    y: 64.0,
                    descending: false,
                    main_hand: Some(CollisionItem { item, count: 1 }),
                },
                false,
            )
        };
        let pos = BlockPos::new(0, 64, 0);
        let mut world = World;
        assert!(
            collisions
                .collision_shape(&mut world, light, [0, 64, 0])
                .unwrap()
                .is_empty(),
            "no-context light is empty"
        );
        assert!(
            collisions
                .collision_shape_with_context(
                    &mut world,
                    light,
                    pos,
                    &holding(EntityContextKind::Player, "minecraft:light"),
                )
                .unwrap()
                .is_block(),
            "a player holding the light item collides with the full cube"
        );
        assert!(
            collisions
                .collision_shape_with_context(
                    &mut world,
                    light_block,
                    pos,
                    &holding(EntityContextKind::Player, "minecraft:light_block"),
                )
                .unwrap()
                .is_block(),
            "the Bedrock light_block item selects the same rule"
        );
        assert!(
            collisions
                .collision_shape_with_context(
                    &mut world,
                    light,
                    pos,
                    &holding(EntityContextKind::Player, "minecraft:light_block_7"),
                )
                .unwrap()
                .is_block(),
            "a player holding the legacy per-level light item collides too"
        );
        // The bare and empty-namespace held spellings are the same
        // item the block rule recognizes under those spellings, so
        // they collide too; checking only `minecraft:`-prefixed ids
        // let that player pass through.
        for item in ["light", "light_block", "light_block_7", ":light_block_7"] {
            assert!(
                collisions
                    .collision_shape_with_context(
                        &mut world,
                        light,
                        pos,
                        &holding(EntityContextKind::Player, item),
                    )
                    .unwrap()
                    .is_block(),
                "holding {item} collides with the light block"
            );
        }
        for (state, context) in [
            (light, holding(EntityContextKind::Player, "minecraft:air")),
            (light, holding(EntityContextKind::Living, "minecraft:light")),
            // Non-canonical and foreign held spellings are not the
            // light item, exactly as they are not the light block.
            (
                light,
                holding(EntityContextKind::Player, "minecraft:light_block_05"),
            ),
            (
                light,
                holding(EntityContextKind::Player, "mod:light_block_7"),
            ),
            // The declared full-cube player variant must not make
            // `light_block` collide for a player holding nothing.
            (
                light_block,
                holding(EntityContextKind::Player, "minecraft:air"),
            ),
        ] {
            assert!(
                collisions
                    .collision_shape_with_context(&mut world, state, pos, &context)
                    .unwrap()
                    .is_empty()
            );
        }
        // No family owns the foreign state, so its declared player
        // variant is the answer even though the cached shape is empty.
        assert!(
            collisions
                .collision_shape_with_context(
                    &mut world,
                    foreign,
                    pos,
                    &holding(EntityContextKind::Player, "minecraft:light"),
                )
                .unwrap()
                .is_block(),
            "declared variant answers where no family owns the state"
        );
        // States no family owns answer the cached tail directly in
        // `collision_shape_with_context`, without delegating back
        // through `collision_shape`: a plain cached state answers its
        // cache, a plain state with no cached shape stays
        // unsupported, and a state outside the registry surfaces the
        // cached table's data error, exactly as the delegation did.
        let player = holding(EntityContextKind::Player, "minecraft:light");
        assert!(
            collisions
                .collision_shape_with_context(&mut world, BlockStateId(3), pos, &player)
                .unwrap()
                .is_empty(),
            "plain state answers its cached shape"
        );
        assert!(matches!(
            collisions.collision_shape_with_context(&mut world, BlockStateId(4), pos, &player),
            Err(CollisionQueryError::Unsupported(BlockStateId(4)))
        ));
        assert!(matches!(
            collisions.collision_shape_with_context(&mut world, BlockStateId(999), pos, &player),
            Err(CollisionQueryError::Data(_))
        ));
    }

    #[test]
    fn declared_scaffolding_collision_owns_a_dynamic_family_name() {
        // A declared scaffolding-collision state keeps one shape owner
        // even when its name is a dynamic family: the contextual rule
        // answers every query, so no dead dynamic rule may force the
        // scan's outer layer (`large` / moving-piston) for a stable
        // shape that stays inside its cell.
        use crate::{collision::CachedCollisionRegistry, registry::BlockRegistry};
        use horizon_core::nbt::Tag;
        let names = ["bamboo", "moving_block"];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(
                        names
                            .iter()
                            .map(|name| Tag::String((*name).into()))
                            .collect(),
                    ),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let states = (0..registry.len())
            .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
            .collect::<Vec<_>>();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let cached = CachedCollisionRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("shapes", Tag::List(vec![empty])),
                ("cached_shapes", Tag::IntArray(vec![0; registry.len()])),
                ("scaffolding_collision", Tag::IntArray(vec![0, 1])),
            ]),
            registry,
        )
        .unwrap();
        let collisions = BlockCollisionRegistry::new(Arc::new(cached)).unwrap();

        struct World;
        impl DynamicSupportWorld for World {
            type Error = std::io::Error;
            fn shulker_is_closed(&mut self, _: [i32; 3]) -> Result<Option<bool>, Self::Error> {
                Ok(None)
            }
            fn moving_piston_shape(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<VoxelShape>, Self::Error> {
                Ok(None)
            }
        }
        impl DynamicCollisionWorld for World {
            fn shulker_collision_state(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<ShulkerCollisionState>, Self::Error> {
                Ok(None)
            }
        }
        for state in [BlockStateId(0), BlockStateId(1)] {
            let block = collisions.collision_block(state).unwrap();
            assert!(!block.large_collision_shape, "stable shape stays in cell");
            assert!(!block.moving_piston, "no piston entity owns the shape");
            assert!(!block.empty_shape && collisions.may_collide(state));
            assert!(!collisions.reaches_out(state));
            assert!(collisions.has_context_rule(state));
            // The stable scaffolding shape, not the bamboo stalk or a
            // missing piston entity's empty shape.
            let shape = collisions
                .collision_shape(&mut World, state, [0, 64, 0])
                .unwrap();
            assert_eq!(shape.min(Axis::X), 0.0);
            assert_eq!(shape.max(Axis::X), 1.0);
            assert_eq!(
                collisions
                    .empty_context_shape(state)
                    .unwrap()
                    .unwrap()
                    .max(Axis::Y),
                1.0
            );
        }
    }

    #[test]
    fn declared_scaffolding_collision_rescues_an_invalid_vanilla_descriptor() {
        // See the construction comment: the declared rule owns the
        // state even when its `scaffolding` name carries no readable
        // distance/bottom, instead of failing the whole registry;
        // undeclared, the same descriptor stays a data error.
        use crate::{collision::CachedCollisionRegistry, registry::BlockRegistry};
        use horizon_core::nbt::Tag;
        fn build(names: &[&str], declared: &[i32]) -> io::Result<BlockCollisionRegistry<'static>> {
            let registry: &'static BlockRegistry = Box::leak(Box::new(
                BlockRegistry::from_nbt(&Tag::compound([
                    ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                    (
                        "states",
                        Tag::List(
                            names
                                .iter()
                                .map(|name| Tag::String((*name).into()))
                                .collect(),
                        ),
                    ),
                    (
                        "defaults",
                        Tag::compound(
                            names
                                .iter()
                                .enumerate()
                                .map(|(id, name)| (*name, Tag::Int(id as i32))),
                        ),
                    ),
                ]))
                .unwrap(),
            ));
            let states = (0..registry.len())
                .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
                .collect::<Vec<_>>();
            let empty = Tag::compound([
                ("x", Tag::LongArray(vec![0])),
                ("y", Tag::LongArray(vec![0])),
                ("z", Tag::LongArray(vec![0])),
                ("occupied", Tag::ByteArray(Vec::new())),
                ("cube", Tag::Byte(0)),
                ("cube_axes", Tag::Byte(0)),
                ("discrete_min", Tag::IntArray(vec![0; 3])),
                ("discrete_max", Tag::IntArray(vec![0; 3])),
            ]);
            let mut fields = vec![
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("shapes", Tag::List(vec![empty])),
                ("cached_shapes", Tag::IntArray(vec![0; registry.len()])),
            ];
            if !declared.is_empty() {
                fields.push(("scaffolding_collision", Tag::IntArray(declared.to_vec())));
            }
            let cached =
                CachedCollisionRegistry::from_nbt(&Tag::compound(fields), registry).unwrap();
            BlockCollisionRegistry::new(Arc::new(cached))
        }

        struct World;
        impl DynamicSupportWorld for World {
            type Error = std::io::Error;
            fn shulker_is_closed(&mut self, _: [i32; 3]) -> Result<Option<bool>, Self::Error> {
                Ok(None)
            }
            fn moving_piston_shape(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<VoxelShape>, Self::Error> {
                Ok(None)
            }
        }
        impl DynamicCollisionWorld for World {
            fn shulker_collision_state(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<ShulkerCollisionState>, Self::Error> {
                Ok(None)
            }
        }
        for name in ["scaffolding", "minecraft:scaffolding"] {
            let collisions = build(&[name], &[0]).unwrap();
            let state = BlockStateId(0);
            let block = collisions.collision_block(state).unwrap();
            assert!(!block.empty_shape && collisions.may_collide(state), "{name}");
            assert!(!block.large_collision_shape && !collisions.reaches_out(state), "{name}");
            assert!(collisions.has_context_rule(state), "{name}");
            // The supported stable shape, not the cached empty shape.
            let shape = collisions
                .collision_shape(&mut World, state, [0, 64, 0])
                .unwrap();
            assert_eq!(shape.min(Axis::X), 0.0, "{name}");
            assert_eq!(shape.max(Axis::X), 1.0, "{name}");
            assert_eq!(shape.max(Axis::Y), 1.0, "{name}");
            // Without the declaration the invalid descriptor is still
            // a construction error, never silently supported.
            assert!(build(&[name], &[]).is_err(), "{name}");
        }
    }

    #[test]
    fn diagonal_reach_keeps_the_scans_edge_cells() {
        // The scan reads an edge cell (two coordinates on the query
        // box's outer layer) only when `moving_piston` is set: vanilla
        // cached shapes reach out on at most one axis (a fence post
        // above its cell), so only a moving piston can hit the box
        // from there. A cached/declared shape reaching out on two
        // axes (a mod block) can hit it diagonally, so it must set
        // the same bit or the scan skips the cell despite `large`.
        // A family-owned state's diagonal cached/declared shapes
        // never answer, so they must not set it.
        use crate::{collision::CachedCollisionRegistry, registry::BlockRegistry};
        use horizon_core::nbt::Tag;
        let names = [
            "mymod:diagonal",
            "mymod:fence_like",
            "mymod:declared_diagonal",
            "minecraft:light",
            "moving_block",
        ];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(
                        names
                            .iter()
                            .map(|name| Tag::String((*name).into()))
                            .collect(),
                    ),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let states = (0..registry.len())
            .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
            .collect::<Vec<_>>();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let box_shape = |x: [f64; 2], y: [f64; 2], z: [f64; 2]| {
            let coords = |axis: [f64; 2]| {
                Tag::LongArray(axis.iter().map(|value| value.to_bits() as i64).collect())
            };
            Tag::compound([
                ("x", coords(x)),
                ("y", coords(y)),
                ("z", coords(z)),
                ("occupied", Tag::ByteArray(vec![1])),
                ("cube", Tag::Byte(0)),
                ("cube_axes", Tag::Byte(0)),
                ("discrete_min", Tag::IntArray(vec![0; 3])),
                ("discrete_max", Tag::IntArray(vec![1; 3])),
            ])
        };
        // Shape 1 reaches out on x and z; shape 2 only above its cell.
        let diagonal = box_shape([-0.5, 1.5], [0.0, 1.0], [-0.5, 1.5]);
        let fence_like = box_shape([0.375, 0.625], [0.0, 1.5], [0.375, 0.625]);
        let cached = CachedCollisionRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("shapes", Tag::List(vec![empty, diagonal, fence_like])),
                // diagonal, fence_like, declared_diagonal (cached
                // empty, diagonal player variant), light and a
                // declared scaffolding-collision moving_block (both
                // family-owned over a diagonal cached shape).
                ("cached_shapes", Tag::IntArray(vec![1, 2, 0, 1, 1])),
                (
                    "context_shapes",
                    Tag::List(vec![
                        Tag::compound([
                            ("state", Tag::Int(2)),
                            ("collision_player", Tag::Int(1)),
                        ]),
                        Tag::compound([
                            ("state", Tag::Int(3)),
                            ("collision_player", Tag::Int(1)),
                        ]),
                    ]),
                ),
                ("scaffolding_collision", Tag::IntArray(vec![4])),
            ]),
            registry,
        )
        .unwrap();
        let collisions = BlockCollisionRegistry::new(Arc::new(cached)).unwrap();
        let block = |state| collisions.collision_block(BlockStateId(state)).unwrap();
        // Cached and declared diagonal reach: large, and the edge
        // cells are kept.
        for state in [0, 2] {
            let block = block(state);
            assert!(block.large_collision_shape, "state {state}");
            assert!(block.moving_piston, "state {state}: edge cells kept");
            assert!(!block.empty_shape, "state {state}");
        }
        // One-axis reach is large only, exactly as before.
        let fence = block(1);
        assert!(fence.large_collision_shape && !fence.moving_piston && !fence.empty_shape);
        // Family-owned states answer in-cell shapes, so their
        // diagonal cached/declared shapes keep neither layer.
        for state in [3, 4] {
            let block = block(state);
            assert!(!block.large_collision_shape, "state {state}");
            assert!(!block.moving_piston, "state {state}");
            assert!(!block.empty_shape, "state {state}");
        }

        struct World;
        impl DynamicSupportWorld for World {
            type Error = std::io::Error;
            fn shulker_is_closed(&mut self, _: [i32; 3]) -> Result<Option<bool>, Self::Error> {
                Ok(None)
            }
            fn moving_piston_shape(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<VoxelShape>, Self::Error> {
                Ok(None)
            }
        }
        impl DynamicCollisionWorld for World {
            fn shulker_collision_state(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<ShulkerCollisionState>, Self::Error> {
                Ok(None)
            }
        }
        // The shape the edge-cell bit now keeps reachable.
        let shape = collisions
            .collision_shape(&mut World, BlockStateId(0), [0, 64, 0])
            .unwrap();
        assert_eq!(shape.min(Axis::X), -0.5);
        assert_eq!(shape.max(Axis::Z), 1.5);
    }

    #[test]
    fn no_context_query_answers_contextual_families_directly() {
        // Regression for the single-lookup contextual path in
        // `collision_shape`: powder snow and light answer empty and
        // declared scaffolding the stable shape even over a cached
        // full cube, a plain cached state still answers its cache,
        // and a state with neither rule nor cache stays unsupported.
        use crate::{collision::CachedCollisionRegistry, registry::BlockRegistry};
        use horizon_core::nbt::Tag;
        let names = [
            "powder_snow",
            "minecraft:light",
            "scaffolding",
            "minecraft:stone",
            "mymod:unknown",
        ];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(
                        names
                            .iter()
                            .map(|name| Tag::String((*name).into()))
                            .collect(),
                    ),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let states = (0..registry.len())
            .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
            .collect::<Vec<_>>();
        let block = Tag::compound([
            ("x", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("y", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("z", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("occupied", Tag::ByteArray(vec![1])),
            ("cube", Tag::Byte(1)),
            ("cube_axes", Tag::Byte(7)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![1; 3])),
        ]);
        let cached = CachedCollisionRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("shapes", Tag::List(vec![block])),
                ("cached_shapes", Tag::IntArray(vec![0, 0, 0, 0, -1])),
                ("scaffolding_collision", Tag::IntArray(vec![2])),
            ]),
            registry,
        )
        .unwrap();
        let collisions = BlockCollisionRegistry::new(Arc::new(cached)).unwrap();

        struct World;
        impl DynamicSupportWorld for World {
            type Error = std::io::Error;
            fn shulker_is_closed(&mut self, _: [i32; 3]) -> Result<Option<bool>, Self::Error> {
                Ok(None)
            }
            fn moving_piston_shape(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<VoxelShape>, Self::Error> {
                Ok(None)
            }
        }
        impl DynamicCollisionWorld for World {
            fn shulker_collision_state(
                &mut self,
                _: [i32; 3],
            ) -> Result<Option<ShulkerCollisionState>, Self::Error> {
                Ok(None)
            }
        }
        let mut world = World;
        for state in [BlockStateId(0), BlockStateId(1)] {
            assert!(
                collisions
                    .collision_shape(&mut world, state, [0, 64, 0])
                    .unwrap()
                    .is_empty(),
                "contextual family answers empty over the cached cube"
            );
        }
        let stable = collisions
            .collision_shape(&mut world, BlockStateId(2), [0, 64, 0])
            .unwrap();
        assert!(!stable.is_empty(), "declared scaffolding is stable");
        assert_eq!(stable.max(Axis::Y), 1.0);
        assert!(
            collisions
                .collision_shape(&mut world, BlockStateId(3), [0, 64, 0])
                .unwrap()
                .is_block(),
            "plain cached state still answers its cache"
        );
        assert!(matches!(
            collisions.collision_shape(&mut world, BlockStateId(4), [0, 64, 0]),
            Err(CollisionQueryError::Unsupported(BlockStateId(4)))
        ));
    }

    #[test]
    fn construction_classifies_each_state_once_with_the_same_flags() {
        // Regression guard for the single-resolution construction:
        // one reach count, one bare name, and the contextual entry
        // built before insertion must classify exactly as the
        // repeated scans did -- a family-owned diagonal cached shape
        // keeps neither scan layer, a legacy light name is
        // contextual, a foreign light name is not, and in-cell
        // dynamic bamboo keeps no outer layer while a moving piston
        // keeps both.
        use crate::{collision::CachedCollisionRegistry, registry::BlockRegistry};
        use horizon_core::nbt::Tag;
        let names = [
            "minecraft:stone",
            "minecraft:air",
            "powder_snow",
            "light_block_7",
            "bamboo",
            "moving_block",
            "mod:light_block_7",
        ];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(
                        names
                            .iter()
                            .map(|name| Tag::String((*name).into()))
                            .collect(),
                    ),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let states = (0..registry.len())
            .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
            .collect::<Vec<_>>();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let block = Tag::compound([
            ("x", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("y", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("z", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("occupied", Tag::ByteArray(vec![1])),
            ("cube", Tag::Byte(1)),
            ("cube_axes", Tag::Byte(7)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![1; 3])),
        ]);
        let coords = |axis: [f64; 2]| {
            Tag::LongArray(axis.iter().map(|value| value.to_bits() as i64).collect())
        };
        let diagonal = Tag::compound([
            ("x", coords([-0.5, 1.5])),
            ("y", coords([0.0, 1.0])),
            ("z", coords([-0.5, 1.5])),
            ("occupied", Tag::ByteArray(vec![1])),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![1; 3])),
        ]);
        let cached = CachedCollisionRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("shapes", Tag::List(vec![empty, block, diagonal])),
                // Stone full cube, powder snow over a diagonal cached
                // shape, everything else cached empty.
                ("cached_shapes", Tag::IntArray(vec![1, 0, 2, 0, 0, 0, 0])),
            ]),
            registry,
        )
        .unwrap();
        let collisions = BlockCollisionRegistry::new(Arc::new(cached)).unwrap();
        // (large, moving_piston, empty, contextual, may_collide, reaches_out)
        let expected = [
            (false, false, false, false, true, false),
            (false, false, true, false, false, false),
            (false, false, false, true, true, false),
            (false, false, false, true, true, false),
            (false, false, false, false, true, false),
            (true, true, false, false, true, true),
            (false, false, true, false, false, false),
        ];
        for (index, &(large, piston, empty, contextual, may, reaches)) in
            expected.iter().enumerate()
        {
            let state = BlockStateId(index as u32);
            let block = collisions.collision_block(state).unwrap();
            assert_eq!(block.large_collision_shape, large, "state {index} large");
            assert_eq!(block.moving_piston, piston, "state {index} piston");
            assert_eq!(block.empty_shape, empty, "state {index} empty");
            assert_eq!(
                collisions.has_context_rule(state),
                contextual,
                "state {index} contextual"
            );
            assert_eq!(collisions.may_collide(state), may, "state {index} may");
            assert_eq!(
                collisions.reaches_out(state),
                reaches,
                "state {index} reaches"
            );
        }
        assert!(
            collisions
                .empty_context_shape(BlockStateId(2))
                .unwrap()
                .unwrap()
                .is_empty(),
            "powder snow empty-context shape stays empty"
        );
        assert!(
            collisions
                .empty_context_shape(BlockStateId(3))
                .unwrap()
                .unwrap()
                .is_empty(),
            "light empty-context shape stays empty"
        );
        for state in [BlockStateId(4), BlockStateId(5)] {
            assert!(
                collisions.empty_context_shape(state).unwrap().is_none(),
                "dynamic state {state:?} has no empty-context shape"
            );
        }
        assert_eq!(
            collisions
                .empty_context_shape(BlockStateId(0))
                .unwrap()
                .unwrap()
                .max(Axis::Y),
            1.0
        );
    }

    #[test]
    fn empty_wide_shape_keeps_neither_scan_layer() {
        // Regression guard for the empty guard in `out_axes`: a
        // cached or declared shape whose coordinate arrays span past
        // its cell on two axes but whose only cell is unoccupied has
        // no geometry, so it cannot hit a query box from the outer
        // or edge layer. Counting its coordinates alone set `large`
        // and the edge-cell bit beside `empty`, so `reaches_out`
        // kept its cells while `may_collide` said it never collides.
        // The same coordinates occupied still keep both layers.
        use crate::{collision::CachedCollisionRegistry, registry::BlockRegistry};
        use horizon_core::nbt::Tag;
        let names = [
            "mymod:empty_wide",
            "mymod:declared_empty_wide",
            "mymod:diagonal",
        ];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(
                        names
                            .iter()
                            .map(|name| Tag::String((*name).into()))
                            .collect(),
                    ),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let states = (0..registry.len())
            .map(|id| registry.state(BlockStateId(id as u32)).unwrap().to_nbt())
            .collect::<Vec<_>>();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let wide = |occupied: Vec<u8>| {
            let coords = |axis: [f64; 2]| {
                Tag::LongArray(axis.iter().map(|value| value.to_bits() as i64).collect())
            };
            Tag::compound([
                ("x", coords([-0.5, 1.5])),
                ("y", coords([0.0, 1.0])),
                ("z", coords([-0.5, 1.5])),
                ("occupied", Tag::ByteArray(occupied)),
                ("cube", Tag::Byte(0)),
                ("cube_axes", Tag::Byte(0)),
                ("discrete_min", Tag::IntArray(vec![0; 3])),
                ("discrete_max", Tag::IntArray(vec![1; 3])),
            ])
        };
        let cached = CachedCollisionRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                // Shape 1 is wide but unoccupied; shape 2 is the same
                // coordinates occupied.
                ("shapes", Tag::List(vec![empty, wide(vec![0]), wide(vec![1])])),
                ("cached_shapes", Tag::IntArray(vec![1, 0, 2])),
                (
                    "context_shapes",
                    Tag::List(vec![Tag::compound([
                        ("state", Tag::Int(1)),
                        ("collision_player", Tag::Int(1)),
                    ])]),
                ),
            ]),
            registry,
        )
        .unwrap();
        let collisions = BlockCollisionRegistry::new(Arc::new(cached)).unwrap();
        for state in [BlockStateId(0), BlockStateId(1)] {
            let block = collisions.collision_block(state).unwrap();
            assert!(!block.large_collision_shape, "state {state:?} large");
            assert!(!block.moving_piston, "state {state:?} edge cells");
            assert!(block.empty_shape, "state {state:?} empty");
            assert!(!collisions.may_collide(state), "state {state:?} may");
            assert!(!collisions.reaches_out(state), "state {state:?} reaches");
        }
        let diagonal = collisions.collision_block(BlockStateId(2)).unwrap();
        assert!(diagonal.large_collision_shape && diagonal.moving_piston);
        assert!(!diagonal.empty_shape && collisions.may_collide(BlockStateId(2)));
        assert!(collisions.reaches_out(BlockStateId(2)));
    }
}
