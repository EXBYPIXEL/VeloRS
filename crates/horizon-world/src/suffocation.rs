//! Native suffocation predicates bound to a registry and a resolved block-tag set.
//!
//! Horizon copy: the registry form below is verbatim. The Bedrock
//! server holds no pinned registry/tag bundle to construct it with
//! (no production `SuffocationRegistry::new` caller), so the live
//! path is the plain-data harmonization at the bottom of this file:
//! the same `SuffocationDefinition` classification over Bedrock
//! block names, with the caller's collision-shape table supplying
//! the full-vs-partial shape fact `TaggedFullCollision` reads from
//! the registry form. One classification owner either way.
use crate::{
    block_collision::{BlockCollisionRegistry, CollisionQueryError, DynamicCollisionWorld},
    compression::invalid,
    registry::BlockStateId,
};
use horizon_core::geometry::{ShapeOp, VoxelShape};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io,
    sync::Arc,
};

#[derive(Clone, Copy, Debug)]
pub enum SuffocationDefinition {
    TaggedFullCollision,
    Always,
    Never,
    NotExtendedPiston,
    ClosedShulker,
}
#[derive(Clone, Copy, Debug)]
enum Rule {
    Constant(bool),
    DynamicFull,
    Shulker,
}

pub struct SuffocationRegistry<'r> {
    collisions: Arc<BlockCollisionRegistry<'r>>,
    rules: Vec<Rule>,
}
impl<'r> SuffocationRegistry<'r> {
    pub fn collisions(&self) -> &BlockCollisionRegistry<'r> {
        &self.collisions
    }

    /// Rebind after the causes_suffocation tag changes. Definition keys and tag
    /// members are canonical block identifiers from the same pinned registry.
    pub fn new(
        collisions: Arc<BlockCollisionRegistry<'r>>,
        definitions: &BTreeMap<String, SuffocationDefinition>,
        causes_suffocation: &BTreeSet<String>,
    ) -> io::Result<Self> {
        let registry = collisions.registry();
        if definitions
            .keys()
            .chain(causes_suffocation)
            .any(|name| registry.default_state(name).is_none())
        {
            return Err(invalid("unknown suffocation definition or tag member"));
        }
        let mut full_shapes = HashMap::new();
        let mut rules = Vec::with_capacity(registry.len());
        for index in 0..registry.len() {
            let id = BlockStateId(index as u32);
            let state = registry.state(id).unwrap();
            let definition = definitions
                .get(&state.name)
                .ok_or_else(|| invalid("missing suffocation definition"))?;
            let rule = match definition {
                SuffocationDefinition::Always => Rule::Constant(true),
                SuffocationDefinition::Never => Rule::Constant(false),
                SuffocationDefinition::NotExtendedPiston => {
                    Rule::Constant(match state.properties.get("extended").map(String::as_str) {
                        Some("false") => true,
                        Some("true") => false,
                        _ => return Err(invalid("invalid piston suffocation property")),
                    })
                }
                SuffocationDefinition::ClosedShulker => Rule::Shulker,
                SuffocationDefinition::TaggedFullCollision => {
                    if !causes_suffocation.contains(&state.name) {
                        Rule::Constant(false)
                    } else if let Some(shape) = collisions.cached_shapes().cached_shape(id)? {
                        let identity = std::ptr::from_ref(shape);
                        let full = if let Some(full) = full_shapes.get(&identity) {
                            *full
                        } else {
                            let full = !shape
                                .join_is_not_empty(&VoxelShape::block(), ShapeOp::XOR)
                                .map_err(|e| invalid(e.to_string()))?;
                            full_shapes.insert(identity, full);
                            full
                        };
                        Rule::Constant(full)
                    } else {
                        Rule::DynamicFull
                    }
                }
            };
            rules.push(rule);
        }
        Ok(Self { collisions, rules })
    }

    pub fn is_suffocating<W: DynamicCollisionWorld>(
        &self,
        world: &mut W,
        state: BlockStateId,
        position: [i32; 3],
    ) -> Result<bool, CollisionQueryError<W::Error>> {
        let rule = self.rules.get(state.0 as usize).ok_or_else(|| {
            CollisionQueryError::Data(invalid("suffocation state outside registry"))
        })?;
        match rule {
            Rule::Constant(value) => Ok(*value),
            Rule::Shulker => world
                .shulker_is_closed(position)
                .map(|closed| closed != Some(false))
                .map_err(CollisionQueryError::Context),
            Rule::DynamicFull => self
                .collisions
                .collision_shape(world, state, position)?
                .join_is_not_empty(&VoxelShape::block(), ShapeOp::XOR)
                .map(|different| !different)
                .map_err(|error| CollisionQueryError::Data(invalid(error.to_string()))),
        }
    }
}

