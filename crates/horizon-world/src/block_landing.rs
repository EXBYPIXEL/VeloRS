//! Block landing/bounce reactions and their ordered world effects.
//!
//! Live wiring (grep-verified): only the Bedrock name-only
//! `bedrock_fall_on`/`bedrock_landing_needs_rolls` are called in
//! production (mob landing in `src/entities.rs`), and that caller
//! applies only `SetBlock`/`DestroyBlock`/`BroadcastEntityEvent`;
//! `Damage`/`Sound`/`PushEntitiesUp`/`BlockEvent`/`LevelEvent`
//! effects are dropped there, with fall-damage arithmetic still
//! owned by the duplicate `mob_fall_damage` table (and a test-only
//! `farmland_tramples` duplicate in `src/block_tick.rs`).
//! `bedrock_step_on`/`bedrock_bounce_on` have no production caller
//! yet (player step/bounce unwired); the registry form below is
//! crate-internal only, with no caller anywhere. `step_on` covers
//! only the turtle-egg reaction: the magma-block (hot-floor) and
//! redstone-ore (light-up) `Block.stepOn` overrides are not
//! implemented in this file.
use crate::{
    block_entity_push::{BlockPushError, BlockPushWorld, push_entities_up},
    compression::invalid,
    movement_properties::{BoundMovementProperties, MovementProperties, bedrock_coefficients},
    registry::{BlockRegistry, BlockStateId},
};
use horizon_core::position::BlockPos;
use std::{collections::BTreeMap, fmt, io};
#[derive(Clone, Debug)]
pub(crate) enum FallDefinition {
    Default,
    Hay,
    Honey { volume: f32, pitch: f32 },
    Slime,
    PowderSnow,
    PointedDripstone,
    Farmland { base_block: String },
    TurtleEgg,
}
#[derive(Clone, Debug)]
pub(crate) struct LandingDefinition {
    pub fall: FallDefinition,
    pub shelf_mushroom_bounce: bool,
    /// Overrides the movement table's fall-distance reduction (bed: 0.5).
    pub fall_distance_reduction: Option<f32>,
}
/// Horizon `Block.fallOn` overrides by block identity, harmonized to
/// Bedrock names (prefix optional). Every other block is `Default`, so a
/// caller needs no per-block data bundle to build the registry.
pub(crate) fn vanilla_definition(name: &str) -> LandingDefinition {
    // Whitespace around the name (or before `[`) is formatting,
    // not identity: untrimmed, `minecraft:hay_block ` would miss
    // every reaction and land as an ordinary block.
    let base = name.split('[').next().unwrap_or(name).trim();
    // An empty namespace (`:hay_block`) names the vanilla block,
    // as in Horizon's `ResourceLocation` parsing and this file's
    // registry-definition resolution; a foreign namespace
    // (`mod:hay_block`) never matches a vanilla reaction.
    let short = base
        .strip_prefix("minecraft:")
        .or_else(|| base.strip_prefix(':'))
        .unwrap_or(base);
    let (fall, reduction) = match short {
        "hay_block" => (FallDefinition::Hay, None),
        // HoneyBlock sound type volume/pitch are both 1.0.
        "honey_block" => (FallDefinition::Honey { volume: 1.0, pitch: 1.0 }, None),
        "slime" | "slime_block" => (FallDefinition::Slime, None),
        "powder_snow" => (FallDefinition::PowderSnow, None),
        "pointed_dripstone" => (FallDefinition::PointedDripstone, None),
        "farmland" => (
            FallDefinition::Farmland { base_block: "minecraft:dirt".into() },
            None,
        ),
        "turtle_egg" => (FallDefinition::TurtleEgg, None),
        // Beds (Bedrock `bed`, Java coloured beds) halve the fall
        // distance through the movement table's reduction, its
        // single owner; no duplicate 0.5 override here.
        _ => (FallDefinition::Default, None),
    };
    LandingDefinition {
        fall,
        shelf_mushroom_bounce: short == "shelf_mushroom",
        fall_distance_reduction: reduction,
    }
}
/// Landing rule with its block-write target resolved as `T`:
/// `BlockStateId` in the registry form, the Bedrock block name (with
/// embedded state) in the name-only form the live server calls.
#[derive(Clone, Debug)]
enum Rule<T> {
    Default,
    Hay,
    Honey { volume: f32, pitch: f32 },
    Slime,
    PowderSnow,
    DripstoneTip,
    Farmland { base: T },
    TurtleEgg { remaining: Option<T> },
}
#[derive(Clone, Debug)]
struct State<T> {
    rule: Rule<T>,
    reduction: f32,
    shelf_mushroom_bounce: bool,
}
/// Whether pointed-dripstone properties name an upward tip (the
/// stalagmite that hurts), `None` when a present property is invalid.
/// Java `vertical_direction`/`thickness` and Bedrock
/// `hanging`/`dripstone_thickness` (`merge` = `tip_merge`) both read.
fn dripstone_tip<'a>(prop: impl Fn(&str) -> Option<&'a str>) -> Option<bool> {
    // Range-check each spelling before the fallback, as in
    // `egg_count`: a present-but-invalid Java property must not
    // shadow a valid Bedrock one (or vice versa); `None` only
    // when no spelling present is valid.
    let direction = match prop("vertical_direction") {
        Some(d @ ("up" | "down")) => Some(d),
        _ => match prop("hanging") {
            Some("true" | "1") => Some("down"),
            Some("false" | "0") => Some("up"),
            _ => None,
        },
    };
    let valid_thickness = |t: &'a str| {
        let t = if t == "merge" { "tip_merge" } else { t };
        matches!(t, "tip" | "tip_merge" | "frustum" | "middle" | "base").then_some(t)
    };
    let thickness = prop("thickness")
        .and_then(valid_thickness)
        .or_else(|| prop("dripstone_thickness").and_then(valid_thickness));
    if !matches!(direction, Some("up" | "down"))
        || !matches!(
            thickness,
            Some("tip" | "tip_merge" | "frustum" | "middle" | "base")
        )
    {
        return None;
    }
    Some(direction == Some("up") && thickness == Some("tip"))
}
/// Turtle-egg count 1..=4 from Java `eggs` or Bedrock
/// `turtle_egg_count`, `None` when absent or invalid.
fn egg_count<'a>(prop: impl Fn(&str) -> Option<&'a str>) -> Option<i32> {
    prop("eggs")
        .and_then(|s| s.parse::<i32>().ok())
        // Range-check before the fallback: an out-of-range `eggs`
        // must not shadow a valid Bedrock `turtle_egg_count`.
        .filter(|v| (1..=4).contains(v))
        .or_else(|| match prop("turtle_egg_count") {
            Some("one_egg") => Some(1),
            Some("two_egg") => Some(2),
            Some("three_egg") => Some(3),
            Some("four_egg") => Some(4),
            _ => None,
        })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandingEntityKind {
    Other,
    Living,
    Player,
    Zombie,
    Turtle,
    Bat,
    Item,
    PrimedTnt,
}
impl LandingEntityKind {
    fn living(self) -> bool {
        matches!(
            self,
            Self::Living | Self::Player | Self::Zombie | Self::Turtle | Self::Bat
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandingSound {
    HoneySlide,
    HoneyFall,
    TurtleEggBreak,
    ShelfMushroomBounce,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandingDamage {
    Fall,
    Stalagmite,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageSourceOwner {
    Entity,
    Level,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandingEvent {
    BlockChange,
    BlockDestroy,
}

/// World callbacks for the copied landing reactions. `T` is the
/// resolved block-write target (`BlockStateId` registry form, block
/// name in the Bedrock name-only form); the farmland push-up itself
/// is supplied by the caller of the execution core, so this trait
/// needs no collision-shape bound.
pub(crate) trait BlockLandingWorld<T> {
    type Error;
    type DamageSource: Copy;
    type Sound: Copy;
    fn is_server_level(&self) -> bool;
    fn is_client_side(&mut self) -> Result<bool, Self::Error>;
    fn random_float(&mut self) -> Result<f32, Self::Error>;
    fn random_int(&mut self, bound: i32) -> Result<i32, Self::Error>;
    fn under_spawn_protection(&mut self, position: BlockPos) -> Result<bool, Self::Error>;
    fn mob_griefing(&mut self) -> Result<bool, Self::Error>;
    fn entity_dimensions(&self) -> (f32, f32);
    fn cancel_farmland_trample(
        &mut self,
        _position: BlockPos,
        _state: &T,
        _distance: f64,
    ) -> bool {
        false
    }
    /// Whether `state`'s template must not change it here: the block belongs to a mod that is
    /// off ([`crate::level::LevelAccess::template_suppressed`]). The landing entity is still hurt.
    fn template_suppressed(&self, _state: &T) -> bool {
        false
    }
    fn suppressing_bounce(&mut self) -> Result<bool, Self::Error>;
    fn damage_source(
        &mut self,
        owner: DamageSourceOwner,
        kind: LandingDamage,
    ) -> Result<Self::DamageSource, Self::Error>;
    fn cause_fall_damage(
        &mut self,
        distance: f64,
        multiplier: f32,
        source: Self::DamageSource,
    ) -> Result<bool, Self::Error>;
    fn known_sound(&self, sound: LandingSound) -> Self::Sound;
    fn living_fall_sound(&mut self, big: bool) -> Result<Self::Sound, Self::Error>;
    fn entity_sound(
        &mut self,
        sound: Self::Sound,
        volume: f32,
        pitch: f32,
    ) -> Result<(), Self::Error>;
    /// Sound source BLOCKS, with no excluded/source entity.
    fn block_sound(
        &mut self,
        position: BlockPos,
        sound: Self::Sound,
        volume: f32,
        pitch: f32,
    ) -> Result<(), Self::Error>;
    fn broadcast_entity_event(&mut self, event: u8) -> Result<(), Self::Error>;
    fn destroy_block(&mut self, position: BlockPos, drops: bool) -> Result<bool, Self::Error>;
    fn set_block(
        &mut self,
        position: BlockPos,
        state: &T,
        flags: u32,
    ) -> Result<bool, Self::Error>;
    fn block_event(
        &mut self,
        event: LandingEvent,
        position: BlockPos,
        state: &T,
        with_entity: bool,
    ) -> Result<(), Self::Error>;
    /// Horizon `levelEvent(event, pos, Block.getId(state))`; the
    /// name-only form hands the caller the state name to map onto
    /// its Bedrock runtime id.
    fn level_event(&mut self, event: i32, position: BlockPos, state: &T)
    -> Result<(), Self::Error>;
}
#[derive(Debug)]
pub(crate) enum LandingError<E> {
    Data(io::Error),
    World(E),
    Push(BlockPushError<E>),
}
impl<E: fmt::Display> fmt::Display for LandingError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Data(e) => e.fmt(f),
            Self::World(e) => e.fmt(f),
            Self::Push(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for LandingError<E> {}
pub(crate) struct BlockLandingRegistry {
    states: Vec<State<BlockStateId>>,
}
impl BlockLandingRegistry {
    pub fn new(
        properties: &MovementProperties<'_>,
        definitions: &BTreeMap<String, LandingDefinition>,
    ) -> io::Result<Self> {
        Self::build(properties.registry(), definitions, |id| {
            Ok(properties.coefficients(id)?.fall_distance_reduction)
        })
    }
    /// Build from already-bound movement properties (the production
    /// snapshot), with vanilla landing rules for any block the caller
    /// does not override in `definitions` (empty map = pure vanilla).
    pub fn from_bound(
        registry: &BlockRegistry,
        bound: &BoundMovementProperties,
        definitions: &BTreeMap<String, LandingDefinition>,
    ) -> io::Result<Self> {
        Self::build(registry, definitions, |id| {
            Ok(bound.get(id)?.coefficients.fall_distance_reduction)
        })
    }
    fn build(
        registry: &BlockRegistry,
        definitions: &BTreeMap<String, LandingDefinition>,
        reduction: impl Fn(BlockStateId) -> io::Result<f32>,
    ) -> io::Result<Self> {
        // Resolve each definition key to the block it names the
        // same way the registry resolves names: a bare or
        // empty-namespace key (`hay_block`, `:hay_block`) names
        // `minecraft:hay_block` unless a block is registered
        // under that exact spelling. Looking keys up by the
        // state's full name alone let such a key pass the
        // unknown check yet never apply, silently keeping
        // the vanilla rule. An exact-name key wins over an alias
        // for the same block.
        let mut resolved: BTreeMap<String, &LandingDefinition> = BTreeMap::new();
        let mut entries: Vec<(u8, String, &LandingDefinition)> = Vec::new();
        for (name, definition) in definitions {
            let target = registry
                .default_state(name)
                .and_then(|id| registry.state(id))
                .map(|state| state.name.clone())
                .ok_or_else(|| invalid("unknown landing definition"))?;
            let rank = if *name == target {
                2
            } else if name.starts_with(':') {
                0
            } else {
                1
            };
            entries.push((rank, target, definition));
        }
        entries.sort_by_key(|entry| entry.0);
        for (_, target, definition) in entries {
            resolved.insert(target, definition);
        }
        let mut states = Vec::with_capacity(registry.len());
        for index in 0..registry.len() {
            let id = BlockStateId(index as u32);
            let state = registry.state(id).unwrap();
            let owned = vanilla_definition(&state.name);
            let definition = resolved.get(&state.name).copied().unwrap_or(&owned);
            let rule = match &definition.fall {
                FallDefinition::Default => Rule::Default,
                FallDefinition::Hay => Rule::Hay,
                FallDefinition::Honey { volume, pitch } => Rule::Honey {
                    volume: *volume,
                    pitch: *pitch,
                },
                FallDefinition::Slime => Rule::Slime,
                FallDefinition::PowderSnow => Rule::PowderSnow,
                FallDefinition::PointedDripstone => {
                    match dripstone_tip(|k| state.properties.get(k).map(String::as_str)) {
                        Some(true) => Rule::DripstoneTip,
                        Some(false) => Rule::Default,
                        None => return Err(invalid("invalid landing dripstone state")),
                    }
                }
                FallDefinition::Farmland { base_block } => Rule::Farmland {
                    base: registry
                        .default_state(base_block)
                        .or_else(|| {
                            registry.default_state(
                                base_block.strip_prefix("minecraft:").unwrap_or(base_block),
                            )
                        })
                        .ok_or_else(|| invalid("unknown farmland base block"))?,
                },
                FallDefinition::TurtleEgg => {
                    let eggs = egg_count(|k| state.properties.get(k).map(String::as_str))
                        .ok_or_else(|| invalid("invalid landing egg count"))?;
                    let remaining = if eggs == 1 {
                        None
                    } else {
                        let mut next = state.clone();
                        // Decrement every spelling present: leaving
                        // one stale makes the decremented state
                        // unregistered (or re-read as the old count).
                        if next.properties.contains_key("turtle_egg_count") {
                            next.properties.insert(
                                "turtle_egg_count".into(),
                                ["one_egg", "two_egg", "three_egg"][(eggs - 2) as usize].into(),
                            );
                        }
                        if next.properties.contains_key("eggs")
                            || !next.properties.contains_key("turtle_egg_count")
                        {
                            next.properties
                                .insert("eggs".into(), (eggs - 1).to_string());
                        }
                        Some(
                            registry
                                .id(&next)
                                .ok_or_else(|| invalid("missing decremented egg state"))?,
                        )
                    };
                    Rule::TurtleEgg { remaining }
                }
            };
            states.push(State {
                rule,
                reduction: definition.fall_distance_reduction.map_or_else(|| reduction(id), Ok)?,
                shelf_mushroom_bounce: definition.shelf_mushroom_bounce,
            });
        }
        Ok(Self { states })
    }
    fn state<E>(&self, id: BlockStateId) -> Result<&State<BlockStateId>, LandingError<E>> {
        self.states
            .get(id.0 as usize)
            .ok_or_else(|| LandingError::Data(invalid("landing state outside registry")))
    }
    pub fn bounce_on<W: BlockLandingWorld<BlockStateId>>(
        &self,
        world: &mut W,
        state: BlockStateId,
        position: BlockPos,
        entity: LandingEntityKind,
    ) -> Result<(), LandingError<W::Error>> {
        bounce_on_core(self.state(state)?, world, position, entity)
    }
    /// `TurtleEggBlock.stepOn`: a step that is not careful breaks an egg one
    /// time in 100.
    pub fn step_on<W: BlockLandingWorld<BlockStateId>>(
        &self,
        world: &mut W,
        state: BlockStateId,
        position: BlockPos,
        entity: LandingEntityKind,
    ) -> Result<(), LandingError<W::Error>> {
        step_on_core(self.state(state)?, world, &state, position, entity)
    }
    pub fn fall_on<W>(
        &self,
        world: &mut W,
        state: BlockStateId,
        position: BlockPos,
        entity: LandingEntityKind,
        distance: f64,
    ) -> Result<(), LandingError<<W as BlockLandingWorld<BlockStateId>>::Error>>
    where
        W: BlockLandingWorld<BlockStateId>
            + BlockPushWorld<Error = <W as BlockLandingWorld<BlockStateId>>::Error>,
    {
        fall_on_core(
            self.state(state)?,
            world,
            &state,
            position,
            entity,
            distance,
            |world, old, new, position| {
                push_entities_up(world, *old, *new, position).map_err(LandingError::Push)
            },
        )
    }

}
/// Copied `Block.bounceOn` shelf-mushroom reaction, shared by the
/// registry form and the Bedrock name-only form.
fn bounce_on_core<W: BlockLandingWorld<T>, T>(
    data: &State<T>,
    world: &mut W,
    position: BlockPos,
    entity: LandingEntityKind,
) -> Result<(), LandingError<W::Error>> {
    if data.shelf_mushroom_bounce
        && !matches!(
            entity,
            LandingEntityKind::Item | LandingEntityKind::PrimedTnt
        )
    {
        let sound = world.known_sound(LandingSound::ShelfMushroomBounce);
        world
            .block_sound(position, sound, 1.0, 1.0)
            .map_err(LandingError::World)?;
    }
    Ok(())
}
/// Copied `TurtleEggBlock.stepOn`, shared by both forms: a step
/// that is not careful (`isSteppingCarefully`, i.e. sneaking --
/// the same gate `isSuppressingBounce` reads) breaks an egg.
fn step_on_core<W: BlockLandingWorld<T>, T>(
    data: &State<T>,
    world: &mut W,
    state: &T,
    position: BlockPos,
    entity: LandingEntityKind,
) -> Result<(), LandingError<W::Error>> {
    // Only the turtle-egg override reads the careful-step gate;
    // the default `Block.stepOn` is a no-op and must not query it
    // (or fail on its error) for every other block.
    if let Rule::TurtleEgg { remaining } = &data.rule {
        if world.suppressing_bounce().map_err(LandingError::World)? {
            return Ok(());
        }
        destroy_egg(world, remaining.as_ref(), state, position, entity, 100)?;
    }
    Ok(())
}
/// `TurtleEggBlock.destroyEgg`: one egg breaks with chance 1 in `randomness`.
fn destroy_egg<W: BlockLandingWorld<T>, T>(
    world: &mut W,
    remaining: Option<&T>,
    state: &T,
    position: BlockPos,
    entity: LandingEntityKind,
    randomness: i32,
) -> Result<(), LandingError<W::Error>> {
    if !world.is_server_level()
        || matches!(entity, LandingEntityKind::Turtle | LandingEntityKind::Bat)
    {
        return Ok(());
    }
    let allowed = if entity == LandingEntityKind::Player {
        !world
            .under_spawn_protection(position)
            .map_err(LandingError::World)?
    } else {
        entity.living() && world.mob_griefing().map_err(LandingError::World)?
    };
    // Template suppression stops the write (and its break sound),
    // but only after the vanilla gates and roll above have run, as
    // on the farmland path: checking it first would skip the roll
    // and diverge the world's random stream from vanilla.
    if allowed
        && world.random_int(randomness).map_err(LandingError::World)? == 0
        && !world.template_suppressed(state)
    {
        let sound = world.known_sound(LandingSound::TurtleEggBreak);
        let pitch = 0.9f32 + world.random_float().map_err(LandingError::World)? * 0.2f32;
        world
            .block_sound(position, sound, 0.7, pitch)
            .map_err(LandingError::World)?;
        if let Some(next) = remaining {
            world
                .set_block(position, next, 2)
                .map_err(LandingError::World)?;
            world
                .block_event(LandingEvent::BlockDestroy, position, state, false)
                .map_err(LandingError::World)?;
            world
                .level_event(2001, position, state)
                .map_err(LandingError::World)?;
        } else {
            world
                .destroy_block(position, false)
                .map_err(LandingError::World)?;
        }
    }
    Ok(())
}
/// Copied `Block.fallOn` dispatch, shared by both forms. `push` is
/// Horizon's `Block.pushEntitiesUp(old, new, level, pos)` returning
/// the state to write: the registry form runs it over collision
/// shapes, the name-only form records it for the caller, whose live
/// push-up effect already owns shapes and entity query.
fn fall_on_core<W: BlockLandingWorld<T>, T: Clone>(
    data: &State<T>,
    world: &mut W,
    state: &T,
    position: BlockPos,
    entity: LandingEntityKind,
    distance: f64,
    mut push: impl FnMut(&mut W, &T, &T, BlockPos) -> Result<T, LandingError<W::Error>>,
) -> Result<(), LandingError<W::Error>> {
    match &data.rule {
        Rule::Default => {}
        Rule::Hay => {
            cause(
                world,
                DamageSourceOwner::Level,
                LandingDamage::Fall,
                distance,
                0.2,
            )?;
            return Ok(());
        }
        Rule::Honey { volume, pitch } => {
            let sound = world.known_sound(LandingSound::HoneySlide);
            world
                .entity_sound(sound, 1.0, 1.0)
                .map_err(LandingError::World)?;
            if !world.is_client_side().map_err(LandingError::World)? {
                world
                    .broadcast_entity_event(54)
                    .map_err(LandingError::World)?;
            }
            if cause(
                world,
                DamageSourceOwner::Level,
                LandingDamage::Fall,
                distance,
                0.2,
            )? {
                let sound = world.known_sound(LandingSound::HoneyFall);
                world
                    .entity_sound(sound, volume * 0.5, pitch * 0.75)
                    .map_err(LandingError::World)?;
            }
            return Ok(());
        }
        Rule::Slime => {
            if !world.suppressing_bounce().map_err(LandingError::World)? {
                cause(
                    world,
                    DamageSourceOwner::Level,
                    LandingDamage::Fall,
                    distance,
                    0.0,
                )?;
                return Ok(());
            }
            // Suppressing the bounce (sneaking) falls through to
            // `Block.fallOn` below: normal fall damage, as in
            // Horizon's `SlimeBlock.fallOn` super call.
        }
        Rule::PowderSnow => {
            // Plain vanilla comparisons: a NaN fall distance meets
            // neither threshold and plays no sound.
            if distance >= 4.0 && entity.living() {
                let sound = world
                    .living_fall_sound(distance >= 7.0)
                    .map_err(LandingError::World)?;
                world
                    .entity_sound(sound, 1.0, 1.0)
                    .map_err(LandingError::World)?;
            }
            return Ok(());
        }
        Rule::DripstoneTip => {
            cause(
                world,
                DamageSourceOwner::Level,
                LandingDamage::Stalagmite,
                distance + 2.5,
                2.0,
            )?;
            return Ok(());
        }
        Rule::Farmland { base } => {
            if world.is_server_level()
                && f64::from(world.random_float().map_err(LandingError::World)?)
                    < distance - 0.5
                && entity.living()
            {
                let allowed = if entity == LandingEntityKind::Player {
                    !world
                        .under_spawn_protection(position)
                        .map_err(LandingError::World)?
                } else {
                    world.mob_griefing().map_err(LandingError::World)?
                };
                if allowed {
                    let (width, height) = world.entity_dimensions();
                    if width * width * height > 0.512f32
                        && !world.cancel_farmland_trample(position, state, distance)
                        && !world.template_suppressed(state)
                    {
                        let next = push(world, state, base, position)?;
                        world
                            .set_block(position, &next, 3)
                            .map_err(LandingError::World)?;
                        world
                            .block_event(LandingEvent::BlockChange, position, &next, true)
                            .map_err(LandingError::World)?;
                    }
                }
            }
        }
        Rule::TurtleEgg { remaining } => {
            if entity != LandingEntityKind::Zombie {
                destroy_egg(world, remaining.as_ref(), state, position, entity, 3)?;
            }
        }
    }
    cause(
        world,
        DamageSourceOwner::Entity,
        LandingDamage::Fall,
        distance * f64::from(1.0f32 - data.reduction),
        1.0,
    )?;
    Ok(())
}

/// Bedrock harmonization: the live server keeps blocks as names with
/// embedded state (`minecraft:turtle_egg[turtle_egg_count=two_egg]`)
/// and entities as stored fields, not a Horizon registry/`Level`, so
/// the copied `fallOn`/`stepOn` run over this stored-state world and
/// their callbacks come back as ordered effects the caller applies
/// at the landing cell it already knows: the fall damage to feed
/// its living-fall arithmetic (distance and multiplier exactly as
/// Horizon hands `causeFallDamage`; no landing-block table of its
/// own), sounds, the honey entity event, and block writes
/// (farmland trample to dirt, turtle-egg decrement/destroy).
/// Randomness and entity/world facts are the caller's rolls and
/// gates, exactly as on the existing damage paths; `damage_applied`
/// is whether the caller's arithmetic makes this landing hurt
/// (only the honey fall sound reads it, after the damage effect).
#[derive(Clone, Copy, Debug)]
pub struct BedrockLandingFacts {
    /// Sneaking on slime (`isSuppressingBounce`).
    pub suppressing_bounce: bool,
    pub mob_griefing: bool,
    pub under_spawn_protection: bool,
    pub entity_width: f32,
    pub entity_height: f32,
    pub damage_applied: bool,
    /// First `nextFloat` roll (farmland trample, egg-break pitch).
    pub roll_float: f32,
    /// Second `nextFloat` roll, if the reaction asks again.
    pub roll_float_2: f32,
    /// Raw `nextInt` roll; reduced modulo the reaction's bound
    /// (3 falling on eggs, 100 stepping), so 0 breaks an egg with
    /// the vanilla 1-in-bound chance for a uniform roll.
    pub roll_int: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockLandingSound {
    Known(LandingSound),
    /// The landing entity's own fall sound, big or small.
    LivingFall { big: bool },
}
#[derive(Clone, Debug, PartialEq)]
pub enum BedrockLandingEffect {
    Damage {
        owner: DamageSourceOwner,
        kind: LandingDamage,
        distance: f64,
        multiplier: f32,
    },
    EntitySound {
        sound: BedrockLandingSound,
        volume: f32,
        pitch: f32,
    },
    BlockSound {
        sound: LandingSound,
        volume: f32,
        pitch: f32,
    },
    BroadcastEntityEvent(u8),
    /// `Block.pushEntitiesUp(from, to, ..)` at the landing cell,
    /// before the `SetBlock` that follows it.
    PushEntitiesUp { from: String, to: String },
    SetBlock { name: String, flags: u32 },
    DestroyBlock { drops: bool },
    BlockEvent {
        event: LandingEvent,
        name: String,
        with_entity: bool,
    },
    LevelEvent { event: i32, name: String },
}
/// Split `minecraft:name[prop=value,..]` into name and properties.
/// The base, keys, and values are trimmed: embedded state may
/// carry a space after the comma
/// (`[hanging=0, dripstone_thickness=base]`), around the name, or
/// after the closing bracket, and an untrimmed piece would miss
/// the lookup and fall back to the default state (tip / one egg)
/// instead of the written one. The trailing trim must run before
/// stripping `]`, or a space after the bracket glues it onto the
/// last value (`two_egg]`) and invalidates it.
fn parse_bedrock_name(name: &str) -> (&str, Vec<(&str, &str)>) {
    let Some((base, rest)) = name.split_once('[') else {
        return (name.trim(), Vec::new());
    };
    // A malformed property list (missing/extra `]`, trailing
    // junk, a pair without `key=value`, a duplicated key -- a
    // state map holds each property once) yields no properties, so
    // the caller falls back to the default state instead of
    // acting on a half-parsed written state:
    // `[turtle_egg_count=two_egg` must not decrement as if the
    // bracket had closed.
    let malformed = (base.trim(), Vec::new());
    let Some(inner) = rest.trim().strip_suffix(']') else {
        return malformed;
    };
    if inner.contains(['[', ']']) {
        return malformed;
    }
    let mut props = Vec::new();
    if !inner.trim().is_empty() {
        for pair in inner.split(',') {
            let Some((key, value)) = pair.split_once('=') else {
                return malformed;
            };
            let (key, value) = (key.trim(), value.trim());
            // A duplicated key is not a written state: reading
            // the first value while the egg decrement rewrites
            // both would act on a half-parsed state (two eggs
            // written twice decrementing instead of falling
            // back to the one-egg default).
            if key.is_empty() || value.is_empty() || props.iter().any(|(k, _)| *k == key) {
                return malformed;
            }
            props.push((key, value));
        }
    }
    (base.trim(), props)
}
/// Resolve the vanilla landing rule for a Bedrock name. Bare names
/// take the Bedrock default state (pointed dripstone is an upward
/// tip, turtle egg holds one egg); malformed state falls back to
/// the default reaction instead of failing the landing.
fn bedrock_state(name: &str) -> State<String> {
    // Only the dripstone-tip and turtle-egg rules read the
    // embedded properties; every other rule (and the reduction
    // and shelf-mushroom flag) is decided by the base name
    // alone. Extract the base exactly as `parse_bedrock_name`
    // does and parse the property list -- a `Vec` allocation
    // on every mob landing -- only for those two rules below,
    // instead of building and discarding it for ordinary
    // landings on state-carrying blocks.
    let base = name.split_once('[').map_or(name, |(base, _)| base).trim();
    // Canonicalize an empty namespace (`:turtle_egg`) to
    // `minecraft:` so the movement-table reduction lookup and
    // the decremented-egg write name the vanilla block instead
    // of silently reading as a foreign/default block.
    let canonical;
    let base = match base
        .strip_prefix(':')
        .filter(|short| !short.contains(':'))
    {
        Some(short) => {
            canonical = format!("minecraft:{short}");
            &canonical
        }
        None => base,
    };
    let definition = vanilla_definition(base);
    let props = if matches!(
        definition.fall,
        FallDefinition::PointedDripstone | FallDefinition::TurtleEgg
    ) {
        parse_bedrock_name(name).1
    } else {
        Vec::new()
    };
    let prop = |key: &str| {
        props
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
    };
    let shelf_mushroom_bounce = definition.shelf_mushroom_bounce;
    let reduction_override = definition.fall_distance_reduction;
    // By value: the farmland arm moves the base name
    // `vanilla_definition` already allocated instead of cloning
    // it a second time on every farmland landing.
    let rule = match definition.fall {
        FallDefinition::Default => Rule::Default,
        FallDefinition::Hay => Rule::Hay,
        FallDefinition::Honey { volume, pitch } => Rule::Honey { volume, pitch },
        FallDefinition::Slime => Rule::Slime,
        FallDefinition::PowderSnow => Rule::PowderSnow,
        FallDefinition::PointedDripstone => {
            // Absent properties take the Bedrock default state
            // (hanging=0, dripstone_thickness=tip): a partial state
            // like `[hanging=0]` is still an upward tip, while a
            // present-but-invalid property stays non-tip. The
            // default is injected only when neither spelling of
            // the property is present, so it cannot rescue an
            // invalid written value through the fallback above.
            let tip = dripstone_tip(|key| match key {
                "hanging" if prop("vertical_direction").is_none() => {
                    prop("hanging").or(Some("0"))
                }
                "dripstone_thickness" if prop("thickness").is_none() => {
                    prop("dripstone_thickness").or(Some("tip"))
                }
                other => prop(other),
            });
            if tip == Some(true) {
                Rule::DripstoneTip
            } else {
                Rule::Default
            }
        }
        FallDefinition::Farmland { base_block } => Rule::Farmland { base: base_block },
        FallDefinition::TurtleEgg => {
            let eggs = egg_count(prop).unwrap_or(1);
            let remaining = (eggs > 1).then(|| {
                let mut next: Vec<String> = props
                    .iter()
                    .map(|(k, v)| {
                        if *k == "turtle_egg_count" {
                            format!(
                                "turtle_egg_count={}",
                                ["one_egg", "two_egg", "three_egg"][(eggs - 2) as usize]
                            )
                        } else if *k == "eggs" {
                            format!("eggs={}", eggs - 1)
                        } else {
                            format!("{k}={v}")
                        }
                    })
                    .collect();
                if next.is_empty() {
                    next.push(format!(
                        "turtle_egg_count={}",
                        ["one_egg", "two_egg", "three_egg"][(eggs - 2) as usize]
                    ));
                }
                format!("{base}[{}]", next.join(","))
            });
            Rule::TurtleEgg { remaining }
        }
    };
    // Hay/honey/powder-snow/dripstone-tip return from
    // `fall_on_core` before its final cause reads `reduction`
    // (its only reader; bounce/step never read it, as the
    // `bedrock_bounce_on` placeholder already relies on), so
    // the movement-table lookup -- a second scan of the name
    // plus the coefficient match -- was computed and discarded
    // on every such landing. Rules that can reach the final
    // cause (default incl. bed/shelf-mushroom, slime, farmland,
    // turtle egg, non-tip dripstone) keep the lookup, so the
    // movement table stays the reduction's single owner.
    let reduction = if matches!(
        rule,
        Rule::Hay | Rule::Honey { .. } | Rule::PowderSnow | Rule::DripstoneTip
    ) {
        0.0
    } else {
        reduction_override
            .unwrap_or_else(|| bedrock_coefficients(base).fall_distance_reduction)
    };
    State {
        rule,
        reduction,
        shelf_mushroom_bounce,
    }
}
struct BedrockLandingWorld<'a> {
    facts: &'a BedrockLandingFacts,
    /// The written landing-block name, borrowed: the only
    /// effects embedding it (a decrementing egg's block/level
    /// events, farmland's push-up `from`) materialize it when
    /// they are actually emitted, instead of the caller cloning
    /// it into a state string on every such landing -- including
    /// landings where no trample/break happens and the clone was
    /// discarded unread.
    written_name: &'a str,
    float_rolls: u8,
    effects: Vec<BedrockLandingEffect>,
}
impl BedrockLandingWorld<'_> {
    /// Name for a block/level event: the empty placeholder the
    /// fall/step cores receive for the written state resolves
    /// back to the borrowed written name; a real target state
    /// (farmland's dirt) names itself.
    fn effect_name(&self, state: &String) -> String {
        if state.is_empty() {
            self.written_name.to_owned()
        } else {
            state.clone()
        }
    }
}
impl BlockLandingWorld<String> for BedrockLandingWorld<'_> {
    type Error = std::convert::Infallible;
    type DamageSource = (DamageSourceOwner, LandingDamage);
    type Sound = BedrockLandingSound;
    fn is_server_level(&self) -> bool {
        true
    }
    fn is_client_side(&mut self) -> Result<bool, Self::Error> {
        Ok(false)
    }
    fn random_float(&mut self) -> Result<f32, Self::Error> {
        self.float_rolls += 1;
        Ok(if self.float_rolls == 1 {
            self.facts.roll_float
        } else {
            self.facts.roll_float_2
        })
    }
    fn random_int(&mut self, bound: i32) -> Result<i32, Self::Error> {
        Ok(self.facts.roll_int.rem_euclid(bound.max(1)))
    }
    fn under_spawn_protection(&mut self, _position: BlockPos) -> Result<bool, Self::Error> {
        Ok(self.facts.under_spawn_protection)
    }
    fn mob_griefing(&mut self) -> Result<bool, Self::Error> {
        Ok(self.facts.mob_griefing)
    }
    fn entity_dimensions(&self) -> (f32, f32) {
        (self.facts.entity_width, self.facts.entity_height)
    }
    fn suppressing_bounce(&mut self) -> Result<bool, Self::Error> {
        Ok(self.facts.suppressing_bounce)
    }
    fn damage_source(
        &mut self,
        owner: DamageSourceOwner,
        kind: LandingDamage,
    ) -> Result<Self::DamageSource, Self::Error> {
        Ok((owner, kind))
    }
    fn cause_fall_damage(
        &mut self,
        distance: f64,
        multiplier: f32,
        source: Self::DamageSource,
    ) -> Result<bool, Self::Error> {
        self.effects.push(BedrockLandingEffect::Damage {
            owner: source.0,
            kind: source.1,
            distance,
            multiplier,
        });
        Ok(self.facts.damage_applied)
    }
    fn known_sound(&self, sound: LandingSound) -> Self::Sound {
        BedrockLandingSound::Known(sound)
    }
    fn living_fall_sound(&mut self, big: bool) -> Result<Self::Sound, Self::Error> {
        Ok(BedrockLandingSound::LivingFall { big })
    }
    fn entity_sound(
        &mut self,
        sound: Self::Sound,
        volume: f32,
        pitch: f32,
    ) -> Result<(), Self::Error> {
        self.effects.push(BedrockLandingEffect::EntitySound {
            sound,
            volume,
            pitch,
        });
        Ok(())
    }
    fn block_sound(
        &mut self,
        _position: BlockPos,
        sound: Self::Sound,
        volume: f32,
        pitch: f32,
    ) -> Result<(), Self::Error> {
        if let BedrockLandingSound::Known(sound) = sound {
            self.effects.push(BedrockLandingEffect::BlockSound {
                sound,
                volume,
                pitch,
            });
        }
        Ok(())
    }
    fn broadcast_entity_event(&mut self, event: u8) -> Result<(), Self::Error> {
        self.effects
            .push(BedrockLandingEffect::BroadcastEntityEvent(event));
        Ok(())
    }
    fn destroy_block(&mut self, _position: BlockPos, drops: bool) -> Result<bool, Self::Error> {
        self.effects
            .push(BedrockLandingEffect::DestroyBlock { drops });
        Ok(true)
    }
    fn set_block(
        &mut self,
        _position: BlockPos,
        state: &String,
        flags: u32,
    ) -> Result<bool, Self::Error> {
        self.effects.push(BedrockLandingEffect::SetBlock {
            name: state.clone(),
            flags,
        });
        Ok(true)
    }
    fn block_event(
        &mut self,
        event: LandingEvent,
        _position: BlockPos,
        state: &String,
        with_entity: bool,
    ) -> Result<(), Self::Error> {
        let name = self.effect_name(state);
        self.effects.push(BedrockLandingEffect::BlockEvent {
            event,
            name,
            with_entity,
        });
        Ok(())
    }
    fn level_event(
        &mut self,
        event: i32,
        _position: BlockPos,
        state: &String,
    ) -> Result<(), Self::Error> {
        let name = self.effect_name(state);
        self.effects.push(BedrockLandingEffect::LevelEvent { event, name });
        Ok(())
    }
}
/// Horizon `Block.fallOn` for a Bedrock landing block name: ordered
/// effects for the caller to apply at the landing cell.
pub fn bedrock_fall_on(
    name: &str,
    entity: LandingEntityKind,
    distance: f64,
    facts: &BedrockLandingFacts,
) -> Vec<BedrockLandingEffect> {
    let mut world = BedrockLandingWorld {
        facts,
        written_name: name,
        float_rolls: 0,
        effects: Vec::new(),
    };
    let state = bedrock_state(name);
    // Only farmland (push-up `from`) and a decrementing turtle
    // egg (block/level event name) embed the written name in an
    // effect, and the world borrows it for exactly those
    // emissions; the core receives the empty placeholder, which
    // no other path reads (`template_suppressed` and
    // `cancel_farmland_trample` are the defaults here).
    let state_name = String::new();
    let _ = fall_on_core(
        &state,
        &mut world,
        &state_name,
        BlockPos::default(), // origin placeholder; ZERO is test-support-only
        entity,
        distance,
        |world, old, new, _position| {
            let from = world.effect_name(old);
            world.effects.push(BedrockLandingEffect::PushEntitiesUp {
                from,
                to: new.clone(),
            });
            Ok(new.clone())
        },
    );
    world.effects
}
/// Whether `bedrock_fall_on` for this name can consume the caller's
/// rolls (farmland trample, turtle-egg break). Callers gate their
/// RNG on this so ordinary landings do not advance the stream; the
/// landing-rule table stays owned here, not re-listed at call sites.
pub fn bedrock_landing_needs_rolls(name: &str) -> bool {
    // The rule kind depends only on the vanilla definition, so
    // answer from it directly instead of building the full
    // landing state (property list, decremented-egg name,
    // movement-coefficient lookup) on every mob landing just to
    // discard it. `vanilla_definition` reads the same spellings
    // `bedrock_state` resolves (bare, `minecraft:`, and the
    // empty-namespace `:name` it canonicalizes), so the answer
    // is unchanged.
    matches!(
        vanilla_definition(name).fall,
        FallDefinition::Farmland { .. } | FallDefinition::TurtleEgg
    )
}
/// Horizon `Block.bounceOn` (shelf mushroom) for a Bedrock name.
pub fn bedrock_bounce_on(
    name: &str,
    entity: LandingEntityKind,
    facts: &BedrockLandingFacts,
) -> Vec<BedrockLandingEffect> {
    let mut world = BedrockLandingWorld {
        facts,
        // Bounce emits no name-bearing effect.
        written_name: "",
        float_rolls: 0,
        effects: Vec::new(),
    };
    // `bounce_on_core` reads only the shelf-mushroom flag, which
    // `vanilla_definition` decides from the base name alone (the
    // same bare/`minecraft:`/empty-namespace/whitespace spellings
    // `bedrock_state` resolves); building the full state would
    // parse embedded properties, build a decremented-egg name,
    // and look up movement coefficients just to discard them.
    let state = State {
        rule: Rule::Default,
        reduction: 0.0,
        shelf_mushroom_bounce: vanilla_definition(name).shelf_mushroom_bounce,
    };
    let _ = bounce_on_core(
        &state,
        &mut world,
        BlockPos::default(), // origin placeholder; ZERO is test-support-only
        entity,
    );
    world.effects
}
/// Horizon `Block.stepOn` (turtle eggs) for a Bedrock block name.
pub fn bedrock_step_on(
    name: &str,
    entity: LandingEntityKind,
    facts: &BedrockLandingFacts,
) -> Vec<BedrockLandingEffect> {
    let mut world = BedrockLandingWorld {
        facts,
        written_name: name,
        float_rolls: 0,
        effects: Vec::new(),
    };
    // Only turtle eggs react to stepping; answer other blocks
    // from the definition alone instead of building the full
    // landing state (and cloning the name) to discard it, as in
    // `bedrock_landing_needs_rolls`.
    if !matches!(
        vanilla_definition(name).fall,
        FallDefinition::TurtleEgg
    ) {
        return Vec::new();
    }
    let state = bedrock_state(name);
    // As in `bedrock_fall_on`, the world borrows the written
    // name and materializes it only when an egg decrement
    // emits its block/level events.
    let state_name = String::new();
    let _ = step_on_core(
        &state,
        &mut world,
        &state_name,
        BlockPos::default(), // origin placeholder; ZERO is test-support-only
        entity,
    );
    world.effects
}
fn cause<W: BlockLandingWorld<T>, T>(
    world: &mut W,
    owner: DamageSourceOwner,
    kind: LandingDamage,
    distance: f64,
    multiplier: f32,
) -> Result<bool, LandingError<W::Error>> {
    let source = world
        .damage_source(owner, kind)
        .map_err(LandingError::World)?;
    world
        .cause_fall_damage(distance, multiplier, source)
        .map_err(LandingError::World)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vanilla_rules_by_bedrock_name() {
        assert!(matches!(vanilla_definition("minecraft:hay_block").fall, FallDefinition::Hay));
        assert!(matches!(vanilla_definition("slime_block").fall, FallDefinition::Slime));
        assert!(matches!(vanilla_definition("minecraft:turtle_egg").fall, FallDefinition::TurtleEgg));
        assert!(matches!(vanilla_definition("minecraft:slime").fall, FallDefinition::Slime));
        assert!(matches!(vanilla_definition("minecraft:hay_block[axis=y]").fall, FallDefinition::Hay));
        assert!(matches!(vanilla_definition("minecraft:stone").fall, FallDefinition::Default));
    }
    fn facts() -> BedrockLandingFacts {
        BedrockLandingFacts {
            suppressing_bounce: false,
            mob_griefing: true,
            under_spawn_protection: false,
            entity_width: 0.6,
            entity_height: 1.8,
            damage_applied: true,
            roll_float: 0.0,
            roll_float_2: 0.5,
            roll_int: 0,
        }
    }
    fn damage(effects: &[BedrockLandingEffect]) -> (f64, f32) {
        effects
            .iter()
            .find_map(|e| match e {
                BedrockLandingEffect::Damage {
                    distance,
                    multiplier,
                    ..
                } => Some((*distance, *multiplier)),
                _ => None,
            })
            .expect("damage effect")
    }
    #[test]
    fn bedrock_damage_rules_match_horizon_fall_on() {
        let f = facts();
        assert_eq!(
            damage(&bedrock_fall_on("minecraft:hay_block[axis=y]", LandingEntityKind::Player, 23.0, &f)),
            (23.0, 0.2)
        );
        assert_eq!(
            damage(&bedrock_fall_on("minecraft:bed", LandingEntityKind::Player, 10.0, &f)),
            (5.0, 1.0)
        );
        // Bare dripstone is the Bedrock default upward tip.
        assert_eq!(
            damage(&bedrock_fall_on("minecraft:pointed_dripstone", LandingEntityKind::Player, 4.0, &f)),
            (6.5, 2.0)
        );
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:pointed_dripstone[dripstone_thickness=base,hanging=0]",
                LandingEntityKind::Player,
                4.0,
                &f
            )),
            (4.0, 1.0)
        );
        assert_eq!(
            damage(&bedrock_fall_on("minecraft:stone", LandingEntityKind::Living, 10.0, &f)),
            (10.0, 1.0)
        );
        // Coloured Java beds halve through the movement table too.
        assert_eq!(
            damage(&bedrock_fall_on("minecraft:white_bed", LandingEntityKind::Player, 10.0, &f)),
            (5.0, 1.0)
        );
        // Partial dripstone state: absent props are the defaults.
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:pointed_dripstone[hanging=0]",
                LandingEntityKind::Player,
                4.0,
                &f
            )),
            (6.5, 2.0)
        );
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:pointed_dripstone[dripstone_thickness=tip]",
                LandingEntityKind::Player,
                4.0,
                &f
            )),
            (6.5, 2.0)
        );
        // A space after the comma must not hide the written
        // thickness behind the default tip.
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:pointed_dripstone[hanging=0, dripstone_thickness=base]",
                LandingEntityKind::Player,
                4.0,
                &f
            )),
            (4.0, 1.0)
        );
        // An invalid Java spelling must not shadow the valid
        // Bedrock one: both of these are still upward tips.
        for name in [
            "minecraft:pointed_dripstone[thickness=banana,dripstone_thickness=tip,hanging=0]",
            "minecraft:pointed_dripstone[vertical_direction=banana,hanging=0,dripstone_thickness=tip]",
        ] {
            assert_eq!(
                damage(&bedrock_fall_on(name, LandingEntityKind::Player, 4.0, &f)),
                (6.5, 2.0),
                "{name}"
            );
        }
        // But a present-but-invalid property with no valid
        // spelling stays non-tip; the injected default must not
        // rescue it.
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:pointed_dripstone[thickness=banana,hanging=0]",
                LandingEntityKind::Player,
                4.0,
                &f
            )),
            (4.0, 1.0)
        );
        // Sneaking suppresses the slime bounce and falls through
        // to `Block.fallOn`: normal fall damage (multiplier 1),
        // not immunity. Unsuppressed, Horizon still calls
        // causeFallDamage with multiplier 0.
        let sneaking = BedrockLandingFacts {
            suppressing_bounce: true,
            ..f
        };
        assert_eq!(
            bedrock_fall_on("minecraft:slime_block", LandingEntityKind::Player, 30.0, &sneaking),
            [BedrockLandingEffect::Damage {
                owner: DamageSourceOwner::Entity,
                kind: LandingDamage::Fall,
                distance: 30.0,
                multiplier: 1.0,
            }]
        );
        // Same for the Bedrock `slime` spelling.
        assert_eq!(
            damage(&bedrock_fall_on("minecraft:slime", LandingEntityKind::Player, 12.0, &sneaking)),
            (12.0, 1.0)
        );
        assert_eq!(
            damage(&bedrock_fall_on("minecraft:slime_block", LandingEntityKind::Player, 30.0, &f)),
            (30.0, 0.0)
        );
    }
    #[test]
    fn bedrock_shelf_mushroom_bounce_sound() {
        let f = facts();
        assert_eq!(
            bedrock_bounce_on("minecraft:shelf_mushroom", LandingEntityKind::Player, &f),
            [BedrockLandingEffect::BlockSound {
                sound: LandingSound::ShelfMushroomBounce,
                volume: 1.0,
                pitch: 1.0,
            }]
        );
        assert!(bedrock_bounce_on("minecraft:shelf_mushroom", LandingEntityKind::Item, &f)
            .is_empty());
        assert!(bedrock_bounce_on("minecraft:stone", LandingEntityKind::Player, &f).is_empty());
    }
    #[test]
    fn bedrock_honey_and_powder_snow_effects() {
        let f = facts();
        let honey = bedrock_fall_on("minecraft:honey_block", LandingEntityKind::Player, 23.0, &f);
        assert_eq!(
            honey,
            [
                BedrockLandingEffect::EntitySound {
                    sound: BedrockLandingSound::Known(LandingSound::HoneySlide),
                    volume: 1.0,
                    pitch: 1.0,
                },
                BedrockLandingEffect::BroadcastEntityEvent(54),
                BedrockLandingEffect::Damage {
                    owner: DamageSourceOwner::Level,
                    kind: LandingDamage::Fall,
                    distance: 23.0,
                    multiplier: 0.2,
                },
                BedrockLandingEffect::EntitySound {
                    sound: BedrockLandingSound::Known(LandingSound::HoneyFall),
                    volume: 0.5,
                    pitch: 0.75,
                },
            ]
        );
        let snow = bedrock_fall_on("minecraft:powder_snow", LandingEntityKind::Living, 8.0, &f);
        assert_eq!(
            snow,
            [BedrockLandingEffect::EntitySound {
                sound: BedrockLandingSound::LivingFall { big: true },
                volume: 1.0,
                pitch: 1.0,
            }]
        );
        assert!(bedrock_fall_on("minecraft:powder_snow", LandingEntityKind::Living, 3.0, &f)
            .is_empty());
        // Below 7 the small fall sound plays; a NaN distance meets
        // neither vanilla threshold and stays silent.
        assert_eq!(
            bedrock_fall_on("minecraft:powder_snow", LandingEntityKind::Living, 6.9, &f),
            [BedrockLandingEffect::EntitySound {
                sound: BedrockLandingSound::LivingFall { big: false },
                volume: 1.0,
                pitch: 1.0,
            }]
        );
        assert!(
            bedrock_fall_on("minecraft:powder_snow", LandingEntityKind::Living, f64::NAN, &f)
                .is_empty()
        );
    }
    #[test]
    fn bedrock_farmland_trample_writes_dirt_after_push_up() {
        let f = facts();
        let effects =
            bedrock_fall_on("minecraft:farmland[moisturized_amount=7]", LandingEntityKind::Player, 2.0, &f);
        assert_eq!(
            effects,
            [
                BedrockLandingEffect::PushEntitiesUp {
                    from: "minecraft:farmland[moisturized_amount=7]".into(),
                    to: "minecraft:dirt".into(),
                },
                BedrockLandingEffect::SetBlock {
                    name: "minecraft:dirt".into(),
                    flags: 3,
                },
                BedrockLandingEffect::BlockEvent {
                    event: LandingEvent::BlockChange,
                    name: "minecraft:dirt".into(),
                    with_entity: true,
                },
                BedrockLandingEffect::Damage {
                    owner: DamageSourceOwner::Entity,
                    kind: LandingDamage::Fall,
                    distance: 2.0,
                    multiplier: 1.0,
                },
            ]
        );
        // A small entity (volume <= 0.512) never tramples.
        let small = BedrockLandingFacts {
            entity_width: 0.3,
            entity_height: 0.5,
            ..f
        };
        assert_eq!(
            bedrock_fall_on("minecraft:farmland", LandingEntityKind::Living, 9.0, &small).len(),
            1
        );
        // Roll at/above distance - 0.5 keeps the farmland.
        let lucky = BedrockLandingFacts {
            roll_float: 0.9,
            ..f
        };
        assert_eq!(
            bedrock_fall_on("minecraft:farmland", LandingEntityKind::Player, 1.2, &lucky).len(),
            1
        );
    }
    #[test]
    fn bedrock_turtle_egg_fall_and_step() {
        let f = facts();
        let fall = bedrock_fall_on(
            "minecraft:turtle_egg[turtle_egg_count=two_egg,cracked_state=no_cracks]",
            LandingEntityKind::Player,
            5.0,
            &f,
        );
        assert!(fall.contains(&BedrockLandingEffect::SetBlock {
            name: "minecraft:turtle_egg[turtle_egg_count=one_egg,cracked_state=no_cracks]".into(),
            flags: 2,
        }));
        assert_eq!(damage(&fall), (5.0, 1.0));
        // Zombies never break eggs by falling; turtles/bats never
        // break them by stepping. One egg stepped on is destroyed.
        assert_eq!(
            bedrock_fall_on("minecraft:turtle_egg", LandingEntityKind::Zombie, 5.0, &f).len(),
            1
        );
        assert!(bedrock_step_on("minecraft:turtle_egg", LandingEntityKind::Turtle, &f).is_empty());
        let step = bedrock_step_on(
            "minecraft:turtle_egg[turtle_egg_count=one_egg]",
            LandingEntityKind::Player,
            &f,
        );
        assert!(step.contains(&BedrockLandingEffect::DestroyBlock { drops: false }));
        // Both count spellings present: both decrement, so the
        // remaining state cannot re-read as the old count.
        let both = bedrock_fall_on(
            "minecraft:turtle_egg[eggs=2,turtle_egg_count=two_egg]",
            LandingEntityKind::Player,
            5.0,
            &f,
        );
        assert!(both.contains(&BedrockLandingEffect::SetBlock {
            name: "minecraft:turtle_egg[eggs=1,turtle_egg_count=one_egg]".into(),
            flags: 2,
        }));
        // An out-of-range `eggs` must not shadow the valid Bedrock
        // count: two eggs decrement to one, not destroy outright.
        let shadowed = bedrock_fall_on(
            "minecraft:turtle_egg[eggs=9,turtle_egg_count=two_egg]",
            LandingEntityKind::Player,
            5.0,
            &f,
        );
        assert!(shadowed.contains(&BedrockLandingEffect::SetBlock {
            name: "minecraft:turtle_egg[eggs=1,turtle_egg_count=one_egg]".into(),
            flags: 2,
        }));
        assert!(!shadowed.contains(&BedrockLandingEffect::DestroyBlock { drops: false }));
        // A space after the comma must not hide the egg count
        // behind the one-egg default and destroy the block.
        let spaced = bedrock_fall_on(
            "minecraft:turtle_egg[cracked_state=no_cracks, turtle_egg_count=two_egg]",
            LandingEntityKind::Player,
            5.0,
            &f,
        );
        assert!(spaced.contains(&BedrockLandingEffect::SetBlock {
            name: "minecraft:turtle_egg[cracked_state=no_cracks,turtle_egg_count=one_egg]".into(),
            flags: 2,
        }));
        assert!(!spaced.contains(&BedrockLandingEffect::DestroyBlock { drops: false }));
        assert!(bedrock_landing_needs_rolls("minecraft:farmland"));
        assert!(bedrock_landing_needs_rolls("minecraft:turtle_egg"));
        assert!(!bedrock_landing_needs_rolls("minecraft:stone"));
        // Careful (sneaking) stepping never breaks an egg, even
        // on a breaking roll.
        let sneaking = BedrockLandingFacts {
            suppressing_bounce: true,
            ..f
        };
        assert!(bedrock_step_on("minecraft:turtle_egg", LandingEntityKind::Player, &sneaking)
            .is_empty());
        // Step roll other than 0 in 100 keeps the egg.
        let careful = BedrockLandingFacts { roll_int: 7, ..f };
        assert!(bedrock_step_on("minecraft:turtle_egg", LandingEntityKind::Player, &careful)
            .is_empty());
        // Default `stepOn` is a no-op on other blocks.
        assert!(bedrock_step_on("minecraft:stone", LandingEntityKind::Player, &f).is_empty());
    }
    #[test]
    fn bedrock_empty_namespace_names_resolve_as_minecraft() {
        // `:name` is Horizon's empty-namespace spelling of the
        // vanilla block (the registry-definition resolution in
        // this file already reads it that way); it must not fall
        // back to the default reaction, lose the bed reduction,
        // or write the decremented egg under the empty namespace.
        // A foreign namespace stays an ordinary landing block.
        let f = facts();
        assert!(bedrock_landing_needs_rolls(":farmland"));
        assert!(!bedrock_landing_needs_rolls("mod:farmland"));
        assert!(bedrock_fall_on(":honey_block", LandingEntityKind::Player, 23.0, &f)
            .contains(&BedrockLandingEffect::BroadcastEntityEvent(54)));
        assert_eq!(
            damage(&bedrock_fall_on(":bed", LandingEntityKind::Player, 10.0, &f)),
            (5.0, 1.0)
        );
        let egg = bedrock_fall_on(
            ":turtle_egg[turtle_egg_count=two_egg]",
            LandingEntityKind::Player,
            5.0,
            &f,
        );
        assert!(egg.contains(&BedrockLandingEffect::SetBlock {
            name: "minecraft:turtle_egg[turtle_egg_count=one_egg]".into(),
            flags: 2,
        }));
        assert!(!egg.contains(&BedrockLandingEffect::DestroyBlock { drops: false }));
        assert_eq!(
            damage(&bedrock_fall_on("mod:hay_block", LandingEntityKind::Player, 10.0, &f)),
            (10.0, 1.0)
        );
    }
    #[test]
    fn bedrock_whitespace_around_name_and_state_still_resolves() {
        // Formatting spaces are not identity: around the name,
        // before `[`, or after `]` they must not lose the
        // reaction, the bed reduction, or the written state
        // (a space after `]` used to glue the bracket onto the
        // last value, so two eggs read as the one-egg default
        // and were destroyed instead of decremented, and a
        // dripstone base read as the default tip).
        let f = facts();
        assert!(bedrock_landing_needs_rolls(" minecraft:farmland "));
        assert!(bedrock_landing_needs_rolls(
            "minecraft:turtle_egg[turtle_egg_count=two_egg] "
        ));
        assert!(!bedrock_landing_needs_rolls("mod:farmland"));
        assert!(!bedrock_landing_needs_rolls("::farmland"));
        assert!(!bedrock_landing_needs_rolls("minecraft:hay_block"));
        assert_eq!(
            damage(&bedrock_fall_on(" minecraft:hay_block ", LandingEntityKind::Player, 23.0, &f)),
            (23.0, 0.2)
        );
        assert_eq!(
            damage(&bedrock_fall_on(" :bed ", LandingEntityKind::Player, 10.0, &f)),
            (5.0, 1.0)
        );
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:pointed_dripstone[hanging=0,dripstone_thickness=base] ",
                LandingEntityKind::Player,
                4.0,
                &f
            )),
            (4.0, 1.0)
        );
        let egg = bedrock_fall_on(
            " minecraft:turtle_egg [turtle_egg_count=two_egg] ",
            LandingEntityKind::Player,
            5.0,
            &f,
        );
        assert!(egg.contains(&BedrockLandingEffect::SetBlock {
            name: "minecraft:turtle_egg[turtle_egg_count=one_egg]".into(),
            flags: 2,
        }));
        assert!(!egg.contains(&BedrockLandingEffect::DestroyBlock { drops: false }));
        assert_eq!(
            bedrock_bounce_on(" minecraft:shelf_mushroom ", LandingEntityKind::Player, &f),
            [BedrockLandingEffect::BlockSound {
                sound: LandingSound::ShelfMushroomBounce,
                volume: 1.0,
                pitch: 1.0,
            }]
        );
    }
    #[test]
    fn bedrock_name_only_rules_ignore_embedded_properties() {
        // Only dripstone/turtle-egg read the embedded state;
        // every other landing rule is name-only, so a written
        // (even malformed) property list must change nothing:
        // the bracketed spelling yields exactly the bare
        // spelling's effects. This locks the lazy property
        // parse in `bedrock_state` to the old eager semantics.
        let f = facts();
        for (bare, bracketed, distance) in [
            ("minecraft:hay_block", "minecraft:hay_block[axis=banana,=,]", 23.0),
            ("minecraft:honey_block", "minecraft:honey_block[foo=bar]", 23.0),
            ("minecraft:slime_block", "minecraft:slime_block[foo=bar]", 30.0),
            ("minecraft:powder_snow", "minecraft:powder_snow[foo=bar]", 8.0),
            ("minecraft:stone", "minecraft:stone[foo=bar]", 10.0),
            // The bed reduction is name-only too.
            ("minecraft:bed", "minecraft:bed[occupied=1]", 10.0),
        ] {
            assert_eq!(
                bedrock_fall_on(bracketed, LandingEntityKind::Player, distance, &f),
                bedrock_fall_on(bare, LandingEntityKind::Player, distance, &f),
                "{bracketed}"
            );
        }
        // Farmland tramples whatever its moisture spelling says;
        // only the push-up's `from` keeps the written name.
        let trample = bedrock_fall_on(
            "minecraft:farmland[moisturized_amount=banana]",
            LandingEntityKind::Player,
            2.0,
            &f,
        );
        assert!(trample.contains(&BedrockLandingEffect::SetBlock {
            name: "minecraft:dirt".into(),
            flags: 3,
        }));
        assert_eq!(
            bedrock_bounce_on("minecraft:shelf_mushroom[foo=bar]", LandingEntityKind::Player, &f),
            bedrock_bounce_on("minecraft:shelf_mushroom", LandingEntityKind::Player, &f)
        );
        // The two property-reading rules still parse their state.
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:pointed_dripstone[hanging=0,dripstone_thickness=base]",
                LandingEntityKind::Player,
                4.0,
                &f
            )),
            (4.0, 1.0)
        );
        assert!(bedrock_fall_on(
            "minecraft:turtle_egg[turtle_egg_count=two_egg]",
            LandingEntityKind::Player,
            5.0,
            &f,
        )
        .contains(&BedrockLandingEffect::SetBlock {
            name: "minecraft:turtle_egg[turtle_egg_count=one_egg]".into(),
            flags: 2,
        }));
    }
    #[test]
    fn registry_definitions_resolve_bare_and_empty_namespace_keys() {
        use horizon_core::nbt::Tag;
        // An exact bare `stone` block sits beside `minecraft:stone`:
        // the bare key must name the exact block, the
        // empty-namespace key the vanilla one, and a bare
        // `hay_block` key must override the vanilla hay rule
        // instead of passing the unknown check and being ignored.
        let names = ["minecraft:hay_block", "minecraft:stone", "stone"];
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(
                    names
                        .iter()
                        .map(|name| Tag::String((*name).into()))
                        .collect(),
                ),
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
        let definition = |fall| LandingDefinition {
            fall,
            shelf_mushroom_bounce: false,
            fall_distance_reduction: None,
        };
        let definitions = BTreeMap::from([
            ("hay_block".to_string(), definition(FallDefinition::Default)),
            (":stone".to_string(), definition(FallDefinition::Hay)),
            ("stone".to_string(), definition(FallDefinition::Slime)),
        ]);
        let landing = BlockLandingRegistry::build(&registry, &definitions, |_| Ok(0.0)).unwrap();
        assert!(matches!(landing.states[0].rule, Rule::Default));
        assert!(matches!(landing.states[1].rule, Rule::Hay));
        assert!(matches!(landing.states[2].rule, Rule::Slime));
        // An exact-name key wins over a bare alias for the same block.
        let definitions = BTreeMap::from([
            ("hay_block".to_string(), definition(FallDefinition::Default)),
            (
                "minecraft:hay_block".to_string(),
                definition(FallDefinition::Slime),
            ),
        ]);
        let landing = BlockLandingRegistry::build(&registry, &definitions, |_| Ok(0.0)).unwrap();
        assert!(matches!(landing.states[0].rule, Rule::Slime));
        // Unknown keys still fail the build.
        let definitions = BTreeMap::from([(
            "no_such_block".to_string(),
            definition(FallDefinition::Default),
        )]);
        assert!(BlockLandingRegistry::build(&registry, &definitions, |_| Ok(0.0)).is_err());
    }
    #[test]
    fn bedrock_bounce_and_step_fast_paths_match_full_state() {
        // Bounce reads only the shelf flag and step only the egg
        // rule, so both answer non-reacting blocks from the
        // definition alone; every spelling the full state
        // resolved must keep its answer, and reacting blocks
        // must keep their exact effects, including the written
        // name in a decrementing egg's events (the fall/step
        // name clone is now skipped only where no effect can
        // embed it).
        let f = facts();
        for name in [
            "minecraft:shelf_mushroom",
            "shelf_mushroom",
            ":shelf_mushroom",
            " minecraft:shelf_mushroom[foo=bar] ",
        ] {
            assert_eq!(
                bedrock_bounce_on(name, LandingEntityKind::Player, &f),
                [BedrockLandingEffect::BlockSound {
                    sound: LandingSound::ShelfMushroomBounce,
                    volume: 1.0,
                    pitch: 1.0,
                }],
                "{name}"
            );
        }
        for name in [
            "mod:shelf_mushroom",
            "::shelf_mushroom",
            "minecraft:turtle_egg[turtle_egg_count=two_egg]",
            "minecraft:farmland",
            "minecraft:pointed_dripstone[hanging=0,dripstone_thickness=tip]",
        ] {
            assert!(
                bedrock_bounce_on(name, LandingEntityKind::Player, &f).is_empty(),
                "{name}"
            );
            assert!(
                bedrock_step_on(name, LandingEntityKind::Player, &f).is_empty(),
                "{name}"
            );
        }
        let written = "minecraft:turtle_egg[turtle_egg_count=two_egg]";
        for effects in [
            bedrock_step_on(written, LandingEntityKind::Player, &f),
            bedrock_fall_on(written, LandingEntityKind::Player, 5.0, &f),
        ] {
            assert!(effects.contains(&BedrockLandingEffect::SetBlock {
                name: "minecraft:turtle_egg[turtle_egg_count=one_egg]".into(),
                flags: 2,
            }));
            assert!(effects.contains(&BedrockLandingEffect::BlockEvent {
                event: LandingEvent::BlockDestroy,
                name: written.into(),
                with_entity: false,
            }));
            assert!(effects.contains(&BedrockLandingEffect::LevelEvent {
                event: 2001,
                name: written.into(),
            }));
        }
        // A non-name-embedding fall reaction is unchanged.
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:hay_block[axis=y]",
                LandingEntityKind::Player,
                23.0,
                &f
            )),
            (23.0, 0.2)
        );
    }
    #[test]
    fn bedrock_malformed_state_falls_back_to_default_state() {
        // `bedrock_state` promises malformed state falls back to
        // the default reaction (one egg, upward dripstone tip)
        // instead of acting on a half-parsed written state: a
        // missing/extra `]`, trailing junk, or a pair without
        // `key=value` must not decrement two eggs or read a
        // hanging dripstone.
        let f = facts();
        for name in [
            "minecraft:turtle_egg[turtle_egg_count=two_egg",
            "minecraft:turtle_egg[turtle_egg_count=two_egg]]",
            "minecraft:turtle_egg[turtle_egg_count=two_egg]extra",
            "minecraft:turtle_egg[foo,turtle_egg_count=two_egg]",
            "minecraft:turtle_egg[turtle_egg_count=two_egg,]",
            // A duplicated key is not a written state either:
            // identical or conflicting, it must not decrement
            // (or keep the first count) as if well-formed.
            "minecraft:turtle_egg[turtle_egg_count=two_egg,turtle_egg_count=two_egg]",
            "minecraft:turtle_egg[turtle_egg_count=two_egg,turtle_egg_count=four_egg]",
            "minecraft:turtle_egg[eggs=2,eggs=4]",
        ] {
            let effects = bedrock_fall_on(name, LandingEntityKind::Player, 5.0, &f);
            assert!(
                effects.contains(&BedrockLandingEffect::DestroyBlock { drops: false }),
                "{name}: {effects:?}"
            );
            assert!(
                !effects
                    .iter()
                    .any(|e| matches!(e, BedrockLandingEffect::SetBlock { .. })),
                "{name}: {effects:?}"
            );
        }
        // Malformed hanging dripstone reads as the default tip;
        // the well-formed spelling still reads as hanging.
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:pointed_dripstone[hanging=1,dripstone_thickness=tip",
                LandingEntityKind::Player,
                4.0,
                &f
            )),
            (6.5, 2.0)
        );
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:pointed_dripstone[hanging=1,dripstone_thickness=tip]",
                LandingEntityKind::Player,
                4.0,
                &f
            )),
            (4.0, 1.0)
        );
        // A duplicated dripstone property likewise reads as
        // the default tip, not the first written direction.
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:pointed_dripstone[hanging=1,hanging=1,dripstone_thickness=tip]",
                LandingEntityKind::Player,
                4.0,
                &f
            )),
            (6.5, 2.0)
        );
        // Well-formed two eggs still decrement to one.
        assert!(bedrock_fall_on(
            "minecraft:turtle_egg[turtle_egg_count=two_egg]",
            LandingEntityKind::Player,
            5.0,
            &f
        )
        .contains(&BedrockLandingEffect::SetBlock {
            name: "minecraft:turtle_egg[turtle_egg_count=one_egg]".into(),
            flags: 2,
        }));
    }
    #[test]
    fn bedrock_state_builds_only_what_fall_on_reads() {
        // `bedrock_state` no longer looks up the movement-table
        // reduction for rules that return before reading it, and
        // moves (not clones) the farmland base name. The
        // placeholder must stay unread: every early-return
        // reaction keeps its exact effects, and every rule that
        // reaches the final cause keeps its table reduction --
        // bed and shelf mushroom halve the distance, the rest
        // keep it whole.
        let f = facts();
        for name in [
            "minecraft:hay_block",
            "minecraft:honey_block",
            "minecraft:powder_snow",
            "minecraft:pointed_dripstone",
        ] {
            assert_eq!(bedrock_state(name).reduction, 0.0, "{name}");
        }
        assert_eq!(
            damage(&bedrock_fall_on("minecraft:hay_block", LandingEntityKind::Player, 23.0, &f)),
            (23.0, 0.2)
        );
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:honey_block",
                LandingEntityKind::Player,
                23.0,
                &f
            )),
            (23.0, 0.2)
        );
        assert_eq!(
            bedrock_fall_on("minecraft:powder_snow", LandingEntityKind::Living, 8.0, &f),
            [BedrockLandingEffect::EntitySound {
                sound: BedrockLandingSound::LivingFall { big: true },
                volume: 1.0,
                pitch: 1.0,
            }]
        );
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:pointed_dripstone",
                LandingEntityKind::Player,
                4.0,
                &f
            )),
            (6.5, 2.0)
        );
        // Reduction readers keep the movement-table lookup.
        assert_eq!(bedrock_state("minecraft:bed").reduction, 0.5);
        assert_eq!(bedrock_state("minecraft:shelf_mushroom").reduction, 0.5);
        assert_eq!(
            damage(&bedrock_fall_on("minecraft:bed", LandingEntityKind::Player, 10.0, &f)),
            (5.0, 1.0)
        );
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:shelf_mushroom",
                LandingEntityKind::Player,
                10.0,
                &f
            )),
            (5.0, 1.0)
        );
        // Non-tip dripstone is a default landing: whole distance.
        assert_eq!(
            damage(&bedrock_fall_on(
                "minecraft:pointed_dripstone[hanging=1,dripstone_thickness=tip]",
                LandingEntityKind::Player,
                4.0,
                &f
            )),
            (4.0, 1.0)
        );
        // The moved farmland base still tramples to dirt.
        assert!(bedrock_fall_on("minecraft:farmland", LandingEntityKind::Player, 2.0, &f)
            .contains(&BedrockLandingEffect::SetBlock {
                name: "minecraft:dirt".into(),
                flags: 3,
            }));
    }
    #[test]
    fn bedrock_written_name_materializes_only_in_emitted_effects() {
        // The fall/step cores receive an empty placeholder for
        // the written state and the world borrows the written
        // name, materializing it only into effects that embed
        // it. The full ordered effect lists must be exactly the
        // pre-borrow ones: the written name (never the empty
        // placeholder) in a decrementing egg's block/level
        // events, and no name-bearing effect at all when the
        // reaction does not fire.
        let f = facts();
        let written = "minecraft:turtle_egg[turtle_egg_count=two_egg]";
        let egg_effects = [
            BedrockLandingEffect::BlockSound {
                sound: LandingSound::TurtleEggBreak,
                volume: 0.7,
                pitch: 0.9,
            },
            BedrockLandingEffect::SetBlock {
                name: "minecraft:turtle_egg[turtle_egg_count=one_egg]".into(),
                flags: 2,
            },
            BedrockLandingEffect::BlockEvent {
                event: LandingEvent::BlockDestroy,
                name: written.into(),
                with_entity: false,
            },
            BedrockLandingEffect::LevelEvent {
                event: 2001,
                name: written.into(),
            },
        ];
        assert_eq!(
            bedrock_step_on(written, LandingEntityKind::Player, &f),
            egg_effects
        );
        let mut fall_effects = egg_effects.to_vec();
        fall_effects.push(BedrockLandingEffect::Damage {
            owner: DamageSourceOwner::Entity,
            kind: LandingDamage::Fall,
            distance: 5.0,
            multiplier: 1.0,
        });
        assert_eq!(
            bedrock_fall_on(written, LandingEntityKind::Player, 5.0, &f),
            fall_effects
        );
        // Non-firing reactions emit only the final damage: a
        // zombie on two eggs and a too-small entity on farmland
        // (the landings whose written-name clone was discarded).
        let damage_only = [BedrockLandingEffect::Damage {
            owner: DamageSourceOwner::Entity,
            kind: LandingDamage::Fall,
            distance: 5.0,
            multiplier: 1.0,
        }];
        assert_eq!(
            bedrock_fall_on(written, LandingEntityKind::Zombie, 5.0, &f),
            damage_only
        );
        let small = BedrockLandingFacts {
            entity_width: 0.3,
            entity_height: 0.5,
            ..f
        };
        assert_eq!(
            bedrock_fall_on("minecraft:farmland", LandingEntityKind::Living, 5.0, &small),
            damage_only
        );
    }
}
