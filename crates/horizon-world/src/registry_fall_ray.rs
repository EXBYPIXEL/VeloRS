//! Fall-reset rays bound to registered interactions, fluid states and live queries.
//!
//! Horizon copy: `FallRayRegistry` + `fall_reset_ray` bind the
//! `FALLDAMAGE_RESETTING` block mode and `WATER` fluid mode of
//! `Entity.move`'s fall-reset ray to a block registry (tag snapshot,
//! portal identities, fluid states, interaction shapes).
//!
//! Bedrock harmonization: the live Bedrock server samples name-only
//! cells (no `InteractionShapes` registry binding reaches the player
//! fall path), so `bedrock_is_fall_reset_block` is the plain-name form
//! of the same verdict -- the `minecraft:fall_damage_resetting` tag
//! members, the climbable tag (owned by `climbing`), the fluid family
//! (owned by `entity_fluid::bedrock_fluid_state`: water/lava, their
//! flowing spellings and the source-water plants) and slime block,
//! whose `fallOn` bounce resets the fall on landing. Bare,
//! `minecraft:`-namespaced and state-carrying (`kelp[age=25]`)
//! spellings all read by short name, matching the Bedrock cell
//! sampler; a foreign namespace is never guessed (the same name
//! contract as `entity_fluid::bedrock_fluid_state`), so an addon
//! block that merely shares a vanilla short name does not reset
//! a fall. The registry-bound ray above stays the owner once a
//! registry binding reaches production; its tag/portal matching
//! accepts the same bare spellings.
use crate::{
    compression::invalid,
    entity_obstruction::EntityIdentity,
    fluid::{FluidHeightWorld, FluidKind, FluidState},
    fluid_shape::FluidShapeCache,
    interaction_shapes::InteractionShapes,
    registry::BlockStateId,
    world_ray::{
        self, FallResetWorld, RayBlockMode, RayError, RayFluidMode, RayResult, RayWorld,
        ResetPortal,
    },
};
use horizon_core::{
    geometry::{Vec3, VoxelShape},
    position::BlockPos,
};
use std::{collections::BTreeSet, fmt, io};
#[derive(Clone, Copy)]
struct State {
    reset: bool,
    portal: Option<ResetPortal>,
    fluid: FluidState,
}
pub struct FallRayRegistry<'s, 'r> {
    interactions: &'s InteractionShapes<'r>,
    states: Vec<State>,
    // The water tag's fluid kinds themselves, not a vanilla mask:
    // a mod fluid's `FluidKind::mask` is 0, so a mask would accept
    // it into the tag and then never match it in the ray.
    water: Vec<FluidKind>,
}
impl<'s, 'r> FallRayRegistry<'s, 'r> {
    /// Tags are resolved snapshots; build a new binding after a tag reload.
    pub fn new(
        interactions: &'s InteractionShapes<'r>,
        reset_blocks: &BTreeSet<String>,
        water_fluids: &BTreeSet<String>,
    ) -> io::Result<Self> {
        let registry = interactions.registry();
        // Tag snapshots may carry bare Bedrock spellings (`cobweb`)
        // beside the registry's namespaced ids (`minecraft:cobweb`);
        // both name the same member.
        let known = |name: &str| {
            registry.default_state(name).is_some()
                || bedrock_bare(name).is_some_and(|bare| {
                    registry
                        .default_state(&format!(
                            "minecraft:{}",
                            bare.to_ascii_lowercase()
                        ))
                        .is_some()
                })
        };
        if reset_blocks.iter().any(|name| !known(name)) {
            return Err(invalid("unknown fall-reset block tag member"));
        }
        let reset_short: BTreeSet<String> = reset_blocks
            .iter()
            .filter_map(|name| bedrock_bare(name))
            .map(str::to_ascii_lowercase)
            .collect();
        let mut water: Vec<FluidKind> = Vec::new();
        for name in water_fluids {
            let kind = FluidKind::from_name(name)
                .or_else(|| {
                    bedrock_bare(name).and_then(|bare| {
                        FluidKind::from_name(&format!(
                            "minecraft:{}",
                            bare.to_ascii_lowercase()
                        ))
                    })
                })
                .filter(|kind| *kind != FluidKind::Empty)
                .ok_or_else(|| invalid("unknown water fluid tag member"))?;
            if !water.contains(&kind) {
                water.push(kind);
            }
        }
        let mut states = Vec::with_capacity(registry.len());
        for i in 0..registry.len() {
            let state = registry
                .state(BlockStateId(i as u32))
                .ok_or_else(|| invalid("ray block state outside registry"))?;
            states.push(State {
                reset: reset_blocks.contains(&state.name)
                    || bedrock_bare(&state.name).is_some_and(|bare| {
                        reset_short.contains(&bare.to_ascii_lowercase())
                    }),
                portal: bedrock_reset_portal(&state.name),
                fluid: FluidState::from_block(state)?,
            });
        }
        Ok(Self {
            interactions,
            states,
            water,
        })
    }
    fn state(&self, id: BlockStateId) -> io::Result<State> {
        self.states
            .get(id.0 as usize)
            .copied()
            .ok_or_else(|| invalid("ray block state outside registry"))
    }
    pub fn fluid_for_block(&self, id: BlockStateId) -> io::Result<FluidState> {
        Ok(self.state(id)?.fluid)
    }
}
pub trait FallRayWorld {
    type Error;
    fn block_state(&mut self, p: BlockPos) -> Result<BlockStateId, Self::Error>;
    fn fluid_state(&mut self, p: BlockPos) -> Result<FluidState, Self::Error>;
    fn is_server_level(&self) -> bool;
    fn entity_is_player(&mut self, e: EntityIdentity) -> Result<bool, Self::Error>;
    fn players_nether_portal_delay(&mut self) -> Result<i32, Self::Error>;
}
#[derive(Debug)]
pub enum FallRayError<E> {
    Data(io::Error),
    World(E),
}
impl<E: fmt::Display> fmt::Display for FallRayError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Data(e) => e.fmt(f),
            Self::World(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for FallRayError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Data(e) => Some(e),
            Self::World(e) => Some(e),
        }
    }
}
struct Bound<'a, 's, 'r, W> {
    registry: &'a FallRayRegistry<'s, 'r>,
    cache: &'a mut FluidShapeCache,
    entity: Option<EntityIdentity>,
    world: &'a mut W,
}
impl<W: FallRayWorld> FallResetWorld for Bound<'_, '_, '_, W> {
    type Error = FallRayError<W::Error>;
    type Block = BlockStateId;
    fn fall_reset_tag(&mut self, s: BlockStateId) -> Result<bool, Self::Error> {
        Ok(self.registry.state(s).map_err(FallRayError::Data)?.reset)
    }
    fn entity_is_player(&mut self, e: EntityIdentity) -> Result<bool, Self::Error> {
        self.world.entity_is_player(e).map_err(FallRayError::World)
    }
    fn is_portal(&mut self, s: BlockStateId, p: ResetPortal) -> Result<bool, Self::Error> {
        Ok(self.registry.state(s).map_err(FallRayError::Data)?.portal == Some(p))
    }
    fn is_server_level(&self) -> bool {
        self.world.is_server_level()
    }
    fn players_nether_portal_delay(&mut self) -> Result<i32, Self::Error> {
        self.world
            .players_nether_portal_delay()
            .map_err(FallRayError::World)
    }
}
struct Height<'a, W>(&'a mut W);
impl<W: FallRayWorld> FluidHeightWorld for Height<'_, W> {
    type Error = FallRayError<W::Error>;
    fn fluid(&mut self, p: [i32; 3]) -> Result<FluidState, Self::Error> {
        self.0
            .fluid_state(BlockPos::new(p[0], p[1], p[2]))
            .map_err(FallRayError::World)
    }
    fn sturdy_down(&mut self, _: [i32; 3]) -> Result<bool, Self::Error> {
        Err(FallRayError::Data(invalid(
            "camera support is outside a fluid shape query",
        )))
    }
}
impl<W: FallRayWorld> RayWorld for Bound<'_, '_, '_, W> {
    type Error = FallRayError<W::Error>;
    type Block = BlockStateId;
    type Fluid = FluidState;
    fn block_state(&mut self, p: BlockPos) -> Result<BlockStateId, Self::Error> {
        let state = self.world.block_state(p).map_err(FallRayError::World)?;
        self.registry.state(state).map_err(FallRayError::Data)?;
        Ok(state)
    }
    fn fluid_state(&mut self, p: BlockPos) -> Result<FluidState, Self::Error> {
        self.world.fluid_state(p).map_err(FallRayError::World)
    }
    fn block_shape(
        &mut self,
        s: BlockStateId,
        _: BlockPos,
        mode: RayBlockMode,
    ) -> Result<VoxelShape, Self::Error> {
        if mode != RayBlockMode::FallDamageResetting {
            return Err(FallRayError::Data(invalid("fall ray block mode mismatch")));
        }
        let entity = self.entity;
        world_ray::fall_reset_shape(self, s, entity)
    }
    fn interaction_shape(
        &mut self,
        s: BlockStateId,
        _: BlockPos,
    ) -> Result<VoxelShape, Self::Error> {
        Ok(self
            .registry
            .interactions
            .shape(s)
            .map_err(FallRayError::Data)?
            .clone())
    }
    fn fluid_is_source(&mut self, s: FluidState) -> Result<bool, Self::Error> {
        Ok(s.is_source())
    }
    fn fluid_is_empty(&mut self, s: FluidState) -> Result<bool, Self::Error> {
        Ok(s.kind() == FluidKind::Empty)
    }
    fn fluid_is_water(&mut self, s: FluidState) -> Result<bool, Self::Error> {
        Ok(self.registry.water.contains(&s.kind()))
    }
    fn fluid_shape(&mut self, s: FluidState, p: BlockPos) -> Result<VoxelShape, Self::Error> {
        self.cache.shape(&mut Height(self.world), s, p)
    }
}
/// `entity` represents the optional entity in a native EntityCollisionContext.
/// Keep the cache shared across calls to preserve native first-query behavior.
pub fn fall_reset_ray<W: FallRayWorld>(
    world: &mut W,
    registry: &FallRayRegistry<'_, '_>,
    cache: &mut FluidShapeCache,
    entity: Option<EntityIdentity>,
    from: Vec3,
    to: Vec3,
    max_visits: usize,
) -> Result<RayResult, RayError<FallRayError<W::Error>>> {
    world_ray::clip_world(
        &mut Bound {
            world,
            registry,
            cache,
            entity,
        },
        from,
        to,
        RayBlockMode::FallDamageResetting,
        RayFluidMode::Water,
        max_visits,
    )
}

