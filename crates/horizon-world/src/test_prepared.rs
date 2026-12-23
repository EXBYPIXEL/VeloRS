//! The prepared client resources this crate's worldgen and level tests read.
//!
//! The root is `HORIZON_TEST_RESOURCES`, else `HORIZON_RESOURCES`, else the
//! checkout's `.local/horizon-client/<vanilla version>`. Tests that need those
//! resources go through [`mandatory_prepared_root`], which panics naming the
//! missing path instead of letting a test pass by skipping: such tests are
//! `#[ignore = "daily"]`, so a plain run without prepared data passes by
//! ignoring them and the daily run, which prepares the data, must pass them.
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The first configured root, treating an empty variable as unset: an empty
/// root would otherwise resolve every required file relative to the test
/// process's working directory instead of falling back.
fn configured_root(test: Option<OsString>, resources: Option<OsString>) -> Option<PathBuf> {
    [test, resources]
        .into_iter()
        .flatten()
        .find(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// The prepared resources root, without demanding any file under it.
pub(crate) fn prepared_root() -> PathBuf {
    configured_root(
        std::env::var_os("HORIZON_TEST_RESOURCES"),
        std::env::var_os("HORIZON_RESOURCES"),
    )
    .unwrap_or_else(|| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.local/horizon-client")
            .join(horizon_core::VANILLA_VERSION)
    })
}

/// Panic naming `required` unless it is a file under `root`: every caller
/// requires a prepared data file, so a directory at that path (a broken
/// extraction) must fail here, not later inside a loader.
fn require_prepared_file(root: &Path, required: &str) {
    let required_path = root.join(required);
    assert!(
        required_path.is_file(),
        "prepared test resources missing: {} (set HORIZON_TEST_RESOURCES or \
         HORIZON_RESOURCES, or prepare the client resources in this checkout)",
        required_path.display()
    );
}

/// The prepared root, panicking naming `required` when it is not a file there.
pub(crate) fn mandatory_prepared_root(required: &str) -> PathBuf {
    let root = prepared_root();
    require_prepared_file(&root, required);
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_test_root_falls_back_to_the_resources_root() {
        assert_eq!(
            configured_root(Some(OsString::new()), Some("prepared".into())),
            Some(PathBuf::from("prepared"))
        );
    }

    #[test]
    fn empty_roots_leave_the_default_root_to_be_used() {
        assert_eq!(
            configured_root(Some(OsString::new()), Some(OsString::new())),
            None
        );
        assert_eq!(configured_root(None, None), None);
    }

    #[test]
    fn the_test_root_wins_over_the_resources_root() {
        assert_eq!(
            configured_root(Some("test".into()), Some("prepared".into())),
            Some(PathBuf::from("test"))
        );
    }

    #[test]
    fn a_directory_does_not_satisfy_the_prepared_file_gate() {
        let root =
            std::env::temp_dir().join(format!("velors-test-prepared-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("worldgen/world_presets.json")).unwrap();
        let directory = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            require_prepared_file(&root, "worldgen/world_presets.json")
        }));
        std::fs::remove_dir_all(root.join("worldgen/world_presets.json")).unwrap();
        std::fs::write(root.join("worldgen/world_presets.json"), "{}").unwrap();
        require_prepared_file(&root, "worldgen/world_presets.json");
        std::fs::remove_dir_all(&root).unwrap();
        assert!(directory.is_err());
    }
}
