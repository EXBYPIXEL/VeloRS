//! Login JWT chain verification for the certificate-chain login used by
//! protocol 766.
//!
//! Algorithm per pmmp `ProcessLegacyLoginTask`/`AuthJwtHelper` and
//! gophertunnel `login.Parse`: the identity blob is `{"chain": [jwt...]}` of
//! ES384 JWTs. The first token is verified against its own `x5u`; each
//! payload's `identityPublicKey` must equal (and verify) the next token's
//! `x5u`; the chain is Xbox-authenticated iff some `x5u` is Mojang's root key.
//! The last payload carries `extraData` (XUID, name, UUID) and the client's
//! own public key, which must then verify the client-data JWT.

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL};
use p384::ecdsa::signature::Verifier as _;
use p384::ecdsa::{Signature, VerifyingKey};
use p384::pkcs8::DecodePublicKey as _;
use serde::Deserialize;
use uuid::Uuid;

/// Mojang's root public key for certificate-chain logins (base64 SPKI DER),
/// per pmmp ProcessLegacyLoginTask::LEGACY_MOJANG_ROOT_PUBLIC_KEY.
pub const MOJANG_ROOT_PUBLIC_KEY: &str = "MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAECRXueJeTDqNRRgJi/vlRufByu/2G0i2Ebt6YMar5QX/R0DIIyrJMcUpruK4QveTfJSTp3Shlq4Gk34cD/4GUWwkv0DVuzeuB+tXija7HBxii03NHDbPAD0AKnLr2wdAp";

/// Tolerated clock skew for nbf/exp checks (pmmp CLOCK_DRIFT_MAX).
const CLOCK_DRIFT_MAX: i64 = 60;

/// Longest chain accepted (vanilla sends 3).
const MAX_CHAIN_LENGTH: usize = 4;

/// Errors from login verification.
#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    /// The identity blob was not valid JSON of the expected shape.
    #[error("malformed identity payload: {0}")]
    MalformedIdentity(&'static str),
    /// A JWT was structurally invalid.
    #[error("malformed jwt: {0}")]
    MalformedJwt(&'static str),
    /// A signature did not verify.
    #[error("jwt signature invalid")]
    BadSignature,
    /// A public key failed to parse.
    #[error("invalid public key in chain")]
    BadPublicKey,
    /// The chain was empty or too long.
    #[error("chain length {0} outside 1..={MAX_CHAIN_LENGTH}")]
    BadChainLength(usize),
    /// A key in the chain did not match the previous payload's identityPublicKey.
    #[error("chain key mismatch")]
    ChainKeyMismatch,
    /// A token is not yet valid or has expired.
    #[error("token expired or not yet valid")]
    Expired,
    /// The final payload lacked the identity claims.
    #[error("missing identity claims")]
    MissingClaims,
    /// Xbox authentication was required but the chain is not Mojang-anchored.
    #[error("login is not authenticated with Xbox Live")]
    NotXboxAuthenticated,
}

/// Who may anchor a login chain.
#[derive(Debug, Clone)]
pub enum TrustAnchor {
    /// Mojang's production root key (normal servers).
    Mojang,
    /// A custom root (tests, or a trusted proxy's signing key).
    Key(String),
}

impl TrustAnchor {
    fn key_b64(&self) -> &str {
        match self {
            Self::Mojang => MOJANG_ROOT_PUBLIC_KEY,
            Self::Key(key) => key,
        }
    }
}

/// The verified outcome of a login.
#[derive(Debug, Clone)]
pub struct VerifiedLogin {
    /// Xbox user id; empty when not Xbox-authenticated.
    pub xuid: String,
    /// Display name (gamertag).
    pub display_name: String,
    /// Player UUID from the chain.
    pub uuid: Uuid,
    /// The client's identity public key (base64 SPKI), verified against the chain.
    pub identity_public_key: String,
    /// True iff the chain is anchored at the trust anchor.
    pub xbox_authenticated: bool,
}

#[derive(Deserialize)]
struct IdentityBlob {
    chain: Vec<String>,
}

#[derive(Deserialize)]
struct JwtHeader {
    alg: String,
    x5u: String,
}

#[derive(Deserialize)]
struct ChainClaims {
    #[serde(rename = "identityPublicKey")]
    identity_public_key: Option<String>,
    #[serde(rename = "extraData")]
    extra_data: Option<ExtraData>,
    nbf: Option<i64>,
    exp: Option<i64>,
}

#[derive(Deserialize)]
struct ExtraData {
    #[serde(rename = "XUID", default)]
    xuid: String,
    #[serde(rename = "displayName")]
    display_name: String,
    identity: Uuid,
}

/// A split, decoded (but not yet verified) JWT.
struct RawJwt<'a> {
    header: JwtHeader,
    claims: ChainClaims,
    signed_part: &'a str,
    signature: Vec<u8>,
}

