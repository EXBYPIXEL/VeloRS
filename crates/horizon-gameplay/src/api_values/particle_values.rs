//! Particle keys cross the game boundary through the load-resolved provider table.
//!
//! Bedrock status: NOT live. Grep of `crates/`+`src/` (live tree,
//! docs/snapshots excluded) found no production caller converting
//! `ParticleOptions` or `FireworkExplosion` through these impls: the
//! only reference to this module is its private declaration in
//! `api_values.rs`, `TryIntoEngine` is private to that module tree,
//! and no caller anywhere invokes the `pub` `TryIntoApi` impl on the
//! engine particle record. The Bedrock paths that do emit particles
//! or fireworks (`src/commands.rs` `cmd_particle`,
//! `src/crafting.rs` `BedrockFireworkExplosion`) build their Bedrock
//! forms directly and never route through this mod-API boundary, so
//! they are not duplicates of these conversions, but they also give
//! this file no output effect. Blocker (integrator-owned shared
//! files, not this file): a production caller must be wired, e.g. a
//! mod particle-send / firework path in the Bedrock server that
//! converts through `TryIntoEngine`/`TryIntoApi` here; until then
//! these impls only compile. Known lossy edge, stated plainly: the
//! engine record's `polytone_seed` and `source` have no API fields
//! and are dropped engine->API (and always `None` API->engine); a
//! custom particle crosses API->engine as `ParticleType::Smoke`
//! plus its provider name in `mod_particle`, which the reverse
//! conversion keys on. Nothing here is phone-proven.
use super::{TryIntoApi, TryIntoEngine};
use horizon_client::particles::{ParticleOptions as EngineOptions, ParticleType};
use mod_api::{__private::ParticleKind, ParticleOptions as ApiOptions};

/// Stays nominally `pub` (like the parent module's `StackReadError`):
/// it is the associated `Error` of the `pub` `TryIntoApi` impl below.
/// This module is private, so it is unreachable outside `api_values`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleValueError {
    UnknownProvider,
    NonFinite,
    InvalidStack,
}

fn finite(options: &ApiOptions) -> bool {
    options.color.into_iter().all(f32::is_finite)
        && options.to_color.into_iter().all(f32::is_finite)
        && options.scale.is_finite()
        && options
            .trail
            .as_ref()
            .is_none_or(|(at, _)| at.iter().all(|v| v.is_finite()))
        && options
            .geyser
            .is_none_or(|(_, impulse)| impulse.is_finite())
        && options.vibration.as_ref().is_none_or(|(source, at, _)| {
            at.iter().all(|v| v.is_finite())
                && match source {
                    mod_api::client::particles::PositionSource::Block(_) => true,
                    mod_api::client::particles::PositionSource::Entity { y_offset, .. } => {
                        y_offset.is_finite()
                    }
                    _ => false,
                }
        })
}

