//! World-storage error type.

/// Errors from opening, reading, or writing world storage.
#[derive(Debug, thiserror::Error)]
pub enum WorldError {
    /// Filesystem failure.
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    /// The backing LevelDB reported a failure.
    #[error("leveldb: {0}")]
    Db(String),
    /// Stored data does not match the expected format.
    #[error("corrupt {what}: {detail}")]
    Corrupt {
        /// What was being decoded.
        what: &'static str,
        /// Failure description.
        detail: String,
    },
    /// A chunk or level.dat version this server cannot read.
    #[error("unsupported {what} version {version}")]
    UnsupportedVersion {
        /// What carried the version.
        what: &'static str,
        /// The version found.
        version: i64,
    },
}

impl WorldError {
    pub(crate) fn corrupt(what: &'static str, detail: impl Into<String>) -> Self {
        Self::Corrupt {
            what,
            detail: detail.into(),
        }
    }
}
