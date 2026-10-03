//! `[network]` — transport, compression, encryption, rate limiting, proxy/query/rcon.

use serde::{Deserialize, Serialize};

use super::{check, check_range};
use crate::error::ValidationError;

/// Batch-packet compression algorithm, negotiated in `NetworkSettings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Compression {
    /// Snappy — fastest, Bedrock's modern default.
    Snappy,
    /// Raw zlib (no header), the historical Bedrock algorithm.
    Zlib,
    /// No compression.
    None,
}

/// Transport and session-level network settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct NetworkConfig {
    /// Maximum transmission unit for RakNet datagrams, bytes.
    pub mtu: u16,
    /// Batch compression algorithm.
    pub compression: Compression,
    /// Packets smaller than this many bytes are sent uncompressed.
    pub compression_threshold: u32,
    /// zlib compression level (1–9); ignored for snappy.
    pub compression_level: u32,
    /// Encrypt sessions after login (ECDH → AES-GCM).
    pub encryption: bool,
    /// Seconds of silence before a session is dropped.
    pub timeout_secs: u64,
    /// Per-session inbound packet budget per second.
    pub rate_limit_packets_per_sec: u32,
    /// Per-session inbound byte budget per second.
    pub rate_limit_bytes_per_sec: u32,
    /// Maximum simultaneous sessions from one IP address.
    pub max_sessions_per_ip: u32,
    /// How often (in ticks) the cached MOTD pong payload is refreshed.
    pub motd_refresh_ticks: u32,
    /// WaterdogPE downstream support.
    pub proxy: ProxyConfig,
    /// GS4 server-list query.
    pub query: QueryConfig,
    /// Remote console.
    pub rcon: RconConfig,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            mtu: 1400,
            compression: Compression::Snappy,
            compression_threshold: 256,
            compression_level: 6,
            encryption: true,
            timeout_secs: 30,
            rate_limit_packets_per_sec: 500,
            rate_limit_bytes_per_sec: 262_144,
            max_sessions_per_ip: 3,
            motd_refresh_ticks: 20,
            proxy: ProxyConfig::default(),
            query: QueryConfig::default(),
            rcon: RconConfig::default(),
        }
    }
}

impl NetworkConfig {
    pub(crate) fn validate(&self, errors: &mut Vec<ValidationError>) {
        // RakNet bounds per RakLib: below 576 nothing fits, above 1492 PPPoE fragments.
        check_range(errors, "network.mtu", self.mtu, 576, 1492);
        check_range(
            errors,
            "network.compression-level",
            self.compression_level,
            1,
            9,
        );
        check(
            errors,
            "network.timeout-secs",
            self.timeout_secs >= 1,
            "must be at least 1",
        );
        check(
            errors,
            "network.rate-limit-packets-per-sec",
            self.rate_limit_packets_per_sec >= 1,
            "must be at least 1",
        );
        check(
            errors,
            "network.max-sessions-per-ip",
            self.max_sessions_per_ip >= 1,
            "must be at least 1",
        );
        self.rcon.validate(errors);
        if self.proxy.enabled {
            check(
                errors,
                "network.proxy.trusted-proxies",
                !self.proxy.trusted_proxies.is_empty(),
                "must list at least one proxy IP when the proxy layer is enabled",
            );
        }
    }
}

/// `[network.proxy]` — running as a WaterdogPE downstream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct ProxyConfig {
    /// Accept proxy-forwarded player identity.
    pub enabled: bool,
    /// Only these IPs may forward player identity (spoofing guard).
    pub trusted_proxies: Vec<String>,
    /// Handle `TransferPacket`-based server switching.
    pub accept_transfers: bool,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            trusted_proxies: vec!["127.0.0.1".into()],
            accept_transfers: true,
        }
    }
}

/// `[network.query]` — GS4 server list query protocol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct QueryConfig {
    /// Answer GS4 query packets.
    pub enabled: bool,
    /// Query port (usually the game port).
    pub port: u16,
}

impl Default for QueryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            port: 19132,
        }
    }
}

/// `[network.rcon]` — remote console.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct RconConfig {
    /// Accept RCON connections.
    pub enabled: bool,
    /// RCON TCP port.
    pub port: u16,
    /// RCON password; empty refuses to start with rcon enabled.
    pub password: String,
    /// Maximum simultaneous RCON connections.
    pub max_connections: u32,
}

impl Default for RconConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 25575,
            password: String::new(),
            max_connections: 2,
        }
    }
}

impl RconConfig {
    fn validate(&self, errors: &mut Vec<ValidationError>) {
        if self.enabled {
            check(
                errors,
                "network.rcon.password",
                !self.password.is_empty(),
                "must be set when rcon is enabled — refusing to start with a passwordless remote console",
            );
            check(errors, "network.rcon.port", self.port != 0, "must not be 0");
        }
    }
}