/// Which conversion contexts carry the item registry a particle's
/// embedded stack validates against (`()` carries none, so a stack
/// under it is `InvalidStack`). Only the bound below names it, so it
/// is `pub(super)`, not `pub`: no caller outside `api_values` exists.
pub(super) trait ParticleItems {
    fn particle_items(&self) -> Option<&horizon_items::items::Items>;
}
impl ParticleItems for () {
    fn particle_items(&self) -> Option<&horizon_items::items::Items> {
        None
    }
}
impl ParticleItems for horizon_items::items::Items {
    fn particle_items(&self) -> Option<&Self> {
        Some(self)
    }
}
impl<C: ParticleItems + ?Sized> TryIntoEngine<C> for ApiOptions {
    type Engine = EngineOptions;
    type Error = ParticleValueError;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        if !finite(self) {
            return Err(ParticleValueError::NonFinite);
        }
        let (ty, custom) = match mod_api::__private::particle_kind(self.ty)
            .ok_or(ParticleValueError::UnknownProvider)?
        {
            ParticleKind::Vanilla(index) => (
                *ParticleType::ALL
                    .get(index as usize)
                    .ok_or(ParticleValueError::UnknownProvider)?,
                None,
            ),
            ParticleKind::Custom => (
                ParticleType::Smoke,
                Some(std::borrow::Cow::Borrowed(
                    mod_api::__private::particle_name(self.ty)
                        .ok_or(ParticleValueError::UnknownProvider)?,
                )),
            ),
        };
        Ok(EngineOptions {
            polytone_seed: None,
            source: None,
            ty,
            mod_particle: custom,
            block: self.block.clone(),
            color: self.color,
            scale: self.scale,
            to_color: self.to_color,
            trail: self.trail,
            item: self.item.clone(),
            item_stack: self
                .item_stack
                .as_ref()
                .map(|stack| {
                    stack
                        .try_into_engine(
                            context
                                .particle_items()
                                .ok_or(ParticleValueError::InvalidStack)?,
                        )
                        .map_err(|_| ParticleValueError::InvalidStack)
                })
                .transpose()?,
            geyser: self.geyser,
            vibration: self.vibration.clone(),
            legacy_entity_effect: self.legacy_entity_effect,
            legacy_trail_lifetime: self.legacy_trail_lifetime,
        })
    }
}
impl TryIntoApi for EngineOptions {
    type Api = ApiOptions;
    type Error = ParticleValueError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        let key = match self.mod_particle.as_deref() {
            // `vanilla:` is the reserved encoding of a vanilla index in
            // the provider table, so a custom name carrying it would
            // decode back as that vanilla type (`vanilla:0` -> Block)
            // or not at all (`vanilla:abc`), never as itself. Refuse
            // it here instead of silently changing the particle.
            Some(name) if !name.starts_with("vanilla:") => {
                mod_api::__private::particle_named_key(name)
            }
            Some(_) => None,
            None => mod_api::__private::particle_vanilla_key(self.ty as u32),
        }
        .ok_or(ParticleValueError::UnknownProvider)?;
        let api = ApiOptions {
            ty: key,
            block: self.block.clone(),
            color: self.color,
            scale: self.scale,
            to_color: self.to_color,
            trail: self.trail,
            item: self.item.clone(),
            item_stack: self
                .item_stack
                .as_ref()
                .map(|stack| {
                    stack
                        .try_into_api()
                        .map_err(|_| ParticleValueError::InvalidStack)
                })
                .transpose()?,
            geyser: self.geyser,
            vibration: self.vibration.clone(),
            legacy_entity_effect: self.legacy_entity_effect,
            legacy_trail_lifetime: self.legacy_trail_lifetime,
        };
        // Same refusal as the API->engine direction: a non-finite
        // engine record must not cross into API values unchecked.
        if finite(&api) {
            Ok(api)
        } else {
            Err(ParticleValueError::NonFinite)
        }
    }
}
impl TryIntoEngine<()> for mod_api::FireworkExplosion {
    type Engine = horizon_items::firework::FireworkExplosion;
    type Error = std::convert::Infallible;
    fn try_into_engine(&self, context: &()) -> Result<Self::Engine, Self::Error> {
        Ok(Self::Engine {
            shape: self.shape.try_into_engine(context)?,
            colors: self.colors.clone(),
            fade: self.fade_colors.clone(),
            trail: self.trail,
            twinkle: self.twinkle,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{EngineOptions, ParticleType, ParticleValueError, TryIntoApi, TryIntoEngine};

    #[test]
    fn custom_name_with_reserved_vanilla_prefix_is_refused_not_redecoded() {
        // `vanilla:0` is how the provider table spells vanilla index 0;
        // admitting it as a custom name would turn this particle into
        // Block on the way back, and `vanilla:abc` would not decode at
        // all. Both must refuse at this boundary.
        for name in ["vanilla:0", "vanilla:abc"] {
            assert_eq!(
                EngineOptions::named(name).try_into_api(),
                Err(ParticleValueError::UnknownProvider),
                "{name}"
            );
        }
        // An ordinary namespaced custom name still crosses and returns
        // as itself.
        let api = EngineOptions::named("mymod:spark")
            .try_into_api()
            .expect("ordinary custom name crosses to the API");
        let back = api
            .try_into_engine(&())
            .expect("ordinary custom name crosses back to the engine");
        assert_eq!(back.mod_particle.as_deref(), Some("mymod:spark"));
        assert_eq!(back.ty, ParticleType::Smoke);
    }
}
