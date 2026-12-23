//! Version-pinned cached block shape data, without entity-context behavior.
//!
//! Java's no-context BlockState.getCollisionShape uses its cache when present.
//! The overload taking CollisionContext always calls block behavior instead.
//! This module covers the cached branch only; uncached states remain explicit
//! (`None`, never air). It also parses the export's declared context rows
//! (outline/collision per entity kind, plus interaction) and scaffolding
//! flags: only the collision rows and scaffolding flags have accessors here,
//! while outline/interaction rows are validated and retained (with outline
//! edges precomputed) for the generator-blocks snapshot round-trip — no
//! production reader consumes them through this registry yet.
use crate::collision_context::EntityContextKind;
use horizon_core::geometry::{Axis, VoxelShape};
use std::{
    collections::{HashMap, hash_map::Entry},
    io,
};
use {
    crate::{
        DATA_VERSION,
        compression::invalid,
        registry::{BlockRegistry, BlockStateId, BlockTable},
    },
    horizon_core::nbt::Tag,
};

#[derive(PartialEq, Eq, Hash)]
struct GridKey {
    coords: [Vec<u64>; 3],
    // The converted occupancy itself, moved in below: the exporter
    // bytes are validated to 0/1 before conversion, so keying on the
    // `bool`s distinguishes exactly the same grids as keying on the
    // raw bytes did, without cloning them into a second vector.
    occupied: Vec<bool>,
    cube: bool,
    axes: u8,
    min: [i32; 3],
    max: [i32; 3],
}

