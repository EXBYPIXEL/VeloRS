//! One RakNet connection: reliability, ordering, splits, keepalive, congestion.
//!
//! Sans-I/O: inputs arrive via [`Sans::handle`], effects leave via [`Sans::poll`].
//! Reliability semantics per RakLib's Send/ReceiveReliabilityLayer: datagram and
//! reliable-index dedup windows, stale sequenced drops, bounded ordering queues,
//! capped split reassembly, and loss recovery that repackages frames into new
//! datagrams.

pub mod config;
pub mod congestion_controller;
pub mod error;
pub mod input;
pub mod output;
pub mod state;

use crate::protocol::codec::RakCodec;
use crate::protocol::packets::ack::Ack;
use crate::protocol::packets::connected_ping::ConnectedPing;
use crate::protocol::packets::connected_pong::ConnectedPong;
use crate::protocol::packets::disconnect::Disconnect;
use crate::protocol::packets::frame_set::FrameSet;
use crate::protocol::types::frame::Frame;
use crate::sans::Sans;
use crate::session::congestion_controller::RakCongestionController;
use crate::session::error::RakSessionError;
use crate::session::input::RakSessionInput;
use crate::session::output::RakSessionOutput;
use crate::types::priority::RakPriority;
use crate::types::reliability::RakReliability;
use crate::util::constants::{DGRAM_HEADER_SIZE, DGRAM_MTU_OVERHEAD, RECV_WINDOW, UDP_HEADER_SIZE};
use crate::util::socket_addr::get_overhead;
use crate::util::{flags, packet_id};
use config::RakSessionConfig;
use state::RakSessionState;
use std::cmp::{Reverse, min};
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::mem::take;
use std::net::SocketAddr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tracing::debug;

#[derive(Default, Copy, Clone, Debug, Ord, PartialOrd, Eq, PartialEq, Hash)]
pub struct RakSessionId(pub u64);

/// Inbound dedup window over u32 indices (datagram sequences, reliable indices).
///
/// Everything below `start` is a duplicate; inside the window a seen-set decides.
/// Mirrors RakLib's ReliableWindow behavior.
#[derive(Clone, Debug, Default)]
struct RecvWindow {
    start: u32,
    seen: HashSet<u32>,
}

enum WindowAccept {
    Fresh,
    Duplicate,
    TooFarAhead,
}

impl RecvWindow {
    fn accept(&mut self, index: u32) -> WindowAccept {
        if index < self.start {
            return WindowAccept::Duplicate;
        }
        if index >= self.start + RECV_WINDOW {
            return WindowAccept::TooFarAhead;
        }
        if !self.seen.insert(index) {
            return WindowAccept::Duplicate;
        }
        // Advance over the contiguous prefix to keep the seen-set small.
        while self.seen.remove(&self.start) {
            self.start += 1;
        }
        WindowAccept::Fresh
    }
}

#[derive(Clone, Debug)]
pub struct RakSession {
    pub id: RakSessionId,
    pub addr: SocketAddr,
    pub state: RakSessionState,
    guid: u64,
    mtu: u16,
    config: RakSessionConfig,

    last_tick: SystemTime,
    last_ping: SystemTime,
    last_recv: SystemTime,
    last_pong: SystemTime,

    congestion_controller: RakCongestionController,

    queue: VecDeque<(Box<[u8]>, SocketAddr)>,

    /// Sequences to ACK next tick (also re-ACKs duplicates so the peer stops resending).
    sequences_recv: HashSet<u32>,
    /// Sequences to NAK next tick.
    sequences_lost: HashSet<u32>,

    outbound_seq: u32,
    outbound_spl: u16,
    outbound_rel: u32,
    outbound_queue: VecDeque<Frame>,
    outbound_queued_bytes: usize,
    outbound_cache: HashMap<u32, FrameSet>,
    outbound_resend: BinaryHeap<(Reverse<SystemTime>, u32)>,
    outbound_ord_idx: [u32; 32],
    outbound_seq_idx: [u32; 32],

    /// Next expected datagram sequence (highest seen + 1); never rewinds.
    inbound_next_seq: u32,
    inbound_window: RecvWindow,
    inbound_reliable_window: RecvWindow,
    inbound_spl_queue: HashMap<u16, HashMap<u32, Frame>>,
    inbound_ord_queue: HashMap<u8, HashMap<u32, Frame>>,
    inbound_ord_queued: usize,
    inbound_ord_idx: [u32; 32],
    inbound_seq_idx: [u32; 32],