/// Short block name, when the spelling names a vanilla block:
/// embedded `[prop=value]` state is spelling, not identity
/// (`minecraft:kelp[age=25]` is kelp), and bare and
/// `minecraft:`-prefixed spellings are the same block. The empty
/// namespace is that same vanilla shorthand (`:water` is
/// `minecraft:water`), as `entity_fluid::bedrock_fluid_state` and
/// `registry_fluid::bedrock_bare_name` already read it: rejecting
/// it here made a `:water`/`:cobweb` cell fluid/flow-classified
/// yet not fall-resetting. A foreign namespace returns `None`:
/// it is a different block that merely shares a short name,
/// never a guess at the vanilla one.
fn bedrock_bare(name: &str) -> Option<&str> {
    // Trim and a case-insensitive namespace, the spelling contract
    // the `climbing` owner already reads (`Minecraft:Ladder`
    // climbs): gating this composition on the exact lowercase
    // namespace made that same cell climbable yet not
    // fall-resetting, while a bare `LADDER` reset through the
    // climbable arm and a bare `Water` did not through the fluid
    // arm. Callers compare the returned name case-insensitively.
    let base = name.split('[').next().unwrap_or(name).trim();
    match base.split_once(':') {
        Some((namespace, bare))
            if namespace.trim().is_empty()
                || namespace.trim().eq_ignore_ascii_case("minecraft") =>
        {
            Some(bare.trim())
        }
        Some(_) => None,
        None => Some(base),
    }
}

