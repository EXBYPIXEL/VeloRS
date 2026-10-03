//! Typed configuration errors.
//!
//! Every failure mode names the offending key, the layer it came from, and — where
//! we can guess — the key the user probably meant. A config error must never require
//! the user to open the source code to understand it.

use std::fmt;
use std::path::PathBuf;

/// A single invalid value, e.g. "`chunks.send-per-tick` must be 1–64, got 0".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    /// Dotted config key, e.g. `chunks.send-per-tick`.
    pub key: String,
    /// Human-readable constraint violation, including the offending value.
    pub message: String,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` {}", self.key, self.message)
    }
}

/// A key present in some layer that the schema does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownKey {
    /// Dotted path of the unrecognized key.
    pub key: String,
    /// Which layer supplied it.
    pub origin: String,
    /// Closest known key, if one is plausibly close.
    pub suggestion: Option<String>,
}

impl fmt::Display for UnknownKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "unknown config key `{}` (from {})",
            self.key, self.origin
        )?;
        if let Some(s) = &self.suggestion {
            write!(f, "; did you mean `{s}`?")?;
        }
        Ok(())
    }
}

/// Errors produced while loading, merging, migrating, or validating configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Filesystem access failed.
    #[error("failed to access {path}: {source}")]
    Io {
        /// File or directory being accessed.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },

    /// A TOML file failed to parse.
    #[error("failed to parse {path}: {message}")]
    Parse {
        /// File that failed to parse.
        path: PathBuf,
        /// Parser diagnostic (includes line/column).
        message: String,
    },

    /// One or more keys are not part of the config schema.
    #[error("{}", format_list("unknown configuration keys", .0))]
    UnknownKeys(Vec<UnknownKey>),

    /// A table was supplied where a value was expected, or vice versa.
    #[error("expected {expected} at `{key}`, got {found} (from {origin})")]
    Shape {
        /// Dotted path of the mismatched key.
        key: String,
        /// What the schema expects: "a table" or "a value".
        expected: &'static str,
        /// What the layer supplied.
        found: &'static str,
        /// Which layer supplied it.
        origin: String,
    },

    /// The merged config failed to deserialize into the typed model.
    #[error("invalid configuration at `{key}`: {message}")]
    Deserialize {
        /// Dotted path of the failing key.
        key: String,
        /// serde diagnostic.
        message: String,
    },

    /// One or more values are out of range or otherwise invalid.
    #[error("{}", format_list("invalid configuration values", .0))]
    Invalid(Vec<ValidationError>),

    /// The file's `config-version` is newer than this build supports.
    #[error(
        "config-version {found} is newer than this build supports ({supported}); \
         refusing to guess — upgrade Velors or downgrade the config file"
    )]
    FutureVersion {
        /// Version found in the file.
        found: u32,
        /// Highest version this build understands.
        supported: u32,
    },

    /// A `VELORS__*` environment variable could not be interpreted.
    #[error("invalid environment override {var}: {message}")]
    BadEnvVar {
        /// The offending variable name.
        var: String,
        /// What was wrong with it.
        message: String,
    },

    /// A `--set key=value` argument could not be interpreted.
    #[error("invalid --set argument `{arg}`: {message}")]
    BadCliSet {
        /// The raw argument as given.
        arg: String,
        /// What was wrong with it.
        message: String,
    },

    /// A per-world override file used a section that is not world-overridable.
    #[error(
        "world override file {path} may not override `[{section}]`; \
         overridable sections are: {allowed}"
    )]
    WorldOverrideSection {
        /// The override file.
        path: PathBuf,
        /// The disallowed top-level section.
        section: String,
        /// Comma-separated list of allowed sections.
        allowed: String,
    },
}

impl ConfigError {
    pub(crate) fn parse(path: &std::path::Path, err: &toml::de::Error) -> Self {
        Self::Parse {
            path: path.to_path_buf(),
            message: err.message().to_string(),
        }
    }

    pub(crate) fn io(path: &std::path::Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

fn format_list(heading: &str, items: &[impl fmt::Display]) -> String {
    let mut out = String::from(heading);
    out.push(':');
    for item in items {
        out.push_str("\n  - ");
        out.push_str(&item.to_string());
    }
    out
}
