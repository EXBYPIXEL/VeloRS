//! Protocol constants. Values per RakLib/go-raknet unless noted.

use std::time::Duration;

/// RakNet protocol version — single-sourced from velors-protocol.
pub const PROTOCOL: u8 = velors_protocol::version::RAKNET_PROTOCOL_VERSION;

pub const UDP_HEADER_SIZE: u16 = 8;
pub const MIN_MTU_SIZE: u16 = 400;
pub const MAX_MTU_SIZE: u16 = 1492;
pub const DGRAM_HEADER_SIZE: u16 = 4;
pub const DGRAM_MTU_OVERHEAD: u16 = 36;

pub const MAX_ORDERING_CHANNELS: usize = 32;

/// Inbound datagram-sequence / reliable-index dedup window (RakLib window size).
pub const RECV_WINDOW: u32 = 2048;
/// Cap on buffered out-of-order frames per ordering channel.
pub const MAX_ORDERED_QUEUE: usize = 4096;
/// Cap on fragments per split message (RakLib refuses oversized splits).
pub const MAX_SPLIT_SIZE: u32 = 512;
/// Cap on concurrently reassembling split messages per session.
pub const MAX_CONCURRENT_SPLITS: usize = 16;
/// Cap on sequences one ACK/NAK may carry (decompression-bomb guard).
pub const MAX_ACK_SEQUENCES: usize = 8192;

/// Session dies after this long without any inbound datagram (RakLib: 10 s).
pub const SESSION_TIMEOUT: Duration = Duration::from_millis(10_000);
/// Keepalive ConnectedPing interval.
pub const PING_INTERVAL: Duration = Duration::from_millis(2_000);
/// Half-open handshake entries are pruned after this long.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_millis(10_000);

pub const CONNECTION_ATTEMPT_TIMEOUT: Duration = Duration::from_millis(10_000);
pub const CONNECTION_ATTEMPT_INTERVAL: Duration = Duration::from_millis(1_000);
pub const CONNECTION_ATTEMPT_MAX: usize = 10;

/// Offline (unconnected) packets tolerated per address per second before blocking.
pub const OFFLINE_PACKET_LIMIT: u32 = 50;
/// How long an address stays blocked after exceeding the offline packet limit.
pub const OFFLINE_BLOCK_DURATION: Duration = Duration::from_secs(10);

pub const AUTOFLUSH_INTERVAL: Duration = Duration::from_millis(10);

pub const CC_MAX_THRESHOLD_MS: u64 = 2000;
pub const CC_ADDITIONAL_VARIANCE_MS: f64 = 30.0;

pub const MAX_QUEUED_BYTES: usize = 67_108_864;

/// RakNet offline-message magic.
pub const MAGIC: [u8; 16] = [
    0x00, 0xFF, 0xFF, 0x00, 0xFE, 0xFE, 0xFE, 0xFE, 0xFD, 0xFD, 0xFD, 0xFD, 0x12, 0x34, 0x56, 0x78,
];

/// MTU sizes probed by the client during OpenConnectionRequest1 attempts.
pub const MTU_SIZES: [u16; 3] = [MIN_MTU_SIZE, 1200, MAX_MTU_SIZE];
