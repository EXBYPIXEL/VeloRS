//! End exit podium construction and active-portal replacement requests.
//!
//! Horizon copy, harmonized at the Bedrock boundary: this module owns the
//! podium geometry and the Java block identities it resolves; the Bedrock
//! server adapter (`src/live48/end_podium.rs`, reached from chunk
//! generation and `Game::stamp_end_podium`) only maps the resulting state
//! ids to Bedrock names (`wall_torch[facing=X]` -> `minecraft:torch` with
//! `torch_facing_direction = X`). Torch direction/offset pairing and the
//! resolved block names each have exactly one owner below, shared by
//! decoding and placement so the two can never drift apart.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    feature::FeatureWorld,
    optional,
    placement::{PlacementContext, PlacementQueryError},
};
use crate::registry::BlockStateId;
use std::sync::Arc;
/// Block-update flags for every podium write (Horizon `setBlock(..., 3)`).
const UPDATE_FLAGS: i32 = 3;
/// Largest squared cell distance inside each sphere gate. Distances are
/// integers, so `d < 2.5 * 2.5` is exactly `d <= 6` and `d < 3.5 * 3.5`
/// is exactly `d <= 12`; no float conversion is needed per cell.
const INNER_MAX_DIST_SQ: i32 = 6;
const OUTER_MAX_DIST_SQ: i32 = 12;
/// Highest `dy` that can pass the outer gate: `4 * 4 = 16 > 12`, so every
/// cell at `dy >= 4` was visited only to be skipped. The bedrock column
/// also tops out at `dy = 3`, so this is the exact write ceiling.
const MAX_GATED_DY: i32 = 3;
/// Largest `|dx|` / `|dz|` that can pass the outer gate, by the same
/// `4 * 4 = 16 > 12`: the `dx = +-4` and `dz = +-4` planes of Horizon's
/// box never write, and the torches sit at `+-1`, inside this bound.
const MAX_GATED_XZ: i32 = 3;
const BEDROCK: &str = "minecraft:bedrock";
const AIR: &str = "minecraft:air";
const END_STONE: &str = "minecraft:end_stone";
const END_PORTAL: &str = "minecraft:end_portal";
/// Wall torches in placement order: Java `facing` paired with its offset
/// from the podium origin. One table owns both halves of the pairing.
const TORCHES: [(&str, [i32; 3]); 4] = [
    ("north", [0, 2, -1]),
    ("east", [1, 2, 0]),
    ("south", [0, 2, 1]),
    ("west", [-1, 2, 0]),
];
#[derive(Clone, Debug)]
pub struct EndPodiumFeature {
    active: bool,
    bedrock: BlockStateId,
    air: BlockStateId,
    end_stone: BlockStateId,
    portal: BlockStateId,
    torches: [BlockStateId; 4],
    /// Sorted state ids per replace kind (end_stone / air / portal),
    /// flattened from the bindings' `BTreeSet`s at decode time: the
    /// active-portal path probes this once per replaced cell, and a
    /// binary search over one contiguous slice avoids chasing B-tree
    /// nodes. `None` when the set holds no state beyond the target
    /// itself (the stateless end_stone / air / end_portal of a normal
    /// registry): the exact-state check in `is_same_block` already
    /// decides every cell then, so decode allocates no slice, the
    /// probe dereferences and searches nothing, and cloning the
    /// feature performs no atomic refcount bump for the kind.
    same_blocks: [Option<Arc<[BlockStateId]>>; 3],
}
#[derive(Debug)]
pub enum EndPodiumError<E> {
    World(E),
    Query(PlacementQueryError),
    /// The podium box around the origin is not representable in i32
    /// coordinates; placement is refused before any write instead of
    /// wrapping cells to the opposite side of the world.
    OutOfBounds,
}
impl<E: std::fmt::Display> std::fmt::Display for EndPodiumError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
            Self::OutOfBounds => f.write_str("end podium origin out of bounds"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for EndPodiumError<E> {}
impl EndPodiumFeature {
    pub fn from_json(json: &str, bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        // Pack-authored JSON may carry one leading UTF-8 BOM, which
        // `serde_json` rejects; strip it like the other worldgen JSON
        // entry points (`BasicFeature::from_json`, `simple_block`).
        // `feature_graph` already strips its top-level document, so
        // this covers direct callers; a second BOM is still refused.
        let object: Object =
            serde_json::from_str(json.strip_prefix('\u{feff}').unwrap_or(json))?;
        let active = optional(&object, "active")
            .map(|v| serde_json::from_str(v.get()))
            .transpose()?
            .unwrap_or(false);
        let get = |name| {
            bindings
                .registry()
                .default_state(name)
                .ok_or_else(|| DecodeError::Registry(format!("unknown podium block {name}")))
        };
        let torches = TORCHES.map(|(direction, _)| {
            bindings
                .codec
                .decode(
                    &format!(r#"{{"id":"wall_torch","properties":{{"facing":"{direction}"}}}}"#),
                    false,
                )
                .map_err(|e| DecodeError::Registry(e.to_string()))
        });
        let [north, east, south, west] = torches;
        let torches = [north?, east?, south?, west?];
        // The state codec is tolerant: a `facing` the registry has no
        // state for silently keeps the default wall_torch state, so a
        // registry missing e.g. east would stamp the default facing
        // on the east side with no error. Distinctness cannot prove
        // resolution either: when the default facing is itself not a
        // podium direction (e.g. `down`), the collapsed state still
        // differs from the three resolved ones and slips past a
        // repeat check. Verify each resolved state actually carries
        // the requested facing, and refuse by direction instead of
        // placing a wrong-facing torch.
        for ((direction, _), state) in TORCHES.iter().zip(torches) {
            let resolved = bindings
                .registry()
                .state(state)
                .and_then(|s| s.properties.get("facing"))
                .map(String::as_str);
            if resolved != Some(*direction) {
                return Err(DecodeError::Registry(format!(
                    "podium wall_torch facing {direction} unresolved"
                )));
            }
        }
        let bedrock = get(BEDROCK)?;
        let end_stone = get(END_STONE)?;
        let air = get(AIR)?;
        let portal = get(END_PORTAL)?;
        let same_blocks = [(END_STONE, end_stone), (AIR, air), (END_PORTAL, portal)].map(
            |(name, state)| {
                bindings
                    .blocks
                    .get(name)
                    .map(|set| {
                        // A set with no state beyond the target can
                        // never accept a cell the exact check refused,
                        // so it is stored as `None` (see the field).
                        // Otherwise BTreeSet iteration is sorted, so
                        // the collected slice stays sorted for binary
                        // search in `replace`.
                        if set.iter().all(|same| *same == state) {
                            None
                        } else {
                            Some(set.iter().cloned().collect::<Arc<[BlockStateId]>>())
                        }
                    })
                    .ok_or_else(|| {
                        DecodeError::Registry(format!("unknown podium block {name}"))
                    })
            },
        );
        let [end_stone_same, air_same, portal_same] = same_blocks;
        Ok(Self {
            active,
            bedrock,
            air,
            end_stone,
            portal,
            torches,
            same_blocks: [end_stone_same?, air_same?, portal_same?],
        })
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        origin: [i32; 3],
    ) -> Result<bool, EndPodiumError<W::Error>> {
        // The whole podium box (which also contains the column and
        // torches written below) must be representable: a corrupt or
        // plugin-supplied origin at the i32 edge is refused before any
        // write, never wrapped to the opposite side of the world.
        if podium_box(origin).is_none() {
            return Err(EndPodiumError::OutOfBounds);
        }
        // `active` is fixed for the whole stamp, so dispatch once:
        // each monomorphization folds the per-cell `active` checks in
        // `replace` (87 inactive / 108 active replace cells) away, and
        // the inactive path never touches `same_blocks` at all.
        if self.active {
            self.place_cells::<true, _>(world, origin)
        } else {
            self.place_cells::<false, _>(world, origin)
        }
    }
    fn place_cells<const ACTIVE: bool, W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        origin: [i32; 3],
    ) -> Result<bool, EndPodiumError<W::Error>> {
        // Horizon iterates the box x-fastest, then y, then z.
        // GATED_CELLS is that scan with every gate-rejected cell
        // already dropped at compile time (2754 visited cells -> 145
        // writes) and each surviving cell's write already classified,
        // so placement evaluates no sphere gate, no `dy`/`inner`
        // branch tree, and visits no dead cell, in the exact same
        // write order.
        for (dx, dy, dz, cell) in GATED_CELLS {
            let p = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
            match cell {
                PodiumCell::Bedrock => {
                    world
                        .set_block(p, self.bedrock, UPDATE_FLAGS)
                        .map_err(EndPodiumError::World)?;
                }
                PodiumCell::EndStone => self.replace::<ACTIVE, _>(world, p, self.end_stone, 0)?,
                PodiumCell::Air => self.replace::<ACTIVE, _>(world, p, self.air, 1)?,
                PodiumCell::PortalOrAir => {
                    if ACTIVE {
                        self.replace::<ACTIVE, _>(world, p, self.portal, 2)?;
                    } else {
                        world
                            .set_block(p, self.air, UPDATE_FLAGS)
                            .map_err(EndPodiumError::World)?;
                    }
                }
            }
        }
        for y in 0..4 {
            world
                .set_block(offset(origin, [0, y, 0]), self.bedrock, UPDATE_FLAGS)
                .map_err(EndPodiumError::World)?;
        }
        for ((_, delta), state) in TORCHES.into_iter().zip(self.torches) {
            world
                .set_block(offset(origin, delta), state, UPDATE_FLAGS)
                .map_err(EndPodiumError::World)?;
        }
        Ok(true)
    }
    fn replace<const ACTIVE: bool, W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        p: [i32; 3],
        state: BlockStateId,
        kind: usize,
    ) -> Result<(), EndPodiumError<W::Error>> {
        if ACTIVE {
            let existing = world.block(p).map_err(EndPodiumError::World)?;
            if is_same_block(existing, state, self.same_blocks[kind].as_deref()) {
                return Ok(());
            }
            world
                .destroy_block_without_entity(p, true)
                .map_err(EndPodiumError::Query)?;
        }
        world
            .set_block(p, state, UPDATE_FLAGS)
            .map_err(EndPodiumError::World)?;
        Ok(())
    }
}
/// Whether an active replace can skip its cell: the existing block is
/// already the target state, or another state of the same block (the
/// `same_blocks` set; cave/void air are different blocks from air, so
/// they are destroyed and replaced, as in Horizon). The exact check
/// comes first: re-stamping an active podium hits it for nearly every
/// cell, skipping the binary search, and a `None` or inconsistent
/// same-block set can no longer make `replace` destroy (and drop loot
/// from) a block that is already exactly right just to write it back.
fn is_same_block(
    existing: BlockStateId,
    state: BlockStateId,
    same_blocks: Option<&[BlockStateId]>,
) -> bool {
    existing == state
        || same_blocks.is_some_and(|set| set.binary_search(&existing).is_ok())
}
/// The exact write bounds, or `None` when either corner falls outside
/// i32 coordinates: gated cells span `+-MAX_GATED_XZ` horizontally and
/// `dy -1..=MAX_GATED_DY`, the column reaches `dy = 3`, and the torches
/// sit inside both. Validating Horizon's wider scan box (`+-4`, up to
/// `dy = 32`) instead refused origins whose every write fits. One
/// check up front makes the plain offsets below exact.
fn podium_box(origin: [i32; 3]) -> Option<([i32; 3], [i32; 3])> {
    let corner = |d: [i32; 3]| {
        Some([
            origin[0].checked_add(d[0])?,
            origin[1].checked_add(d[1])?,
            origin[2].checked_add(d[2])?,
        ])
    };
    Some((
        corner([-MAX_GATED_XZ, -1, -MAX_GATED_XZ])?,
        corner([MAX_GATED_XZ, MAX_GATED_DY, MAX_GATED_XZ])?,
    ))
}
/// What one gated cell writes, classified at compile time from its
/// `dy` and inner/outer gate result. `PortalOrAir` is the `dy = 0`
/// inner disc: portal through `replace` when active (same-block
/// skip + destroy), plain air written directly when inactive, exactly
/// as Horizon's branch tree did per call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PodiumCell {
    Bedrock,
    EndStone,
    Air,
    PortalOrAir,
}

