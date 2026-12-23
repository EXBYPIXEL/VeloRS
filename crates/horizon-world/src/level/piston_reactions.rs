//! Resolved state-only reactions; properties remain intact for subsequent reloads.
use super::{Behaviours, PushReaction};
use crate::registry::BlockStateId;
use std::sync::atomic::{AtomicU8, Ordering};

// Resources are shared by the server and replay threads. Reload updates only this
// scalar; each answer must be the same pure function of state on both sides.
#[derive(Debug)]
pub(crate) struct CachedReaction(AtomicU8);
impl Clone for CachedReaction {
    fn clone(&self) -> Self {
        Self(AtomicU8::new(self.0.load(Ordering::Relaxed)))
    }
}
impl CachedReaction {
    pub(crate) fn new(value: PushReaction) -> Self {
        Self(AtomicU8::new(value as u8))
    }
    fn get(&self) -> PushReaction {
        match self.0.load(Ordering::Relaxed) {
            0 => PushReaction::PushPull,
            1 => PushReaction::Push,
            2 => PushReaction::Popped,
            3 => PushReaction::Immoveable,
            4 => PushReaction::IgnoreEntity,
            _ => unreachable!("only closed engine reactions are stored"),
        }
    }
}
impl Behaviours {
    /// Refresh after part installation on load and reload. None restores properties.
    pub fn resolve_piston_reactions(
        &self,
        mut answer: impl FnMut(BlockStateId) -> Option<PushReaction>,
    ) {
        for (index, facts) in self.facts.iter().enumerate() {
            let value = answer(BlockStateId(index as u32)).unwrap_or(facts.push);
            facts.resolved_push.0.store(value as u8, Ordering::Relaxed);
        }
    }
    /// One cached read for server simulation and client replay.
    pub fn piston_reaction(&self, state: BlockStateId) -> PushReaction {
        self.facts(state).resolved_push.get()
    }
}

/// Bedrock harmonization: the plain-name form of the reaction
/// above. The live Bedrock server stores blocks by name, not by
/// registry state id, and has no behaviour bundle to resolve
/// against, so its piston table lives here as the single owner
/// instead of beside the redstone engine. Bedrock divergences
/// from Java are kept: block-entity blocks Java cannot push
/// (chest, furnace, hopper, dispenser, crafter, daylight
/// detector, lectern, beehive...) CAN be pushed in Bedrock and
/// are deliberately absent from the immovable set, shulker
/// boxes break instead of being immovable, candles are
/// pushable, and glazed terracotta is `Push` (pushed, never
/// pulled by a sticky piston). Bare and `minecraft:` names
/// resolve; a foreign namespace is not guessed vanilla.
pub fn bedrock_piston_reaction(name: &str) -> PushReaction {
    // Live cells may carry an embedded state
    // (`minecraft:bed[color=red]`); the reaction is a
    // property of the block, not of that spelling.
    let name = name.split('[').next().unwrap_or(name);
    let short = match name.split_once(':') {
        Some(("minecraft", rest)) => rest,
        Some(_) => return PushReaction::PushPull,
        None => name,
    };
    if bedrock_immovable(short) {
        PushReaction::Immoveable
    } else if bedrock_breakable(short) {
        PushReaction::Popped
    } else if short == "glazed_terracotta"
        || short.ends_with("_glazed_terracotta")
    {
        PushReaction::Push
    } else {
        PushReaction::PushPull
    }
}