    output: VecDeque<RakSessionOutput>,
}

impl Sans for RakSession {
    type Input = RakSessionInput;
    type Output = RakSessionOutput;
    type Error = RakSessionError;

    fn handle(&mut self, msg: Self::Input) -> Result<(), Self::Error> {
        if matches!(self.state, RakSessionState::Disconnected) {
            return Err(RakSessionError::Closed);
        }

        match msg {
            RakSessionInput::Datagram(buf, now) => {
                self.last_recv = now;

                let Some(&b) = buf.first() else {
                    return Ok(());
                };

                let mut cursor = Cursor::new(buf.as_ref());
                match b {
                    _ if b & flags::VALID == 0 => debug!(
                        "received unknown online packet {:#04X} from {}",
                        b, self.addr
                    ),
                    _ if b & (flags::ACK | flags::NACK) != 0 => {
                        self.handle_ack(&mut cursor, now)?;
                    }
                    _ => self.handle_frame_set(&mut cursor, now)?,
                }
            }
            RakSessionInput::Send(buf, reliability, priority, now) => {
                self.send_frame(Frame::new(reliability, buf), priority, now)?;
            }
            RakSessionInput::Update(now) => self.handle_timeout(now)?,
            RakSessionInput::Disconnect(now) => self.disconnect(true, now)?,
        }
        Ok(())
    }

    fn poll(&mut self) -> Option<Self::Output> {
        self.output.pop_front()
    }
}

impl RakSession {
    pub fn new<F>(id: RakSessionId, addr: SocketAddr, guid: u64, mtu: u16, conf: F) -> Self
    where
        F: FnOnce(&mut RakSessionConfig),
    {
        let mtu = mtu - UDP_HEADER_SIZE - get_overhead(&addr);
        let mut config = RakSessionConfig::default();
        conf(&mut config);

        let now = SystemTime::now();

        Self {
            id,
            addr,
            guid,
            mtu,
            config,

            last_tick: now,
            last_ping: now,
            last_recv: now,
            last_pong: now,

            state: RakSessionState::Connected,
            congestion_controller: RakCongestionController::new(mtu as usize),

            queue: VecDeque::new(),

            sequences_recv: HashSet::new(),
            sequences_lost: HashSet::new(),

            outbound_seq: 0,
            outbound_spl: 0,
            outbound_rel: 0,
            outbound_queue: VecDeque::new(),
            outbound_queued_bytes: 0,
            outbound_cache: HashMap::new(),
            outbound_resend: BinaryHeap::new(),
            outbound_ord_idx: [0; 32],
            outbound_seq_idx: [0; 32],

            inbound_next_seq: 0,
            inbound_window: RecvWindow::default(),
            inbound_reliable_window: RecvWindow::default(),
            inbound_spl_queue: HashMap::new(),
            inbound_ord_queue: HashMap::new(),
            inbound_ord_queued: 0,
            inbound_ord_idx: [0; 32],
            inbound_seq_idx: [0; 32],

            output: VecDeque::new(),
        }
    }

    pub fn get_addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn get_state(&self) -> RakSessionState {
        self.state
    }

    pub fn get_guid(&self) -> u64 {
        self.guid
    }

    fn handle_timeout(&mut self, now: SystemTime) -> Result<(), RakSessionError> {
        if now >= self.last_recv + self.config.timeout {
            debug!(
                "detected stale connection from {}, disconnecting...",
                self.addr
            );

            self.disconnect(true, now)?;
            return Ok(());
        }

        if now >= self.last_tick + self.config.autoflush_interval {
            self.tick(now)?;

            self.last_tick = now;
        }

        if now >= self.last_ping + self.config.ping_interval {
            let ping = ConnectedPing {
                timestamp: now.duration_since(UNIX_EPOCH)?.as_millis() as u64,
            };

            let mut buf = Vec::with_capacity(ping.size_hint());
            ping.serialize(&mut buf)?;

            // Upstream built this ping and dropped it; a session that never pings
            // can't keep NAT mappings warm or detect a dead peer.
            self.send_frame(
                Frame::new(RakReliability::Unreliable, buf.into_boxed_slice()),
                RakPriority::Immediate,
                now,
            )?;

            self.last_ping = now;
        }

        let next = [
            self.last_tick + self.config.autoflush_interval,
            self.last_ping + self.config.ping_interval,
            self.last_recv + self.config.timeout,
        ]
        .into_iter()
        .min()
        .expect("unreachable");

        let duration = next.duration_since(now).unwrap_or(Duration::from_secs(0));

        self.output.push_back(RakSessionOutput::Wait(duration));
        Ok(())
    }

