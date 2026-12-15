//! Jigsaw structure assembly: template pools, weighted element
//! selection, connector matching, depth-limited expansion, bounding
//! box collision, fallback (terminator) pools and terrain projection.
//!
//! This is the vanilla/Horizon-style machinery (pool -> element ->
//! connector -> target pool) adapted to Bedrock 1.21.50 and to the
//! embedded template set. The embedded templates carry no jigsaw
//! blocks, so connectors are declared per piece category in
//! `structures`/`dimensions` (edge-centre connectors, as in the
//! vanilla village/ancient-city/trail-ruins/bastion/end-city pools)
//! instead of being read from template block entities. Placement
//! itself still stamps the real templates through
//! `structures::place_template`, so block conversion, rotation and
//! foundations are shared with every other structure.
//!
//! Provenance: `can_attach` and the container-fit check are copied
//! from Horizon's `crates/horizon-world/src/worldgen/structure/
//! jigsaw.rs` (horizon-rust/horizon, LGPL-3.0-or-later; see
//! NOTICE.md) and adapted to synthesized connectors, marked at
//! each site. The remaining assembly semantics (junction-height
//! terrain matching, target-then-fallback candidate order,
//! expansion hack not exempting the start piece) follow the same
//! Horizon file / vanilla `JigsawPlacement`, rewritten for
//! Bedrock because our templates carry no jigsaw blocks, so
//! connectors are synthesized per category instead of read from
//! template block entities.

use crate::worldgen::PyRandom;
use std::collections::HashMap;

/// Facing of a connector. Horizontal dirs rotate with the piece;
/// vertical dirs are used by stacked pieces (end city towers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    East,
    South,
    West,
    North,
    Up,
    Down,
}

impl Dir {
    pub fn vec(self) -> (i32, i32, i32) {
        match self {
            Dir::East => (1, 0, 0),
            Dir::South => (0, 0, 1),
            Dir::West => (-1, 0, 0),
            Dir::North => (0, 0, -1),
            Dir::Up => (0, 1, 0),
            Dir::Down => (0, -1, 0),
        }
    }
    pub fn opposite(self) -> Dir {
        match self {
            Dir::East => Dir::West,
            Dir::West => Dir::East,
            Dir::South => Dir::North,
            Dir::North => Dir::South,
            Dir::Up => Dir::Down,
            Dir::Down => Dir::Up,
        }
    }
    /// Rotate a horizontal dir by `rot` quarter turns (same sense as
    /// `structures::place_template` rotation).
    pub fn rotated(self, rot: i32) -> Dir {
        let order = [Dir::East, Dir::South, Dir::West, Dir::North];
        match order.iter().position(|d| *d == self) {
            Some(i) => order[(i as i32 + rot).rem_euclid(4) as usize],
            None => self,
        }
    }
    pub fn is_horizontal(self) -> bool {
        !matches!(self, Dir::Up | Dir::Down)
    }
    pub fn name(self) -> &'static str {
        match self {
            Dir::East => "east",
            Dir::South => "south",
            Dir::West => "west",
            Dir::North => "north",
            Dir::Up => "up",
            Dir::Down => "down",
        }
    }
    pub fn from_name(name: &str) -> Option<Dir> {
        Some(match name {
            "east" => Dir::East,
            "south" => Dir::South,
            "west" => Dir::West,
            "north" => Dir::North,
            "up" => Dir::Up,
            "down" => Dir::Down,
            _ => return None,
        })
    }
}

/// How a piece's Y is chosen when it attaches (vanilla
/// `projection`): rigid keeps the parent Y, terrain_matching
/// projects onto the heightmap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    Rigid,
    TerrainMatching,
}

/// Joint type of a connector (vanilla `joint`): rollable allows any
/// rotation around the connector axis, aligned keeps orientation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joint {
    Rollable,
    Aligned,
}

/// One jigsaw connector on a piece, in piece-local coordinates
/// relative to the piece centre (x, z) and base Y.
#[derive(Clone, Debug)]
pub struct Connector {
    pub name: &'static str,
    /// Pool this connector expands into.
    pub target: &'static str,
    pub dir: Dir,
    pub offset: (i32, i32, i32),
    pub joint: Joint,
    /// Block left behind when expansion stops (vanilla final_state).
    pub final_state: &'static str,
}

impl Connector {
    pub fn new(name: &'static str, target: &'static str, dir: Dir,
               offset: (i32, i32, i32)) -> Connector {
        Connector { name, target, dir, offset, joint: Joint::Rollable,
                    final_state: "minecraft:air" }
    }
    fn rotated_offset(&self, rot: i32) -> (i32, i32, i32) {
        let (x, y, z) = self.offset;
        match rot.rem_euclid(4) {
            1 => (-z, y, x),
            2 => (-x, y, -z),
            3 => (z, y, -x),
            _ => (x, y, z),
        }
    }
}

/// Whether a target connector may attach to a source connector.
///
/// Copied from Horizon (`crates/horizon-world/src/worldgen/
/// structure/jigsaw.rs`, `can_attach`, horizon-rust/horizon,
/// LGPL-3.0-or-later) and adapted to our synthesized connectors:
/// Horizon compares the target jigsaw's name against the source
/// jigsaw's target pool name; our connectors carry the category
/// name on both sides ("street"/"house"/...), so the name check
/// is name == name. The facing and rollable/aligned checks are
/// Horizon's, unchanged.
pub fn can_attach(source: &Connector, target: &Connector,
                  source_dir: Dir, target_dir: Dir) -> bool {
    source_dir == target_dir.opposite()
        && (source.joint == Joint::Rollable
            || source.name == target.name)
        && target.name == source.name
}

