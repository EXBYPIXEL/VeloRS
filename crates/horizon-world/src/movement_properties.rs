//! Registry-bound block movement coefficients, identities and reloadable tags.
//!
//! Live wiring (grep-verified): only the Bedrock name table
//! [`bedrock_coefficients`] has production callers — player ground
//! friction (`src/player.rs`), jump/speed factors via
//! `movement_support::bedrock_ground_*`, and fall-distance reduction
//! via `block_landing`. The registry/NBT bundle path
//! (`MovementProperties::from_nbt`/`from_table`/`bind`,
//! `BoundMovementProperties::rebind`, [`MovementTags`],
//! [`bedrock_movement_block`]) has no caller anywhere outside this
//! file and its tests; `BoundMovementProperties` is only referenced
//! by crate-internal `block_landing`, test-only `horizon-gameplay`
//! TNT, and `horizon-client-lib` motion helpers. Known duplicates
//! outside this file (not deleted here): slime/bed bounce also lives
//! in `movement_restitution::bedrock_block_bounce_restitution` (the
//! production entity-bounce caller), and a friction table in
//! `horizon-items::blocks`.
use horizon_core::position::BlockPos;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, io,
};
use {
    crate::{
        DATA_VERSION,
        compression::invalid,
        movement_support::MovementBlockWorld,
        registry::{BlockRegistry, BlockStateId, BlockTable},
    },
    horizon_core::nbt::Tag,
};