const fn cell_action(dy: i32, inner: bool) -> PodiumCell {
    if dy < 0 {
        if inner {
            PodiumCell::Bedrock
        } else {
            PodiumCell::EndStone
        }
    } else if dy > 0 {
        PodiumCell::Air
    } else if inner {
        PodiumCell::PortalOrAir
    } else {
        PodiumCell::Bedrock
    }
}

/// Every cell that passes the sphere gate, in Horizon's write order
/// (x fastest, then y, then z), with its write classification. Built
/// by the same scan `place` used to run per call, so the table cannot
/// drift from `gate`/`cell_action`; the regression tests pin both.
const GATED_CELLS: [(i32, i32, i32, PodiumCell); 145] = gated_cells();

const fn gated_cells() -> [(i32, i32, i32, PodiumCell); 145] {
    let mut cells = [(0, 0, 0, PodiumCell::Bedrock); 145];
    let mut count = 0;
    let mut dz = -MAX_GATED_XZ;
    while dz <= MAX_GATED_XZ {
        let mut dy = -1;
        while dy <= MAX_GATED_DY {
            let mut dx = -MAX_GATED_XZ;
            while dx <= MAX_GATED_XZ {
                if let Some(inner) = gate(dx, dy, dz) {
                    cells[count] = (dx, dy, dz, cell_action(dy, inner));
                    count += 1;
                }
                dx += 1;
            }
            dy += 1;
        }
        dz += 1;
    }
    assert!(count == cells.len(), "gated cell count changed");
    cells
}