/// Bedrock plain-data form of the definitions above. `name` may be
/// namespaced and may carry embedded `[prop=value]` state;
/// `partial_shape` is the caller's collision-table verdict that the
/// state has a partial or empty collision shape (the registry
/// form's cached-shape full-cube test). Classification, in
/// definition order:
///
/// - `Always`: slime and the full-cube lanterns the shape table
///   shrinks, double slabs its slab family would exempt, and the
///   lowered full-footprint blocks (soul sand, farmland, dirt/
///   grass path, mud) vanilla suffocates with despite their
///   partial-height shape.
/// - `Never`: air/fluids and the transparent or non-full families
///   vanilla never suffocates with, however solid they read.
/// - `NotExtendedPiston`: an embedded `extended=true` piston base
///   does not suffocate; a bare piston name is the unextended
///   default and does, whatever the shape fact reads.
/// - `ClosedShulker`: no open state reaches this boundary by
///   name, so the shape fact carries it — a closed box is a
///   full cube and suffocates, an opening lid is partial and
///   does not; a caller with no shape for it reads closed,
///   matching the registry form's `closed != Some(false)`.
/// - `TaggedFullCollision`: everything else suffocates exactly
///   when its shape is a full cube — no partial shape, and none of
///   the partial families the shape table cannot express.
///
/// The named families above are vanilla definitions, so they only
/// classify bare or `minecraft:` names. A foreign-namespace block
/// that merely shares a vanilla short name (`custom:glass`,
/// `custom:slime`, `custom:oak_stairs`) carries none of those
/// definitions; like any unknown block it suffocates exactly when
/// its shape is a full cube.
pub fn bedrock_is_suffocating(name: &str, partial_shape: bool) -> bool {
    let (base, props) = match name.split_once('[') {
        Some((base, rest)) => (base, rest.trim_end_matches(']')),
        None => (name, ""),
    };
    let s = match base.split_once(':') {
        Some(("minecraft", short)) if !short.contains(':') => short,
        Some((_, short)) => {
            // Foreign (or malformed) namespace: no vanilla
            // definition applies, only the full-cube shape fact.
            return !short.is_empty() && !partial_shape;
        }
        None => base,
    };
    if s.is_empty() {
        // No block name is not a full cube.
        return false;
    }
    // A slab's embedded type is its shape fact by name: a
    // double slab is a full cube however the caller's table
    // shrinks the slab family, a top/bottom slab never is.
    // Bedrock's numeric stone-slab registrations
    // (`stone_slab2`..`4` and their `double_` forms) end in a
    // digit, so the `_slab` suffix alone misses them and their
    // embedded type never decided either way.
    if s == "slab"
        || s.ends_with("_slab")
        || matches!(
            s,
            "stone_slab2" | "stone_slab3" | "stone_slab4"
                | "double_stone_slab2" | "double_stone_slab3"
                | "double_stone_slab4"
        )
    {
        // One pass over the props: `type=double` wins over a
        // top/bottom entry wherever each appears, so it returns
        // at once and top/bottom only decides after the scan.
        let mut single = false;
        for prop in props.split(',') {
            match prop.trim() {
                "type=double" => return true,
                "type=top" | "type=bottom" => single = true,
                _ => {}
            }
        }
        if single {
            return false;
        }
    }
    // Soul sand, farmland, dirt/grass path and mud are only
    // lowered (14-15/16 high), so the caller's shape fact reads
    // partial, but vanilla suffocates with them like full cubes;
    // without this arm the partial-shape gate below exempted
    // them entirely. Exact names only: packed mud and mud
    // bricks are ordinary full cubes decided by shape.
    if matches!(
        s,
        "slime_block" | "slime" | "sea_lantern" | "jack_o_lantern"
            | "soul_sand" | "farmland" | "dirt_path" | "grass_path" | "mud"
    )
        || s == "double_slab"
        || s.ends_with("_double_slab")
        // Bedrock also registers double slabs with `double_`
        // leading or mid-name (`double_wooden_slab`,
        // `double_cut_copper_slab`,
        // `waxed_exposed_double_cut_copper_slab`): full cubes
        // the `_double_slab` suffix alone misses, so a shape
        // table shrinking the slab family exempted them.
        || (s.ends_with("_slab")
            && (s.starts_with("double_") || s.contains("_double_")))
        // The numeric double stone slabs likewise end in a
        // digit, not `_slab`: full cubes a shrinking slab
        // family must not exempt.
        || matches!(
            s,
            "double_stone_slab2" | "double_stone_slab3"
                | "double_stone_slab4"
        )
    {
        return true;
    }
    // Piston head/arm and moving-block cells are partial
    // shapes vanilla never suffocates with, however solid a
    // caller's shape table reads them (the live table has no
    // arm for them, so they arrived as full cubes).
    if matches!(
        s,
        "piston_head" | "sticky_piston_head" | "moving_piston"
            | "moving_block" | "piston_arm_collision"
            | "sticky_piston_arm_collision"
    ) {
        return false;
    }
    // NotExtendedPiston is a constant definition in the registry
    // form (`Rule::Constant(!extended)`), so the shape fact must
    // not gate it: an unextended base suffocates even if a
    // caller's table reads the piston family as partial, and
    // answering the same for either shape fact lets callers skip
    // resolving the dynamic shape entirely.
    if matches!(s, "piston" | "sticky_piston") {
        return !props
            .split(',')
            .any(|prop| prop.trim() == "extended=true");
    }
    // Every remaining arm is a Never definition or the
    // full-cube test, all false for a partial shape, so answer
    // here instead of scanning those name lists for every
    // partial block (air, stairs, slabs, ...). The constant
    // definitions above (slab state, Always, NotExtendedPiston)
    // already had their say.
    if partial_shape {
        return false;
    }
    if matches!(
        s,
        "air" | "cave_air" | "void_air" | "water" | "flowing_water"
            | "lava" | "flowing_lava" | "fire" | "soul_fire"
            | "bubble_column" | "powder_snow" | "cobweb" | "scaffolding"
            | "honey_block" | "glass" | "tinted_glass" | "ice"
            | "frosted_ice" | "barrier" | "light_block" | "bed"
            // Chests are inset partial shapes; a barrel is a
            // full cube with no Never definition, so it falls
            // through to TaggedFullCollision below.
            | "chest" | "trapped_chest" | "ender_chest"
            // Full-cube shape but non-opaque: the beacon's glass
            // shell and the spawners' open cages never suffocate,
            // however full the caller's shape fact reads them.
            | "beacon" | "mob_spawner" | "spawner"
            | "trial_spawner" | "ominous_trial_spawner"
            | "cake" | "cactus" | "sweet_berry_bush" | "wither_rose"
            // Hanging lanterns only; sea/jack-o'-lantern are the
            // full cubes handled above.
            | "lantern" | "soul_lantern"
    ) {
        return false;
    }
    // Copper grates are perforated full cubes (water flows
    // through them): non-opaque, so they never suffocate even
    // though their shape fact is a full cube. Every oxidation
    // and waxed variant ends in `_grate`.
    if s.ends_with("_grate") {
        return false;
    }
    // The final name segment decides the partial families:
    // every `_stairs`/`_fence`/... suffix family, the bare
    // Bedrock registrations with no prefix to catch (`fence`,
    // `trapdoor`, `carpet`, `rail`, `leaves`, `leaves2`,
    // `chain`), and multi-segment families by their last
    // segment (`fence_gate`, `pressure_plate`, `candle_cake`,
    // `coral_fan`). Segment equality, not substring, so the
    // full-cube `chain_command_block` (segment `block`) still
    // suffocates. Buttons, pressure plates, candles, saplings,
    // anvils, cauldrons, skulls/heads, coral, vines, rods,
    // sensors and the other partial fixtures below never
    // suffocate however full the caller's shape fact reads
    // them, exactly like stairs and fences; the old suffix
    // list missed them, so a full shape fact condemned them.
    // Exact names only where the segment would overreach: `enchanting_table`
    // (not the full-cube crafting table) and the partial
    // roots (not full-cube `muddy_mangrove_roots`).
    let last = s.rsplit('_').next().unwrap_or(s);
    !matches!(
        last,
        "stairs" | "fence" | "gate" | "wall" | "door" | "trapdoor" | "pane"
            | "leaves" | "leaves2" | "glass" | "bed" | "sign" | "banner"
            | "carpet" | "rail" | "torch" | "torchflower" | "bars" | "chain"
            | "button" | "plate" | "candle" | "cake" | "sapling" | "anvil"
            | "cauldron" | "skull" | "head" | "coral" | "fan" | "vines"
            | "vine" | "bud" | "rod" | "detector" | "egg" | "mushroom"
            | "fungus" | "sensor" | "shrieker" | "vein" | "lichen"
            | "blossom" | "azalea" | "bush" | "dripleaf" | "fern" | "grass"
            | "tulip" | "petals" | "pickle" | "seagrass" | "cluster"
            | "dripstone" | "pot" | "stand" | "repeater" | "comparator"
            | "plant" | "rose" | "snow" | "hook" | "ladder" | "bell"
            | "conduit" | "hopper" | "composter" | "lectern" | "grindstone"
            | "stonecutter" | "kelp" | "lever" | "tripwire"
    ) && !matches!(
        s,
        "enchanting_table" | "mangrove_roots" | "hanging_roots"
    ) && !s.starts_with("potted_")
}

