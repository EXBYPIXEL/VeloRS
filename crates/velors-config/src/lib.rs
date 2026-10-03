//! Layered, versioned, self-documenting configuration for the Velors server.
//!
//! One of Velors's flagship features: every subsystem can be toggled or tuned,
//! so the same binary runs as a full vanilla-like server or a stripped-down
//! lobby core. Knob surface studied from PocketMine-MP (`pocketmine.yml` +
//! `server.properties`), BDS `server.properties`, and Pumpkin's config crate.
//!
//! - **Layered sources, strict precedence** — defaults → preset → `velors.toml`
//!   → `conf.d/*.toml` → `VELORS__*` env vars → `--set` flags ([`load`]).
//! - **Provenance** — every value knows which layer set it ([`print_with_sources`]).
//! - **Versioning + auto-migration** — old files upgrade automatically with a
//!   `.bak` and a change report ([`migration`]).
//! - **Presets** — named default bundles applied *below* user keys ([`preset`]).
//! - **Hot-reload classes** — every key is `hot`, `soft`, or `restart`;
//!   [`reload::diff`] classifies a candidate config change.
//! - **Per-world overrides** — `velors-world.toml` in a world directory
//!   ([`world_overrides`]).
//! - **Self-documenting** — the generated default file comments every key from
//!   the same [`schema`] the docs are built from.

#![deny(missing_docs)]

mod default_file;
mod error;
mod layers;
mod model;
mod preset;
mod print;
mod schema;

pub mod migration;
pub mod reload;
pub mod world_overrides;

pub use default_file::render as render_default_file;
pub use error::{ConfigError, UnknownKey, ValidationError};
pub use layers::{LoadOptions, LoadedConfig, Provenance, ValueSource, load};
pub use migration::{CURRENT_CONFIG_VERSION, MigrationReport};
pub use model::*;
pub use preset::Preset;
pub use print::render_with_sources as print_with_sources;
pub use schema::{KeyMeta, ReloadClass, SCHEMA, SECTION_DOCS, find as find_key};

/// Prefix for environment variable overrides (`VELORS__SERVER__PORT=19133`).
pub const ENV_PREFIX: &str = "VELORS__";

#[cfg(test)]
mod schema_sync_tests {
    use super::*;
    use std::collections::BTreeSet;

    fn leaf_paths(prefix: &str, value: &toml::Value, out: &mut BTreeSet<String>) {
        match value {
            toml::Value::Table(table) => {
                for (key, inner) in table {
                    let path = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    leaf_paths(&path, inner, out);
                }
            }
            _ => {
                out.insert(prefix.to_string());
            }
        }
    }

    /// The schema and the typed model must describe exactly the same key set.
    #[test]
    fn schema_matches_model_exactly() {
        let defaults = toml::Value::try_from(VelorsConfig::default()).unwrap();
        let mut model_keys = BTreeSet::new();
        leaf_paths("", &defaults, &mut model_keys);
        let schema_keys: BTreeSet<String> =
            SCHEMA.iter().map(|meta| meta.path.to_string()).collect();

        let missing: Vec<_> = model_keys.difference(&schema_keys).collect();
        let stale: Vec<_> = schema_keys.difference(&model_keys).collect();
        assert!(
            missing.is_empty(),
            "model keys missing from schema: {missing:?}"
        );
        assert!(stale.is_empty(), "schema keys not in model: {stale:?}");
    }

    #[test]
    fn schema_has_no_duplicate_paths() {
        let mut seen = BTreeSet::new();
        for meta in SCHEMA {
            assert!(
                seen.insert(meta.path),
                "duplicate schema path `{}`",
                meta.path
            );
        }
    }

    /// Every preset overlay must only touch known keys and produce a valid config.
    #[test]
    fn preset_overlays_are_valid_configs() {
        for preset in [
            Preset::Vanilla,
            Preset::Lobby,
            Preset::Pvp,
            Preset::Creative,
            Preset::Custom,
        ] {
            let overlay = toml::Value::Table(preset.overlay());
            let mut overlay_keys = BTreeSet::new();
            leaf_paths("", &overlay, &mut overlay_keys);
            for key in &overlay_keys {
                assert!(
                    SCHEMA.iter().any(|meta| meta.path == *key),
                    "preset {preset} sets unknown key `{key}`"
                );
            }

            let mut merged = toml::Value::try_from(VelorsConfig::default()).unwrap();
            let toml::Value::Table(target) = &mut merged else {
                unreachable!()
            };
            deep_merge(target, preset.overlay());
            let config: VelorsConfig = merged.try_into().unwrap();
            config.validate().unwrap_or_else(|errors| {
                panic!("preset {preset} produces an invalid config: {errors:?}")
            });
        }
    }

    fn deep_merge(target: &mut toml::Table, source: toml::Table) {
        for (key, value) in source {
            match (target.get_mut(&key), value) {
                (Some(toml::Value::Table(existing)), toml::Value::Table(incoming)) => {
                    deep_merge(existing, incoming);
                }
                (_, value) => {
                    target.insert(key, value);
                }
            }
        }
    }
}
