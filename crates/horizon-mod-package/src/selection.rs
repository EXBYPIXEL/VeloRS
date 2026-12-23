//! Selected-package record vendored code names (upstream
//! `selection.rs`); launch selection is not part of the shim.

use crate::manifest::Package;
use std::path::PathBuf;
use std::sync::Arc;

/// A selected package, read and validated once at the filesystem boundary.
#[derive(Clone)]
pub struct SelectedPackage {
    pub path: PathBuf,
    pub package: Arc<Package>,
}

// Manual impl: `Package` has no `Debug`, so this record cannot derive it,
// which left selections impossible to log or inspect with `{:?}` (unlike
// the sibling `AdjacentManifest` record). Show the selection's identity —
// where it was read from and which package it is — rather than dumping
// the whole manifest.
impl std::fmt::Debug for SelectedPackage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelectedPackage")
            .field("path", &self.path)
            .field("id", &self.package.manifest.id)
            .field("version", &self.package.manifest.version)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{Layouts, Manifest};

    fn selected() -> SelectedPackage {
        let manifest = Manifest::parse("id='test'\nname='Test'\nversion='1.2.3'\napi='0.2'\n")
            .expect("manifest parses");
        SelectedPackage {
            path: PathBuf::from("mods/test.hmod"),
            package: Arc::new(Package {
                manifest,
                icon: None,
                layouts: Layouts,
            }),
        }
    }

    #[test]
    fn debug_names_the_selection_path_id_and_version() {
        let selected = selected();
        assert_eq!(
            format!("{selected:?}"),
            "SelectedPackage { path: \"mods/test.hmod\", id: \"test\", version: \"1.2.3\" }"
        );
        // A clone is the same selection, so it must debug identically.
        assert_eq!(format!("{:?}", selected.clone()), format!("{selected:?}"));
    }
}