/// The portal identity of a block name, bare or namespaced: the
/// `fall_reset_shape` portal arms read these three blocks. The
/// nether portal's Bedrock cell spelling is `portal` (the registry
/// maps it onto Horizon's `nether_portal`), so both read the same.
pub fn bedrock_reset_portal(name: &str) -> Option<ResetPortal> {
    let bare = bedrock_bare(name)?;
    if bare.eq_ignore_ascii_case("end_gateway") {
        Some(ResetPortal::EndGateway)
    } else if bare.eq_ignore_ascii_case("end_portal") {
        Some(ResetPortal::EndPortal)
    } else if bare.eq_ignore_ascii_case("nether_portal")
        || bare.eq_ignore_ascii_case("portal")
    {
        Some(ResetPortal::NetherPortal)
    } else {
        None
    }
}

/// `minecraft:fall_damage_resetting` tag membership by block name:
/// the blocks `ClipContext.Block.FALLDAMAGE_RESETTING` clips as a
/// full block in Horizon's fall-reset ray. Cobweb's Bedrock cell
/// spelling is `web`, so both read as the tag member.
pub fn bedrock_fall_reset_tag(name: &str) -> bool {
    bedrock_bare(name).is_some_and(|bare| {
        ["cobweb", "web", "powder_snow", "sweet_berry_bush"]
            .iter()
            .any(|member| bare.eq_ignore_ascii_case(member))
    })
}

