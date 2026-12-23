//! Gravity blocks: `FallingBlock.tick`, `FallingBlockEntity.fall` and the
//! landing branch of `FallingBlockEntity.tick`. The falling entity itself
//! (motion, collision, entity damage) is simulated by the caller.
use super::{Behaviours, LevelAccess, LevelEvent, Sim, Ticks, classes::Class, update::below};
use crate::registry::BlockStateId;
use horizon_core::{geometry::Direction, position::BlockPos};

/// Outcome of [`Behaviours::falling_block_landed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    /// The block was placed at the position (concrete powder may have
    /// solidified); discard the entity.
    Placed(BlockStateId),
    /// The block could not be placed: discard the entity and, if the entity
    /// drops items, run `Fallable.onBrokenAfterFall` (the anvil's level event
    /// 1029) and spawn the block's item from the entity's position (vanilla
    /// `spawnAtLocation`).
    Broken,
    /// The landing position holds a moving piston: keep falling.
    Continue,
}

impl<L: LevelAccess + ?Sized> Sim<'_, L> {
    /// `FallingBlockEntity.fall`.
    pub(crate) fn falling_block_fall(
        &mut self,
        pos: BlockPos,
        state: BlockStateId,
        hurt_per_distance: Option<f32>,
    ) {
        let b = self.b;
        let carried = b
            .table
            .with_bool(state, b.props.waterlogged, false)
            .unwrap_or(state);
        let legacy = b.legacy_block(b.fluid(state));
        self.set_block_and_update(pos, legacy);
        self.emit(LevelEvent::FallingBlock {
            pos,
            state: carried,
            hurt_per_distance,
        });
    }
    /// `FallingBlock.tick` (and `SpeleothemBlock`'s falling stalactites).
    pub(crate) fn falling_block_tick(&mut self, pos: BlockPos, state: BlockStateId) {
        if self.is_free(self.below_state(pos)) && pos.y >= self.level.min_y() {
            self.falling_block_fall(pos, state, None);
        }
    }
    /// `SpeleothemBlock.spawnFallingStalactite`.
    pub(crate) fn spawn_falling_stalactite(&mut self, pos: BlockPos, state: BlockStateId) {
        let b = self.b;
        let p = b.props;
        let is_stalactite = |s: BlockStateId| {
            b.tag("minecraft:speleothems")
                .is_some_and(|tag| b.in_set(s, tag))
                && b.table.dir(s, p.vertical_direction) == Some(Direction::Down)
        };
        let mut fall_pos = pos;
        let mut fall_state = state;
        while is_stalactite(fall_state) {
            let thickness = b.table.text(fall_state, p.thickness);
            let tip = thickness == "tip" || thickness == "tip_merge";
            let damage = tip.then_some((1 + pos.y - fall_pos.y).max(6) as f32);
            self.falling_block_fall(fall_pos, fall_state, damage);
            if tip {
                break;
            }
            fall_pos = below(fall_pos);
            fall_state = self.state(fall_pos);
        }
    }
}

impl Behaviours {
    /// The landing branch of `FallingBlockEntity.tick`, called by the caller's
    /// falling-block entity once it is on the ground (or stuck in water as
    /// concrete powder). `state` is the carried block state; `silent` is the
    /// entity's `Entity.isSilent`, which mutes `AnvilBlock.onLand`.
    pub fn falling_block_landed<L: LevelAccess + ?Sized>(
        &self,
        level: &mut L,
        ticks: &mut Ticks,
        pos: BlockPos,
        state: BlockStateId,
        stuck_in_water: bool,
        silent: bool,
    ) -> Landing {
        let mut sim = self.sim(level, ticks);
        let current = sim.state(pos);
        if self.is_block(current, self.named.moving_piston) {
            return Landing::Continue;
        }
        let concrete = self.instance_of(state, Class::ConcretePowder);
        // DirectionalPlaceContext(level, pos, DOWN, ItemStack.EMPTY, UP).
        let ctx = super::place::PlacementContext {
            pos,
            hit_pos: pos,
            face: Direction::Up,
            hit: horizon_core::geometry::Vec3::new(
                f64::from(pos.x) + 0.5,
                f64::from(pos.y),
                f64::from(pos.z) + 0.5,
            ),
            inside: false,
            yaw: 0.0,
            pitch: 90.0,
            sneaking: false,
            item: String::new(),
            replace_clicked: true,
        };
        let may_replace = sim.can_be_replaced(current, &ctx);
        let would_continue = sim.is_free(sim.below_state(pos)) && (!concrete || !stuck_in_water);
        let would_survive = sim.can_survive(state, pos) && !would_continue;
        if !(may_replace && would_survive) {
            return Landing::Broken;
        }
        let mut placed = state;
        if self.table.has(placed, self.props.waterlogged)
            && self.is_water_fluid(sim.fluid_at(pos).kind())
        {
            placed = self.table.set_bool(placed, self.props.waterlogged, true);
        }
        if !sim.set_block_and_update(pos, placed) {
            return Landing::Broken;
        }
        // Fallable.onLand
        if concrete {
            if (self.is_water_fluid(self.fluid(current).kind()) || sim.concrete_touches_liquid(pos))
                && let Some(solid) = self.data(state).link
            {
                sim.set_block_and_update(pos, self.default_of(solid));
            }
        } else if self.instance_of(state, Class::Anvil) && !silent {
            // AnvilBlock.onLand: no sound from a silent entity.
            sim.level_event(1031, pos, 0);
        }
        Landing::Placed(sim.state(pos))
    }
}