fn split_jwt(token: &str) -> Result<RawJwt<'_>, LoginError> {
    let mut parts = token.split('.');
    let (Some(h), Some(p), Some(s), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(LoginError::MalformedJwt(
            "expected three dot-separated parts",
        ));
    };

    let header_bytes = B64URL
        .decode(h)
        .map_err(|_| LoginError::MalformedJwt("header base64"))?;
    let header: JwtHeader = serde_json::from_slice(&header_bytes)
        .map_err(|_| LoginError::MalformedJwt("header json"))?;
    if header.alg != "ES384" {
        return Err(LoginError::MalformedJwt("unsupported algorithm"));
    }

    let payload_bytes = B64URL
        .decode(p)
        .map_err(|_| LoginError::MalformedJwt("payload base64"))?;
    let claims: ChainClaims = serde_json::from_slice(&payload_bytes)
        .map_err(|_| LoginError::MalformedJwt("payload json"))?;

    let signature = B64URL
        .decode(s)
        .map_err(|_| LoginError::MalformedJwt("signature base64"))?;

    let signed_len = h.len() + 1 + p.len();
    Ok(RawJwt {
        header,
        claims,
        signed_part: &token[..signed_len],
        signature,
    })
}

fn verifying_key(b64_spki: &str) -> Result<VerifyingKey, LoginError> {
    let der = B64.decode(b64_spki).map_err(|_| LoginError::BadPublicKey)?;
    let key = p384::PublicKey::from_public_key_der(&der).map_err(|_| LoginError::BadPublicKey)?;
    Ok(VerifyingKey::from(&key))
}

fn verify_signature(jwt: &RawJwt<'_>, key_b64: &str) -> Result<(), LoginError> {
    let key = verifying_key(key_b64)?;
    let signature = Signature::from_slice(&jwt.signature).map_err(|_| LoginError::BadSignature)?;
    key.verify(jwt.signed_part.as_bytes(), &signature)
        .map_err(|_| LoginError::BadSignature)
}

fn check_lifetime(claims: &ChainClaims, now: i64) -> Result<(), LoginError> {
    if let Some(nbf) = claims.nbf
        && nbf > now + CLOCK_DRIFT_MAX
    {
        return Err(LoginError::Expired);
    }
    if let Some(exp) = claims.exp
        && exp < now - CLOCK_DRIFT_MAX
    {
        return Err(LoginError::Expired);
    }
    Ok(())
}

