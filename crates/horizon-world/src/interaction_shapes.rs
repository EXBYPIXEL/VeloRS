//! `BlockBehaviour.getInteractionShape` -- single owner.
//!
//! STATUS: the registry-bound pick is LIVE in production. The
//! only production entry is the free [`override_face`]:
//! `src/server.rs` `interact_block` replays Horizon's override
//! server-side for the Bedrock client pick (the client sends hit
//! face + relative click point), so when the eye ray enters the
//! interaction shape before the client's outline hit point, the
//! interaction face replaces the client face for everything
//! downstream (plugin event, item-on-block, placement
//! target/orientation). That entry no longer clips name-level
//! boxes directly: it resolves the Bedrock/Java name spelling to
//! a state of the canonical override registry (below), bound
//! once into an [`InteractionShapes`] table, and calls the
//! registry-bound [`InteractionShapes::override_face`], which
//! reads the unified [`InteractionShapes::shape`] through the
//! shared clip core. Names accept both the Java `minecraft:`-
//! prefixed form and the short Bedrock form used throughout
//! `src/`, so that caller needs no name translation, and a
//! malformed or foreign-namespace spelling resolves to no state
//! and overrides nothing, exactly as before.
//!
//! Why a canonical override registry is the complete production
//! registry for this pick, not a stand-in: only four blocks
//! override `getInteractionShape` in Horizon 26.3 (cauldron --
//! Bedrock's one `cauldron` plus the Java `*_cauldron` split --
//! composter, hopper, scaffolding); every other block's
//! interaction shape is its outline, so
//! `BlockGetter.clipWithInteractionOverride` can never change its
//! face and absence from the registry is the exact verdict
//! `None`, not missing data. The registry therefore carries
//! exactly the states whose interaction shape can differ from
//! the outline: the four cauldron spellings, composter,
//! scaffolding, and the hopper's six `facing_direction` states.
//! It is bound through the owned declared form
//! (`DeclaredInteractionShapes::empty().bind(..)`): no
//! `cached-collision.nbt` bundle ships in this repo, so no
//! declared interaction rows exist to load, and declared
//! coverage stays honestly zero -- the bound table's shapes come
//! from the canonical name-level merge in
//! [`InteractionShapes::shape`], the same single table
//! (`override_boxes`) the declared/complete constructors
//! validate against, so the forms cannot drift apart. The full
//! Java registry is not reachable from the Bedrock pick (the
//! client sends a name, and the prepared-resources bridge may
//! not be attached), and it would add only states whose verdict
//! is already `None`.
//!
//! Still demoted, with no production caller: the declared-row
//! and complete-table loaders (`from_cached_collision`,
//! `from_nbt`, `from_table`), the extraction/accessor surface
//! around them, and `DeclaredInteractionShapes` beyond
//! `empty`/`bind`. They represent the declared fact in two ways
//! -- a complete `kind = "interaction"` table (every state,
//! canonical identities), or the declared interaction rows
//! extracted from an already-loaded `cached-collision.nbt` table
//! -- and stay `pub(crate)` until an integrator stores declared
//! rows where `level::data` loads `cached-collision.nbt` (and in
//! the snapshot cache, with its format-version bump) and hands a
//! re-bound table to a consumer that samples registry state ids
//! (`FallRayRegistry::new`; the Bedrock fall path samples names
//! only). That wiring would add declared-row validation, not a
//! different pick verdict: a declared row disagreeing with the
//! canonical override already fails closed at construction.
//! Until then this module must not be read as claiming declared
//! coverage, a loaded bundle, or a live fall ray.
//!
//! This module previously had a second owner in
//! `horizon-gameplay::interaction_shapes` (the live copy) plus a
//! dead duplicate clip here; both are deleted -- this file is the
//! owner, in the lower crate `horizon-gameplay` and `src/` both
//! depend on.
use horizon_core::geometry::{Aabb, Vec3, VoxelShape};
use std::io;
use {
    crate::{
        chunk::BlockState,
        collision::CachedCollisionRegistry,
        compression::invalid,
        registry::{BlockRegistry, BlockStateId, BlockTable},
    },
    horizon_core::nbt::Tag,
};
/// The pinned implementation audit establishes that every interaction shape is
/// static per state. The import retains native alias/canonical shape identity.
///
/// Two sources, kept distinct because they do not claim the same
/// thing (see `Self::covers_every_state`):
///
/// - `Self::from_nbt`: a complete table binding every state.
/// - `Self::from_cached_collision`: only the interaction rows a
///   `cached-collision.nbt` table declares in its `context_shapes`
///   (the exporter's per-state interaction shape, retained by
///   `collision` but previously unread). A state with no declared
///   row has no *declared* override; that is not proof its
///   `getInteractionShape` equals its outline (an export without
///   context rows declares nothing at all), so callers that need
///   the distinction read `Self::declared_override` /
///   `Self::override_count`, not just `Self::shape`.
pub struct InteractionShapes<'r> {
    source: Source<'r>,
}
enum Source<'r> {
    Complete(CachedCollisionRegistry<'r>),
    Declared {
        registry: &'r BlockRegistry,
        overrides: std::collections::BTreeMap<BlockStateId, VoxelShape>,
        // The canonical name-level overrides of this registry's
        // cauldron/composter/hopper/scaffolding states, merged in
        // at construction (see `Self::declared`): `shape` reads
        // declared row, else this, else empty -- one verdict, not
        // a name form and a registry form that can disagree.
        // Never extracted as declared rows.
        name_level: std::collections::BTreeMap<BlockStateId, VoxelShape>,
    },
}
#[allow(dead_code)] // loaders/accessors demoted; the bound pick is live (module header)
impl<'r> InteractionShapes<'r> {
    pub(crate) fn from_nbt(tag: &Tag, registry: &'r BlockRegistry) -> io::Result<Self> {
        Self::from_table(BlockTable::check(tag, registry, "interaction")?)
    }
    /// The complete-table form on the route production table
    /// loaders actually take: a `BlockTableFile` read checks the
    /// `states` identities while streaming, so they never exist as
    /// a tree (hundreds of megabytes at registry scale), and hands
    /// over the checked [`BlockTable`] -- the same entry point
    /// `CachedCollisionRegistry` and `BlockSupportRegistry`
    /// expose. [`Self::from_nbt`] alone forced a caller with a
    /// table file to materialize that tree (and mislabeled a
    /// state-identity mismatch as a collision table's).
    pub(crate) fn from_table(table: BlockTable<'_, 'r>) -> io::Result<Self> {
        if table.get("kind") != Some(&Tag::String("interaction".into())) {
            return Err(invalid("not an interaction shape table"));
        }
        let shapes = CachedCollisionRegistry::from_table(table)?;
        if !shapes.has_canonical_identities()
            || shapes.cached_state_count() != shapes.registry().len()
        {
            return Err(invalid(
                "interaction shape table must bind every state with canonical identities",
            ));
        }
        // A complete table that also carries `context_shapes`
        // interaction rows must not declare a second, different
        // shape for a state: which one a ray read would depend on
        // the constructor, so the ambiguity fails closed. The
        // comparison is by covered union, like the declared-vs-
        // name-level check below: the same shape decomposed into
        // different boxes is one declaration, not two, and must
        // not fail closed merely because the exporter split it
        // differently in the two columns.
        for (state, ids) in &shapes.contexts {
            let Some(id) = ids[8] else { continue };
            let declared = shapes
                .shapes
                .get(id)
                .ok_or_else(|| invalid("interaction context row outside shapes"))?;
            let bound = shapes
                .cached_shape(*state)?
                .ok_or_else(|| invalid("missing interaction shape"))?;
            if !declared.same_identity(bound) && !same_box_union(declared, bound) {
                return Err(invalid(
                    "interaction context row differs from the bound interaction shape",
                ));
            }
        }
        // The bound shape of one of the four name-level override
        // blocks must be that override: a complete table binding
        // a different shape for it would make the registry ray
        // and the production pick disagree about the same block,
        // so the ambiguity fails closed like the context rows
        // above.
        for id in 0..shapes.registry().len() {
            let state_id = BlockStateId(id as u32);
            let state = shapes
                .registry()
                .state(state_id)
                .ok_or_else(|| invalid("interaction state outside registry"))?;
            let Some(named) = name_level_shape(state)? else {
                continue;
            };
            let bound = shapes
                .cached_shape(state_id)?
                .ok_or_else(|| invalid("missing interaction shape"))?;
            if !same_box_union(bound, &named) {
                return Err(invalid(
                    "bound interaction shape differs from name-level override",
                ));
            }
        }
        Ok(Self {
            source: Source::Complete(shapes),
        })
    }
    /// The declared interaction rows of an already-loaded collision
    /// table (`context_shapes` index 8, `collision`'s retained
    /// interaction column). Shapes are cloned, so the result
    /// outlives `cached` and borrows only the registry -- the
    /// integrator can build it where `level::data` loads
    /// `cached-collision.nbt` and keep it beside the registry.
    /// Rows are already validated by the collision parser; an
    /// out-of-range row (only reachable through a hand-built table)
    /// still fails closed instead of being dropped silently.
    pub(crate) fn from_cached_collision(cached: &CachedCollisionRegistry<'r>) -> io::Result<Self> {
        let mut overrides = std::collections::BTreeMap::new();
        for (state, ids) in &cached.contexts {
            let Some(id) = ids[8] else { continue };
            if cached.registry().state(*state).is_none() {
                return Err(invalid("interaction context row outside registry"));
            }
            let shape = cached
                .shapes
                .get(id)
                .ok_or_else(|| invalid("interaction context row outside shapes"))?;
            overrides.insert(*state, shape.clone());
        }
        Self::declared(cached.registry(), overrides)
    }
    /// Re-bind an owned declared map (extracted by
    /// [`Self::into_declared_overrides`], e.g. held by a
    /// lifetime-free table owner or restored from a snapshot) to
    /// `registry`. A row naming a state outside the registry fails
    /// closed instead of being dropped: silently losing a declared
    /// override would publish "no override" for that state.
    pub(crate) fn from_declared(
        registry: &'r BlockRegistry,
        overrides: std::collections::BTreeMap<BlockStateId, VoxelShape>,
    ) -> io::Result<Self> {
        Self::declared(registry, overrides)
    }
    /// The one declared-rows constructor: validate the declared
    /// rows, then merge the canonical name-level overrides of
    /// this registry's four override blocks under them. A
    /// declared row that disagrees with the name-level override
    /// of its state fails closed -- which shape a ray read must
    /// not depend on whether the export happened to declare the
    /// row -- while an undeclared override block still answers
    /// its name-level shape from [`Self::shape`], exactly as the
    /// production pick does. The merged rows are not declared
    /// rows: [`Self::declared_override`], [`Self::override_count`]
    /// and extraction keep reporting only what the export
    /// declared, so the merge fabricates no coverage.
    /// Construction scans the registry once to find the four
    /// blocks' states, so a caller binds once and holds the
    /// bound form rather than re-binding per pick or ray.
    fn declared(
        registry: &'r BlockRegistry,
        overrides: std::collections::BTreeMap<BlockStateId, VoxelShape>,
    ) -> io::Result<Self> {
        if overrides.keys().any(|state| registry.state(*state).is_none()) {
            return Err(invalid("interaction context row outside registry"));
        }
        let mut name_level = std::collections::BTreeMap::new();
        for id in 0..registry.len() {
            let state_id = BlockStateId(id as u32);
            let state = registry
                .state(state_id)
                .ok_or_else(|| invalid("interaction state outside registry"))?;
            let Some(named) = name_level_shape(state)? else {
                continue;
            };
            if let Some(declared) = overrides.get(&state_id) {
                if !same_box_union(declared, &named) {
                    return Err(invalid(
                        "declared interaction shape differs from name-level override",
                    ));
                }
            }
            name_level.insert(state_id, named);
        }
        Ok(Self {
            source: Source::Declared {
                registry,
                overrides,
                name_level,
            },
        })
    }
    /// The declared rows as an owned map with no registry borrow:
    /// the form a lifetime-free owner (`level::Behaviours`, a
    /// snapshot cache) can store at load time and later re-bind
    /// with [`Self::from_declared`]. A complete table declares
    /// every state, so its map binds every state; a declared-rows
    /// table keeps exactly its declared rows -- undeclared states
    /// stay absent, never filled with the clip-equivalent empty
    /// shape, so the extraction cannot fabricate coverage. The
    /// merged name-level rows are not extracted either: they are
    /// recomputed from the registry at bind time, never stored
    /// as if the export had declared them.
    pub(crate) fn into_declared_overrides(
        self,
    ) -> io::Result<std::collections::BTreeMap<BlockStateId, VoxelShape>> {
        match self.source {
            Source::Declared { overrides, .. } => Ok(overrides),
            Source::Complete(shapes) => (0..shapes.registry().len())
                .map(|id| {
                    let state = BlockStateId(id as u32);
                    let shape = shapes
                        .cached_shape(state)?
                        .ok_or_else(|| invalid("missing interaction shape"))?;
                    Ok((state, shape.clone()))
                })
                .collect(),
        }
    }
    /// [`Self::into_declared_overrides`] as the named owned form a
    /// lifetime-free caller stores: same rows, same no-fabrication
    /// rule, but the map is encapsulated so a stored table cannot
    /// be mutated into declaring rows the export never declared.
    pub(crate) fn into_owned_declared(self) -> io::Result<DeclaredInteractionShapes> {
        // The rows are state ids of this registry and no other:
        // carry its fingerprint so a later bind to a different
        // registry (a snapshot restored after a registry update,
        // a same-size foreign registry) fails closed instead of
        // silently applying the rows to whatever states those ids
        // name there -- up to claiming full declared coverage of
        // a registry the export never declared a row for.
        let fingerprint = registry_fingerprint(self.registry());
        Ok(DeclaredInteractionShapes {
            overrides: self.into_declared_overrides()?,
            registry_fingerprint: Some(fingerprint),
        })
    }
    pub(crate) fn registry(&self) -> &'r BlockRegistry {
        match &self.source {
            Source::Complete(shapes) => shapes.registry(),
            Source::Declared { registry, .. } => registry,
        }
    }
    /// Whether every state is bound to its actual interaction
    /// shape. `false` for a declared-rows table that leaves some
    /// state undeclared, even though [`Self::shape`] still
    /// answers the name-level override for the four override
    /// blocks: declared coverage is the export's claim, and the
    /// merge must not inflate it.
    pub(crate) fn covers_every_state(&self) -> bool {
        match &self.source {
            Source::Complete(_) => true,
            Source::Declared {
                registry,
                overrides,
                ..
            } => overrides.len() == registry.len(),
        }
    }
    /// How many states carry a declared interaction shape (every
    /// state, for a complete table). Zero from
    /// [`Self::from_cached_collision`] means the export declared
    /// no interaction rows at all -- wiring that in as "no block
    /// overrides its interaction shape" would be a fabrication.
    pub(crate) fn override_count(&self) -> usize {
        match &self.source {
            Source::Complete(shapes) => shapes.registry().len(),
            Source::Declared { overrides, .. } => overrides.len(),
        }
    }
    /// The interaction shape declared for `state`, or `None` when
    /// a declared-rows table declares none for it. A complete
    /// table declares every state, so it always answers `Some`.
    pub(crate) fn declared_override(&self, state: BlockStateId) -> io::Result<Option<&VoxelShape>> {
        if self.registry().state(state).is_none() {
            return Err(invalid("interaction state outside registry"));
        }
        match &self.source {
            Source::Complete(_) => Ok(Some(self.shape(state)?)),
            Source::Declared { overrides, .. } => Ok(overrides.get(&state)),
        }
    }
    /// The shape `clip_with_interaction` clips for `state`, the
    /// one unified verdict both forms share: the declared (or
    /// bound) interaction shape; else, for an undeclared state
    /// of one of the four override blocks, its canonical
    /// name-level override -- the same table the production pick
    /// reads, so a registry ray and the pick cannot disagree
    /// about a cauldron the export left undeclared; else the
    /// canonical empty shape. Empty is clip-equivalent to
    /// Horizon's default (interaction = outline, whose entry
    /// can never be strictly closer than the outline entry it
    /// would replace), so the ray verdict is unchanged; it is
    /// not the state's actual interaction shape, and
    /// [`Self::declared_override`] is the read that keeps
    /// declared, name-level and empty apart.
    pub(crate) fn shape(&self, state: BlockStateId) -> io::Result<&VoxelShape> {
        match &self.source {
            Source::Complete(shapes) => shapes
                .cached_shape(state)?
                .ok_or_else(|| invalid("missing interaction shape")),
            Source::Declared {
                registry,
                overrides,
                name_level,
            } => {
                if registry.state(state).is_none() {
                    return Err(invalid("interaction state outside registry"));
                }
                Ok(overrides
                    .get(&state)
                    .or_else(|| name_level.get(&state))
                    .unwrap_or_else(|| VoxelShape::empty_ref()))
            }
        }
    }
    /// Horizon's `clipWithInteractionOverride` for a registry state:
    /// the registry-bound counterpart of the name-based
    /// [`override_face`], sharing its clip core and reading the
    /// unified [`Self::shape`] -- declared row, else the
    /// canonical name-level override, else the clip-equivalent
    /// empty shape, which overrides nothing. The bound pick and
    /// the production pick therefore answer the same face for
    /// the four override blocks whether or not the export
    /// declared their rows. A state outside the registry fails
    /// closed.
    pub(crate) fn override_face(
        &self,
        state: BlockStateId,
        block: [i32; 3],
        eye: [f64; 3],
        dir: [f64; 3],
        click: [f64; 3],
        face: i64,
    ) -> io::Result<Option<i64>> {
        // The bound shape's own boxes go to the clip core as a
        // slice: materializing them as `[f64; 6]` rows first
        // allocated a `Vec` on every pick for a conversion the
        // clip never needed.
        Ok(override_face_boxes(
            self.shape(state)?.boxes(),
            block,
            eye,
            dir,
            click,
            face,
        ))
    }
}