/// Whether contact with this Bedrock cell resets fall distance:
/// the fall-damage-resetting tag, a portal cell (the
/// `fall_reset_shape` portal arms, which the name-only production
/// path reaches only through this composition), a climbable cell
/// (the `climbing` owner's tag verdict), a fluid cell (the
/// `entity_fluid` owner's fluid state: water/lava, flowing
/// spellings, the source-water plants kelp/seagrass/bubble
/// column and waterlogged cells) or slime block (`slime` in
/// Bedrock cells), whose landing bounce resets the fall. One
/// owner for the composition;
/// the fluid and climbable sets themselves stay with their modules.
pub fn bedrock_is_fall_reset_block(name: &str) -> bool {
    // Gate the whole composition on a vanilla spelling first, so
    // an addon `foo:ladder` cannot leak through any arm.
    let Some(bare) = bedrock_bare(name) else {
        return false;
    };
    bedrock_fall_reset_tag(name)
        || bedrock_reset_portal(name).is_some()
        || bare.eq_ignore_ascii_case("slime_block")
        || bare.eq_ignore_ascii_case("slime")
        || bedrock_climbable(name, bare)
        || bedrock_fluid(name, bare)
}

/// The climbable arm of the composition. The `climbing` owner
/// reads bare and `minecraft:` spellings but not the
/// empty-namespace shorthand, so only that spelling is
/// normalized for it -- with its state suffix kept verbatim, so
/// the owner's malformed-suffix fail-closed verdict
/// (`:ladder[direction=2` does not climb) still applies instead
/// of the bare name alone climbing. Every other spelling is
/// handed over untouched, exactly as before.
fn bedrock_climbable(name: &str, bare: &str) -> bool {
    let base = name.split('[').next().unwrap_or(name).trim();
    let empty_namespace =
        matches!(base.split_once(':'), Some((namespace, _)) if namespace.trim().is_empty());
    if !empty_namespace {
        return crate::climbing::bedrock_is_climbable_block(name);
    }
    let suffix = name.find('[').map_or("", |at| &name[at..]);
    crate::climbing::bedrock_is_climbable_block(&format!("minecraft:{bare}{suffix}"))
}

