//! Hot-reload classification: diff two configs and report which changes apply
//! live, which apply to new sessions/worlds, and which need a restart.
//!
//! Consumed by `/velors reload` and the file watcher: they apply the hot set,
//! stage the soft set, and report the restart set — never silently.

use toml::Value;

use crate::layers::to_table;
use crate::model::VelorsConfig;
use crate::schema::{self, ReloadClass};

/// One changed key, with old/new values and its reload class.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyChange {
    /// Dotted key path.
    pub key: String,
    /// Value before the change.
    pub old: Value,
    /// Value after the change.
    pub new: Value,
    /// When this change takes effect.
    pub class: ReloadClass,
}

/// Result of diffing an old config against a candidate new one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReloadReport {
    /// Every changed key, in schema order.
    pub changes: Vec<KeyChange>,
}

impl ReloadReport {
    /// True when nothing changed.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// Changes that apply live.
    pub fn hot(&self) -> impl Iterator<Item = &KeyChange> {
        self.by_class(ReloadClass::Hot)
    }

    /// Changes that apply to new sessions/worlds only.
    pub fn soft(&self) -> impl Iterator<Item = &KeyChange> {
        self.by_class(ReloadClass::Soft)
    }

    /// Changes that require a restart.
    pub fn restart(&self) -> impl Iterator<Item = &KeyChange> {
        self.by_class(ReloadClass::Restart)
    }

    fn by_class(&self, class: ReloadClass) -> impl Iterator<Item = &KeyChange> {
        self.changes.iter().filter(move |c| c.class == class)
    }
}

/// Diffs two configs leaf-by-leaf and classifies every change.
pub fn diff(old: &VelorsConfig, new: &VelorsConfig) -> ReloadReport {
    let old = to_table(old).expect("config serializes to a table");
    let new = to_table(new).expect("config serializes to a table");

    // Walking the schema (rather than the trees) keeps output in file order and
    // guarantees every leaf is classified — schema/model sync is test-enforced.
    let changes = schema::SCHEMA
        .iter()
        .filter_map(|meta| {
            let old_value = lookup(&old, meta.path)?;
            let new_value = lookup(&new, meta.path)?;
            (old_value != new_value).then(|| KeyChange {
                key: meta.path.to_string(),
                old: old_value.clone(),
                new: new_value.clone(),
                class: meta.reload,
            })
        })
        .collect();
    ReloadReport { changes }
}

fn lookup<'a>(table: &'a toml::Table, dotted: &str) -> Option<&'a Value> {
    let mut current = table;
    let mut segments = dotted.split('.').peekable();
    loop {
        let segment = segments.next()?;
        if segments.peek().is_none() {
            return current.get(segment);
        }
        current = current.get(segment)?.as_table()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_configs_produce_an_empty_report() {
        let config = VelorsConfig::default();
        assert!(diff(&config, &config).is_empty());
    }

    #[test]
    fn changes_are_classified_by_schema() {
        let old = VelorsConfig::default();
        let mut new = old.clone();
        new.server.motd = "Updated".into(); // hot
        new.server.port = 20000; // restart
        new.network.compression_threshold = 512; // soft

        let report = diff(&old, &new);
        assert_eq!(report.changes.len(), 3);
        assert_eq!(
            report.hot().map(|c| c.key.as_str()).collect::<Vec<_>>(),
            ["server.motd"]
        );
        assert_eq!(
            report.soft().map(|c| c.key.as_str()).collect::<Vec<_>>(),
            ["network.compression-threshold"]
        );
        assert_eq!(
            report.restart().map(|c| c.key.as_str()).collect::<Vec<_>>(),
            ["server.port"]
        );

        let motd = &report
            .changes
            .iter()
            .find(|c| c.key == "server.motd")
            .unwrap();
        assert_eq!(motd.old, Value::String("A Velors Server".into()));
        assert_eq!(motd.new, Value::String("Updated".into()));
    }
}