pub struct CachedCollisionRegistry<'r> {
    pub(crate) registry: &'r BlockRegistry,
    pub(crate) shapes: Vec<VoxelShape>,
    pub(crate) state_shapes: Vec<i32>,
    pub(crate) grid_count: usize,
    pub(crate) canonical_identities: bool,
    pub(crate) contexts: HashMap<BlockStateId, [Option<usize>; 9]>,
    pub(crate) outline_edges: HashMap<usize, Vec<[f64; 6]>>,
    pub(crate) scaffolding_collision: std::collections::HashSet<BlockStateId>,
}
/// Which loader a table arrives through. The collision entry points
/// establish collision intent from the kind tag; the shared parser
/// serves the delegating loaders, whose untagged table is occlusion
/// (interaction and support carry their own kind tags). The parser
/// needs the distinction because an untagged collision table and an
/// occlusion table are otherwise indistinguishable, yet only the
/// collision reader consumes the context rows and scaffolding list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TableIntent {
    Collision,
    Shared,
}
impl<'r> CachedCollisionRegistry<'r> {
    pub fn registry(&self) -> &'r BlockRegistry {
        self.registry
    }
    /// The collision table itself: a table tagged as another kind
    /// (`kind = "interaction"`, `Kind = "block_support"`) is that
    /// loader's geometry, not collision, however well-formed its
    /// shapes are -- publishing it here would silently reinterpret
    /// interaction/support shapes (powder snow's full support cube
    /// over its empty collision shape) as collision. The delegating
    /// loaders check their own kind tag, then share the shape parser
    /// through [`Self::from_table`]; an untagged table or one tagged
    /// `collision` under either spelling is this table.
    pub fn from_nbt(tag: &Tag, registry: &'r BlockRegistry) -> io::Result<Self> {
        if !Self::is_collision_kind(tag) {
            return Err(invalid("not a collision shape table"));
        }
        Self::parse_table(
            BlockTable::check(tag, registry, "collision")?,
            TableIntent::Collision,
        )
    }
    fn is_collision_kind(tag: &Tag) -> bool {
        match (tag.get("kind"), tag.get("Kind")) {
            (None, None) => true,
            (Some(Tag::String(value)), None) | (None, Some(Tag::String(value))) => {
                *value == "collision"
            }
            _ => false,
        }
    }
    /// The collision table itself on the route production table
    /// loaders take: a `BlockTableFile` read checks the `states`
    /// identities while streaming and hands over the checked
    /// [`BlockTable`], so a file loader cannot go through
    /// [`Self::from_nbt`] without materializing that tree. Loading
    /// the collision file through the shared [`Self::from_table`]
    /// instead would skip the kind check above entirely, publishing
    /// a swapped interaction/support bundle file as collision
    /// geometry; this entry point keeps the check on that route.
    pub fn from_collision_table(table: BlockTable<'_, 'r>) -> io::Result<Self> {
        if !Self::is_collision_kind(table.tag()) {
            return Err(invalid("not a collision shape table"));
        }
        Self::parse_table(table, TableIntent::Collision)
    }
    /// The shared shape-table parser the interaction, support and
    /// occlusion loaders delegate to after checking their own kind
    /// tag (occlusion carries none): it accepts only the table
    /// kinds those loaders serve, so a collision-tagged table is
    /// refused here rather than published as interaction, support
    /// or occlusion geometry, and an untagged table is occlusion,
    /// whose reader consumes only the cached shapes -- declared
    /// context rows or scaffolding states in it would be silently
    /// dropped, so they are refused too. A caller loading the
    /// collision table itself must go through [`Self::from_nbt`]
    /// or [`Self::from_collision_table`], which establish that
    /// intent from the kind tag.
    pub fn from_table(table: BlockTable<'_, 'r>) -> io::Result<Self> {
        Self::parse_table(table, TableIntent::Shared)
    }
    fn parse_table(table: BlockTable<'_, 'r>, intent: TableIntent) -> io::Result<Self> {
        let (tag, registry) = (table.tag(), table.registry());
        if tag.get("DataVersion") != Some(&Tag::Int(DATA_VERSION)) {
            return Err(invalid("collision DataVersion mismatch"));
        }
        // The table schema is fixed, as with the shape entries and context
        // rows below: an unknown root field (say a newer exporter's
        // per-state dynamic-shape list) must not be silently dropped while
        // the cached shapes are published as unconditional collision.
        // `kind`/`Kind` are the table-kind tags the interaction and
        // support tables carry into this same parser.
        const TABLE_KEYS: [&str; 8] = [
            "DataVersion",
            "states",
            "kind",
            "Kind",
            "shapes",
            "cached_shapes",
            "context_shapes",
            "scaffolding_collision",
        ];
        let Tag::Compound(fields) = tag else {
            return Err(invalid("collision table is not a compound"));
        };
        // Keys compare against the known names allocation-free
        // (`JavaString: PartialEq<&str>`): decoding every key to a
        // `String` first allocated per key per shape entry below. A
        // key holding an unpaired surrogate equals no `&str`, so it
        // is still unknown and refused, never lossily matched.
        if fields
            .keys()
            .any(|key| !TABLE_KEYS.iter().any(|known| key == known))
        {
            return Err(invalid("unknown collision table field"));
        }
        // The kind tags are the only fields whose value this parser does
        // not otherwise read (the interaction/support parsers check theirs
        // before delegating here), so a malformed one must not slip past
        // the strict schema above: a non-string tag, both spellings at
        // once (no exporter emits both; each delegating table carries
        // exactly one), or a value no table through this route carries
        // (an unknown or cross-spelled kind, e.g. a support table tagged
        // `kind` instead of `Kind`) is a table this schema does not
        // describe, and publishing its shapes would silently
        // reinterpret another table's geometry. The route matters: a
        // `collision` tag is this table only through the collision
        // entry points, never through the shared parser the delegating
        // loaders use, and their kinds are never collision. An untagged
        // table is collision through those entry points and occlusion
        // through the shared parser.
        let collision_intent = intent == TableIntent::Collision;
        let (kind_ok, interaction_table, support_table, occlusion_table) =
            match (tag.get("kind"), tag.get("Kind")) {
                (None, None) => (true, false, false, !collision_intent),
                (Some(Tag::String(value)), None) => (
                    (*value == "interaction" && !collision_intent)
                        || (*value == "collision" && collision_intent),
                    *value == "interaction" && !collision_intent,
                    false,
                    false,
                ),
                (None, Some(Tag::String(value))) => (
                    (*value == "block_support" && !collision_intent)
                        || (*value == "collision" && collision_intent),
                    false,
                    *value == "block_support" && !collision_intent,
                    false,
                ),
                _ => (false, false, false, false),
            };
        if !kind_ok {
            return Err(invalid("invalid collision table kind tag"));
        }
        // Per-context rows and the scaffolding-collision list are
        // collision-table facts: support has no per-context or
        // scaffolding answer, so either field in a support table
        // declares data its registry would silently drop while
        // publishing the cached shape as the unconditional support
        // shape. The support loader refuses both before delegating
        // here; refusing them in the parser too (as the interaction
        // drops below are refused) keeps a support table that
        // reaches this parser directly from retaining collision
        // contexts/scaffolding states no support query would read.
        if support_table
            && (tag.get("context_shapes").is_some()
                || tag.get("scaffolding_collision").is_some())
        {
            return Err(invalid("collision-only field in cached support data"));
        }
        let Some(Tag::List(entries)) = tag.get("shapes") else {
            return Err(invalid("missing collision shapes"));
        };
        // Each state can add a cached shape, four outline, four collision
        // and one interaction shape. The canonical empty/block singletons
        // are table-level entries no state adds, so they sit outside that
        // per-state budget: a small registry whose states use all ten
        // slots with distinct shapes still carries both singletons, and
        // counting them against the budget rejected such a table.
        if entries.len() > registry.len().saturating_mul(10).saturating_add(2) {
            return Err(invalid("too many cached collision shapes"));
        }
        let mut shapes = Vec::with_capacity(entries.len());
        let mut canonical_identities = true;
        let mut seen_canonical = [false; 3];
        // Pre-sized to the entry count: growing this map rehashes every
        // stored `GridKey`, and each key hashes its full coordinate and
        // occupancy vectors, so incremental growth would re-walk all of
        // them on every resize.
        let mut grids = HashMap::<GridKey, VoxelShape>::with_capacity(entries.len());
        for entry in entries {
            // The exporter's shape schema is fixed, as with the context
            // rows below: an unknown field (say a newer exporter's
            // context-dependence flag) must not be silently dropped while
            // the cached shape is published as unconditional collision.
            const SHAPE_KEYS: [&str; 9] = [
                "canonical",
                "x",
                "y",
                "z",
                "occupied",
                "cube",
                "cube_axes",
                "discrete_min",
                "discrete_max",
            ];
            let Tag::Compound(fields) = entry else {
                return Err(invalid("collision shape entry is not a compound"));
            };
            if fields
                .keys()
                .any(|key| !SHAPE_KEYS.iter().any(|known| key == known))
            {
                return Err(invalid("unknown collision shape field"));
            }
            let canonical = match entry.get("canonical") {
                None => {
                    canonical_identities = false;
                    0
                }
                Some(Tag::Byte(value @ 0..=2)) => *value as usize,
                _ => return Err(invalid("invalid canonical collision identity")),
            };
            if canonical != 0 {
                if seen_canonical[canonical] {
                    return Err(invalid("duplicate canonical collision identity"));
                }
                seen_canonical[canonical] = true;
            }
            let mut coords: [Vec<f64>; 3] = std::array::from_fn(|_| Vec::new());
            // The exporter's own bit patterns, kept for the grid key
            // below: for the finite coordinates accepted here they are
            // exactly `coords[i][j].to_bits()` (so `-0.0` stays a
            // distinct grid from `0.0`, as before), and recording them
            // in the parse pass spares re-walking every coordinate to
            // rebuild them for the key.
            let mut coord_bits: [Vec<u64>; 3] = std::array::from_fn(|_| Vec::new());
            for (i, axis) in ["x", "y", "z"].into_iter().enumerate() {
                let Some(Tag::LongArray(bits)) = entry.get(axis) else {
                    return Err(invalid("missing collision coordinates"));
                };
                // Mirror VoxelShape's coordinate cap before cloning the
                // array: a malformed entry must not amplify into an owned
                // grid first. Non-finite bounds are refused here too:
                // VoxelShape only rejects NaN, so an infinite coordinate
                // would otherwise publish a shape whose bounds poison
                // every collision query (and whose outline edges the
                // snapshot restore already refuses as non-finite).
                if bits.len() > 1_048_577 {
                    return Err(invalid("collision coordinates too large"));
                }
                // One pass records the coordinates and both verdicts
                // below (this used to re-walk the axis for the finite
                // check, again for the increasing check, and a third
                // time for the grid key); the errors still report in
                // the same order, finite before increasing.
                coords[i].reserve(bits.len());
                coord_bits[i].reserve(bits.len());
                let mut all_finite = true;
                let mut strictly_increasing = true;
                let mut previous: Option<f64> = None;
                for b in bits {
                    let pattern = *b as u64;
                    let value = f64::from_bits(pattern);
                    all_finite &= value.is_finite();
                    if previous.is_some_and(|prev| prev >= value) {
                        strictly_increasing = false;
                    }
                    previous = Some(value);
                    coords[i].push(value);
                    coord_bits[i].push(pattern);
                }
                if !all_finite {
                    return Err(invalid("non-finite collision coordinates"));
                }
                // VoxelShape only refuses descending coordinates, so a
                // repeated coordinate would publish a zero-width occupied
                // cell: a plane/line/point with `Some` bounds and
                // `is_empty() == false`, yet no volume to collide with.
                // Exported grids merge their coordinates, so a repeat is
                // malformed data, not a shape to harmonize.
                if !strictly_increasing {
                    return Err(invalid("collision coordinates not strictly increasing"));
                }
                // Finite endpoints are not enough: opposite extremes such
                // as -1e308..1e308 overflow the axis span to infinity, so
                // the published shape's extent poisons bounds and sweep
                // arithmetic exactly as an infinite coordinate would.
                if coords[i].len() >= 2
                    && !(coords[i][coords[i].len() - 1] - coords[i][0]).is_finite()
                {
                    return Err(invalid("collision coordinate span is not finite"));
                }
            }
            // `edges()` walks (sx+1)(sy+1)(sz+1) grid points, which the
            // occupancy size does not bound: a degenerate axis (size 0)
            // makes `occupied` empty while the other axes stay huge, so a
            // small table could publish a shape whose edge walk hangs
            // (~10^12 points) for any consumer, not only the outline rows
            // checked below. Non-degenerate shapes are already bounded by
            // VoxelShape's cell cap (walk <= ~4.2M at 1,048,576 cells), so
            // this cap refuses only degenerate amplification.
            let walk = coords
                .iter()
                .try_fold(1usize, |acc, axis| acc.checked_mul(axis.len().max(1)));
            if walk.is_none_or(|walk| walk > 16_777_216) {
                return Err(invalid("collision shape grid too large"));
            }
            let Some(Tag::ByteArray(bits)) = entry.get("occupied") else {
                return Err(invalid("missing collision occupancy"));
            };
            let cells = coords
                .iter()
                .try_fold(1usize, |acc, axis| {
                    acc.checked_mul(axis.len().saturating_sub(1))
                })
                .ok_or_else(|| invalid("collision grid too large"))?;
            if cells != bits.len() {
                return Err(invalid("collision occupancy size mismatch"));
            }
            // Validate while converting, not in a separate walk over
            // up to a million cells; the verdict (and its place after
            // the size check above) is unchanged.
            let mut occupied = Vec::with_capacity(bits.len());
            let mut occupancy_valid = true;
            for b in bits {
                occupancy_valid &= *b == 0 || *b == 1;
                occupied.push(*b != 0);
            }
            if !occupancy_valid {
                return Err(invalid("invalid collision occupancy"));
            }
            let Some(Tag::Byte(cube_axes)) = entry.get("cube_axes") else {
                return Err(invalid("missing cube-coordinate metadata"));
            };
            if *cube_axes < 0 || *cube_axes > 7 {
                return Err(invalid("invalid cube-coordinate metadata"));
            }
            let coordinate_cubes = [cube_axes & 1 != 0, cube_axes & 2 != 0, cube_axes & 4 != 0];
            let discrete_bounds = |name| -> io::Result<[i32; 3]> {
                let Some(Tag::IntArray(values)) = entry.get(name) else {
                    return Err(invalid("missing collision discrete extrema"));
                };
                values
                    .as_slice()
                    .try_into()
                    .map_err(|_| invalid("invalid collision discrete extrema length"))
            };
            let min = discrete_bounds("discrete_min")?;
            let max = discrete_bounds("discrete_max")?;
            let cube = match entry.get("cube") {
                Some(Tag::Byte(0)) => false,
                Some(Tag::Byte(1)) => true,
                _ => return Err(invalid("invalid collision cube flag")),
            };
            // Move the converted occupancy into the key instead of
            // cloning the exporter bytes beside it: a shape can carry
            // up to a million cells, so the clone was a second
            // allocation and copy of the whole occupancy per entry.
            // Construction and the canonical check below read it back
            // through `grid_entry.key()`.
            let key = GridKey {
                coords: coord_bits,
                occupied,
                cube,
                axes: *cube_axes as u8,
                min,
                max,
            };
            // One entry lookup, not get-then-entry: `GridKey` hashing
            // walks every coordinate and occupancy byte, so probing the
            // map twice per shape entry doubled that cost for the whole
            // table. The entry is held across construction and the
            // canonical check below, then filled only if vacant, which
            // preserves the previous semantics exactly: a duplicate grid
            // (key equality covers coords, occupancy, cube/axes and
            // discrete bounds, so the skipped construction checks cannot
            // differ) gets a fresh identity, and a canonical duplicate
            // still validates and resolves to the singleton without
            // replacing the stored grid.
            let grid_entry = grids.entry(key);
            let shape = if let Entry::Occupied(existing) = &grid_entry {
                existing.get().fresh_identity()
            } else {
                match cube {
                    false => VoxelShape::from_mixed_grid(
                        coords,
                        &grid_entry.key().occupied,
                        coordinate_cubes,
                    ),
                    true => {
                        if *cube_axes != 7 {
                            return Err(invalid("cube shape has array-coordinate metadata"));
                        }
                        let sizes = std::array::from_fn(|i| coords[i].len().saturating_sub(1));
                        let shape = VoxelShape::from_cube(sizes, &grid_entry.key().occupied)
                            .map_err(|e| invalid(e.to_string()))?;
                        for axis in Axis::ALL {
                            if shape
                                .coordinates(axis)
                                .iter()
                                .map(|v| v.to_bits())
                                .ne(coords[axis as usize].iter().map(|v| v.to_bits()))
                            {
                                return Err(invalid("cube collision coordinates differ"));
                            }
                        }
                        Ok(shape)
                    }
                }
                .map_err(|e| invalid(e.to_string()))?
                .with_discrete_bounds(min, max)
                .map_err(|e| invalid(e.to_string()))?
            };
            let shape = if canonical == 0 {
                shape
            } else {
                let reference = if canonical == 1 {
                    VoxelShape::empty()
                } else {
                    VoxelShape::block()
                };
                let expected_count = usize::from(canonical == 2);
                if cube != reference.is_cube()
                    || coordinate_cubes != reference.cube_coordinate_axes()
                    || grid_entry.key().occupied.len() != expected_count
                    || grid_entry.key().occupied.iter().any(|cell| !cell)
                    || min != [0; 3]
                    || max != [expected_count as i32; 3]
                    || Axis::ALL.into_iter().any(|axis| {
                        grid_entry.key().coords[axis as usize]
                            .iter()
                            .copied()
                            .ne(reference.coordinates(axis).iter().map(|v| v.to_bits()))
                    })
                {
                    return Err(invalid(
                        "canonical collision identity has different geometry",
                    ));
                }
                reference
            };
            if let Entry::Vacant(vacant) = grid_entry {
                vacant.insert(shape.clone());
            }
            shapes.push(shape);
        }
        // Tagging every entry is not enough: identity-dependent callers
        // compare against Horizon's `Shapes.empty()`/`Shapes.block()`
        // singletons, so both canonical identities must actually be present.
        // A table whose empty/full-cube geometry is merely tagged `0` holds
        // fresh identities and must not claim canonical ones.
        canonical_identities = canonical_identities && seen_canonical[1] && seen_canonical[2];
        let Some(Tag::IntArray(state_shapes)) = tag.get("cached_shapes") else {
            return Err(invalid("missing cached shape mapping"));
        };
        if state_shapes.len() != registry.len()
            || state_shapes
                .iter()
                .any(|id| *id < -1 || *id >= shapes.len() as i32)
        {
            return Err(invalid("invalid cached shape mapping"));
        }
        let mut contexts = HashMap::new();
        let mut outline_edges = HashMap::new();
        if let Some(rows) = tag.get("context_shapes") {
            let Tag::List(rows) = rows else {
                return Err(invalid("context shapes is not a list"));
            };
            // Per-context rows are a collision-table fact: the
            // occlusion reader that delegates here through the shared
            // parser (its table carries no kind tag) reads only the
            // cached shapes, so declared rows would be silently
            // dropped while the cached shape is published as the
            // whole occlusion answer -- the same silent drop the
            // support table is refused this field for above. An empty
            // list declares nothing and stays accepted.
            if occlusion_table && !rows.is_empty() {
                return Err(invalid("context shapes in occlusion shape table"));
            }
            if rows.len() > registry.len() {
                return Err(invalid("too many context shape rows"));
            }
            // Pre-sized like the grid map above: at registry scale
            // these maps hold a row per state (and up to four outline
            // entries per row, bounded by the shape count), so growing
            // them incrementally rehashed every stored row per resize.
            contexts.reserve(rows.len());
            outline_edges.reserve(rows.len().saturating_mul(4).min(shapes.len()));
            const KEYS: [&str; 9] = [
                "outline_item",
                "outline_player",
                "outline_living",
                "outline_other",
                "collision_item",
                "collision_player",
                "collision_living",
                "collision_other",
                "interaction",
            ];
            for row in rows {
                let Some(Tag::Int(state)) = row.get("state") else {
                    return Err(invalid("context shape missing state"));
                };
                if *state < 0 || *state as usize >= registry.len() {
                    return Err(invalid("context shape state outside registry"));
                }
                let Tag::Compound(fields) = row else {
                    return Err(invalid("context shape row is not a compound"));
                };
                // One pass over the row's fields, collecting the
                // declared columns by index: the previous shape
                // re-looked-up every column in the compound (eight
                // presence probes for the interaction check below,
                // then nine value probes), and each lookup re-encodes
                // its key and walks the map again, per row, at
                // registry scale. Collecting first and validating
                // afterwards in `KEYS` order preserves the error
                // precedence exactly: unknown field, then the
                // interaction-table refusal, then each column's
                // type/range in declaration order, whatever order
                // the compound stores its fields in.
                let mut declared: [Option<&Tag>; 9] = [None; 9];
                for (key, value) in fields {
                    if key == &"state" {
                        continue;
                    }
                    let Some(i) = KEYS.iter().position(|known| key == known) else {
                        return Err(invalid("unknown context shape field"));
                    };
                    declared[i] = Some(value);
                }
                // Outline/collision context columns are collision-table
                // facts: the interaction loader that delegates here reads
                // only the interaction column (cross-checking it against
                // the bound shape), so declared outline/collision rows in
                // an interaction table would be silently dropped while
                // its shapes are published as the whole table -- the
                // same silent drop the scaffolding list is refused for
                // below. Interaction-only rows stay accepted.
                if interaction_table && declared[..8].iter().any(Option::is_some) {
                    return Err(invalid(
                        "outline/collision context shape in interaction shape table",
                    ));
                }
                let mut ids = [None; 9];
                for (i, declared) in declared.into_iter().enumerate() {
                    let Some(id) = declared else {
                        continue;
                    };
                    let Tag::Int(id) = id else {
                        return Err(invalid("context shape reference is not an int"));
                    };
                    if *id < 0 || *id as usize >= shapes.len() {
                        return Err(invalid("context shape reference outside shapes"));
                    }
                    ids[i] = Some(*id as usize);
                    // One entry lookup, not contains-then-insert: a
                    // first-time outline shape was hashed twice, and
                    // at registry scale most outline references are
                    // first-time. A repeated reference stays one
                    // precomputed edge list, as before.
                    if i < 4 {
                        if let Entry::Vacant(vacant) = outline_edges.entry(*id as usize) {
                            // `edges()` walks (sx+1)(sy+1)(sz+1) grid points,
                            // which occupancy size does not bound: a degenerate
                            // axis (size 0) makes `occupied` empty while the
                            // other axes stay huge, so a small table could hang
                            // loading for ~10^12 iterations. Real outline shapes
                            // (all sizes >= 1, or the canonical empty) stay far
                            // below this cap; refuse the rest instead of hanging.
                            let sizes = shapes[*id as usize].sizes();
                            let walk = sizes
                                .iter()
                                .try_fold(1usize, |acc, size| acc.checked_mul(size + 1));
                            if walk.is_none_or(|walk| walk > 4_194_304) {
                                return Err(invalid("outline collision shape grid too large"));
                            }
                            vacant.insert(shapes[*id as usize].edges());
                        }
                    }
                }
                if ids.iter().all(Option::is_none)
                    || contexts.insert(BlockStateId(*state as u32), ids).is_some()
                {
                    return Err(invalid("empty or duplicate context shape row"));
                }
            }
        }
        let mut scaffolding_collision = std::collections::HashSet::new();
        if let Some(states) = tag.get("scaffolding_collision") {
            let Tag::IntArray(states) = states else {
                return Err(invalid("scaffolding_collision is not an int array"));
            };
            // Scaffolding-style collision is a collision-table fact: the
            // interaction loader that delegates here never reads this list
            // (its shapes answer `getInteractionShape` only), and neither
            // does the occlusion reader (its untagged table answers
            // `getOcclusionShape` from the cached shapes only), so
            // declared states in either table would be silently dropped
            // while its shapes are published as the whole table -- the
            // same silent drop the support loader refuses this field for.
            // An empty list declares nothing and stays accepted.
            if (interaction_table || occlusion_table) && !states.is_empty() {
                return Err(invalid(if interaction_table {
                    "scaffolding_collision in interaction shape table"
                } else {
                    "scaffolding_collision in occlusion shape table"
                }));
            }
            if states.len() > registry.len() {
                return Err(invalid("too many scaffolding_collision states"));
            }
            scaffolding_collision.reserve(states.len());
            for &state in states {
                if state < 0 || state as usize >= registry.len() {
                    return Err(invalid("scaffolding_collision state outside registry"));
                }
                if !scaffolding_collision.insert(BlockStateId(state as u32)) {
                    return Err(invalid("duplicate scaffolding_collision state"));
                }
            }
        }
        Ok(Self {
            registry,
            shapes,
            state_shapes: state_shapes.clone(),
            grid_count: grids.len(),
            canonical_identities,
            contexts,
            outline_edges,
            scaffolding_collision,
        })
    }
    /// Whether `state` is a declared mod block using scaffolding-style collision.
    pub fn is_scaffolding_collision(&self, state: BlockStateId) -> bool {
        self.scaffolding_collision.contains(&state)
    }
    fn context_shape_id(
        &self,
        state: BlockStateId,
        kind: EntityContextKind,
        offset: usize,
    ) -> Option<usize> {
        let kind = kind.index()?;
        self.contexts.get(&state)?[offset + kind]
    }
    pub fn context_collision_shape(
        &self,
        state: BlockStateId,
        kind: EntityContextKind,
    ) -> Option<&VoxelShape> {
        Some(&self.shapes[self.context_shape_id(state, kind, 4)?])
    }
    /// Every distinct declared physical variant participates in conservative
    /// cursor metadata. The same shape declared for several entity kinds is
    /// one variant, yielded once in declaration order.
    pub fn collision_variants(&self, state: BlockStateId) -> impl Iterator<Item = &VoxelShape> {
        // Dedup is by physical shape, not only by entry id: the table may
        // declare the same grid as two entries (the parser gives the second
        // a fresh identity, as Java would for a separately constructed
        // shape), and two entity kinds referencing those entries declare
        // one physical variant, not two. Identical box lists are the same
        // covered volume; shapes whose boxes differ are never merged.
        // Box lists alone do not determine the axis extrema consumers
        // read, though: an empty shape's boxes are empty whatever its
        // discrete bounds retain, so a quantized empty variant spanning
        // past the cell (finite `min`/`max` from its retained discrete
        // range) merged into the canonical empty variant (infinite
        // extrema) would hide that reach from the scan's `large` flag.
        // The extrema are part of the variant identity; for nonempty
        // shapes they follow from the boxes, so nothing else changes.
        // At most four declared variants, so they collect in a stack
        // array: this runs once per state while the scan flags are
        // built, and a heap `Vec` per state with declared variants
        // was pure allocation churn. A repeated entry id (the common
        // case: several kinds declare the same entry) is also one
        // variant by construction, so it is skipped before the
        // box-list comparison below, which only distinct entries
        // with equal grids still need.
        let mut variants: [Option<&VoxelShape>; 4] = [None; 4];
        let mut count = 0;
        let mut seen_ids: [Option<usize>; 4] = [None; 4];
        let mut seen_count = 0;
        if let Some(ids) = self.contexts.get(&state) {
            for id in ids[4..8].iter().copied().flatten() {
                if seen_ids[..seen_count].contains(&Some(id)) {
                    continue;
                }
                seen_ids[seen_count] = Some(id);
                seen_count += 1;
                let shape = &self.shapes[id];
                if !variants[..count].iter().flatten().any(|seen| {
                    seen.boxes() == shape.boxes()
                        && Axis::ALL.into_iter().all(|axis| {
                            seen.min(axis) == shape.min(axis)
                                && seen.max(axis) == shape.max(axis)
                        })
                }) {
                    variants[count] = Some(shape);
                    count += 1;
                }
            }
        }
        variants.into_iter().flatten()
    }
    /// Older exports omit native canonical identities, and an export that tags
    /// every shape but never declares the canonical empty/block singletons
    /// holds only fresh identities for that geometry. Such imports retain
    /// their local alias graph but cannot support identity-dependent world
    /// iteration.
    pub fn has_canonical_identities(&self) -> bool {
        self.canonical_identities
    }
    pub fn cached_state_count(&self) -> usize {
        self.state_shapes.iter().filter(|id| **id >= 0).count()
    }
    /// None means vanilla must call block behavior for this state. It does not
    /// mean air, an empty shape, or permission to ignore a collision.
    pub fn cached_shape(&self, state: BlockStateId) -> io::Result<Option<&VoxelShape>> {
        let id = *self
            .state_shapes
            .get(state.0 as usize)
            .ok_or_else(|| invalid("collision state outside registry"))?;
        Ok(if id < 0 {
            None
        } else {
            Some(&self.shapes[id as usize])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> &'static BlockRegistry {
        let names = ["minecraft:air", "minecraft:stone", "mymod:pipe"];
        Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(DATA_VERSION)),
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

    /// The route the interaction/support/occlusion loaders take
    /// after checking their own kind tag (occlusion carries none):
    /// the shared shape parser, not the collision-table entry point.
    fn from_shared_table<'r>(
        tag: &Tag,
        registry: &'r BlockRegistry,
    ) -> io::Result<CachedCollisionRegistry<'r>> {
        CachedCollisionRegistry::from_table(BlockTable::check(tag, registry, "collision")?)
    }

    fn shape_entry(
        canonical: Option<i8>,
        coords: [[f64; 2]; 3],
        occupied: Vec<u8>,
        cube: i8,
        cube_axes: i8,
        discrete_max: [i32; 3],
    ) -> Tag {
        let bits = |axis: [f64; 2]| {
            Tag::LongArray(axis.iter().map(|v| v.to_bits() as i64).collect())
        };
        let mut fields = vec![
            ("x", bits(coords[0])),
            ("y", bits(coords[1])),
            ("z", bits(coords[2])),
            ("occupied", Tag::ByteArray(occupied)),
            ("cube", Tag::Byte(cube)),
            ("cube_axes", Tag::Byte(cube_axes)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(discrete_max.to_vec())),
        ];
        if let Some(canonical) = canonical {
            fields.push(("canonical", Tag::Byte(canonical)));
        }
        Tag::compound(fields)
    }

    /// Air caches the canonical empty shape, stone is uncached (`None`, never
    /// air), and the mod pipe caches a half slab with declared context shapes.
    fn table(registry: &BlockRegistry, scaffolding: Vec<i32>) -> Tag {
        let states = (0..registry.len() as u32)
            .map(|id| registry.state(BlockStateId(id)).unwrap().to_nbt())
            .collect();
        Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            ("states", Tag::List(states)),
            (
                "shapes",
                Tag::List(vec![
                    // Canonical empty: one coordinate per axis, no cells.
                    Tag::compound([
                        ("canonical", Tag::Byte(1)),
                        ("x", Tag::LongArray(vec![0])),
                        ("y", Tag::LongArray(vec![0])),
                        ("z", Tag::LongArray(vec![0])),
                        ("occupied", Tag::ByteArray(Vec::new())),
                        ("cube", Tag::Byte(0)),
                        ("cube_axes", Tag::Byte(0)),
                        ("discrete_min", Tag::IntArray(vec![0; 3])),
                        ("discrete_max", Tag::IntArray(vec![0; 3])),
                    ]),
                    shape_entry(
                        Some(2),
                        [[0.0, 1.0]; 3],
                        vec![1],
                        1,
                        7,
                        [1; 3],
                    ),
                    shape_entry(
                        None,
                        [[0.0, 1.0], [0.0, 0.5], [0.0, 1.0]],
                        vec![1],
                        0,
                        0,
                        [1; 3],
                    ),
                ]),
            ),
            ("cached_shapes", Tag::IntArray(vec![0, -1, 2])),
            (
                "context_shapes",
                Tag::List(vec![Tag::compound([
                    ("state", Tag::Int(2)),
                    ("outline_player", Tag::Int(2)),
                    ("collision_item", Tag::Int(2)),
                    ("collision_player", Tag::Int(2)),
                    ("collision_living", Tag::Int(1)),
                    ("interaction", Tag::Int(2)),
                ])]),
            ),
            ("scaffolding_collision", Tag::IntArray(scaffolding)),
        ])
    }

    #[test]
    fn cached_context_and_scaffolding_slices_resolve() {
        let registry = registry();
        let cached = CachedCollisionRegistry::from_nbt(&table(registry, vec![2]), registry)
            .unwrap();
        let (air, stone, pipe) = (BlockStateId(0), BlockStateId(1), BlockStateId(2));
        assert!(cached.cached_shape(air).unwrap().unwrap().is_empty());
        assert!(cached.cached_shape(air).unwrap().unwrap().is_empty_identity());
        // Uncached is explicit `None`, distinct from the empty shape.
        assert!(cached.cached_shape(stone).unwrap().is_none());
        let slab = cached.cached_shape(pipe).unwrap().unwrap();
        assert_eq!(slab.max(Axis::Y), 0.5);
        assert_eq!(cached.cached_state_count(), 2);
        assert!(!cached.has_canonical_identities());
        assert!(cached.is_scaffolding_collision(pipe));
        assert!(!cached.is_scaffolding_collision(stone));
        // Item and player declare the same shape: one distinct variant, then
        // the living full cube.
        let variants: Vec<_> = cached.collision_variants(pipe).collect();
        assert_eq!(variants.len(), 2);
        assert_eq!(variants[0].max(Axis::Y), 0.5);
        assert!(variants[1].is_block());
        assert_eq!(
            cached
                .context_collision_shape(pipe, EntityContextKind::Living)
                .unwrap()
                .max(Axis::Y),
            1.0
        );
        assert!(cached.cached_shape(BlockStateId(3)).is_err());
    }

    #[test]
    fn collision_variants_dedup_duplicate_grid_entries() {
        let registry = registry();
        let mut tag = table(registry, vec![]);
        // Duplicate the half-slab entry as a fourth shape and point the
        // player column at the duplicate: item and player then declare
        // the same physical variant through two entries (fresh
        // identities), so it is yielded once, before the living cube.
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        let duplicate = entries[2].clone();
        entries.push(duplicate);
        let Some(Tag::List(rows)) = tag.get_mut("context_shapes") else {
            unreachable!()
        };
        rows[0].insert("collision_player", Tag::Int(3));
        let cached = CachedCollisionRegistry::from_nbt(&tag, registry).unwrap();
        let pipe = BlockStateId(2);
        assert!(
            !cached
                .context_collision_shape(pipe, EntityContextKind::Item)
                .unwrap()
                .same_identity(
                    cached
                        .context_collision_shape(pipe, EntityContextKind::Player)
                        .unwrap()
                )
        );
        let variants: Vec<_> = cached.collision_variants(pipe).collect();
        assert_eq!(variants.len(), 2);
        assert_eq!(variants[0].max(Axis::Y), 0.5);
        assert!(variants[1].is_block());
    }

    #[test]
    fn collision_variants_repeated_and_sparse_ids_keep_declaration_order() {
        // Regression for the stack-array collection: a repeated entry
        // id across kinds is yielded once, sparse columns (only
        // living/other declared) compact in declaration order with no
        // gaps, and a state with no context row yields nothing.
        let registry = registry();
        let pipe = BlockStateId(2);
        let mut tag = table(registry, vec![]);
        let Some(Tag::List(rows)) = tag.get_mut("context_shapes") else {
            unreachable!()
        };
        rows[0].remove("collision_item");
        rows[0].remove("collision_player");
        rows[0].insert("collision_other", Tag::Int(2));
        let cached = CachedCollisionRegistry::from_nbt(&tag, registry).unwrap();
        let variants: Vec<_> = cached.collision_variants(pipe).collect();
        assert_eq!(variants.len(), 2);
        assert!(variants[0].is_block());
        assert_eq!(variants[1].max(Axis::Y), 0.5);
        assert_eq!(cached.collision_variants(BlockStateId(1)).count(), 0);
        // All four kinds declare the same slab entry: one variant.
        let mut tag = table(registry, vec![]);
        let Some(Tag::List(rows)) = tag.get_mut("context_shapes") else {
            unreachable!()
        };
        rows[0].insert("collision_living", Tag::Int(2));
        rows[0].insert("collision_other", Tag::Int(2));
        let cached = CachedCollisionRegistry::from_nbt(&tag, registry).unwrap();
        let variants: Vec<_> = cached.collision_variants(pipe).collect();
        assert_eq!(variants.len(), 1);
        assert_eq!(variants[0].max(Axis::Y), 0.5);
    }

    #[test]
    fn canonical_duplicate_after_untagged_grid_keeps_singleton_identity() {
        // Regression for the single-entry grid lookup: the untagged
        // full cube is stored first, so the canonical block entry that
        // follows is a duplicate grid. It must still validate and
        // resolve to the `Shapes.block()` singleton (not the fresh
        // identity a plain duplicate gets, and not replace the stored
        // grid), while the untagged entry keeps its own identity.
        let registry = registry();
        let mut tag = table(registry, vec![]);
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        entries.push(shape_entry(
            Some(0),
            [[0.0, 1.0]; 3],
            vec![1],
            1,
            7,
            [1; 3],
        ));
        // Order: canonical empty, untagged cube, slab, canonical block.
        entries.swap(1, 3);
        let Some(Tag::IntArray(cached_shapes)) = tag.get_mut("cached_shapes") else {
            unreachable!()
        };
        cached_shapes[1] = 1;
        let Some(Tag::List(rows)) = tag.get_mut("context_shapes") else {
            unreachable!()
        };
        rows[0].insert("collision_living", Tag::Int(3));
        let cached = CachedCollisionRegistry::from_nbt(&tag, registry).unwrap();
        // Four entries, three distinct grids: the canonical block is a
        // duplicate of the untagged cube's grid.
        assert_eq!(cached.shapes.len(), 4);
        assert_eq!(cached.grid_count, 3);
        let untagged = cached.cached_shape(BlockStateId(1)).unwrap().unwrap();
        let canonical = cached
            .context_collision_shape(BlockStateId(2), EntityContextKind::Living)
            .unwrap();
        assert!(untagged.is_block());
        assert!(canonical.is_block());
        assert!(!untagged.same_identity(canonical));
        // The slab entry is untagged, so the table as a whole still
        // cannot claim canonical identities.
        assert!(!cached.has_canonical_identities());
    }

    #[test]
    fn collision_variants_keep_empty_shape_with_retained_extrema() {
        let registry = registry();
        let mut tag = table(registry, vec![]);
        // A quantized empty shape: no occupied cells (so its box list is
        // empty, like the canonical empty shape's), but its retained
        // discrete range spans x = -5..5, so its axis extrema are finite
        // and reach past the cell where the canonical empty shape's are
        // infinite. Declared for another entity kind, it is a distinct
        // variant: merging it into the canonical empty one by box list
        // alone would hide that reach from consumers reading min/max.
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        entries.push(Tag::compound([
            (
                "x",
                Tag::LongArray(
                    [-5.0f64, 0.0, 5.0]
                        .iter()
                        .map(|v| v.to_bits() as i64)
                        .collect(),
                ),
            ),
            ("y", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("z", Tag::LongArray(vec![0, 1.0f64.to_bits() as i64])),
            ("occupied", Tag::ByteArray(vec![0, 0])),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![2, 1, 1])),
        ]));
        let Some(Tag::List(rows)) = tag.get_mut("context_shapes") else {
            unreachable!()
        };
        rows[0].insert("collision_item", Tag::Int(0));
        rows[0].insert("collision_player", Tag::Int(3));
        let cached = CachedCollisionRegistry::from_nbt(&tag, registry).unwrap();
        let variants: Vec<_> = cached.collision_variants(BlockStateId(2)).collect();
        // Canonical empty (item), retained-extrema empty (player), then
        // the living full cube: three variants, not two.
        assert_eq!(variants.len(), 3);
        assert!(variants[0].is_empty());
        assert_eq!(variants[0].min(Axis::X), f64::INFINITY);
        assert!(variants[1].is_empty());
        assert_eq!(variants[1].min(Axis::X), -5.0);
        assert_eq!(variants[1].max(Axis::X), 5.0);
        assert!(variants[2].is_block());
    }

    #[test]
    fn canonical_identities_require_both_singletons() {
        let registry = registry();
        let states = (0..registry.len() as u32)
            .map(|id| registry.state(BlockStateId(id)).unwrap().to_nbt())
            .collect::<Vec<_>>();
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
        let block = shape_entry(Some(2), [[0.0, 1.0]; 3], vec![1], 1, 7, [1; 3]);
        // Full-cube geometry tagged as an ordinary shape: a fresh identity,
        // not `Shapes.block()`, however completely the table is tagged.
        let untagged_block = shape_entry(Some(0), [[0.0, 1.0]; 3], vec![1], 1, 7, [1; 3]);
        let make = |shapes: Vec<Tag>| {
            Tag::compound([
                ("DataVersion", Tag::Int(DATA_VERSION)),
                ("states", Tag::List(states.clone())),
                ("shapes", Tag::List(shapes)),
                ("cached_shapes", Tag::IntArray(vec![0; registry.len()])),
            ])
        };
        let both = CachedCollisionRegistry::from_nbt(&make(vec![empty.clone(), block]), registry)
            .unwrap();
        assert!(both.has_canonical_identities());
        assert!(both.cached_shape(BlockStateId(0)).unwrap().unwrap().is_empty_identity());
        let missing_block =
            CachedCollisionRegistry::from_nbt(&make(vec![empty, untagged_block]), registry)
                .unwrap();
        assert!(!missing_block.has_canonical_identities());
    }

    #[test]
    fn occupancy_size_mismatch_is_rejected() {
        let registry = registry();
        let mut tag = table(registry, vec![]);
        // Half-slab entry declares two occupied cells for a one-cell grid.
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        let Some(occupied) = entries[2].get_mut("occupied") else {
            unreachable!()
        };
        *occupied = Tag::ByteArray(vec![1, 1]);
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_err());
    }

    #[test]
    fn grid_key_keeps_exporter_bit_patterns_and_occupancy_is_validated() {
        // Regression for the single-pass parse: the grid key now
        // records the exporter's coordinate bit patterns directly
        // instead of re-deriving them from the parsed floats, so a
        // slab starting at `-0.0` must stay a distinct grid from the
        // fixture's `0.0` slab (equal by value, different bits),
        // while an exact repeat of the fixture slab stays a
        // duplicate grid. Occupancy validation folded into the
        // conversion pass must still refuse a byte other than 0/1.
        let registry = registry();
        let mut tag = table(registry, vec![]);
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        entries.push(shape_entry(
            None,
            [[-0.0, 1.0], [0.0, 0.5], [0.0, 1.0]],
            vec![1],
            0,
            0,
            [1; 3],
        ));
        let duplicate = entries[2].clone();
        entries.push(duplicate);
        let cached = CachedCollisionRegistry::from_nbt(&tag, registry).unwrap();
        assert_eq!(cached.shapes.len(), 5);
        // Empty, block, slab, `-0.0` slab: the exact repeat adds no grid.
        assert_eq!(cached.grid_count, 4);
        let mut tag = table(registry, vec![]);
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        *entries[2].get_mut("occupied").unwrap() = Tag::ByteArray(vec![2]);
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_err());
    }

    #[test]
    fn grid_key_occupancy_distinguishes_grids_and_outline_edges_stay_single() {
        // Regression for moving the converted occupancy into the grid
        // key (instead of cloning the exporter bytes beside it) and
        // for the single-entry outline-edge lookup: a slab with the
        // fixture slab's exact coordinates but its one cell
        // unoccupied is a different grid, an exact repeat of it is a
        // duplicate grid with a fresh identity, and declaring the
        // same outline shape for every entity kind still precomputes
        // exactly one edge list for it.
        let registry = registry();
        let mut tag = table(registry, vec![]);
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        entries.push(shape_entry(
            None,
            [[0.0, 1.0], [0.0, 0.5], [0.0, 1.0]],
            vec![0],
            0,
            0,
            [1; 3],
        ));
        let duplicate = entries[3].clone();
        entries.push(duplicate);
        let Some(Tag::List(rows)) = tag.get_mut("context_shapes") else {
            unreachable!()
        };
        for key in ["outline_item", "outline_living", "outline_other"] {
            rows[0].insert(key, Tag::Int(2));
        }
        let cached = CachedCollisionRegistry::from_nbt(&tag, registry).unwrap();
        assert_eq!(cached.shapes.len(), 5);
        // Empty, block, occupied slab, unoccupied slab: the exact
        // repeat of the unoccupied slab adds no grid.
        assert_eq!(cached.grid_count, 4);
        assert!(cached.shapes[3].is_empty());
        assert!(!cached.shapes[2].is_empty());
        assert!(!cached.shapes[3].same_identity(&cached.shapes[4]));
        assert_eq!(cached.outline_edges.len(), 1);
        assert!(!cached.outline_edges[&2].is_empty());
    }

    #[test]
    fn non_finite_coordinates_are_rejected() {
        let registry = registry();
        for bound in [f64::INFINITY, f64::NEG_INFINITY] {
            let mut tag = table(registry, vec![]);
            // Half-slab entry with an infinite x bound: VoxelShape alone
            // would accept it (only NaN is refused there).
            let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
                unreachable!()
            };
            let Some(x) = entries[2].get_mut("x") else {
                unreachable!()
            };
            let axis = if bound > 0.0 {
                vec![0, bound.to_bits() as i64]
            } else {
                vec![bound.to_bits() as i64, 0]
            };
            *x = Tag::LongArray(axis);
            assert!(
                CachedCollisionRegistry::from_nbt(&tag, registry).is_err(),
                "bound {bound} must be rejected"
            );
        }
    }

    #[test]
    fn overflowing_coordinate_span_is_rejected() {
        let registry = registry();
        // Both x bounds are finite and strictly increasing, but their span
        // overflows to infinity: the half slab would publish an infinite
        // extent despite passing the non-finite coordinate check.
        let mut tag = table(registry, vec![]);
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        let Some(x) = entries[2].get_mut("x") else {
            unreachable!()
        };
        *x = Tag::LongArray(vec![
            (-1e308f64).to_bits() as i64,
            1e308f64.to_bits() as i64,
        ]);
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_err());
        // A merely huge but finite span stays accepted: only the overflow
        // is refused, not large coordinates as such.
        let mut tag = table(registry, vec![]);
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        let Some(x) = entries[2].get_mut("x") else {
            unreachable!()
        };
        *x = Tag::LongArray(vec![(-1e308f64).to_bits() as i64, 0]);
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_ok());
    }

    #[test]
    fn repeated_coordinates_are_rejected() {
        let registry = registry();
        // Half-slab entry with a repeated x coordinate: its one occupied
        // cell would have zero width, publishing a plane as collision.
        // `-0.0`/`0.0` is the same repeat with different bits.
        for axis in [[0.0, 0.0], [-0.0, 0.0], [0.5, 0.5]] {
            let mut tag = table(registry, vec![]);
            let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
                unreachable!()
            };
            let Some(x) = entries[2].get_mut("x") else {
                unreachable!()
            };
            *x = Tag::LongArray(axis.iter().map(|v| v.to_bits() as i64).collect());
            assert!(
                CachedCollisionRegistry::from_nbt(&tag, registry).is_err(),
                "axis {axis:?} must be rejected"
            );
        }
    }

    #[test]
    fn unknown_shape_field_is_rejected() {
        let registry = registry();
        let mut tag = table(registry, vec![]);
        // A field this schema does not know (e.g. a newer exporter's
        // context-dependence flag on the half slab) must not be dropped
        // while the slab is published as unconditional collision.
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        entries[2].insert("context_dependent", Tag::Byte(1));
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_err());
    }

    #[test]
    fn unknown_table_field_is_rejected() {
        let registry = registry();
        // A root field this schema does not know (e.g. a newer exporter's
        // dynamic-state list) must not be dropped while the cached shapes
        // are published as unconditional collision. A `collision`
        // kind tag under either spelling stays accepted.
        let mut tag = table(registry, vec![]);
        tag.insert("dynamic_states", Tag::IntArray(vec![2]));
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_err());
        for key in ["kind", "Kind"] {
            let mut tag = table(registry, vec![]);
            tag.insert(key, Tag::String("collision".into()));
            assert!(
                CachedCollisionRegistry::from_nbt(&tag, registry).is_ok(),
                "{key} tag must stay accepted"
            );
        }
    }

    #[test]
    fn malformed_kind_tag_is_rejected() {
        let registry = registry();
        // A non-string kind tag was silently ignored while the table was
        // published as collision, unlike every other field's type check.
        for (key, value) in [
            ("kind", Tag::Int(7)),
            ("Kind", Tag::Byte(1)),
            ("kind", Tag::List(Vec::new())),
        ] {
            let mut tag = table(registry, vec![]);
            tag.insert(key, value);
            assert!(
                from_shared_table(&tag, registry).is_err(),
                "{key} with a non-string value must be rejected"
            );
        }
        // Both spellings at once: the interaction table carries `kind`,
        // the support table `Kind`, never both.
        let mut tag = table(registry, vec![]);
        tag.insert("kind", Tag::String("interaction".into()));
        tag.insert("Kind", Tag::String("block_support".into()));
        assert!(from_shared_table(&tag, registry).is_err());
        // Each delegating table's own tag alone stays accepted.
        for (key, value) in [("kind", "interaction"), ("Kind", "block_support")] {
            let mut tag = table(registry, vec![]);
            if value == "interaction" {
                // An interaction table carries interaction rows only;
                // the fixture's outline/collision columns are refused
                // there (see the interaction-context test below).
                tag.remove("context_shapes");
            }
            if value == "block_support" {
                // A support table carries neither collision-only
                // field; the parser refuses both there (see the
                // support-field test below).
                tag.remove("context_shapes");
                tag.remove("scaffolding_collision");
            }
            tag.insert(key, Tag::String(value.into()));
            assert!(
                from_shared_table(&tag, registry).is_ok(),
                "{key}={value} must stay accepted"
            );
        }
    }

    #[test]
    fn unknown_kind_value_is_rejected() {
        let registry = registry();
        // A string kind tag naming no table this parser serves (or a
        // delegating table's kind under the other spelling) was silently
        // ignored while the table was published as collision shapes.
        for (key, value) in [
            ("kind", "occlusion"),
            ("kind", "block_support"),
            ("Kind", "interaction"),
            ("Kind", "banana"),
        ] {
            let mut tag = table(registry, vec![]);
            tag.insert(key, Tag::String(value.into()));
            assert!(
                from_shared_table(&tag, registry).is_err(),
                "{key}={value} must be rejected"
            );
        }
    }

    #[test]
    fn other_kind_table_is_not_published_as_collision() {
        let registry = registry();
        // An otherwise well-formed interaction or support table is
        // that loader's geometry: the collision entry point must not
        // publish its shapes as collision (a swapped bundle file
        // would otherwise collide powder snow as its full support
        // cube). The shared parser still serves both delegating
        // loaders, and an untagged or collision-tagged table loads.
        let mut interaction = table(registry, vec![]);
        interaction.remove("context_shapes");
        interaction.insert("kind", Tag::String("interaction".into()));
        assert!(CachedCollisionRegistry::from_nbt(&interaction, registry).is_err());
        assert!(from_shared_table(&interaction, registry).is_ok());
        let mut support = table(registry, vec![]);
        support.remove("context_shapes");
        support.remove("scaffolding_collision");
        support.insert("Kind", Tag::String("block_support".into()));
        assert!(CachedCollisionRegistry::from_nbt(&support, registry).is_err());
        assert!(from_shared_table(&support, registry).is_ok());
        assert!(CachedCollisionRegistry::from_nbt(&table(registry, vec![]), registry).is_ok());
    }

    #[test]
    fn collision_table_entry_rejects_other_kind_tables() {
        let registry = registry();
        // Production file loaders hold a checked `BlockTable`, not a
        // tag tree, so they cannot use `from_nbt`; the checked entry
        // point must refuse a swapped interaction/support file the
        // same way, where the shared parser alone would publish its
        // shapes as collision.
        let from_collision_table = |tag: &Tag| {
            CachedCollisionRegistry::from_collision_table(BlockTable::check(
                tag, registry, "collision",
            )?)
        };
        let mut interaction = table(registry, vec![]);
        interaction.remove("context_shapes");
        interaction.insert("kind", Tag::String("interaction".into()));
        assert!(from_collision_table(&interaction).is_err());
        let mut support = table(registry, vec![]);
        support.remove("context_shapes");
        support.remove("scaffolding_collision");
        support.insert("Kind", Tag::String("block_support".into()));
        assert!(from_collision_table(&support).is_err());
        // An untagged table and a `collision` tag under either
        // spelling stay accepted on this route too.
        assert!(from_collision_table(&table(registry, vec![])).is_ok());
        for key in ["kind", "Kind"] {
            let mut tag = table(registry, vec![]);
            tag.insert(key, Tag::String("collision".into()));
            assert!(
                from_collision_table(&tag).is_ok(),
                "{key} tag must stay accepted"
            );
        }
    }

    #[test]
    fn collision_only_fields_in_a_support_table_are_rejected_by_the_parser() {
        let registry = registry();
        // The support loader refuses both fields before delegating,
        // but the shared parser retained them when a support table
        // reached it directly: declared context rows and
        // scaffolding states no support query reads, published
        // beside the support shapes. Either field, even empty, is
        // refused here as the interaction drops are.
        let mut tag = table(registry, vec![]);
        tag.insert("Kind", Tag::String("block_support".into()));
        assert!(from_shared_table(&tag, registry).is_err());
        for scaffolding in [vec![2], vec![]] {
            let mut tag = table(registry, scaffolding);
            tag.remove("context_shapes");
            tag.insert("Kind", Tag::String("block_support".into()));
            assert!(from_shared_table(&tag, registry).is_err());
        }
        // A plain support table (neither field) still loads through
        // the shared parser for the support loader.
        let mut tag = table(registry, vec![]);
        tag.remove("context_shapes");
        tag.remove("scaffolding_collision");
        tag.insert("Kind", Tag::String("block_support".into()));
        assert!(from_shared_table(&tag, registry).is_ok());
    }

    #[test]
    fn scaffolding_states_in_an_interaction_table_are_rejected() {
        let registry = registry();
        // The interaction loader delegates here but never reads the
        // scaffolding-collision list, so declared states would be
        // silently dropped. An empty list declares nothing, and a
        // collision table keeps its states.
        let mut tag = table(registry, vec![2]);
        tag.remove("context_shapes");
        tag.insert("kind", Tag::String("interaction".into()));
        assert!(from_shared_table(&tag, registry).is_err());
        let mut tag = table(registry, vec![]);
        tag.remove("context_shapes");
        tag.insert("kind", Tag::String("interaction".into()));
        assert!(from_shared_table(&tag, registry).is_ok());
        let mut tag = table(registry, vec![2]);
        tag.insert("kind", Tag::String("collision".into()));
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_ok());
    }

    #[test]
    fn outline_or_collision_context_in_an_interaction_table_is_rejected() {
        let registry = registry();
        // The interaction loader delegates here but reads only the
        // interaction column, so any outline/collision declaration in
        // an interaction table would be silently dropped while its
        // shapes are published as the whole table.
        for key in [
            "outline_item",
            "outline_player",
            "outline_living",
            "outline_other",
            "collision_item",
            "collision_player",
            "collision_living",
            "collision_other",
        ] {
            let mut tag = table(registry, vec![]);
            tag.insert(
                "context_shapes",
                Tag::List(vec![Tag::compound([
                    ("state", Tag::Int(2)),
                    (key, Tag::Int(2)),
                ])]),
            );
            tag.insert("kind", Tag::String("interaction".into()));
            assert!(
                from_shared_table(&tag, registry).is_err(),
                "{key} in an interaction table must be rejected"
            );
        }
        // An interaction-only row stays accepted (the loader
        // cross-checks it against the bound shape), and a collision
        // table keeps its full outline/collision/interaction row.
        let mut tag = table(registry, vec![]);
        tag.insert(
            "context_shapes",
            Tag::List(vec![Tag::compound([
                ("state", Tag::Int(2)),
                ("interaction", Tag::Int(2)),
            ])]),
        );
        tag.insert("kind", Tag::String("interaction".into()));
        assert!(from_shared_table(&tag, registry).is_ok());
        let mut tag = table(registry, vec![]);
        tag.insert("kind", Tag::String("collision".into()));
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_ok());
    }

    #[test]
    fn occlusion_table_rejects_collision_only_fields_and_collision_kind() {
        let registry = registry();
        // An untagged table through the shared parser is occlusion,
        // whose reader consumes only the cached shapes: the fixture's
        // declared context row and scaffolding states would be
        // silently dropped while its shapes are published as the
        // occlusion answer.
        assert!(from_shared_table(&table(registry, vec![]), registry).is_err());
        let mut tag = table(registry, vec![2]);
        tag.remove("context_shapes");
        assert!(from_shared_table(&tag, registry).is_err());
        // Empty lists declare nothing: a plain occlusion table loads.
        let mut tag = table(registry, vec![]);
        tag.remove("context_shapes");
        assert!(from_shared_table(&tag, registry).is_ok());
        tag.insert("context_shapes", Tag::List(Vec::new()));
        assert!(from_shared_table(&tag, registry).is_ok());
        // A collision-tagged table through the shared parser is not
        // interaction, support or occlusion geometry, however
        // well-formed; the collision entry point still accepts it,
        // and an untagged collision table keeps its context row and
        // scaffolding states through that entry point.
        for key in ["kind", "Kind"] {
            let mut tag = table(registry, vec![]);
            tag.remove("context_shapes");
            tag.remove("scaffolding_collision");
            tag.insert(key, Tag::String("collision".into()));
            assert!(
                from_shared_table(&tag, registry).is_err(),
                "{key}=collision through the shared parser must be rejected"
            );
            assert!(
                CachedCollisionRegistry::from_nbt(&tag, registry).is_ok(),
                "{key}=collision through the collision entry must stay accepted"
            );
        }
        assert!(CachedCollisionRegistry::from_nbt(&table(registry, vec![2]), registry).is_ok());
    }

    #[test]
    fn context_row_single_pass_keeps_error_precedence() {
        // Regression for collecting a row's columns in one field
        // pass instead of re-looking-up each column: the verdicts
        // and their precedence are unchanged. An unknown field is
        // refused before the interaction-table outline/collision
        // refusal, that refusal before the column's own type check,
        // and column validation still runs in declaration order
        // (`outline_item` before `collision_item`), not in the
        // compound's stored field order.
        let registry = registry();
        let row = |fields: Vec<(&str, Tag)>| {
            let mut tag = table(registry, vec![]);
            let mut fields = fields;
            fields.push(("state", Tag::Int(2)));
            tag.insert("context_shapes", Tag::List(vec![Tag::compound(fields)]));
            tag
        };
        let mut tag = row(vec![
            ("outline_player", Tag::Int(2)),
            ("bogus", Tag::Byte(1)),
        ]);
        tag.insert("kind", Tag::String("interaction".into()));
        assert_eq!(
            from_shared_table(&tag, registry)
                .err()
                .unwrap()
                .to_string(),
            "unknown context shape field"
        );
        let mut tag = row(vec![("outline_player", Tag::String("x".into()))]);
        tag.insert("kind", Tag::String("interaction".into()));
        assert_eq!(
            from_shared_table(&tag, registry)
                .err()
                .unwrap()
                .to_string(),
            "outline/collision context shape in interaction shape table"
        );
        let tag = row(vec![
            ("collision_item", Tag::String("x".into())),
            ("outline_item", Tag::Int(99)),
        ]);
        assert_eq!(
            CachedCollisionRegistry::from_nbt(&tag, registry)
                .err()
                .unwrap()
                .to_string(),
            "context shape reference outside shapes"
        );
        // A row declaring every column still resolves each one:
        // the slab for item/player/other, the cube for living.
        let tag = row(vec![
            ("outline_item", Tag::Int(2)),
            ("outline_player", Tag::Int(2)),
            ("outline_living", Tag::Int(1)),
            ("outline_other", Tag::Int(2)),
            ("collision_item", Tag::Int(2)),
            ("collision_player", Tag::Int(2)),
            ("collision_living", Tag::Int(1)),
            ("collision_other", Tag::Int(2)),
            ("interaction", Tag::Int(2)),
        ]);
        let cached = CachedCollisionRegistry::from_nbt(&tag, registry).unwrap();
        let variants: Vec<_> = cached.collision_variants(BlockStateId(2)).collect();
        assert_eq!(variants.len(), 2);
        assert_eq!(variants[0].max(Axis::Y), 0.5);
        assert!(variants[1].is_block());
    }

    #[test]
    fn duplicate_scaffolding_state_is_rejected() {
        let registry = registry();
        assert!(CachedCollisionRegistry::from_nbt(&table(registry, vec![2, 2]), registry).is_err());
        assert!(CachedCollisionRegistry::from_nbt(&table(registry, vec![3]), registry).is_err());
    }

    #[test]
    fn degenerate_outline_grid_is_rejected_instead_of_hanging() {
        let registry = registry();
        let mut tag = table(registry, vec![]);
        // Half-slab entry becomes a degenerate outline grid: x/z carry
        // 4097 coordinates each but y has one, so `occupied` is empty
        // (zero cells) while the edge walk would visit ~4097^2 points.
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        let wide = Tag::LongArray(
            (0..=4096i64)
                .map(|i| (i as f64 / 4096.0).to_bits() as i64)
                .collect(),
        );
        *entries[2].get_mut("x").unwrap() = wide.clone();
        *entries[2].get_mut("z").unwrap() = wide;
        *entries[2].get_mut("y").unwrap() = Tag::LongArray(vec![0]);
        *entries[2].get_mut("occupied").unwrap() = Tag::ByteArray(Vec::new());
        *entries[2].get_mut("discrete_max").unwrap() = Tag::IntArray(vec![0; 3]);
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_err());
    }

    #[test]
    fn degenerate_cached_grid_is_rejected_without_outline_reference() {
        let registry = registry();
        let mut tag = table(registry, vec![]);
        // Same degenerate grid as above, but the pipe no longer declares
        // it as an outline shape: it is only the cached/collision shape,
        // so the outline edge-walk check never sees it. Publishing it
        // would still hang any consumer that walks its edges.
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        let wide = Tag::LongArray(
            (0..=4096i64)
                .map(|i| (i as f64 / 4096.0).to_bits() as i64)
                .collect(),
        );
        *entries[2].get_mut("x").unwrap() = wide.clone();
        *entries[2].get_mut("z").unwrap() = wide;
        *entries[2].get_mut("y").unwrap() = Tag::LongArray(vec![0]);
        *entries[2].get_mut("occupied").unwrap() = Tag::ByteArray(Vec::new());
        *entries[2].get_mut("discrete_max").unwrap() = Tag::IntArray(vec![0; 3]);
        let Some(Tag::List(rows)) = tag.get_mut("context_shapes") else {
            unreachable!()
        };
        rows[0].remove("outline_player");
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_err());
    }

    #[test]
    fn shape_cap_counts_canonical_singletons_outside_the_per_state_budget() {
        let registry = registry();
        // The fixture carries both canonical singletons plus the pipe's
        // slab. Fill the table to the per-state budget (ten shapes per
        // state: cached, four outline, four collision, one interaction)
        // plus the two singletons with distinct slab heights: that table
        // is exactly what a small registry using every slot exports, and
        // it must load. One further entry is past every slot and the
        // singletons, and stays refused.
        let budget = registry.len() * 10 + 2;
        let mut tag = table(registry, vec![]);
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        for i in 0..budget - entries.len() {
            entries.push(shape_entry(
                None,
                [[0.0, 1.0], [0.0, (i + 1) as f64 / 64.0], [0.0, 1.0]],
                vec![1],
                0,
                0,
                [1; 3],
            ));
        }
        assert_eq!(entries.len(), budget);
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_ok());
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        entries.push(shape_entry(
            None,
            [[0.0, 1.0], [0.0, 0.75], [0.0, 1.0]],
            vec![1],
            0,
            0,
            [1; 3],
        ));
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_err());
    }

    #[test]
    fn unpaired_surrogate_field_key_is_rejected_at_every_level() {
        // Regression for the allocation-free key comparison: unknown
        // fields used to be caught by decoding each key with
        // `JavaString::to_string`, whose error on an unpaired
        // surrogate counted as unknown. Comparing keys directly
        // against the known names must keep that verdict at the
        // table, shape-entry and context-row levels -- a surrogate
        // key equals no known name, so it is refused, never
        // silently dropped or lossily matched.
        let registry = registry();
        let surrogate = || horizon_core::nbt::JavaString(vec![0xd800]);
        let mut tag = table(registry, vec![]);
        let Tag::Compound(fields) = &mut tag else {
            unreachable!()
        };
        fields.insert(surrogate(), Tag::Byte(1));
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_err());
        let mut tag = table(registry, vec![]);
        let Some(Tag::List(entries)) = tag.get_mut("shapes") else {
            unreachable!()
        };
        let Tag::Compound(fields) = &mut entries[2] else {
            unreachable!()
        };
        fields.insert(surrogate(), Tag::Byte(1));
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_err());
        let mut tag = table(registry, vec![]);
        let Some(Tag::List(rows)) = tag.get_mut("context_shapes") else {
            unreachable!()
        };
        let Tag::Compound(fields) = &mut rows[0] else {
            unreachable!()
        };
        fields.insert(surrogate(), Tag::Byte(1));
        assert!(CachedCollisionRegistry::from_nbt(&tag, registry).is_err());
        // The unmodified fixture's known keys still load.
        assert!(CachedCollisionRegistry::from_nbt(&table(registry, vec![]), registry).is_ok());
    }
}