/// The fluid arm of the composition. The `entity_fluid` owner
/// reads the exact lowercase `minecraft:` spelling, so the bare
/// name is normalized for it -- but its state suffix is kept
/// verbatim, because the owner reads `waterlogged`/
/// `waterlogged_bit` from it: dropping the suffix made a
/// waterlogged slab/stair/fence read dry here while the owner
/// holds source water in that same cell. A malformed suffix is
/// handed over as-is, so the owner's own verdict on it (an
/// unclosed or junk-tailed suffix states no waterlogged flag)
/// still applies; only trailing whitespace is trimmed, the
/// spelling tolerance `bedrock_bare` already grants the name.
fn bedrock_fluid(name: &str, bare: &str) -> bool {
    let name = name.trim_end();
    let suffix = name.find('[').map_or("", |at| &name[at..]);
    crate::entity_fluid::bedrock_fluid_state(
        &format!("minecraft:{}{suffix}", bare.to_ascii_lowercase()),
        None,
    )
    .kind()
        != FluidKind::Empty
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_fall_reset_tag_and_portals_read_short_names() {
        for name in [
            "cobweb",
            "minecraft:cobweb",
            "minecraft:powder_snow",
            "sweet_berry_bush[growth=2]",
        ] {
            assert!(bedrock_fall_reset_tag(name), "{name}");
            assert!(bedrock_is_fall_reset_block(name), "{name}");
        }
        assert_eq!(
            bedrock_reset_portal("minecraft:end_gateway"),
            Some(ResetPortal::EndGateway)
        );
        assert_eq!(
            bedrock_reset_portal("end_portal"),
            Some(ResetPortal::EndPortal)
        );
        assert_eq!(
            bedrock_reset_portal("minecraft:nether_portal[axis=x]"),
            Some(ResetPortal::NetherPortal)
        );
        // Bedrock cell spelling of the nether portal.
        assert_eq!(
            bedrock_reset_portal("minecraft:portal[portal_axis=x]"),
            Some(ResetPortal::NetherPortal)
        );
        assert_eq!(bedrock_reset_portal("minecraft:end_portal_frame"), None);
        // Portals reset through the ray's portal arms, not the tag,
        // but the name-only production composition must still
        // reset on portal contact (both spellings).
        assert!(!bedrock_fall_reset_tag("minecraft:end_portal"));
        for name in [
            "minecraft:end_portal",
            "minecraft:end_gateway",
            "minecraft:nether_portal",
            "minecraft:portal",
            "portal",
        ] {
            assert!(bedrock_is_fall_reset_block(name), "{name}");
        }
        // Bedrock cell spelling of cobweb is `web`.
        assert!(bedrock_fall_reset_tag("minecraft:web"));
        assert!(bedrock_is_fall_reset_block("web"));
    }

    #[test]
    fn bedrock_fall_reset_fluid_climbable_and_slime_arms() {
        for name in [
            // Fluid family, both spellings, state included.
            "minecraft:water",
            "flowing_water",
            "minecraft:bubble_column",
            "minecraft:kelp[age=25]",
            "seagrass",
            "minecraft:tall_seagrass",
            "minecraft:lava",
            "flowing_lava",
            // Climbable tag, Bedrock and Java vine spellings.
            "minecraft:ladder",
            "minecraft:cave_vines_body_with_berries",
            "minecraft:twisting_vines_plant[age=5]",
            "minecraft:scaffolding",
            // Landing bounce, Java and Bedrock spellings.
            "minecraft:slime_block",
            "minecraft:slime",
        ] {
            assert!(bedrock_is_fall_reset_block(name), "{name}");
        }
        for name in [
            "minecraft:stone",
            "minecraft:sugar_cane",
            "minecraft:lily_pad",
            "minecraft:dried_kelp_block",
            "minecraft:glow_lichen",
            "minecraft:hay_block",
            "minecraft:kelp2",
            "minecraft:end_portal_frame",
            "minecraft:web2",
            "",
            "minecraft:",
        ] {
            assert!(!bedrock_is_fall_reset_block(name), "{name}");
        }
    }

    #[test]
    fn case_and_whitespace_spellings_read_like_climbing() {
        // The climbable owner reads `Minecraft:Ladder` (trimmed,
        // case-insensitive namespace and name); every arm of this
        // composition must agree, not just the climbable one --
        // before, `LADDER` reset a fall while `Water` and
        // `Minecraft:Ladder` did not.
        for name in [
            "Minecraft:Ladder",
            " minecraft:ladder ",
            "LADDER",
            "Water",
            "MINECRAFT:Water",
            " minecraft:kelp[age=25]",
            "Minecraft:Cobweb",
            " minecraft:web ",
            "Minecraft:Powder_Snow",
            "SLIME",
            "Minecraft:Slime_Block",
            "Minecraft:Portal",
            "END_PORTAL",
        ] {
            assert!(bedrock_is_fall_reset_block(name), "{name}");
        }
        assert!(bedrock_fall_reset_tag("Minecraft:Cobweb"));
        assert_eq!(
            bedrock_reset_portal(" Minecraft:End_Gateway "),
            Some(ResetPortal::EndGateway)
        );
        // Case leniency never extends to a foreign namespace.
        for name in ["Addon:Ladder", "ADDON:water", " addon:cobweb "] {
            assert!(!bedrock_is_fall_reset_block(name), "{name}");
        }
    }

    #[test]
    fn foreign_namespace_is_never_guessed_as_vanilla() {
        // An addon block sharing a vanilla short name is a
        // different block: no arm of the composition may claim
        // it, including the climbable arm.
        for name in [
            "addon:water",
            "addon:flowing_water",
            "addon:cobweb",
            "addon:web",
            "addon:powder_snow",
            "addon:sweet_berry_bush",
            "addon:ladder",
            "addon:vine",
            "addon:slime",
            "addon:slime_block",
            "addon:portal",
            "addon:nether_portal",
            "addon:end_portal",
            "addon:kelp[age=25]",
        ] {
            assert!(!bedrock_is_fall_reset_block(name), "{name}");
            assert!(!bedrock_fall_reset_tag(name), "{name}");
            assert_eq!(bedrock_reset_portal(name), None, "{name}");
        }
        // The vanilla spellings of the same short names still read.
        for name in ["water", "minecraft:water", "ladder", "slime"] {
            assert!(bedrock_is_fall_reset_block(name), "{name}");
        }
    }

    #[test]
    fn empty_namespace_is_vanilla_shorthand_not_foreign() {
        // `:water` is `minecraft:water` in the fluid/flow owners
        // this composition claims the same name contract as;
        // every arm must read it, including the climbable arm
        // whose owner does not take the shorthand itself.
        for name in [
            ":cobweb",
            ":web",
            " : powder_snow ",
            ":sweet_berry_bush[growth=2]",
            ":portal",
            ":end_portal",
            ":slime",
            ":water",
            ":flowing_water",
            ":kelp[age=25]",
            ":ladder",
            " : ladder ",
            ":ladder[direction=2]",
            ":scaffolding",
        ] {
            assert!(bedrock_is_fall_reset_block(name), "{name}");
        }
        assert!(bedrock_fall_reset_tag(":cobweb"));
        assert_eq!(bedrock_reset_portal(":portal"), Some(ResetPortal::NetherPortal));
        // The shorthand guesses nothing beyond itself: a second
        // colon is a different (foreign) name, an empty short
        // name is no block, and a malformed climbable suffix
        // still fails closed through the climbing owner.
        for name in [
            ":stone",
            ":",
            ": ",
            "::water",
            ":addon:water",
            ":ladder[direction=2",
            ":vine[foo=bar]junk",
        ] {
            assert!(!bedrock_is_fall_reset_block(name), "{name}");
        }
    }

    #[test]
    fn waterlogged_state_suffix_reaches_the_fluid_arm() {
        // The fluid owner holds source water in a cell whose
        // suffix states it waterlogged; the composition must
        // hand that suffix over instead of reading the bare
        // slab/stair/fence name alone and calling it dry.
        for name in [
            "minecraft:oak_slab[waterlogged=true]",
            "oak_slab[waterlogged_bit=1]",
            ":oak_fence[waterlogged=true]",
            " minecraft:oak_stairs[waterlogged=true] ",
            "Minecraft:Oak_Slab[waterlogged=true]",
            "minecraft:copper_grate[waterlogged=true]",
        ] {
            assert!(bedrock_is_fall_reset_block(name), "{name}");
        }
        // The owner's own verdicts still decide: no flag, an
        // explicit false (which wins over the bit), a malformed
        // suffix, waterlogged air and a foreign namespace all
        // stay dry.
        for name in [
            "minecraft:oak_slab",
            "minecraft:oak_slab[waterlogged=false]",
            "minecraft:oak_slab[waterlogged=false,waterlogged_bit=1]",
            "minecraft:oak_slab[waterlogged=true",
            "minecraft:oak_slab[waterlogged=true]junk",
            "minecraft:air[waterlogged=true]",
            "addon:oak_slab[waterlogged=true]",
        ] {
            assert!(!bedrock_is_fall_reset_block(name), "{name}");
        }
    }
}