#[cfg(test)]
mod bedrock_tests {
    use super::bedrock_is_suffocating;

    #[test]
    fn bedrock_definitions_classify_by_name_and_shape() {
        // Always, even when the shape table shrinks them.
        for name in [
            "minecraft:slime_block",
            "minecraft:sea_lantern",
            "minecraft:jack_o_lantern",
            "minecraft:oak_double_slab",
            // Bedrock's leading/mid-name double-slab forms.
            "minecraft:double_wooden_slab",
            "minecraft:double_cut_copper_slab",
            "minecraft:waxed_exposed_double_cut_copper_slab",
            // Lowered but suffocating: partial height is not
            // an exemption for these.
            "minecraft:soul_sand",
            "minecraft:farmland",
            "minecraft:dirt_path",
            "minecraft:grass_path",
            "minecraft:mud",
        ] {
            assert!(bedrock_is_suffocating(name, true), "{name}");
        }
        // Exact names only: other mud-family blocks stay
        // shape-decided.
        assert!(!bedrock_is_suffocating("minecraft:packed_mud", true));
        assert!(bedrock_is_suffocating("minecraft:packed_mud", false));
        // Never, and no name at all.
        for name in [
            "",
            "minecraft:",
            "minecraft:air",
            "minecraft:flowing_water",
            "minecraft:glass",
            "minecraft:lantern",
            "minecraft:soul_lantern",
            "minecraft:chest",
            // Full-cube but non-opaque: never suffocate.
            "minecraft:beacon",
            "minecraft:mob_spawner",
            "minecraft:spawner",
            "minecraft:trial_spawner",
            "minecraft:ominous_trial_spawner",
            "minecraft:copper_grate",
            "minecraft:waxed_oxidized_copper_grate",
        ] {
            assert!(!bedrock_is_suffocating(name, false), "{name}");
        }
        // TaggedFullCollision: full cube suffocates, partial
        // shape or partial family does not. A double slab by
        // embedded state reaches here as a full cube.
        assert!(bedrock_is_suffocating("minecraft:stone", false));
        // A barrel is a full cube (unlike the inset chests
        // above): it suffocates exactly when its shape is full.
        assert!(bedrock_is_suffocating("minecraft:barrel", false));
        assert!(!bedrock_is_suffocating("minecraft:barrel", true));
        assert!(bedrock_is_suffocating("stone", false));
        assert!(bedrock_is_suffocating(
            "minecraft:oak_slab[type=double]",
            false
        ));
        // Embedded slab type overrides a shrinking shape table
        // both ways; piston head/arm/moving cells never do.
        assert!(bedrock_is_suffocating(
            "minecraft:oak_slab[type=double]",
            true
        ));
        assert!(!bedrock_is_suffocating(
            "minecraft:oak_slab[type=bottom]",
            false
        ));
        assert!(!bedrock_is_suffocating(
            "minecraft:oak_slab[type=top]",
            false
        ));
        for name in [
            "minecraft:piston_head",
            "minecraft:sticky_piston_head",
            "minecraft:moving_piston",
            "minecraft:moving_block",
            "minecraft:piston_arm_collision",
            "minecraft:sticky_piston_arm_collision",
        ] {
            assert!(!bedrock_is_suffocating(name, false), "{name}");
        }
        // An opening shulker lid is a partial shape.
        assert!(!bedrock_is_suffocating(
            "minecraft:shulker_box",
            true
        ));
        assert!(!bedrock_is_suffocating("minecraft:anvil", true));
        assert!(!bedrock_is_suffocating("minecraft:oak_slab", true));
        assert!(!bedrock_is_suffocating("minecraft:oak_stairs", false));
        assert!(!bedrock_is_suffocating("minecraft:oak_leaves", false));
        assert!(!bedrock_is_suffocating("minecraft:iron_bars", false));
        // NotExtendedPiston / ClosedShulker.
        assert!(bedrock_is_suffocating("minecraft:piston", false));
        assert!(bedrock_is_suffocating(
            "minecraft:piston[extended=false]",
            false
        ));
        assert!(!bedrock_is_suffocating(
            "minecraft:sticky_piston[extended=true,facing=north]",
            false
        ));
        // NotExtendedPiston is constant: the shape fact cannot
        // exempt an unextended base (nor condemn an extended one).
        assert!(bedrock_is_suffocating("minecraft:piston", true));
        assert!(bedrock_is_suffocating(
            "minecraft:sticky_piston[extended=false]",
            true
        ));
        assert!(!bedrock_is_suffocating(
            "minecraft:piston[extended=true]",
            true
        ));
        assert!(bedrock_is_suffocating("minecraft:shulker_box", false));
        assert!(bedrock_is_suffocating(
            "minecraft:red_shulker_box",
            false
        ));
        // Foreign namespaces share no vanilla definition: the
        // shape fact alone decides, whatever the short name.
        assert!(bedrock_is_suffocating("custom:glass", false));
        assert!(bedrock_is_suffocating("custom:oak_stairs", false));
        assert!(!bedrock_is_suffocating("custom:slime", true));
        assert!(!bedrock_is_suffocating(
            "custom:oak_double_slab",
            true
        ));
        assert!(!bedrock_is_suffocating(
            "custom:double_cut_copper_slab",
            true
        ));
        // The single copper slab stays shape-dependent.
        assert!(!bedrock_is_suffocating(
            "minecraft:cut_copper_slab",
            true
        ));
        // The non-opaque full cubes are vanilla definitions
        // too: a foreign namesake stays shape-decided.
        assert!(bedrock_is_suffocating("custom:beacon", false));
        assert!(bedrock_is_suffocating("custom:copper_grate", false));
        assert!(!bedrock_is_suffocating("custom:", false));
        assert!(!bedrock_is_suffocating("a:b:glass", true));
    }

