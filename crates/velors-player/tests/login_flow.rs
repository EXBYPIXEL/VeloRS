//! End-to-end login-flow tests: a scripted client drives a real [`Session`]
//! through NetworkSettings, a verified login chain, the encryption handshake,
//! and the resource-pack sequence — exercising the same codecs and crypto a
//! real 1.21.50 client would.

use std::io::Cursor;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL};
use p384::ecdsa::signature::Signer as _;
use p384::ecdsa::{Signature, SigningKey};
use p384::pkcs8::{DecodePublicKey as _, EncodePublicKey as _};

use velors_config::VelorsConfig;
use velors_player::codec::SessionCodec;
use velors_player::{LoginConfig, Session, SessionOutcome};
use velors_protocol::compress::Compression;
use velors_protocol::encrypt::Encryption;
use velors_protocol::login::TrustAnchor;
use velors_protocol::packets::{
    self, ClientToServerHandshake, GamePacket, Login, NetworkSettings, PackResponseStatus,
    PacketHeader, PlayStatus, RequestNetworkSettings, ResourcePackClientResponse,
    ResourcePackStack, ResourcePacksInfo, ServerToClientHandshake,
};
use velors_protocol::version::PROTOCOL_VERSION;

const NOW: i64 = 1_752_000_000;

fn key_pair() -> (SigningKey, String) {
    let signing = SigningKey::random(&mut rand_core::OsRng);
    let public = p384::PublicKey::from(signing.verifying_key());
    let der = public.to_public_key_der().unwrap();
    (signing, B64.encode(der.as_bytes()))
}

fn sign(signing: &SigningKey, x5u: &str, payload: &serde_json::Value) -> String {
    let header = serde_json::json!({"alg": "ES384", "x5u": x5u});
    let input = format!(
        "{}.{}",
        B64URL.encode(serde_json::to_vec(&header).unwrap()),
        B64URL.encode(serde_json::to_vec(payload).unwrap()),
    );
    let sig: Signature = signing.sign(input.as_bytes());
    format!("{input}.{}", B64URL.encode(sig.to_bytes()))
}

/// A scripted client: mirrors the server's codec transitions and holds the keys
/// and blobs to complete a login and the encryption handshake.
struct ScriptedClient {
    codec: SessionCodec,
    identity_signing: SigningKey,
    identity_blob: String,
    client_data: String,
}

impl ScriptedClient {
    /// Builds a client whose chain is rooted at `root` (self-signed -> root ->
    /// identity, the vanilla shape).
    fn new(root_signing: &SigningKey, root_public_b64: &str) -> Self {
        let (identity_signing, identity_public_b64) = key_pair();

        let (self_signing, self_public_b64) = key_pair();
        let jwt1 = sign(
            &self_signing,
            &self_public_b64,
            &serde_json::json!({
                "identityPublicKey": root_public_b64,
                "nbf": NOW - 300, "exp": NOW + 86_400,
            }),
        );
        let (mid_signing, mid_public_b64) = key_pair();
        let jwt2 = sign(
            root_signing,
            root_public_b64,
            &serde_json::json!({
                "identityPublicKey": mid_public_b64,
                "nbf": NOW - 300, "exp": NOW + 86_400,
            }),
        );
        let jwt3 = sign(
            &mid_signing,
            &mid_public_b64,
            &serde_json::json!({
                "identityPublicKey": identity_public_b64,
                "extraData": {
                    "XUID": "2535400000000000",
                    "displayName": "Steve",
                    "identity": "01020304-0506-0708-090a-0b0c0d0e0f10",
                },
                "nbf": NOW - 300, "exp": NOW + 86_400,
            }),
        );
        let identity_blob = serde_json::json!({ "chain": [jwt1, jwt2, jwt3] }).to_string();
        let client_data = sign(
            &identity_signing,
            &identity_public_b64,
            &serde_json::json!({"DeviceOS": 7, "GameVersion": "1.21.50"}),
        );

        Self {
            codec: SessionCodec::new(),
            identity_signing,
            identity_blob,
            client_data,
        }
    }

    fn send<P: GamePacket>(&mut self, packet: &P) -> Vec<u8> {
        self.codec.encode(&[packets::encode(packet)])
    }