    pub fn tick(&mut self, now: SystemTime) -> Result<(), RakSessionError> {
        if matches!(self.state, RakSessionState::Disconnected) {
            return Ok(());
        }

        if !self.sequences_recv.is_empty() {
            let ack = Ack::new(self.sequences_recv.drain().collect(), false);

            let mut buf = Vec::with_capacity(ack.size_hint());
            ack.serialize(&mut buf)?;
            let buf = buf.into_boxed_slice();

            self.queue.push_back((buf, self.addr));
        }

        if !self.sequences_lost.is_empty() {
            let nack = Ack::new(self.sequences_lost.drain().collect(), true);

            let mut buf = Vec::with_capacity(nack.size_hint());
            nack.serialize(&mut buf)?;
            let buf = buf.into_boxed_slice();

            self.queue.push_back((buf, self.addr));
        }

        self.requeue_stale(now);
        self.send_queue(now)?;
        self.flush();
        Ok(())
    }

    /// Repackages timed-out reliable datagrams as fresh sends (new sequences),
    /// like RakLib's resend queue — never the same sequence twice, so congestion
    /// accounting stays truthful and the peer's dedup window does the rest.
    fn requeue_stale(&mut self, now: SystemTime) {
        let mut requeued = Vec::new();

        while let Some(&(Reverse(deadline), seq)) = self.outbound_resend.peek() {
            if deadline > now {
                break;
            }
            self.outbound_resend.pop();

            let Some(set) = self.outbound_cache.remove(&seq) else {
                continue; // acked/nacked since scheduling
            };

            self.congestion_controller.timed_out(seq, self.outbound_seq);
            requeued.push(set);
        }

        // Retransmits jump the queue (front), preserving original frame order.
        for set in requeued.into_iter().rev() {
            for frame in set.frames.into_iter().rev() {
                self.outbound_queued_bytes += frame.size_hint();
                self.outbound_queue.push_front(frame);
            }
        }
    }

    fn send_queue(&mut self, now: SystemTime) -> Result<(), RakSessionError> {
        let mut bandwidth = self.congestion_controller.transmission_bandwidth();

        let frames = {
            let mut frames = Vec::new();
            while let Some(frame) = self
                .outbound_queue
                .pop_front_if(|f| f.size_hint() <= bandwidth)
            {
                bandwidth -= frame.size_hint();
                self.outbound_queued_bytes -= frame.size_hint();
                frames.push(frame);
            }
            frames
        };

        if frames.is_empty() {
            return Ok(());
        }

        let sets = self.make_sets(frames)?;
        for set in sets {
            self.send_frame_set(set, false, now);
        }
        Ok(())
    }

    fn make_sets(&mut self, frames: Vec<Frame>) -> Result<Vec<FrameSet>, RakSessionError> {
        let mut sets = Vec::new();

        let max = (self.mtu - DGRAM_HEADER_SIZE) as usize;

        let mut batch = Vec::new();
        let mut size = DGRAM_HEADER_SIZE as usize;

        for frame in frames {
            let frame_size = frame.size_hint();

            if frame_size > max {
                // send_frame splits anything above the MTU budget, so a frame here
                // can only exceed `max` if that invariant broke.
                debug_assert!(false, "unsplit frame of {frame_size} bytes exceeds {max}");
                return Err(RakSessionError::LimitExceeded(
                    "frame exceeds datagram size",
                ));
            }

            if size + frame_size > max {
                let continuous_send = batch.iter().any(Frame::is_split);

                sets.push(FrameSet {
                    sequence: self.outbound_seq,
                    frames: take(&mut batch),
                    continuous_send,
                    needs_b_and_as: true,
                    is_pair: false,
                });
                self.outbound_seq += 1;

                size = DGRAM_HEADER_SIZE as usize;
            }

            size += frame_size;
            batch.push(frame);
        }

        if !batch.is_empty() {
            let continuous_send = batch.iter().any(Frame::is_split);

            sets.push(FrameSet {
                sequence: self.outbound_seq,
                frames: batch,
                continuous_send,
                needs_b_and_as: true,
                is_pair: false,
            });
            self.outbound_seq += 1;
        }

        Ok(sets)
    }

