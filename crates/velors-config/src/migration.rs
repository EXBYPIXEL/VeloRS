//! Config versioning and automatic migration.
//!
//! The file carries `config-version`. On startup with an older version the loader
//! migrates the tree, writes a `.bak` of the original file, rewrites the file, and
//! reports exactly what changed. A file from a *newer* Velors is rejected rather
//! than guessed at. Users never lose settings on upgrade.

use std::path::{Path, PathBuf};

use toml::{Table, Value};

use crate::error::ConfigError;

/// The config format version this build reads and writes.
pub const CURRENT_CONFIG_VERSION: u32 = 1;

/// One step upgrading the tree from `target_version() - 1` to `target_version()`.
///
/// Migrations must be tolerant of partial trees: drop-in fragments are passed
/// through the same steps, and a fragment usually contains only a few keys.
pub trait ConfigMigration: Sync {
    /// The version this step upgrades **to**.
    fn target_version(&self) -> u32;
    /// Applies the step, returning human-readable descriptions of each change made.
    fn apply(&self, root: &mut Table) -> Vec<String>;
}

/// Registered migration steps, ascending by target version.
///
/// Empty while version 1 is the only released format; the engine and file
/// handling are exercised by tests with synthetic steps so the machinery is
/// proven before the first real migration ships.
fn registry() -> &'static [&'static dyn ConfigMigration] {
    &[]
}

/// What an automatic migration did, for logging.
#[derive(Debug, Clone)]
pub struct MigrationReport {
    /// Version found in the file.
    pub from_version: u32,
    /// Version migrated to (always [`CURRENT_CONFIG_VERSION`]).
    pub to_version: u32,
    /// Where the pre-migration file was backed up.
    pub backup_path: PathBuf,
    /// Human-readable description of each change.
    pub changes: Vec<String>,
}

/// Migrates a parsed main config file, rewriting it (plus a `.bak`) when outdated.
pub(crate) fn apply_to_file(
    path: &Path,
    table: Table,
) -> Result<(Table, Option<MigrationReport>), ConfigError> {
    apply_to_file_with(path, table, registry())
}

/// [`apply_to_file`] with an explicit step list; split out so tests can inject steps.
pub(crate) fn apply_to_file_with(
    path: &Path,
    mut table: Table,
    steps: &[&dyn ConfigMigration],
) -> Result<(Table, Option<MigrationReport>), ConfigError> {
    let from_version = file_version(&table)?;
    if from_version == CURRENT_CONFIG_VERSION {
        return Ok((table, None));
    }

    let backup_path = backup_path_for(path);
    let original = std::fs::read(path).map_err(|e| ConfigError::io(path, e))?;
    std::fs::write(&backup_path, original).map_err(|e| ConfigError::io(&backup_path, e))?;

    let mut changes = Vec::new();
    for step in steps {
        if step.target_version() > from_version {
            changes.extend(step.apply(&mut table));
        }
    }
    table.insert(
        "config-version".into(),
        Value::Integer(i64::from(CURRENT_CONFIG_VERSION)),
    );

    // Comments are not preserved on rewrite; regenerate a commented file with
    // `--generate-config` if wanted. TODO: preserve comments via toml_edit once
    // the first real migration ships.
    let text = toml::to_string_pretty(&Value::Table(table.clone()))
        .expect("migrated table must re-serialize");
    std::fs::write(path, text).map_err(|e| ConfigError::io(path, e))?;

    Ok((
        table.clone(),
        Some(MigrationReport {
            from_version,
            to_version: CURRENT_CONFIG_VERSION,
            backup_path,
            changes,
        }),
    ))
}

/// Applies migration steps to a drop-in fragment in memory (fragments carry no
/// `config-version`, so every step runs; steps are written to be idempotent on
/// trees that lack their keys).
pub(crate) fn apply_to_fragment(mut table: Table) -> Table {
    for step in registry() {
        step.apply(&mut table);
    }
    table
}

fn file_version(table: &Table) -> Result<u32, ConfigError> {
    let version = match table.get("config-version") {
        // Files predating the key are treated as the first version.
        None => 1,
        Some(Value::Integer(v)) => u32::try_from(*v).map_err(|_| ConfigError::Deserialize {
            key: "config-version".into(),
            message: format!("must be a positive integer, got {v}"),
        })?,
        Some(other) => {
            return Err(ConfigError::Deserialize {
                key: "config-version".into(),
                message: format!(
                    "must be an integer, got {}",
                    crate::layers::type_name(other)
                ),
            });
        }
    };
    if version > CURRENT_CONFIG_VERSION {
        return Err(ConfigError::FutureVersion {
            found: version,
            supported: CURRENT_CONFIG_VERSION,
        });
    }
    Ok(version)
}

