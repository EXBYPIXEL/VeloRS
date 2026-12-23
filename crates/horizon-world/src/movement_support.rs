//! Support-dependent block positions and Entity movement factors.
use horizon_core::{geometry::Vec3, position::BlockPos};

pub const LEGACY_SUPPORT_OFFSET: f32 = 0.2;
pub const MOVEMENT_SUPPORT_OFFSET: f32 = 0.500001;
pub const ON_SUPPORT_OFFSET: f32 = 1.0e-5;

/// State handles must remain valid for the duration of a query. Tag predicates
/// are separate to preserve native short circuits and reloadable tag membership.
pub trait MovementBlockWorld {
    type Error;
    type State: Copy;
    fn block_state(&mut self, position: BlockPos) -> Result<Self::State, Self::Error>;
    fn is_fence(&mut self, state: Self::State) -> Result<bool, Self::Error>;
    fn is_wall(&mut self, state: Self::State) -> Result<bool, Self::Error>;
    fn is_fence_gate(&mut self, state: Self::State) -> Result<bool, Self::Error>;
    fn is_water(&mut self, state: Self::State) -> Result<bool, Self::Error>;
    fn is_bubble_column(&mut self, state: Self::State) -> Result<bool, Self::Error>;
    fn jump_factor(&mut self, state: Self::State) -> Result<f32, Self::Error>;
    fn speed_factor(&mut self, state: Self::State) -> Result<f32, Self::Error>;
}
#[derive(Clone, Copy, Debug)]
pub struct MovementLocation {
    pub position: Vec3,
    /// Entity.blockPosition's captured value; do not recompute it here.
    pub block_position: BlockPos,
    pub supporting_block: Option<BlockPos>,
}
/// Entity.getOnPos(float). The offset is a float widened before subtraction.
pub fn support_position<W: MovementBlockWorld>(
    world: &mut W,
    position: Vec3,
    supporting_block: Option<BlockPos>,
    offset: f32,
) -> Result<BlockPos, W::Error> {
    if let Some(support) = supporting_block {
        if offset > ON_SUPPORT_OFFSET {
            let block = world.block_state(support)?;
            // Horizon `getOnPos(float)` grouping, verbatim: the
            // <= 0.5 bound gates only the fence check; walls and
            // fence gates pin the support cell at any offset above
            // ON_SUPPORT_OFFSET (so at the 0.500001 movement offset
            // a wall/gate still pins, a fence does not).
            if (f64::from(offset) <= 0.5 && world.is_fence(block)?)
                || world.is_wall(block)?
                || world.is_fence_gate(block)?
            {
                return Ok(support);
            }
            Ok(BlockPos::new(
                support.x,
                (position.y - f64::from(offset)).floor() as i32,
                support.z,
            ))
        } else {
            Ok(support)
        }
    } else {
        Ok(BlockPos::new(
            position.x.floor() as i32,
            (position.y - f64::from(offset)).floor() as i32,
            position.z.floor() as i32,
        ))
    }
}
fn below<W: MovementBlockWorld>(
    world: &mut W,
    location: MovementLocation,
) -> Result<W::State, W::Error> {
    let position = support_position(
        world,
        location.position,
        location.supporting_block,
        MOVEMENT_SUPPORT_OFFSET,
    )?;
    world.block_state(position)
}
pub fn block_jump_factor<W: MovementBlockWorld>(
    world: &mut W,
    location: MovementLocation,
) -> Result<f32, W::Error> {
    let current = world.block_state(location.block_position)?;
    let current = world.jump_factor(current)?;
    // Native always evaluates the lower block, even if current is not one.
    let lower = below(world, location)?;
    let lower = world.jump_factor(lower)?;
    Ok(if current == 1.0 { lower } else { current })
}
pub fn block_speed_factor<W: MovementBlockWorld>(
    world: &mut W,
    location: MovementLocation,
) -> Result<f32, W::Error> {
    let current = world.block_state(location.block_position)?;
    let factor = world.speed_factor(current)?;
    if world.is_water(current)? || world.is_bubble_column(current)? || factor != 1.0 {
        return Ok(factor);
    }
    let lower = below(world, location)?;
    world.speed_factor(lower)
}
/// `Player.getBlockSpeedFactor` over `LivingEntity.getBlockSpeedFactor`: a
/// player flying (`abilities.flying`) or gliding (`isFallFlying`) keeps all
/// its speed; otherwise the block's factor, lerped to 1.0 by
/// `movement_efficiency`.
pub fn player_block_speed_factor<W: MovementBlockWorld>(
    world: &mut W,
    location: MovementLocation,
    flying: bool,
    efficiency: f32,
) -> Result<f32, W::Error> {
    if flying {
        return Ok(1.0);
    }
    let block = block_speed_factor(world, location)?;
    Ok(block + efficiency * (1.0 - block))
}

