//! The pre-game login state machine.
//!
//! Sequence per pmmp `NetworkSession` + gophertunnel `Conn`:
//! `RequestNetworkSettings` → `NetworkSettings` (enable compression) →
//! `Login` (verify chain) → optional encryption handshake → `PlayStatus`
//! (LoginSuccess) → `ResourcePacksInfo` → response → `ResourcePackStack` →
//! completed. At completion the game layer (Phase 3) takes over with StartGame.

use std::io::Cursor;

use velors_protocol::compress::Compression;
use velors_protocol::encrypt::Encryption;
use velors_protocol::handshake::ServerHandshakeKey;
use velors_protocol::login::{self, TrustAnchor, VerifiedLogin};
use velors_protocol::packets::{
    self, ClientToServerHandshake, Disconnect, DisconnectMessage, GamePacket, Login,
    NetworkSettings, PackResponseStatus, PacketHeader, PlayStatus, RequestNetworkSettings,
    ResourcePackClientResponse, ResourcePackStack, ResourcePacksInfo, ServerToClientHandshake,
};
use velors_protocol::version::{GAME_VERSION, PROTOCOL_VERSION};

/// Everything the login sequence needs, resolved from `[server]`/`[network]`.
#[derive(Debug, Clone)]
pub struct LoginConfig {
    /// Negotiated batch compression.
    pub compression: Compression,
    /// Encrypt the session after login.
    pub encryption: bool,
    /// Require an Xbox-authenticated chain.
    pub require_xbox: bool,
    /// Chain trust anchor.
    pub trust_anchor: TrustAnchor,
    /// Force clients to accept resource packs.
    pub force_resource_packs: bool,
}

/// An effect the driver must apply, in order.
#[derive(Debug)]
pub enum LoginAction {
    /// Send this encoded game packet to the client.
    Send(Vec<u8>),
    /// Switch the session codec to compressed batches.
    EnableCompression(Compression),
    /// Switch the session codec to encrypted batches (applied *after* the
    /// preceding `Send` of the handshake packet).
    EnableEncryption(Box<Encryption>),
    /// The login sequence finished; the game layer takes over.
    Complete(Box<VerifiedLogin>),
    /// Terminate the session after flushing any preceding `Send`.
    Disconnect(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    AwaitNetworkSettings,
    AwaitLogin,
    AwaitHandshake,
    AwaitPackResponse,
    AwaitPackStackResponse,
    Done,
}

/// Drives one session through login. Feed it decoded game packets; it returns
/// the actions to apply.
pub struct LoginSequence {
    state: State,
    config: LoginConfig,
    now: i64,
    identity: Option<VerifiedLogin>,
}

impl LoginSequence {
    /// Starts a fresh login sequence. `now` is Unix seconds (parameterized for
    /// deterministic tests).
    pub fn new(config: LoginConfig, now: i64) -> Self {
        Self {
            state: State::AwaitNetworkSettings,
            config,
            now,
            identity: None,
        }
    }

    /// Processes one decoded game packet (header + body), returning ordered
    /// effects. A malformed or out-of-sequence packet yields a `Disconnect`
    /// action rather than an error — the transport must never panic on input.
    pub fn handle(&mut self, packet: &[u8]) -> Vec<LoginAction> {
        let mut cursor = Cursor::new(packet);
        let Ok(header) = PacketHeader::decode(&mut cursor) else {
            return self.protocol_error("malformed packet header");
        };

        match (self.state, header.id) {
            (State::AwaitNetworkSettings, RequestNetworkSettings::ID) => {
                self.on_request_network_settings(&mut cursor)
            }
            (State::AwaitLogin, Login::ID) => self.on_login(&mut cursor),
            (State::AwaitHandshake, ClientToServerHandshake::ID) => self.on_handshake(),
            (
                State::AwaitPackResponse | State::AwaitPackStackResponse,
                ResourcePackClientResponse::ID,
            ) => self.on_pack_response(&mut cursor),
            (State::Done, _) => Vec::new(), // game layer owns post-login packets
            (state, id) => {
                // The client interleaves informational packets during login
                // (e.g. ClientCacheStatus 0x81); ignoring the ones we don't drive
                // is mandatory — an unexpected packet must never drop the session.
                tracing::debug!("login: ignoring unexpected packet {id} in state {state:?}");
                Vec::new()
            }
        }
    }

    fn on_request_network_settings(&mut self, cursor: &mut Cursor<&[u8]>) -> Vec<LoginAction> {
        let Ok(request) = RequestNetworkSettings::decode_body(cursor) else {
            return self.protocol_error("malformed RequestNetworkSettings");
        };

        if let Some(status) = version_mismatch(request.client_protocol) {
            return self.fail_login(status);
        }

        let settings = NetworkSettings {
            compression_threshold: self.config.compression.threshold(),
            compression_algorithm: self.config.compression.network_settings_id(),
            client_throttle: false,
            client_throttle_threshold: 0,
            client_throttle_scalar: 0.0,
        };
        self.state = State::AwaitLogin;

        // NetworkSettings is the last uncompressed packet; compression turns on
        // for everything after it (both directions).
        vec![
            LoginAction::Send(packets::encode(&settings)),
            LoginAction::EnableCompression(self.config.compression),
        ]
    }

    fn on_login(&mut self, cursor: &mut Cursor<&[u8]>) -> Vec<LoginAction> {
        let Ok(login) = Login::decode_body(cursor) else {
            let raw = *cursor.get_ref();
            let prefix = raw
                .iter()
                .take(24)
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" ");
            return self.protocol_error(&format!(
                "malformed Login ({} bytes, prefix {prefix})",
                raw.len()
            ));
        };