fn backup_path_for(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    path.with_file_name(name)
}

/// Renames a key within a table, for use by migration steps.
///
/// Returns a change description when the key was present.
pub fn rename_key(table: &mut Table, old: &str, new: &str) -> Option<String> {
    let value = table.remove(old)?;
    table.insert(new.to_string(), value);
    Some(format!("renamed `{old}` to `{new}`"))
}

/// Moves a value between dotted paths (creating intermediate tables), for migrations.
pub fn move_key(root: &mut Table, from: &str, to: &str) -> Option<String> {
    let value = remove_at(root, from)?;
    insert_at(root, to, value);
    Some(format!("moved `{from}` to `{to}`"))
}

fn remove_at(root: &mut Table, dotted: &str) -> Option<Value> {
    let (head, rest) = dotted
        .split_once('.')
        .map_or((dotted, None), |(h, r)| (h, Some(r)));
    match rest {
        None => root.remove(head),
        Some(rest) => match root.get_mut(head) {
            Some(Value::Table(inner)) => remove_at(inner, rest),
            _ => None,
        },
    }
}

fn insert_at(root: &mut Table, dotted: &str, value: Value) {
    let (head, rest) = dotted
        .split_once('.')
        .map_or((dotted, None), |(h, r)| (h, Some(r)));
    match rest {
        None => {
            root.insert(head.to_string(), value);
        }
        Some(rest) => {
            let entry = root
                .entry(head.to_string())
                .or_insert_with(|| Value::Table(Table::new()));
            if let Value::Table(inner) = entry {
                insert_at(inner, rest, value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct RenamePortStep;
    impl ConfigMigration for RenamePortStep {
        fn target_version(&self) -> u32 {
            CURRENT_CONFIG_VERSION
        }
        fn apply(&self, root: &mut Table) -> Vec<String> {
            let Some(Value::Table(server)) = root.get_mut("server") else {
                return Vec::new();
            };
            rename_key(server, "listen-port", "port")
                .into_iter()
                .collect()
        }
    }

    #[test]
    fn outdated_file_is_backed_up_migrated_and_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("velors.toml");
        std::fs::write(&path, "config-version = 0\n[server]\nlisten-port = 20000\n").unwrap();

        let table: Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let (migrated, report) = apply_to_file_with(&path, table, &[&RenamePortStep]).unwrap();

        let report = report.expect("migration must run for an outdated file");
        assert_eq!(report.from_version, 0);
        assert_eq!(report.to_version, CURRENT_CONFIG_VERSION);
        assert_eq!(
            report.changes,
            vec!["renamed `listen-port` to `port`".to_string()]
        );
        assert!(report.backup_path.exists(), "backup written");
        assert!(
            std::fs::read_to_string(&report.backup_path)
                .unwrap()
                .contains("listen-port"),
            "backup holds the original"
        );

        assert_eq!(migrated["server"]["port"], Value::Integer(20000));
        let rewritten = std::fs::read_to_string(&path).unwrap();
        assert!(rewritten.contains("config-version = 1"));
        assert!(rewritten.contains("port = 20000"));
        assert!(!rewritten.contains("listen-port"));
    }

    #[test]
    fn current_version_is_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("velors.toml");
        std::fs::write(&path, "config-version = 1\n").unwrap();
        let table: Table = toml::from_str("config-version = 1").unwrap();
        let (_, report) = apply_to_file_with(&path, table, &[&RenamePortStep]).unwrap();
        assert!(report.is_none());
        assert!(!path.with_file_name("velors.toml.bak").exists());
    }

    #[test]
    fn future_version_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("velors.toml");
        std::fs::write(&path, "config-version = 99\n").unwrap();
        let table: Table = toml::from_str("config-version = 99").unwrap();
        let err = apply_to_file_with(&path, table, &[]).unwrap_err();
        assert!(matches!(
            err,
            ConfigError::FutureVersion {
                found: 99,
                supported: 1
            }
        ));
    }

    #[test]
    fn move_key_creates_intermediate_tables() {
        let mut root: Table = toml::from_str("[old]\nvalue = 3").unwrap();
        let change = move_key(&mut root, "old.value", "new.nested.value").unwrap();
        assert_eq!(change, "moved `old.value` to `new.nested.value`");
        assert_eq!(root["new"]["nested"]["value"], Value::Integer(3));
    }
}
