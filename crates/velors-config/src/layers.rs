//! Layered config loading with per-key provenance.
//!
//! Precedence (later overrides earlier):
//! built-in defaults → preset overlay → `velors.toml` → `conf.d/*.toml`
//! (alphabetical) → `VELORS__*` environment variables → `--set` CLI flags.
//!
//! Every leaf records which layer last wrote it, so `--print-config` can show
//! the source of each value. Keys unknown to the schema are rejected with the
//! offending layer named and a "did you mean" suggestion.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use toml::{Table, Value};

use crate::error::{ConfigError, UnknownKey};
use crate::migration::{self, MigrationReport};
use crate::model::VelorsConfig;
use crate::preset::Preset;
use crate::schema;
use crate::{ENV_PREFIX, default_file};

/// Which layer supplied a config value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueSource {
    /// Built-in default.
    Default,
    /// Applied by the named preset.
    Preset(Preset),
    /// The main config file.
    File(PathBuf),
    /// A drop-in fragment from `conf.d/`.
    DropIn(PathBuf),
    /// An environment variable (name stored).
    Env(String),
    /// A `--set key=value` command-line flag.
    Cli,
}

impl fmt::Display for ValueSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str("built-in default"),
            Self::Preset(p) => write!(f, "preset \"{p}\""),
            Self::File(p) | Self::DropIn(p) => write!(f, "{}", p.display()),
            Self::Env(var) => write!(f, "env {var}"),
            Self::Cli => f.write_str("command line (--set)"),
        }
    }
}

/// Map from dotted key path to the layer that last wrote it.
///
/// Keys absent from the map kept their built-in default.
pub type Provenance = BTreeMap<String, ValueSource>;

/// How to load the configuration.
#[derive(Debug, Clone)]
pub struct LoadOptions {
    /// Path of the main config file.
    pub config_path: PathBuf,
    /// Write a commented default file if the main file is missing (normal startup
    /// behavior, like BDS/PocketMine). `--check-config` and `--print-config` set
    /// this to false.
    pub write_default_if_missing: bool,
    /// Environment variables to consider; `None` captures the process environment.
    pub env: Option<Vec<(String, String)>>,
    /// Raw `--set key=value` arguments, in command-line order.
    pub cli_sets: Vec<String>,
}

impl LoadOptions {
    /// Standard options for a server startup reading `path`.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            config_path: path.into(),
            write_default_if_missing: true,
            env: None,
            cli_sets: Vec::new(),
        }
    }
}

/// The result of a successful load: typed config plus provenance metadata.
#[derive(Debug, Clone)]
pub struct LoadedConfig {
    /// The validated, typed configuration.
    pub config: VelorsConfig,
    /// The merged raw tree (schema order is irrelevant here; printing uses the schema).
    pub merged: Table,
    /// Which layer supplied each non-default leaf.
    pub provenance: Provenance,
    /// Set when the main file was auto-migrated from an older config-version.
    pub migration: Option<MigrationReport>,
    /// True when a default config file was generated because none existed.
    pub generated_default_file: bool,
}

