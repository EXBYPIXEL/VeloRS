//! Engine particle options (`horizon_client::particles`), mirroring
//! Horizon's `horizon-client-render/src/particles/options.rs` record;
//! `ParticleType`/`FireworkExplosion` are re-exported from the vendored
//! crates upstream re-exports them from. No particle engine in a Bedrock
//! server; the record exists for vendored conversions.
pub use horizon_client_core::particle_type::ParticleType;
pub use horizon_items::firework::{FireworkExplosion, FireworkShape};
pub use mod_api::client::particles::PositionSource;
use std::sync::Arc;

/// `ParticleOptions` with the parameters of the option classes used here.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleOptions {
    pub ty: ParticleType,
    /// `BlockParticleOption`: the block's particle sprite and terrain tint.
    pub block: Option<(String, u32)>,
    /// RGB(A) for dust, spells, entity effects and tinted leaves.
    pub color: [f32; 4],
    pub scale: f32,
    /// `DustColorTransitionOptions.toColor` (`color` is the from colour).
    pub to_color: [f32; 3],
    /// `TrailParticleOption`: the point it flies to and how many ticks it takes.
    pub trail: Option<([f64; 3], i32)>,
    /// `ItemParticleOption`: the particle sprite of each layer of the item's model.
    pub item: Option<Vec<String>>,
    /// Unresolved stack for server particle delivery.
    pub item_stack: Option<horizon_items::items::ItemStack>,
    pub geyser: Option<(i32, f32)>,
    /// `VibrationParticleOption`: listener source, resolved point, arrival ticks.
    pub vibration: Option<(PositionSource, [f64; 3], i32)>,
    /// A native mod's own particle type, by its namespaced name.
    pub mod_particle: Option<std::borrow::Cow<'static, str>>,
    /// Pre-1.20.5 entity-effect providers use spawn velocity as RGB; true is ambient.
    pub legacy_entity_effect: Option<bool>,
    pub legacy_trail_lifetime: bool,
    pub source: Option<Arc<str>>,
    /// Polytone seed identity. Upstream carries the renderer's seed record;
    /// the shim keeps only an opaque marker (always None from conversions).
    pub polytone_seed: Option<Arc<PolytoneSeed>>,
}

/// Opaque stand-in for the renderer's polytone seed record.
#[derive(Debug, PartialEq)]
pub struct PolytoneSeed;

impl ParticleOptions {
    pub fn simple(ty: ParticleType) -> Self {
        Self {
            ty,
            block: None,
            color: [1.0; 4],
            scale: 1.0,
            to_color: [1.0, 0.0, 0.0],
            trail: None,
            item: None,
            item_stack: None,
            geyser: None,
            vibration: None,
            mod_particle: None,
            legacy_entity_effect: None,
            legacy_trail_lifetime: false,
            polytone_seed: None,
            source: None,
        }
    }
    /// A native mod's `SimpleParticleType`, drawn as a plain billboard.
    pub fn named(name: impl Into<String>) -> Self {
        // A namespaced provider name never carries surrounding
        // whitespace: keeping it would intern a distinct provider
        // that matches no registered particle, and an empty or
        // whitespace-only name is no provider at all, so it falls
        // back to the plain Smoke billboard instead of claiming a
        // nameless custom particle downstream.
        // Trim in place and reuse the allocation: `name.trim().to_owned()`
        // allocated a second string and dropped the first on every call,
        // including the common unpadded name, which needs no copy at all.
        let mut name = name.into();
        let start = name.len() - name.trim_start().len();
        let end = name.trim_end().len();
        let mod_particle = if start >= end {
            None
        } else {
            if start > 0 {
                name.drain(..start);
            }
            name.truncate(end - start);
            Some(std::borrow::Cow::Owned(name))
        };
        Self {
            mod_particle,
            ..Self::simple(ParticleType::Smoke)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ParticleOptions, ParticleType};

    #[test]
    fn named_trims_padding_and_empty_name_is_plain_smoke() {
        // Padding must not create a provider distinct from the
        // registered `mymod:spark`.
        assert_eq!(
            ParticleOptions::named("  mymod:spark\t").mod_particle.as_deref(),
            Some("mymod:spark")
        );
        // Empty/whitespace-only names claim no custom provider.
        for name in ["", "   ", "\t\n"] {
            let options = ParticleOptions::named(name);
            assert_eq!(options.mod_particle, None, "{name:?}");
            assert_eq!(options.ty, ParticleType::Smoke);
        }
        // Ordinary and reserved-prefix names pass through unchanged;
        // refusing `vanilla:` stays the conversion boundary's job.
        assert_eq!(
            ParticleOptions::named("mymod:spark").mod_particle.as_deref(),
            Some("mymod:spark")
        );
        assert_eq!(
            ParticleOptions::named("vanilla:0").mod_particle.as_deref(),
            Some("vanilla:0")
        );
    }

    #[test]
    fn named_owned_name_trims_in_place_without_touching_the_middle() {
        // Owned input takes the allocation-reuse path: byte offsets from
        // multibyte padding must still land on char boundaries, and only
        // the ends are trimmed, never whitespace inside the name.
        assert_eq!(
            ParticleOptions::named(String::from("\u{00a0}mymod:spärk\u{2003}"))
                .mod_particle
                .as_deref(),
            Some("mymod:spärk")
        );
        assert_eq!(
            ParticleOptions::named(String::from("  mymod:a b\t"))
                .mod_particle
                .as_deref(),
            Some("mymod:a b")
        );
        assert_eq!(
            ParticleOptions::named(String::from("mymod:spark"))
                .mod_particle
                .as_deref(),
            Some("mymod:spark")
        );
        assert_eq!(
            ParticleOptions::named(String::from("\u{2003}\u{00a0}")).mod_particle,
            None
        );
    }
}