/// Verifies the Login packet's identity blob.
///
/// `require_xbox` mirrors `server.xbox-auth`: when set, an un-anchored chain is
/// rejected. `now` is Unix seconds (parameterized for deterministic tests).
pub fn verify_login_chain(
    identity_json: &str,
    anchor: &TrustAnchor,
    require_xbox: bool,
    now: i64,
) -> Result<VerifiedLogin, LoginError> {
    let blob: IdentityBlob = serde_json::from_str(identity_json)
        .map_err(|_| LoginError::MalformedIdentity("expected {\"chain\": [...]}"))?;
    if blob.chain.is_empty() || blob.chain.len() > MAX_CHAIN_LENGTH {
        return Err(LoginError::BadChainLength(blob.chain.len()));
    }

    match verify_chain(&blob, anchor.key_b64(), now) {
        Ok(verified) => {
            if require_xbox && !verified.xbox_authenticated {
                return Err(LoginError::NotXboxAuthenticated);
            }
            Ok(verified)
        }
        // Online mode demands a fully verified, Mojang-anchored chain.
        Err(e) if require_xbox => Err(e),
        // Offline mode (`online-mode = false`) trusts the client's claimed
        // identity, so a self-signed or otherwise-unverifiable chain is accepted
        // — identity is read from the last token without verifying signatures.
        // The caller logs the reason; the returned login is never Xbox-authed.
        Err(_) => identity_from_chain_unverified(&blob),
    }
}

/// Walks the chain, verifying every signature and lifetime and detecting the
/// Mojang anchor. Returns the identity from the last token; `xbox_authenticated`
/// is true iff some token was signed by the trust anchor.
fn verify_chain(blob: &IdentityBlob, root: &str, now: i64) -> Result<VerifiedLogin, LoginError> {
    let mut xbox_authenticated = false;
    let mut expected_key: Option<String> = None;
    let mut last_claims: Option<ChainClaims> = None;

    for token in &blob.chain {
        let jwt = split_jwt(token)?;

        // The first token vouches for itself via x5u; later tokens must be
        // signed by the key the previous payload promised.
        let signer = match &expected_key {
            None => jwt.header.x5u.clone(),
            Some(expected) => {
                if &jwt.header.x5u != expected {
                    return Err(LoginError::ChainKeyMismatch);
                }
                expected.clone()
            }
        };
        verify_signature(&jwt, &signer)?;
        check_lifetime(&jwt.claims, now)?;

        if signer == root {
            xbox_authenticated = true;
        }

        expected_key.clone_from(&jwt.claims.identity_public_key);
        last_claims = Some(jwt.claims);
    }

    let claims = last_claims.expect("chain verified non-empty");
    let extra = claims.extra_data.ok_or(LoginError::MissingClaims)?;
    let identity_public_key = claims
        .identity_public_key
        .ok_or(LoginError::MissingClaims)?;

    Ok(VerifiedLogin {
        xuid: extra.xuid,
        display_name: extra.display_name,
        uuid: extra.identity,
        identity_public_key,
        xbox_authenticated,
    })
}

/// Reads the player's identity from the last token without verifying any
/// signature — the offline-mode path, where the server trusts the client.
fn identity_from_chain_unverified(blob: &IdentityBlob) -> Result<VerifiedLogin, LoginError> {
    let last = blob.chain.last().ok_or(LoginError::BadChainLength(0))?;
    let jwt = split_jwt(last)?;
    let extra = jwt.claims.extra_data.ok_or(LoginError::MissingClaims)?;
    let identity_public_key = jwt
        .claims
        .identity_public_key
        .ok_or(LoginError::MissingClaims)?;
    Ok(VerifiedLogin {
        xuid: extra.xuid,
        display_name: extra.display_name,
        uuid: extra.identity,
        identity_public_key,
        xbox_authenticated: false,
    })
}