/// Free space for children: an inclusive container box minus placed
/// boxes. Copied from Horizon (same file, `Free::fits`,
/// LGPL-3.0-or-later) and adapted to our exclusive-max 2D
/// footprints plus a Y range: a piece fits when its whole
/// footprint and height lie inside the container (vanilla
/// `max_distance_from_center` is a box around the start centre,
/// not a centre-distance check) and it intersects no placed piece.
pub fn fits_container(bbox: (i32, i32, i32, i32),
                      base_y: i32, height: i32,
                      centre: (i32, i32, i32),
                      max_distance: i32) -> bool {
    bbox.0 >= centre.0 - max_distance
        && bbox.2 - 1 <= centre.0 + max_distance
        && bbox.1 >= centre.2 - max_distance
        && bbox.3 - 1 <= centre.2 + max_distance
        && base_y >= centre.1 - max_distance
        && base_y + height - 1 <= centre.1 + max_distance
}

/// Structure processors applied while stamping (vanilla processor
/// lists, reduced to the ones Bedrock structures use).
///
/// Processor semantics adapted from Horizon's
/// `crates/horizon-world/src/worldgen/structure/processor.rs`
/// (horizon-rust/horizon @ 239cc6f, LGPL-3.0-or-later; velors is
/// LGPL-3.0-or-later too, see NOTICE.md): `BlockRot` is Horizon's
/// `Processor::BlockRot` (keep a block when the position roll is
/// <= integrity), `BlackstoneReplace` its `blackstone()` table,
/// `Gravity` its heightmap-relative placement (here: falling
/// blocks settle on the terrain, attachments follow their support
/// in `structures::place_template`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Processor {
    /// Gravity-affected blocks fall to the ground (ruined portal).
    Gravity,
    /// Random mossification chance (trail ruins / ancient city).
    Mossify(f32),
    /// Random block ageing/cracking chance (stronghold, ruins).
    BlockAge(f32),
    /// Cap Y at sea level, waterlog below (ocean ruins).
    SeaLevelCap,
    /// Vanilla `block_rot`: each block survives with probability
    /// `integrity` (ocean-ruin decay 0.9/0.8/0.7/0.5, ruined
    /// portal mossiness decay). Deterministic position roll in
    /// the stamper; attachments whose template support rots away
    /// are dropped with it, never left floating.
    BlockRot(f32),
    /// Vanilla `blackstone_replace` (nether ruined portals /
    /// bastion variants): cobble/stone family becomes blackstone
    /// family, states preserved by the stamper.
    BlackstoneReplace,
    /// Copper ageing (trial chambers / trail ruins templates):
    /// unwaxed copper advances one oxidation stage with this
    /// probability (copper -> exposed -> weathered ->
    /// oxidized). Waxed copper never ages. Wave-2 lane B.
    CopperOxidize(f32),
}

/// One weighted element of a template pool.
#[derive(Clone, Debug)]
pub struct PoolElement {
    pub template: String,
    pub weight: i32,
    pub projection: Projection,
    pub connectors: Vec<Connector>,
    pub processors: Vec<Processor>,
    /// Terrain-matching pieces only: reject placement when the
    /// terrain height range across the footprint exceeds this
    /// (rigid houses on a cliff edge end up floating/buried even
    /// with a foundation pad; gravity-projected streets leave it
    /// None because each column follows the terrain).
    pub max_slope: Option<i32>,
}

impl PoolElement {
    pub fn new(template: String, weight: i32,
               projection: Projection) -> PoolElement {
        PoolElement { template, weight, projection,
                      connectors: Vec::new(), processors: Vec::new(),
                      max_slope: None }
    }
    pub fn with_connectors(mut self,
                           connectors: Vec<Connector>) -> PoolElement {
        self.connectors = connectors;
        self
    }
    pub fn with_max_slope(mut self, max_slope: i32) -> PoolElement {
        self.max_slope = Some(max_slope);
        self
    }
}

/// A template pool with an optional fallback (terminator) pool used
/// when the depth limit is reached, exactly like vanilla.
#[derive(Clone, Debug)]
pub struct TemplatePool {
    pub name: &'static str,
    pub elements: Vec<PoolElement>,
    pub fallback: Option<&'static str>,
}

impl TemplatePool {
    pub fn total_weight(&self) -> i32 {
        self.elements.iter().map(|e| e.weight.max(0)).sum()
    }
    /// Weighted random element indices in vanilla trial order:
    /// repeatedly draw by weight without replacement, so a failed
    /// placement tries the next element instead of re-rolling.
    fn trial_order(&self, rng: &mut PyRandom) -> Vec<usize> {
        let mut remaining: Vec<usize> = (0..self.elements.len())
            .filter(|&i| self.elements[i].weight > 0).collect();
        let mut order = Vec::new();
        while !remaining.is_empty() {
            let total: i32 = remaining.iter()
                .map(|&i| self.elements[i].weight).sum();
            let mut roll = rng.randint(0, total - 1);
            let mut pick = remaining.len() - 1;
            for (pos, &i) in remaining.iter().enumerate() {
                roll -= self.elements[i].weight;
                if roll < 0 {
                    pick = pos;
                    break;
                }
            }
            order.push(remaining.remove(pick));
        }
        order
    }
}