/// Sphere gate for one box cell: `Some(true)` inside the inner disc,
/// `Some(false)` in the outer skirt, `None` outside both.
const fn gate(dx: i32, dy: i32, dz: i32) -> Option<bool> {
    let distance_sq = dx * dx + dy * dy + dz * dz;
    if distance_sq <= INNER_MAX_DIST_SQ {
        Some(true)
    } else if distance_sq <= OUTER_MAX_DIST_SQ {
        Some(false)
    } else {
        None
    }
}
fn offset(p: [i32; 3], d: [i32; 3]) -> [i32; 3] {
    // Only called with a validated podium box, where wrapping and
    // checked addition agree.
    std::array::from_fn(|i| p[i].wrapping_add(d[i]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn torch_table_pairs_each_facing_with_its_side() {
        // North is -z, east +x, south +z, west -x; every torch sits two
        // blocks above the origin on the bedrock column's side.
        assert_eq!(
            TORCHES,
            [
                ("north", [0, 2, -1]),
                ("east", [1, 2, 0]),
                ("south", [0, 2, 1]),
                ("west", [-1, 2, 0]),
            ]
        );
    }

    #[test]
    fn integer_gate_matches_float_radii_over_whole_box() {
        // Oracle is the copied float form, checked over the entire
        // Horizon box (including the dy layers place no longer visits).
        for dz in -4..=4 {
            for dy in -1..=32 {
                for dx in -4..=4 {
                    let distance = f64::from(dx * dx + dy * dy + dz * dz);
                    let expected = if distance < 2.5 * 2.5 {
                        Some(true)
                    } else if distance < 3.5 * 3.5 {
                        Some(false)
                    } else {
                        None
                    };
                    assert_eq!(gate(dx, dy, dz), expected, "cell {dx} {dy} {dz}");
                    if dy > MAX_GATED_DY {
                        assert_eq!(expected, None, "dy {dy} must never write");
                    }
                }
            }
        }
        // Boundary cells: largest inner / outer distances still write,
        // the first distance past the outer gate does not.
        assert_eq!(gate(1, 2, 1), Some(true));
        assert_eq!(gate(2, 2, 2), Some(false));
        assert_eq!(gate(0, MAX_GATED_DY, 0), Some(false));
        assert_eq!(gate(2, 3, 0), None);
    }

    #[test]
    fn gated_cells_table_matches_scan_in_write_order() {
        // Regression for the compile-time table `place` now iterates:
        // it must be exactly the gated cells of the x-fastest scan,
        // in order, with no rejected cell and no duplicate write.
        let mut expected = Vec::new();
        for dz in -MAX_GATED_XZ..=MAX_GATED_XZ {
            for dy in -1..=MAX_GATED_DY {
                for dx in -MAX_GATED_XZ..=MAX_GATED_XZ {
                    if let Some(inner) = gate(dx, dy, dz) {
                        expected.push((dx, dy, dz, cell_action(dy, inner)));
                    }
                }
            }
        }
        assert_eq!(GATED_CELLS.as_slice(), expected.as_slice());
        assert_eq!(GATED_CELLS.len(), 145);
        assert_eq!(
            GATED_CELLS.first(),
            Some(&(-1, -1, -3, PodiumCell::EndStone))
        );
        assert_eq!(GATED_CELLS.last(), Some(&(1, 1, 3, PodiumCell::Air)));
        let unique: BTreeSet<_> = GATED_CELLS
            .iter()
            .map(|&(dx, dy, dz, _)| (dx, dy, dz))
            .collect();
        assert_eq!(unique.len(), GATED_CELLS.len());
    }

    #[test]
    fn cell_action_matches_the_old_branch_tree_and_table_counts() {
        // Regression for the compile-time classification `place_cells`
        // now matches on: every (dy, inner) pair must keep the write
        // Horizon's per-call branch tree chose, including the two
        // bedrock arms (below-origin inner, origin-level outer) and
        // the active-dependent origin-level inner disc.
        for dy in -1..=MAX_GATED_DY {
            for inner in [false, true] {
                let expected = if dy < 0 && inner {
                    PodiumCell::Bedrock
                } else if dy < 0 {
                    PodiumCell::EndStone
                } else if dy > 0 {
                    PodiumCell::Air
                } else if inner {
                    PodiumCell::PortalOrAir
                } else {
                    PodiumCell::Bedrock
                };
                assert_eq!(cell_action(dy, inner), expected, "dy {dy} inner {inner}");
            }
        }
        // Exact per-action write counts pin the table against a gate
        // or classification drift that preserved the total: replace
        // cells are 87 inactive (end_stone + air) and 108 active
        // (plus the portal disc), the rest are direct bedrock writes.
        let count = |cell| GATED_CELLS.iter().filter(|c| c.3 == cell).count();
        assert_eq!(count(PodiumCell::Bedrock), 37);
        assert_eq!(count(PodiumCell::EndStone), 16);
        assert_eq!(count(PodiumCell::Air), 71);
        assert_eq!(count(PodiumCell::PortalOrAir), 21);
    }

    #[test]
    fn podium_box_bounds_are_the_exact_write_bounds() {
        // No gated cell sits on the dx/dz = +-4 planes the loops and the
        // bounds check used to include, so capping them changes no write.
        for dy in -1..=MAX_GATED_DY {
            for d in -4..=4 {
                assert_eq!(gate(4, dy, d), None);
                assert_eq!(gate(-4, dy, d), None);
                assert_eq!(gate(d, dy, 4), None);
                assert_eq!(gate(d, dy, -4), None);
            }
        }
        // Origins whose farthest write lands exactly on the i32 edge
        // are accepted (the old +-4 / dy=32 box refused both), while
        // one step further, where a real write would wrap, is refused.
        assert_eq!(
            podium_box([i32::MAX - 3, i32::MAX - 3, i32::MAX - 3]),
            Some(([i32::MAX - 6, i32::MAX - 4, i32::MAX - 6], [i32::MAX; 3]))
        );
        assert_eq!(
            podium_box([i32::MIN + 3, i32::MIN + 1, i32::MIN + 3]),
            Some(([i32::MIN; 3], [i32::MIN + 6, i32::MIN + 4, i32::MIN + 6]))
        );
        assert_eq!(podium_box([i32::MAX - 2, 0, 0]), None);
        assert_eq!(podium_box([0, i32::MAX - 2, 0]), None);
        assert_eq!(podium_box([0, 0, i32::MIN + 2]), None);
        assert_eq!(podium_box([0, i32::MIN, 0]), None);
    }

    #[test]
    fn offset_wraps_like_the_copied_core() {
        assert_eq!(offset([i32::MAX, 64, 0], [4, -1, -4]), [i32::MIN + 3, 63, -4]);
    }

    /// Synthetic registry with the podium's plain blocks plus only the
    /// given wall_torch facings (first one is the default), mirroring
    /// the Bedrock adapter's registry shape.
    fn podium_registry(facings: &[&str]) -> crate::registry::BlockRegistry {
        podium_registry_with(facings, false)
    }

    fn podium_registry_with(
        facings: &[&str],
        extra_end_stone_state: bool,
    ) -> crate::registry::BlockRegistry {
        use horizon_core::nbt::Tag;
        let plain = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:bedrock",
            "minecraft:end_stone",
            "minecraft:end_portal",
        ];
        let mut states: Vec<Tag> = plain
            .iter()
            .map(|id| Tag::compound([("id", Tag::String((*id).into()))]))
            .collect();
        if extra_end_stone_state {
            // A second state of the same block, so its same-block set
            // holds a variant beyond the default target state.
            states.push(Tag::compound([
                ("id", Tag::String("minecraft:end_stone".into())),
                (
                    "properties",
                    Tag::compound([("variant", Tag::String("extra".into()))]),
                ),
            ]));
        }
        let torch_default = states.len() as i32;
        states.extend(facings.iter().map(|facing| {
            Tag::compound([
                ("id", Tag::String("minecraft:wall_torch".into())),
                (
                    "properties",
                    Tag::compound([("facing", Tag::String((*facing).into()))]),
                ),
            ])
        }));
        let mut defaults: Vec<(&str, Tag)> = plain
            .iter()
            .enumerate()
            .map(|(index, id)| (*id, Tag::Int(index as i32)))
            .collect();
        defaults.push(("minecraft:wall_torch", Tag::Int(torch_default)));
        crate::registry::BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states)),
            ("defaults", Tag::compound(defaults)),
        ]))
        .expect("synthetic podium registry is valid")
    }

    #[test]
    fn missing_torch_facing_is_refused_not_defaulted() {
        // All four facings present: decodes, four distinct states.
        let registry = podium_registry(&["north", "east", "south", "west"]);
        let bindings = FeatureBlockBindings::new(&registry, BTreeSet::new())
            .expect("podium bindings are valid");
        let feature = EndPodiumFeature::from_json(r#"{"active":true}"#, &bindings)
            .expect("full registry decodes");
        for (index, state) in feature.torches.iter().enumerate() {
            assert!(!feature.torches[..index].contains(state));
        }
        // Replace-kind indices stay wired to their blocks. Every
        // podium block here is stateless, so each same-block set
        // holds only its target state and decode must store `None`
        // for it instead of allocating a slice the exact check
        // already decides.
        assert!(
            feature.same_blocks.iter().all(Option::is_none),
            "stateless podium blocks must not allocate same-block sets"
        );
        // A registry missing a facing used to decode silently: the
        // tolerant codec kept the default state for the missing
        // direction, stamping wrong-facing torches. It must now be
        // refused, naming the first unresolved direction. The last
        // case is the one a distinctness check cannot catch: the
        // default facing is `down`, so the collapsed north torch
        // still differed from the three resolved states.
        for (facings, missing) in [
            (&["north"][..], "east"),
            (&["north", "east", "south"][..], "west"),
            (&["down", "east", "south", "west"][..], "north"),
        ] {
            let registry = podium_registry(facings);
            let bindings = FeatureBlockBindings::new(&registry, BTreeSet::new())
                .expect("podium bindings are valid");
            let error = EndPodiumFeature::from_json(r#"{"active":true}"#, &bindings)
                .expect_err("missing facing must not decode");
            assert!(
                error.to_string().contains(missing),
                "error {error} must name {missing}"
            );
        }
    }

    #[test]
    fn bom_prefixed_json_decodes_like_other_entry_points() {
        // Regression: this was the worldgen `from_json` that did not
        // strip one leading UTF-8 BOM, so pack-authored podium JSON
        // a sibling entry point accepts was refused here. The flag
        // must still be read from the stripped document, and a
        // second BOM must still be refused, not stripped in a loop.
        let registry = podium_registry(&["north", "east", "south", "west"]);
        let bindings = FeatureBlockBindings::new(&registry, BTreeSet::new())
            .expect("podium bindings are valid");
        let feature = EndPodiumFeature::from_json("\u{feff}{\"active\":true}", &bindings)
            .expect("one BOM decodes");
        assert!(feature.active);
        let feature = EndPodiumFeature::from_json("\u{feff}{}", &bindings)
            .expect("one BOM with default config decodes");
        assert!(!feature.active);
        assert!(
            EndPodiumFeature::from_json("\u{feff}\u{feff}{\"active\":true}", &bindings).is_err(),
            "second BOM must be refused"
        );
    }

    #[test]
    fn exact_block_skips_replace_even_with_empty_same_set() {
        // Regression: the active skip used to consult only the
        // same-block set, so a set missing the target state (empty or
        // inconsistent bindings) destroyed an already-correct block,
        // dropping its loot, and wrote the same state back. The exact
        // state must skip regardless of the set; accepted variants
        // still skip through the set, and anything else still
        // replaces.
        let registry = podium_registry(&["north", "east", "south", "west"]);
        let bindings = FeatureBlockBindings::new(&registry, BTreeSet::new())
            .expect("podium bindings are valid");
        let feature = EndPodiumFeature::from_json(r#"{"active":true}"#, &bindings)
            .expect("full registry decodes");
        assert!(is_same_block(feature.end_stone, feature.end_stone, None));
        assert!(is_same_block(feature.portal, feature.portal, None));
        assert!(is_same_block(feature.end_stone, feature.end_stone, Some(&[])));
        let mut variants = [feature.air, feature.portal];
        variants.sort();
        assert!(is_same_block(
            feature.air,
            feature.end_stone,
            Some(&variants)
        ));
        assert!(!is_same_block(
            feature.bedrock,
            feature.end_stone,
            Some(&variants)
        ));
        assert!(!is_same_block(feature.bedrock, feature.end_stone, None));
        assert!(!is_same_block(feature.bedrock, feature.end_stone, Some(&[])));
    }

    #[test]
    fn variant_state_keeps_its_same_block_set() {
        // Regression for the `None` same-block storage: a block with
        // a second state must keep its flattened set (sorted, for
        // `replace`'s binary search) so an active replace still
        // skips the variant instead of destroying it, while the
        // stateless kinds beside it stay `None`.
        let registry = podium_registry_with(&["north", "east", "south", "west"], true);
        let bindings = FeatureBlockBindings::new(&registry, BTreeSet::new())
            .expect("podium bindings are valid");
        let feature = EndPodiumFeature::from_json(r#"{"active":true}"#, &bindings)
            .expect("registry with an end_stone variant decodes");
        let set = feature.same_blocks[0]
            .as_deref()
            .expect("end_stone variant must keep its same-block set");
        assert_eq!(set.len(), 2);
        assert!(set.windows(2).all(|w| w[0] < w[1]), "set must be sorted");
        assert!(set.binary_search(&feature.end_stone).is_ok());
        let variant = *set
            .iter()
            .find(|state| **state != feature.end_stone)
            .expect("set holds the variant state");
        assert!(is_same_block(variant, feature.end_stone, Some(set)));
        assert!(!is_same_block(feature.bedrock, feature.end_stone, Some(set)));
        assert!(feature.same_blocks[1].is_none(), "air stays stateless");
        assert!(feature.same_blocks[2].is_none(), "portal stays stateless");
    }
}
