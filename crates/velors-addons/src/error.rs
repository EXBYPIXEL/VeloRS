//! Addon errors.

/// An error loading or parsing an addon.
#[derive(Debug, thiserror::Error)]
pub enum AddonError {
    /// Filesystem failure.
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    /// A `manifest.json` was missing or malformed.
    #[error("manifest: {0}")]
    Manifest(String),
    /// A behavior-pack definition was malformed.
    #[error("behavior definition: {0}")]
    Behavior(String),
    /// The pack directory had no `manifest.json`.
    #[error("no manifest.json in pack at {0}")]
    NoManifest(String),
}
