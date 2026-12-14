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

/// Structure processors applied while stamping (vanilla processor
/// lists, reduced to the ones Bedrock structures use).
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
}

/// One weighted element of a template pool.
#[derive(Clone, Debug)]
pub struct PoolElement {
    pub template: String,
    pub weight: i32,
    pub projection: Projection,
    pub connectors: Vec<Connector>,
    pub processors: Vec<Processor>,
}

impl PoolElement {
    pub fn new(template: String, weight: i32,
               projection: Projection) -> PoolElement {
        PoolElement { template, weight, projection,
                      connectors: Vec::new(), processors: Vec::new() }
    }
    pub fn with_connectors(mut self,
                           connectors: Vec<Connector>) -> PoolElement {
        self.connectors = connectors;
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
    /// Vanilla `use_expansion_hack` (villages): the start piece's
    /// bounding box may grow to contain attached pieces. It does
    /// NOT lift the depth limit; it only relaxes collision against
    /// the start piece (streets may overlap the town-centre bbox).
    pub use_expansion_hack: bool,
    /// Hard cap on total pieces (vanilla piece count stays bounded
    /// by pool/connector shape; our synthesized connectors are
    /// denser, so cap explicitly).
    pub max_pieces: usize,
}

impl Default for AssemblyConfig {
    fn default() -> Self {
        AssemblyConfig { size: 6, max_distance: 80,
                         use_expansion_hack: false, max_pieces: 64 }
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
            let at_limit = parent.depth + 1 >= config.size;
            let pool_name = if at_limit {
                match pools.get(conn.target)
                    .and_then(|p| p.fallback) {
                    Some(fb) => fb,
                    None => continue,
                }
            } else {
                conn.target
            };
            let pool = match pools.get(pool_name) {
                Some(p) if p.total_weight() > 0 => p,
                _ => continue,
            };
            let (co_x, co_y, co_z) = conn.rotated_offset(parent.rot);
            let conn_pos = (parent.cx + co_x,
                            parent.base_y + co_y,
                            parent.cz + co_z);
            let conn_dir = conn.dir.rotated(parent.rot);
            let (dvx, dvy, dvz) = conn_dir.vec();
            'elements: for elem_idx in pool.trial_order(rng) {
                let elem = &pool.elements[elem_idx];
                // Candidate connectors that can mate: opposite
                // facing, and (for aligned joints) same name.
                let mut mates: Vec<&Connector> = elem.connectors.iter()
                    .filter(|c| c.dir.is_horizontal()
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
                        if conn.joint == Joint::Aligned
                            && mate.name != conn.name
                        {
                            continue;
                        }
                        let (mw, mh, md) =
                            match size_of(&elem.template, rot) {
                                Some(s) => s,
                                None => continue 'elements,
                            };
                        let (mo_x, mo_y, mo_z) =
                            mate.rotated_offset(rot);
                        // Mate connector sits one step beyond the
                        // parent connector, facing back.
                        let cx = conn_pos.0 + dvx - mo_x;
                        let cz = conn_pos.2 + dvz - mo_z;
                        if (cx - ox).abs() > config.max_distance
                            || (cz - oz).abs() > config.max_distance
                        {
                            continue;
                        }
                        let base_y = match elem.projection {
                            Projection::TerrainMatching => {
                                height_at(cx, cz)
                            }
                            Projection::Rigid => {
                                conn_pos.1 + dvy - mo_y
                            }
                        };
                        let bbox = bbox_of(cx, cz, mw, md);
                        let collides = placed.iter().enumerate()
                            .any(|(i, p)| {
                                i != parent_idx
                                    && !(config.use_expansion_hack
                                         && i == 0)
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
    placed
}

/// Edge-centre connectors on all four sides of a piece, the common
/// shape for village streets/houses and ancient-city pieces.
/// `half_w`/`half_d` are the unrotated half extents.
pub fn edge_connectors(name: &'static str, target: &'static str,
                       half_w: i32, half_d: i32) -> Vec<Connector> {
    vec![
        Connector::new(name, target, Dir::East, (half_w, 0, 0)),
        Connector::new(name, target, Dir::South, (0, 0, half_d)),
        Connector::new(name, target, Dir::West, (-half_w, 0, 0)),
        Connector::new(name, target, Dir::North, (0, 0, -half_d)),
    ]
}

/// Apply a processor list to a Bedrock block name at a world
/// position. Deterministic per position (hash, no RNG stream), so
/// re-stamping the same piece in neighbouring chunks agrees.
/// `roll` is a caller-supplied hash in [0,1). Returns the possibly
/// replaced name. Gravity/SeaLevelCap need terrain context and are
/// handled by the stamper, not here.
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
                    "nether_bricks" =>
                        "minecraft:cracked_nether_bricks",
                    "polished_blackstone_bricks" =>
                        "minecraft:cracked_polished_blackstone_bricks",
                    _ => name,
                };
            }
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
                    let mut c = edge_connectors("street", "streets",
                                                2, 4);
                    c.extend(edge_connectors("house", "houses", 3, 0)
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
                    "house", "terminators", 3, 3))],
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
            .with_connectors(edge_connectors("street", "streets",
                                             4, 4));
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
            .with_connectors(edge_connectors("street", "streets",
                                             4, 4));
        let mut rng = PyRandom::new(7);
        let pieces = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { size: 1, max_distance: 80,
                             use_expansion_hack: false,
                             max_pieces: 64 },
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
            .with_connectors(edge_connectors("street", "streets",
                                             4, 4));
        let mut rng = PyRandom::new(7);
        let pieces = assemble(
            &pools, &start, 0, 64, 0, 0,
            AssemblyConfig { size: 1, max_distance: 80,
                             use_expansion_hack: true,
                             max_pieces: 64 },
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
}