/// Assembly limits (vanilla jigsaw structure fields).
#[derive(Clone, Copy, Debug)]
pub struct AssemblyConfig {
    /// Maximum expansion depth (`size`).
    pub size: i32,
    /// Maximum horizontal distance from the start piece centre
    /// (`max_distance_from_center`).
    pub max_distance: i32,
    /// Vanilla `use_expansion_hack` (villages): a child piece's
    /// bounding box may grow upward to contain ITS children. It
    /// does NOT lift the depth limit and does NOT exempt the start
    /// piece from collision (an earlier version did, which let
    /// streets/houses overlap the town centre).
    pub use_expansion_hack: bool,
    /// Reject terrain-matching pieces whose base Y is below this
    /// (villages: sea level, so pieces never assemble on a lake or
    /// ocean floor where the heightmap is under water).
    pub min_base_y: Option<i32>,
    /// Hard cap on total pieces (vanilla piece count stays bounded
    /// by pool/connector shape; our synthesized connectors are
    /// denser, so cap explicitly).
    pub max_pieces: usize,
}

impl Default for AssemblyConfig {
    fn default() -> Self {
        AssemblyConfig { size: 6, max_distance: 80,
                         use_expansion_hack: false, min_base_y: None,
                         max_pieces: 64 }
    }
}

/// One placed piece of an assembly.
#[derive(Clone, Debug)]
pub struct PlacedPiece {
    pub template: String,
    pub cx: i32,
    pub base_y: i32,
    pub cz: i32,
    pub rot: i32,
    pub depth: i32,
    /// (min_x, min_z, max_x, max_z) footprint, max exclusive.
    pub bbox: (i32, i32, i32, i32),
    pub height: i32,
    pub processors: Vec<Processor>,
}

fn bbox_of(cx: i32, cz: i32, w: i32, d: i32) -> (i32, i32, i32, i32) {
    (cx - w / 2, cz - d / 2, cx - w / 2 + w, cz - d / 2 + d)
}