/// Loads, merges, migrates, and validates the configuration.
pub fn load(opts: &LoadOptions) -> Result<LoadedConfig, ConfigError> {
    let defaults =
        to_table(&VelorsConfig::default()).expect("default config must serialize to a table");

    // Gather user layers in precedence order (lowest first).
    let mut generated_default_file = false;
    let mut migration = None;

    let main_layer = match read_toml_file(&opts.config_path)? {
        Some(table) => {
            let (table, report) = migration::apply_to_file(&opts.config_path, table)?;
            migration = report;
            Some((table, ValueSource::File(opts.config_path.clone())))
        }
        None if opts.write_default_if_missing => {
            std::fs::write(&opts.config_path, default_file::render())
                .map_err(|e| ConfigError::io(&opts.config_path, e))?;
            generated_default_file = true;
            None
        }
        None => None,
    };

    let mut drop_in_layers = Vec::new();
    if let Some(dir) = opts.config_path.parent().map(|p| p.join("conf.d"))
        && dir.is_dir()
    {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map_err(|e| ConfigError::io(&dir, e))?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "toml"))
            .collect();
        paths.sort();
        for path in paths {
            if let Some(table) = read_toml_file(&path)? {
                let table = migration::apply_to_fragment(table);
                drop_in_layers.push((table, ValueSource::DropIn(path)));
            }
        }
    }

    let env_vars = opts
        .env
        .clone()
        .unwrap_or_else(|| std::env::vars().collect());
    let env_layers = parse_env_layers(&env_vars)?;

    let mut cli_layers = Vec::new();
    for raw in &opts.cli_sets {
        cli_layers.push((parse_cli_set(raw)?, ValueSource::Cli));
    }

    let user_layers: Vec<&(Table, ValueSource)> = main_layer
        .iter()
        .chain(&drop_in_layers)
        .chain(&env_layers)
        .chain(&cli_layers)
        .collect();

    // The preset must be known before user keys apply, since it sits *below* them.
    let preset = effective_preset(&user_layers)?;

    let mut merged = defaults;
    let mut provenance = Provenance::new();
    let mut unknown = Vec::new();

    merge_layer(
        &mut merged,
        preset.overlay(),
        &ValueSource::Preset(preset),
        &mut provenance,
        &mut unknown,
    )?;
    debug_assert!(
        unknown.is_empty(),
        "preset overlays must only use schema keys"
    );
    for (table, source) in &user_layers {
        merge_layer(
            &mut merged,
            table.clone(),
            source,
            &mut provenance,
            &mut unknown,
        )?;
    }
    if !unknown.is_empty() {
        return Err(ConfigError::UnknownKeys(unknown));
    }

    let config = deserialize(merged.clone())?;
    config.validate().map_err(ConfigError::Invalid)?;

    Ok(LoadedConfig {
        config,
        merged,
        provenance,
        migration,
        generated_default_file,
    })
}

/// Deserializes a merged tree into the typed model with path-aware errors.
pub(crate) fn deserialize(merged: Table) -> Result<VelorsConfig, ConfigError> {
    serde_path_to_error::deserialize(Value::Table(merged)).map_err(|e| ConfigError::Deserialize {
        key: e.path().to_string(),
        message: e.inner().message().to_string(),
    })
}

pub(crate) fn to_table<T: serde::Serialize>(value: &T) -> Option<Table> {
    match Value::try_from(value) {
        Ok(Value::Table(t)) => Some(t),
        _ => None,
    }
}

fn read_toml_file(path: &Path) -> Result<Option<Table>, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let table: Table = toml::from_str(&text).map_err(|e| ConfigError::parse(path, &e))?;
            Ok(Some(table))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(ConfigError::io(path, e)),
    }
}

/// Finds the highest-precedence `preset` key across user layers.
fn effective_preset(layers: &[&(Table, ValueSource)]) -> Result<Preset, ConfigError> {
    for (table, source) in layers.iter().rev() {
        let Some(value) = table.get("preset") else {
            continue;
        };
        let name = value.as_str().ok_or_else(|| ConfigError::Deserialize {
            key: "preset".into(),
            message: format!(
                "expected a string, got {} (from {source})",
                type_name(value)
            ),
        })?;
        return Preset::from_name(name).ok_or_else(|| ConfigError::Deserialize {
            key: "preset".into(),
            message: format!(
                "unknown preset \"{name}\" (from {source}); \
                 expected vanilla | lobby | pvp | creative | custom"
            ),
        });
    }
    Ok(Preset::default())
}

/// Deep-merges `source` into `target`, recording provenance for every leaf written.
///
/// Tables merge recursively; scalars and arrays replace wholesale. Writing a leaf
/// the defaults tree doesn't know is an unknown key; replacing a table with a
/// scalar (or vice versa) is a shape error.
pub(crate) fn merge_layer(
    target: &mut Table,
    source: Table,
    origin: &ValueSource,
    provenance: &mut Provenance,
    unknown: &mut Vec<UnknownKey>,
) -> Result<(), ConfigError> {
    merge_at(target, source, origin, provenance, unknown, &mut Vec::new())
}

