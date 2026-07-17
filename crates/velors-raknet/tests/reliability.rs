//! Deterministic reliability-layer simulation: two sessions exchange datagrams
//! through a lossy, duplicating in-memory "network" with simulated time.
//! Covers ordered delivery under loss, retransmission, split reassembly,
//! duplicate suppression, and the NAK-storm regression.

use std::time::{Duration, SystemTime};

use velors_raknet::sans::Sans;
use velors_raknet::session::input::RakSessionInput;
use velors_raknet::session::output::RakSessionOutput;
use velors_raknet::session::{RakSession, RakSessionId};
use velors_raknet::types::{RakPriority, RakReliability};

const MTU: u16 = 1400;

struct Net {
    a: RakSession,
    b: RakSession,
    now: SystemTime,
    /// Datagram counter used for deterministic loss decisions.
    transit: u64,
    received_by_a: Vec<Box<[u8]>>,
    received_by_b: Vec<Box<[u8]>>,
}

impl Net {
    fn new() -> Self {
        let addr_a = "127.0.0.1:40001".parse().unwrap();
        let addr_b = "127.0.0.1:40002".parse().unwrap();
        Self {
            a: RakSession::new(RakSessionId(1), addr_b, 1, MTU, |_| ()),
            b: RakSession::new(RakSessionId(2), addr_a, 2, MTU, |_| ()),
            // Sessions stamp their timers from the real clock at construction,
            // so the simulated clock must start there too.
            now: SystemTime::now(),
            transit: 0,
            received_by_a: Vec::new(),
            received_by_b: Vec::new(),
        }
    }

    /// Advances time in 10ms steps, moving datagrams between the sessions.
    /// `drop_every` drops every Nth datagram (0 = lossless).
    fn run(&mut self, steps: u32, drop_every: u64) {
        for _ in 0..steps {
            self.now += Duration::from_millis(10);
            let _ = self.a.handle(RakSessionInput::Update(self.now));
            let _ = self.b.handle(RakSessionInput::Update(self.now));

            loop {
                let mut moved = false;
                let mut to_b = Vec::new();
                while let Some(out) = self.a.poll() {
                    match out {
                        RakSessionOutput::Datagram(buf, _) => to_b.push(buf),
                        RakSessionOutput::Packet(buf) => self.received_by_a.push(buf),
                        _ => {}
                    }
                }
                let mut to_a = Vec::new();
                while let Some(out) = self.b.poll() {
                    match out {
                        RakSessionOutput::Datagram(buf, _) => to_a.push(buf),
                        RakSessionOutput::Packet(buf) => self.received_by_b.push(buf),
                        _ => {}
                    }
                }
                for buf in to_b {
                    self.transit += 1;
                    if drop_every != 0 && self.transit.is_multiple_of(drop_every) {
                        continue;
                    }
                    moved = true;
                    let _ = self.b.handle(RakSessionInput::Datagram(buf, self.now));
                }
                for buf in to_a {
                    self.transit += 1;
                    if drop_every != 0 && self.transit.is_multiple_of(drop_every) {
                        continue;
                    }
                    moved = true;
                    let _ = self.a.handle(RakSessionInput::Datagram(buf, self.now));
                }
                if !moved {
                    break;
                }
            }
        }
    }
}

fn payload(i: u32, len: usize) -> Box<[u8]> {
    // First byte 0xFE keeps clear of RakNet's internal online packet ids.
    let mut buf = vec![0xFE; len];
    buf[1..5].copy_from_slice(&i.to_be_bytes());
    buf.into_boxed_slice()
}

#[test]
fn ordered_delivery_survives_heavy_loss() {
    let mut net = Net::new();

    // 40 ordered messages, some large enough to split across datagrams.
    for i in 0..40u32 {
        let len = if i % 7 == 0 { 5000 } else { 64 };
        net.a
            .handle(RakSessionInput::Send(
                payload(i, len),
                RakReliability::ReliableOrdered,
                RakPriority::Normal,
                net.now,
            ))
            .unwrap();
    }

    // Drop every 3rd datagram; retransmissions must close the gaps.
    net.run(400, 3);

    let received: Vec<u32> = net
        .received_by_b
        .iter()
        .map(|buf| u32::from_be_bytes(buf[1..5].try_into().unwrap()))
        .collect();
    assert_eq!(
        received,
        (0..40).collect::<Vec<_>>(),
        "in order, no loss, no dupes"
    );

    // Large payloads reassembled to full size.
    assert!(net.received_by_b.iter().any(|b| b.len() == 5000));
}