/// The declared interaction rows as an owned, lifetime-free table:
/// the form a lifetime-free owner stores before any ray exists
/// to borrow a registry. Production binds the empty form once
/// over the canonical override registry (`production_shapes`);
/// a declared-rows owner (`level::Behaviours`, a snapshot
/// cache) is not wired yet, so the type stays `pub(crate)`. It declares exactly the rows its source declared --
/// an empty table declares nothing, which is not proof that no
/// block overrides `getInteractionShape` (see
/// [`InteractionShapes::override_count`]) -- and
/// [`Self::bind`]/[`Self::into_bound`] re-attach it to a registry,
/// failing closed on a row outside that registry instead of
/// silently dropping a declared override. Rows extracted from a
/// bound table also carry that registry's fingerprint
/// ([`registry_fingerprint`]): state ids mean nothing outside
/// their registry, so [`Self::bind`]/[`Self::into_bound`] refuse
/// a different registry, and a non-empty map restored without
/// its fingerprint refuses to bind at all, rather than applying
/// rows to whatever states the ids happen to name there. Only
/// the empty table (which declares nothing about any registry)
/// binds anywhere.
#[derive(Clone, Debug, Default)]
pub(crate) struct DeclaredInteractionShapes {
    overrides: std::collections::BTreeMap<BlockStateId, VoxelShape>,
    registry_fingerprint: Option<u64>,
}

/// A stable fingerprint of a registry's state list: FNV-1a over
/// the state count and each state's name and sorted properties,
/// length-prefixed so field boundaries cannot alias. Not
/// cryptographic -- it guards against accidental misbinding
/// (snapshot restored against an updated or foreign registry),
/// not against a forged table, and its stability across builds
/// is what lets a snapshot cache store it beside the rows.
fn registry_fingerprint(registry: &BlockRegistry) -> u64 {
    fn mix(hash: &mut u64, bytes: &[u8]) {
        for &byte in bytes {
            *hash ^= u64::from(byte);
            *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    fn field(hash: &mut u64, text: &str) {
        mix(hash, &(text.len() as u64).to_le_bytes());
        mix(hash, text.as_bytes());
    }
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    mix(&mut hash, &(registry.len() as u64).to_le_bytes());
    for id in 0..registry.len() {
        // Ids below `len` always resolve; a gap would be a
        // registry invariant break, hashed as an empty state so
        // it still cannot alias a real registry.
        let state = registry.state(BlockStateId(id as u32));
        field(&mut hash, state.map_or("", |state| &state.name));
        let properties = state.map(|state| &state.properties);
        mix(
            &mut hash,
            &(properties.map_or(0, |properties| properties.len()) as u64).to_le_bytes(),
        );
        if let Some(properties) = properties {
            for (key, value) in properties.iter() {
                field(&mut hash, key);
                field(&mut hash, value);
            }
        }
    }
    hash
}
#[allow(dead_code)] // only empty/bind are live; the rest is demoted (module header)
impl DeclaredInteractionShapes {
    /// A table declaring no rows. Production binds this over
    /// the canonical override registry, where the name-level
    /// merge -- not a declared row -- supplies the four
    /// overrides and declared coverage stays zero; wiring it in
    /// as "no block overrides its interaction shape" would be a
    /// fabrication, so callers read [`Self::override_count`].
    pub(crate) fn empty() -> Self {
        Self::default()
    }
    /// The one-call load-time form for a future `level::data`
    /// caller (none wired yet):
    /// the declared interaction rows of an already-loaded
    /// `cached-collision.nbt` table, owned, with no registry or
    /// collision-table borrow retained.
    pub(crate) fn from_cached_collision(cached: &CachedCollisionRegistry<'_>) -> io::Result<Self> {
        InteractionShapes::from_cached_collision(cached)?.into_owned_declared()
    }
    /// Restore a stored declared map (e.g. from a snapshot cache)
    /// with the registry fingerprint stored beside it
    /// ([`Self::registry_fingerprint`] at save time). Rows are
    /// validated against a registry only at [`Self::bind`] time,
    /// when one is in hand; a non-empty map restored without its
    /// fingerprint (`None`) has no provenance and will not bind,
    /// because its state ids cannot be shown to name the states
    /// the export declared.
    pub(crate) fn from_declared_map(
        overrides: std::collections::BTreeMap<BlockStateId, VoxelShape>,
        registry_fingerprint: Option<u64>,
    ) -> Self {
        Self {
            overrides,
            registry_fingerprint,
        }
    }
    /// The stored map, for a snapshot cache to persist. Restoring
    /// it through [`Self::from_declared_map`] round-trips exactly
    /// only together with [`Self::registry_fingerprint`].
    pub(crate) fn declared_map(&self) -> &std::collections::BTreeMap<BlockStateId, VoxelShape> {
        &self.overrides
    }
    /// The fingerprint of the registry these rows were declared
    /// against, for a snapshot cache to persist beside
    /// [`Self::declared_map`]; `None` only for a table that was
    /// never extracted from a bound registry (the empty table,
    /// or a map restored without provenance).
    pub(crate) fn registry_fingerprint(&self) -> Option<u64> {
        self.registry_fingerprint
    }
    /// The stored map alone, dropping the registry fingerprint:
    /// a caller persisting it must save
    /// [`Self::registry_fingerprint`] first, or the restored
    /// non-empty map will not bind.
    pub(crate) fn into_declared_map(self) -> std::collections::BTreeMap<BlockStateId, VoxelShape> {
        self.overrides
    }
    /// How many states carry a declared interaction shape. Zero
    /// means the source declared no interaction rows at all.
    pub(crate) fn override_count(&self) -> usize {
        self.overrides.len()
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.overrides.is_empty()
    }
    /// The shape declared for `state`, or `None` when this table
    /// declares none for it. No registry is consulted, so an
    /// out-of-registry state also answers `None` here; the
    /// fail-closed registry check is [`Self::bind`]'s.
    pub(crate) fn declared_override(&self, state: BlockStateId) -> Option<&VoxelShape> {
        self.overrides.get(&state)
    }
    /// Every declared `(state, shape)` row, in state-id order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (BlockStateId, &VoxelShape)> {
        self.overrides.iter().map(|(state, shape)| (*state, shape))
    }
    /// The provenance gate both binds share: rows extracted from
    /// a registry bind only to that registry (same fingerprint),
    /// rows with no provenance bind only when there are none --
    /// the empty table declares nothing about any registry, so
    /// it is the one table that binds anywhere. That holds for
    /// an extracted empty table too: it retains its source
    /// registry's fingerprint as provenance, but with no rows
    /// there is nothing to misbind, so the fingerprint must not
    /// refuse a foreign registry the way it refuses for rows.
    fn check_registry(&self, registry: &BlockRegistry) -> io::Result<()> {
        if self.overrides.is_empty() {
            return Ok(());
        }
        match self.registry_fingerprint {
            Some(fingerprint) if fingerprint == registry_fingerprint(registry) => Ok(()),
            Some(_) => Err(invalid(
                "declared interaction rows belong to a different registry",
            )),
            None => Err(invalid(
                "declared interaction rows have no registry provenance",
            )),
        }
    }
    /// Re-bind to `registry` for a ray, keeping this owned table
    /// for the next bind (the stored owner outlives any one ray).
    /// A row naming a state outside `registry`, or rows declared
    /// against a different registry, fail closed and leave this
    /// table untouched.
    pub(crate) fn bind<'r>(&self, registry: &'r BlockRegistry) -> io::Result<InteractionShapes<'r>> {
        self.check_registry(registry)?;
        InteractionShapes::from_declared(registry, self.overrides.clone())
    }
    /// [`Self::bind`] consuming the owned table, for a caller
    /// that builds exactly one registry-bound table from it.
    pub(crate) fn into_bound<'r>(
        self,
        registry: &'r BlockRegistry,
    ) -> io::Result<InteractionShapes<'r>> {
        self.check_registry(registry)?;
        InteractionShapes::from_declared(registry, self.overrides)
    }
}

/// A shape's boxes as `[min x, min y, min z, max x, max y, max z]`
/// arrays, the local-box form the pick clip core consumes. The
/// canonical empty shape has no boxes, so a declared-empty row
/// overrides nothing.
fn voxel_boxes(shape: &VoxelShape) -> Vec<[f64; 6]> {
    shape
        .boxes()
        .iter()
        .map(|b| {
            let (min, max) = (b.min_position().components(), b.max_position().components());
            [min[0], min[1], min[2], max[0], max[1], max[2]]
        })
        .collect()
}

/// The per-axis grid coordinates the bounds of `boxes` define:
/// sorted, deduplicated by bit pattern, for `shape_from_boxes`.
fn box_grid_coords<'a>(boxes: impl IntoIterator<Item = &'a [f64; 6]>) -> [Vec<f64>; 3] {
    let mut coords: [Vec<f64>; 3] = Default::default();
    for b in boxes {
        for axis in 0..3 {
            coords[axis].push(b[axis]);
            coords[axis].push(b[axis + 3]);
        }
    }
    for axis in &mut coords {
        axis.sort_by(f64::total_cmp);
        axis.dedup_by(|a, b| (*a).to_bits() == (*b).to_bits());
    }
    coords
}

/// A [`VoxelShape`] over the union of `boxes` (local block
/// coordinates), on the grid their bounds define: the bridge
/// that lets the registry form hold the name-level table's
/// boxes as shapes. Only the canonical name-level boxes are
/// ever passed, so the grid is at most a hopper's two boxes.
fn shape_from_boxes(boxes: &[[f64; 6]]) -> io::Result<VoxelShape> {
    if boxes.is_empty() {
        return Ok(VoxelShape::empty());
    }
    // Composter/scaffolding's override is Horizon's
    // `Shapes.block()` itself, identity included: a grid-built
    // unit cube clips the same but is not that shape
    // (`is_block`/`same_identity` are identity reads), so the
    // canonical shape is returned, not a lookalike.
    if boxes == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]] {
        return Ok(VoxelShape::block());
    }
    let coords = box_grid_coords(boxes);
    let sizes = [coords[0].len() - 1, coords[1].len() - 1, coords[2].len() - 1];
    let mut occupied = Vec::with_capacity(sizes[0] * sizes[1] * sizes[2]);
    for x in 0..sizes[0] {
        for y in 0..sizes[1] {
            for z in 0..sizes[2] {
                let cell = [
                    [coords[0][x], coords[0][x + 1]],
                    [coords[1][y], coords[1][y + 1]],
                    [coords[2][z], coords[2][z + 1]],
                ];
                occupied.push(
                    boxes
                        .iter()
                        .any(|b| (0..3).all(|a| b[a] <= cell[a][0] && cell[a][1] <= b[a + 3])),
                );
            }
        }
    }
    VoxelShape::from_grid(coords, &occupied)
        .map_err(|_| invalid("name-level interaction shape is not a valid grid"))
}

/// Whether two shapes cover the same union of space, whatever
/// their box decomposition. The comparison is exact, not sampled
/// at cell midpoints: every box of each shape must be covered by
/// the other shape's boxes ([`box_covered`]), which splits a box
/// at the covering boxes' own bound planes, so no floating-point
/// midpoint is ever formed. Midpoint sampling was blind twice
/// over: a flat (zero-volume) box beside a volume box covers no
/// midpoint, yet flat boxes still clip (see `entry`), so a
/// declared shape carrying an extra hittable plane compared
/// equal to the name-level override and slipped past the
/// fail-closed checks above; and a box narrower than the
/// midpoint's rounding (down to a subnormal width) read as
/// empty. A flat box lying on or inside the other shape's volume
/// still compares equal, as it should: every part of it is
/// already covered there. Checking coverage box by box instead
/// of walking the strata grid both box sets define keeps a
/// sparse many-box shape -- a declared row with dozens of
/// disjoint boxes, say -- from costing the cube of its distinct
/// bound count times a scan of every box per cell at bind time:
/// a box one covering box already contains answers in that scan,
/// and only a box no single covering box contains is split, at
/// planes of boxes that meet it. One decomposition shortcut
/// first: bit-identical box lists in the same order -- the
/// shape an exporter row and the bound column of the same
/// table carry, checked state by state in `from_table` -- are
/// the same union by construction, so they answer in one
/// linear pass over the boxes instead of the quadratic
/// coverage scan (every box searched for its container among
/// every box), and without materializing either row list. The
/// shortcut is sufficient, never necessary: a `-0.0` bound
/// against `0.0`, or the same boxes in another order, miss it
/// and fall through to the exact coverage verdict below.
fn same_box_union(a: &VoxelShape, b: &VoxelShape) -> bool {
    if a.same_identity(b) {
        return true;
    }
    let identical_decomposition = a.boxes().len() == b.boxes().len()
        && a.boxes().iter().zip(b.boxes()).all(|(x, y)| {
            let (x_min, x_max) = (x.min_position().components(), x.max_position().components());
            let (y_min, y_max) = (y.min_position().components(), y.max_position().components());
            x_min
                .iter()
                .chain(&x_max)
                .zip(y_min.iter().chain(&y_max))
                .all(|(u, v)| u.to_bits() == v.to_bits())
        });
    if identical_decomposition {
        return true;
    }
    let (a, b) = (voxel_boxes(a), voxel_boxes(b));
    // A non-finite or inverted box cannot come out of a
    // `VoxelShape` grid; if one ever did, its coverage would
    // read as empty, so fall back to exact box-set equality
    // (decomposition counts) and fail closed.
    let malformed = |boxes: &[[f64; 6]]| {
        boxes.iter().any(|bx| {
            bx.iter().any(|v| !v.is_finite()) || (0..3).any(|axis| bx[axis] > bx[axis + 3])
        })
    };
    if malformed(&a) || malformed(&b) {
        let sorted = |boxes: &[[f64; 6]]| {
            let mut boxes: Vec<[u64; 6]> = boxes.iter().map(|b| b.map(f64::to_bits)).collect();
            boxes.sort_unstable();
            boxes
        };
        return sorted(&a) == sorted(&b);
    }
    a.iter().all(|target| box_covered(target, &b))
        && b.iter().all(|target| box_covered(target, &a))
}

/// Whether the closed box `target` is covered by the union of
/// `boxes` (all finite and non-inverted; [`same_box_union`]'s
/// malformed fallback owns the rest). A target one box contains
/// answers at once, allocating nothing. Otherwise it is split
/// at a bound plane of a box meeting it that cuts its interior,
/// and both halves -- which share the split plane, so a flat
/// covering box lying on that plane still counts -- must be
/// covered; each split removes that plane from the halves'
/// interiors, so splitting ends. A piece no box contains and
/// no meeting box cuts is not covered: a box covering its
/// interior without cutting it would contain it whole. Flat
/// targets and flat covering boxes read exactly, as the closed
/// boxes they are.
fn box_covered(target: &[f64; 6], boxes: &[[f64; 6]]) -> bool {
    let contains = |b: &[f64; 6], t: &[f64; 6]| {
        (0..3).all(|axis| b[axis] <= t[axis] && t[axis + 3] <= b[axis + 3])
    };
    if boxes.iter().any(|b| contains(b, target)) {
        return true;
    }
    let intersects = |b: &[f64; 6], t: &[f64; 6]| {
        (0..3).all(|axis| b[axis] <= t[axis + 3] && t[axis] <= b[axis + 3])
    };
    // Only boxes meeting the target can cover or cut any piece
    // of it; the rest never enter the split scan.
    let near: Vec<&[f64; 6]> = boxes.iter().filter(|b| intersects(b, target)).collect();
    if near.is_empty() {
        return false;
    }
    // A large covering set -- a big box tiled by many small
    // ones, the complement of the sparse-diagonal case -- made
    // every split piece rescan every near box for its container
    // or cut plane: pieces on the order of the tile count, each
    // scanning all of them. Past a small threshold each piece
    // instead carries only the candidates meeting it, narrowed
    // from its parent's list at the split (a box covering or
    // cutting a piece meets the piece, and meeting the piece
    // implies meeting its parent, so narrowing drops no box a
    // verdict could read); the verdicts are the scan below's,
    // piece for piece. Small sets keep the allocation-free scan.
    if near.len() > 16 {
        let mut stack = vec![(*target, near)];
        while let Some((t, candidates)) = stack.pop() {
            let mut split = None;
            let mut contained = false;
            for b in &candidates {
                if contains(b, &t) {
                    contained = true;
                    break;
                }
                if split.is_none() {
                    // Every candidate meets `t` by construction,
                    // so no intersects re-check gates the cut.
                    for axis in 0..3 {
                        if let Some(&plane) = [b[axis], b[axis + 3]]
                            .iter()
                            .find(|&&plane| t[axis] < plane && plane < t[axis + 3])
                        {
                            split = Some((axis, plane));
                            break;
                        }
                    }
                }
            }
            if contained {
                continue;
            }
            let Some((axis, plane)) = split else {
                return false;
            };
            let mut lo = t;
            lo[axis + 3] = plane;
            let mut hi = t;
            hi[axis] = plane;
            for half in [lo, hi] {
                let narrowed: Vec<&[f64; 6]> = candidates
                    .iter()
                    .copied()
                    .filter(|b| intersects(b, &half))
                    .collect();
                if narrowed.is_empty() {
                    return false;
                }
                stack.push((half, narrowed));
            }
        }
        return true;
    }
    let mut stack = vec![*target];
    while let Some(t) = stack.pop() {
        let mut split = None;
        let mut contained = false;
        for b in &near {
            if contains(b, &t) {
                contained = true;
                break;
            }
            if split.is_none() && intersects(b, &t) {
                for axis in 0..3 {
                    if let Some(&plane) = [b[axis], b[axis + 3]]
                        .iter()
                        .find(|&&plane| t[axis] < plane && plane < t[axis + 3])
                    {
                        split = Some((axis, plane));
                        break;
                    }
                }
            }
        }
        if contained {
            continue;
        }
        let Some((axis, plane)) = split else {
            return false;
        };
        let mut lo = t;
        lo[axis + 3] = plane;
        let mut hi = t;
        hi[axis] = plane;
        stack.push(lo);
        stack.push(hi);
    }
    true
}

