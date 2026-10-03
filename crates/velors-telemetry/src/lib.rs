//! Logging, timings, and metrics.
//!
//! Phase 0 ships structured logging: an ANSI console layer plus a size-rotated
//! file layer, both driven by `[logging]` config. Log I/O runs on a dedicated
//! background thread (`tracing-appender` non-blocking) so a slow disk can never
//! stall the tick loop. TPS/MSPT accounting, per-system timings (Paper-style
//! `/timings`), and the Prometheus exporter land with the tick loop and are
//! budget-enforcement points for `[performance]`.

#![deny(missing_docs)]

mod rotate;

pub use rotate::SizeRotatingWriter;

use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, Layer as _, fmt};
use velors_config::LoggingConfig;

/// Keeps the background log writer alive; dropping it flushes pending records.
///
/// Hold this for the lifetime of the process (typically in `main`).
#[must_use = "dropping the guard stops file logging"]
pub struct LogGuard {
    _file_guard: Option<tracing_appender::non_blocking::WorkerGuard>,
}

/// Errors from logging initialization.
#[derive(Debug, thiserror::Error)]
pub enum TelemetryError {
    /// The log file (or its directory) could not be opened.
    #[error("cannot open log file {path}: {source}")]
    LogFile {
        /// Configured log file path.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// A global tracing subscriber was already installed.
    #[error("logging was already initialized")]
    AlreadyInitialized,
}

/// Installs the global tracing subscriber per `[logging]` config.
///
/// Console output honors `console-colors`; file output (if `file` is non-empty)
/// rotates at `rotate-max-size-mb` keeping `rotate-keep` files, never colored.
pub fn init(config: &LoggingConfig) -> Result<LogGuard, TelemetryError> {
    let console = fmt::layer()
        .with_ansi(config.console_colors)
        .with_target(false)
        .with_filter(EnvFilter::new(config.level.as_str()));

    let (file_layer, file_guard) = if config.file.is_empty() {
        (None, None)
    } else {
        let writer = SizeRotatingWriter::open(
            config.file.clone().into(),
            config.rotate_max_size_mb * 1024 * 1024,
            config.rotate_keep,
        )
        .map_err(|source| TelemetryError::LogFile {
            path: config.file.clone(),
            source,
        })?;
        let (non_blocking, guard) = tracing_appender::non_blocking(writer);
        let layer = fmt::layer()
            .with_ansi(false)
            .with_target(false)
            .with_writer(non_blocking)
            .with_filter(EnvFilter::new(config.level.as_str()));
        (Some(layer), Some(guard))
    };

    tracing_subscriber::registry()
        .with(console)
        .with(file_layer)
        .try_init()
        .map_err(|_| TelemetryError::AlreadyInitialized)?;

    Ok(LogGuard {
        _file_guard: file_guard,
    })
}