/// Blocks a piston cannot move (Bedrock piston table).
fn bedrock_immovable(short: &str) -> bool {
    // Canonical Bedrock spellings the live registry
    // actually stores: the nether portal is `portal`
    // (not Java `nether_portal`) and light blocks are
    // `light_block_0..=15` (level in the name).
    if short.strip_prefix("light_block_").is_some_and(|level| {
        level.parse::<u8>().is_ok_and(|level| level <= 15)
    }) {
        return true;
    }
    matches!(short, "bedrock" | "invisible_bedrock" | "obsidian"
        | "crying_obsidian"
        | "reinforced_deepslate" | "end_portal_frame" | "end_portal"
        | "portal" | "nether_portal" | "command_block"
        | "chain_command_block"
        | "repeating_command_block" | "structure_block" | "barrier"
        | "light_block" | "jigsaw" | "spawner" | "mob_spawner"
        | "enchanting_table" | "ender_chest" | "respawn_anchor"
        | "lodestone" | "piston_arm_collision"
        | "sticky_piston_arm_collision" | "moving_block"
        | "end_gateway" | "border_block" | "structure_void"
        | "deny" | "allow" | "beacon" | "grindstone" | "jukebox"
        | "sculk_sensor" | "calibrated_sculk_sensor"
        | "sculk_catalyst" | "sculk_shrieker" | "trial_spawner"
        // A piston cannot shove the dragon egg; the
        // sticky-piston break trick depends on it jamming.
        // The creaking heart is likewise immovable in
        // both editions, like the sculk family above.
        | "vault" | "dragon_egg" | "creaking_heart")
}

/// Blocks destroyed (dropped) instead of pushed.
fn bedrock_breakable(short: &str) -> bool {
    // Canonical Bedrock spellings beside the Java ones:
    // `web`, `reeds`, `trip_wire`, `deadbush`,
    // `waterlily`, `small_dripleaf_block`, `lit_pumpkin`,
    // `frog_spawn`, `frame`/`glow_frame`.
    matches!(short, "torch" | "soul_torch" | "redstone_torch"
        | "unlit_redstone_torch" | "underwater_torch" | "lever"
        | "tripwire" | "trip_wire" | "cobweb" | "web"
        | "flower_pot" | "sugar_cane" | "reeds" | "bamboo" | "cactus"
        | "frame" | "glow_frame" | "azalea" | "flowering_azalea"
        | "cave_vines_body_with_berries"
        | "cave_vines_head_with_berries"
        // Canonical Bedrock name is `melon_block`; bare
        // `melon` is the Java spelling, kept so converted
        // worlds still break instead of riding the piston.
        | "melon" | "melon_block" | "pumpkin"
        | "carved_pumpkin" | "redstone_wire"
        | "snow_layer" | "fire" | "soul_fire" | "jack_o_lantern"
        | "lit_pumpkin" | "dead_bush" | "deadbush" | "fern"
        | "large_fern" | "grass" | "short_grass" | "tall_grass"
        | "lily_pad" | "waterlily" | "ladder"
        | "vine" | "glow_lichen" | "scaffolding" | "sea_pickle"
        | "turtle_egg" | "frogspawn" | "frog_spawn" | "tripwire_hook"
        | "brown_mushroom" | "red_mushroom" | "nether_sprouts"
        | "crimson_roots" | "warped_roots" | "hanging_roots"
        | "small_dripleaf" | "small_dripleaf_block" | "big_dripleaf"
        | "spore_blossom"
        | "sweet_berry_bush" | "cocoa" | "chorus_flower"
        | "chorus_plant" | "cake" | "candle_cake" | "bed"
        | "campfire" | "soul_campfire" | "budding_amethyst"
        | "amethyst_cluster" | "small_amethyst_bud"
        | "medium_amethyst_bud" | "large_amethyst_bud"
        | "decorated_pot" | "pointed_dripstone" | "sculk_vein"
        | "pink_petals" | "cave_vines" | "twisting_vines"
        | "weeping_vines" | "wheat" | "carrots" | "potatoes"
        | "beetroots" | "beetroot" | "nether_wart"
        | "torchflower_crop" | "pitcher_crop" | "melon_stem"
        | "pumpkin_stem"
        // Canonical single-name plants no suffix below
        // matches; candles stay pushable (Bedrock table).
        | "poppy" | "dandelion" | "blue_orchid"
        | "allium" | "azure_bluet" | "oxeye_daisy"
        | "cornflower" | "lily_of_the_valley"
        | "wither_rose" | "lilac" | "rose_bush"
        | "peony" | "torchflower" | "pitcher_plant"
        | "kelp" | "seagrass" | "mangrove_propagule"
        | "sniffer_egg" | "end_rod" | "resin_clump"
        | "pale_hanging_moss")
        || short.starts_with("colored_torch_")
        || short.ends_with("_button")
        || short.ends_with("_pressure_plate")
        || short.ends_with("_sapling") || short.ends_with("_flower")
        || short.ends_with("_carpet")
        || matches!(short, "rail" | "golden_rail" | "detector_rail"
            | "activator_rail")
        || matches!(short, "repeater" | "powered_repeater"
            | "unpowered_repeater")
        || matches!(short, "comparator" | "powered_comparator"
            | "unpowered_comparator")
        || short.ends_with("_door") || short.ends_with("_trapdoor")
        || short == "trapdoor" || short.ends_with("_fence_gate")
        || short == "fence_gate" || short.ends_with("_sign")
        || short.ends_with("_banner")
        || short.ends_with("_candle_cake")
        || short.ends_with("_tulip") || short.contains("coral_fan")
        || short.ends_with("_coral") || short.ends_with("_leaves")
        || short.ends_with("shulker_box")
        || short.ends_with("_head") || short.ends_with("_skull")
        || short.ends_with("_bed")
        || short.ends_with("_eyeblossom")
        || short.ends_with("_fungus")
}