#[derive(Clone, Copy, Debug)]
pub struct MovementCoefficients {
    pub friction: f32,
    pub speed_factor: f32,
    pub jump_factor: f32,
    pub bounce_restitution: f32,
    pub fall_distance_reduction: f32,
    pub fence_gate: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct MovementBlock {
    pub state: BlockStateId,
    pub coefficients: MovementCoefficients,
    pub fence: bool,
    pub wall: bool,
    pub suppresses_bounce: bool,
    pub water: bool,
    pub bubble_column: bool,
    pub powder_snow: bool,
}
#[derive(Default)]
pub struct MovementTags {
    pub fences: BTreeSet<String>,
    pub walls: BTreeSet<String>,
    pub suppresses_bounce: BTreeSet<String>,
}
/// Definitions are private version-specific data; no runtime Java is required.
pub struct MovementProperties<'r> {
    registry: &'r BlockRegistry,
    definitions: BTreeMap<String, MovementCoefficients>,
}
impl<'r> MovementProperties<'r> {
    pub fn registry(&self) -> &'r BlockRegistry {
        self.registry
    }
    pub fn coefficients(&self, state: BlockStateId) -> io::Result<MovementCoefficients> {
        let state = self
            .registry
            .state(state)
            .ok_or_else(|| invalid("movement state outside registry"))?;
        self.definitions
            .get(&state.name)
            .copied()
            .ok_or_else(|| invalid("missing movement definition"))
    }

    pub fn from_nbt(tag: &Tag, registry: &'r BlockRegistry) -> io::Result<Self> {
        Self::from_table(BlockTable::check(tag, registry, "movement")?)
    }
    pub fn from_table(table: BlockTable<'_, 'r>) -> io::Result<Self> {
        let (tag, registry) = (table.tag(), table.registry());
        if tag.get("DataVersion") != Some(&Tag::Int(DATA_VERSION)) {
            return Err(invalid("movement properties DataVersion mismatch"));
        }
        let Some(Tag::Compound(blocks)) = tag.get("blocks") else {
            return Err(invalid("missing movement definitions"));
        };
        let mut definitions = BTreeMap::new();
        for (name, properties) in blocks {
            let name = name.to_string().map_err(|e| invalid(e.to_string()))?;
            // `default_state` resolves a bare Bedrock spelling
            // (`oak_fence`) to the registered id, so key the
            // definition by that canonical name: keying it by the raw
            // spelling left the completeness check below (by
            // `state.name`) reporting it missing, and a second
            // spelling of the same block silently overwrote the first
            // instead of being refused as a duplicate.
            let Some(default) = registry.default_state(&name) else {
                return Err(invalid("unknown movement definition"));
            };
            let name = registry
                .state(default)
                .ok_or_else(|| invalid("unknown movement definition"))?
                .name
                .clone();
            if definitions.contains_key(&name) {
                return Err(invalid("duplicate movement definition"));
            }
            let float = |key: &str| -> io::Result<f32> {
                match properties.get(key) {
                    // A NaN/infinite coefficient would poison every
                    // velocity it touches; reject it at load.
                    Some(Tag::Float(bits)) if f32::from_bits(*bits).is_finite() => {
                        Ok(f32::from_bits(*bits))
                    }
                    _ => Err(invalid(format!("missing or invalid movement {key}"))),
                }
            };
            let fence_gate = match properties.get("fenceGate") {
                Some(Tag::Byte(0)) => false,
                Some(Tag::Byte(1)) => true,
                _ => return Err(invalid("invalid movement gate identity")),
            };
            definitions.insert(
                name,
                MovementCoefficients {
                    friction: float("friction")?,
                    speed_factor: float("speedFactor")?,
                    jump_factor: float("jumpFactor")?,
                    bounce_restitution: float("bounceRestitution")?,
                    fall_distance_reduction: float("fallDistanceReduction")?,
                    fence_gate,
                },
            );
        }
        for id in 0..registry.len() {
            if !definitions.contains_key(&registry.state(BlockStateId(id as u32)).unwrap().name) {
                return Err(invalid("missing movement definition"));
            }
        }
        Ok(Self {
            registry,
            definitions,
        })
    }
    /// Bind again when tags reload; existing bindings retain their old snapshot.
    pub fn bind(&self, tags: &MovementTags) -> io::Result<BoundMovementProperties> {
        let tags = canonical_tags(self.registry, tags)?;
        let states = (0..self.registry.len())
            .map(|id| {
                let name = &self.registry.state(BlockStateId(id as u32)).unwrap().name;
                MovementBlock {
                    state: BlockStateId(id as u32),
                    coefficients: self.definitions[name],
                    fence: tags.fences.contains(name),
                    wall: tags.walls.contains(name),
                    suppresses_bounce: tags.suppresses_bounce.contains(name),
                    water: name == "minecraft:water",
                    bubble_column: name == "minecraft:bubble_column",
                    powder_snow: name == "minecraft:powder_snow",
                }
            })
            .collect();
        Ok(BoundMovementProperties { states })
    }
}
/// Tag members in the registry's canonical spelling. Validation alone
/// is not enough: `default_state` accepts a bare Bedrock spelling
/// (`oak_fence`, `:cobblestone_wall`), but the per-state lookup is by
/// the registered `minecraft:` name, so a member kept in its raw
/// spelling validated and then silently bound nothing — the fence
/// pinned as a plain block. Unknown members are still refused.
fn canonical_tags(registry: &BlockRegistry, tags: &MovementTags) -> io::Result<MovementTags> {
    let canonical = |names: &BTreeSet<String>| -> io::Result<BTreeSet<String>> {
        names
            .iter()
            .map(|name| {
                let default = registry
                    .default_state(name)
                    .ok_or_else(|| invalid("unknown movement tag member"))?;
                Ok(registry
                    .state(default)
                    .ok_or_else(|| invalid("unknown movement tag member"))?
                    .name
                    .clone())
            })
            .collect()
    };
    Ok(MovementTags {
        fences: canonical(&tags.fences)?,
        walls: canonical(&tags.walls)?,
        suppresses_bounce: canonical(&tags.suppresses_bounce)?,
    })
}
pub struct BoundMovementProperties {
    states: Vec<MovementBlock>,
}
impl BoundMovementProperties {
    #[inline]
    pub fn get(&self, state: BlockStateId) -> io::Result<MovementBlock> {
        self.states
            .get(state.0 as usize)
            .copied()
            .ok_or_else(|| invalid("movement state outside registry"))
    }
    /// Rebind reloadable movement block tags (`#minecraft:fences`, `#minecraft:walls`,
    /// `#minecraft:suppresses_bounce`) while keeping the frozen per-state coefficients.
    pub fn rebind(&self, registry: &BlockRegistry, tags: &MovementTags) -> io::Result<Self> {
        if self.states.len() != registry.len() {
            return Err(invalid("movement registry length mismatch"));
        }
        let tags = canonical_tags(registry, tags)?;
        let states = self
            .states
            .iter()
            .enumerate()
            .map(|(id, block)| {
                let name = &registry.state(BlockStateId(id as u32)).unwrap().name;
                MovementBlock {
                    fence: tags.fences.contains(name),
                    wall: tags.walls.contains(name),
                    suppresses_bounce: tags.suppresses_bounce.contains(name),
                    ..*block
                }
            })
            .collect();
        Ok(Self { states })
    }
}
/// Bedrock harmonization for a server that has block names, not the
/// Horizon movement NBT bundle. This owns the name-known vanilla
/// movement coefficients used by live Bedrock
/// physics; unknown blocks keep Horizon's default properties
/// (friction 0.6, speed/jump factor 1.0, no bounce or fall-distance
/// reduction). Bedrock aliases (`slime`, `flowing_water`) and bare
/// names are accepted alongside Java names.
/// Short vanilla name for `minecraft:`-prefixed or bare names; a foreign
/// namespace never matches a vanilla coefficient or identity (the same
/// rule `movement_restitution::bedrock_block_bounce_restitution` applies).
/// An embedded Bedrock state (`minecraft:bed[color=14]`,
/// `oak_fence_gate[open_bit=1]`) is state, not identity, and is stripped
/// first — without that, suffix/exact matches below silently missed
/// every state-carrying name the live server hands out. An empty
/// namespace (`:blue_ice`) names the vanilla block, the same boundary
/// the registry's `default_state` and `block_landing` apply, and
/// whitespace around the name (or before `[`) is formatting, not
/// identity: unhandled, `:blue_ice` read as a foreign block at the
/// default friction and ` blue_ice ` missed every match below.
fn bedrock_short(name: &str) -> Option<&str> {
    let name = name.split('[').next().unwrap_or(name).trim();
    match name
        .strip_prefix("minecraft:")
        .or_else(|| name.strip_prefix(':'))
    {
        Some(short) if !short.contains(':') => Some(short),
        Some(_) => None,
        None if name.contains(':') => None,
        None => Some(name),
    }
}

