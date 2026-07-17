//! Bedrock server-list MOTD payload for UnconnectedPong.
//!
//! Field order per pmmp RakLibInterface::setName and gophertunnel's ServerStatus:
//! `MCPE;<motd>;<protocol>;<version>;<online>;<max>;<guid>;<sub-motd>;<gamemode>;1;<port4>;<port6>;`

use velors_protocol::version::{GAME_VERSION, PROTOCOL_VERSION};

/// Everything the server list shows about this server.
#[derive(Debug, Clone)]
pub struct Motd {
    /// First MOTD line.
    pub motd: String,
    /// Second MOTD line.
    pub sub_motd: String,
    /// Current player count.
    pub online_players: u32,
    /// Player cap.
    pub max_players: u32,
    /// Server GUID (must match the RakNet listener's GUID).
    pub guid: u64,
    /// Default game mode name shown in the list ("Survival", "Creative", ...).
    pub gamemode: String,
    /// IPv4 game port.
    pub port_v4: u16,
    /// IPv6 game port (clients ignore it when 0).
    pub port_v6: u16,
}

impl Motd {
    /// Renders the pong payload. `;` is stripped from free-text fields since it
    /// is the field separator.
    pub fn render(&self) -> String {
        let clean = |s: &str| s.replace(';', "");
        format!(
            "MCPE;{};{};{};{};{};{};{};{};1;{};{};",
            clean(&self.motd),
            PROTOCOL_VERSION,
            GAME_VERSION,
            self.online_players,
            self.max_players,
            self.guid,
            clean(&self.sub_motd),
            clean(&self.gamemode),
            self.port_v4,
            self.port_v6,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_the_mcpe_field_order() {
        let motd = Motd {
            motd: "A Velors;Server".into(),
            sub_motd: "velors.dev".into(),
            online_players: 3,
            max_players: 100,
            guid: 42,
            gamemode: "Survival".into(),
            port_v4: 19132,
            port_v6: 19133,
        };
        assert_eq!(
            motd.render(),
            format!(
                "MCPE;A VelorsServer;{PROTOCOL_VERSION};{GAME_VERSION};3;100;42;velors.dev;Survival;1;19132;19133;"
            )
        );
    }
}
