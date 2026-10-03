//! `[server]` — core identity and limits.

use serde::{Deserialize, Serialize};

use super::{check, check_range};
use crate::error::ValidationError;

/// Core server identity and limits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct ServerConfig {
    /// IPv4 bind address.
    pub address: String,
    /// UDP port for IPv4.
    pub port: u16,
    /// UDP port for IPv6 dual-stack; 0 disables IPv6.
    pub port_v6: u16,
    /// First MOTD line shown in the server list.
    pub motd: String,
    /// Second MOTD line shown in the server list.
    pub sub_motd: String,
    /// Maximum concurrent players.
    pub max_players: u32,
    /// Require Xbox Live authentication.
    pub xbox_auth: bool,
    /// Verify login chains against Mojang's root key.
    pub online_mode: bool,
    /// View distance in chunks.
    pub view_distance: u8,
    /// Simulation ticks per second.
    pub tick_rate: u32,
    /// Server-side message locale.
    pub language: String,
    /// Disconnect message shown on shutdown.
    pub shutdown_message: String,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            address: "0.0.0.0".into(),
            port: 19132,
            port_v6: 19133,
            motd: "A Velors Server".into(),
            sub_motd: "velors.dev".into(),
            max_players: 100,
            // Default off for LAN/dev bring-up so a fresh server is joinable
            // without an Xbox-Live-authenticated client; set both true for a
            // public/production server that must authenticate players.
            xbox_auth: false,
            online_mode: false,
            view_distance: 10,
            tick_rate: 20,
            language: "en_US".into(),
            shutdown_message: "Server closed".into(),
        }
    }
}

impl ServerConfig {
    pub(crate) fn validate(&self, errors: &mut Vec<ValidationError>) {
        check(
            errors,
            "server.address",
            !self.address.is_empty(),
            "must not be empty",
        );
        check(errors, "server.port", self.port != 0, "must not be 0");
        check(
            errors,
            "server.port-v6",
            self.port_v6 == 0 || self.port_v6 != self.port,
            "must differ from server.port (or be 0 to disable IPv6)",
        );
        check(
            errors,
            "server.max-players",
            self.max_players >= 1,
            "must be at least 1",
        );
        check_range(errors, "server.view-distance", self.view_distance, 2, 64);
        check_range(errors, "server.tick-rate", self.tick_rate, 1, 200);
        check(
            errors,
            "server.language",
            !self.language.is_empty(),
            "must not be empty",
        );
    }
}