    #[test]
    fn chain_command_block_is_not_the_chain_family() {
        // A chain command block is a full cube: it suffocates
        // exactly when its shape is full, unlike a chain.
        assert!(bedrock_is_suffocating(
            "minecraft:chain_command_block",
            false
        ));
        assert!(!bedrock_is_suffocating(
            "minecraft:chain_command_block",
            true
        ));
        assert!(!bedrock_is_suffocating("minecraft:chain", false));
        assert!(!bedrock_is_suffocating(
            "minecraft:iron_chain",
            false
        ));
    }

    #[test]
    fn bedrock_bare_family_names_never_suffocate() {
        // Bedrock's bare family registrations have no prefix
        // for the suffix tests to catch, so they must be
        // exempted by exact name like their prefixed variants,
        // even when the shape fact reads a full cube.
        for name in [
            "minecraft:fence",
            "minecraft:fence_gate",
            "minecraft:trapdoor",
            "minecraft:carpet",
            "minecraft:rail",
            "minecraft:leaves",
            "minecraft:leaves2",
            // Prefixed variants stay exempt too.
            "minecraft:spruce_fence",
            "minecraft:iron_trapdoor",
            "minecraft:powered_rail",
            "minecraft:oak_leaves",
        ] {
            assert!(!bedrock_is_suffocating(name, false), "{name}");
        }
        // The exemption is by vanilla definition only: a full
        // cube still suffocates, and a foreign namesake stays
        // shape-decided.
        assert!(bedrock_is_suffocating("minecraft:stone", false));
        assert!(bedrock_is_suffocating("custom:fence", false));
        assert!(!bedrock_is_suffocating("custom:fence", true));
    }