    fn recv(&mut self, payload: &[u8]) -> Vec<(u32, Vec<u8>)> {
        self.codec
            .decode(payload)
            .unwrap()
            .into_iter()
            .map(|packet| {
                let mut cursor = Cursor::new(packet.as_slice());
                let header = PacketHeader::decode(&mut cursor).unwrap();
                let body = packet[usize::try_from(cursor.position()).unwrap()..].to_vec();
                (header.id, body)
            })
            .collect()
    }

    /// Derives the session cipher from the server handshake JWT (client half of
    /// the ECDH exchange) and switches the client codec to it.
    fn complete_encryption(&mut self, token: &str) {
        let mut parts = token.split('.');
        let header: serde_json::Value =
            serde_json::from_slice(&B64URL.decode(parts.next().unwrap()).unwrap()).unwrap();
        let payload: serde_json::Value =
            serde_json::from_slice(&B64URL.decode(parts.next().unwrap()).unwrap()).unwrap();

        let server_public_b64 = header["x5u"].as_str().unwrap();
        let salt = B64URL.decode(payload["salt"].as_str().unwrap()).unwrap();
        let server_public =
            p384::PublicKey::from_public_key_der(&B64.decode(server_public_b64).unwrap()).unwrap();
        let secret = p384::ecdh::diffie_hellman(
            self.identity_signing.as_nonzero_scalar(),
            server_public.as_affine(),
        );
        self.codec
            .enable_encryption(Encryption::new(secret.raw_secret_bytes().as_slice(), &salt));
    }
}

/// Feeds a payload to the session and drains its replies through the client codec.
fn exchange(
    session: &mut Session,
    client: &mut ScriptedClient,
    payload: &[u8],
    world: &mut velors_world::World,
) -> Vec<(u32, Vec<u8>)> {
    let outcome = session.handle_payload(payload, world);
    assert!(
        matches!(outcome, SessionOutcome::Continue),
        "unexpected {outcome:?}"
    );
    let mut replies = Vec::new();
    while let Some(reply) = session.poll_send() {
        replies.extend(client.recv(&reply));
    }
    replies
}

fn play_status(body: &[u8]) -> PlayStatus {
    PlayStatus::decode_body(&mut Cursor::new(body)).unwrap()
}

/// A session whose login sequence trusts our test root (rather than Mojang),
/// with the rest of the flow identical to production.
fn test_session(root_public_b64: &str, encryption: bool) -> Session {
    let compression = Compression::Zlib {
        threshold: 1,
        level: 6,
    };
    Session::from_login_config(
        LoginConfig {
            compression,
            encryption,
            require_xbox: false,
            trust_anchor: TrustAnchor::Key(root_public_b64.to_string()),
            force_resource_packs: false,
        },
        NOW,
    )
}

/// Drives NetworkSettings + Login, leaving the session ready for the encryption
/// handshake (if any) or the resource-pack phase.
fn negotiate(
    session: &mut Session,
    client: &mut ScriptedClient,
    world: &mut velors_world::World,
) -> Vec<(u32, Vec<u8>)> {
    let payload = client.send(&RequestNetworkSettings {
        client_protocol: PROTOCOL_VERSION,
    });
    let replies = exchange(session, client, &payload, world);
    assert_eq!(replies[0].0, NetworkSettings::ID);
    let settings = NetworkSettings::decode_body(&mut Cursor::new(replies[0].1.as_slice())).unwrap();
    client.codec.enable_compression(Compression::Zlib {
        threshold: settings.compression_threshold,
        level: 6,
    });

    let login = Login {
        protocol: PROTOCOL_VERSION,
        identity: client.identity_blob.clone(),
        client: client.client_data.clone(),
    };
    let payload = client.send(&login);
    exchange(session, client, &payload, world)
}

/// Runs the resource-pack sequence to completion, returning the login outcome.
fn finish_packs(
    session: &mut Session,
    client: &mut ScriptedClient,
    world: &mut velors_world::World,
) -> velors_player::VerifiedLogin {
    let payload = client.send(&ResourcePackClientResponse {
        status: PackResponseStatus::HaveAllPacks,
        pack_ids: vec![],
    });
    let replies = exchange(session, client, &payload, world);
    assert_eq!(replies[0].0, ResourcePackStack::ID);

    let payload = client.send(&ResourcePackClientResponse {
        status: PackResponseStatus::Completed,
        pack_ids: vec![],
    });
    match session.handle_payload(&payload, world) {
        SessionOutcome::Complete(identity) => *identity,
        other => panic!("expected completion, got {other:?}"),
    }
}