fn merge_at(
    target: &mut Table,
    source: Table,
    origin: &ValueSource,
    provenance: &mut Provenance,
    unknown: &mut Vec<UnknownKey>,
    path: &mut Vec<String>,
) -> Result<(), ConfigError> {
    let internal = matches!(origin, ValueSource::Default | ValueSource::Preset(_));
    for (key, value) in source {
        path.push(key.clone());
        let dotted = path.join(".");
        match (target.get_mut(&key), value) {
            (Some(Value::Table(existing)), Value::Table(incoming)) => {
                merge_at(existing, incoming, origin, provenance, unknown, path)?;
            }
            (Some(Value::Table(_)), other) => {
                return Err(ConfigError::Shape {
                    key: dotted,
                    expected: "a table",
                    found: type_name(&other),
                    origin: origin.to_string(),
                });
            }
            (Some(_), Value::Table(_)) => {
                return Err(ConfigError::Shape {
                    key: dotted,
                    expected: "a value",
                    found: "a table",
                    origin: origin.to_string(),
                });
            }
            (Some(existing), incoming) => {
                *existing = incoming;
                provenance.insert(dotted, origin.clone());
            }
            (None, incoming) if internal => {
                // Presets may only use schema keys; enforced by tests, tolerated here.
                record_leaves(&dotted, &incoming, origin, provenance);
                target.insert(key.clone(), incoming);
            }
            (None, incoming) => {
                for leaf in leaf_paths_of(&dotted, &incoming) {
                    unknown.push(UnknownKey {
                        suggestion: suggest(&leaf),
                        key: leaf,
                        origin: origin.to_string(),
                    });
                }
            }
        }
        path.pop();
    }
    Ok(())
}

fn record_leaves(dotted: &str, value: &Value, origin: &ValueSource, provenance: &mut Provenance) {
    match value {
        Value::Table(t) => {
            for (k, v) in t {
                record_leaves(&format!("{dotted}.{k}"), v, origin, provenance);
            }
        }
        _ => {
            provenance.insert(dotted.to_string(), origin.clone());
        }
    }
}

fn leaf_paths_of(dotted: &str, value: &Value) -> Vec<String> {
    match value {
        Value::Table(t) => t
            .iter()
            .flat_map(|(k, v)| leaf_paths_of(&format!("{dotted}.{k}"), v))
            .collect(),
        _ => vec![dotted.to_string()],
    }
}

pub(crate) fn type_name(value: &Value) -> &'static str {
    match value {
        Value::String(_) => "a string",
        Value::Integer(_) => "an integer",
        Value::Float(_) => "a float",
        Value::Boolean(_) => "a boolean",
        Value::Datetime(_) => "a datetime",
        Value::Array(_) => "an array",
        Value::Table(_) => "a table",
    }
}

/// Suggests the closest schema key, if any is plausibly close.
fn suggest(unknown_key: &str) -> Option<String> {
    schema::SCHEMA
        .iter()
        .map(|meta| (levenshtein(unknown_key, meta.path), meta.path))
        .filter(|(distance, _)| *distance <= 3)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, path)| path.to_string())
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut prev_diag = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            let next = (prev_diag + cost).min(row[j] + 1).min(row[j + 1] + 1);
            prev_diag = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// Builds one single-key layer per `VELORS__*` environment variable.