/// The canonical name-level override of a registry state, as a
/// shape: `None` for every block but the four. The state's
/// `facing_direction`/`facing` properties resolve through the
/// same known-facing rule the live pick uses, canonical
/// Bedrock property first, then its Java mirror, then any
/// facing the name spelling itself carries -- never a second
/// facing interpretation. The properties are read as values,
/// not formatted back into a state suffix and re-parsed: an
/// empty or otherwise unusable property value is "no facing
/// read" and falls through to the next spelling, exactly as
/// an unknown explicit facing does in the pick, instead of
/// making the whole suffix malformed and losing the override
/// (inside column included) whenever both properties ride
/// along; and a value carrying suffix syntax (`5,facing=2`)
/// cannot inject a second pair that outvotes the mirror. The
/// property keys read with the same spelling tolerance as the
/// suffix parser below (and the player collision seam's
/// `prop_key_eq`): surrounding space, a `minecraft:` namespace
/// prefix and ASCII case do not change the key, because decoded
/// Bedrock state arrives in all those spellings -- an exact-key
/// read here lost the hopper spout for a state carrying only
/// `Minecraft:Facing_Direction=5`, while the same cell spelled
/// as a name suffix kept it. A foreign-namespace key is a
/// different key and never reads. Within one key's spellings
/// the exact canonical key wins when usable; an unusable exact
/// value falls through to a usable variant, as it falls
/// through to the mirror. Variants that name different
/// directions contradict each other, so that key reads as no
/// facing and falls through the same way: taking the first
/// variant made the spout depend on the property map's
/// spelling sort order, while the same state spelled as a
/// name suffix (`Facing_Direction=2,FACING_DIRECTION=5`) is a
/// self-contradiction with no winner. Variants naming one
/// direction in its two spellings (`east`/`5`) still agree.
fn name_level_shape(state: &BlockState) -> io::Result<Option<VoxelShape>> {
    let Some((short, name_facing)) = override_identity(&state.name, None) else {
        return Ok(None);
    };
    let property_facing = |key: &str| {
        fn normalized<'a>(carried: &'a str) -> &'a str {
            let carried = carried.trim();
            match carried.get(..10) {
                Some(prefix) if prefix.eq_ignore_ascii_case("minecraft:") => {
                    carried[10..].trim()
                }
                _ => carried,
            }
        }
        // Exact canonical key first; then its spelling variants,
        // which answer only when every usable one names the same
        // direction (the Java name and the Bedrock int are one
        // direction, as in the suffix parser's duplicate check).
        // Contradictory variants are no facing read for this key,
        // never a winner picked by property order.
        if let Some(facing) = state
            .properties
            .get(key)
            .and_then(|value| known_facing(value))
        {
            return Some(facing);
        }
        let canonical = |value: &str| match known_facing(value) {
            Some("down" | "0") => Some("down"),
            Some("up" | "1") => Some("up"),
            Some("north" | "2") => Some("north"),
            Some("south" | "3") => Some("south"),
            Some("west" | "4") => Some("west"),
            Some("east" | "5") => Some("east"),
            _ => None,
        };
        let mut agreed = None;
        for (carried, value) in state.properties.iter() {
            if carried.as_str() == key
                || !normalized(carried.as_str()).eq_ignore_ascii_case(key)
            {
                continue;
            }
            let Some(direction) = canonical(value.as_str()) else {
                continue;
            };
            match agreed {
                None => agreed = Some(direction),
                Some(seen) if seen == direction => {}
                Some(_) => return None,
            }
        }
        agreed
    };
    let facing = property_facing("facing_direction")
        .or_else(|| property_facing("facing"))
        .or(name_facing);
    Ok(Some(name_level_shape_cached(short, facing)))
}

/// The name-level shape of an override identity, from the seven
/// distinct shapes the canonical table can name (cauldron,
/// `Shapes.block()`, hopper inside column, and its four spouts),
/// built once. Both bind scans (`declared`, `from_table`) call
/// [`name_level_shape`] for every registry state, and the four
/// override blocks carry many states apiece (cauldron fill,
/// composter level, scaffolding distance, hopper facing) that
/// share those seven shapes, so rebuilding the grid -- coordinate
/// sort/dedup, occupancy, greedy boxes -- per state was repeated
/// work no verdict read. Identity semantics are the rebuild's:
/// `fresh_identity` shares the prototype's storage under a
/// distinct identity, exactly as a separately built grid read,
/// while the block prototype answers its canonical clone, so
/// `is_block` still holds for composter/scaffolding.
fn name_level_shape_cached(short: &str, facing: Option<&str>) -> VoxelShape {
    static PROTOTYPES: std::sync::OnceLock<[VoxelShape; 7]> = std::sync::OnceLock::new();
    let prototypes = PROTOTYPES.get_or_init(|| {
        [
            ("cauldron", None),
            ("composter", None),
            ("hopper", None),
            ("hopper", Some("north")),
            ("hopper", Some("south")),
            ("hopper", Some("west")),
            ("hopper", Some("east")),
        ]
        .map(|(short, facing)| {
            shape_from_boxes(override_boxes(short, facing))
                .expect("canonical name-level boxes are a valid grid")
        })
    });
    let prototype = &prototypes[match short {
        "composter" | "scaffolding" => 1,
        "hopper" => match facing {
            Some("north" | "2") => 3,
            Some("south" | "3") => 4,
            Some("west" | "4") => 5,
            Some("east" | "5") => 6,
            _ => 2,
        },
        // The cauldron spellings; `override_identity` admits no
        // other short name.
        _ => 0,
    }];
    if prototype.is_block() {
        prototype.clone()
    } else {
        prototype.fresh_identity()
    }
}

/// The interaction shape's boxes of the block named `name` with `facing`, as
/// `[min x, min y, min z, max x, max y, max z]` within the block; none for any
/// other block. `facing` accepts the Java direction name (`"north"`, ...) and
/// the Bedrock `facing_direction` int as a string (`"2"` north, `"3"` south,
/// `"4"` west, `"5"` east; `"0"`/`"1"` down/up have no hopper spout).
/// `name` may also carry its state (`"minecraft:hopper[facing=east]"`,
/// `"hopper[facing_direction=5]"`): the state is spelling, not identity,
/// and supplies the hopper facing when `facing` carries no known
/// direction (a known explicit `facing` wins; the production
/// caller's empty string for "no facing read" must not suppress a
/// state-carried facing and lose the hopper spout), matching the
/// name harmonization above so a Bedrock-state caller needs no
/// translation. Surrounding whitespace and ASCII case in the
/// namespace, block name, state keys and direction values are
/// spelling too -- the contract the `climbing` and
/// `registry_fall_ray` name owners already read, so the same cell
/// cannot climb/fall-reset yet lose its pick override (or its
/// hopper spout) here, and a key repeated under a case variant
/// (`facing=east,FACING=west`) is the same self-contradiction as
/// the exact repeat, never a pair-order winner. A
/// non-`minecraft:` namespace is a different block
/// and never matches, and neither does a malformed or
/// self-contradictory state suffix (unterminated, trailing
/// garbage, a pair token carrying whitespace or a second `=`,
/// a key repeated with a different value -- a direction key
/// repeated in the Java-name and Bedrock-int spellings of one
/// direction is the same value, not a different one): spelling
/// harmonization must not invent an identity. When the state
/// carries both `facing_direction` and its Java mirror `facing`
/// and they disagree, the canonical Bedrock `facing_direction`
/// wins regardless of pair order.
#[cfg(test)]
fn boxes(name: &str, facing: Option<&str>) -> Vec<[f64; 6]> {
    name_override_boxes(name, facing).unwrap_or_default()
}

/// The canonical name-level override boxes by name, or `None`
/// when the name carries no override (any other block, a
/// foreign namespace, a malformed or self-contradictory state
/// suffix): the test form of the one table (`override_boxes`
/// over [`override_identity`]) the live pick and the registry
/// form both read.
#[cfg(test)]
fn name_override_boxes(name: &str, facing: Option<&str>) -> Option<Vec<[f64; 6]>> {
    let (short, facing) = override_identity(name, facing)?;
    Some(override_boxes(short, facing).to_vec())
}

/// A known direction spelling (Java name or Bedrock
/// `facing_direction` int), as its canonical static, in any
/// ASCII case with surrounding whitespace ignored; `None` for
/// an empty or unknown value, which every reader here treats
/// as "no facing read", never as a direction.
fn known_facing(value: &str) -> Option<&'static str> {
    let value = value.trim();
    // The spellings production carries are already canonical
    // lowercase/digits: one exact match answers them, instead
    // of scanning every known spelling with a case-insensitive
    // compare on every pick. A value with no ASCII uppercase
    // can only match a canonical spelling exactly (the known
    // spellings are ASCII lowercase/digits, and
    // `eq_ignore_ascii_case` folds nothing else), so a miss
    // there is final; only a value carrying ASCII uppercase
    // takes the case-insensitive scan, with the same verdict.
    match value {
        "down" => Some("down"),
        "up" => Some("up"),
        "north" => Some("north"),
        "south" => Some("south"),
        "west" => Some("west"),
        "east" => Some("east"),
        "0" => Some("0"),
        "1" => Some("1"),
        "2" => Some("2"),
        "3" => Some("3"),
        "4" => Some("4"),
        "5" => Some("5"),
        _ if !value.bytes().any(|byte| byte.is_ascii_uppercase()) => None,
        _ => [
            "down", "up", "north", "south", "west", "east", "0", "1", "2", "3", "4", "5",
        ]
        .into_iter()
        .find(|known| value.eq_ignore_ascii_case(known)),
    }
}

/// The canonical identity of an override block spelling: its
/// short name and resolved facing, or `None` when the spelling
/// carries no override (any other block, a foreign namespace, a
/// malformed or self-contradictory state suffix). This is the
/// one name parser both readers share: the registry form's
/// name-level merge (`name_level_shape`) and the production
/// pick, which resolves the identity to a state of the
/// canonical override registry.
fn override_identity(
    name: &str,
    facing: Option<&str>,
) -> Option<(&'static str, Option<&'static str>)> {
    let name = name.trim();
    let (base, rest) = match name.split_once('[') {
        Some((base, rest)) => (base, Some(rest)),
        None => (name, None),
    };
    // Resolve the block identity before parsing any state: the
    // overwhelming majority of picks land on a non-override block,
    // whose verdict is `None` whatever its state suffix carries --
    // well-formed, malformed, or self-contradictory alike -- so
    // tokenising that suffix, allocating its pair list, and running
    // the quadratic duplicate scan over it (a stateful stair or
    // fence spelling, say) was work no verdict ever read. An
    // override name still parses its whole suffix below and fails
    // closed on it exactly as before.
    // Bedrock `src/` uses short names; Java/Horizon the prefixed form.
    // Bedrock has one `cauldron` block (liquid/fill are states), the
    // `*_cauldron` spellings are the Java split kept for Horizon data.
    // A foreign namespace is a different block and matches nothing;
    // the `minecraft:` namespace and the short name read in any
    // ASCII case, answering the canonical spelling.
    let base = base.trim();
    let short = match base.split_once(':') {
        Some((namespace, short)) if namespace.trim().eq_ignore_ascii_case("minecraft") => {
            short.trim()
        }
        Some(_) => return None,
        None => base,
    };
    // Same exact-first rule as `known_facing`: production names
    // are canonical lowercase, so one exact match answers both
    // the override blocks and the overwhelmingly common
    // non-override pick, instead of seven case-insensitive
    // compares per pick. A short name with no ASCII uppercase
    // can only match a canonical name exactly, so its miss is
    // final; only an uppercase-carrying spelling scans.
    let short = match short {
        "cauldron" => "cauldron",
        "water_cauldron" => "water_cauldron",
        "lava_cauldron" => "lava_cauldron",
        "powder_snow_cauldron" => "powder_snow_cauldron",
        "composter" => "composter",
        "scaffolding" => "scaffolding",
        "hopper" => "hopper",
        _ if !short.bytes().any(|byte| byte.is_ascii_uppercase()) => return None,
        _ => [
            "cauldron",
            "water_cauldron",
            "lava_cauldron",
            "powder_snow_cauldron",
            "composter",
            "scaffolding",
            "hopper",
        ]
        .into_iter()
        .find(|known| short.eq_ignore_ascii_case(known))?,
    };
    let state = match rest {
        Some(rest) => {
            // A state suffix is spelling only when it is a whole,
            // well-formed `[...]` at the end of the name: an
            // unterminated suffix or garbage after the bracket is
            // not a spelling of this block, so it claims no shape
            // (the foreign-namespace rule above, applied to syntax).
            let state = rest.strip_suffix(']')?;
            if state.contains('[') || state.contains(']') {
                return None;
            }
            Some(state)
        }
        None => None,
    };
    // Only the known direction spellings count, as statics, whether
    // lifted out of the state or passed explicitly: an empty or
    // unknown explicit facing is "no facing read", not a direction,
    // so it falls back to the state instead of suppressing it. A
    // known no-spout direction (`down`/`up`/`0`/`1`) still wins.
    // The direction a known facing spelling names: the Java name
    // and the Bedrock `facing_direction` int are two spellings of
    // one direction everywhere this owner reads them (explicit,
    // state, mirror), so the duplicate check below must read them
    // as one value too -- `facing=east,facing=5` previously lost
    // the whole override, inside column included, as a
    // self-contradiction, while `facing=east,FACING=EAST` was
    // redundant. Only the direction keys canonicalize this way;
    // any other key's values still compare as spellings.
    let canonical_direction = |value: &str| match known_facing(value) {
        Some("down" | "0") => Some("down"),
        Some("up" | "1") => Some("up"),
        Some("north" | "2") => Some("north"),
        Some("south" | "3") => Some("south"),
        Some("west" | "4") => Some("west"),
        Some("east" | "5") => Some("east"),
        _ => None,
    };
    let same_value = |key: &str, seen: &str, value: &str| {
        seen.eq_ignore_ascii_case(value)
            || ((key.eq_ignore_ascii_case("facing")
                || key.eq_ignore_ascii_case("facing_direction"))
                && canonical_direction(seen).is_some()
                && canonical_direction(seen) == canonical_direction(value))
    };
    // Parse the state pairs once, failing closed on a pair that is
    // not `key=value` or a key repeated with a different value: a
    // self-contradictory state has no canonical winner, and taking
    // the first spelling made the hopper spout depend on pair
    // order. A key repeated with the same value is redundant, not
    // contradictory. A `minecraft:`-prefixed key is the same key as
    // its bare form for this check and for the facing lookup, in
    // any ASCII case, as is the key itself.
    // A real block state carries a handful of pairs, so the list
    // lives inline and the pick allocates nothing for it; only a
    // suffix past the inline capacity spills to a `Vec`, with the
    // duplicate and facing reads below spanning both parts.
    let mut pairs: [Option<(&str, &str)>; 8] = [None; 8];
    let mut pair_count = 0usize;
    let mut spill: Vec<(&str, &str)> = Vec::new();
    if let Some(state) = state.filter(|state| !state.trim().is_empty()) {
        for pair in state.split(',') {
            let Some((key, value)) = pair.split_once('=') else {
                return None;
            };
            let key = key.trim();
            // A `minecraft:`-prefixed key is the same key in any
            // ASCII case (`Minecraft:Facing`); any other namespace
            // stays part of the key, a different key entirely.
            let key = match key.get(..10) {
                Some(prefix) if prefix.eq_ignore_ascii_case("minecraft:") => {
                    key[10..].trim()
                }
                _ => key,
            };
            let value = value.trim();
            // A pair is one `key=value` token in both the Java and
            // Bedrock spellings: whitespace inside a token or a
            // second `=` in the value is malformed syntax, not an
            // unknown state -- `hopper[facing=east,enabled=true=junk]`
            // previously still identified the hopper and kept its
            // spout. Namespaced keys/values, signed and decimal
            // numbers stay legal tokens.
            let token = |s: &str| {
                !s.is_empty()
                    && s.chars().all(|c| {
                        c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '.' | ':')
                    })
            };
            if !token(key) || !token(value) {
                return None;
            }
            let seen_value = pairs[..pair_count.min(pairs.len())]
                .iter()
                .flatten()
                .chain(&spill)
                .find(|(seen, _)| seen.eq_ignore_ascii_case(key))
                .map(|(_, seen_value)| *seen_value);
            match seen_value {
                Some(seen_value) if !same_value(key, seen_value, value) => {
                    return None;
                }
                Some(_) => {}
                None => {
                    if pair_count < pairs.len() {
                        pairs[pair_count] = Some((key, value));
                    } else {
                        spill.push((key, value));
                    }
                    pair_count += 1;
                }
            }
        }
    }
    // `facing_direction` is the canonical Bedrock state and
    // `facing` its Java mirror: when both ride along and disagree
    // the mirror is stale (the `climbing` ladder rule), so a known
    // `facing_direction` decides regardless of pair order; the
    // mirror answers only when it is missing or unusable.
    let state_value = |key: &str| {
        pairs[..pair_count.min(pairs.len())]
            .iter()
            .flatten()
            .chain(&spill)
            .find(|(seen, _)| seen.eq_ignore_ascii_case(key))
            .map(|(_, value)| *value)
    };
    let state_facing = state_value("facing_direction")
        .and_then(known_facing)
        .or_else(|| state_value("facing").and_then(known_facing));
    let facing = facing.and_then(known_facing).or(state_facing);
    Some((short, facing))
}