        if let Some(status) = version_mismatch(login.protocol) {
            return self.fail_login(status);
        }

        let verified = match login::verify_login_chain(
            &login.identity,
            &self.config.trust_anchor,
            self.config.require_xbox,
            self.now,
        ) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("login chain rejected: {e}");
                return self.disconnect("Login verification failed");
            }
        };

        // The client-data JWT must be signed by the chain-verified identity key.
        // In offline mode the identity is already trusted, so a failure here is
        // logged but not fatal (the skin/locale blob is non-security-critical).
        if let Err(e) = login::verify_client_data(&login.client, &verified.identity_public_key) {
            if self.config.require_xbox {
                tracing::warn!("client data rejected: {e}");
                return self.disconnect("Client data verification failed");
            }
            tracing::warn!("offline mode: accepting unverified client data ({e})");
        }

        let identity_key = verified.identity_public_key.clone();
        self.identity = Some(verified);

        if self.config.encryption {
            self.begin_encryption(&identity_key)
        } else {
            self.login_success()
        }
    }

    fn begin_encryption(&mut self, client_identity_key: &str) -> Vec<LoginAction> {
        let key = ServerHandshakeKey::generate();
        let (encryption, token) = match key.begin_encryption(client_identity_key) {
            Ok(pair) => pair,
            Err(e) => {
                tracing::debug!("encryption handshake failed: {e}");
                return self.disconnect("Encryption setup failed");
            }
        };

        self.state = State::AwaitHandshake;
        // Order matters: the handshake packet must go out *before* the codec
        // starts encrypting, since the client derives its key from that packet.
        vec![
            LoginAction::Send(packets::encode(&ServerToClientHandshake { token })),
            LoginAction::EnableEncryption(Box::new(encryption)),
        ]
    }

    fn on_handshake(&mut self) -> Vec<LoginAction> {
        self.login_success()
    }

    fn login_success(&mut self) -> Vec<LoginAction> {
        self.state = State::AwaitPackResponse;
        let info = ResourcePacksInfo {
            must_accept: self.config.force_resource_packs,
            ..ResourcePacksInfo::default()
        };
        vec![
            LoginAction::Send(packets::encode(&PlayStatus::LoginSuccess)),
            LoginAction::Send(packets::encode(&info)),
        ]
    }

    fn on_pack_response(&mut self, cursor: &mut Cursor<&[u8]>) -> Vec<LoginAction> {
        let Ok(response) = ResourcePackClientResponse::decode_body(cursor) else {
            return self.protocol_error("malformed ResourcePackClientResponse");
        };

        match response.status {
            PackResponseStatus::Refused => {
                if self.config.force_resource_packs {
                    self.disconnect("You must accept resource packs to join")
                } else {
                    // No packs to enforce: treat refusal as "nothing to send".
                    self.send_pack_stack()
                }
            }
            // We serve no packs, so the client always reaches "have all" directly.
            PackResponseStatus::HaveAllPacks => self.send_pack_stack(),
            PackResponseStatus::Completed => self.complete(),
            PackResponseStatus::SendPacks => {
                // We advertised no packs; a request to download is a protocol
                // violation. Pack chunk serving arrives with Phase 12.
                self.disconnect("Requested packs that were not offered")
            }
            PackResponseStatus::None => Vec::new(),
        }
    }

    fn send_pack_stack(&mut self) -> Vec<LoginAction> {
        self.state = State::AwaitPackStackResponse;
        let stack = ResourcePackStack {
            must_accept: self.config.force_resource_packs,
            game_version: GAME_VERSION.into(),
            ..ResourcePackStack::default()
        };
        vec![LoginAction::Send(packets::encode(&stack))]
    }

    fn complete(&mut self) -> Vec<LoginAction> {
        self.state = State::Done;
        let identity = self
            .identity
            .take()
            .expect("identity set before completion");
        vec![LoginAction::Complete(Box::new(identity))]
    }

    fn fail_login(&mut self, status: PlayStatus) -> Vec<LoginAction> {
        self.state = State::Done;
        vec![
            LoginAction::Send(packets::encode(&status)),
            LoginAction::Disconnect(format!("login failed: {status:?}")),
        ]
    }

    fn disconnect(&mut self, reason: &str) -> Vec<LoginAction> {
        self.state = State::Done;
        let packet = Disconnect {
            reason: 0,
            message: Some(DisconnectMessage {
                message: reason.to_string(),
                filtered_message: String::new(),
            }),
        };
        vec![
            LoginAction::Send(packets::encode(&packet)),
            LoginAction::Disconnect(reason.to_string()),
        ]
    }

    fn protocol_error(&mut self, detail: &str) -> Vec<LoginAction> {
        // Surface the detail at a visible level: a rejected login is exactly what
        // an operator needs to diagnose, and the generic client-facing "Protocol
        // error" otherwise hides which step failed.
        tracing::warn!("login protocol error: {detail}");
        self.disconnect("Protocol error")
    }

    /// True once the client has finished login (Phase 3 takes over).
    pub fn is_complete(&self) -> bool {
        self.state == State::Done
    }
}

/// Maps a client protocol version to the failure status, if incompatible.
fn version_mismatch(client_protocol: i32) -> Option<PlayStatus> {
    match client_protocol.cmp(&PROTOCOL_VERSION) {
        std::cmp::Ordering::Less => Some(PlayStatus::FailedClientOutdated),
        std::cmp::Ordering::Greater => Some(PlayStatus::FailedServerOutdated),
        std::cmp::Ordering::Equal => None,
    }
}