    #[test]
    fn partial_shape_answers_after_constant_definitions() {
        // The constant definitions still win over a partial
        // shape fact...
        assert!(bedrock_is_suffocating("minecraft:slime_block", true));
        assert!(bedrock_is_suffocating(
            "minecraft:piston[extended=false]",
            true
        ));
        assert!(bedrock_is_suffocating(
            "minecraft:oak_slab[type=double]",
            true
        ));
        // ...and everything else is false for a partial shape,
        // Never family and full-cube candidates alike.
        for name in [
            "minecraft:air",
            "minecraft:chest",
            "minecraft:beacon",
            "minecraft:copper_grate",
            "minecraft:piston_head",
            "minecraft:stone",
            "minecraft:oak_stairs",
            "minecraft:shulker_box",
        ] {
            assert!(!bedrock_is_suffocating(name, true), "{name}");
        }
        // Slab prop precedence in the single scan: a double
        // entry wins over top/bottom in either order, and a
        // lone single entry still exempts a full shape fact.
        assert!(bedrock_is_suffocating(
            "minecraft:oak_slab[type=top,type=double]",
            true
        ));
        assert!(bedrock_is_suffocating(
            "minecraft:oak_slab[type=double,type=bottom]",
            true
        ));
        assert!(!bedrock_is_suffocating(
            "minecraft:oak_slab[facing=north,type=bottom]",
            false
        ));
    }