/// Bedrock plain-name boundary for the copied gravity-block rules above.
/// The live Bedrock server stores canonical block names rather than registry
/// state ids at its block-tick boundary, so classification and the scheduled
/// delay live here instead of being duplicated by that caller. A foreign
/// namespace is never guessed to be vanilla.
fn bedrock_short_name(name: &str) -> Option<&str> {
    // Live Bedrock cells may carry an embedded state suffix
    // (`minecraft:anvil[damage=...]`); identity is the name before it.
    let name = name.split('[').next().unwrap_or(name);
    match name.split_once(':') {
        Some(("minecraft", short)) => Some(short),
        Some(_) => None,
        None => Some(name),
    }
}

/// Scheduled delay for a Bedrock gravity block, or `None` when the block is
/// not a `FallingBlock`. Vanilla uses two ticks, except the dragon egg's
/// five. Suspicious sand/gravel are falling blocks through `BrushableBlock`,
/// and Bedrock (unlike Java) top snow (`snow_layer`) is gravity-affected:
/// it falls when its support is removed.
pub fn bedrock_gravity_delay(name: &str) -> Option<u64> {
    let short = bedrock_short_name(name)?;
    match short {
        "dragon_egg" => Some(5),
        "sand" | "red_sand" | "gravel" | "suspicious_sand" | "suspicious_gravel" | "anvil"
        | "chipped_anvil" | "damaged_anvil" | "pointed_dripstone" | "snow_layer" => Some(2),
        // Exact vanilla colours, not a suffix guess: an invented or addon
        // `foo_concrete_powder` (the caller passes namespace-stripped short
        // names) is not a FallingBlock.
        "white_concrete_powder" | "orange_concrete_powder" | "magenta_concrete_powder"
        | "light_blue_concrete_powder" | "yellow_concrete_powder" | "lime_concrete_powder"
        | "pink_concrete_powder" | "gray_concrete_powder" | "light_gray_concrete_powder"
        | "cyan_concrete_powder" | "purple_concrete_powder" | "blue_concrete_powder"
        | "brown_concrete_powder" | "green_concrete_powder" | "red_concrete_powder"
        | "black_concrete_powder" => Some(2),
        _ => None,
    }
}

/// Bedrock form of `FallingBlock.isFree` for the cell below. The caller
/// supplies its existing replaceable/fluid verdicts; this owner adds the
/// air/fire arm and Bedrock's no-collision block spellings that the live
/// replaceable table does not enumerate.
pub fn bedrock_is_free_below(name: &str, replaceable: bool, liquid: bool) -> bool {
    if replaceable || liquid {
        return true;
    }
    let Some(short) = bedrock_short_name(name) else {
        return false;
    };
    // Exact vanilla membership, not suffix guessing (an invented/addon
    // `foo_button` must not let sand fall through it), and including the
    // Bedrock registry's coloured torches, which no `_torch` suffix
    // matched (`colored_torch_blue` etc.).
    matches!(
        short,
        "air" | "cave_air" | "void_air" | "fire" | "soul_fire" | "redstone_wire"
            | "tripwire" | "trip_wire" | "rail" | "golden_rail" | "detector_rail"
            | "activator_rail"
            // Torches (floor and wall forms).
            | "torch" | "wall_torch" | "redstone_torch" | "redstone_wall_torch"
            | "unlit_redstone_torch" | "soul_torch" | "soul_wall_torch"
            | "underwater_torch" | "colored_torch_blue" | "colored_torch_green"
            | "colored_torch_purple" | "colored_torch_red"
            // Buttons.
            | "acacia_button" | "bamboo_button" | "birch_button" | "cherry_button"
            | "crimson_button" | "dark_oak_button" | "jungle_button" | "mangrove_button"
            | "pale_oak_button" | "polished_blackstone_button" | "spruce_button"
            | "stone_button" | "warped_button" | "wooden_button"
            // Pressure plates.
            | "acacia_pressure_plate" | "bamboo_pressure_plate" | "birch_pressure_plate"
            | "cherry_pressure_plate" | "crimson_pressure_plate" | "dark_oak_pressure_plate"
            | "heavy_weighted_pressure_plate" | "jungle_pressure_plate"
            | "light_weighted_pressure_plate" | "mangrove_pressure_plate"
            | "pale_oak_pressure_plate" | "polished_blackstone_pressure_plate"
            | "spruce_pressure_plate" | "stone_pressure_plate" | "warped_pressure_plate"
            | "wooden_pressure_plate"
    )
}