#[cfg(test)]
mod bedrock_tests {
    use super::{bedrock_piston_reaction, PushReaction};

    #[test]
    fn bedrock_table_reactions() {
        // Immovable, bare and namespaced alike.
        for name in ["bedrock", "minecraft:obsidian", "dragon_egg",
            "trial_spawner", "light_block", "moving_block",
            "creaking_heart", "minecraft:creaking_heart"] {
            assert_eq!(bedrock_piston_reaction(name),
                PushReaction::Immoveable, "{name}");
        }
        // Popped: exact names and suffix families.
        for name in ["torch", "minecraft:melon_block", "oak_leaves",
            "red_shulker_box", "rail", "powered_repeater",
            "oak_door", "poppy", "white_bed"] {
            assert_eq!(bedrock_piston_reaction(name),
                PushReaction::Popped, "{name}");
        }
        // Glazed terracotta pushes but is never pulled.
        assert_eq!(bedrock_piston_reaction("white_glazed_terracotta"),
            PushReaction::Push);
        // Bedrock-pushable block-entity blocks and plain blocks.
        for name in ["stone", "crafter", "daylight_detector",
            "chest", "candle", "slime_block", "air"] {
            assert_eq!(bedrock_piston_reaction(name),
                PushReaction::PushPull, "{name}");
        }
        // A foreign namespace is not guessed vanilla.
        assert_eq!(bedrock_piston_reaction("custom:bedrock"),
            PushReaction::PushPull);
    }

    #[test]
    fn canonical_bedrock_spellings_and_states() {
        // Names the live Bedrock registry actually stores.
        for name in ["portal", "minecraft:portal",
            "light_block_0", "light_block_15",
            "invisible_bedrock"] {
            assert_eq!(bedrock_piston_reaction(name),
                PushReaction::Immoveable, "{name}");
        }
        for name in ["web", "reeds", "trip_wire", "deadbush",
            "waterlily", "small_dripleaf_block", "lit_pumpkin",
            "frog_spawn", "frame", "glow_frame",
            "underwater_torch", "colored_torch_red",
            "cave_vines_head_with_berries", "flowering_azalea"] {
            assert_eq!(bedrock_piston_reaction(name),
                PushReaction::Popped, "{name}");
        }
        // Embedded state does not change the reaction.
        assert_eq!(
            bedrock_piston_reaction("minecraft:bed[color=red]"),
            PushReaction::Popped);
        assert_eq!(
            bedrock_piston_reaction(
                "minecraft:white_glazed_terracotta[facing=2]"),
            PushReaction::Push);
        assert_eq!(
            bedrock_piston_reaction("custom:portal[axis=x]"),
            PushReaction::PushPull);
        // Out-of-range light level is not a light block.
        assert_eq!(bedrock_piston_reaction("light_block_16"),
            PushReaction::PushPull);
    }
}