    fn send_frame_set(&mut self, frameset: FrameSet, immediate: bool, now: SystemTime) {
        let mut buf = Vec::with_capacity(frameset.size_hint());
        if let Err(e) = frameset.serialize(&mut buf) {
            debug_assert!(false, "frame set serialization cannot fail: {e}");
            return;
        }
        let buf = buf.into_boxed_slice();

        if immediate {
            self.output
                .push_back(RakSessionOutput::Datagram(buf, self.addr));
        } else {
            self.queue.push_back((buf, self.addr));
        }

        let reliable = frameset.frames.iter().any(|f| f.reliability.is_reliable());
        if reliable {
            self.congestion_controller
                .sent(frameset.sequence, frameset.size_hint(), now);

            let resend = now + self.congestion_controller.retransmission_timeout();
            self.outbound_resend
                .push((Reverse(resend), frameset.sequence));
            self.outbound_cache.insert(frameset.sequence, frameset);
        }
    }

    fn flush(&mut self) {
        for (buf, addr) in self.queue.drain(..) {
            self.output.push_back(RakSessionOutput::Datagram(buf, addr));
        }
    }

    fn send_frame(
        &mut self,
        frame: Frame,
        priority: RakPriority,
        now: SystemTime,
    ) -> Result<(), RakSessionError> {
        let max_size = (self.mtu - DGRAM_MTU_OVERHEAD) as usize;

        let order_channel = frame.order_channel;

        let mut reliability = frame.reliability;
        let mut split_id = 0;

        let payloads = if frame.size_hint() > max_size {
            // Splitting requires reliability, per RakNet: fragments must all arrive.
            reliability = match reliability {
                RakReliability::Unreliable => RakReliability::Reliable,
                RakReliability::UnreliableSequenced => RakReliability::ReliableSequenced,
                RakReliability::UnreliableWithAckReceipt => RakReliability::ReliableWithAckReceipt,
                val => val,
            };
            split_id = self.outbound_spl;
            self.outbound_spl = self.outbound_spl.wrapping_add(1);

            let split_size = frame.payload.len().div_ceil(max_size);

            let mut payloads = Vec::with_capacity(split_size);
            for i in 0..split_size {
                let start = i * max_size;
                let end = min(start + max_size, frame.payload.len());

                payloads.push(frame.payload[start..end].into());
            }
            payloads
        } else {
            vec![frame.payload]
        };

        let mut ord_idx = 0;
        let mut seq_idx = 0;
        if frame.reliability.is_sequenced() {
            ord_idx = self.outbound_ord_idx[order_channel as usize];
            seq_idx = {
                let r = &mut self.outbound_seq_idx[order_channel as usize];
                let val = *r;
                *r += 1;
                val
            };
        } else if frame.reliability.is_ordered() {
            ord_idx = {
                let r = &mut self.outbound_ord_idx[order_channel as usize];
                let val = *r;
                *r += 1;
                val
            };
            self.outbound_seq_idx[order_channel as usize] = 0;
        }

        let split_size = payloads.len();
        let frames: Vec<Frame> = payloads
            .into_iter()
            .enumerate()
            .map(|(i, payload)| Frame {
                reliability,
                payload,
                reliable_index: if reliability.is_reliable() {
                    let val = self.outbound_rel;
                    self.outbound_rel += 1;
                    val
                } else {
                    0
                },
                sequence_index: seq_idx,
                order_index: ord_idx,
                order_channel,
                split_size: if split_size > 1 { split_size as u32 } else { 0 },
                split_id,
                split_index: i as u32,
            })
            .collect();

        self.queue_frames(frames, priority, now)?;
        Ok(())
    }

    fn queue_frames(
        &mut self,
        frames: Vec<Frame>,
        priority: RakPriority,
        now: SystemTime,
    ) -> Result<(), RakSessionError> {
        if priority == RakPriority::Immediate {
            let sets = self.make_sets(frames)?;
            for set in sets {
                self.send_frame_set(set, true, now);
            }
        } else {
            let bytes: usize = frames.iter().map(Frame::size_hint).sum();
            if self.outbound_queued_bytes + bytes > self.config.max_queued_bytes {
                return Err(RakSessionError::QueueOverflow);
            }
            self.outbound_queued_bytes += bytes;
            self.outbound_queue.extend(frames);
        }
        Ok(())
    }