/// Verifies the client-data JWT with the chain-verified identity key and
/// returns its claims (skin, device, locale, ...).
pub fn verify_client_data(
    client_jwt: &str,
    identity_public_key: &str,
) -> Result<serde_json::Value, LoginError> {
    let mut parts = client_jwt.split('.');
    let (Some(h), Some(p), Some(s), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(LoginError::MalformedJwt(
            "expected three dot-separated parts",
        ));
    };

    let key = verifying_key(identity_public_key)?;
    let signature_bytes = B64URL
        .decode(s)
        .map_err(|_| LoginError::MalformedJwt("signature base64"))?;
    let signature =
        Signature::from_slice(&signature_bytes).map_err(|_| LoginError::BadSignature)?;
    let signed_len = h.len() + 1 + p.len();
    key.verify(&client_jwt.as_bytes()[..signed_len], &signature)
        .map_err(|_| LoginError::BadSignature)?;

    let payload = B64URL
        .decode(p)
        .map_err(|_| LoginError::MalformedJwt("payload base64"))?;
    serde_json::from_slice(&payload).map_err(|_| LoginError::MalformedJwt("payload json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use p384::ecdsa::SigningKey;
    use p384::ecdsa::signature::Signer as _;
    use p384::pkcs8::EncodePublicKey as _;

    struct TestKey {
        signing: SigningKey,
        public_b64: String,
    }

    fn generate_key() -> TestKey {
        let signing = SigningKey::random(&mut rand_core::OsRng);
        let public = p384::PublicKey::from(signing.verifying_key());
        let der = public.to_public_key_der().unwrap();
        TestKey {
            signing,
            public_b64: B64.encode(der.as_bytes()),
        }
    }

    fn sign_jwt(key: &TestKey, x5u: &str, payload: &serde_json::Value) -> String {
        let header = serde_json::json!({"alg": "ES384", "x5u": x5u});
        let signed_part = format!(
            "{}.{}",
            B64URL.encode(serde_json::to_vec(&header).unwrap()),
            B64URL.encode(serde_json::to_vec(payload).unwrap()),
        );
        let signature: Signature = key.signing.sign(signed_part.as_bytes());
        format!("{signed_part}.{}", B64URL.encode(signature.to_bytes()))
    }

    /// Builds a vanilla-shaped 3-token chain: self-signed → root-signed → identity.
    fn build_chain(root: &TestKey, now: i64) -> (String, TestKey) {
        let self_signed = generate_key();
        let client = generate_key();

        let jwt1 = sign_jwt(
            &self_signed,
            &self_signed.public_b64,
            &serde_json::json!({
                "identityPublicKey": root.public_b64,
                "nbf": now - 300, "exp": now + 86_400,
            }),
        );
        let intermediate = generate_key();
        let jwt2 = sign_jwt(
            root,
            &root.public_b64,
            &serde_json::json!({
                "identityPublicKey": intermediate.public_b64,
                "nbf": now - 300, "exp": now + 86_400,
            }),
        );
        let jwt3 = sign_jwt(
            &intermediate,
            &intermediate.public_b64,
            &serde_json::json!({
                "identityPublicKey": client.public_b64,
                "extraData": {
                    "XUID": "2535428831XXXX",
                    "displayName": "TestPlayer",
                    "identity": "8f7c4d3a-2f1e-4d5b-9a8c-7e6f5d4c3b2a",
                },
                "nbf": now - 300, "exp": now + 86_400,
            }),
        );

        let identity = serde_json::json!({ "chain": [jwt1, jwt2, jwt3] }).to_string();
        (identity, client)
    }

    const NOW: i64 = 1_752_000_000;

    #[test]
    fn valid_chain_verifies_and_extracts_identity() {
        let root = generate_key();
        let (identity, _) = build_chain(&root, NOW);
        let login = verify_login_chain(
            &identity,
            &TrustAnchor::Key(root.public_b64.clone()),
            true,
            NOW,
        )
        .expect("valid chain");
        assert!(login.xbox_authenticated);
        assert_eq!(login.display_name, "TestPlayer");
        assert_eq!(login.xuid, "2535428831XXXX");
        assert_eq!(
            login.uuid.to_string(),
            "8f7c4d3a-2f1e-4d5b-9a8c-7e6f5d4c3b2a"
        );
    }

    #[test]
    fn client_data_verifies_with_the_chain_key() {
        let root = generate_key();
        let (identity, client_key) = build_chain(&root, NOW);
        let login = verify_login_chain(
            &identity,
            &TrustAnchor::Key(root.public_b64.clone()),
            true,
            NOW,
        )
        .unwrap();

        let client_jwt = sign_jwt(
            &client_key,
            &client_key.public_b64,
            &serde_json::json!({"DeviceOS": 7, "GameVersion": "1.21.50"}),
        );
        let claims = verify_client_data(&client_jwt, &login.identity_public_key).unwrap();
        assert_eq!(claims["GameVersion"], "1.21.50");

        // A different key must not verify.
        let mallory = generate_key();
        let forged = sign_jwt(&mallory, &mallory.public_b64, &serde_json::json!({}));
        assert!(matches!(
            verify_client_data(&forged, &login.identity_public_key),
            Err(LoginError::BadSignature)
        ));
    }

    #[test]
    fn unanchored_chain_fails_when_xbox_required_but_passes_otherwise() {
        let real_root = generate_key();
        let other_root = generate_key();
        let (identity, _) = build_chain(&other_root, NOW);
        let anchor = TrustAnchor::Key(real_root.public_b64.clone());

        assert!(matches!(
            verify_login_chain(&identity, &anchor, true, NOW),
            Err(LoginError::NotXboxAuthenticated)
        ));
        let login = verify_login_chain(&identity, &anchor, false, NOW).unwrap();
        assert!(
            !login.xbox_authenticated,
            "self-consistent chain, but unanchored"
        );
    }

    #[test]
    fn tampered_payload_is_rejected() {
        let root = generate_key();
        let (identity, _) = build_chain(&root, NOW);
        let mut blob: serde_json::Value = serde_json::from_str(&identity).unwrap();
        let jwt3 = blob["chain"][2].as_str().unwrap().to_string();
        let mut parts: Vec<&str> = jwt3.split('.').collect();
        let forged_payload = B64URL.encode(
            serde_json::json!({
                "identityPublicKey": root.public_b64,
                "extraData": {"XUID": "1", "displayName": "Mallory",
                              "identity": "00000000-0000-0000-0000-000000000001"},
            })
            .to_string(),
        );
        parts[1] = &forged_payload;
        let forged = parts.join(".");
        blob["chain"][2] = serde_json::Value::String(forged);

        let blob_str = blob.to_string();
        let anchor = TrustAnchor::Key(root.public_b64.clone());
        assert!(matches!(
            verify_login_chain(&blob_str, &anchor, true, NOW),
            Err(LoginError::BadSignature)
        ));

        // Offline mode (require_xbox = false) trusts the client: the same
        // signature-invalid chain is accepted, identity read from the last token.
        let login = verify_login_chain(&blob_str, &anchor, false, NOW)
            .expect("offline mode accepts unverified chains");
        assert!(!login.xbox_authenticated);
        assert_eq!(login.display_name, "Mallory");
    }

    #[test]
    fn chain_key_substitution_is_rejected() {
        let root = generate_key();
        let (identity, _) = build_chain(&root, NOW);
        let mut blob: serde_json::Value = serde_json::from_str(&identity).unwrap();

        // Replace the middle token with one signed by an unrelated key.
        let mallory = generate_key();
        let forged = sign_jwt(
            &mallory,
            &mallory.public_b64,
            &serde_json::json!({"identityPublicKey": mallory.public_b64}),
        );
        blob["chain"][1] = serde_json::Value::String(forged);

        assert!(matches!(
            verify_login_chain(
                &blob.to_string(),
                &TrustAnchor::Key(root.public_b64.clone()),
                true,
                NOW
            ),
            Err(LoginError::ChainKeyMismatch)
        ));
    }

    #[test]
    fn expired_tokens_are_rejected() {
        let root = generate_key();
        let (identity, _) = build_chain(&root, NOW);
        let far_future = NOW + 100 * 86_400;
        assert!(matches!(
            verify_login_chain(
                &identity,
                &TrustAnchor::Key(root.public_b64.clone()),
                true,
                far_future
            ),
            Err(LoginError::Expired)
        ));
    }

    #[test]
    fn mojang_root_key_parses() {
        verifying_key(MOJANG_ROOT_PUBLIC_KEY)
            .expect("embedded root key must be a valid P-384 SPKI");
    }
}