///
/// `VELORS__SERVER__MAX_PLAYERS=50` targets `server.max-players`: `__` separates
/// path segments, single `_` maps to `-` within a segment. Values are parsed as
/// TOML literals with a plain-string fallback, so `50`, `true`, and `0.0.0.0`
/// all do what they look like; quote explicitly (`'"true"'`) to force a string.
fn parse_env_layers(vars: &[(String, String)]) -> Result<Vec<(Table, ValueSource)>, ConfigError> {
    let mut named: Vec<(&String, &String)> = vars
        .iter()
        .filter(|(name, _)| name.starts_with(ENV_PREFIX) && name.len() > ENV_PREFIX.len())
        .map(|(name, value)| (name, value))
        .collect();
    // Deterministic application order regardless of process environment order.
    named.sort();

    let mut layers = Vec::new();
    for (name, raw) in named {
        let dotted = name[ENV_PREFIX.len()..]
            .split("__")
            .map(|segment| {
                if segment.is_empty() {
                    Err(ConfigError::BadEnvVar {
                        var: name.clone(),
                        message: "empty path segment (double `__` at the start/end or `____`)"
                            .into(),
                    })
                } else {
                    Ok(segment.to_ascii_lowercase().replace('_', "-"))
                }
            })
            .collect::<Result<Vec<_>, _>>()?
            .join(".");
        layers.push((
            nested_single_key(&dotted, parse_scalar(raw)),
            ValueSource::Env(name.clone()),
        ));
    }
    Ok(layers)
}

/// Parses one `--set key=value` argument into a single-key layer.
fn parse_cli_set(raw: &str) -> Result<Table, ConfigError> {
    let (key, value) = raw.split_once('=').ok_or_else(|| ConfigError::BadCliSet {
        arg: raw.to_string(),
        message: "expected key=value".into(),
    })?;
    let key = key.trim();
    if key.is_empty() || key.split('.').any(str::is_empty) {
        return Err(ConfigError::BadCliSet {
            arg: raw.to_string(),
            message: "key must be a dotted path like server.port".into(),
        });
    }
    Ok(nested_single_key(key, parse_scalar(value)))
}

/// Wraps a value in nested tables along a dotted path.
fn nested_single_key(dotted: &str, value: Value) -> Table {
    let mut segments: Vec<&str> = dotted.split('.').collect();
    let leaf = segments.pop().expect("dotted path is never empty");
    let mut table = Table::new();
    table.insert(leaf.to_string(), value);
    for segment in segments.into_iter().rev() {
        let mut outer = Table::new();
        outer.insert(segment.to_string(), Value::Table(table));
        table = outer;
    }
    table
}

/// Parses a raw override value as a TOML literal, falling back to a string.
fn parse_scalar(raw: &str) -> Value {
    let candidate = format!("v = {raw}");
    match toml::from_str::<Table>(&candidate) {
        Ok(mut t) => t
            .remove("v")
            .unwrap_or_else(|| Value::String(raw.to_string())),
        Err(_) => Value::String(raw.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_parsing_infers_types() {
        assert_eq!(parse_scalar("50"), Value::Integer(50));
        assert_eq!(parse_scalar("true"), Value::Boolean(true));
        assert_eq!(parse_scalar("1.5"), Value::Float(1.5));
        assert_eq!(parse_scalar("0.0.0.0"), Value::String("0.0.0.0".into()));
        assert_eq!(parse_scalar("snappy"), Value::String("snappy".into()));
        assert_eq!(parse_scalar("\"true\""), Value::String("true".into()));
        assert_eq!(
            parse_scalar("[\"a\", \"b\"]"),
            Value::Array(vec![Value::String("a".into()), Value::String("b".into())])
        );
    }

    #[test]
    fn env_names_map_to_dotted_keys() {
        let vars = vec![
            ("VELORS__SERVER__MAX_PLAYERS".to_string(), "50".to_string()),
            (
                "VELORS__CHAT__RATE_LIMIT_MSGS_PER_10S".to_string(),
                "3".to_string(),
            ),
            ("UNRELATED".to_string(), "x".to_string()),
        ];
        let layers = parse_env_layers(&vars).unwrap();
        assert_eq!(layers.len(), 2);
        let (table, _) = &layers[1];
        assert_eq!(
            table["server"]["max-players"],
            Value::Integer(50),
            "layers are sorted by variable name"
        );
        let (table, _) = &layers[0];
        assert_eq!(table["chat"]["rate-limit-msgs-per-10s"], Value::Integer(3));
    }

    #[test]
    fn levenshtein_suggests_close_keys() {
        assert_eq!(
            suggest("server.max-player").as_deref(),
            Some("server.max-players")
        );
        assert_eq!(suggest("completely.unrelated.nonsense"), None);
    }
}
