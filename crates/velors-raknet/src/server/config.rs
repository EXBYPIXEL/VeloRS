use crate::util::constants;
use rand::random;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct RakServerConfig {
    /// Server GUID advertised in offline replies and pongs.
    pub guid: u64,
    /// Accepted RakNet protocol versions.
    pub protocols: Box<[u8]>,
    /// Total connection cap; excess handshakes get NoFreeIncomingConnections.
    pub max_connections: usize,
    /// Per-IP session cap; 0 = unlimited.
    pub max_sessions_per_ip: usize,
    /// MOTD payload returned in UnconnectedPong.
    pub message: Box<[u8]>,
    pub min_mtu_size: u16,
    pub max_mtu_size: u16,
    /// Offline packets tolerated per address per second before blocking.
    pub offline_packet_limit: u32,
    /// How long an address stays blocked after exceeding the limit.
    pub offline_block_duration: Duration,
    /// Half-open handshakes are pruned after this long.
    pub handshake_timeout: Duration,
    /// Session inactivity timeout, forwarded to each session.
    pub session_timeout: Duration,
}

impl Default for RakServerConfig {
    fn default() -> RakServerConfig {
        Self {
            guid: random(),
            protocols: Box::new([constants::PROTOCOL]),
            max_connections: 100,
            max_sessions_per_ip: 0,
            message: Box::new([]),
            min_mtu_size: constants::MIN_MTU_SIZE,
            max_mtu_size: constants::MAX_MTU_SIZE,
            offline_packet_limit: constants::OFFLINE_PACKET_LIMIT,
            offline_block_duration: constants::OFFLINE_BLOCK_DURATION,
            handshake_timeout: constants::HANDSHAKE_TIMEOUT,
            session_timeout: constants::SESSION_TIMEOUT,
        }
    }
}