/// Java's per-colour beds and Bedrock's single `bed` share Horizon's bed
/// coefficients. Enumerated, not an `_bed` suffix match, so Horizon
/// lookalikes (`straw_bed`, `flower_bed`) keep the defaults.
fn is_bed(short: &str) -> bool {
    matches!(
        short,
        "bed"
            | "white_bed"
            | "orange_bed"
            | "magenta_bed"
            | "light_blue_bed"
            | "yellow_bed"
            | "lime_bed"
            | "pink_bed"
            | "gray_bed"
            | "light_gray_bed"
            | "cyan_bed"
            | "purple_bed"
            | "blue_bed"
            | "brown_bed"
            | "green_bed"
            | "red_bed"
            | "black_bed"
    )
}

pub fn bedrock_coefficients(name: &str) -> MovementCoefficients {
    bedrock_coefficients_for_short(bedrock_short(name).unwrap_or(""))
}

/// Coefficients for an already-parsed short name, so callers that
/// parsed the name for identity checks (e.g. [`bedrock_movement_block`])
/// do not pay for a second `bedrock_short` scan of the same string.
fn bedrock_coefficients_for_short(short: &str) -> MovementCoefficients {
    let mut coefficients = MovementCoefficients {
        friction: 0.6,
        speed_factor: 1.0,
        jump_factor: 1.0,
        bounce_restitution: 0.0,
        fall_distance_reduction: 0.0,
        fence_gate: short == "fence_gate" || short.ends_with("_fence_gate"),
    };
    match short {
        "blue_ice" => coefficients.friction = 0.989,
        "ice" | "packed_ice" | "frosted_ice" => coefficients.friction = 0.98,
        "slime" | "slime_block" => {
            coefficients.friction = 0.8;
            coefficients.bounce_restitution = 1.0;
        }
        "honey_block" => {
            coefficients.friction = 0.8;
            coefficients.speed_factor = 0.4;
            coefficients.jump_factor = 0.5;
        }
        "soul_sand" => coefficients.speed_factor = 0.4,
        "powder_snow" => coefficients.speed_factor = 0.9,
        "shelf_mushroom" => {
            // Horizon shelf mushroom: bounceRestitution 0.75 and
            // fallDistanceReduction 0.5 (like beds, it still hurts).
            // It was missing here, so it read as a plain block with
            // no bounce and no fall-distance reduction even though
            // `block_landing` already plays its bounce reaction.
            coefficients.bounce_restitution = 0.75;
            coefficients.fall_distance_reduction = 0.5;
        }
        // Suffix gate first: most blocks are not beds, and one
        // `_bed` suffix check is cheaper than `is_bed`'s seventeen
        // name comparisons on every ground-coefficient lookup.
        // `bed` itself has no `_bed` suffix, so it is named here;
        // lookalikes (`straw_bed`) still fall through `is_bed`.
        _ if short == "bed" || (short.ends_with("_bed") && is_bed(short)) => {
            // Horizon bed properties: bounceRestitution 0.75 (the same
            // 0.75F bed bounce Bedrock applies) and fallDistanceReduction
            // 0.5. The bounce previously read 0.5, conflating it with
            // the fall-distance reduction, so a bed returned only half
            // the landing velocity instead of three quarters.
            coefficients.bounce_restitution = 0.75;
            coefficients.fall_distance_reduction = 0.5;
        }
        _ => {}
    }
    coefficients
}