/// Whether the scheduled Bedrock gravity tick should turn this block into a
/// falling-block entity: the same gate as [`Sim::falling_block_tick`].
pub fn bedrock_should_fall(
    name: &str,
    below_name: &str,
    below_replaceable: bool,
    below_liquid: bool,
    y: i32,
    min_y: i32,
) -> bool {
    bedrock_gravity_delay(name).is_some()
        && y >= min_y
        && bedrock_is_free_below(below_name, below_replaceable, below_liquid)
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn gravity_classification_and_delay() {
        assert_eq!(bedrock_gravity_delay("minecraft:sand"), Some(2));
        assert_eq!(bedrock_gravity_delay("white_concrete_powder"), Some(2));
        assert_eq!(bedrock_gravity_delay("suspicious_gravel"), Some(2));
        assert_eq!(bedrock_gravity_delay("dragon_egg"), Some(5));
        assert_eq!(bedrock_gravity_delay("stone"), None);
        assert_eq!(bedrock_gravity_delay("custom:sand"), None);
        // Exact membership, not suffix guessing; state suffixes are not
        // part of the identity.
        assert_eq!(bedrock_gravity_delay("foo_concrete_powder"), None);
        assert_eq!(bedrock_gravity_delay("black_concrete_powder"), Some(2));
        assert_eq!(
            bedrock_gravity_delay("minecraft:anvil[damage=very_damaged]"),
            Some(2)
        );
        assert_eq!(
            bedrock_gravity_delay("minecraft:pointed_dripstone[hanging=1]"),
            Some(2)
        );
        // Bedrock-only gravity block: top snow falls when unsupported.
        assert_eq!(bedrock_gravity_delay("minecraft:snow_layer"), Some(2));
        assert_eq!(
            bedrock_gravity_delay("minecraft:snow_layer[height=3]"),
            Some(2)
        );
        assert_eq!(bedrock_gravity_delay("custom:snow_layer"), None);
    }

    #[test]
    fn free_below_membership_is_exact() {
        assert!(bedrock_is_free_below("colored_torch_blue", false, false));
        assert!(bedrock_is_free_below(
            "minecraft:wooden_button[button_pressed_bit=0]",
            false,
            false
        ));
        assert!(bedrock_is_free_below("stone_pressure_plate", false, false));
        assert!(!bedrock_is_free_below("foo_button", false, false));
        assert!(!bedrock_is_free_below("foo_torch", false, false));
        assert!(!bedrock_is_free_below(
            "foo_pressure_plate",
            false,
            false
        ));
        assert!(!bedrock_is_free_below("custom:torch", false, false));
    }

    #[test]
    fn free_below_and_min_y_gate() {
        assert!(bedrock_should_fall("sand", "air", false, false, 64, -64));
        assert!(bedrock_should_fall(
            "gravel",
            "minecraft:torch",
            false,
            false,
            64,
            -64
        ));
        assert!(bedrock_should_fall(
            "anvil",
            "stone",
            false,
            true,
            64,
            -64
        ));
        assert!(!bedrock_should_fall(
            "sand", "stone", false, false, 64, -64
        ));
        assert!(!bedrock_should_fall("sand", "air", false, false, -65, -64));
        assert!(!bedrock_should_fall(
            "custom:sand",
            "air",
            false,
            false,
            64,
            -64
        ));
        // Unsupported Bedrock top snow falls; supported snow stays.
        assert!(bedrock_should_fall(
            "snow_layer",
            "air",
            false,
            false,
            64,
            -64
        ));
        assert!(!bedrock_should_fall(
            "snow_layer",
            "stone",
            false,
            false,
            64,
            -64
        ));
    }
}
