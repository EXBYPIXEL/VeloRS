//! Server-side encryption handshake.
//!
//! Flow per gophertunnel `minecraft/protocol/login` + `Conn.enableEncryption`:
//! the server holds an ephemeral P-384 key, derives the ECDH shared secret with
//! the client's identity key, picks a random 16-byte salt, and sends a
//! `ServerToClientHandshake` JWT (ES384, `x5u` = server public key, payload
//! `{"salt": base64(salt)}`). Both sides then key AES from
//! `SHA256(salt ‖ shared_secret)` — see [`crate::encrypt`].

use base64::Engine as _;
use base64::engine::general_purpose::{
    STANDARD as B64, STANDARD_NO_PAD as B64_STD_NOPAD, URL_SAFE_NO_PAD as B64URL,
};
use p384::ecdsa::signature::Signer as _;
use p384::ecdsa::{Signature, SigningKey};
use p384::pkcs8::{DecodePublicKey as _, EncodePublicKey as _};
use rand_core::{OsRng, RngCore as _};

use crate::encrypt::Encryption;

/// Errors building the encryption handshake.
#[derive(Debug, thiserror::Error)]
pub enum HandshakeError {
    /// The client's identity public key could not be parsed.
    #[error("invalid client public key")]
    BadClientKey,
}

/// The server's ephemeral key for the encryption handshake.
///
/// One per session; the private half never leaves the process.
pub struct ServerHandshakeKey {
    signing: SigningKey,
    public_der_b64: String,
}

impl ServerHandshakeKey {
    /// Generates a fresh P-384 handshake key.
    pub fn generate() -> Self {
        let signing = SigningKey::random(&mut OsRng);
        let public = p384::PublicKey::from(signing.verifying_key());
        let der = public
            .to_public_key_der()
            .expect("p384 public key encodes to DER");
        Self {
            signing,
            public_der_b64: B64.encode(der.as_bytes()),
        }
    }

    /// Derives the session cipher and the `ServerToClientHandshake` JWT to send.
    ///
    /// `client_identity_key` is the base64 SPKI DER from the verified login chain.
    pub fn begin_encryption(
        &self,
        client_identity_key: &str,
    ) -> Result<(Encryption, String), HandshakeError> {
        let client_der = B64
            .decode(client_identity_key)
            .map_err(|_| HandshakeError::BadClientKey)?;
        let client_public = p384::PublicKey::from_public_key_der(&client_der)
            .map_err(|_| HandshakeError::BadClientKey)?;

        let secret =
            p384::ecdh::diffie_hellman(self.signing.as_nonzero_scalar(), client_public.as_affine());

        let mut salt = [0u8; 16];
        OsRng.fill_bytes(&mut salt);

        let encryption = Encryption::new(secret.raw_secret_bytes().as_slice(), &salt);
        let token = self.handshake_jwt(&salt);
        Ok((encryption, token))
    }

    /// Builds the ES384 handshake JWT carrying the salt.
    fn handshake_jwt(&self, salt: &[u8; 16]) -> String {
        let header = serde_json::json!({
            "alg": "ES384",
            "x5u": self.public_der_b64,
        });
        // The salt value is standard-base64 (no padding), per gophertunnel's
        // RawStdEncoding — a real client decodes it as standard base64, so the
        // url-safe alphabet would desync the derived key.
        let payload = serde_json::json!({
            "salt": B64_STD_NOPAD.encode(salt),
        });
        let signing_input = format!(
            "{}.{}",
            B64URL.encode(header.to_string()),
            B64URL.encode(payload.to_string()),
        );
        let signature: Signature = self.signing.sign(signing_input.as_bytes());
        format!("{signing_input}.{}", B64URL.encode(signature.to_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::login::verify_client_data;

    /// A stand-in "client": its identity keypair, mirroring the server's ECDH.
    struct FakeClient {
        signing: SigningKey,
        public_der_b64: String,
    }

    impl FakeClient {
        fn new() -> Self {
            let signing = SigningKey::random(&mut OsRng);
            let public = p384::PublicKey::from(signing.verifying_key());
            let der = public.to_public_key_der().unwrap();
            Self {
                signing,
                public_der_b64: B64.encode(der.as_bytes()),
            }
        }

        /// Replays the client's half: verify the JWT, derive the same cipher.
        fn derive(&self, server: &ServerHandshakeKey, token: &str) -> Encryption {
            // The client verifies the JWT with the server public key it carries,
            // then decodes the salt as standard base64 (trimming any padding),
            // exactly as gophertunnel's client does.
            let claims = verify_client_data(token, &server.public_der_b64).unwrap();
            let salt_b64 = claims["salt"].as_str().unwrap().trim_end_matches('=');
            let salt = B64_STD_NOPAD.decode(salt_b64).unwrap();

            let server_public =
                p384::PublicKey::from_public_key_der(&B64.decode(&server.public_der_b64).unwrap())
                    .unwrap();
            let secret = p384::ecdh::diffie_hellman(
                self.signing.as_nonzero_scalar(),
                server_public.as_affine(),
            );
            Encryption::new(secret.raw_secret_bytes().as_slice(), &salt)
        }
    }

    #[test]
    fn server_and_client_derive_the_same_cipher() {
        let server = ServerHandshakeKey::generate();
        let client = FakeClient::new();

        let (mut server_cipher, token) = server.begin_encryption(&client.public_der_b64).unwrap();
        let mut client_cipher = client.derive(&server, &token);

        // Both directions must interoperate.
        let wire = server_cipher.encrypt(b"hello client");
        assert_eq!(client_cipher.decrypt(&wire).unwrap(), b"hello client");
        let wire = client_cipher.encrypt(b"hello server");
        assert_eq!(server_cipher.decrypt(&wire).unwrap(), b"hello server");
    }

    #[test]
    fn salt_uses_the_standard_base64_alphabet() {
        // All-ones bytes encode to '/' groups in standard base64 and '_' in
        // url-safe; a real client decodes the salt as standard, so it must never
        // carry url-safe characters.
        let server = ServerHandshakeKey::generate();
        let token = server.handshake_jwt(&[0xFF; 16]);
        let payload = token.split('.').nth(1).unwrap();
        let json: serde_json::Value =
            serde_json::from_slice(&B64URL.decode(payload).unwrap()).unwrap();
        let salt = json["salt"].as_str().unwrap();
        assert!(
            !salt.contains('-') && !salt.contains('_'),
            "salt must use the standard alphabet, got {salt}"
        );
        assert_eq!(B64_STD_NOPAD.decode(salt).unwrap(), vec![0xFF; 16]);
    }

    #[test]
    fn bad_client_key_is_rejected() {
        let server = ServerHandshakeKey::generate();
        assert!(matches!(
            server.begin_encryption("not base64 !!!"),
            Err(HandshakeError::BadClientKey)
        ));
    }
}