#[test]
fn full_login_unencrypted() {
    let (root_signing, root_public) = key_pair();
    let mut client = ScriptedClient::new(&root_signing, &root_public);
    let mut session = test_session(&root_public, false);
    let mut world = velors_world::World::in_memory("login-tests", 1);

    let replies = negotiate(&mut session, &mut client, &mut world);
    assert_eq!(replies[0].0, PlayStatus::ID);
    assert_eq!(play_status(&replies[0].1), PlayStatus::LoginSuccess);
    assert_eq!(replies[1].0, ResourcePacksInfo::ID);

    let identity = finish_packs(&mut session, &mut client, &mut world);
    assert_eq!(identity.display_name, "Steve");
    assert_eq!(
        identity.uuid.to_string(),
        "01020304-0506-0708-090a-0b0c0d0e0f10"
    );
    assert!(session.login_complete());
}

#[test]
fn full_login_encrypted() {
    let (root_signing, root_public) = key_pair();
    let mut client = ScriptedClient::new(&root_signing, &root_public);
    let mut session = test_session(&root_public, true);
    let mut world = velors_world::World::in_memory("login-tests", 1);

    let replies = negotiate(&mut session, &mut client, &mut world);
    assert_eq!(
        replies[0].0,
        ServerToClientHandshake::ID,
        "encryption handshake"
    );
    let handshake =
        ServerToClientHandshake::decode_body(&mut Cursor::new(replies[0].1.as_slice())).unwrap();
    client.complete_encryption(&handshake.token);

    // From here the whole conversation is encrypted; the codecs must stay in sync.
    let payload = client.send(&ClientToServerHandshake);
    let replies = exchange(&mut session, &mut client, &payload, &mut world);
    assert_eq!(replies[0].0, PlayStatus::ID);
    assert_eq!(play_status(&replies[0].1), PlayStatus::LoginSuccess);
    assert_eq!(replies[1].0, ResourcePacksInfo::ID);

    let identity = finish_packs(&mut session, &mut client, &mut world);
    assert_eq!(identity.display_name, "Steve");
    // The chain is anchored at the configured trust anchor, so it counts as
    // authenticated against it (a real server anchors at Mojang's key).
    assert!(identity.xbox_authenticated);
}

#[test]
fn mojang_anchor_rejects_a_self_rooted_chain() {
    let (root_signing, root_public) = key_pair();
    let mut client = ScriptedClient::new(&root_signing, &root_public);

    let mut config = VelorsConfig::default();
    config.network.compression = velors_config::Compression::Zlib;
    config.network.compression_threshold = 1;
    config.network.encryption = false;
    config.server.xbox_auth = true;
    config.server.online_mode = true;
    // Default Session::new uses the real Mojang trust anchor.
    let mut session = Session::new(&config, NOW);
    let mut world = velors_world::World::in_memory("login-tests", 1);

    let payload = client.send(&RequestNetworkSettings {
        client_protocol: PROTOCOL_VERSION,
    });
    let replies = exchange(&mut session, &mut client, &payload, &mut world);
    let settings = NetworkSettings::decode_body(&mut Cursor::new(replies[0].1.as_slice())).unwrap();
    client.codec.enable_compression(Compression::Zlib {
        threshold: settings.compression_threshold,
        level: 6,
    });

    let payload = client.send(&Login {
        protocol: PROTOCOL_VERSION,
        identity: client.identity_blob.clone(),
        client: client.client_data.clone(),
    });
    let outcome = session.handle_payload(&payload, &mut world);
    assert!(
        matches!(outcome, SessionOutcome::Disconnect(_)),
        "forged chain must be refused"
    );
}

#[test]
fn outdated_client_is_told_to_update() {
    let (root_signing, root_public) = key_pair();
    let mut client = ScriptedClient::new(&root_signing, &root_public);
    let mut session = test_session(&root_public, false);
    let mut world = velors_world::World::in_memory("login-tests", 1);

    let mut replies = Vec::new();
    let payload = client.send(&RequestNetworkSettings {
        client_protocol: PROTOCOL_VERSION - 1,
    });
    let _ = session.handle_payload(&payload, &mut world);
    while let Some(reply) = session.poll_send() {
        replies.extend(client.recv(&reply));
    }
    assert!(replies.iter().any(|(id, body)| {
        *id == PlayStatus::ID && play_status(body) == PlayStatus::FailedClientOutdated
    }));
}
