use crate::util::constants::{
    AUTOFLUSH_INTERVAL, MAX_CONCURRENT_SPLITS, MAX_ORDERED_QUEUE, MAX_QUEUED_BYTES, MAX_SPLIT_SIZE,
    PING_INTERVAL, SESSION_TIMEOUT,
};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct RakSessionConfig {
    /// Session dies after this long without any inbound datagram.
    pub timeout: Duration,
    /// Keepalive ConnectedPing interval.
    pub ping_interval: Duration,
    /// How often queued frames are flushed into datagrams.
    pub autoflush_interval: Duration,
    /// Cap on bytes waiting in the outbound queue.
    pub max_queued_bytes: usize,
    /// Cap on fragments per split message.
    pub max_split_size: u32,
    /// Cap on concurrently reassembling split messages.
    pub max_concurrent_splits: usize,
    /// Cap on buffered out-of-order frames per ordering channel.
    pub max_ordered_queue: usize,
}

impl Default for RakSessionConfig {
    fn default() -> Self {
        Self {
            timeout: SESSION_TIMEOUT,
            ping_interval: PING_INTERVAL,
            autoflush_interval: AUTOFLUSH_INTERVAL,
            max_queued_bytes: MAX_QUEUED_BYTES,
            max_split_size: MAX_SPLIT_SIZE,
            max_concurrent_splits: MAX_CONCURRENT_SPLITS,
            max_ordered_queue: MAX_ORDERED_QUEUE,
        }
    }
}