// ---------------------------------------------------------------------------
// Bedrock harmonization
//
// The live Bedrock server samples blocks by (short) name, not by registry
// state, and has no bound movement-properties table in the player physics
// path. This adapter only feeds names into the copied Horizon logic above
// (support position, feet-vs-below combination, player efficiency lerp);
// the name -> coefficient table itself has one owner,
// `movement_properties::bedrock_coefficients`, and the fence/wall/gate/
// water/bubble predicates are the Bedrock spellings of the Horizon
// tag/class checks.
// ---------------------------------------------------------------------------

/// Same name identity as `movement_properties::bedrock_coefficients`:
/// an embedded `[prop=value]` state is not part of the name (the live
/// jump caller passes raw `world.block_name` values), a foreign
/// namespace is not a vanilla block, an empty namespace
/// (`:honey_block`) names the vanilla block, and whitespace around
/// the name (or before `[`) is formatting, not identity. The
/// previous form handled none of the last two, so it diverged from
/// the coefficient table it claims to mirror: `:honey_block` read
/// as air here (jump factor 1.0, not 0.5), ` :soul_sand ` never
/// matched the Soul Speed cancellation, and ` oak_fence [..]`
/// missed every fence/wall/gate/water predicate.
fn bedrock_short(name: &str) -> &str {
    // Mirror `movement_properties::bedrock_short` step for step:
    // drop the state, trim, strip the one vanilla (or empty)
    // namespace, and reject any remaining `:` -- a foreign or
    // nested namespace (`mod:oak_fence`, `minecraft:mod:oak_fence`,
    // `::oak_fence`) matches nothing, while a `:` inside the state
    // brackets was already dropped with the state.
    let head = name.split('[').next().unwrap_or(name).trim();
    let short = head
        .strip_prefix("minecraft:")
        .or_else(|| head.strip_prefix(':'))
        .unwrap_or(head);
    if short.contains(':') {
        ""
    } else {
        short
    }
}

// The predicates below take the already-shortened name
// ([`bedrock_short`] applied once when the cell is sampled, in
// `BedrockMovementWorld::block_state`): `support_position` probes up
// to three of them on the same state and the speed path two more, so
// re-shortening per predicate rescanned the same name every tick.
fn bedrock_is_fence(short: &str) -> bool {
    // Bedrock's oak fence is plain `fence`, not `oak_fence`. No
    // fence-gate exclusion is needed: a gate name ends in `_gate`,
    // never in `_fence`, and is never exactly `fence`.
    short == "fence" || short.ends_with("_fence")
}
fn bedrock_is_wall(short: &str) -> bool {
    short.ends_with("_wall")
}
fn bedrock_is_fence_gate(short: &str) -> bool {
    // Bedrock's oak gate is plain `fence_gate` (as in
    // `bedrock_coefficients`' fence_gate flag).
    short == "fence_gate" || short.ends_with("_fence_gate")
}
fn bedrock_is_water(short: &str) -> bool {
    matches!(short, "water" | "flowing_water")
}
fn bedrock_is_bubble_column(short: &str) -> bool {
    short == "bubble_column"
}

