//! Session encryption: AES-256-CTR with a per-packet SHA-256 trailer.
//!
//! Scheme per gophertunnel's `minecraft/protocol/encryption.go` (mirrored by
//! bedrock-rs): shared secret from ECDH P-384, key = SHA256(salt ‖ secret),
//! IV = key[..12] ‖ [0,0,0,2], and each plaintext gains an 8-byte trailer
//! SHA256(counter_le ‖ payload ‖ key)[..8] before the CTR keystream applies.

use aes::Aes256;
use ctr::Ctr128BE;
use ctr::cipher::{KeyIvInit, StreamCipher};
use sha2::{Digest, Sha256};

/// Errors from session encryption.
#[derive(Debug, thiserror::Error)]
pub enum EncryptionError {
    /// Ciphertext shorter than the mandatory trailer.
    #[error("ciphertext too short ({0} bytes)")]
    TooShort(usize),
    /// The decrypted trailer did not match — tampering or key mismatch.
    #[error("packet checksum mismatch")]
    BadChecksum,
}

/// Duplex AES-256-CTR session cipher.
///
/// Thread affinity: owned by one session task; the two counters make it
/// stateful, so it must never be shared across packets out of order.
///
/// `Debug` deliberately never prints the key or counters.
pub struct Encryption {
    key: [u8; 32],
    encrypt_cipher: Ctr128BE<Aes256>,
    decrypt_cipher: Ctr128BE<Aes256>,
    encrypt_counter: u64,
    decrypt_counter: u64,
}

impl std::fmt::Debug for Encryption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Encryption").finish_non_exhaustive()
    }
}

impl Encryption {
    /// Builds the session cipher from the ECDH shared secret and handshake salt.
    pub fn new(shared_secret: &[u8], salt: &[u8]) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(salt);
        hasher.update(shared_secret);
        let key: [u8; 32] = hasher.finalize().into();

        let mut iv = [0u8; 16];
        iv[..12].copy_from_slice(&key[..12]);
        iv[15] = 2;

        Self {
            encrypt_cipher: Ctr128BE::<Aes256>::new((&key).into(), (&iv).into()),
            decrypt_cipher: Ctr128BE::<Aes256>::new((&key).into(), (&iv).into()),
            key,
            encrypt_counter: 0,
            decrypt_counter: 0,
        }
    }

    fn trailer(&self, payload: &[u8], counter: u64) -> [u8; 8] {
        let mut hasher = Sha256::new();
        hasher.update(counter.to_le_bytes());
        hasher.update(payload);
        hasher.update(self.key);
        let hash = hasher.finalize();
        let mut trailer = [0u8; 8];
        trailer.copy_from_slice(&hash[..8]);
        trailer
    }

    /// Encrypts one batch stream in place (appends the trailer first).
    pub fn encrypt(&mut self, plaintext: &[u8]) -> Vec<u8> {
        let trailer = self.trailer(plaintext, self.encrypt_counter);
        self.encrypt_counter += 1;

        let mut out = Vec::with_capacity(plaintext.len() + trailer.len());
        out.extend_from_slice(plaintext);
        out.extend_from_slice(&trailer);
        self.encrypt_cipher.apply_keystream(&mut out);
        out
    }

    /// Decrypts one batch stream and verifies its trailer.
    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, EncryptionError> {
        if ciphertext.len() < 8 {
            return Err(EncryptionError::TooShort(ciphertext.len()));
        }
        let mut out = ciphertext.to_vec();
        self.decrypt_cipher.apply_keystream(&mut out);

        let (payload, trailer) = out.split_at(out.len() - 8);
        if trailer != self.trailer(payload, self.decrypt_counter) {
            return Err(EncryptionError::BadChecksum);
        }
        self.decrypt_counter += 1;
        out.truncate(out.len() - 8);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (Encryption, Encryption) {
        let secret = [0x11u8; 48];
        let salt = [0x22u8; 16];
        (
            Encryption::new(&secret, &salt),
            Encryption::new(&secret, &salt),
        )
    }

    #[test]
    fn encrypt_decrypt_roundtrips_in_sequence() {
        let (mut server, mut client) = pair();
        for i in 0..5u8 {
            let plaintext = vec![i; 100 + usize::from(i)];
            let wire = server.encrypt(&plaintext);
            assert_ne!(
                wire[..plaintext.len()],
                plaintext[..],
                "must actually encrypt"
            );
            assert_eq!(client.decrypt(&wire).unwrap(), plaintext);
        }
    }

    #[test]
    fn tampered_ciphertext_is_rejected() {
        let (mut server, mut client) = pair();
        let mut wire = server.encrypt(b"authentic");
        wire[3] ^= 0x01;
        assert!(matches!(
            client.decrypt(&wire),
            Err(EncryptionError::BadChecksum)
        ));
    }

    #[test]
    fn out_of_order_counter_is_rejected() {
        let (mut server, mut client) = pair();
        let first = server.encrypt(b"one");
        let second = server.encrypt(b"two");
        // Skipping `first` desynchronizes both keystream and counter.
        assert!(client.decrypt(&second).is_err());
        let _ = first;
    }
}
