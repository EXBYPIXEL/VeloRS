//! Game-packet batching: every RakNet payload is `0xFE` followed by a (possibly
//! compressed, possibly encrypted) stream of VarUInt-length-prefixed packets.
//! Per pmmp/BedrockProtocol's PacketBatch and gophertunnel's packet reader.

use std::io::{Cursor, Read};

use crate::codec::{self, CodecError};

/// The RakNet payload prefix marking a Bedrock game-packet batch.
pub const BATCH_HEADER: u8 = 0xFE;

/// Hard cap on packets in one batch (robustness against hostile batches).
pub const MAX_PACKETS_PER_BATCH: usize = 1024;
/// Hard cap on a single decoded packet's size.
pub const MAX_PACKET_SIZE: usize = 8 * 1024 * 1024;

/// Joins encoded packets into one batch stream (no 0xFE, no compression).
pub fn join_packets(packets: &[Vec<u8>]) -> Vec<u8> {
    let total: usize = packets.iter().map(|p| p.len() + 5).sum();
    let mut out = Vec::with_capacity(total);
    for packet in packets {
        // Infallible: writing to a Vec cannot error.
        let _ = codec::write_var_u32(&mut out, packet.len() as u32);
        out.extend_from_slice(packet);
    }
    out
}

/// Splits a batch stream into individual encoded packets, enforcing caps.
pub fn split_packets(stream: &[u8]) -> Result<Vec<Vec<u8>>, CodecError> {
    let mut cursor = Cursor::new(stream);
    let mut packets = Vec::new();
    while (cursor.position() as usize) < stream.len() {
        if packets.len() >= MAX_PACKETS_PER_BATCH {
            return Err(CodecError::LengthCap {
                what: "packets per batch",
                got: packets.len() + 1,
                cap: MAX_PACKETS_PER_BATCH,
            });
        }
        let len = codec::read_var_u32(&mut cursor)? as usize;
        if len > MAX_PACKET_SIZE {
            return Err(CodecError::LengthCap {
                what: "packet in batch",
                got: len,
                cap: MAX_PACKET_SIZE,
            });
        }
        let mut packet = vec![0u8; len];
        cursor.read_exact(&mut packet)?;
        packets.push(packet);
    }
    Ok(packets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batches_roundtrip() {
        let packets = vec![vec![1u8, 2, 3], vec![], vec![0xFF; 300]];
        let stream = join_packets(&packets);
        assert_eq!(split_packets(&stream).unwrap(), packets);
    }

    #[test]
    fn truncated_batch_errors() {
        let mut stream = join_packets(&[vec![9u8; 20]]);
        stream.truncate(stream.len() - 5);
        assert!(split_packets(&stream).is_err());
    }

    #[test]
    fn hostile_packet_length_is_capped() {
        let mut stream = Vec::new();
        crate::codec::write_var_u32(&mut stream, u32::MAX).unwrap();
        assert!(matches!(
            split_packets(&stream),
            Err(CodecError::LengthCap {
                what: "packet in batch",
                ..
            })
        ));
    }
}
