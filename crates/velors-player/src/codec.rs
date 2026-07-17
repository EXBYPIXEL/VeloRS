//! Per-session game-packet codec: the transform between RakNet payloads and
//! decoded game packets, tracking the compression and encryption transitions.
//!
//! Framing per gophertunnel `Conn.readPacket`/`writePacket` and pmmp
//! `NetworkSession`: a RakNet payload is `0xFE` then, once enabled,
//! `encrypt(compress(batch))`; before `NetworkSettings` neither layer is active
//! and the batch is sent raw. Encryption is the outermost layer and never
//! covers the `0xFE` byte.

use velors_protocol::batch::{self, BATCH_HEADER};
use velors_protocol::compress::{Compression, CompressionError};
use velors_protocol::encrypt::{Encryption, EncryptionError};

/// Errors decoding an inbound RakNet payload.
#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    /// The payload did not start with the `0xFE` game-packet id.
    #[error("not a game-packet batch (missing 0xFE header)")]
    NotABatch,
    /// The payload was empty.
    #[error("empty payload")]
    Empty,
    /// Decryption failed.
    #[error("decryption: {0}")]
    Decrypt(#[from] EncryptionError),
    /// Decompression failed.
    #[error("decompression: {0}")]
    Decompress(#[from] CompressionError),
    /// Splitting the batch into packets failed.
    #[error("batch: {0}")]
    Batch(#[from] velors_protocol::codec::CodecError),
}

/// Owns one session's compression + encryption state.
///
/// Thread affinity: owned by a single session task; encryption counters make it
/// order-sensitive, so it must process that session's packets in wire order.
#[derive(Default)]
pub struct SessionCodec {
    compression: Option<Compression>,
    encryption: Option<Encryption>,
}

impl SessionCodec {
    /// A codec with neither layer active (the initial login state).
    pub fn new() -> Self {
        Self::default()
    }

    /// Enables batch compression (after `NetworkSettings` is negotiated).
    pub fn enable_compression(&mut self, compression: Compression) {
        self.compression = Some(compression);
    }

    /// Enables session encryption (after the handshake is sent).
    pub fn enable_encryption(&mut self, encryption: Encryption) {
        self.encryption = Some(encryption);
    }

    /// True once encryption is active.
    pub fn is_encrypted(&self) -> bool {
        self.encryption.is_some()
    }

    /// Encodes game packets into a single RakNet payload.
    pub fn encode(&mut self, packets: &[Vec<u8>]) -> Vec<u8> {
        let batch = batch::join_packets(packets);
        let mut body = match self.compression {
            // Pre-NetworkSettings: no compression method byte at all.
            None => batch,
            Some(compression) => compression
                .compress(&batch)
                .unwrap_or_else(|_| pass_through(&batch)),
        };
        if let Some(encryption) = self.encryption.as_mut() {
            body = encryption.encrypt(&body);
        }
        let mut out = Vec::with_capacity(body.len() + 1);
        out.push(BATCH_HEADER);
        out.extend_from_slice(&body);
        out
    }

    /// Decodes a RakNet payload into its constituent game packets (each still
    /// header-prefixed; use [`velors_protocol::packets::PacketHeader`] to split).
    pub fn decode(&mut self, payload: &[u8]) -> Result<Vec<Vec<u8>>, CodecError> {
        let (&header, rest) = payload.split_first().ok_or(CodecError::Empty)?;
        if header != BATCH_HEADER {
            return Err(CodecError::NotABatch);
        }

        let decrypted = match self.encryption.as_mut() {
            Some(encryption) => encryption.decrypt(rest)?,
            None => rest.to_vec(),
        };
        let batch = match self.compression {
            Some(compression) => compression.decompress(&decrypted)?,
            None => decrypted,
        };
        Ok(batch::split_packets(&batch)?)
    }
}

/// Fallback when compression fails (should not happen for a Vec target): emit
/// the batch with the "none" method byte so the peer can still decode it.
fn pass_through(batch: &[u8]) -> Vec<u8> {
    Compression::None
        .compress(batch)
        .unwrap_or_else(|_| batch.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packets() -> Vec<Vec<u8>> {
        vec![vec![1u8, 2, 3], vec![9u8; 300], vec![]]
    }

    #[test]
    fn roundtrips_with_no_layers() {
        let mut a = SessionCodec::new();
        let mut b = SessionCodec::new();
        let wire = a.encode(&packets());
        assert_eq!(wire[0], BATCH_HEADER);
        assert_eq!(b.decode(&wire).unwrap(), packets());
    }

    #[test]
    fn roundtrips_with_compression() {
        let mut a = SessionCodec::new();
        let mut b = SessionCodec::new();
        a.enable_compression(Compression::Zlib {
            threshold: 1,
            level: 6,
        });
        b.enable_compression(Compression::Zlib {
            threshold: 1,
            level: 6,
        });
        let wire = a.encode(&packets());
        assert_eq!(b.decode(&wire).unwrap(), packets());
    }

    #[test]
    fn roundtrips_with_compression_and_encryption() {
        let secret = [0x33u8; 48];
        let salt = [0x44u8; 16];
        let mut a = SessionCodec::new();
        let mut b = SessionCodec::new();
        a.enable_compression(Compression::Snappy { threshold: 1 });
        b.enable_compression(Compression::Snappy { threshold: 1 });
        a.enable_encryption(Encryption::new(&secret, &salt));
        b.enable_encryption(Encryption::new(&secret, &salt));

        for _ in 0..3 {
            let wire = a.encode(&packets());
            assert_eq!(b.decode(&wire).unwrap(), packets());
        }
    }

    #[test]
    fn non_batch_payload_is_rejected() {
        let mut codec = SessionCodec::new();
        assert!(matches!(
            codec.decode(&[0x00, 1, 2]),
            Err(CodecError::NotABatch)
        ));
        assert!(matches!(codec.decode(&[]), Err(CodecError::Empty)));
    }

    #[test]
    fn tampered_encrypted_payload_is_rejected() {
        let secret = [0x33u8; 48];
        let salt = [0x44u8; 16];
        let mut a = SessionCodec::new();
        let mut b = SessionCodec::new();
        a.enable_encryption(Encryption::new(&secret, &salt));
        b.enable_encryption(Encryption::new(&secret, &salt));
        let mut wire = a.encode(&packets());
        let last = wire.len() - 1;
        wire[last] ^= 0xFF;
        assert!(b.decode(&wire).is_err());
    }
}
