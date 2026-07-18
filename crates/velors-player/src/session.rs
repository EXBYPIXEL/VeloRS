//! The session driver: wires [`SessionCodec`] and [`LoginSequence`] together so
//! the transport can hand it raw RakNet payloads and get back payloads to send.

use velors_config::{Compression as ConfigCompression, VelorsConfig};
use velors_protocol::compress::Compression;
use velors_protocol::login::{TrustAnchor, VerifiedLogin};
use velors_world::World;

use crate::codec::{CodecError, SessionCodec};
use crate::login::{LoginAction, LoginConfig, LoginSequence};
use crate::spawn::SpawnSequence;

/// What a session wants the transport to do after processing a payload.
#[derive(Debug)]
pub enum SessionOutcome {
    /// Keep going; drain [`Session::poll_send`] for any responses.
    Continue,
    /// Login finished; the game layer (Phase 3) takes over with this identity.
    Complete(Box<VerifiedLogin>),
    /// Close the session after sending pending payloads; reason for the log.
    Disconnect(String),
}

/// One player session, from login through (eventually) gameplay.
///
/// Thread affinity: owned by a single session task. Phase 3 attaches the game
/// state here once login completes.
pub struct Session {
    codec: SessionCodec,
    login: LoginSequence,
    outbound: Vec<Vec<u8>>,
    pending: Vec<Vec<u8>>,
    config: VelorsConfig,
    entity_id: i64,
    spawn: Option<SpawnSequence>,
}

impl Session {
    /// Builds a session for a directly connected client.
    pub fn new(config: &VelorsConfig, now: i64) -> Self {
        Self::with_login(login_config(config, false), config.clone(), now)
    }

    /// Builds a session for a client arriving through a trusted WaterdogPE
    /// proxy: Xbox auth and encryption were handled upstream, so both are off
    /// on the downstream leg (matching WaterdogPE's default transport).
    pub fn new_proxied(config: &VelorsConfig, now: i64) -> Self {
        Self::with_login(login_config(config, true), config.clone(), now)
    }

    /// Builds a session from an explicit [`LoginConfig`], e.g. to supply a
    /// custom trust anchor (a trusted proxy's signing key, or a test root).
    /// The server config takes defaults; override with [`Session::new`] wiring
    /// in production.
    pub fn from_login_config(config: LoginConfig, now: i64) -> Self {
        Self::with_login(config, VelorsConfig::default(), now)
    }

    fn with_login(login: LoginConfig, config: VelorsConfig, now: i64) -> Self {
        Self {
            codec: SessionCodec::new(),
            login: LoginSequence::new(login, now),
            outbound: Vec::new(),
            pending: Vec::new(),
            config,
            entity_id: 1,
            spawn: None,
        }
    }

    /// Assigns this session's entity id (before login completes).
    pub fn set_entity_id(&mut self, entity_id: i64) {
        self.entity_id = entity_id;
    }

    /// Processes one inbound RakNet payload (a game-packet batch).
    ///
    /// `world` backs the post-login layer: chunk streaming and block edits.
    pub fn handle_payload(&mut self, payload: &[u8], world: &mut World) -> SessionOutcome {
        let packets = match self.codec.decode(payload) {
            Ok(p) => p,
            Err(CodecError::Empty) => return SessionOutcome::Continue,
            Err(e) => return SessionOutcome::Disconnect(format!("bad packet: {e}")),
        };

        for packet in packets {
            if let Some(spawn) = self.spawn.as_mut() {
                // Post-login: the spawn/game layer owns the packet stream.
                self.pending
                    .extend(spawn.handle_packet(&packet, &self.config, world).0);
                continue;
            }
            for action in self.login.handle(&packet) {
                if let Some(outcome) = self.apply(action, world) {
                    self.flush_pending();
                    return outcome;
                }
            }
        }
        self.flush_pending();
        SessionOutcome::Continue
    }

    /// Applies one login action; returns a terminal outcome if the sequence ended.
    fn apply(&mut self, action: LoginAction, world: &mut World) -> Option<SessionOutcome> {
        match action {
            LoginAction::Send(packet) => {
                self.pending.push(packet);
                None
            }
            // Codec transitions must not retroactively re-encode already-queued
            // packets, so flush before switching layers.
            LoginAction::EnableCompression(compression) => {
                self.flush_pending();
                self.codec.enable_compression(compression);
                None
            }
            LoginAction::EnableEncryption(encryption) => {
                self.flush_pending();
                self.codec.enable_encryption(*encryption);
                None
            }
            LoginAction::Complete(identity) => {
                let mut spawn = SpawnSequence::new(self.entity_id);
                self.pending
                    .extend(spawn.initial_packets(&self.config, world).0);
                self.spawn = Some(spawn);
                Some(SessionOutcome::Complete(identity))
            }
            LoginAction::Disconnect(reason) => Some(SessionOutcome::Disconnect(reason)),
        }
    }

    /// Encodes any queued packets into one outbound payload.
    fn flush_pending(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let batch = std::mem::take(&mut self.pending);
        self.outbound.push(self.codec.encode(&batch));
    }

    /// Next RakNet payload to transmit, if any.
    pub fn poll_send(&mut self) -> Option<Vec<u8>> {
        if self.outbound.is_empty() {
            None
        } else {
            Some(self.outbound.remove(0))
        }
    }

    /// True once login has finished (successfully or not).
    pub fn login_complete(&self) -> bool {
        self.login.is_complete()
    }
}

/// Resolves a [`LoginConfig`] from the server config.
fn login_config(config: &VelorsConfig, from_trusted_proxy: bool) -> LoginConfig {
    let network = &config.network;
    let compression = match network.compression {
        ConfigCompression::Snappy => Compression::Snappy {
            threshold: clamp_threshold(network.compression_threshold),
        },
        ConfigCompression::Zlib => Compression::Zlib {
            threshold: clamp_threshold(network.compression_threshold),
            level: network.compression_level,
        },
        ConfigCompression::None => Compression::None,
    };

    // A trusted proxy already authenticated the player upstream and speaks to us
    // in the clear, so we neither require Xbox auth nor encrypt this leg.
    let (require_xbox, encryption) = if from_trusted_proxy {
        (false, false)
    } else {
        (
            config.server.xbox_auth && config.server.online_mode,
            network.encryption,
        )
    };

    LoginConfig {
        compression,
        encryption,
        require_xbox,
        trust_anchor: TrustAnchor::Mojang,
        force_resource_packs: config.resource_packs.enabled && config.resource_packs.force_accept,
    }
}

fn clamp_threshold(threshold: u32) -> u16 {
    u16::try_from(threshold).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxied_session_disables_xbox_and_encryption() {
        let mut config = VelorsConfig::default();
        config.server.xbox_auth = true;
        config.server.online_mode = true;
        config.network.encryption = true;

        let direct = login_config(&config, false);
        assert!(direct.require_xbox);
        assert!(direct.encryption);

        let proxied = login_config(&config, true);
        assert!(!proxied.require_xbox);
        assert!(!proxied.encryption);
    }

    #[test]
    fn compression_maps_from_config() {
        let mut config = VelorsConfig::default();
        config.network.compression = ConfigCompression::Zlib;
        config.network.compression_threshold = 512;
        config.network.compression_level = 7;
        let login = login_config(&config, false);
        assert_eq!(
            login.compression,
            Compression::Zlib {
                threshold: 512,
                level: 7
            }
        );
    }
}