/// One Bedrock-named state bound without the movement NBT bundle.
/// Reloadable Java tags have no Bedrock server counterpart here, so
/// fence/wall identity follows the vanilla name families and
/// `suppresses_bounce` is honey, matching `#minecraft:suppresses_bounce`.
pub fn bedrock_movement_block(state: BlockStateId, name: &str) -> MovementBlock {
    let short = bedrock_short(name).unwrap_or("");
    MovementBlock {
        state,
        coefficients: bedrock_coefficients_for_short(short),
        // Bedrock's oak fence is plain `fence`, not `oak_fence`
        // (same spelling `movement_support::bedrock_is_fence` accepts);
        // the suffix alone missed it, so it never pinned as a fence.
        fence: short == "fence" || short.ends_with("_fence"),
        wall: short.ends_with("_wall"),
        suppresses_bounce: short == "honey_block",
        water: matches!(short, "water" | "flowing_water"),
        bubble_column: short == "bubble_column",
        powder_snow: short == "powder_snow",
    }
}

pub trait MovementBlockProvider {
    type Error;
    fn movement_block_state(&mut self, position: BlockPos) -> Result<BlockStateId, Self::Error>;
}
#[derive(Debug)]
pub enum MovementBlockError<E> {
    Data(io::Error),
    World(E),
}
impl<E: fmt::Display> fmt::Display for MovementBlockError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Data(e) => e.fmt(f),
            Self::World(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for MovementBlockError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(match self {
            Self::Data(e) => e,
            Self::World(e) => e,
        })
    }
}
/// Edits to the factors a block gives the entities on it (`Block.getJumpFactor` and
/// `getSpeedFactor`), made where the game reads them, before the entity combines the block at
/// its feet with the one below.
pub trait BlockFactorEdits {
    fn jump(&self, state: BlockStateId, factor: f32) -> f32;
    fn speed(&self, state: BlockStateId, factor: f32) -> f32;
}
/// No edits: every block gives its own factor.
pub struct NoFactorEdits;
impl BlockFactorEdits for NoFactorEdits {
    fn jump(&self, _: BlockStateId, factor: f32) -> f32 {
        factor
    }
    fn speed(&self, _: BlockStateId, factor: f32) -> f32 {
        factor
    }
}
pub struct RegistryMovementWorld<'a, W> {
    pub properties: &'a BoundMovementProperties,
    pub world: &'a mut W,
    pub edits: &'a dyn BlockFactorEdits,
}
impl<W: MovementBlockProvider> MovementBlockWorld for RegistryMovementWorld<'_, W> {
    type Error = MovementBlockError<W::Error>;
    type State = MovementBlock;
    fn block_state(&mut self, p: BlockPos) -> Result<MovementBlock, Self::Error> {
        let state = self
            .world
            .movement_block_state(p)
            .map_err(MovementBlockError::World)?;
        self.properties.get(state).map_err(MovementBlockError::Data)
    }
    fn is_fence(&mut self, s: MovementBlock) -> Result<bool, Self::Error> {
        Ok(s.fence)
    }
    fn is_wall(&mut self, s: MovementBlock) -> Result<bool, Self::Error> {
        Ok(s.wall)
    }
    fn is_fence_gate(&mut self, s: MovementBlock) -> Result<bool, Self::Error> {
        Ok(s.coefficients.fence_gate)
    }
    fn is_water(&mut self, s: MovementBlock) -> Result<bool, Self::Error> {
        Ok(s.water)
    }
    fn is_bubble_column(&mut self, s: MovementBlock) -> Result<bool, Self::Error> {
        Ok(s.bubble_column)
    }
    fn jump_factor(&mut self, s: MovementBlock) -> Result<f32, Self::Error> {
        Ok(self.edits.jump(s.state, s.coefficients.jump_factor))
    }
    fn speed_factor(&mut self, s: MovementBlock) -> Result<f32, Self::Error> {
        Ok(self.edits.speed(s.state, s.coefficients.speed_factor))
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn bedrock_names_own_movement_coefficients() {
        assert_eq!(bedrock_coefficients("minecraft:stone").friction, 0.6);
        assert_eq!(bedrock_coefficients("blue_ice").friction, 0.989);
        assert_eq!(bedrock_coefficients("minecraft:packed_ice").friction, 0.98);
        assert_eq!(bedrock_coefficients("soul_sand").speed_factor, 0.4);
        assert_eq!(bedrock_coefficients("soul_soil").speed_factor, 1.0);
        let honey = bedrock_coefficients("minecraft:honey_block");
        assert_eq!((honey.friction, honey.speed_factor, honey.jump_factor), (0.8, 0.4, 0.5));
        assert_eq!(bedrock_coefficients("powder_snow").speed_factor, 0.9);
        assert_eq!(bedrock_coefficients("slime").bounce_restitution, 1.0);
        assert!(bedrock_coefficients("oak_fence_gate").fence_gate);
        assert_eq!(bedrock_coefficients("bed").fall_distance_reduction, 0.5);
    }

    #[test]
    fn bedrock_movement_block_coefficients_match_name_lookup() {
        // `bedrock_movement_block` reuses its parsed short name for the
        // coefficients instead of re-parsing; that must stay identical
        // to the public name lookup for every spelling class, foreign
        // namespaces and empty names included.
        for name in [
            "minecraft:stone",
            "minecraft:blue_ice",
            ":honey_block",
            " oak_fence_gate [open_bit=1]",
            "minecraft:bed[color=14]",
            "shelf_mushroom",
            "minecraft:flowing_water",
            "mod:white_bed",
            "mod:oak_fence_gate",
            "",
            ":",
            "minecraft:",
        ] {
            let direct = bedrock_coefficients(name);
            let block = bedrock_movement_block(BlockStateId(0), name).coefficients;
            assert_eq!(
                (
                    block.friction,
                    block.speed_factor,
                    block.jump_factor,
                    block.bounce_restitution,
                    block.fall_distance_reduction,
                    block.fence_gate,
                ),
                (
                    direct.friction,
                    direct.speed_factor,
                    direct.jump_factor,
                    direct.bounce_restitution,
                    direct.fall_distance_reduction,
                    direct.fence_gate,
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn bedrock_beds_bounce_and_reduce_fall_distance() {
        // Every colour plus bare `bed`: the `_bed` suffix gate in
        // front of `is_bed` must not drop any of them.
        for name in [
            "bed",
            "minecraft:white_bed",
            "orange_bed",
            "magenta_bed",
            "light_blue_bed",
            "yellow_bed",
            "lime_bed",
            "pink_bed",
            "gray_bed",
            "light_gray_bed",
            "cyan_bed",
            "purple_bed",
            "blue_bed",
            "brown_bed",
            "green_bed",
            "red_bed",
            "black_bed",
        ] {
            let bed = bedrock_coefficients(name);
            assert_eq!(
                (bed.bounce_restitution, bed.fall_distance_reduction),
                (0.75, 0.5),
                "{name}"
            );
        }
        // Horizon lookalikes are not vanilla beds, and neither are
        // names that merely contain or end near the suffix gate.
        for name in ["straw_bed", "flower_bed", "_bed", "xbed", "bedrock", "bed_"] {
            let other = bedrock_coefficients(name);
            assert_eq!(
                (other.bounce_restitution, other.fall_distance_reduction),
                (0.0, 0.0),
                "{name}"
            );
        }
    }

    #[test]
    fn bedrock_shelf_mushroom_bounces_and_reduces_fall_distance() {
        for name in [
            "shelf_mushroom",
            "minecraft:shelf_mushroom",
            "minecraft:shelf_mushroom[size=large]",
        ] {
            let shelf = bedrock_coefficients(name);
            assert_eq!(
                (shelf.bounce_restitution, shelf.fall_distance_reduction),
                (0.75, 0.5),
                "{name}"
            );
            // Otherwise it keeps the default movement coefficients.
            assert_eq!(
                (shelf.friction, shelf.speed_factor, shelf.jump_factor),
                (0.6, 1.0, 1.0),
                "{name}"
            );
        }
        let foreign = bedrock_coefficients("mod:shelf_mushroom");
        assert_eq!(
            (foreign.bounce_restitution, foreign.fall_distance_reduction),
            (0.0, 0.0)
        );
    }

    #[test]
    fn foreign_namespace_never_matches_vanilla_movement() {
        let foreign = bedrock_coefficients("mod:oak_fence_gate");
        assert!(!foreign.fence_gate);
        assert_eq!(bedrock_coefficients("mod:blue_ice").friction, 0.6);
        assert_eq!(bedrock_coefficients("mod:white_bed").bounce_restitution, 0.0);
        let block = bedrock_movement_block(BlockStateId(0), "mod:oak_fence");
        assert!(!block.fence && !block.wall && !block.water);
        assert!(!bedrock_movement_block(BlockStateId(0), "mod:honey_block").suppresses_bounce);
    }

    #[test]
    fn empty_namespace_and_whitespace_name_the_vanilla_block() {
        // `:blue_ice` is the registry's empty-namespace spelling of
        // `minecraft:blue_ice`, not a foreign block; whitespace
        // around the name or before `[` is formatting. Both used to
        // fall through to the default coefficients / no identity.
        assert_eq!(bedrock_coefficients(":blue_ice").friction, 0.989);
        assert_eq!(bedrock_coefficients(" :honey_block ").jump_factor, 0.5);
        assert!(bedrock_coefficients("minecraft:oak_fence_gate ").fence_gate);
        let bed = bedrock_coefficients(":bed[color=14]");
        assert_eq!(
            (bed.bounce_restitution, bed.fall_distance_reduction),
            (0.75, 0.5)
        );
        assert!(bedrock_movement_block(BlockStateId(0), " oak_fence [wall_post_bit=1]").fence);
        assert!(bedrock_movement_block(BlockStateId(0), ":honey_block").suppresses_bounce);
        assert!(bedrock_movement_block(BlockStateId(0), " :flowing_water ").water);
        // A second colon is a real (foreign) namespace again.
        assert_eq!(bedrock_coefficients(" :mod:blue_ice ").friction, 0.6);
        assert_eq!(bedrock_coefficients("::blue_ice").friction, 0.6);
        assert!(!bedrock_movement_block(BlockStateId(0), " mod:oak_fence ").fence);
    }

    #[test]
    fn embedded_state_is_not_part_of_the_identity() {
        let bed = bedrock_coefficients("minecraft:bed[color=14,head_piece_bit=1]");
        assert_eq!(
            (bed.bounce_restitution, bed.fall_distance_reduction),
            (0.75, 0.5)
        );
        assert!(bedrock_coefficients("oak_fence_gate[open_bit=1]").fence_gate);
        assert_eq!(bedrock_coefficients("minecraft:blue_ice[]").friction, 0.989);
        assert_eq!(
            bedrock_coefficients("minecraft:honey_block[]").jump_factor,
            0.5
        );
        // A foreign namespace stays foreign even with a state attached.
        assert_eq!(bedrock_coefficients("mod:bed[color=0]").bounce_restitution, 0.0);
        assert!(bedrock_movement_block(
            BlockStateId(0),
            "minecraft:flowing_water[liquid_depth=7]"
        )
        .water);
        assert!(bedrock_movement_block(BlockStateId(0), "oak_fence[wall_post_bit=1]").fence);
        assert!(!bedrock_movement_block(BlockStateId(0), "oak_fence_gate[open_bit=0]").fence);
        assert!(bedrock_movement_block(BlockStateId(0), "cobblestone_wall[wall_post_bit=1]").wall);
    }

    #[test]
    fn bedrock_block_identities_use_bedrock_aliases() {
        let water = bedrock_movement_block(BlockStateId(7), "minecraft:flowing_water");
        assert!(water.water && water.state == BlockStateId(7));
        assert!(bedrock_movement_block(BlockStateId(0), "oak_fence").fence);
        // Bedrock's oak fence is plain `fence`.
        assert!(bedrock_movement_block(BlockStateId(0), "minecraft:fence").fence);
        assert!(bedrock_movement_block(BlockStateId(0), "fence[wall_post_bit=1]").fence);
        assert!(!bedrock_movement_block(BlockStateId(0), "oak_fence_gate").fence);
        assert!(!bedrock_movement_block(BlockStateId(0), "fence_gate").fence);
        assert!(bedrock_movement_block(BlockStateId(0), "cobblestone_wall").wall);
        assert!(bedrock_movement_block(BlockStateId(0), "honey_block").suppresses_bounce);
    }

    #[test]
    fn bare_bedrock_names_canonicalize_in_definitions_and_tags() {
        // `default_state` resolves bare spellings, so a definition or
        // tag member spelled `oak_fence` must bind to the registered
        // `minecraft:oak_fence` — before canonicalization the
        // definition read as missing and the tag validated yet bound
        // nothing, pinning the fence as a plain block.
        let names = [
            "minecraft:oak_fence",
            "minecraft:cobblestone_wall",
            "minecraft:honey_block",
        ];
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(names.iter().map(|name| Tag::String((*name).into())).collect()),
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
        .unwrap();
        let coefficients = || {
            Tag::compound([
                ("friction", Tag::Float(0.6f32.to_bits())),
                ("speedFactor", Tag::Float(1.0f32.to_bits())),
                ("jumpFactor", Tag::Float(1.0f32.to_bits())),
                ("bounceRestitution", Tag::Float(0.0f32.to_bits())),
                ("fallDistanceReduction", Tag::Float(0.0f32.to_bits())),
                ("fenceGate", Tag::Byte(0)),
            ])
        };
        let table = |blocks: Vec<(&str, Tag)>| {
            Tag::compound([
                ("DataVersion", Tag::Int(DATA_VERSION)),
                (
                    "states",
                    Tag::List(names.iter().map(|name| Tag::String((*name).into())).collect()),
                ),
                ("blocks", Tag::compound(blocks)),
            ])
        };
        let properties = MovementProperties::from_nbt(
            &table(vec![
                ("oak_fence", coefficients()),
                (":cobblestone_wall", coefficients()),
                ("minecraft:honey_block", coefficients()),
            ]),
            &registry,
        )
        .unwrap();
        assert_eq!(
            properties
                .coefficients(BlockStateId(0))
                .unwrap()
                .friction,
            0.6
        );
        let tags = MovementTags {
            fences: ["oak_fence".to_string()].into(),
            walls: [":cobblestone_wall".to_string()].into(),
            suppresses_bounce: ["honey_block".to_string()].into(),
        };
        let bound = properties.bind(&tags).unwrap();
        assert!(bound.get(BlockStateId(0)).unwrap().fence);
        assert!(bound.get(BlockStateId(1)).unwrap().wall);
        assert!(bound.get(BlockStateId(2)).unwrap().suppresses_bounce);
        // The same bare spellings rebind after a tag reload.
        let rebound = properties
            .bind(&MovementTags::default())
            .unwrap()
            .rebind(&registry, &tags)
            .unwrap();
        assert!(rebound.get(BlockStateId(0)).unwrap().fence);
        assert!(rebound.get(BlockStateId(1)).unwrap().wall);
        assert!(rebound.get(BlockStateId(2)).unwrap().suppresses_bounce);
        // Two spellings of one block are a duplicate, not an overwrite.
        assert!(
            MovementProperties::from_nbt(
                &table(vec![
                    ("oak_fence", coefficients()),
                    ("minecraft:oak_fence", coefficients()),
                    ("minecraft:cobblestone_wall", coefficients()),
                    ("minecraft:honey_block", coefficients()),
                ]),
                &registry,
            )
            .is_err()
        );
        // Unknown members are still refused.
        assert!(
            properties
                .bind(&MovementTags {
                    fences: ["no_such_fence".to_string()].into(),
                    ..MovementTags::default()
                })
                .is_err()
        );
    }
}
