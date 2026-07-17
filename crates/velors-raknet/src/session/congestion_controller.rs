//! TCP-style congestion control over RakNet datagrams (slow start + congestion
//! avoidance, RTT/RTO estimation per Jacobson/Karels, Karn's rule on resends).
//! Modeled on RakNet's SlidingWindow as mirrored by RakLib.

use crate::util::constants::{CC_ADDITIONAL_VARIANCE_MS, CC_MAX_THRESHOLD_MS};
use std::collections::HashMap;
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug)]
struct InFlight {
    sent_at: SystemTime,
    size: usize,
    /// Karn's rule: never sample RTT from a datagram that was retransmitted.
    retransmitted: bool,
}

#[derive(Clone, Debug)]
pub struct RakCongestionController {
    mtu: usize,

    congestion_window: f64,
    slow_start_threshold: f64,
    /// While set, further losses don't collapse the window again (fast recovery).
    congestion_recovery_sequence: Option<u32>,

    rtt_estimate_ms: f64,
    rtt_deviation_ms: f64,

    bytes_in_flight: usize,
    in_flight: HashMap<u32, InFlight>,
}

impl RakCongestionController {
    pub fn new(mtu: usize) -> Self {
        Self {
            mtu,
            congestion_window: mtu as f64,
            slow_start_threshold: 0.0,
            congestion_recovery_sequence: None,

            rtt_estimate_ms: f64::INFINITY,
            rtt_deviation_ms: f64::INFINITY,

            bytes_in_flight: 0,
            in_flight: HashMap::new(),
        }
    }

    /// Bytes of fresh data the window currently allows.
    pub fn transmission_bandwidth(&self) -> usize {
        (self.congestion_window as usize).saturating_sub(self.bytes_in_flight)
    }

    pub fn retransmission_timeout(&self) -> Duration {
        if self.rtt_estimate_ms.is_infinite() {
            return Duration::from_millis(CC_MAX_THRESHOLD_MS);
        }

        let threshold_ms =
            2.0 * self.rtt_estimate_ms + 4.0 * self.rtt_deviation_ms + CC_ADDITIONAL_VARIANCE_MS;

        Duration::from_millis((threshold_ms as u64).min(CC_MAX_THRESHOLD_MS))
    }

    pub fn rtt(&self) -> Duration {
        if self.rtt_estimate_ms.is_infinite() {
            Duration::from_millis(0)
        } else {
            Duration::from_millis(self.rtt_estimate_ms as u64)
        }
    }

    fn slow_start(&self) -> bool {
        self.slow_start_threshold == 0.0 || self.congestion_window <= self.slow_start_threshold
    }

    pub fn sent(&mut self, seq: u32, size: usize, now: SystemTime) {
        self.bytes_in_flight += size;
        self.in_flight.insert(
            seq,
            InFlight {
                sent_at: now,
                size,
                retransmitted: false,
            },
        );
    }

    /// A datagram timed out and its frames were repackaged under a new sequence.
    pub fn timed_out(&mut self, seq: u32, current_seq: u32) {
        if let Some(entry) = self.in_flight.remove(&seq) {
            self.bytes_in_flight -= entry.size;
        }
        // Collapse once per recovery period, like TCP entering loss recovery.
        if self.congestion_recovery_sequence.is_none() {
            self.slow_start_threshold = (self.congestion_window * 0.5).max(self.mtu as f64);
            self.congestion_window = self.mtu as f64;
            self.congestion_recovery_sequence = Some(current_seq);
        }
    }

    /// The peer NAKed a datagram; its frames were repackaged under a new sequence.
    pub fn nacked(&mut self, seq: u32) {
        if let Some(entry) = self.in_flight.remove(&seq) {
            self.bytes_in_flight -= entry.size;
        }
        if self.congestion_recovery_sequence.is_none() {
            self.slow_start_threshold = (self.congestion_window * 0.75).max(self.mtu as f64);
            self.congestion_recovery_sequence = Some(seq);
        }
    }

    /// Marks a still-tracked datagram as retransmitted without double-counting.
    pub fn mark_retransmitted(&mut self, seq: u32, now: SystemTime) {
        if let Some(entry) = self.in_flight.get_mut(&seq) {
            entry.sent_at = now;
            entry.retransmitted = true;
        }
    }

    pub fn acked(&mut self, now: SystemTime, seq: u32) {
        let Some(entry) = self.in_flight.remove(&seq) else {
            return;
        };
        self.bytes_in_flight -= entry.size;

        if !entry.retransmitted
            && let Ok(rtt) = now.duration_since(entry.sent_at)
        {
            let rtt_ms = rtt.as_secs_f64() * 1000.0;
            if self.rtt_estimate_ms.is_infinite() {
                self.rtt_estimate_ms = rtt_ms;
                self.rtt_deviation_ms = rtt_ms / 2.0;
            } else {
                let d = 0.05;
                let diff = rtt_ms - self.rtt_estimate_ms;
                self.rtt_estimate_ms += d * diff;
                self.rtt_deviation_ms += d * (diff.abs() - self.rtt_deviation_ms);
            }
        }

        // Leave loss recovery once an ack arrives past the recovery point.
        if let Some(recovery) = self.congestion_recovery_sequence
            && seq >= recovery
        {
            self.congestion_recovery_sequence = None;
        }

        if self.slow_start() {
            self.congestion_window += self.mtu as f64;
            if self.slow_start_threshold != 0.0
                && self.congestion_window > self.slow_start_threshold
            {
                self.congestion_window =
                    self.slow_start_threshold + (self.mtu as f64).powi(2) / self.congestion_window;
            }
        } else {
            self.congestion_window += (self.mtu as f64).powi(2) / self.congestion_window;
        }
    }
}