#[test]
fn lossless_roundtrip_is_bidirectional() {
    let mut net = Net::new();
    net.a
        .handle(RakSessionInput::Send(
            payload(1, 100),
            RakReliability::ReliableOrdered,
            RakPriority::Normal,
            net.now,
        ))
        .unwrap();
    net.b
        .handle(RakSessionInput::Send(
            payload(2, 100),
            RakReliability::ReliableOrdered,
            RakPriority::Normal,
            net.now,
        ))
        .unwrap();
    net.run(20, 0);
    assert_eq!(net.received_by_b.len(), 1);
    assert_eq!(net.received_by_a.len(), 1);
}

#[test]
fn duplicated_datagrams_deliver_once() {
    let mut net = Net::new();
    net.a
        .handle(RakSessionInput::Send(
            payload(7, 200),
            RakReliability::ReliableOrdered,
            RakPriority::Immediate,
            net.now,
        ))
        .unwrap();

    // Capture the wire datagrams and deliver each twice.
    let mut wire = Vec::new();
    while let Some(out) = net.a.poll() {
        if let RakSessionOutput::Datagram(buf, _) = out {
            wire.push(buf);
        }
    }
    assert!(!wire.is_empty());
    for buf in &wire {
        let _ = net
            .b
            .handle(RakSessionInput::Datagram(buf.clone(), net.now));
    }
    for buf in &wire {
        let _ = net
            .b
            .handle(RakSessionInput::Datagram(buf.clone(), net.now));
    }
    let mut packets = 0;
    while let Some(out) = net.b.poll() {
        if let RakSessionOutput::Packet(_) = out {
            packets += 1;
        }
    }
    assert_eq!(packets, 1, "duplicate datagram must not deliver twice");
}

/// Regression: a late (out-of-order) datagram must not rewind the receive
/// window and re-mark everything after it as lost (upstream NAK-storm bug).
#[test]
fn late_datagram_does_not_cause_nak_storm() {
    let mut net = Net::new();

    // Send two messages producing (at least) two datagrams.
    for i in 0..2u32 {
        net.a
            .handle(RakSessionInput::Send(
                payload(i, 64),
                RakReliability::ReliableOrdered,
                RakPriority::Immediate,
                net.now,
            ))
            .unwrap();
    }
    let mut wire = Vec::new();
    while let Some(out) = net.a.poll() {
        if let RakSessionOutput::Datagram(buf, _) = out {
            wire.push(buf);
        }
    }
    assert!(wire.len() >= 2);

    // Deliver in reverse order (second first, first late).
    for buf in wire.into_iter().rev() {
        let _ = net.b.handle(RakSessionInput::Datagram(buf, net.now));
    }

    // Tick b so it flushes its ACK/NAK state; collect NAKs sent to a.
    net.now += Duration::from_millis(20);
    let _ = net.b.handle(RakSessionInput::Update(net.now));
    let mut nak_count = 0;
    let mut delivered = Vec::new();
    while let Some(out) = net.b.poll() {
        match out {
            RakSessionOutput::Datagram(buf, _) if buf.first().is_some_and(|b| b & 0xE0 == 0xA0) => {
                nak_count += 1;
            }
            RakSessionOutput::Packet(buf) => delivered.push(buf),
            _ => {}
        }
    }
    assert_eq!(nak_count, 0, "no NAKs may be emitted when nothing was lost");

    // Both payloads still delivered, in order.
    let received: Vec<u32> = delivered
        .iter()
        .map(|buf| u32::from_be_bytes(buf[1..5].try_into().unwrap()))
        .collect();
    assert_eq!(received, vec![0, 1]);
}

#[test]
fn oversized_split_is_rejected() {
    use velors_raknet::protocol::codec::RakCodec;
    use velors_raknet::protocol::packets::frame_set::FrameSet;
    use velors_raknet::protocol::types::frame::Frame;

    let mut net = Net::new();

    let mut frame = Frame::new(RakReliability::Reliable, vec![0u8; 16].into_boxed_slice());
    frame.reliable_index = 0;
    frame.split_size = 100_000; // way past MAX_SPLIT_SIZE
    frame.split_id = 1;
    frame.split_index = 0;
    let set = FrameSet {
        sequence: 0,
        frames: vec![frame],
        continuous_send: false,
        needs_b_and_as: true,
        is_pair: false,
    };
    let mut buf = Vec::new();
    set.serialize(&mut buf).unwrap();

    let result = net
        .b
        .handle(RakSessionInput::Datagram(buf.into_boxed_slice(), net.now));
    assert!(
        result.is_err(),
        "hostile split header must error, not allocate"
    );
}
