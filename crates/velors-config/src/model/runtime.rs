//! `[logging]`, `[performance]`, `[watchdog]`, `[memory]`, `[metrics]`, `[debug]`.

use serde::{Deserialize, Serialize};

use super::check;
use crate::error::ValidationError;

/// Minimum severity written to log outputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LogLevel {
    /// Everything, including per-packet traces.
    Trace,
    /// Developer diagnostics.
    Debug,
    /// Normal operation (default).
    Info,
    /// Something needs operator attention.
    Warn,
    /// Failures only.
    Error,
}

impl LogLevel {
    /// The `tracing` filter directive equivalent of this level.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trace => "trace",
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

/// `[logging]` — log output configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct LoggingConfig {
    /// Minimum level written to console and file.
    pub level: LogLevel,
    /// Log file path; empty disables file logging.
    pub file: String,
    /// Rotate the log file when it exceeds this many MiB.
    pub rotate_max_size_mb: u64,
    /// Rotated files kept before the oldest is deleted.
    pub rotate_keep: u32,
    /// false masks player IP addresses in logs (privacy/GDPR).
    pub log_ips: bool,
    /// ANSI colors on the console.
    pub console_colors: bool,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: LogLevel::Info,
            file: "logs/velors.log".into(),
            rotate_max_size_mb: 32,
            rotate_keep: 10,
            log_ips: true,
            console_colors: true,
        }
    }
}

impl LoggingConfig {
    pub(crate) fn validate(&self, errors: &mut Vec<ValidationError>) {
        check(
            errors,
            "logging.rotate-max-size-mb",
            self.rotate_max_size_mb >= 1,
            "must be at least 1",
        );
        check(
            errors,
            "logging.rotate-keep",
            self.rotate_keep >= 1,
            "must be at least 1",
        );
    }
}

/// `[performance]` — thread pools and per-tick budgets.
///
/// Budgets are enforced by velors-telemetry timings: a subsystem exceeding its
/// budget shows up in the timings report, per the per-subsystem budget rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct PerformanceConfig {
    /// rayon worker threads for CPU-bound work; 0 = number of cores.
    pub worker_threads: u32,
    /// tokio I/O threads; 0 = tokio default.
    pub async_io_threads: u32,
    /// Tick independent world regions in parallel.
    pub region_ticking: bool,
    /// Threads dedicated to world generation; 0 = share the worker pool.
    pub chunk_gen_threads: u32,
    /// Per-tick CPU budget for entity ticking, milliseconds.
    pub entity_tick_budget_ms: u64,
    /// Per-tick CPU budget for pathfinding, milliseconds.
    pub pathfinding_budget_ms: u64,
    /// Upper bound on chunk packets sent per tick across all players.
    pub max_chunk_sends_per_tick: u32,
}

impl Default for PerformanceConfig {
    fn default() -> Self {
        Self {
            worker_threads: 0,
            async_io_threads: 0,
            region_ticking: true,
            chunk_gen_threads: 0,
            entity_tick_budget_ms: 10,
            pathfinding_budget_ms: 4,
            max_chunk_sends_per_tick: 4,
        }
    }
}

/// `[watchdog]` — stalled-tick detection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct WatchdogConfig {
    /// Watch the tick loop for stalls.
    pub enabled: bool,
    /// Log a thread dump when a tick stalls this many milliseconds.
    pub stall_warn_ms: u64,
    /// Force-shutdown after a stall of this many milliseconds; 0 = never.
    pub stall_kill_ms: u64,
}

impl Default for WatchdogConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            stall_warn_ms: 5000,
            stall_kill_ms: 60_000,
        }
    }
}

/// `[memory]` — cache ceilings and unload policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct MemoryConfig {
    /// In-memory chunk cache budget, MiB.
    pub world_cache_size_mb: u64,
    /// Unload chunks unused for this many seconds.
    pub unload_unused_chunks_after_secs: u64,
    /// Period of explicit cache-trim passes, in ticks; 0 = disabled.
    pub garbage_collection_period_ticks: u64,
    /// Below this many free MiB, aggressively unload and warn; 0 = off.
    pub low_memory_threshold_mb: u64,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        Self {
            world_cache_size_mb: 256,
            unload_unused_chunks_after_secs: 300,
            garbage_collection_period_ticks: 0,
            low_memory_threshold_mb: 0,
        }
    }
}

/// `[metrics]` — timings and Prometheus exporter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct MetricsConfig {
    /// Collect per-system timings (like Paper's /timings).
    pub timings: bool,
    /// Expose a Prometheus scrape endpoint.
    pub prometheus: bool,
    /// Prometheus HTTP port.
    pub prometheus_port: u16,
}

impl Default for MetricsConfig {
    fn default() -> Self {
        Self {
            timings: true,
            prometheus: false,
            prometheus_port: 9464,
        }
    }
}

/// `[debug]` — developer diagnostics.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct DebugConfig {
    /// Log every packet sent/received.
    pub packet_logging: bool,
    /// With packet-logging, log only these packet names; empty = all.
    pub packet_log_filter: Vec<String>,
    /// Include internal detail in client-visible error messages.
    pub verbose_errors: bool,
    /// Write undecodable packets to disk for bug reports.
    pub dump_invalid_packets: bool,
}
