//! Per-world overrides: a world directory may contain `velors-world.toml`
//! overriding the world-scoped sections for that world only, so multi-world
//! servers configure each world independently (consumed by velors-world at load).

use std::path::Path;

use crate::error::{ConfigError, UnknownKey};
use crate::layers::{self, ValueSource};
use crate::model::VelorsConfig;

/// File name looked up inside each world directory.
pub const WORLD_OVERRIDE_FILE: &str = "velors-world.toml";

/// Top-level sections a world override file may touch.
pub const WORLD_OVERRIDABLE_SECTIONS: &[&str] =
    &["world", "gamerules", "lighting", "entities", "spawn-limits"];

/// Applies a world's override file content on top of the base config.
///
/// Only [`WORLD_OVERRIDABLE_SECTIONS`] may appear; anything else — including
/// server/network/plugin settings — is rejected so a stray world file can't
/// silently reconfigure the whole server. The result is validated like any
/// other config.
pub fn apply_world_overrides(
    base: &VelorsConfig,
    overrides_toml: &str,
    origin: &Path,
) -> Result<VelorsConfig, ConfigError> {
    let overrides: toml::Table =
        toml::from_str(overrides_toml).map_err(|e| ConfigError::parse(origin, &e))?;

    for section in overrides.keys() {
        if !WORLD_OVERRIDABLE_SECTIONS.contains(&section.as_str()) {
            return Err(ConfigError::WorldOverrideSection {
                path: origin.to_path_buf(),
                section: section.clone(),
                allowed: WORLD_OVERRIDABLE_SECTIONS.join(", "),
            });
        }
    }

    let mut merged = layers::to_table(base).expect("config serializes to a table");
    let mut provenance = layers::Provenance::new();
    let mut unknown: Vec<UnknownKey> = Vec::new();
    layers::merge_layer(
        &mut merged,
        overrides,
        &ValueSource::File(origin.to_path_buf()),
        &mut provenance,
        &mut unknown,
    )?;
    if !unknown.is_empty() {
        return Err(ConfigError::UnknownKeys(unknown));
    }

    let config = layers::deserialize(merged)?;
    config.validate().map_err(ConfigError::Invalid)?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Difficulty, GameMode};

    fn base() -> VelorsConfig {
        VelorsConfig::default()
    }

    #[test]
    fn world_sections_override_and_the_rest_is_untouched() {
        let toml = r#"
            [world]
            difficulty = "hard"
            default-gamemode = "creative"

            [gamerules]
            keep-inventory = true

            [entities]
            mob-ai = false
        "#;
        let config =
            apply_world_overrides(&base(), toml, Path::new("worlds/pvp/velors-world.toml"))
                .unwrap();
        assert_eq!(config.world.difficulty, Difficulty::Hard);
        assert_eq!(config.world.default_gamemode, GameMode::Creative);
        assert!(config.gamerules.keep_inventory);
        assert!(!config.entities.mob_ai);
        assert_eq!(config.server, base().server, "non-world sections untouched");
    }

    #[test]
    fn non_world_sections_are_rejected() {
        let toml = "[server]\nport = 1\n";
        let err = apply_world_overrides(&base(), toml, Path::new("worlds/x/velors-world.toml"))
            .unwrap_err();
        assert!(
            matches!(err, ConfigError::WorldOverrideSection { section, .. } if section == "server")
        );
    }

    #[test]
    fn unknown_keys_inside_allowed_sections_are_rejected() {
        let toml = "[world]\ndificulty = \"hard\"\n";
        let err = apply_world_overrides(&base(), toml, Path::new("worlds/x/velors-world.toml"))
            .unwrap_err();
        let ConfigError::UnknownKeys(keys) = err else {
            panic!("expected UnknownKeys")
        };
        assert_eq!(keys[0].key, "world.dificulty");
        assert_eq!(keys[0].suggestion.as_deref(), Some("world.difficulty"));
    }

    #[test]
    fn invalid_values_are_rejected() {
        let toml = "[world]\nname = \"../escape\"\n";
        let err = apply_world_overrides(&base(), toml, Path::new("worlds/x/velors-world.toml"))
            .unwrap_err();
        assert!(matches!(err, ConfigError::Invalid(_)));
    }
}
