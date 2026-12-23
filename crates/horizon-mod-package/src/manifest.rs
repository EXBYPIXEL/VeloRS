//! `horizon-mod.toml` manifest records, with upstream shapes
//! (`horizon-mod-package/src/manifest.rs` + `manifest/jar.rs`).
//!
//! The shim parses the fields vendored conversions read and keeps the
//! presence markers (`native`/`wasm`) they branch on. Upstream's full
//! validation (id rules, capability checks, jar/wasm/native pinning,
//! mixin/loop schemas) is not reproduced: nothing here loads a mod, so a
//! manifest that parses here is only a record, never an admission.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

pub use mod_vocab::Side;

/// The manifest's file name in a `.hmod` or a mod folder.
pub const MANIFEST: &str = "horizon-mod.toml";
/// The content manifest API this build loads.
pub const API: &str = "0.2";

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub license_url: Option<String>,
    #[serde(default)]
    pub credits: String,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub issues: Option<String>,
    pub api: String,
    #[serde(default)]
    pub side: Side,
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    #[serde(default)]
    pub namespaces: Vec<String>,
    #[serde(default)]
    pub dependencies: BTreeMap<String, Dependency>,
    #[serde(default)]
    pub incompatible: BTreeMap<String, Rule>,
    #[serde(default)]
    pub discouraged: BTreeMap<String, Rule>,
    #[serde(default)]
    pub load_before: Vec<String>,
    #[serde(default)]
    pub jar: Vec<JarRef>,
    /// Presence marker only (upstream: the native build pins).
    #[serde(default)]
    pub native: Option<toml::Value>,
    /// Presence marker only (upstream: the wasm component declaration).
    #[serde(default)]
    pub wasm: Option<toml::Value>,
    #[serde(default)]
    pub wasm_memory_mib: Option<u32>,
    #[serde(default)]
    pub properties: BTreeMap<String, Property>,
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| format!("{MANIFEST}: {e}"))
    }
}

/// What a content mod adds.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum Capability {
    Registries,
}

/// One `[properties]` value: a table or array is refused upstream.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Property {
    Boolean(bool),
    Integer(i64),
    Float(f64),
    String(String),
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Dependency {
    Version(semver::VersionReq),
    Detailed(DependencyDetails),
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct DependencyDetails {
    pub version: semver::VersionReq,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default, rename = "default-features")]
    pub default_features: Option<bool>,
    #[serde(default = "both_sides")]
    pub side: Side,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub order: mod_vocab::DependencyOrder,
}

impl Dependency {
    pub fn details(&self) -> DependencyDetails {
        match self {
            Self::Version(version) => DependencyDetails {
                version: version.clone(),
                optional: false,
                features: Vec::new(),
                default_features: None,
                side: Side::Both,
                reason: None,
                url: None,
                order: mod_vocab::DependencyOrder::After,
            },
            Self::Detailed(details) => details.clone(),
        }
    }
}

/// An `[incompatible]` or `[discouraged]` entry.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Rule {
    Version(semver::VersionReq),
    Detailed(RuleDetails),
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct RuleDetails {
    #[serde(default = "any_version")]
    pub version: semver::VersionReq,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default = "both_sides")]
    pub side: Side,
}

fn both_sides() -> Side {
    Side::Both
}
fn any_version() -> semver::VersionReq {
    semver::VersionReq::STAR
}

impl Rule {
    pub fn details(&self) -> RuleDetails {
        match self {
            Self::Version(version) => RuleDetails {
                version: version.clone(),
                reason: None,
                url: None,
                side: Side::Both,
            },
            Self::Detailed(details) => details.clone(),
        }
    }
}

/// An original Java jar a manifest layers in, pinned by SHA-512.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct JarRef {
    id: String,
    version: String,
    sha512: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    take: Option<Vec<String>>,
}

impl JarRef {
    pub fn new(id: String, version: String, sha512: String) -> Result<Self, String> {
        if id.is_empty() || version.is_empty() {
            return Err("jar id and version are required".into());
        }
        if sha512.len() != 128 || !sha512.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("jar sha512 must be 128 hex characters".into());
        }
        Ok(Self {
            id,
            version,
            sha512,
            url: None,
            take: None,
        })
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn sha512(&self) -> &str {
        &self.sha512
    }
    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }
    pub fn take(&self) -> Option<&[String]> {
        self.take.as_deref()
    }
}

/// An exact original jar that is unavailable, with every requiring mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingJar {
    pub owners: Vec<String>,
    pub jar: JarRef,
    pub path: PathBuf,
}

impl std::fmt::Display for MissingJar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {} {}: {}",
            self.owners.join(", "),
            self.jar.id(),
            self.jar.version(),
            self.path.display()
        )
    }
}
impl std::error::Error for MissingJar {}

/// An accepted resource root's original-jar inputs could not be checked.
#[derive(Debug)]
#[non_exhaustive]
pub enum JarInputsError {
    Missing(Box<MissingJar>),
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Invalid {
        path: PathBuf,
        source: serde_json::Error,
    },
}

impl std::fmt::Display for JarInputsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(m) => write!(f, "{m}"),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Invalid { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}
impl std::error::Error for JarInputsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Missing(missing) => Some(missing.as_ref()),
            Self::Io { source, .. } => Some(source),
            Self::Invalid { source, .. } => Some(source),
        }
    }
}

/// A mod's icon, as found beside its manifest. Presence is all vendored
/// conversions read (`icon.is_some()`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Icon {
    pub path: PathBuf,
}

/// Package layout declarations. Vendored conversions only construct the
/// default; upstream resolves screen/layout files from it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layouts;

/// A mod as found on disk.
pub struct Package {
    pub manifest: Manifest,
    pub icon: Option<Icon>,
    pub layouts: Layouts,
}

impl Package {
    pub fn is_native(&self) -> bool {
        self.manifest.native.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;

    #[test]
    fn jar_inputs_error_exposes_its_source() {
        let io = JarInputsError::Io {
            path: PathBuf::from("inputs"),
            source: std::io::Error::new(std::io::ErrorKind::PermissionDenied, "disk failure"),
        };
        assert_eq!(
            io.source()
                .and_then(|s| s.downcast_ref::<std::io::Error>())
                .map(std::io::Error::kind),
            Some(std::io::ErrorKind::PermissionDenied)
        );

        let invalid = JarInputsError::Invalid {
            path: PathBuf::from("record"),
            source: serde_json::from_str::<serde_json::Value>("{").unwrap_err(),
        };
        assert!(
            invalid
                .source()
                .is_some_and(|s| s.downcast_ref::<serde_json::Error>().is_some())
        );

        let missing = JarInputsError::Missing(Box::new(MissingJar {
            owners: vec!["owner".into()],
            jar: JarRef::new("original".into(), "1".into(), "a".repeat(128)).unwrap(),
            path: PathBuf::from("original.jar"),
        }));
        assert_eq!(
            missing
                .source()
                .and_then(|s| s.downcast_ref::<MissingJar>())
                .map(|m| m.jar.id()),
            Some("original")
        );
    }
}