    #[test]
    fn bedrock_numeric_stone_slabs_classify_like_slabs() {
        // The numeric registrations end in a digit, not
        // `_slab`, but they are the same slab family: the
        // double forms are full cubes however the shape table
        // shrinks the family...
        for name in [
            "minecraft:double_stone_slab2",
            "minecraft:double_stone_slab3",
            "minecraft:double_stone_slab4",
        ] {
            assert!(bedrock_is_suffocating(name, true), "{name}");
            assert!(bedrock_is_suffocating(name, false), "{name}");
        }
        // ...and an embedded type decides for the single
        // forms both ways, like any other slab.
        assert!(bedrock_is_suffocating(
            "minecraft:stone_slab2[type=double]",
            true
        ));
        assert!(!bedrock_is_suffocating(
            "minecraft:stone_slab3[type=bottom]",
            false
        ));
        assert!(!bedrock_is_suffocating(
            "minecraft:stone_slab4[type=top]",
            false
        ));
        // Exact registrations only, and vanilla definitions
        // only: an unregistered numeric namesake and a foreign
        // one stay shape-decided.
        assert!(!bedrock_is_suffocating(
            "minecraft:double_stone_slab5",
            true
        ));
        assert!(!bedrock_is_suffocating(
            "custom:double_stone_slab2",
            true
        ));
        assert!(bedrock_is_suffocating(
            "custom:double_stone_slab2",
            false
        ));
    }