/// The canonical interaction boxes of an override identity
/// ([`override_identity`]'s short name + resolved facing): the
/// single copy of the four overrides, read by the registry
/// form's name-level merge so a bound table and the production
/// pick cannot disagree. The table is static -- every bound is
/// an exact sixteenth, written as its exact binary fraction --
/// so reading it allocates nothing; it previously built and
/// scaled a fresh `Vec` for every override state a bind scan
/// merged.
fn override_boxes(short: &str, facing: Option<&str>) -> &'static [[f64; 6]] {
    // `AbstractCauldronBlock.SHAPE_INSIDE`: `Block.column(12, 4, 16)`,
    // i.e. [2, 4, 2, 14, 16, 14] sixteenths.
    static CAULDRON: [[f64; 6]; 1] = [[0.125, 0.25, 0.125, 0.875, 1.0, 0.875]];
    // `Shapes.block()`.
    static BLOCK: [[f64; 6]; 1] = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
    // Hopper `inside` is `Block.column(12, 11, 16)` ([2, 11, 2, 14,
    // 16, 14] sixteenths); a hopper pointing sideways adds its
    // spout, `Block.boxZ(4, 8, 10, 0, 4)` turned to face.
    // Bedrock `facing_direction`: 2=N, 3=S, 4=W, 5=E (0/1 = down/up).
    static HOPPER: [[f64; 6]; 1] = [[0.125, 0.6875, 0.125, 0.875, 1.0, 0.875]];
    static HOPPER_NORTH: [[f64; 6]; 2] = [
        [0.125, 0.6875, 0.125, 0.875, 1.0, 0.875],
        [0.375, 0.375, 0.0, 0.625, 0.625, 0.25],
    ];
    static HOPPER_SOUTH: [[f64; 6]; 2] = [
        [0.125, 0.6875, 0.125, 0.875, 1.0, 0.875],
        [0.375, 0.375, 0.75, 0.625, 0.625, 1.0],
    ];
    static HOPPER_WEST: [[f64; 6]; 2] = [
        [0.125, 0.6875, 0.125, 0.875, 1.0, 0.875],
        [0.0, 0.375, 0.375, 0.25, 0.625, 0.625],
    ];
    static HOPPER_EAST: [[f64; 6]; 2] = [
        [0.125, 0.6875, 0.125, 0.875, 1.0, 0.875],
        [0.75, 0.375, 0.375, 1.0, 0.625, 0.625],
    ];
    match short {
        "cauldron" | "water_cauldron" | "lava_cauldron" | "powder_snow_cauldron" => &CAULDRON,
        "composter" | "scaffolding" => &BLOCK,
        "hopper" => match facing {
            Some("north" | "2") => &HOPPER_NORTH,
            Some("south" | "3") => &HOPPER_SOUTH,
            Some("west" | "4") => &HOPPER_WEST,
            Some("east" | "5") => &HOPPER_EAST,
            _ => &HOPPER,
        },
        // `override_identity` admits no other short name; an
        // unknown one claims no shape rather than inventing one.
        _ => &[],
    }
}

/// The nearest entry of the ray `origin + dir * t` (`t` up to `reach`) into one
/// of `boxes` (world coordinates): its `t` and the normal of the face it
/// enters through. This is Horizon's `VoxelShape::clip` over the box union,
/// delegated to its single owner `horizon_core::geometry::VoxelShape::clip_boxes`
/// (degenerate-segment miss, nudged-point inside hit with the face opposite
/// `Direction::approximate_nearest(delta)`, `Aabb::clip_direction` plane
/// entries) rather than a second hand-rolled copy of that clip here; the
/// world boxes are passed as the local boxes of block origin, which the
/// clip only translates by. Non-finite or inverted boxes and a
/// non-finite/non-positive reach fail closed, as before. The
/// inside face is derived from the delta, as in Horizon, not from
/// the client's outline face, so no outline face is taken. The
/// row form is the tests' entry; production clips shape boxes
/// through [`entry_aabbs`] directly.
#[cfg(test)]
fn entry(
    origin: [f64; 3],
    dir: [f64; 3],
    boxes: &[[f64; 6]],
    reach: f64,
) -> Option<(f64, [i32; 3])> {
    // `Aabb::new` would swap an inverted box into a hittable one and
    // NaN bounds must never fall through into a hit: drop both, keep
    // degenerate (flat) boxes, which Horizon can still enter. The
    // filter/conversion stays lazy -- collecting it allocated a
    // `Vec<Aabb>` per clip for boxes `clip_boxes` only iterates
    // (it clones the iterator for its inside test, then reads the
    // original), so the production pick now allocates nothing here.
    entry_aabbs(
        origin,
        dir,
        boxes
            .iter()
            .filter(|b| {
                b.iter().all(|v| v.is_finite()) && (0..3).all(|a| b[a] <= b[a + 3])
            })
            .map(|b| {
                Aabb::new(
                    Vec3::new(b[0], b[1], b[2]),
                    Vec3::new(b[3], b[4], b[5]),
                )
            }),
        reach,
    )
}

/// The clip entry over already-built world boxes, the form the
/// production pick reaches: its local shape boxes are translated
/// lazily into this iterator, so no world-box `Vec` is built
/// either. Callers filter non-finite/inverted boxes before any
/// `Aabb::new`/`move_by` could swap one into a hittable box.
fn entry_aabbs<I>(
    origin: [f64; 3],
    dir: [f64; 3],
    boxes: I,
    reach: f64,
) -> Option<(f64, [i32; 3])>
where
    I: Iterator<Item = Aabb> + Clone,
{
    if !reach.is_finite()
        || !(reach > 0.0)
        || !origin.iter().chain(&dir).all(|v| v.is_finite())
    {
        return None;
    }
    let start = Vec3::new(origin[0], origin[1], origin[2]);
    let delta = Vec3::new(dir[0] * reach, dir[1] * reach, dir[2] * reach);
    // A finite but huge `dir`/`reach` pair overflows the segment end
    // to infinity; Horizon's clip never sees a non-finite segment.
    if !delta.components().iter().all(|v| v.is_finite())
        || !start
            .add_vector(delta)
            .components()
            .iter()
            .all(|v| v.is_finite())
    {
        return None;
    }
    let hit = VoxelShape::clip_boxes(
        boxes,
        start,
        start.add_vector(delta),
        horizon_core::position::BlockPos::new(0, 0, 0),
    )?;
    // Recover `t` in `dir` units: the inside hit sits at
    // `0.001 * reach`; a plane entry's location is
    // `origin + delta * best`, read back on the dominant axis.
    let t = if hit.inside {
        0.001 * reach
    } else {
        let loc = hit.location.components();
        let d = delta.components();
        let a = (0..3).max_by(|&i, &j| d[i].abs().total_cmp(&d[j].abs()))?;
        (loc[a] - origin[a]) / d[a] * reach
    };
    Some((t, hit.direction.normal()))
}

/// Horizon's `clipWithInteractionOverride` for a Bedrock client pick:
/// the client already ray-cast the outline and sent its hit `face`
/// (Bedrock order 0 down, 1 up, 2 north, 3 south, 4 west, 5 east) and
/// the relative `click` point inside `block`. Replay the eye ray
/// (`eye`, `dir`, not assumed unit) against this block's interaction
/// boxes; when the interaction entry location is strictly closer to
/// the eye than the outline hit point -- Horizon's
/// `distanceToSqr(start)` comparison, not the hit's projection onto
/// the ray, which differs when the client's click point sits off the
/// replayed ray -- return the interaction entry face in the same
/// Bedrock order (the outline point is kept, only the face changes,
/// exactly as Horizon). `None` keeps the client face: no interaction
/// shape, a malformed click/face/ray, or no closer entry.
pub fn override_face(
    name: &str,
    facing: Option<&str>,
    block: [i32; 3],
    eye: [f64; 3],
    dir: [f64; 3],
    click: [f64; 3],
    face: i64,
) -> Option<i64> {
    // The production registry caller: resolve the spelling to a
    // canonical override state and let the registry-bound table
    // answer. No identity (any other block, foreign namespace,
    // malformed state) is Horizon's interaction-equals-outline
    // verdict: the client face stands.
    let (short, facing) = override_identity(name, facing)?;
    production_shapes()
        .override_face(production_state(short, facing), block, eye, dir, click, face)
        .ok()
        .flatten()
}

/// The state of the canonical override registry for an override
/// identity. Ids are the construction order in
/// [`production_shapes`]: cauldron spellings, composter,
/// scaffolding, then the hopper's `facing_direction` 0..=5. A
/// hopper with no resolved facing reads the down state, whose
/// shape is the inside column alone -- the same boxes an
/// unresolved facing claimed before this routing.
fn production_state(short: &str, facing: Option<&str>) -> BlockStateId {
    BlockStateId(match short {
        "cauldron" => 0,
        "water_cauldron" => 1,
        "lava_cauldron" => 2,
        "powder_snow_cauldron" => 3,
        "composter" => 4,
        "scaffolding" => 5,
        // Bedrock `facing_direction`: 2=N, 3=S, 4=W, 5=E (0/1 = down/up);
        // the Java direction names name the same states.
        _ => match facing {
            Some("up" | "1") => 7,
            Some("north" | "2") => 8,
            Some("south" | "3") => 9,
            Some("west" | "4") => 10,
            Some("east" | "5") => 11,
            _ => 6,
        },
    })
}

/// The production [`InteractionShapes`] table, built and bound
/// once: the canonical override registry (see the module header
/// for why these twelve states are the complete pick registry)
/// bound through the owned declared form with no declared rows,
/// so its shapes are the canonical name-level merge and its
/// declared coverage stays zero. Construction is over static
/// data in this file; a failure is a programming error the tests
/// pin, never a runtime data condition, so it fails loudly at
/// first pick instead of silently keeping the client face.
fn production_shapes() -> &'static InteractionShapes<'static> {
    static SHAPES: std::sync::OnceLock<InteractionShapes<'static>> =
        std::sync::OnceLock::new();
    SHAPES.get_or_init(|| {
        let state = |name: &str, facing: Option<&str>| match facing {
            Some(facing) => Tag::compound([
                ("id", Tag::String(name.into())),
                (
                    "properties",
                    Tag::compound([("facing_direction", Tag::String(facing.into()))]),
                ),
            ]),
            None => Tag::String(name.into()),
        };
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(vec![
                        state("minecraft:cauldron", None),
                        state("minecraft:water_cauldron", None),
                        state("minecraft:lava_cauldron", None),
                        state("minecraft:powder_snow_cauldron", None),
                        state("minecraft:composter", None),
                        state("minecraft:scaffolding", None),
                        state("minecraft:hopper", Some("0")),
                        state("minecraft:hopper", Some("1")),
                        state("minecraft:hopper", Some("2")),
                        state("minecraft:hopper", Some("3")),
                        state("minecraft:hopper", Some("4")),
                        state("minecraft:hopper", Some("5")),
                    ]),
                ),
                (
                    "defaults",
                    Tag::compound([
                        ("minecraft:cauldron", Tag::Int(0)),
                        ("minecraft:water_cauldron", Tag::Int(1)),
                        ("minecraft:lava_cauldron", Tag::Int(2)),
                        ("minecraft:powder_snow_cauldron", Tag::Int(3)),
                        ("minecraft:composter", Tag::Int(4)),
                        ("minecraft:scaffolding", Tag::Int(5)),
                        ("minecraft:hopper", Tag::Int(6)),
                    ]),
                ),
            ]))
            .expect("canonical override registry is static data"),
        ));
        DeclaredInteractionShapes::empty()
            .bind(registry)
            .expect("canonical override registry binds its name-level shapes")
    })
}