/// Two-cell Bedrock world for a ground query: the block at the feet and
/// the supporting block below it, each bound to the exact cell it was
/// sampled from. Any other cell the copied Horizon logic probes (for
/// example the air cell above a fence at the movement offset) reads as
/// air, exactly as an unsampled vanilla cell with default properties
/// would. Binding by exact position, not by the sign of `y`, keeps the
/// adapter correct at real world coordinates, negative ones included:
/// the previous `y > 0` marker resolved every above-sea-level support
/// cell to the feet block, so fence/wall/gate pinning in
/// [`support_position`] silently never fired outside the synthetic
/// ground query.
pub struct BedrockMovementWorld<'a> {
    pub feet: &'a str,
    pub below: &'a str,
    pub feet_position: BlockPos,
    pub below_position: BlockPos,
}
impl<'a> BedrockMovementWorld<'a> {
    /// The synthetic two-cell world [`bedrock_ground_location`] queries:
    /// feet at `(0, 1, 0)`, support at `(0, 0, 0)`.
    pub fn ground(feet: &'a str, below: &'a str) -> Self {
        Self {
            feet,
            below,
            feet_position: BlockPos::new(0, 1, 0),
            below_position: BlockPos::new(0, 0, 0),
        }
    }
}
impl<'a> MovementBlockWorld for BedrockMovementWorld<'a> {
    type Error = core::convert::Infallible;
    /// The sampled block's short name ([`bedrock_short`] of the raw
    /// sampled name, applied once here), or `None` for an unsampled
    /// cell. Every predicate and factor below consumes this form, so
    /// no query rescans the raw name to re-derive it.
    type State = Option<&'a str>;
    fn block_state(&mut self, position: BlockPos) -> Result<Self::State, Self::Error> {
        Ok(if position == self.feet_position {
            Some(bedrock_short(self.feet))
        } else if position == self.below_position {
            Some(bedrock_short(self.below))
        } else {
            None
        })
    }
    fn is_fence(&mut self, state: Self::State) -> Result<bool, Self::Error> {
        Ok(state.is_some_and(bedrock_is_fence))
    }
    fn is_wall(&mut self, state: Self::State) -> Result<bool, Self::Error> {
        Ok(state.is_some_and(bedrock_is_wall))
    }
    fn is_fence_gate(&mut self, state: Self::State) -> Result<bool, Self::Error> {
        Ok(state.is_some_and(bedrock_is_fence_gate))
    }
    fn is_water(&mut self, state: Self::State) -> Result<bool, Self::Error> {
        Ok(state.is_some_and(bedrock_is_water))
    }
    fn is_bubble_column(&mut self, state: Self::State) -> Result<bool, Self::Error> {
        Ok(state.is_some_and(bedrock_is_bubble_column))
    }
    fn jump_factor(&mut self, state: Self::State) -> Result<f32, Self::Error> {
        // `state` is already the short name; `bedrock_coefficients`
        // shortening it again is the identity for the factor fields
        // (a foreign-namespace short reads as the default table
        // either way), so the raw name is never rescanned here.
        Ok(state.map_or(1.0, |short| {
            crate::movement_properties::bedrock_coefficients(short).jump_factor
        }))
    }
    fn speed_factor(&mut self, state: Self::State) -> Result<f32, Self::Error> {
        Ok(state.map_or(1.0, |short| {
            crate::movement_properties::bedrock_coefficients(short).speed_factor
        }))
    }
}

fn bedrock_ground_location() -> MovementLocation {
    MovementLocation {
        position: Vec3::new(0.5, 1.0, 0.5),
        block_position: BlockPos::new(0, 1, 0),
        supporting_block: Some(BlockPos::new(0, 0, 0)),
    }
}

/// Ground speed factor for the block below a Bedrock player's feet,
/// through Horizon's feet-vs-below combination. Soul Speed boots cancel
/// soul sand's slowing (the enchantment's factor edit); soul soil never
/// slows. This replaces the duplicate table that lived in player physics.
pub fn bedrock_ground_speed_factor(below: &str, soul_speed_level: i32) -> f64 {
    // Level first: with no Soul Speed (the common case) the name
    // is not shortened here at all; the world query below does it.
    if soul_speed_level > 0 && bedrock_short(below) == "soul_sand" {
        return 1.0;
    }
    let mut world = BedrockMovementWorld::ground("air", below);
    match block_speed_factor(&mut world, bedrock_ground_location()) {
        // Horizon's combined factor itself, widened at the Bedrock
        // boundary -- not a re-read of the below cell's coefficient,
        // which would bypass the feet-vs-below combination above.
        Ok(factor) => f64::from(factor),
        Err(never) => match never {},
    }
}

