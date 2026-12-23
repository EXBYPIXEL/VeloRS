//! Native package records vendored code names (upstream `packages.rs`);
//! discovery beside the executable is not part of the shim.

use crate::manifest::Manifest;
use std::path::PathBuf;

/// A schema-validated native package, not evidence that its code is
/// compiled into a program.
#[derive(Debug)]
pub struct AdjacentManifest {
    pub path: PathBuf,
    pub manifest: Manifest,
    /// Whether the package carries an `icon.png`.
    pub has_icon: bool,
}

impl AdjacentManifest {
    /// Build a record only for a package that is actually native.
    ///
    /// Consumers report every `AdjacentManifest` as native code, so
    /// wrapping a content manifest (no `[native]` declaration) would
    /// mislabel it; an empty path likewise names no package beside the
    /// executable. Fields stay public for the vendored record shape, so
    /// this is the checked entry point producers should use.
    pub fn new(path: PathBuf, manifest: Manifest, has_icon: bool) -> Result<Self, String> {
        if path.as_os_str().is_empty() {
            return Err("adjacent native package path is required".into());
        }
        if manifest.native.is_none() {
            return Err(format!(
                "adjacent package '{}' is not native: manifest has no [native] declaration",
                manifest.id
            ));
        }
        Ok(Self {
            path,
            manifest,
            has_icon,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(extra: &str) -> Manifest {
        Manifest::parse(&format!(
            "id='test'\nname='Test'\nversion='1.2.3'\napi='0.2'\n{extra}"
        ))
        .expect("manifest parses")
    }

    #[test]
    fn new_accepts_only_native_packages_at_a_real_path() {
        let native = AdjacentManifest::new(
            PathBuf::from("horizon-native-mods/test"),
            manifest("native={}\n"),
            true,
        )
        .expect("native package accepted");
        assert_eq!(native.path, PathBuf::from("horizon-native-mods/test"));
        assert!(native.has_icon);

        // A content manifest must not be mislabelled as native code.
        let content = AdjacentManifest::new(
            PathBuf::from("horizon-native-mods/test"),
            manifest(""),
            false,
        );
        assert!(content
            .unwrap_err()
            .contains("not native"));

        let pathless =
            AdjacentManifest::new(PathBuf::new(), manifest("native={}\n"), false);
        assert!(pathless.unwrap_err().contains("path is required"));
    }
}