    fn handle_ack(
        &mut self,
        buf: &mut Cursor<&[u8]>,
        now: SystemTime,
    ) -> Result<(), RakSessionError> {
        let ack = Ack::deserialize(buf)?;

        for seq in ack.sequences {
            let Some(set) = self.outbound_cache.remove(&seq) else {
                continue;
            };
            if ack.is_nack {
                self.congestion_controller.nacked(seq);
                // NAKed frames are repackaged immediately under fresh sequences.
                self.queue_frames(set.frames, RakPriority::Immediate, now)?;
            } else {
                self.congestion_controller.acked(now, seq);
            }
        }
        Ok(())
    }

    fn handle_frame_set(
        &mut self,
        buf: &mut Cursor<&[u8]>,
        now: SystemTime,
    ) -> Result<(), RakSessionError> {
        let set = FrameSet::deserialize(buf)?;

        match self.inbound_window.accept(set.sequence) {
            WindowAccept::Duplicate => {
                // Re-ACK so the peer stops retransmitting, but never re-process.
                self.sequences_recv.insert(set.sequence);
                return Ok(());
            }
            WindowAccept::TooFarAhead => {
                return Err(RakSessionError::LimitExceeded(
                    "datagram sequence beyond receive window",
                ));
            }
            WindowAccept::Fresh => {}
        }

        self.sequences_recv.insert(set.sequence);
        self.sequences_lost.remove(&set.sequence);

        // The window only moves forward; late arrivals must not rewind it and
        // re-mark everything since as lost (upstream bug: NAK storms).
        if set.sequence >= self.inbound_next_seq {
            self.sequences_lost
                .extend(self.inbound_next_seq..set.sequence);
            self.inbound_next_seq = set.sequence + 1;
        }

        for frame in set.frames {
            self.handle_frame(frame, now)?;
        }
        Ok(())
    }

    fn handle_frame(&mut self, frame: Frame, now: SystemTime) -> Result<(), RakSessionError> {
        // At-most-once delivery for reliable frames (RakLib reliableWindow):
        // a retransmit whose original arrived is dropped here.
        if frame.reliability.is_reliable() {
            match self.inbound_reliable_window.accept(frame.reliable_index) {
                WindowAccept::Duplicate => return Ok(()),
                WindowAccept::TooFarAhead => {
                    return Err(RakSessionError::LimitExceeded(
                        "reliable index beyond receive window",
                    ));
                }
                WindowAccept::Fresh => {}
            }
        }

        if frame.is_split() {
            self.handle_split_frame(frame, now)?;
        } else {
            self.handle_full_frame(frame, now)?;
        }
        Ok(())
    }

    fn handle_full_frame(&mut self, frame: Frame, now: SystemTime) -> Result<(), RakSessionError> {
        let channel = frame.order_channel as usize;
        if channel >= self.inbound_ord_idx.len() {
            return Err(RakSessionError::LimitExceeded(
                "ordering channel out of range",
            ));
        }

        if frame.reliability.is_sequenced() {
            // Sequenced = only-newest-wins: stale frames are dropped, per RakNet.
            if frame.sequence_index < self.inbound_seq_idx[channel]
                || frame.order_index < self.inbound_ord_idx[channel]
            {
                return Ok(());
            }

            self.inbound_seq_idx[channel] = frame.sequence_index + 1;

            return self.handle_packet(frame.payload, now);
        }

        if frame.reliability.is_ordered() {
            if frame.order_index == self.inbound_ord_idx[channel] {
                self.inbound_seq_idx[channel] = 0;
                self.inbound_ord_idx[channel] = frame.order_index + 1;

                self.handle_packet(frame.payload, now)?;

                let mut idx = self.inbound_ord_idx[channel];

                let mut packets = Vec::new();
                {
                    let unord_queue = self
                        .inbound_ord_queue
                        .entry(frame.order_channel)
                        .or_default();
                    while let Some(unord_frame) = unord_queue.remove(&idx) {
                        packets.push(unord_frame.payload);
                        idx += 1;
                    }
                }
                self.inbound_ord_queued -= packets.len();
                self.inbound_ord_idx[channel] = idx;

                for packet in packets {
                    self.handle_packet(packet, now)?;
                }
                return Ok(());
            }

            if frame.order_index > self.inbound_ord_idx[channel] {
                if self.inbound_ord_queued >= self.config.max_ordered_queue {
                    return Err(RakSessionError::LimitExceeded("ordered queue overflow"));
                }
                let unord_queue = self
                    .inbound_ord_queue
                    .entry(frame.order_channel)
                    .or_default();
                if unord_queue.insert(frame.order_index, frame).is_none() {
                    self.inbound_ord_queued += 1;
                }
            }
            // order_index < expected: duplicate of an already-delivered frame.
            return Ok(());
        }

        self.handle_packet(frame.payload, now)?;
        Ok(())
    }