/// Jump factor for the block below a Bedrock player's feet, through
/// Horizon's combination (feet block wins unless it is 1.0).
pub fn bedrock_ground_jump_factor(feet: &str, below: &str) -> f64 {
    let mut world = BedrockMovementWorld::ground(feet, below);
    match block_jump_factor(&mut world, bedrock_ground_location()) {
        Ok(factor) => f64::from(factor),
        Err(never) => match never {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_ground_factors_match_vanilla_table() {
        assert_eq!(bedrock_ground_speed_factor("soul_sand", 0), f64::from(0.4f32));
        assert_eq!(bedrock_ground_speed_factor("minecraft:soul_sand", 1), 1.0);
        assert_eq!(bedrock_ground_speed_factor("soul_soil", 0), 1.0);
        assert_eq!(bedrock_ground_speed_factor("honey_block", 3), f64::from(0.4f32));
        assert_eq!(bedrock_ground_speed_factor("powder_snow", 3), f64::from(0.9f32));
        assert_eq!(bedrock_ground_speed_factor("stone", 3), 1.0);
        assert_eq!(bedrock_ground_jump_factor("air", "honey_block"), 0.5);
        assert_eq!(bedrock_ground_jump_factor("air", "stone"), 1.0);
        // Feet block wins over below for jump (Horizon combination).
        assert_eq!(bedrock_ground_jump_factor("honey_block", "stone"), 0.5);
        // Raw live names: namespace + embedded state still identify
        // the block; a foreign namespace does not.
        assert_eq!(
            bedrock_ground_speed_factor("minecraft:soul_sand[]", 1),
            1.0
        );
        assert_eq!(
            bedrock_ground_jump_factor("minecraft:air", "minecraft:honey_block[]"),
            0.5
        );
        assert_eq!(bedrock_ground_jump_factor("air", "mod:honey_block"), 1.0);
    }

    #[test]
    fn support_position_keeps_fence_wall_gate() {
        let support = BlockPos::new(3, 64, -2);
        let position = Vec3::new(3.5, 66.5, -1.5);
        for below in [
            "oak_fence",
            "cobblestone_wall",
            "oak_fence_gate",
            // Bedrock plain spellings and raw state-carrying names.
            "minecraft:fence",
            "minecraft:fence_gate[open=true]",
            "minecraft:oak_fence[waterlogged=true]",
        ] {
            let mut world = BedrockMovementWorld {
                feet: "air",
                below,
                feet_position: BlockPos::new(3, 66, -2),
                below_position: support,
            };
            // Legacy 0.2 offset: fence/wall/gate keep the support cell.
            assert_eq!(
                support_position(&mut world, position, Some(support), LEGACY_SUPPORT_OFFSET)
                    .unwrap(),
                support,
                "{below}"
            );
        }
        // At the movement offset (0.500001 > 0.5) Horizon
        // `getOnPos(float)` grouping `(offset <= 0.5 && fence) ||
        // wall || fence_gate` means a fence no longer pins (cell is
        // floored position minus offset), but a wall or fence gate
        // still pins the support cell. Gating all three kinds on
        // <= 0.5 (the previous form) lost wall/gate pinning here.
        for (below, expected) in [
            ("oak_fence", BlockPos::new(3, 65, -2)),
            ("cobblestone_wall", support),
            ("oak_fence_gate", support),
            // Bedrock plain spellings pin the same way.
            ("minecraft:fence", BlockPos::new(3, 65, -2)),
            ("minecraft:fence_gate[open=true]", support),
        ] {
            let mut world = BedrockMovementWorld {
                feet: "air",
                below,
                feet_position: BlockPos::new(3, 66, -2),
                below_position: support,
            };
            assert_eq!(
                support_position(
                    &mut world,
                    position,
                    Some(support),
                    MOVEMENT_SUPPORT_OFFSET
                )
                .unwrap(),
                expected,
                "{below}"
            );
        }
        // Boundary: exactly 0.5 still pins a fence (<=, not <).
        let mut world = BedrockMovementWorld {
            feet: "air",
            below: "oak_fence",
            feet_position: BlockPos::new(3, 66, -2),
            below_position: support,
        };
        assert_eq!(
            support_position(&mut world, position, Some(support), 0.5).unwrap(),
            support
        );
        // Exact-cell binding also holds below sea level, where the old
        // `y > 0` marker resolved the support cell to the feet block.
        let deep_support = BlockPos::new(3, -64, -2);
        let mut deep_fence = BedrockMovementWorld {
            feet: "air",
            below: "oak_fence",
            feet_position: BlockPos::new(3, -62, -2),
            below_position: deep_support,
        };
        assert_eq!(
            support_position(
                &mut deep_fence,
                Vec3::new(3.5, -61.5, -1.5),
                Some(deep_support),
                LEGACY_SUPPORT_OFFSET
            )
            .unwrap(),
            deep_support
        );
        // No supporting block: plain floored position minus offset.
        let mut air = BedrockMovementWorld::ground("air", "air");
        assert_eq!(
            support_position(&mut air, position, None, MOVEMENT_SUPPORT_OFFSET).unwrap(),
            BlockPos::new(3, 65, -2)
        );
        // Tiny offset returns the support untouched.
        assert_eq!(
            support_position(&mut air, position, Some(support), ON_SUPPORT_OFFSET).unwrap(),
            support
        );
    }

    #[test]
    fn speed_factor_feet_water_and_player_efficiency() {
        // In water at the feet, the feet factor (1.0) stands even over
        // soul sand: Horizon returns early for water/bubble column.
        let mut world = BedrockMovementWorld::ground("flowing_water", "soul_sand");
        assert_eq!(
            block_speed_factor(&mut world, bedrock_ground_location()).unwrap(),
            1.0
        );
        // Player: flying keeps full speed; efficiency lerps toward 1.
        let mut world = BedrockMovementWorld::ground("air", "honey_block");
        assert_eq!(
            player_block_speed_factor(&mut world, bedrock_ground_location(), true, 0.0)
                .unwrap(),
            1.0
        );
        let got =
            player_block_speed_factor(&mut world, bedrock_ground_location(), false, 0.5)
                .unwrap();
        assert!((got - 0.7).abs() < 1e-6, "{got}");
    }

    #[test]
    fn bedrock_predicates_read_the_sampled_short_name() {
        // Regression for sampling the short name once in
        // `block_state`: every predicate must still identify raw
        // live names (namespace + embedded state), a fence gate
        // must not read as a fence (the dropped exclusion check),
        // and a foreign namespace must match nothing.
        let gate = bedrock_short("minecraft:fence_gate[open=true]");
        assert!(bedrock_is_fence_gate(gate));
        assert!(!bedrock_is_fence(gate));
        assert!(bedrock_is_fence(bedrock_short(
            "minecraft:oak_fence[waterlogged=true]"
        )));
        assert!(bedrock_is_wall(bedrock_short("minecraft:cobblestone_wall")));
        assert!(bedrock_is_water(bedrock_short("minecraft:flowing_water")));
        assert!(bedrock_is_bubble_column(bedrock_short(
            "minecraft:bubble_column[drag=true]"
        )));
        assert!(!bedrock_is_bubble_column(bedrock_short("minecraft:water")));
        for foreign in ["mod:oak_fence", "mod:cobblestone_wall", "mod:water"] {
            let short = bedrock_short(foreign);
            assert!(!bedrock_is_fence(short), "{foreign}");
            assert!(!bedrock_is_wall(short), "{foreign}");
            assert!(!bedrock_is_water(short), "{foreign}");
        }
        // Through the world adapter: raw water at the feet still
        // short-circuits the soul-sand factor below, and a raw
        // state-carrying wall still pins the support cell at the
        // movement offset (floored would be y=65, pinned is y=64).
        let mut world =
            BedrockMovementWorld::ground("minecraft:flowing_water[level=3]", "soul_sand");
        assert_eq!(
            block_speed_factor(&mut world, bedrock_ground_location()).unwrap(),
            1.0
        );
        let support = BlockPos::new(3, 64, -2);
        let mut world = BedrockMovementWorld {
            feet: "air",
            below: "minecraft:cobblestone_wall[wall_connection_type_east=side]",
            feet_position: BlockPos::new(3, 66, -2),
            below_position: support,
        };
        assert_eq!(
            support_position(
                &mut world,
                Vec3::new(3.5, 66.5, -1.5),
                Some(support),
                MOVEMENT_SUPPORT_OFFSET
            )
            .unwrap(),
            support
        );
    }

    #[test]
    fn bedrock_short_single_scan_keeps_name_identity() {
        // Must agree with `movement_properties::bedrock_short` on
        // every boundary: namespace, state, empty namespace, and
        // surrounding whitespace.
        for (raw, expected) in [
            ("stone", "stone"),
            ("minecraft:stone", "stone"),
            ("stone[]", "stone"),
            ("minecraft:stone[foo=bar]", "stone"),
            ("minecraft:", ""),
            ("minecraft:[]", ""),
            ("minecraft", "minecraft"),
            ("mod:stone", ""),
            // Empty namespace names the vanilla block, and
            // whitespace around the name / before `[` is
            // formatting -- both exactly as in
            // `movement_properties::bedrock_short`.
            (":stone", "stone"),
            (" :stone ", "stone"),
            ("minecraft:stone ", "stone"),
            (" stone [foo=bar]", "stone"),
            (" :mod:stone ", ""),
            ("::stone", ""),
            ("mod[stone:foo]", "mod"),
            ("[stone", ""),
            ("", ""),
            // A second namespace after `minecraft:` is foreign,
            // exactly like the direct `mod:` spelling; a `:` inside
            // the state brackets is not a namespace.
            ("minecraft:mod:stone", ""),
            ("minecraft:minecraft:stone", ""),
            ("minecraft::stone", ""),
            ("minecraft:stone[foo:bar]", "stone"),
        ] {
            assert_eq!(bedrock_short(raw), expected, "{raw}");
        }
        // Observable identity: a nested namespace neither pins as
        // a wall nor takes the honey jump factor.
        assert!(!bedrock_is_wall(bedrock_short(
            "minecraft:mod:cobblestone_wall"
        )));
        assert_eq!(
            bedrock_ground_jump_factor("air", "minecraft:minecraft:honey_block"),
            1.0
        );
        // Soul Speed level 0 never cancels soul sand, and a
        // state-carrying raw name still cancels with the level.
        assert_eq!(
            bedrock_ground_speed_factor("minecraft:soul_sand[]", 0),
            f64::from(0.4f32)
        );
        assert_eq!(
            bedrock_ground_speed_factor("minecraft:soul_sand[]", 2),
            1.0
        );
        // Observable identity for the empty-namespace / whitespace
        // spellings: honey jump factor, soul-sand slowing and its
        // Soul Speed cancellation, and water at the feet standing
        // over soul sand. Before the alignment these read as air /
        // never cancelled / never short-circuited here while
        // `bedrock_coefficients` recognised the same names.
        assert_eq!(bedrock_ground_jump_factor("air", ":honey_block"), 0.5);
        assert_eq!(
            bedrock_ground_speed_factor(" :soul_sand ", 0),
            f64::from(0.4f32)
        );
        assert_eq!(bedrock_ground_speed_factor(" :soul_sand ", 1), 1.0);
        let mut world = BedrockMovementWorld::ground(" :flowing_water ", "soul_sand");
        assert_eq!(
            block_speed_factor(&mut world, bedrock_ground_location()).unwrap(),
            1.0
        );
        assert!(bedrock_is_fence(bedrock_short(
            " oak_fence [wall_post_bit=1]"
        )));
    }
}