    #[test]
    fn bedrock_partial_fixture_families_never_suffocate() {
        // Partial fixtures the old suffix list missed: a full
        // shape fact must not condemn them, like stairs/fences.
        for name in [
            "minecraft:stone_button",
            "minecraft:oak_button",
            "minecraft:stone_pressure_plate",
            "minecraft:heavy_weighted_pressure_plate",
            "minecraft:candle",
            "minecraft:white_candle",
            "minecraft:white_candle_cake",
            "minecraft:oak_sapling",
            "minecraft:anvil",
            "minecraft:chipped_anvil",
            "minecraft:cauldron",
            "minecraft:lava_cauldron",
            "minecraft:skeleton_skull",
            "minecraft:zombie_head",
            "minecraft:dragon_head",
            "minecraft:brain_coral",
            "minecraft:brain_coral_fan",
            "minecraft:twisting_vines",
            "minecraft:vine",
            "minecraft:large_amethyst_bud",
            "minecraft:amethyst_cluster",
            "minecraft:end_rod",
            "minecraft:lightning_rod",
            "minecraft:daylight_detector",
            "minecraft:dragon_egg",
            "minecraft:turtle_egg",
            "minecraft:brown_mushroom",
            "minecraft:crimson_fungus",
            "minecraft:sculk_sensor",
            "minecraft:calibrated_sculk_sensor",
            "minecraft:sculk_shrieker",
            "minecraft:sculk_vein",
            "minecraft:glow_lichen",
            "minecraft:spore_blossom",
            "minecraft:azalea",
            "minecraft:flowering_azalea",
            "minecraft:dead_bush",
            "minecraft:big_dripleaf",
            "minecraft:fern",
            "minecraft:short_grass",
            "minecraft:red_tulip",
            "minecraft:pink_petals",
            "minecraft:sea_pickle",
            "minecraft:seagrass",
            "minecraft:pointed_dripstone",
            "minecraft:flower_pot",
            "minecraft:potted_poppy",
            "minecraft:brewing_stand",
            "minecraft:repeater",
            "minecraft:comparator",
            "minecraft:kelp_plant",
            "minecraft:wither_rose",
            "minecraft:snow",
            "minecraft:tripwire_hook",
            "minecraft:tripwire",
            "minecraft:ladder",
            "minecraft:bell",
            "minecraft:conduit",
            "minecraft:hopper",
            "minecraft:composter",
            "minecraft:lectern",
            "minecraft:grindstone",
            "minecraft:stonecutter",
            "minecraft:kelp",
            "minecraft:lever",
            "minecraft:enchanting_table",
            "minecraft:mangrove_roots",
            "minecraft:hanging_roots",
            "minecraft:torchflower",
        ] {
            assert!(!bedrock_is_suffocating(name, false), "{name}");
        }
        // Segment equality must not overreach into full cubes
        // sharing a segment or a stem with a partial family.
        for name in [
            "minecraft:muddy_mangrove_roots",
            "minecraft:dripstone_block",
            "minecraft:brown_mushroom_block",
            "minecraft:mushroom_stem",
            "minecraft:brain_coral_block",
            "minecraft:crafting_table",
            "minecraft:sculk_catalyst",
            "minecraft:snow_block",
            "minecraft:packed_ice",
            "minecraft:blue_ice",
            "minecraft:grass_block",
            "minecraft:amethyst_block",
            "minecraft:budding_amethyst",
        ] {
            assert!(bedrock_is_suffocating(name, false), "{name}");
            assert!(!bedrock_is_suffocating(name, true), "{name}");
        }
        // Foreign namesakes stay shape-decided.
        assert!(bedrock_is_suffocating("custom:stone_button", false));
        assert!(!bedrock_is_suffocating("custom:stone_button", true));
    }
}