    fn handle_split_frame(&mut self, frame: Frame, now: SystemTime) -> Result<(), RakSessionError> {
        if frame.split_size > self.config.max_split_size {
            return Err(RakSessionError::LimitExceeded("split part count"));
        }
        if frame.split_index >= frame.split_size {
            return Err(RakSessionError::LimitExceeded("split index out of range"));
        }
        if !self.inbound_spl_queue.contains_key(&frame.split_id)
            && self.inbound_spl_queue.len() >= self.config.max_concurrent_splits
        {
            return Err(RakSessionError::LimitExceeded("concurrent split count"));
        }

        let mut frame = frame;

        let fragments = self.inbound_spl_queue.entry(frame.split_id).or_default();
        fragments.insert(frame.split_index, frame.clone());

        if fragments.len() as u32 == frame.split_size {
            let total: usize = fragments.values().map(|f| f.payload.len()).sum();
            let mut payload = Vec::with_capacity(total);

            for i in 0..frame.split_size {
                let Some(frag) = fragments.get(&i) else {
                    return Ok(());
                };
                payload.extend_from_slice(&frag.payload);
            }

            self.inbound_spl_queue.remove(&frame.split_id);

            frame.payload = payload.into_boxed_slice();
            frame.split_size = 0;
            frame.split_id = 0;
            frame.split_index = 0;

            self.handle_full_frame(frame, now)?;
        }
        Ok(())
    }

    fn handle_packet(&mut self, buf: Box<[u8]>, now: SystemTime) -> Result<(), RakSessionError> {
        let Some(&b) = buf.first() else {
            return Ok(());
        };

        let mut cursor = Cursor::new(buf.as_ref());
        match b {
            packet_id::CONNECTED_PING => self.handle_connected_ping(&mut cursor, now)?,
            packet_id::CONNECTED_PONG => self.handle_connected_pong(&mut cursor, now)?,
            packet_id::DISCONNECT => self.handle_disconnect(&mut cursor, now)?,
            _ => self.output.push_back(RakSessionOutput::Packet(buf)),
        }
        Ok(())
    }

    fn handle_connected_ping(
        &mut self,
        buf: &mut Cursor<&[u8]>,
        now: SystemTime,
    ) -> Result<(), RakSessionError> {
        let ping = ConnectedPing::deserialize(buf)?;

        let reply = ConnectedPong {
            ping_timestamp: ping.timestamp,
            timestamp: now.duration_since(UNIX_EPOCH)?.as_millis() as u64,
        };

        let mut buf = Vec::with_capacity(reply.size_hint());
        reply.serialize(&mut buf)?;
        let buf = buf.into_boxed_slice();

        self.send_frame(
            Frame::new(RakReliability::Unreliable, buf),
            RakPriority::Immediate,
            now,
        )?;
        Ok(())
    }

    fn handle_connected_pong(
        &mut self,
        buf: &mut Cursor<&[u8]>,
        now: SystemTime,
    ) -> Result<(), RakSessionError> {
        let pong = ConnectedPong::deserialize(buf)?;

        if UNIX_EPOCH + Duration::from_millis(pong.ping_timestamp) >= self.last_ping {
            self.last_pong = now;
        }
        Ok(())
    }

    fn handle_disconnect(
        &mut self,
        buf: &mut Cursor<&[u8]>,
        now: SystemTime,
    ) -> Result<(), RakSessionError> {
        Disconnect::deserialize(buf)?;

        debug!("session closed by {}", self.addr);

        self.disconnect(false, now)?;
        Ok(())
    }

    fn disconnect(&mut self, send: bool, now: SystemTime) -> Result<(), RakSessionError> {
        if matches!(self.state, RakSessionState::Disconnected) {
            return Err(RakSessionError::Closed);
        }

        if send {
            let disconnect = Disconnect;

            let frame = Frame::new(RakReliability::ReliableOrdered, {
                let mut buf = Vec::with_capacity(disconnect.size_hint());
                disconnect.serialize(&mut buf)?;
                buf.into_boxed_slice()
            });

            self.send_frame(frame, RakPriority::Immediate, now)?;
        }

        self.state = RakSessionState::Disconnected;

        self.output
            .push_back(RakSessionOutput::Disconnected(self.id));

        Ok(())
    }
}