fn bbox_intersects(a: (i32, i32, i32, i32),
                   b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

/// Assemble a jigsaw structure.
///
/// `start` is the already-chosen start element placed at
/// (`ox`, `base_y`, `oz`) with rotation `start_rot`; expansion then
/// walks connectors breadth-first (vanilla queue order), shuffling
/// each piece's connectors and trying pool elements in weighted
/// trial order. `size_of(template, rot)` returns the rotated
/// footprint (width, height, depth); `height_at(x, z)` is the
/// terrain heightmap used by terrain-matching projection. Pieces
/// whose footprint intersects an already placed piece (other than
/// touching edges) or that exceed `max_distance` are rejected, and
/// at the depth limit only the fallback pool may attach.
pub fn assemble(
    pools: &HashMap<&'static str, TemplatePool>,
    start: &PoolElement,
    ox: i32, base_y: i32, oz: i32, start_rot: i32,
    config: AssemblyConfig,
    rng: &mut PyRandom,
    size_of: &dyn Fn(&str, i32) -> Option<(i32, i32, i32)>,
    height_at: &mut dyn FnMut(i32, i32) -> i32,
) -> Vec<PlacedPiece> {
    let base_y_start = base_y;
    let (sw, sh, sd) = size_of(&start.template, start_rot)
        .unwrap_or((1, 1, 1));
    let mut placed: Vec<PlacedPiece> = vec![PlacedPiece {
        template: start.template.clone(),
        cx: ox, base_y, cz: oz, rot: start_rot, depth: 0,
        bbox: bbox_of(ox, oz, sw, sd), height: sh,
        processors: start.processors.clone(),
    }];
    // Queue of (placed index, element connectors) to expand.
    let mut queue: Vec<(usize, Vec<Connector>)> =
        vec![(0, start.connectors.clone())];
    let mut head = 0usize;
    while head < queue.len() && placed.len() < config.max_pieces {
        let (parent_idx, connectors) = queue[head].clone();
        head += 1;
        let parent = placed[parent_idx].clone();
        if parent.depth >= config.size {
            continue;
        }
        let mut connectors = connectors;
        rng.shuffle(&mut connectors);
        for conn in &connectors {
            // Vanilla candidate order: below the depth limit the
            // target pool is tried first and the fallback pool
            // second (so a street that cannot fit still ends in a
            // terminator); at the limit only the fallback may
            // attach.
            let at_limit = parent.depth + 1 >= config.size;
            let fallback = pools.get(conn.target)
                .and_then(|p| p.fallback);
            let pool_names: Vec<&'static str> = if at_limit {
                fallback.into_iter().collect()
            } else {
                let mut v = vec![conn.target];
                if let Some(fb) = fallback {
                    if fb != conn.target {
                        v.push(fb);
                    }
                }
                v
            };
            let (co_x, co_y, co_z) = conn.rotated_offset(parent.rot);
            let conn_pos = (parent.cx + co_x,
                            parent.base_y + co_y,
                            parent.cz + co_z);
            let conn_dir = conn.dir.rotated(parent.rot);
            let (dvx, dvy, dvz) = conn_dir.vec();
            'elements: for pool_name in pool_names {
              let pool = match pools.get(pool_name) {
                Some(p) if p.total_weight() > 0 => p,
                _ => continue,
              };
              'elem: for elem_idx in pool.trial_order(rng) {
                let elem = &pool.elements[elem_idx];
                // Candidate connectors that can mate: same name
                // (vanilla can_attach: the target jigsaw's name
                // must match what the source points at; without
                // this a street attaches through its house-side
                // connector and runs sideways, and a house
                // attaches through its back wall), matching
                // horizontal/vertical axis.
                let mut mates: Vec<&Connector> = elem.connectors.iter()
                    .filter(|c| c.name == conn.name
                                && c.dir.is_horizontal()
                                    == conn_dir.is_horizontal())
                    .collect();
                rng.shuffle(&mut mates);
                for mate in mates {
                    // Rotations that make the mate face back at us.
                    let rots: Vec<i32> = if conn_dir.is_horizontal() {
                        (0..4).filter(|&r| {
                            mate.dir.rotated(r) == conn_dir.opposite()
                        }).collect()
                    } else if mate.dir == conn_dir.opposite() {
                        vec![parent.rot]
                    } else {
                        continue;
                    };
                    for rot in rots {
                        if !can_attach(conn, mate, conn_dir,
                                       mate.dir.rotated(rot)) {
                            continue;
                        }
                        let (mw, mh, md) =
                            match size_of(&elem.template, rot) {
                                Some(s) => s,
                                None => continue 'elem,
                            };
                        let (mo_x, mo_y, mo_z) =
                            mate.rotated_offset(rot);
                        // Horizontal placement by bbox adjacency:
                        // the child's footprint edge sits flush
                        // against the parent connector column.
                        // Connector-offset arithmetic is off by
                        // one for even-sized pieces rotated 180
                        // degrees (east edge offset (w-1)/2 vs
                        // west -w/2), which overlapped streets
                        // by a row; adjacency is flush for every
                        // parity/rotation. Perpendicular axis
                        // keeps connector alignment. Vertical
                        // stacking keeps offset arithmetic.
                        // Adjacency is measured from the parent
                        // bbox edge, not the connector column:
                        // a rotated even-sized parent's connector
                        // sits one column inside its edge.
                        let (cx, cz) = if conn_dir.is_horizontal() {
                            let cx = match conn_dir {
                                Dir::East =>
                                    parent.bbox.2 + mw / 2,
                                Dir::West =>
                                    parent.bbox.0 - mw + mw / 2,
                                _ => conn_pos.0 - mo_x,
                            };
                            let cz = match conn_dir {
                                Dir::South =>
                                    parent.bbox.3 + md / 2,
                                Dir::North =>
                                    parent.bbox.1 - md + md / 2,
                                _ => conn_pos.2 - mo_z,
                            };
                            (cx, cz)
                        } else {
                            (conn_pos.0 + dvx - mo_x,
                             conn_pos.2 + dvz - mo_z)
                        };
                        // Terrain matching projects at the
                        // JUNCTION (the source connector column),
                        // not the piece centre: vanilla
                        // JigsawPlacement uses the heightmap at
                        // the source jigsaw position. Centre
                        // projection put houses a street-width
                        // away from the height they attach at,
                        // floating or buried on any slope.
                        // height_at is the top solid block, which
                        // is template layer 0 (the ground layer).
                        let base_y = match elem.projection {
                            Projection::TerrainMatching => {
                                height_at(conn_pos.0, conn_pos.2)
                                    - mo_y
                            }
                            Projection::Rigid => {
                                conn_pos.1 + dvy - mo_y
                            }
                        };
                        if elem.projection
                            == Projection::TerrainMatching
                        {
                            if let Some(min_y) = config.min_base_y {
                                if base_y < min_y {
                                    continue;
                                }
                            }
                            if let Some(max_slope) = elem.max_slope {
                                let (x0, z0) = (cx - mw / 2,
                                                cz - md / 2);
                                let (x1, z1) = (x0 + mw - 1,
                                                z0 + md - 1);
                                let mut lo = i32::MAX;
                                let mut hi = i32::MIN;
                                for (sx, sz) in [
                                    (x0, z0), (x1, z0), (x0, z1),
                                    (x1, z1), (cx, cz),
                                    ((x0 + x1) / 2, z0),
                                    ((x0 + x1) / 2, z1),
                                    (x0, (z0 + z1) / 2),
                                    (x1, (z0 + z1) / 2),
                                ] {
                                    let h = height_at(sx, sz);
                                    lo = lo.min(h);
                                    hi = hi.max(h);
                                }
                                if hi - lo > max_slope {
                                    continue;
                                }
                            }
                        }
                        let bbox = bbox_of(cx, cz, mw, md);
                        if !fits_container(bbox, base_y, mh,
                                           (ox, base_y_start, oz),
                                           config.max_distance) {
                            continue;
                        }
                        // No start-piece exemption: the expansion
                        // hack grows a child's box upward for its
                        // own children, it never lets a piece
                        // overlap the town centre. The parent is
                        // exempt only as junction-adjacency
                        // tolerance for synthesized connectors.
                        let collides = placed.iter().enumerate()
                            .any(|(i, p)| {
                                i != parent_idx
                                    && bbox_intersects(bbox, p.bbox)
                                    && base_y < p.base_y + p.height
                                    && p.base_y < base_y + mh
                            });
                        if collides {
                            continue;
                        }
                        placed.push(PlacedPiece {
                            template: elem.template.clone(),
                            cx, base_y, cz, rot,
                            depth: parent.depth + 1,
                            bbox, height: mh,
                            processors: elem.processors.clone(),
                        });
                        queue.push((placed.len() - 1,
                                    elem.connectors.clone()));
                        break 'elements;
                    }
                }
              }
            }
        }
    }
    placed
}

