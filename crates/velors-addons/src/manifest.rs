//! Addon `manifest.json` parsing.
//!
//! Schema per Mojang's addon format (bedrock-samples, learn.microsoft.com):
//! `format_version`, a `header` (name, description, uuid, semver `version`,
//! `min_engine_version`), and `modules` whose `type` distinguishes a resource
//! pack (`resources`) from a behavior pack (`data`/`script`). This is the file
//! the pack loader reads to identify and classify a pack.

use serde::Deserialize;

use crate::error::AddonError;

/// A parsed `manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// Manifest format version (1 or 2).
    pub format_version: u32,
    /// Pack display name.
    pub name: String,
    /// Pack description.
    pub description: String,
    /// Pack UUID (from the header).
    pub uuid: String,
    /// Semver `[major, minor, patch]`.
    pub version: [u32; 3],
    /// The module types declared (`resources`, `data`, `script`, ...).
    pub module_types: Vec<String>,
}

impl Manifest {
    /// Parses a manifest from JSON text.
    pub fn parse(json: &str) -> Result<Self, AddonError> {
        let raw: RawManifest =
            serde_json::from_str(json).map_err(|e| AddonError::Manifest(e.to_string()))?;
        let version = raw.header.version.unwrap_or([0, 0, 1]);
        let module_types = raw.modules.into_iter().map(|m| m.module_type).collect();
        Ok(Self {
            format_version: raw.format_version,
            name: raw.header.name,
            description: raw.header.description.unwrap_or_default(),
            uuid: raw.header.uuid,
            version,
            module_types,
        })
    }

    /// The pack's kind, from its module types.
    pub fn kind(&self) -> PackKind {
        if self
            .module_types
            .iter()
            .any(|t| t == "data" || t == "script")
        {
            PackKind::Behavior
        } else {
            PackKind::Resource
        }
    }

    /// Whether the pack ships script modules (Script API).
    pub fn has_script(&self) -> bool {
        self.module_types.iter().any(|t| t == "script")
    }
}

/// Whether an addon is a resource pack (client assets) or a behavior pack
/// (data-driven gameplay).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackKind {
    /// Client-side assets (textures, models, sounds).
    Resource,
    /// Server-side data (entities, items, recipes, loot).
    Behavior,
}

#[derive(Deserialize)]
struct RawManifest {
    format_version: u32,
    header: RawHeader,
    #[serde(default)]
    modules: Vec<RawModule>,
}

#[derive(Deserialize)]
struct RawHeader {
    name: String,
    #[serde(default)]
    description: Option<String>,
    uuid: String,
    #[serde(default)]
    version: Option<[u32; 3]>,
}

#[derive(Deserialize)]
struct RawModule {
    #[serde(rename = "type")]
    module_type: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESOURCE: &str = r#"{
        "format_version": 2,
        "header": {
            "description": "Example vanilla resource pack",
            "name": "Vanilla Resource Pack",
            "uuid": "66c6e9a8-3093-462a-9c36-dbb052165822",
            "version": [1, 2, 3]
        },
        "modules": [{ "type": "resources", "uuid": "743f6949", "version": [0,0,1] }]
    }"#;

    const BEHAVIOR: &str = r#"{
        "format_version": 2,
        "header": { "name": "BP", "uuid": "abc", "version": [0,0,1] },
        "modules": [{ "type": "data", "uuid": "def" }, { "type": "script", "uuid": "ghi" }]
    }"#;

    #[test]
    fn parses_a_resource_manifest() {
        let m = Manifest::parse(RESOURCE).unwrap();
        assert_eq!(m.name, "Vanilla Resource Pack");
        assert_eq!(m.version, [1, 2, 3]);
        assert_eq!(m.kind(), PackKind::Resource);
        assert!(!m.has_script());
    }

    #[test]
    fn behavior_and_script_detected_from_modules() {
        let m = Manifest::parse(BEHAVIOR).unwrap();
        assert_eq!(m.kind(), PackKind::Behavior);
        assert!(m.has_script());
        assert_eq!(m.description, "", "missing description defaults empty");
    }

    #[test]
    fn malformed_manifest_errors() {
        assert!(Manifest::parse("{ not json").is_err());
        assert!(
            Manifest::parse(r#"{"format_version":2}"#).is_err(),
            "missing header"
        );
    }
}