/// The one `clipWithInteractionOverride` core: the production
/// entry ([`override_face`]) reaches it through the
/// registry-bound [`InteractionShapes::override_face`], so the
/// local interaction `boxes` always come from the bound table's
/// unified shape, never a second name-level clip.
fn override_face_boxes(
    local: &[Aabb],
    block: [i32; 3],
    eye: [f64; 3],
    dir: [f64; 3],
    click: [f64; 3],
    face: i64,
) -> Option<i64> {
    const FACE_NORMALS: [[i32; 3]; 6] = [
        [0, -1, 0],
        [0, 1, 0],
        [0, 0, -1],
        [0, 0, 1],
        [-1, 0, 0],
        [1, 0, 0],
    ];
    FACE_NORMALS.get(usize::try_from(face).ok()?)?;
    if !click.iter().all(|v| v.is_finite() && (-0.5..=1.5).contains(v)) {
        return None;
    }
    if local.is_empty() {
        return None;
    }
    if !eye.iter().chain(&dir).all(|v| v.is_finite()) {
        return None;
    }
    // Normalize through the largest component first: squaring a
    // finite-but-huge look vector overflows to infinity (and a
    // subnormal-scale one underflows to zero), which used to drop
    // the override for a perfectly good direction. After this the
    // ray parameter `t` is plain distance from the eye.
    let scale = dir.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if !(scale > 0.0) || !scale.is_finite() {
        return None;
    }
    let scaled = [dir[0] / scale, dir[1] / scale, dir[2] / scale];
    let scaled_len = scaled.iter().map(|v| v * v).sum::<f64>().sqrt();
    let dir = [
        scaled[0] / scaled_len,
        scaled[1] / scaled_len,
        scaled[2] / scaled_len,
    ];
    // Horizon compares squared distances from the eye, so the
    // interaction entry location must lie strictly within the
    // outline hit's Euclidean distance. The clip itself runs over
    // the whole pick segment (eye to eye + look * reach), NOT a
    // segment truncated at the outline hit: `VoxelShape::clip`'s
    // degenerate-segment check and its `0.001 * delta` inside nudge
    // both scale with the segment, so truncating changed the entry
    // face for an eye within a nudge of the interaction shape (a
    // plane entry where Horizon reports the inside hit) and dropped
    // the override entirely for a very close outline hit. The
    // Bedrock caller carries no reach, so the segment is at least
    // the vanilla block interaction range (4.5) and extends to the
    // outline hit when that is farther (longer-reach picks); the
    // strict distance comparison below then decides, exactly as
    // Horizon's `distanceToSqr(start)` check does.
    let hit = [
        block[0] as f64 + click[0],
        block[1] as f64 + click[1],
        block[2] as f64 + click[2],
    ];
    let outline_dist = (0..3)
        .map(|a| (hit[a] - eye[a]) * (hit[a] - eye[a]))
        .sum::<f64>()
        .sqrt();
    if !(outline_dist > 0.0) || !outline_dist.is_finite() {
        return None;
    }
    let segment_t = outline_dist.max(4.5);
    // Translate lazily into the clip instead of collecting a
    // world-box `Vec` per pick. The fail-closed filter runs
    // before `move_by` (whose `Aabb::new` would swap an inverted
    // box into a hittable one), exactly as the old row form's
    // filter in `entry` did; flat boxes stay hittable.
    let offset = Vec3::new(block[0] as f64, block[1] as f64, block[2] as f64);
    let world = local
        .iter()
        .copied()
        .filter(|b| {
            let (min, max) = (b.min_position().components(), b.max_position().components());
            min.iter().chain(&max).all(|v| v.is_finite())
                && (0..3).all(|a| min[a] <= max[a])
        })
        .map(move |b| b.move_by(offset));
    let (t, normal) = entry_aabbs(eye, dir, world, segment_t)?;
    // `t` is the entry location's distance from the eye (unit
    // direction; a plane entry lies on the ray, the inside hit
    // sits at `0.001 * segment`). Strictly closer only: an entry
    // exactly at the outline distance keeps the client face.
    if !(t < outline_dist) {
        return None;
    }
    FACE_NORMALS
        .iter()
        .position(|n| *n == normal)
        .map(|f| f as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The report: standing at eyes [0.5, 101.27, 0.5], a ray pitched 7 degrees down crosses the
    /// cauldron at [0, 100, 2] at the height of its rim, inside the inside shape's top plane:
    /// the inside shape is entered through its top face.
    #[test]
    fn a_ray_over_a_cauldron_enters_its_inside_through_the_top() {
        let boxes: Vec<[f64; 6]> = boxes("minecraft:cauldron", None)
            .iter()
            .map(|b| {
                [
                    b[0],
                    b[1] + 100.0,
                    b[2] + 2.0,
                    b[3],
                    b[4] + 100.0,
                    b[5] + 2.0,
                ]
            })
            .collect();
        let pitch = 7.0f64.to_radians();
        let dir = [0.0, -pitch.sin(), pitch.cos()];
        let (_, normal) = entry([0.5, 101.27, 0.5], dir, &boxes, 5.0).unwrap();
        assert_eq!(normal, [0, 1, 0]);
    }

    #[test]
    fn only_the_four_blocks_have_one() {
        assert!(boxes("minecraft:stone", None).is_empty());
        assert_eq!(
            boxes("minecraft:composter", None),
            [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
        );
        assert_eq!(boxes("minecraft:hopper", Some("down")).len(), 1);
        // A hopper pointing east: the spout on its east side.
        assert_eq!(boxes("minecraft:hopper", Some("east")).len(), 2);
        // Bedrock short name + `facing_direction` int string: same boxes.
        assert_eq!(boxes("hopper", Some("5")), boxes("minecraft:hopper", Some("east")));
        assert_eq!(boxes("hopper", Some("2")), boxes("minecraft:hopper", Some("north")));
        assert_eq!(boxes("hopper", Some("0")).len(), 1);
        assert_eq!(boxes("composter", None), boxes("minecraft:composter", None));
        // State-carrying spellings read by identity, and the state
        // supplies the hopper facing when none is passed; an
        // explicit facing wins over the state. A foreign namespace
        // is a different block, state or not.
        assert_eq!(
            boxes("minecraft:hopper[facing=east,enabled=true]", None),
            boxes("minecraft:hopper", Some("east"))
        );
        assert_eq!(
            boxes("hopper[facing_direction=2]", None),
            boxes("minecraft:hopper", Some("north"))
        );
        assert_eq!(
            boxes("minecraft:hopper[facing=east]", Some("west")),
            boxes("minecraft:hopper", Some("west"))
        );
        // The production caller's empty "no facing read" (and any
        // unknown spelling) must not suppress the state-carried
        // facing and lose the spout; a known no-spout explicit
        // direction still wins over the state.
        assert_eq!(
            boxes("hopper[facing_direction=5]", Some("")),
            boxes("minecraft:hopper", Some("east"))
        );
        assert_eq!(
            boxes("hopper[facing_direction=5]", Some("sideways")),
            boxes("minecraft:hopper", Some("east"))
        );
        assert_eq!(boxes("hopper[facing_direction=5]", Some("0")).len(), 1);
        assert_eq!(
            boxes("minecraft:cauldron[fill_level=3]", None),
            boxes("minecraft:cauldron", None)
        );
        assert!(boxes("example:hopper[facing=east]", None).is_empty());
    }

    #[test]
    fn a_malformed_or_contradictory_state_claims_no_shape() {
        // Unterminated / trailing garbage / nested brackets: not a
        // spelling of the block, so no interaction shape at all --
        // previously each of these still identified the block (and
        // the unterminated hopper kept its spout).
        for name in [
            "minecraft:cauldron[fill_level=3",
            "minecraft:cauldron[",
            "composter[level=1]junk",
            "hopper[facing=east]]",
            "hopper[[facing=east]]",
            "hopper[facing=east,]",
            "hopper[facing]",
            "hopper[facing=]",
            "hopper[=east]",
            // A token carrying whitespace or a second `=` is
            // malformed syntax, not an unknown state: the first
            // previously kept the east spout, the rest still
            // identified the block.
            "hopper[facing=east,enabled=true=junk]",
            "hopper[facing=east junk]",
            "hopper[facing direction=east]",
            "cauldron[fill_level=3 junk]",
        ] {
            assert!(boxes(name, None).is_empty(), "{name}");
        }
        // A key repeated with a different value contradicts itself;
        // pair order must not pick the spout direction.
        assert!(boxes("hopper[facing=east,facing=west]", None).is_empty());
        assert!(boxes("hopper[facing=west,facing=east]", None).is_empty());
        assert!(
            boxes("hopper[facing_direction=5,minecraft:facing_direction=2]", None).is_empty()
        );
        // The same key repeated with the same value is redundant.
        assert_eq!(
            boxes("hopper[facing=east,facing=east]", None),
            boxes("minecraft:hopper", Some("east"))
        );
        // A direction key repeated in this owner's two spellings
        // of one direction (Java name, Bedrock int) is that same
        // redundant repeat, in either order and under either key:
        // east/5 previously read as a self-contradiction and lost
        // the whole override, inside column included, while
        // east/EAST was redundant. Different directions in mixed
        // spelling still contradict, and only direction keys
        // canonicalize -- a numeric state repeated in another
        // spelling is still a different value.
        for name in [
            "hopper[facing=east,facing=5]",
            "hopper[facing=5,facing=EAST]",
            "hopper[facing_direction=5,facing_direction=east]",
            "hopper[Minecraft:Facing=east,facing=5]",
        ] {
            assert_eq!(
                boxes(name, None),
                boxes("minecraft:hopper", Some("east")),
                "{name}"
            );
        }
        assert_eq!(boxes("hopper[facing=down,facing=0]", None).len(), 1);
        for name in [
            "hopper[facing=east,facing=4]",
            "hopper[facing=4,facing=east]",
            "hopper[facing_direction=west,facing_direction=5]",
            "cauldron[fill_level=3,fill_level=03]",
        ] {
            assert!(boxes(name, None).is_empty(), "{name}");
        }
        // Output effect through the production pick: the east
        // spout entry overrides to face 5, as the exact spelling
        // does, instead of keeping the client face.
        assert_eq!(
            override_face(
                "hopper[facing=east,facing=5]",
                None,
                [0, 0, 0],
                [1.5, 0.5, 0.5],
                [-1.0, 0.0, 0.0],
                [0.5, 0.0, 0.5],
                0,
            ),
            Some(5)
        );
        // An empty state list is the bare block.
        assert_eq!(boxes("cauldron[]", None), boxes("minecraft:cauldron", None));
        // A signed-number state value is a legal token (the token
        // rule above), not malformed syntax: it must not cost the
        // block its shape.
        assert_eq!(
            boxes("cauldron[fill_level=+3]", None),
            boxes("minecraft:cauldron", None)
        );
        // Both facing spellings riding along: the canonical Bedrock
        // `facing_direction` beats the stale Java `facing` mirror in
        // either pair order; an unusable canonical value falls back
        // to the mirror.
        for name in [
            "hopper[facing_direction=2,facing=east]",
            "hopper[facing=east,facing_direction=2]",
        ] {
            assert_eq!(
                boxes(name, None),
                boxes("minecraft:hopper", Some("north")),
                "{name}"
            );
        }
        assert_eq!(
            boxes("hopper[facing_direction=sideways,facing=east]", None),
            boxes("minecraft:hopper", Some("east"))
        );
        // A known explicit facing still wins over both spellings.
        assert_eq!(
            boxes("hopper[facing_direction=2,facing=east]", Some("west")),
            boxes("minecraft:hopper", Some("west"))
        );
    }

    #[test]
    fn case_and_whitespace_spellings_read_like_the_other_name_owners() {
        // The `climbing`/`registry_fall_ray` name owners read
        // `Minecraft:Ladder` / ` minecraft:ladder ` as the vanilla
        // block; this owner read every case/whitespace variant as
        // no override at all, and `facing=EAST` / an explicit
        // `"East"` as no facing, losing the hopper spout.
        let east = boxes("minecraft:hopper", Some("east"));
        assert_eq!(boxes(" Minecraft:Hopper[facing_direction=5] ", None), east);
        assert_eq!(boxes("HOPPER", Some("East")), east);
        assert_eq!(boxes("hopper", Some(" EAST ")), east);
        assert_eq!(boxes("hopper[FACING=EAST]", None), east);
        assert_eq!(boxes(" MINECRAFT:Cauldron ", None), boxes("cauldron", None));
        // The canonical Bedrock key wins over its Java mirror in
        // any case spelling, exactly as in the exact spelling.
        assert_eq!(
            boxes("hopper[Minecraft:Facing_Direction=2,facing=east]", None),
            boxes("minecraft:hopper", Some("north"))
        );
        // A key repeated under a case variant with the same value
        // is redundant; with a different value it is the same
        // self-contradiction as the exact repeat -- before, the
        // variant was silently ignored and pair order (or the
        // exact-spelled pair) picked the spout.
        assert_eq!(boxes("hopper[facing=east,FACING=EAST]", None), east);
        for name in [
            "hopper[facing=east,FACING=west]",
            "hopper[FACING=west,facing=east]",
            "hopper[Minecraft:facing_direction=2,facing_direction=5]",
            "hopper[facing_direction=5,MINECRAFT:FACING_DIRECTION=2]",
        ] {
            assert!(boxes(name, None).is_empty(), "{name}");
        }
        // Case leniency never extends to a foreign namespace.
        assert!(boxes("Addon:Hopper[facing=east]", None).is_empty());
        assert!(boxes("MINECRAFT:stone", None).is_empty());
        // Output effect through the production pick: the same
        // east-spout entry the exact spelling overrides to face 5.
        assert_eq!(
            override_face(
                " Minecraft:Hopper ",
                Some("5"),
                [0, 0, 0],
                [1.5, 0.5, 0.5],
                [-1.0, 0.0, 0.0],
                [0.5, 0.0, 0.5],
                0,
            ),
            Some(5)
        );
    }

    #[test]
    fn exact_canonical_spellings_answer_without_the_case_scan() {
        // The exact-first fast path in `known_facing` and the
        // short-name lookup must give the case-insensitive
        // scan's verdict for every spelling class: each
        // canonical facing/name answers itself, an uppercase
        // variant still folds to the canonical spelling through
        // the scan, and an unknown spelling -- lowercase (the
        // fast path's final miss), mixed-case (the scan's miss),
        // empty, or non-ASCII -- claims nothing.
        for known in [
            "down", "up", "north", "south", "west", "east", "0", "1", "2", "3", "4", "5",
        ] {
            assert_eq!(known_facing(known), Some(known), "{known}");
            assert_eq!(
                known_facing(&known.to_ascii_uppercase()),
                Some(known),
                "{known} uppercase"
            );
        }
        for unknown in ["sideways", "Sideways", "", "  ", "east1", "eäst", "ＥＡＳＴ"] {
            assert_eq!(known_facing(unknown), None, "{unknown:?}");
        }
        for short in [
            "cauldron",
            "water_cauldron",
            "lava_cauldron",
            "powder_snow_cauldron",
            "composter",
            "scaffolding",
            "hopper",
        ] {
            assert_eq!(
                override_identity(short, None).map(|(name, _)| name),
                Some(short),
                "{short}"
            );
            assert_eq!(
                override_identity(&short.to_ascii_uppercase(), None).map(|(name, _)| name),
                Some(short),
                "{short} uppercase"
            );
            assert_eq!(
                boxes(short, None),
                boxes(&short.to_ascii_uppercase(), None),
                "{short} boxes"
            );
        }
        for unknown in ["stone", "Stone", "hoppers", "Hoppers", "", "höpper"] {
            assert_eq!(override_identity(unknown, Some("east")), None, "{unknown:?}");
            assert!(boxes(unknown, Some("east")).is_empty(), "{unknown:?}");
        }
        // Output effect through the production pick, both
        // routes: the canonical lowercase spelling and its
        // uppercase variant enter the east spout and override
        // to face 5; an unknown lowercase name keeps the
        // client face.
        for name in ["hopper", "HOPPER"] {
            assert_eq!(
                override_face(
                    name,
                    Some("east"),
                    [0, 0, 0],
                    [1.5, 0.5, 0.5],
                    [-1.0, 0.0, 0.0],
                    [0.5, 0.0, 0.5],
                    0,
                ),
                Some(5),
                "{name}"
            );
        }
        assert_eq!(
            override_face(
                "stone",
                Some("east"),
                [0, 0, 0],
                [1.5, 0.5, 0.5],
                [-1.0, 0.0, 0.0],
                [0.5, 0.0, 0.5],
                0,
            ),
            None
        );
    }

    #[test]
    fn a_degenerate_or_leaving_ray_enters_nothing() {
        let unit = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
        // Zero direction from inside the box: no entry.
        assert_eq!(entry([0.5, 0.5, 0.5], [0.0; 3], &unit, 5.0), None);
        // On the exit face, moving away: no entry.
        assert_eq!(
            entry([1.0, 0.5, 0.5], [1.0, 0.0, 0.0], &unit, 5.0),
            None
        );
        // Tangent to the top far edge (point (1, 1, 0.5)): Horizon's
        // `clip_direction` accepts it -- at the top plane the other
        // coordinate is exactly at the slab edge, inside the
        // epsilon-expanded bound -- entering through the top face.
        assert_eq!(
            entry([-1.0, 2.0, 0.5], [1.0, -0.5, 0.0], &unit, 5.0),
            Some((2.0, [0, 1, 0]))
        );
        // NaN box / non-positive reach: no entry, never a fall-through hit.
        let nan = [[f64::NAN, 0.0, 0.0, 1.0, 1.0, 1.0]];
        assert_eq!(entry([0.5, 0.5, 0.5], [0.0, -1.0, 0.0], &nan, 5.0), None);
        // An inverted box fails closed too: the core `Aabb::new`
        // would swap it into the unit cube and report a hit.
        let inverted = [[1.0, 1.0, 1.0, 0.0, 0.0, 0.0]];
        assert_eq!(
            entry([0.5, 2.0, 0.5], [0.0, -1.0, 0.0], &inverted, 5.0),
            None
        );
        assert_eq!(entry([0.5, 2.0, 0.5], [0.0, -1.0, 0.0], &unit, 0.0), None);
        // Starting inside is Horizon's `VoxelShape::clip` inside hit
        // (nudged point still inside): `t = 0.001 * reach`, face
        // opposite the delta's approximate-nearest direction (down
        // delta -> up face), not the client's outline face.
        assert_eq!(
            entry([0.5, 0.5, 0.5], [0.0, -1.0, 0.0], &unit, 5.0),
            Some((0.005, [0, 1, 0]))
        );
        // A segment too short for `VoxelShape::clip`
        // (`|delta|^2 < COLLISION_EPSILON`) misses even heading
        // straight at the box from just outside it.
        assert_eq!(
            entry([0.5, 1.0001, 0.5], [0.0, -1.0, 0.0], &unit, 0.0002),
            None
        );
        // A finite direction so large the segment end overflows:
        // fail closed, never clip against an infinite segment.
        assert_eq!(
            entry([0.5, 2.0, 0.5], [0.0, -1.0e308, 0.0], &unit, 5.0),
            None
        );
    }

    #[test]
    fn a_near_parallel_ray_follows_horizon_epsilon() {
        let unit = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
        // Whole delta within 1e-7: degenerate, even from inside.
        assert_eq!(
            entry([0.5, 0.5, 0.5], [1.0e-9, 0.0, 0.0], &unit, 5.0),
            None
        );
        // Grazing 5e-8 above the top edge with a near-zero downward
        // component: Horizon ignores that axis (delta within epsilon,
        // coordinate within the expanded slab) and enters the west
        // face; the raw slab t for y would be ~50, past reach.
        assert_eq!(
            entry(
                [-1.0, 1.0 + 5.0e-8, 0.5],
                [1.0, -1.0e-9, 0.0],
                &unit,
                5.0,
            ),
            Some((1.0, [-1, 0, 0]))
        );
        // Grazing beyond the epsilon-expanded slab still misses.
        assert_eq!(
            entry([-1.0, 1.0 + 2.0e-7, 0.5], [1.0, 0.0, 0.0], &unit, 5.0),
            None
        );
        // Exactly on the epsilon-expanded slab boundary: Horizon's
        // strict `u < max + EPS` misses (was an inclusive hit).
        assert_eq!(
            entry([-1.0, 1.0 + 1.0e-7, 0.5], [1.0, 0.0, 0.0], &unit, 5.0),
            None
        );
    }

    #[test]
    fn starting_on_or_inside_a_face_is_the_inside_hit() {
        let unit = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
        // On the entry face moving in and on the exit face moving in:
        // the nudged point is inside, so Horizon `VoxelShape::clip`
        // reports the inside hit (face opposite the delta), even
        // though `clip_direction` alone needs `0.0 < t`. On the top
        // face moving parallel the nudged point stays on the
        // half-open top boundary: no hit.
        assert_eq!(
            entry([0.0, 0.5, 0.5], [1.0, 0.0, 0.0], &unit, 5.0),
            Some((0.005, [-1, 0, 0]))
        );
        assert_eq!(
            entry([1.0, 0.5, 0.5], [-1.0, 0.0, 0.0], &unit, 5.0),
            Some((0.005, [1, 0, 0]))
        );
        assert_eq!(
            entry([0.5, 1.0, 0.5], [1.0, 0.0, 0.0], &unit, 5.0),
            None
        );
        // Corner start moving diagonally in: nudged inside; the
        // approximate-nearest tie between up and east keeps up
        // (earlier in Horizon's order), so the face is down.
        assert_eq!(
            entry([0.0, 0.0, 0.5], [1.0, 1.0, 0.0], &unit, 5.0),
            Some((0.005, [0, -1, 0]))
        );
        // Just outside the top face within the epsilon slab, moving
        // parallel over the box: still no entry plane crossed.
        assert_eq!(
            entry(
                [0.5, 1.0 + 5.0e-8, 0.5],
                [1.0, 0.0, 0.0],
                &unit,
                5.0,
            ),
            None
        );
        // Strictly inside is the inside hit, and entering from
        // outside through a face is unchanged.
        assert_eq!(
            entry([0.5, 0.5, 0.5], [1.0, 0.0, 0.0], &unit, 5.0),
            Some((0.005, [-1, 0, 0]))
        );
        assert_eq!(
            entry([-1.0, 0.5, 0.5], [1.0, 0.0, 0.0], &unit, 5.0),
            Some((1.0, [-1, 0, 0]))
        );
    }

    #[test]
    fn inside_hit_wins_over_entry_into_a_later_box() {
        // A hopper's spout + inside shape: an eye already inside the
        // first box takes Horizon's union inside hit immediately; it
        // does not continue to the second box's entry plane.
        let two = [
            [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            [2.0, 0.0, 0.0, 3.0, 1.0, 1.0],
        ];
        assert_eq!(
            entry([0.5, 0.5, 0.5], [1.0, 0.0, 0.0], &two, 5.0),
            Some((0.005, [-1, 0, 0]))
        );
        // Grazing within epsilon above the top edge while descending
        // slowly, close to the west face: Horizon tests the west
        // plane first and the height there is inside the
        // epsilon-expanded slab, so the face is west -- the old slab
        // form took the later top-plane crossing and said up.
        let unit = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
        let (_, normal) = entry(
            [-1.0e-5, 1.0 + 5.0e-8, 0.5],
            [1.0, -0.001, 0.0],
            &unit,
            5.0,
        )
        .unwrap();
        assert_eq!(normal, [-1, 0, 0]);
    }

    #[test]
    fn entry_exactly_at_reach_is_no_entry() {
        let unit = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
        // Entry face at t == reach: Horizon's `t < best` (best = the
        // segment end) rejects it; the segment only touches the face
        // at its endpoint and never enters within the pick distance.
        assert_eq!(
            entry([-5.0, 0.5, 0.5], [1.0, 0.0, 0.0], &unit, 5.0),
            None
        );
        // Just inside reach still enters through the west face.
        assert_eq!(
            entry([-4.5, 0.5, 0.5], [1.0, 0.0, 0.0], &unit, 5.0),
            Some((4.5, [-1, 0, 0]))
        );
    }

    #[test]
    fn override_face_replaces_only_an_earlier_entry() {
        // The cauldron report as a client pick: outline hit on the
        // far inside wall (face 2) at click z = 14/16, but the ray
        // entered the inside shape through its top first -> face 1.
        let pitch = 7.0f64.to_radians();
        let dir = [0.0, -pitch.sin(), pitch.cos()];
        assert_eq!(
            override_face(
                "minecraft:cauldron",
                None,
                [0, 100, 2],
                [0.5, 101.27, 0.5],
                dir,
                [0.5, 0.978, 0.875],
                2,
            ),
            Some(1)
        );
        // Same ray, outline hit before the shape entry (click on the
        // rim front): no earlier entry, client face stands.
        assert_eq!(
            override_face(
                "minecraft:cauldron",
                None,
                [0, 100, 2],
                [0.5, 101.27, 0.5],
                dir,
                [0.5, 1.0, 0.0],
                2,
            ),
            None
        );
        // Eye already inside a composter's full-cube interaction
        // shape, outline hit on its far wall (face 3): Horizon's
        // inside hit overrides to the face opposite the look
        // direction (north, 2).
        assert_eq!(
            override_face(
                "minecraft:composter",
                None,
                [0, 0, 0],
                [0.5, 0.5, 0.5],
                [0.0, 0.0, 1.0],
                [0.5, 0.5, 1.0],
                3,
            ),
            Some(2)
        );
        // No interaction shape / malformed face or click: no override.
        assert_eq!(
            override_face(
                "minecraft:stone",
                None,
                [0, 100, 2],
                [0.5, 101.27, 0.5],
                dir,
                [0.5, 0.978, 0.875],
                2,
            ),
            None
        );
        assert_eq!(
            override_face(
                "minecraft:cauldron",
                None,
                [0, 100, 2],
                [0.5, 101.27, 0.5],
                dir,
                [0.5, f64::NAN, 0.125],
                2,
            ),
            None
        );
        assert_eq!(
            override_face(
                "minecraft:cauldron",
                None,
                [0, 100, 2],
                [0.5, 101.27, 0.5],
                dir,
                [0.5, 0.978, 0.875],
                6,
            ),
            None
        );
        // Horizon's comparison is eye-to-location distance, not the
        // click point's projection onto the ray: this click sits
        // 0.5 off-ray, so its projection (2.207) is before the
        // inside shape's top entry (2.215) while its Euclidean
        // distance (2.263) is after it -- the entry is closer to
        // the eye and overrides. A projection bound kept face 2.
        assert_eq!(
            override_face(
                "minecraft:cauldron",
                None,
                [0, 100, 2],
                [0.5, 101.27, 0.5],
                dir,
                [1.0, 1.0, 0.69],
                2,
            ),
            Some(1)
        );
        // The look direction need not be unit: scaling it by 0.5
        // changes neither the entry nor the distance comparison.
        assert_eq!(
            override_face(
                "minecraft:cauldron",
                None,
                [0, 100, 2],
                [0.5, 101.27, 0.5],
                [dir[0] * 0.5, dir[1] * 0.5, dir[2] * 0.5],
                [0.5, 0.978, 0.875],
                2,
            ),
            Some(1)
        );
        // Extreme scalings of the same look vector are the same
        // ray: squaring 1e308 components overflows and squaring
        // 1e-300 components underflows, neither may drop it.
        for k in [1.0e308, 1.0e-300] {
            assert_eq!(
                override_face(
                    "minecraft:cauldron",
                    None,
                    [0, 100, 2],
                    [0.5, 101.27, 0.5],
                    [dir[0] * k, dir[1] * k, dir[2] * k],
                    [0.5, 0.978, 0.875],
                    2,
                ),
                Some(1),
                "scale {k:e}"
            );
        }
        // A zero look direction is no ray: client face stands.
        assert_eq!(
            override_face(
                "minecraft:cauldron",
                None,
                [0, 100, 2],
                [0.5, 101.27, 0.5],
                [0.0; 3],
                [0.5, 0.978, 0.875],
                2,
            ),
            None
        );
        // The clip runs over the full pick segment, not one
        // truncated at the outline hit: this eye sits 1mm above a
        // cauldron's inside-shape top plane, looking east and
        // slightly down at its far inner wall (face 4). Horizon's
        // `0.001 * delta` nudge over the 4.5 reach lands inside the
        // shape, so the inside hit's face (west, opposite the look)
        // wins; a segment truncated at the outline hit nudged only
        // ~0.1mm, stayed outside, and reported a top-plane entry
        // (face 1) instead.
        assert_eq!(
            override_face(
                "minecraft:cauldron",
                None,
                [0, 0, 0],
                [0.5, 1.001, 0.5],
                [1.0, -0.3, 0.0],
                [0.875, 0.8885, 0.5],
                4,
            ),
            Some(4)
        );
        // An interaction entry exactly at the outline distance is
        // not strictly closer: the client face stands (here the
        // composter's full-cube west face is the outline hit).
        assert_eq!(
            override_face(
                "minecraft:composter",
                None,
                [0, 0, 0],
                [-1.0, 0.5, 0.5],
                [1.0, 0.0, 0.0],
                [0.0, 0.5, 0.5],
                4,
            ),
            None
        );
        // Eye inside a composter but the outline hit closer than
        // the inside hit's location (`0.001 * 4.5` along the ray):
        // Horizon's distance comparison keeps the client face.
        assert_eq!(
            override_face(
                "minecraft:composter",
                None,
                [0, 0, 0],
                [0.5, 0.5, 0.5],
                [0.0, 0.0, 1.0],
                [0.5, 0.5, 0.5001],
                3,
            ),
            None
        );
    }

    #[test]
    fn same_box_union_fails_closed_when_a_cell_has_no_midpoint() {
        // A subnormal-wide box and a box between adjacent f64
        // bounds at huge magnitude both cover real space, but
        // their grid cells have no representable midpoint: the
        // halved bounds round onto a cell edge, which reads as
        // outside both unions. Neither may compare equal to
        // the empty shape -- that verdict is what the declared
        // vs name-level ambiguity checks fail closed on.
        let tiny = shape_from_boxes(&[[0.0, 0.0, 0.0, f64::from_bits(1), 1.0, 1.0]]).unwrap();
        assert!(!same_box_union(&tiny, &VoxelShape::empty()));
        assert!(same_box_union(&tiny, &tiny.clone()));
        let huge = shape_from_boxes(&[[1.0e16, 0.0, 0.0, 1.0e16 + 2.0, 1.0, 1.0]]).unwrap();
        assert!(!same_box_union(&huge, &VoxelShape::empty()));
        // Ordinary decompositions of one union still agree.
        let split = shape_from_boxes(&[
            [0.0, 0.0, 0.0, 0.5, 1.0, 1.0],
            [0.5, 0.0, 0.0, 1.0, 1.0, 1.0],
        ])
        .unwrap();
        assert!(same_box_union(&split, &VoxelShape::block()));
    }

    /// Registry/table fixtures mirroring `collision`'s tests:
    /// air, stone, and a mod pipe. Shapes: 0 canonical empty,
    /// 1 canonical block, 2 a half slab.
    fn registry() -> &'static BlockRegistry {
        let names = ["minecraft:air", "minecraft:stone", "mymod:pipe"];
        Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(names.iter().map(|n| Tag::String((*n).into())).collect()),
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
        ))
    }

    fn shape_entry(canonical: i8, top: f64, cube: i8, cube_axes: i8) -> Tag {
        let bits = |axis: [f64; 2]| {
            Tag::LongArray(axis.iter().map(|v| v.to_bits() as i64).collect())
        };
        Tag::compound([
            ("canonical", Tag::Byte(canonical)),
            ("x", bits([0.0, 1.0])),
            ("y", bits([0.0, top])),
            ("z", bits([0.0, 1.0])),
            ("occupied", Tag::ByteArray(vec![1])),
            ("cube", Tag::Byte(cube)),
            ("cube_axes", Tag::Byte(cube_axes)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![1; 3])),
        ])
    }

    fn table(
        registry: &BlockRegistry,
        kind: Option<&str>,
        cached: Vec<i32>,
        interaction_rows: &[(i32, i32)],
    ) -> Tag {
        let states = (0..registry.len() as u32)
            .map(|id| registry.state(BlockStateId(id)).unwrap().to_nbt())
            .collect();
        let empty = Tag::compound([
            ("canonical", Tag::Byte(1)),
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(Vec::new())),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        // Index 3: the full block again, split into two x halves
        // -- same union as index 1, different decomposition.
        let split_block = Tag::compound([
            ("canonical", Tag::Byte(0)),
            (
                "x",
                Tag::LongArray(
                    [0.0f64, 0.5, 1.0]
                        .iter()
                        .map(|v| v.to_bits() as i64)
                        .collect(),
                ),
            ),
            (
                "y",
                Tag::LongArray([0.0f64, 1.0].iter().map(|v| v.to_bits() as i64).collect()),
            ),
            (
                "z",
                Tag::LongArray([0.0f64, 1.0].iter().map(|v| v.to_bits() as i64).collect()),
            ),
            ("occupied", Tag::ByteArray(vec![1, 1])),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![1; 3])),
        ]);
        let mut fields = vec![
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states)),
            (
                "shapes",
                Tag::List(vec![
                    empty,
                    shape_entry(2, 1.0, 1, 7),
                    shape_entry(0, 0.5, 0, 0),
                    split_block,
                ]),
            ),
            ("cached_shapes", Tag::IntArray(cached)),
        ];
        if let Some(kind) = kind {
            fields.push(("kind", Tag::String(kind.into())));
        }
        if !interaction_rows.is_empty() {
            fields.push((
                "context_shapes",
                Tag::List(
                    interaction_rows
                        .iter()
                        .map(|(state, shape)| {
                            Tag::compound([
                                ("state", Tag::Int(*state)),
                                ("interaction", Tag::Int(*shape)),
                            ])
                        })
                        .collect(),
                ),
            ));
        }
        Tag::compound(fields)
    }

    #[test]
    fn declared_rows_come_from_the_interaction_column_not_collision() {
        let registry = registry();
        let (stone, pipe) = (BlockStateId(1), BlockStateId(2));
        // The pipe's cached collision shape is the full block;
        // its declared interaction shape is the half slab. The
        // registry form must read the interaction column, never
        // publish the collision mapping as interaction geometry.
        let cached = CachedCollisionRegistry::from_nbt(
            &table(registry, None, vec![0, -1, 1], &[(2, 2)]),
            registry,
        )
        .unwrap();
        let shapes = InteractionShapes::from_cached_collision(&cached).unwrap();
        assert_eq!(shapes.registry().len(), 3);
        assert_eq!(shapes.override_count(), 1);
        assert!(!shapes.covers_every_state());
        let declared = shapes.declared_override(pipe).unwrap().unwrap();
        assert_eq!(
            declared.bounds().unwrap().max_position().components()[1],
            0.5
        );
        assert!(shapes.shape(pipe).unwrap().same_identity(declared));
        // Undeclared is distinct from declared-empty: no override
        // is claimed for stone, and `shape` answers only the
        // clip-equivalent canonical empty.
        assert!(shapes.declared_override(stone).unwrap().is_none());
        assert!(shapes.shape(stone).unwrap().is_empty_identity());
        assert!(shapes.shape(BlockStateId(3)).is_err());
        assert!(shapes.declared_override(BlockStateId(3)).is_err());
    }

    #[test]
    fn a_table_without_interaction_rows_declares_nothing() {
        let registry = registry();
        let cached = CachedCollisionRegistry::from_nbt(
            &table(registry, None, vec![0, 1, 1], &[]),
            registry,
        )
        .unwrap();
        let shapes = InteractionShapes::from_cached_collision(&cached).unwrap();
        // Zero is reported as zero, not dressed up as full
        // coverage: an export without context rows proves
        // nothing about any block's interaction shape.
        assert_eq!(shapes.override_count(), 0);
        assert!(!shapes.covers_every_state());
        assert!(
            shapes
                .declared_override(BlockStateId(2))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_complete_table_binds_every_state_and_rejects_ambiguity() {
        let registry = registry();
        let complete = InteractionShapes::from_nbt(
            &table(registry, Some("interaction"), vec![0, 1, 2], &[]),
            registry,
        )
        .unwrap();
        assert!(complete.covers_every_state());
        assert_eq!(complete.override_count(), 3);
        assert!(complete.shape(BlockStateId(1)).unwrap().is_block());
        assert!(
            complete
                .declared_override(BlockStateId(1))
                .unwrap()
                .is_some()
        );
        // Wrong kind, and a state left unbound, both fail closed.
        assert!(
            InteractionShapes::from_nbt(
                &table(registry, Some("collision"), vec![0, 1, 2], &[]),
                registry,
            )
            .is_err()
        );
        assert!(
            InteractionShapes::from_nbt(
                &table(registry, Some("interaction"), vec![0, -1, 2], &[]),
                registry,
            )
            .is_err()
        );
        // A context row agreeing with the bound shape is fine;
        // one declaring a different shape for the same state is
        // ambiguous and rejected, not silently ignored.
        assert!(
            InteractionShapes::from_nbt(
                &table(registry, Some("interaction"), vec![0, 1, 1], &[(2, 1)]),
                registry,
            )
            .is_ok()
        );
        assert!(
            InteractionShapes::from_nbt(
                &table(registry, Some("interaction"), vec![0, 1, 1], &[(2, 2)]),
                registry,
            )
            .is_err()
        );
        // A context row covering the same union as the bound
        // shape, decomposed differently (index 3, the block in
        // two x halves), is the same declaration, not an
        // ambiguity: agreement is by union, as in the
        // declared-vs-name-level check.
        assert!(
            InteractionShapes::from_nbt(
                &table(registry, Some("interaction"), vec![0, 1, 1], &[(2, 3)]),
                registry,
            )
            .is_ok()
        );
    }

    #[test]
    fn a_complete_table_loads_through_the_block_table_route() {
        let registry = registry();
        // The production loader route: state identities checked by
        // `BlockTable` (streaming, in `BlockTableFile`), then the
        // checked table handed over -- no `states` tree of its own.
        let tag = table(registry, Some("interaction"), vec![0, 1, 2], &[]);
        let complete = InteractionShapes::from_table(
            BlockTable::check(&tag, registry, "interaction").unwrap(),
        )
        .unwrap();
        assert!(complete.covers_every_state());
        assert_eq!(complete.override_count(), 3);
        assert!(complete.shape(BlockStateId(1)).unwrap().is_block());
        // A checked table of another kind is still refused here,
        // not published as interaction geometry.
        let tag = table(registry, Some("collision"), vec![0, 1, 2], &[]);
        assert!(
            InteractionShapes::from_table(
                BlockTable::check(&tag, registry, "interaction").unwrap(),
            )
            .is_err()
        );
    }

    #[test]
    fn owned_declared_map_round_trips_without_fabricating_coverage() {
        let registry = registry();
        let (stone, pipe) = (BlockStateId(1), BlockStateId(2));
        // Declared form: extraction keeps exactly the declared row
        // (the pipe's half slab), undeclared stone stays absent,
        // and re-binding restores the same verdicts -- the path a
        // lifetime-free owner stores and a ray later re-binds.
        let cached = CachedCollisionRegistry::from_nbt(
            &table(registry, None, vec![0, -1, 1], &[(2, 2)]),
            registry,
        )
        .unwrap();
        let owned = InteractionShapes::from_cached_collision(&cached)
            .unwrap()
            .into_declared_overrides()
            .unwrap();
        assert_eq!(owned.len(), 1);
        assert!(!owned.contains_key(&stone));
        assert_eq!(
            owned[&pipe].bounds().unwrap().max_position().components()[1],
            0.5
        );
        let rebound = InteractionShapes::from_declared(registry, owned).unwrap();
        assert_eq!(rebound.override_count(), 1);
        assert!(!rebound.covers_every_state());
        assert!(rebound.declared_override(stone).unwrap().is_none());
        assert_eq!(
            rebound
                .declared_override(pipe)
                .unwrap()
                .unwrap()
                .bounds()
                .unwrap()
                .max_position()
                .components()[1],
            0.5
        );
        // Complete form: every state is declared, so extraction
        // binds every state and the re-bound table covers all.
        let owned = InteractionShapes::from_nbt(
            &table(registry, Some("interaction"), vec![0, 1, 2], &[]),
            registry,
        )
        .unwrap()
        .into_declared_overrides()
        .unwrap();
        assert_eq!(owned.len(), registry.len());
        let rebound = InteractionShapes::from_declared(registry, owned).unwrap();
        assert!(rebound.covers_every_state());
        assert!(rebound.shape(pipe).unwrap().bounds().is_some());
        // A row outside the registry fails closed on re-bind,
        // never silently dropped into "no override".
        let mut bad = std::collections::BTreeMap::new();
        bad.insert(BlockStateId(3), VoxelShape::block());
        assert!(InteractionShapes::from_declared(registry, bad).is_err());
    }

    #[test]
    fn owned_declared_type_is_the_lifetime_free_caller_form() {
        let registry = registry();
        let (stone, pipe) = (BlockStateId(1), BlockStateId(2));
        // The level::data one-call form: declared rows out of the
        // collision table, owned, no borrow of either retained.
        let owned = {
            let cached = CachedCollisionRegistry::from_nbt(
                &table(registry, None, vec![0, -1, 1], &[(2, 2)]),
                registry,
            )
            .unwrap();
            DeclaredInteractionShapes::from_cached_collision(&cached).unwrap()
        };
        assert_eq!(owned.override_count(), 1);
        assert!(!owned.is_empty());
        assert!(owned.declared_override(stone).is_none());
        assert_eq!(
            owned
                .declared_override(pipe)
                .unwrap()
                .bounds()
                .unwrap()
                .max_position()
                .components()[1],
            0.5
        );
        assert_eq!(
            owned.iter().map(|(state, _)| state).collect::<Vec<_>>(),
            vec![pipe]
        );
        // Bind keeps the owner for the next ray; both binds read
        // the same declared row and neither fabricates coverage.
        for _ in 0..2 {
            let bound = owned.bind(registry).unwrap();
            assert_eq!(bound.override_count(), 1);
            assert!(!bound.covers_every_state());
            assert!(bound.declared_override(stone).unwrap().is_none());
            assert!(bound.shape(pipe).unwrap().bounds().is_some());
        }
        // Snapshot round-trip through the stored map is exact,
        // fingerprint included.
        let restored = DeclaredInteractionShapes::from_declared_map(
            owned.declared_map().clone(),
            owned.registry_fingerprint(),
        );
        assert_eq!(restored.override_count(), 1);
        let bound = restored.into_bound(registry).unwrap();
        assert!(bound.declared_override(pipe).unwrap().is_some());
        // Empty declares nothing -- reported as zero, never as
        // coverage -- and binds to a table covering no state.
        let empty = DeclaredInteractionShapes::empty();
        assert!(empty.is_empty());
        assert_eq!(empty.override_count(), 0);
        let bound = empty.bind(registry).unwrap();
        assert_eq!(bound.override_count(), 0);
        assert!(!bound.covers_every_state());
        // A row outside the registry fails closed at bind time
        // and leaves the owned table untouched for diagnosis.
        let mut bad = std::collections::BTreeMap::new();
        bad.insert(BlockStateId(3), VoxelShape::block());
        let bad = DeclaredInteractionShapes::from_declared_map(
            bad,
            Some(registry_fingerprint(registry)),
        );
        assert!(bad.bind(registry).is_err());
        assert_eq!(bad.override_count(), 1);
        assert!(bad.into_bound(registry).is_err());
    }

    #[test]
    fn declared_rows_refuse_a_foreign_registry() {
        let registry = registry();
        // A same-size registry whose ids name different blocks:
        // state 2 is a tube here, not the pipe the export
        // declared a half slab for.
        let foreign: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(vec![
                        Tag::String("minecraft:air".into()),
                        Tag::String("minecraft:dirt".into()),
                        Tag::String("mymod:tube".into()),
                    ]),
                ),
                (
                    "defaults",
                    Tag::compound([
                        ("minecraft:air", Tag::Int(0)),
                        ("minecraft:dirt", Tag::Int(1)),
                        ("mymod:tube", Tag::Int(2)),
                    ]),
                ),
            ]))
            .unwrap(),
        ));
        assert_ne!(
            registry_fingerprint(registry),
            registry_fingerprint(foreign)
        );
        // Declared rows extracted from one registry must not
        // silently land on the foreign registry's states.
        let cached = CachedCollisionRegistry::from_nbt(
            &table(registry, None, vec![0, -1, 1], &[(2, 2)]),
            registry,
        )
        .unwrap();
        let owned = DeclaredInteractionShapes::from_cached_collision(&cached).unwrap();
        assert!(owned.bind(registry).is_ok());
        assert!(owned.bind(foreign).is_err());
        assert!(owned.clone().into_bound(foreign).is_err());
        // The sharpest form: a complete table extracted whole
        // previously rebound to any same-size registry and
        // claimed full declared coverage of it.
        let complete = InteractionShapes::from_nbt(
            &table(registry, Some("interaction"), vec![0, 1, 2], &[]),
            registry,
        )
        .unwrap()
        .into_owned_declared()
        .unwrap();
        assert!(complete.bind(foreign).is_err());
        let bound = complete.bind(registry).unwrap();
        assert!(bound.covers_every_state());
        assert_eq!(bound.override_count(), 3);
        // A stored map restored without its fingerprint has no
        // provenance and will not bind, however plausible its
        // ids look; the empty table is the only exception, and
        // it still reports zero coverage.
        let unprovenanced = DeclaredInteractionShapes::from_declared_map(
            owned.declared_map().clone(),
            None,
        );
        assert!(unprovenanced.bind(registry).is_err());
        assert!(unprovenanced.into_bound(registry).is_err());
        let bound = DeclaredInteractionShapes::empty()
            .bind(foreign)
            .unwrap();
        assert_eq!(bound.override_count(), 0);
        assert!(!bound.covers_every_state());
        // An empty table extracted from a bound registry keeps
        // that registry's fingerprint, but declares no rows, so
        // it is still the empty table that binds anywhere: the
        // fingerprint gate previously refused it for a foreign
        // registry while the provenance-free empty table bound
        // there, although neither declares a row that could land
        // on the wrong state. Coverage stays honestly zero.
        let cached_empty = CachedCollisionRegistry::from_nbt(
            &table(registry, None, vec![0, 1, 1], &[]),
            registry,
        )
        .unwrap();
        let extracted_empty =
            DeclaredInteractionShapes::from_cached_collision(&cached_empty).unwrap();
        assert_eq!(extracted_empty.override_count(), 0);
        assert!(extracted_empty.registry_fingerprint().is_some());
        let bound = extracted_empty.bind(foreign).unwrap();
        assert_eq!(bound.override_count(), 0);
        assert!(!bound.covers_every_state());
        let restored_empty = DeclaredInteractionShapes::from_declared_map(
            std::collections::BTreeMap::new(),
            Some(registry_fingerprint(registry)),
        );
        assert!(restored_empty.into_bound(foreign).is_ok());
    }

    #[test]
    fn registry_pick_override_reads_the_unified_shape() {
        let registry = registry();
        let (stone, pipe) = (BlockStateId(1), BlockStateId(2));
        // Pipe declares a half-slab interaction shape; stone
        // declares nothing. Eye two blocks above the pipe looking
        // straight down, outline hit on the far (bottom) face:
        // the slab's top entry is strictly closer, so the
        // registry-bound form overrides to the top face (1)
        // through the shared clip core. (The stored declared
        // form has no pick of its own; it binds first.)
        let cached = CachedCollisionRegistry::from_nbt(
            &table(registry, None, vec![0, -1, 1], &[(2, 2)]),
            registry,
        )
        .unwrap();
        let owned = DeclaredInteractionShapes::from_cached_collision(&cached).unwrap();
        let bound = owned.bind(registry).unwrap();
        assert_eq!(
            bound
                .override_face(
                    pipe,
                    [0, 0, 0],
                    [0.5, 2.0, 0.5],
                    [0.0, -1.0, 0.0],
                    [0.5, 0.0, 0.5],
                    0,
                )
                .unwrap(),
            Some(1)
        );
        assert_eq!(
            bound
                .override_face(
                    stone,
                    [0, 0, 0],
                    [0.5, 2.0, 0.5],
                    [0.0, -1.0, 0.0],
                    [0.5, 0.0, 0.5],
                    0,
                )
                .unwrap(),
            None
        );
        // The bound form fails closed outside the registry.
        assert!(
            bound
                .override_face(
                    BlockStateId(3),
                    [0, 0, 0],
                    [0.5, 2.0, 0.5],
                    [0.0, -1.0, 0.0],
                    [0.5, 0.0, 0.5],
                    0,
                )
                .is_err()
        );
        // An outline hit at the slab top itself is not strictly
        // after the entry: client face stands, as in the name form.
        assert_eq!(
            bound
                .override_face(
                    pipe,
                    [0, 0, 0],
                    [0.5, 2.0, 0.5],
                    [0.0, -1.0, 0.0],
                    [0.5, 0.5, 0.5],
                    1,
                )
                .unwrap(),
            None
        );
    }

    /// A registry carrying the name-level override blocks:
    /// stone, cauldron, hopper east/down (`facing_direction`),
    /// composter, and a foreign-namespace hopper lookalike.
    fn name_registry() -> &'static BlockRegistry {
        let state = |name: &str, facing: Option<&str>| match facing {
            Some(facing) => Tag::compound([
                ("id", Tag::String(name.into())),
                (
                    "properties",
                    Tag::compound([("facing_direction", Tag::String(facing.into()))]),
                ),
            ]),
            None => Tag::String(name.into()),
        };
        Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(vec![
                        state("minecraft:stone", None),
                        state("minecraft:cauldron", None),
                        state("minecraft:hopper", Some("5")),
                        state("minecraft:hopper", Some("0")),
                        state("minecraft:composter", None),
                        state("example:hopper", Some("5")),
                    ]),
                ),
                (
                    "defaults",
                    Tag::compound([
                        ("minecraft:stone", Tag::Int(0)),
                        ("minecraft:cauldron", Tag::Int(1)),
                        ("minecraft:hopper", Tag::Int(2)),
                        ("minecraft:composter", Tag::Int(4)),
                        ("example:hopper", Tag::Int(5)),
                    ]),
                ),
            ]))
            .unwrap(),
        ))
    }

    #[test]
    fn name_level_override_is_unified_into_the_registry_shape() {
        let registry = name_registry();
        let (stone, cauldron, hopper_east, hopper_down, composter, foreign) = (
            BlockStateId(0),
            BlockStateId(1),
            BlockStateId(2),
            BlockStateId(3),
            BlockStateId(4),
            BlockStateId(5),
        );
        // No declared rows at all: declared coverage stays zero
        // (nothing is fabricated), yet `shape` answers the one
        // canonical name-level table -- the same boxes the live
        // production pick reads -- for the override blocks, and the
        // clip-equivalent empty for everything else, foreign
        // lookalike included.
        let shapes =
            InteractionShapes::from_declared(registry, std::collections::BTreeMap::new())
                .unwrap();
        assert_eq!(shapes.override_count(), 0);
        assert!(!shapes.covers_every_state());
        assert!(shapes.declared_override(cauldron).unwrap().is_none());
        assert_eq!(
            voxel_boxes(shapes.shape(cauldron).unwrap()),
            boxes("minecraft:cauldron", None)
        );
        let east = shapes.shape(hopper_east).unwrap();
        assert_eq!(east.boxes().len(), 2);
        assert!(same_box_union(
            east,
            &shape_from_boxes(&boxes("hopper", Some("5"))).unwrap()
        ));
        assert_eq!(shapes.shape(hopper_down).unwrap().boxes().len(), 1);
        assert!(shapes.shape(composter).unwrap().is_block());
        assert!(shapes.shape(stone).unwrap().is_empty_identity());
        assert!(shapes.shape(foreign).unwrap().is_empty_identity());
        // The bound pick and the production pick answer the same
        // face for the cauldron report, declared row or not.
        let pitch = 7.0f64.to_radians();
        let dir = [0.0, -pitch.sin(), pitch.cos()];
        assert_eq!(
            shapes
                .override_face(
                    cauldron,
                    [0, 100, 2],
                    [0.5, 101.27, 0.5],
                    dir,
                    [0.5, 0.978, 0.875],
                    2,
                )
                .unwrap(),
            override_face(
                "minecraft:cauldron",
                None,
                [0, 100, 2],
                [0.5, 101.27, 0.5],
                dir,
                [0.5, 0.978, 0.875],
                2,
            )
        );
        // Extraction stores no name-level rows as declared.
        assert_eq!(shapes.into_declared_overrides().unwrap().len(), 0);
        // A declared row agreeing with the name-level override
        // is accepted; one disagreeing fails closed, so the
        // verdict cannot depend on the export declaring the row.
        let mut agree = std::collections::BTreeMap::new();
        agree.insert(
            cauldron,
            shape_from_boxes(&boxes("cauldron", None)).unwrap(),
        );
        assert!(InteractionShapes::from_declared(registry, agree).is_ok());
        let mut conflict = std::collections::BTreeMap::new();
        conflict.insert(cauldron, VoxelShape::block());
        assert!(InteractionShapes::from_declared(registry, conflict).is_err());
        // A complete table binding the full cube for the
        // cauldron/hopper states disagrees with the name-level
        // override and fails closed the same way.
        assert!(
            InteractionShapes::from_nbt(
                &table(registry, Some("interaction"), vec![1; 6], &[]),
                registry,
            )
            .is_err()
        );
    }

    #[test]
    fn an_unusable_facing_property_falls_through_instead_of_losing_the_override() {
        // A hopper state carrying both facing properties, one
        // of them empty or carrying suffix syntax: the registry
        // merge used to format the pair back into a state
        // suffix and re-parse it, so an empty value made the
        // whole suffix malformed and the state lost its
        // override entirely (inside column included), and a
        // value like `5,facing=2` injected a second pair that
        // contradicted the mirror. Properties are values: an
        // unusable canonical value falls through to the mirror
        // (and an unusable mirror is simply unread), exactly
        // as an unknown explicit facing does in the pick.
        let state = |direction: &str, facing: &str| {
            Tag::compound([
                ("id", Tag::String("minecraft:hopper".into())),
                (
                    "properties",
                    Tag::compound([
                        ("facing_direction", Tag::String(direction.into())),
                        ("facing", Tag::String(facing.into())),
                    ]),
                ),
            ])
        };
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(vec![
                        state("", "east"),
                        state("5", ""),
                        state("5,facing=2", "west"),
                        state("2", "east"),
                    ]),
                ),
                (
                    "defaults",
                    Tag::compound([("minecraft:hopper", Tag::Int(0))]),
                ),
            ]))
            .unwrap(),
        ));
        let shapes =
            InteractionShapes::from_declared(registry, std::collections::BTreeMap::new())
                .unwrap();
        for (id, facing) in [(0, "east"), (1, "east"), (2, "west"), (3, "north")] {
            assert!(
                same_box_union(
                    shapes.shape(BlockStateId(id)).unwrap(),
                    &shape_from_boxes(&boxes("hopper", Some(facing))).unwrap(),
                ),
                "state {id} should read as facing {facing}"
            );
        }
        // Output effect: the empty-canonical east hopper's
        // spout entry overrides the bound pick to face 5, as
        // the exact spelling does, instead of keeping the
        // client face.
        assert_eq!(
            shapes
                .override_face(
                    BlockStateId(0),
                    [0, 0, 0],
                    [1.5, 0.5, 0.5],
                    [-1.0, 0.0, 0.0],
                    [0.5, 0.0, 0.5],
                    0,
                )
                .unwrap(),
            Some(5)
        );
    }

    #[test]
    fn a_spelling_variant_facing_property_key_keeps_the_spout() {
        // Decoded Bedrock state arrives with property keys in
        // every spelling (surrounding space, a `minecraft:`
        // prefix, ASCII case -- the player collision seam's
        // `prop_key_eq` contract, and this file's own suffix
        // parser). The registry merge read the keys exactly, so
        // a hopper state carrying only
        // `Minecraft:Facing_Direction=5` lost its spout while
        // the same cell spelled `hopper[Minecraft:Facing_Direction=5]`
        // kept it. The exact canonical key still wins over a
        // variant when usable, an unusable exact value falls
        // through to a usable variant, and a foreign-namespace
        // key is a different key that never reads.
        let state = |pairs: &[(&str, &str)]| {
            Tag::compound([
                ("id", Tag::String("minecraft:hopper".into())),
                (
                    "properties",
                    Tag::compound(
                        pairs
                            .iter()
                            .map(|(key, value)| (*key, Tag::String((*value).into()))),
                    ),
                ),
            ])
        };
        // One registry per spelling: a registry's states of one
        // block all carry the default's property names, so each
        // key spelling is its own registry's default state.
        let bound = |pairs: &[(&str, &str)]| {
            let registry: &'static BlockRegistry = Box::leak(Box::new(
                BlockRegistry::from_nbt(&Tag::compound([
                    ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                    ("states", Tag::List(vec![state(pairs)])),
                    (
                        "defaults",
                        Tag::compound([("minecraft:hopper", Tag::Int(0))]),
                    ),
                ]))
                .unwrap(),
            ));
            InteractionShapes::from_declared(registry, std::collections::BTreeMap::new())
                .unwrap()
        };
        for (pairs, facing) in [
            (
                &[("Minecraft:Facing_Direction", "5")][..],
                Some("east"),
            ),
            (&[(" FACING_DIRECTION ", "2")][..], Some("north")),
            (
                &[("facing_direction", ""), ("FACING_DIRECTION", "5")][..],
                Some("east"),
            ),
            (
                &[("facing_direction", "2"), ("FACING_DIRECTION", "5")][..],
                Some("north"),
            ),
            (&[("example:facing_direction", "5")][..], None),
            (&[("Minecraft:Facing", "west")][..], Some("west")),
            // Variants naming different directions contradict
            // each other: no variant wins by property order (the
            // map sorts `FACING_DIRECTION` before
            // `Facing_Direction`, so the east spout used to win
            // whatever the state meant), the key reads as no
            // facing, and the mirror -- or, with none, the
            // inside column alone -- answers instead. Variants
            // naming one direction in its two spellings agree,
            // and an unusable variant is simply unread.
            (
                &[("FACING_DIRECTION", "5"), ("Facing_Direction", "2")][..],
                None,
            ),
            (
                &[
                    ("FACING_DIRECTION", "5"),
                    ("Facing_Direction", "2"),
                    ("facing", "east"),
                ][..],
                Some("east"),
            ),
            (
                &[
                    ("facing_direction", ""),
                    ("FACING_DIRECTION", "5"),
                    ("Facing_Direction", "2"),
                    ("facing", "west"),
                ][..],
                Some("west"),
            ),
            (
                &[("FACING_DIRECTION", "east"), ("Facing_Direction", "5")][..],
                Some("east"),
            ),
            (
                &[("FACING_DIRECTION", "sideways"), ("Facing_Direction", "5")][..],
                Some("east"),
            ),
            (&[("FACING", "east"), ("Facing", "west")][..], None),
        ] {
            let shapes = bound(pairs);
            assert!(
                same_box_union(
                    shapes.shape(BlockStateId(0)).unwrap(),
                    &shape_from_boxes(&boxes("hopper", facing)).unwrap(),
                ),
                "{pairs:?} should read as facing {facing:?}"
            );
        }
        // Output effect: the variant-keyed east hopper's spout
        // entry overrides the bound pick to face 5, as the
        // exact spelling does, instead of keeping the client
        // face.
        assert_eq!(
            bound(&[("Minecraft:Facing_Direction", "5")])
                .override_face(
                    BlockStateId(0),
                    [0, 0, 0],
                    [1.5, 0.5, 0.5],
                    [-1.0, 0.0, 0.0],
                    [0.5, 0.0, 0.5],
                    0,
                )
                .unwrap(),
            Some(5)
        );
        // The contradictory variants claim no spout at all:
        // the same east ray misses the inside column and the
        // client face stands, instead of entering a spout the
        // property sort order picked.
        assert_eq!(
            bound(&[("FACING_DIRECTION", "5"), ("Facing_Direction", "2")])
                .override_face(
                    BlockStateId(0),
                    [0, 0, 0],
                    [1.5, 0.5, 0.5],
                    [-1.0, 0.0, 0.0],
                    [0.5, 0.0, 0.5],
                    0,
                )
                .unwrap(),
            None
        );
    }

    #[test]
    fn same_box_union_sees_flat_and_subnormal_boxes() {
        let cube = VoxelShape::block();
        // The unit cube plus a flat plane sticking out of its
        // east side at y = 0 (grid cell x 1..2, y 0..0, z 0..1).
        // The plane covers no cell midpoint, so midpoint sampling
        // called this the cube -- yet the plane still clips, and
        // as a declared composter shape it slipped past the
        // fail-closed name-level check below.
        let with_flat = VoxelShape::from_grid(
            [vec![0.0, 1.0, 2.0], vec![0.0, 0.0, 1.0], vec![0.0, 1.0]],
            &[false, true, true, false],
        )
        .unwrap();
        assert_eq!(with_flat.boxes().len(), 2);
        assert!(!same_box_union(&cube, &with_flat));
        assert!(!same_box_union(&with_flat, &cube));
        let mut declared = std::collections::BTreeMap::new();
        declared.insert(BlockStateId(4), with_flat);
        assert!(InteractionShapes::from_declared(name_registry(), declared).is_err());
        // A flat plane lying on the cube's own top face adds no
        // stratum the cube does not already cover: same union,
        // different decomposition, still equal.
        let flat_on_top = VoxelShape::from_grid(
            [vec![0.0, 0.5, 1.0], vec![0.0, 1.0, 1.0], vec![0.0, 1.0]],
            &[true, true, true, false],
        )
        .unwrap();
        assert_eq!(flat_on_top.boxes().len(), 2);
        assert!(same_box_union(&cube, &flat_on_top));
        // A subnormal-width box is not the empty shape: its
        // interval stratum exists even though no midpoint of it
        // is representable.
        let tiny = VoxelShape::from_grid(
            [
                vec![0.0, f64::from_bits(1)],
                vec![0.0, 1.0],
                vec![0.0, 1.0],
            ],
            &[true],
        )
        .unwrap();
        assert!(!same_box_union(&tiny, &VoxelShape::empty()));
        assert!(same_box_union(&tiny, &tiny.clone()));
    }

    #[test]
    fn same_box_union_sparse_many_box_shape_stays_exact() {
        // 64 disjoint diagonal cells: distinct bounds on every
        // axis, so walking the strata grid both shapes define
        // cost on the order of (2 * 64)^3 cells, each scanning
        // every box -- a declared row shaped like this stalled
        // the bind-time ambiguity check. Coverage is per box
        // now, and the verdicts stay exact: the full diagonal
        // is itself, one cell short or the empty shape is a
        // different union, in either argument order.
        let diagonal = |cells: usize| {
            let coords: [Vec<f64>; 3] =
                std::array::from_fn(|_| (0..=64).map(|i| i as f64 / 64.0).collect());
            let mut occupied = vec![false; 64 * 64 * 64];
            for i in 0..cells {
                occupied[((i * 64) + i) * 64 + i] = true;
            }
            VoxelShape::from_grid(coords, &occupied).unwrap()
        };
        let full = diagonal(64);
        assert_eq!(full.boxes().len(), 64);
        assert!(same_box_union(&full, &diagonal(64)));
        assert!(!same_box_union(&full, &diagonal(63)));
        assert!(!same_box_union(&diagonal(63), &full));
        assert!(!same_box_union(&full, &VoxelShape::empty()));
    }

    #[test]
    fn box_covered_tiled_covering_stays_exact() {
        // The complement of the sparse-diagonal case: one big box
        // covered by many small tiles (8^3 of them, past the
        // candidate-narrowing threshold), so the split pieces
        // number on the order of the tile count. The narrowed
        // candidate lists must keep the verdicts exact: the full
        // tiling covers the cube, one tile short does not (the
        // missing cell is a real hole, not a narrowing artifact),
        // a flat plane on the cube's top face is covered by the
        // tiles under it, and a plane floating above them is not.
        let tiles = |cells: usize| {
            let mut rows = Vec::new();
            for x in 0..8 {
                for y in 0..8 {
                    for z in 0..8 {
                        if rows.len() == cells {
                            return rows;
                        }
                        let (x, y, z) = (x as f64 / 8.0, y as f64 / 8.0, z as f64 / 8.0);
                        rows.push([x, y, z, x + 0.125, y + 0.125, z + 0.125]);
                    }
                }
            }
            rows
        };
        let cube = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        assert!(box_covered(&cube, &tiles(512)));
        assert!(!box_covered(&cube, &tiles(511)));
        assert!(box_covered(&[0.0, 1.0, 0.0, 1.0, 1.0, 1.0], &tiles(512)));
        assert!(!box_covered(&[0.0, 1.125, 0.0, 1.0, 1.125, 1.0], &tiles(512)));
        // A target no tile meets, and one only partly met, fail
        // closed through the same narrowed path.
        assert!(!box_covered(&[2.0, 0.0, 0.0, 3.0, 1.0, 1.0], &tiles(512)));
        assert!(!box_covered(&[0.5, 0.0, 0.0, 1.5, 1.0, 1.0], &tiles(512)));
    }

    #[test]
    fn same_box_union_identical_decomposition_answers_without_coverage() {
        // The exporter-row-vs-bound-column case `from_table`
        // checks state by state: two separately built shapes
        // with bit-identical box lists are the same union, and
        // now answer in one linear pass instead of every box
        // scanning every box for its container. The verdicts
        // around the shortcut stay exact: the same box count
        // with one box moved is a different union (the shortcut
        // must not false-positive on count alone), and a `-0.0`
        // bound against `0.0` -- bitwise different, so the
        // shortcut misses -- still reads as the same union
        // through the coverage fallthrough.
        let diagonal = |shift_last: f64| {
            let coords: [Vec<f64>; 3] =
                std::array::from_fn(|_| (0..=64).map(|i| i as f64 / 64.0).collect());
            let mut occupied = vec![false; 64 * 64 * 64];
            for i in 0..64 {
                occupied[((i * 64) + i) * 64 + i] = true;
            }
            let shape = VoxelShape::from_grid(coords, &occupied).unwrap();
            if shift_last == 0.0 {
                shape
            } else {
                let mut rows = voxel_boxes(&shape);
                rows[63][0] += shift_last;
                rows[63][3] += shift_last;
                shape_from_boxes(&rows).unwrap()
            }
        };
        let (full, same, moved) = (diagonal(0.0), diagonal(0.0), diagonal(1.0 / 64.0));
        assert_eq!(full.boxes().len(), 64);
        assert!(!full.same_identity(&same));
        assert!(same_box_union(&full, &same));
        assert!(!same_box_union(&full, &moved));
        assert!(!same_box_union(&moved, &full));
        let negative_zero = VoxelShape::from_grid(
            [vec![-0.0, 1.0], vec![0.0, 1.0], vec![0.0, 1.0]],
            &[true],
        )
        .unwrap();
        assert!(same_box_union(&negative_zero, &VoxelShape::block()));
        assert!(same_box_union(&VoxelShape::block(), &negative_zero));
        // Output effect at the bind gate the shortcut serves: a
        // declared cauldron row carrying the canonical boxes in
        // their canonical decomposition is accepted, as before.
        let mut declared = std::collections::BTreeMap::new();
        declared.insert(
            BlockStateId(1),
            shape_from_boxes(&boxes("cauldron", None)).unwrap(),
        );
        assert!(InteractionShapes::from_declared(name_registry(), declared).is_ok());
    }

    #[test]
    fn production_pick_is_the_registry_bound_pick() {
        // The table the live server pick calls: twelve canonical
        // override states, zero declared rows (no bundle ships),
        // shapes supplied by the name-level merge -- declared
        // coverage is not fabricated to make it look complete.
        let shapes = production_shapes();
        assert_eq!(shapes.registry().len(), 12);
        assert_eq!(shapes.override_count(), 0);
        assert!(!shapes.covers_every_state());
        // Every override spelling resolves to a registry state
        // whose bound shape covers exactly the canonical boxes
        // for that spelling, hopper facings included.
        for (name, facing) in [
            ("cauldron", None),
            ("minecraft:water_cauldron", None),
            ("lava_cauldron", None),
            ("minecraft:powder_snow_cauldron", None),
            ("composter", None),
            ("minecraft:scaffolding", None),
            ("hopper", Some("down")),
            ("hopper", Some("1")),
            ("minecraft:hopper", Some("north")),
            ("hopper[facing_direction=3]", None),
            ("hopper", Some("west")),
            ("minecraft:hopper[facing=east]", Some("")),
            ("hopper", None),
        ] {
            let (short, resolved) = override_identity(name, facing).unwrap();
            let state = production_state(short, resolved);
            let bound = shapes.shape(state).unwrap();
            assert!(
                same_box_union(bound, &shape_from_boxes(&boxes(name, facing)).unwrap()),
                "{name} {facing:?}"
            );
            assert!(shapes.declared_override(state).unwrap().is_none());
        }
        // Output effect through the free production entry: an eye
        // east of an east-facing hopper, outline hit on the
        // bottom face, enters the spout's east face strictly
        // closer, so the face is replaced with east (5) -- the
        // same answer the bound table gives for its state.
        let eye = [1.5, 0.5, 0.5];
        let dir = [-1.0, 0.0, 0.0];
        let click = [0.5, 0.0, 0.5];
        assert_eq!(
            override_face("hopper", Some("5"), [0, 0, 0], eye, dir, click, 0),
            Some(5)
        );
        assert_eq!(
            shapes
                .override_face(BlockStateId(11), [0, 0, 0], eye, dir, click, 0)
                .unwrap(),
            Some(5)
        );
        // No identity, no override: other blocks, a foreign
        // lookalike, and a malformed state keep the client face.
        for name in ["stone", "example:hopper", "hopper[facing=east"] {
            assert_eq!(
                override_face(name, Some("5"), [0, 0, 0], eye, dir, click, 0),
                None,
                "{name}"
            );
        }
    }

    #[test]
    fn name_level_shapes_come_from_cached_prototypes_with_fresh_identities() {
        // The bind scans read the name-level shape of every
        // override state; those states share seven distinct
        // shapes, now built once as prototypes instead of a grid
        // rebuild per state. The verdicts must be the rebuild's:
        // same covered union and boxes on every read, a distinct
        // identity per read for the grid shapes (a plain clone
        // would alias them), and the canonical block identity --
        // `is_block` -- for composter.
        let registry = name_registry();
        for (id, name, facing) in [
            (1, "cauldron", None),
            (2, "hopper", Some("5")),
            (3, "hopper", Some("0")),
        ] {
            let state = registry.state(BlockStateId(id)).unwrap();
            let first = name_level_shape(state).unwrap().unwrap();
            let second = name_level_shape(state).unwrap().unwrap();
            assert!(!first.same_identity(&second), "{name}");
            assert!(same_box_union(&first, &second), "{name}");
            assert_eq!(
                voxel_boxes(&first),
                boxes(name, facing),
                "{name} {facing:?}"
            );
            assert_eq!(voxel_boxes(&first), voxel_boxes(&second), "{name}");
        }
        let composter = registry.state(BlockStateId(4)).unwrap();
        let first = name_level_shape(composter).unwrap().unwrap();
        let second = name_level_shape(composter).unwrap().unwrap();
        assert!(first.is_block() && second.is_block());
        assert!(first.same_identity(&second));
        // Output effect through a bind: the merged name-level
        // rows still answer the canonical boxes per state.
        let bound = DeclaredInteractionShapes::empty().bind(registry).unwrap();
        assert_eq!(
            voxel_boxes(bound.shape(BlockStateId(2)).unwrap()),
            boxes("hopper", Some("5"))
        );
        assert!(bound.shape(BlockStateId(4)).unwrap().is_block());
    }

    #[test]
    fn non_override_names_answer_none_whatever_their_state_carries() {
        // The identity resolves before the state suffix is parsed,
        // so a non-override pick no longer tokenises its suffix,
        // allocates a pair list, or runs the duplicate scan over
        // it. The verdict must be the one the full parse gave:
        // `None` for a well-formed stateful spelling, a
        // self-contradictory one, an unterminated one, and a
        // foreign-namespace lookalike alike.
        for name in [
            "minecraft:oak_stairs[facing=east,half=bottom,shape=straight,waterlogged=false]",
            "oak_stairs[facing=east,facing=west]",
            "oak_stairs[facing=east",
            "stone[not a pair at all]",
            "example:hopper[facing=east,facing=west]",
        ] {
            assert!(boxes(name, None).is_empty(), "{name}");
            assert_eq!(override_identity(name, Some("east")), None, "{name}");
        }
        // An override name still parses its whole suffix and
        // fails closed on it: the fast path is the identity
        // check, not a skipped validation.
        assert!(boxes("hopper[facing=east,facing=west]", None).is_empty());
        assert!(boxes("hopper[facing=east", None).is_empty());
        // Past the inline pair capacity the reads span the spill:
        // a facing carried there still resolves, a contradiction
        // wholly in the spill or against an inline key still
        // fails closed, and a redundant repeat there (in the
        // direction's other spelling) is still redundant.
        let many = "hopper[a=1,b=2,c=3,d=4,e=5,f=6,g=7,h=8,facing_direction=5]";
        assert_eq!(boxes(many, None), boxes("minecraft:hopper", Some("east")));
        assert!(
            boxes("hopper[a=1,b=2,c=3,d=4,e=5,f=6,g=7,h=8,i=9,i=10]", None).is_empty()
        );
        assert!(boxes(
            "hopper[facing=east,a=1,b=2,c=3,d=4,e=5,f=6,g=7,h=8,facing=west]",
            None
        )
        .is_empty());
        assert_eq!(
            boxes(
                "hopper[a=1,b=2,c=3,d=4,e=5,f=6,g=7,h=8,facing=east,facing=5]",
                None
            ),
            boxes("minecraft:hopper", Some("east"))
        );
        // Output effect through the production pick: the
        // many-pair east hopper overrides to the spout face,
        // exactly as the bare spelling does.
        assert_eq!(
            override_face(
                many,
                None,
                [0, 0, 0],
                [1.5, 0.5, 0.5],
                [-1.0, 0.0, 0.0],
                [0.5, 0.0, 0.5],
                0,
            ),
            Some(5)
        );
    }

    #[test]
    fn multi_box_shape_pick_clips_every_box_at_a_nonzero_block() {
        // Regression for the allocation-free pick path: the bound
        // shape's boxes reach the clip as a lazily translated
        // iterator (cloned for the inside test, then read again
        // for plane entries), not as materialized row/world
        // `Vec`s. A two-slab declared shape on stone at a nonzero
        // block must still answer both ways: a plane entry into
        // the top slab from above, and the inside hit with the
        // eye already within it -- each strictly closer than the
        // outline hit on the block's bottom face.
        let shape = shape_from_boxes(&[
            [0.0, 0.0, 0.0, 1.0, 0.25, 1.0],
            [0.0, 0.75, 0.0, 1.0, 1.0, 1.0],
        ])
        .unwrap();
        assert!(shape.boxes().len() >= 2);
        let mut declared = std::collections::BTreeMap::new();
        declared.insert(BlockStateId(0), shape);
        let bound = InteractionShapes::from_declared(name_registry(), declared).unwrap();
        let block = [10, 64, -3];
        let click = [0.5, 0.0, 0.5];
        assert_eq!(
            bound
                .override_face(
                    BlockStateId(0),
                    block,
                    [10.5, 66.0, -2.5],
                    [0.0, -1.0, 0.0],
                    click,
                    0,
                )
                .unwrap(),
            Some(1)
        );
        assert_eq!(
            bound
                .override_face(
                    BlockStateId(0),
                    block,
                    [10.5, 64.9, -2.5],
                    [0.0, -1.0, 0.0],
                    click,
                    0,
                )
                .unwrap(),
            Some(1)
        );
        // The gap between the slabs is not part of the shape: an
        // eye there looking down enters the bottom slab's top
        // face, still strictly closer than the bottom outline.
        assert_eq!(
            bound
                .override_face(
                    BlockStateId(0),
                    block,
                    [10.5, 64.5, -2.5],
                    [0.0, -1.0, 0.0],
                    click,
                    0,
                )
                .unwrap(),
            Some(1)
        );
    }

    #[test]
    fn override_boxes_table_is_the_exact_sixteenths() {
        // The static table replaced a per-call scaled `Vec`: pin
        // every row bit-for-bit against the sixteenth bounds it
        // spells, so the allocation-free form cannot drift from
        // the shapes the pick and the registry merge share.
        let cauldron = [[0.125, 0.25, 0.125, 0.875, 1.0, 0.875]];
        for short in [
            "cauldron",
            "water_cauldron",
            "lava_cauldron",
            "powder_snow_cauldron",
        ] {
            assert_eq!(override_boxes(short, None), cauldron.as_slice(), "{short}");
            assert_eq!(
                override_boxes(short, Some("east")),
                cauldron.as_slice(),
                "{short} facing is not read"
            );
        }
        let block = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
        for short in ["composter", "scaffolding"] {
            assert_eq!(override_boxes(short, None), block.as_slice(), "{short}");
        }
        let inside = [0.125, 0.6875, 0.125, 0.875, 1.0, 0.875];
        for facing in [None, Some("down"), Some("0"), Some("up"), Some("1"), Some("sideways")] {
            assert_eq!(
                override_boxes("hopper", facing),
                [inside].as_slice(),
                "hopper {facing:?} has no spout"
            );
        }
        for (facings, spout) in [
            (["north", "2"], [0.375, 0.375, 0.0, 0.625, 0.625, 0.25]),
            (["south", "3"], [0.375, 0.375, 0.75, 0.625, 0.625, 1.0]),
            (["west", "4"], [0.0, 0.375, 0.375, 0.25, 0.625, 0.625]),
            (["east", "5"], [0.75, 0.375, 0.375, 1.0, 0.625, 0.625]),
        ] {
            for facing in facings {
                assert_eq!(
                    override_boxes("hopper", Some(facing)),
                    [inside, spout].as_slice(),
                    "hopper {facing}"
                );
            }
        }
        assert!(override_boxes("stone", Some("east")).is_empty());
        assert!(override_boxes("", None).is_empty());
    }
}