/// Edge-centre connectors on all four sides of a piece, the common
/// shape for village streets/houses and ancient-city pieces.
/// `width`/`depth` are the piece's full unrotated footprint; the
/// connector sits on the edge column itself. With the centre
/// convention of `bbox_of`/`place_template` (min = centre - size/2)
/// the east/south edge offset is (size-1)/2 and the west/north
/// offset is -size/2; using size/2 on both sides (the old code)
/// left a one-block gap or overlap for every even-sized piece.
pub fn edge_connectors(name: &'static str, target: &'static str,
                       width: i32, depth: i32) -> Vec<Connector> {
    vec![
        Connector::new(name, target, Dir::East,
                       ((width - 1) / 2, 0, 0)),
        Connector::new(name, target, Dir::South,
                       (0, 0, (depth - 1) / 2)),
        Connector::new(name, target, Dir::West, (-width / 2, 0, 0)),
        Connector::new(name, target, Dir::North,
                       (0, 0, -depth / 2)),
    ]
}

/// One edge-centre connector on a single side (a house's door side,
/// a straight street's two ends).
pub fn edge_connector(name: &'static str, target: &'static str,
                      dir: Dir, width: i32, depth: i32) -> Connector {
    edge_connectors(name, target, width, depth)
        .into_iter().find(|c| c.dir == dir).unwrap()
}

/// Whether the Gravity processor drops this block (vanilla
/// gravity-affected blocks: sand, gravel, concrete powder,
/// anvils, dragon egg, scaffolding, pointed dripstone).
pub fn gravity_affected(name: &str) -> bool {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    matches!(short,
             "sand" | "red_sand" | "gravel" | "suspicious_sand"
             | "suspicious_gravel" | "anvil" | "chipped_anvil"
             | "damaged_anvil" | "dragon_egg" | "scaffolding"
             | "pointed_dripstone")
        || short.ends_with("_concrete_powder")
}

/// Whether the SeaLevelCap processor clips a block at `y`
/// (ocean-ruin pieces never poke above sea level).
pub fn sea_level_capped(y: i32, sea_level: i32) -> bool {
    y > sea_level
}

