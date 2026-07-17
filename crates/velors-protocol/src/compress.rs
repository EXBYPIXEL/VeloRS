//! Batch compression with the modern (1.20.60+) method-id byte.
//!
//! Logic per bedrock-rs `bedrock_network::compression` and pmmp's
//! CompressorWorkerPool: streams below the negotiated threshold are sent with
//! the "none" id so tiny packets skip the compressor entirely.

use std::io::{Read, Write};

const ID_ZLIB: u8 = 0x00;
const ID_SNAPPY: u8 = 0x01;
const ID_NONE: u8 = 0xFF;

/// Cap on decompressed batch size (zip-bomb guard; matches pmmp's limit order).
pub const MAX_DECOMPRESSED_SIZE: usize = 16 * 1024 * 1024;

/// Negotiated batch compression, as advertised in NetworkSettings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    /// Raw deflate (no zlib header).
    Zlib {
        /// Streams shorter than this are sent uncompressed.
        threshold: u16,
        /// Deflate level 1-9.
        level: u32,
    },
    /// Snappy frame-less block format.
    Snappy {
        /// Streams shorter than this are sent uncompressed.
        threshold: u16,
    },
    /// No compression (id byte still present after negotiation).
    None,
}

/// Errors from batch compression.
#[derive(Debug, thiserror::Error)]
pub enum CompressionError {
    /// Compressor/decompressor failure.
    #[error("compression i/o: {0}")]
    Io(#[from] std::io::Error),
    /// The stream declared an algorithm we did not negotiate.
    #[error("unknown compression method id {0:#04x}")]
    UnknownMethod(u8),
    /// Decompressed data exceeded the safety cap.
    #[error("decompressed batch exceeds {MAX_DECOMPRESSED_SIZE} bytes")]
    TooLarge,
    /// The stream was empty.
    #[error("empty compressed stream")]
    Empty,
}

impl Compression {
    /// The algorithm id sent in NetworkSettings (`0` zlib, `1` snappy, `0xFFFF` none).
    pub fn network_settings_id(self) -> u16 {
        match self {
            Self::Zlib { .. } => 0,
            Self::Snappy { .. } => 1,
            Self::None => u16::MAX,
        }
    }

    /// The threshold sent in NetworkSettings.
    pub fn threshold(self) -> u16 {
        match self {
            Self::Zlib { threshold, .. } | Self::Snappy { threshold } => threshold,
            Self::None => 0,
        }
    }

    /// Compresses a batch stream, prefixing the method id.
    pub fn compress(self, src: &[u8]) -> Result<Vec<u8>, CompressionError> {
        if src.len() < self.threshold() as usize || matches!(self, Self::None) {
            let mut out = Vec::with_capacity(src.len() + 1);
            out.push(ID_NONE);
            out.extend_from_slice(src);
            return Ok(out);
        }

        match self {
            Self::Zlib { level, .. } => {
                let mut out = vec![ID_ZLIB];
                let mut encoder =
                    flate2::write::DeflateEncoder::new(&mut out, flate2::Compression::new(level));
                encoder.write_all(src)?;
                encoder.finish()?;
                Ok(out)
            }
            Self::Snappy { .. } => {
                let mut out = vec![ID_SNAPPY];
                let mut encoder = snap::write::FrameEncoder::new(&mut out);
                encoder.write_all(src)?;
                drop(encoder);
                Ok(out)
            }
            Self::None => unreachable!("handled above"),
        }
    }

    /// Decompresses a batch stream according to its method-id byte.
    pub fn decompress(self, src: &[u8]) -> Result<Vec<u8>, CompressionError> {
        let (&method, body) = src.split_first().ok_or(CompressionError::Empty)?;
        match method {
            ID_NONE => Ok(body.to_vec()),
            ID_ZLIB => {
                let mut out = Vec::with_capacity(body.len() * 2);
                let decoder = flate2::read::DeflateDecoder::new(body);
                read_capped(decoder, &mut out)?;
                Ok(out)
            }
            ID_SNAPPY => {
                let mut out = Vec::with_capacity(body.len() * 2);
                let decoder = snap::read::FrameDecoder::new(body);
                read_capped(decoder, &mut out)?;
                Ok(out)
            }
            other => Err(CompressionError::UnknownMethod(other)),
        }
    }
}

fn read_capped<R: Read>(reader: R, out: &mut Vec<u8>) -> Result<(), CompressionError> {
    let mut limited = reader.take(MAX_DECOMPRESSED_SIZE as u64 + 1);
    limited.read_to_end(out)?;
    if out.len() > MAX_DECOMPRESSED_SIZE {
        return Err(CompressionError::TooLarge);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zlib_roundtrips_above_threshold() {
        let compression = Compression::Zlib {
            threshold: 16,
            level: 6,
        };
        let data = vec![7u8; 4096];
        let compressed = compression.compress(&data).unwrap();
        assert_eq!(compressed[0], ID_ZLIB);
        assert!(compressed.len() < data.len());
        assert_eq!(compression.decompress(&compressed).unwrap(), data);
    }

    #[test]
    fn snappy_roundtrips() {
        let compression = Compression::Snappy { threshold: 16 };
        let data = b"velors snappy stream velors snappy stream".repeat(50);
        let compressed = compression.compress(&data).unwrap();
        assert_eq!(compressed[0], ID_SNAPPY);
        assert_eq!(compression.decompress(&compressed).unwrap(), data);
    }

    #[test]
    fn below_threshold_skips_compression() {
        let compression = Compression::Snappy { threshold: 256 };
        let data = b"tiny".to_vec();
        let compressed = compression.compress(&data).unwrap();
        assert_eq!(compressed[0], ID_NONE);
        assert_eq!(compression.decompress(&compressed).unwrap(), data);
    }

    #[test]
    fn unknown_method_is_rejected() {
        let compression = Compression::Snappy { threshold: 0 };
        assert!(matches!(
            compression.decompress(&[0x42, 1, 2, 3]),
            Err(CompressionError::UnknownMethod(0x42))
        ));
    }
}