/// Apply a processor list to a Bedrock block name at a world
/// position. Deterministic per position (hash, no RNG stream), so
/// re-stamping the same piece in neighbouring chunks agrees.
/// `roll` is a caller-supplied hash in [0,1). Returns the possibly
/// replaced name. Gravity/SeaLevelCap need terrain context and are
/// handled by the stamper (see [`gravity_affected`] /
/// [`sea_level_capped`]), not here.
pub fn process_block_name<'a>(name: &'a str,
                              processors: &[Processor],
                              roll: f32) -> &'a str {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    for proc in processors {
        match *proc {
            Processor::Mossify(chance) if roll < chance => {
                return match short {
                    "stone_bricks" => "minecraft:mossy_stone_bricks",
                    "cobblestone" => "minecraft:mossy_cobblestone",
                    "stone_brick_stairs" =>
                        "minecraft:mossy_stone_brick_stairs",
                    "stone_brick_slab" | "stone_brick_double_slab" =>
                        "minecraft:mossy_stone_brick_slab",
                    "stone_brick_wall" =>
                        "minecraft:mossy_stone_brick_wall",
                    "cobblestone_stairs" =>
                        "minecraft:mossy_cobblestone_stairs",
                    "cobblestone_slab" | "cobblestone_double_slab" =>
                        "minecraft:mossy_cobblestone_slab",
                    "cobblestone_wall" =>
                        "minecraft:mossy_cobblestone_wall",
                    _ => name,
                };
            }
            Processor::BlockAge(chance) if roll < chance => {
                return match short {
                    "stone_bricks" => "minecraft:cracked_stone_bricks",
                    "deepslate_bricks" =>
                        "minecraft:cracked_deepslate_bricks",
                    "deepslate_tiles" =>
                        "minecraft:cracked_deepslate_tiles",
                    "nether_brick" | "nether_bricks" =>
                        "minecraft:cracked_nether_bricks",
                    "polished_blackstone_bricks" =>
                        "minecraft:cracked_polished_blackstone_bricks",
                    // Vanilla block-age also mossifies cobble
                    // family blocks.
                    "cobblestone" => "minecraft:mossy_cobblestone",
                    "cobblestone_stairs" =>
                        "minecraft:mossy_cobblestone_stairs",
                    "cobblestone_slab" | "cobblestone_double_slab" =>
                        "minecraft:mossy_cobblestone_slab",
                    "cobblestone_wall" =>
                        "minecraft:mossy_cobblestone_wall",
                    "stone_brick_stairs" =>
                        "minecraft:mossy_stone_brick_stairs",
                    "stone_brick_slab" | "stone_brick_double_slab" =>
                        "minecraft:mossy_stone_brick_slab",
                    "stone_brick_wall" =>
                        "minecraft:mossy_stone_brick_wall",
                    _ => name,
                };
            }
            // BlackstoneReplaceProcessor's block map, adapted from
            // Horizon `processor.rs::blackstone` (LGPL-3.0-or-later)
            // with Bedrock names (`nether_brick` singular, chain is
            // `iron_chain` in the 1.21.50 registry).
            Processor::BlackstoneReplace => {
                return match short {
                    "cobblestone" | "mossy_cobblestone" =>
                        "minecraft:blackstone",
                    "stone" => "minecraft:polished_blackstone",
                    "stone_bricks" | "mossy_stone_bricks" =>
                        "minecraft:polished_blackstone_bricks",
                    "cobblestone_stairs" | "mossy_cobblestone_stairs" =>
                        "minecraft:blackstone_stairs",
                    "stone_stairs" =>
                        "minecraft:polished_blackstone_stairs",
                    "stone_brick_stairs" | "mossy_stone_brick_stairs" =>
                        "minecraft:polished_blackstone_brick_stairs",
                    "cobblestone_slab" | "mossy_cobblestone_slab" =>
                        "minecraft:blackstone_slab",
                    "smooth_stone_slab" | "stone_slab" =>
                        "minecraft:polished_blackstone_slab",
                    "stone_brick_slab" | "mossy_stone_brick_slab" =>
                        "minecraft:polished_blackstone_brick_slab",
                    "stone_brick_wall" | "mossy_stone_brick_wall" =>
                        "minecraft:polished_blackstone_brick_wall",
                    "cobblestone_wall" | "mossy_cobblestone_wall" =>
                        "minecraft:blackstone_wall",
                    "chiseled_stone_bricks" =>
                        "minecraft:chiseled_polished_blackstone",
                    "cracked_stone_bricks" =>
                        "minecraft:cracked_polished_blackstone_bricks",
                    "iron_bars" => "minecraft:iron_chain",
                    _ => name,
                };
            }
            Processor::CopperOxidize(chance) if roll < chance => {
                // One oxidation stage; waxed stays waxed at
                // its stage (vanilla waxing stops ageing).
                if short.starts_with("waxed_") {
                    return name;
                }
                return match short {
                    "copper_block" => "minecraft:exposed_copper",
                    "exposed_copper" => "minecraft:weathered_copper",
                    "weathered_copper" => "minecraft:oxidized_copper",
                    "cut_copper" => "minecraft:exposed_cut_copper",
                    "exposed_cut_copper" =>
                        "minecraft:weathered_cut_copper",
                    "weathered_cut_copper" =>
                        "minecraft:oxidized_cut_copper",
                    "cut_copper_slab" =>
                        "minecraft:exposed_cut_copper_slab",
                    "exposed_cut_copper_slab" =>
                        "minecraft:weathered_cut_copper_slab",
                    "weathered_cut_copper_slab" =>
                        "minecraft:oxidized_cut_copper_slab",
                    "cut_copper_stairs" =>
                        "minecraft:exposed_cut_copper_stairs",
                    "exposed_cut_copper_stairs" =>
                        "minecraft:weathered_cut_copper_stairs",
                    "weathered_cut_copper_stairs" =>
                        "minecraft:oxidized_cut_copper_stairs",
                    "chiseled_copper" =>
                        "minecraft:exposed_chiseled_copper",
                    "exposed_chiseled_copper" =>
                        "minecraft:weathered_chiseled_copper",
                    "weathered_chiseled_copper" =>
                        "minecraft:oxidized_chiseled_copper",
                    "copper_grate" => "minecraft:exposed_copper_grate",
                    "exposed_copper_grate" =>
                        "minecraft:weathered_copper_grate",
                    "weathered_copper_grate" =>
                        "minecraft:oxidized_copper_grate",
                    "copper_bulb" => "minecraft:exposed_copper_bulb",
                    "exposed_copper_bulb" =>
                        "minecraft:weathered_copper_bulb",
                    "weathered_copper_bulb" =>
                        "minecraft:oxidized_copper_bulb",
                    "copper_door" => "minecraft:exposed_copper_door",
                    "exposed_copper_door" =>
                        "minecraft:weathered_copper_door",
                    "weathered_copper_door" =>
                        "minecraft:oxidized_copper_door",
                    "copper_trapdoor" =>
                        "minecraft:exposed_copper_trapdoor",
                    "exposed_copper_trapdoor" =>
                        "minecraft:weathered_copper_trapdoor",
                    "weathered_copper_trapdoor" =>
                        "minecraft:oxidized_copper_trapdoor",
                    _ => name,
                };
            }
            // BlockRot / Gravity / SeaLevelCap need placement
            // context (skip / move / clip), handled by the stamper.
            _ => {}
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sizes(name: &str, rot: i32) -> Option<(i32, i32, i32)> {
        let (w, d) = match name {
            "center" => (9, 9),
            "street" => (5, 9),
            "house" => (7, 7),
            "term" => (3, 3),
            _ => return None,
        };
        Some(if rot % 2 == 1 { (d, 4, w) } else { (w, 4, d) })
    }

    fn village_pools() -> HashMap<&'static str, TemplatePool> {
        let mut pools = HashMap::new();
        pools.insert("streets", TemplatePool {
            name: "streets",
            fallback: Some("terminators"),
            elements: vec![PoolElement::new(
                "street".into(), 10, Projection::TerrainMatching)
                .with_connectors({
                    let mut c = edge_connectors("street", "streets", 5, 9);
                    c.extend(edge_connectors("house", "houses", 5, 9)
                        .into_iter().filter(|k| {
                            matches!(k.dir, Dir::East | Dir::West)
                        }));
                    c
                })],
        });
        pools.insert("houses", TemplatePool {
            name: "houses",
            fallback: None,
            elements: vec![PoolElement::new(
                "house".into(), 10, Projection::TerrainMatching)
                .with_connectors(edge_connectors(
                    "house", "terminators", 7, 7))],
        });
        pools.insert("terminators", TemplatePool {
            name: "terminators",
            fallback: None,
            elements: vec![PoolElement::new(
                "term".into(), 1, Projection::TerrainMatching)],
        });
        pools
    }

    #[test]
    fn assembly_expands_without_overlap() {
        let pools = village_pools();
        let start = PoolElement::new("center".into(), 1,
                                     Projection::TerrainMatching)
            .with_connectors(edge_connectors("street", "streets", 9, 9));
        let mut rng = PyRandom::new(42);
        let pieces = assemble(&pools, &start, 0, 64, 0, 0,
                              AssemblyConfig::default(), &mut rng,
                              &sizes, &mut |_, _| 64);
        assert!(pieces.len() > 5, "got {}", pieces.len());
        assert!(pieces.iter().any(|p| p.template == "house"));
        for (i, a) in pieces.iter().enumerate() {
            assert!(a.depth <= 6);
            assert!(a.cx.abs() <= 80 && a.cz.abs() <= 80);
            for b in &pieces[i + 1..] {
                assert!(!bbox_intersects(a.bbox, b.bbox),
                        "{:?} vs {:?}", a, b);
            }
        }
        // Deterministic for the same seed.
        let mut rng2 = PyRandom::new(42);
        let again = assemble(&pools, &start, 0, 64, 0, 0,
                             AssemblyConfig::default(), &mut rng2,
                             &sizes, &mut |_, _| 64);
        assert_eq!(pieces.len(), again.len());
        assert_eq!(pieces[1].template, again[1].template);
    }

    #[test]
    fn depth_limit_uses_fallback() {
        let pools = village_pools();
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(edge_connectors("street", "streets", 9, 9));
        let mut rng = PyRandom::new(7);
        let pieces = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { size: 1, max_distance: 80,
                             use_expansion_hack: false,
                             min_base_y: None, max_pieces: 64 },
            &mut rng, &sizes, &mut |_, _| 64);
        // Depth 1 attaches terminators only, never streets/houses.
        assert!(pieces.iter().skip(1)
                    .all(|p| p.template == "term"));
    }

    #[test]
    fn processors_mossify_and_age_by_roll() {
        let moss = [Processor::Mossify(0.2)];
        assert_eq!(process_block_name(
            "minecraft:stone_bricks", &moss, 0.1),
            "minecraft:mossy_stone_bricks");
        assert_eq!(process_block_name(
            "minecraft:stone_bricks", &moss, 0.9),
            "minecraft:stone_bricks");
        assert_eq!(process_block_name(
            "minecraft:oak_planks", &moss, 0.0),
            "minecraft:oak_planks");
        let age = [Processor::BlockAge(0.5)];
        assert_eq!(process_block_name(
            "minecraft:deepslate_tiles", &age, 0.4),
            "minecraft:cracked_deepslate_tiles");
    }

    #[test]
    fn expansion_hack_does_not_lift_depth_limit() {
        let pools = village_pools();
        let start = PoolElement::new("center".into(), 1,
                                     Projection::Rigid)
            .with_connectors(edge_connectors("street", "streets", 9, 9));
        let mut rng = PyRandom::new(7);
        let pieces = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { size: 1, max_distance: 80,
                             use_expansion_hack: true,
                             min_base_y: None, max_pieces: 64 },
            &mut rng, &sizes, &mut |_, _| 64);
        assert!(pieces.iter().all(|p| p.depth <= 1));
        assert!(pieces.iter().skip(1)
                    .all(|p| p.template == "term"));
    }

    #[test]
    fn weighted_trial_order_covers_pool() {
        let pool = TemplatePool {
            name: "p", fallback: None,
            elements: vec![
                PoolElement::new("a".into(), 1, Projection::Rigid),
                PoolElement::new("b".into(), 5, Projection::Rigid),
                PoolElement::new("c".into(), 0, Projection::Rigid),
            ],
        };
        let mut rng = PyRandom::new(1);
        let order = pool.trial_order(&mut rng);
        assert_eq!(order.len(), 2);
        assert!(order.contains(&0) && order.contains(&1));
    }

    #[test]
    fn even_sized_pieces_attach_flush() {
        // 10-wide parent + 8-wide child: old size/2 offsets left a
        // one-block gap; edge-column offsets are flush both ways.
        let east = edge_connector("s", "t", Dir::East, 10, 6);
        assert_eq!(east.offset, (4, 0, 0));
        let west = edge_connector("s", "t", Dir::West, 8, 6);
        assert_eq!(west.offset, (-4, 0, 0));
        // parent centre 0, bbox [-5,5); child centre =
        // conn(4) + 1 - mate(-4) = 9, bbox [5,13): flush.
        assert_eq!(bbox_of(0, 0, 10, 6).2, bbox_of(9, 0, 8, 6).0);
        let south = edge_connector("s", "t", Dir::South, 10, 6);
        assert_eq!(south.offset, (0, 0, 2));
        let north = edge_connector("s", "t", Dir::North, 10, 6);
        assert_eq!(north.offset, (0, 0, -3));
    }

    #[test]
    fn terrain_matching_projects_at_junction_not_centre() {
        let pools = village_pools();
        let start = PoolElement::new("center".into(), 1,
                                     Projection::TerrainMatching)
            .with_connectors(edge_connectors("street", "streets",
                                             9, 9));
        let mut rng = PyRandom::new(3);
        // Slope rising to the east: height = 64 + x/2.
        let pieces = assemble(&pools, &start, 0, 64, 0, 0,
                              AssemblyConfig::default(), &mut rng,
                              &sizes, &mut |x, _| 64 + x / 2);
        assert!(pieces.len() > 1);
        for piece in &pieces[1..] {
            // Base Y tracks terrain near the piece, never the
            // far-away centre height of a big offset.
            let centre_h = 64 + piece.cx / 2;
            assert!((piece.base_y - centre_h).abs() <= 6,
                    "{:?} centre_h {centre_h}", piece);
        }
    }

    #[test]
    fn min_base_y_and_slope_reject_pieces() {
        let mut pools = village_pools();
        // Houses refuse steep ground.
        for e in &mut pools.get_mut("houses").unwrap().elements {
            e.max_slope = Some(2);
        }
        let start = PoolElement::new("center".into(), 1,
                                     Projection::TerrainMatching)
            .with_connectors(edge_connectors("street", "streets",
                                             9, 9));
        let mut rng = PyRandom::new(3);
        let pieces = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { min_base_y: Some(63),
                             ..AssemblyConfig::default() },
            &mut rng, &sizes, &mut |x, _| 64 + x);
        assert!(pieces.iter().all(|p| p.template != "house"),
                "steep houses placed: {:?}", pieces);
        assert!(pieces.iter().skip(1).all(|p| p.base_y >= 63));
    }
    #[test]
    fn gravity_and_sea_level_cap_helpers() {
        assert!(gravity_affected("minecraft:sand"));
        assert!(gravity_affected("minecraft:red_concrete_powder"));
        assert!(gravity_affected("gravel"));
        assert!(!gravity_affected("minecraft:obsidian"));
        assert!(!gravity_affected("minecraft:stone_bricks"));
        assert!(sea_level_capped(64, 63));
        assert!(!sea_level_capped(63, 63));
        assert!(!sea_level_capped(40, 63));
    }

    #[test]
    fn processor_outputs_are_registered_blocks() {
        let reg = crate::registry::registry();
        for proc in [Processor::Mossify(1.0), Processor::BlockAge(1.0),
                     Processor::BlackstoneReplace] {
            for name in [
                "minecraft:stone_bricks", "minecraft:cobblestone",
                "minecraft:stone_brick_stairs",
                "minecraft:stone_brick_slab",
                "minecraft:stone_brick_wall",
                "minecraft:cobblestone_stairs",
                "minecraft:cobblestone_slab",
                "minecraft:cobblestone_wall",
                "minecraft:deepslate_bricks",
                "minecraft:deepslate_tiles",
                "minecraft:nether_brick",
                "minecraft:polished_blackstone_bricks",
                "minecraft:oak_planks",
            ] {
                let out = process_block_name(name, &[proc], 0.0);
                assert!(reg.blocks.contains_key(out),
                        "{:?} {} -> {} not registered", proc, name, out);
            }
        }
        // Block-age mossifies the cobble family too.
        assert_eq!(process_block_name(
            "minecraft:cobblestone", &[Processor::BlockAge(0.5)], 0.1),
            "minecraft:mossy_cobblestone");
    }

    #[test]
    fn dir_names_round_trip() {
        for dir in [Dir::East, Dir::South, Dir::West, Dir::North,
                    Dir::Up, Dir::Down] {
            assert_eq!(Dir::from_name(dir.name()), Some(dir));
        }
        assert_eq!(Dir::from_name("sideways"), None);
    }

    #[test]
    fn copper_oxidize_wave2_b() {
        let proc = [Processor::CopperOxidize(0.5)];
        assert_eq!(process_block_name(
            "minecraft:copper_block", &proc, 0.1),
            "minecraft:exposed_copper");
        assert_eq!(process_block_name(
            "minecraft:weathered_cut_copper_stairs", &proc, 0.1),
            "minecraft:oxidized_cut_copper_stairs");
        // Waxed never ages; roll above chance keeps the block.
        assert_eq!(process_block_name(
            "minecraft:waxed_copper_block", &proc, 0.0),
            "minecraft:waxed_copper_block");
        assert_eq!(process_block_name(
            "minecraft:copper_block", &proc, 0.9),
            "minecraft:copper_block");
        // Every mapped output is a registered Bedrock block.
        let reg = crate::registry::registry();
        for name in ["minecraft:copper_block",
                     "minecraft:exposed_copper",
                     "minecraft:cut_copper",
                     "minecraft:chiseled_copper",
                     "minecraft:copper_grate",
                     "minecraft:copper_bulb",
                     "minecraft:copper_door",
                     "minecraft:copper_trapdoor"] {
            let out = process_block_name(name, &proc, 0.0);
            assert!(reg.blocks.contains_key(out),
                    "{} -> {} not registered", name, out);
        }
    }

}
