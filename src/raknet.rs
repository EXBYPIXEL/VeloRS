//! RakNet layer (RakNet protocol 11) for Bedrock 1.21.50 / protocol 766.
//!
//! Byte-compatible port of the RakNet parts of `server.py`:
//! `raknet_address` / `parse_raknet_address`, the `Session` RakNet
//! send/receive methods (frame-sets, encapsulated packets, split /
//! reassembly, ACK/NACK, batch `0xFE` + raw-deflate compression), and
//! `Server.handle_offline` (offline ping/pong, OCR1/OCR2).
//!
//! # Threading model
//! One [`Connection`] is owned by one session task; it has no interior
//! locks and is not shared. Two delivery modes, chosen per connection:
//!
//! * **Return-value mode** (default, [`Connection::new`]): game packets
//!   come back from [`Connection::handle_datagram`], datagrams to send
//!   come back from [`Connection::encapsulate_batch`] /
//!   [`Connection::tick`], and immediate responses generated while
//!   handling a datagram (connected pong, connection-accepted, NACK
//!   resends) are queued for [`Connection::take_outgoing`] (also drained
//!   by `tick`).
//! * **Channel mode** ([`Connection::with_channels`] /
//!   [`Connection::attach_channels`]): every outgoing datagram is pushed
//!   to the `flume::Sender<Vec<u8>>` and every decoded game packet to the
//!   game `flume::Sender<Vec<u8>>`; the methods above then return empty
//!   vecs. This is the mode a tokio UDP writer task + game task want.
//!
//! # Time
//! `now` parameters are monotonic seconds (Python `time.monotonic()`).
//! Use [`monotonic_now`] for a process-wide monotonic clock; a fresh
//! connection stamps outgoing datagrams with it until `handle_datagram`
//! / `tick` supply their own `now` (see `encapsulate_batch_at`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::OnceLock;
use std::time::Instant;

use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use std::io::Write as _;

use crate::codec::{Reader, Writer};
use crate::config::{Config, MAGIC, MINECRAFT_VERSION, PROTOCOL_VERSION, RAKNET_PROTOCOL};

// RakNet packet ids (offline + connected control payloads).
pub const ID_CONNECTED_PING: u8 = 0x00;
pub const ID_UNCONNECTED_PING: u8 = 0x01;
pub const ID_UNCONNECTED_PING_OPEN_CONNECTIONS: u8 = 0x02;
pub const ID_CONNECTED_PONG: u8 = 0x03;
pub const ID_OPEN_CONNECTION_REQUEST_1: u8 = 0x05;
pub const ID_OPEN_CONNECTION_REPLY_1: u8 = 0x06;
pub const ID_OPEN_CONNECTION_REQUEST_2: u8 = 0x07;
pub const ID_OPEN_CONNECTION_REPLY_2: u8 = 0x08;
pub const ID_CONNECTION_REQUEST: u8 = 0x09;
pub const ID_CONNECTION_REQUEST_ACCEPTED: u8 = 0x10;
pub const ID_NEW_INCOMING_CONNECTION: u8 = 0x13;
pub const ID_DISCONNECTION_NOTIFICATION: u8 = 0x15;
pub const ID_INCOMPATIBLE_PROTOCOL: u8 = 0x19;
pub const ID_UNCONNECTED_PONG: u8 = 0x1C;
pub const ID_BATCH: u8 = 0xFE;

/// Reliability 3 = reliable-ordered; used for every Bedrock batch.
pub const RELIABLE_ORDERED: u8 = 3;
/// Unacked frame-sets are resent after this many seconds (Python: 2.0).
pub const RESEND_AFTER_SECS: f64 = 2.0;
/// `send_batch` group ceiling in Python.
pub const MAX_BATCH_GROUP: usize = 32768;
/// Batches at least this large are deflated once compression is on.
pub const COMPRESSION_THRESHOLD: usize = 256;

/// Process-wide monotonic seconds, the clock `now` parameters expect.
pub fn monotonic_now() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

fn now_ms(now: f64) -> i64 {
    (now * 1000.0) as i64
}

// ---------------------------------------------------------------------------
// Address codec (Python raknet_address / parse_raknet_address)
// ---------------------------------------------------------------------------

/// Encode a socket address the RakNet way: IPv4 octets are inverted,
/// port is big-endian. IPv6 carries the Linux `AF_INET6` family value
/// (10, little-endian) exactly as Python's `struct.pack("<H",
/// socket.AF_INET6)` does on Linux, zero flow-info and scope-id.
pub fn raknet_address(addr: SocketAddr) -> Vec<u8> {
    match addr {
        SocketAddr::V4(a) => {
            let mut out = Vec::with_capacity(7);
            out.push(4);
            out.extend(a.ip().octets().iter().map(|b| !b));
            out.extend_from_slice(&a.port().to_be_bytes());
            out
        }
        SocketAddr::V6(a) => {
            let mut out = Vec::with_capacity(29);
            out.push(6);
            out.extend_from_slice(&10u16.to_le_bytes()); // AF_INET6 (Linux)
            out.extend_from_slice(&a.port().to_be_bytes());
            out.extend_from_slice(&0u32.to_be_bytes()); // flow info
            out.extend_from_slice(&a.ip().octets());
            out.extend_from_slice(&0u32.to_be_bytes()); // scope id
            out
        }
    }
}

/// Parse a RakNet address at `pos`; returns the address and the offset
/// just past it, or `None` on truncation / unknown version (Python
/// raised, and the caller dropped the packet).
pub fn parse_raknet_address(buf: &[u8], pos: usize) -> Option<(SocketAddr, usize)> {
    let ver = *buf.get(pos)?;
    match ver {
        4 => {
            let raw = buf.get(pos + 1..pos + 5)?;
            let ip = Ipv4Addr::new(!raw[0], !raw[1], !raw[2], !raw[3]);
            let port = u16::from_be_bytes(buf.get(pos + 5..pos + 7)?.try_into().ok()?);
            Some((SocketAddr::new(IpAddr::V4(ip), port), pos + 7))
        }
        6 => {
            // ver, family(2), port(2), flow(4), ip(16), scope(4)
            let port = u16::from_be_bytes(buf.get(pos + 3..pos + 5)?.try_into().ok()?);
            let raw: [u8; 16] = buf.get(pos + 9..pos + 25)?.try_into().ok()?;
            let _scope = buf.get(pos + 25..pos + 29)?;
            Some((
                SocketAddr::new(IpAddr::V6(Ipv6Addr::from(raw)), port),
                pos + 29,
            ))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// ACK / NACK records (Python parse_ack_records + Session.flush_acks)
// ---------------------------------------------------------------------------

/// Parse ACK/NACK records (the bytes after the `0xC0`/`0xA0` id):
/// BE u16 record count, then per record a type byte — `1` = single
/// LE24 sequence, otherwise a LE24..LE24 inclusive range (capped at
/// `start + 4096`, as in Python). Truncated trailing records are
/// ignored instead of raising.
pub fn parse_ack_records(data: &[u8]) -> Vec<u32> {
    let mut seqs = Vec::new();
    if data.len() < 2 {
        return seqs;
    }
    let count = u16::from_be_bytes([data[0], data[1]]) as usize;
    let mut pos = 2usize;
    for _ in 0..count {
        let Some(&rtype) = data.get(pos) else { break };
        pos += 1;
        if rtype == 1 {
            let Some(s) = read_le24(data, pos) else { break };
            pos += 3;
            seqs.push(s);
        } else {
            let (Some(a), Some(b)) = (read_le24(data, pos), read_le24(data, pos + 3)) else {
                break;
            };
            pos += 6;
            let end = b.min(a.saturating_add(4096));
            if end >= a {
                // Safety cap Python lacked: one ACK can name at most
                // 65536 sequences here (far beyond any unacked window).
                let room = 65536usize.saturating_sub(seqs.len());
                seqs.extend((a..=end).take(room));
            }
        }
        if seqs.len() >= 65536 {
            break;
        }
    }
    seqs
}

/// Build an ACK datagram (`0xC0` + records) for `seqs`, coalescing
/// consecutive sequences into ranges exactly like `flush_acks`.
pub fn build_ack(seqs: &[u32]) -> Vec<u8> {
    build_ack_nack(0xC0, seqs)
}

/// Build a NACK datagram (`0xA0` + records); same record encoding.
pub fn build_nack(seqs: &[u32]) -> Vec<u8> {
    build_ack_nack(0xA0, seqs)
}

fn build_ack_nack(id: u8, seqs: &[u32]) -> Vec<u8> {
    let mut sorted: Vec<u32> = seqs.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut records: Vec<(u32, u32)> = Vec::new();
    for s in sorted {
        match records.last_mut() {
            Some((_, prev)) if s == prev.wrapping_add(1) => *prev = s,
            _ => records.push((s, s)),
        }
    }
    let mut out = Vec::with_capacity(3 + records.len() * 7);
    out.push(id);
    out.extend_from_slice(&(records.len() as u16).to_be_bytes());
    for (a, b) in records {
        if a == b {
            out.push(1);
            out.extend_from_slice(&a.to_le_bytes()[..3]);
        } else {
            out.push(0);
            out.extend_from_slice(&a.to_le_bytes()[..3]);
            out.extend_from_slice(&b.to_le_bytes()[..3]);
        }
    }
    out
}

fn read_le24(buf: &[u8], pos: usize) -> Option<u32> {
    let b = buf.get(pos..pos + 3)?;
    Some(b[0] as u32 | (b[1] as u32) << 8 | (b[2] as u32) << 16)
}

/// True for frame-set / ACK / NACK datagrams (Python routed a datagram
/// to an existing session iff `data[0] & 0x80`, else to offline handling).
pub fn is_connected_datagram(data: &[u8]) -> bool {
    data.first().map(|b| b & 0x80 != 0).unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Offline handshake (Python Server.handle_offline + Server.motd)
// ---------------------------------------------------------------------------

/// A session the caller should create after a successful OCR2
/// (Python created it inside `handle_offline` if the addr was new).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewConnection {
    pub addr: SocketAddr,
    pub mtu: u16,
    pub client_guid: i64,
}

/// Result of offline handling: the reply datagram, plus the session to
/// create for OCR2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfflineOutcome {
    pub response: Vec<u8>,
    pub new_connection: Option<NewConnection>,
}

/// Stateless offline-handshake helper: server GUID + MTU ceiling.
#[derive(Clone, Debug)]
pub struct RakNetServer {
    pub server_guid: i64,
    pub max_mtu: u16,
}

impl RakNetServer {
    pub fn new(server_guid: i64, max_mtu: u16) -> Self {
        Self { server_guid, max_mtu }
    }

    pub fn from_config(config: &Config, server_guid: i64) -> Self {
        Self::new(server_guid, config.max_mtu)
    }

    /// The `MCPE;...` server-list string, byte-identical to Python's
    /// `Server.motd()` (only the MOTD field escapes `;`).
    pub fn motd_string(&self, config: &Config, online: u32) -> String {
        let motd = config.motd.replace(';', "\\;");
        let gamemode = if config.gamemode == 1 { "Creative" } else { "Survival" };
        format!(
            "MCPE;{motd};{PROTOCOL_VERSION};{MINECRAFT_VERSION};{online};{};{};{};{gamemode};",
            config.max_players, self.server_guid, config.server_name
        )
    }

    /// Handle one offline datagram; returns the reply datagram, if any.
    /// `motd` is the full server-list string (see [`Self::motd_string`]).
    pub fn handle_offline(&self, data: &[u8], addr: SocketAddr, motd: &str) -> Option<Vec<u8>> {
        self.handle_offline_outcome(data, addr, motd)
            .map(|o| o.response)
    }

    /// Like [`Self::handle_offline`] but also reports the session to
    /// create after OCR2 (negotiated MTU + client GUID).
    pub fn handle_offline_outcome(
        &self,
        data: &[u8],
        addr: SocketAddr,
        motd: &str,
    ) -> Option<OfflineOutcome> {
        let pid = *data.first()?;
        match pid {
            // Unconnected ping -> pong 0x1C.
            ID_UNCONNECTED_PING | ID_UNCONNECTED_PING_OPEN_CONNECTIONS
                if data.len() >= 33 && data[9..25] == MAGIC =>
            {
                let name = motd.as_bytes();
                let mut pong = Vec::with_capacity(35 + name.len());
                pong.push(ID_UNCONNECTED_PONG);
                pong.extend_from_slice(&data[1..9]); // ping time, echoed
                pong.extend_from_slice(&self.server_guid.to_be_bytes());
                pong.extend_from_slice(&MAGIC);
                pong.extend_from_slice(&(name.len() as u16).to_be_bytes());
                pong.extend_from_slice(name);
                Some(OfflineOutcome { response: pong, new_connection: None })
            }
            // OpenConnectionRequest1 -> reply 0x06 / incompatible 0x19.
            ID_OPEN_CONNECTION_REQUEST_1 if data.len() >= 18 && data[1..17] == MAGIC => {
                let raknet_ver = data[17];
                if raknet_ver != RAKNET_PROTOCOL {
                    let mut reply = Vec::with_capacity(26);
                    reply.push(ID_INCOMPATIBLE_PROTOCOL);
                    reply.push(RAKNET_PROTOCOL);
                    reply.extend_from_slice(&MAGIC);
                    reply.extend_from_slice(&self.server_guid.to_be_bytes());
                    return Some(OfflineOutcome { response: reply, new_connection: None });
                }
                // MTU probe: the client pads the datagram; Python
                // answers len + 28 with no clamping at this stage.
                let mtu = (data.len() + 28).min(u16::MAX as usize) as u16;
                let mut reply = Vec::with_capacity(28);
                reply.push(ID_OPEN_CONNECTION_REPLY_1);
                reply.extend_from_slice(&MAGIC);
                reply.extend_from_slice(&self.server_guid.to_be_bytes());
                reply.push(0); // server security off
                reply.extend_from_slice(&mtu.to_be_bytes());
                Some(OfflineOutcome { response: reply, new_connection: None })
            }
            // OpenConnectionRequest2 -> reply 0x08 + new session.
            ID_OPEN_CONNECTION_REQUEST_2 if data.len() >= 17 && data[1..17] == MAGIC => {
                let (_server_addr, pos) = parse_raknet_address(data, 17)?;
                let mtu = u16::from_be_bytes(data.get(pos..pos + 2)?.try_into().ok()?);
                let client_guid =
                    i64::from_be_bytes(data.get(pos + 2..pos + 10)?.try_into().ok()?);
                let mtu = mtu.clamp(400, self.max_mtu.max(400));
                let mut reply = Vec::with_capacity(35);
                reply.push(ID_OPEN_CONNECTION_REPLY_2);
                reply.extend_from_slice(&MAGIC);
                reply.extend_from_slice(&self.server_guid.to_be_bytes());
                reply.extend_from_slice(&raknet_address(addr));
                reply.extend_from_slice(&mtu.to_be_bytes());
                reply.push(0); // encryption off
                Some(OfflineOutcome {
                    response: reply,
                    new_connection: Some(NewConnection { addr, mtu, client_guid }),
                })
            }
            _ => None,
        }
    }

    /// Convenience: build the MOTD from `config`/`online` and handle.
    pub fn handle_offline_config(
        &self,
        data: &[u8],
        addr: SocketAddr,
        config: &Config,
        online: u32,
    ) -> Option<OfflineOutcome> {
        let motd = self.motd_string(config, online);
        self.handle_offline_outcome(data, addr, &motd)
    }
}

// ---------------------------------------------------------------------------
// Connected session (Python Session, RakNet parts only)
// ---------------------------------------------------------------------------

/// Lifecycle notifications drained via [`Connection::drain_events`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionEvent {
    /// `0x13` NewIncomingConnection received (Python: state -> login).
    Connected,
    /// `0x15` DisconnectionNotification received.
    Disconnected,
}

struct SplitBucket {
    total: u32,
    parts: HashMap<u32, Vec<u8>>,
}

/// One RakNet connection. Owned by a single session task; no locks.
pub struct Connection {
    pub addr: SocketAddr,
    pub mtu: u16,
    pub client_guid: i64,
    /// NewIncomingConnection (`0x13`) received.
    pub connected: bool,
    /// DisconnectionNotification (`0x15`) received.
    pub disconnected: bool,
    /// Monotonic seconds of the last received datagram.
    pub last_seen: f64,

    compression: bool,
    last_now: f64,

    // send counters
    send_seq: u32,
    send_msg_index: u32,
    send_order_index: u32,
    send_split_id: u16,
    /// datagram seq -> (sent_at, encapsulated packets)
    unacked: BTreeMap<u32, (f64, Vec<Vec<u8>>)>,

    // receive state
    recv_seqs: HashSet<u32>,
    recv_max_seq: i64,
    seen_msg_index: HashSet<u32>,
    seen_msg_max: i64,
    expect_order: u32,
    order_buffer: HashMap<u32, Vec<u8>>,
    splits: HashMap<u16, SplitBucket>,
    ack_queue: Vec<u32>,

    events: Vec<ConnectionEvent>,
    pending_outgoing: Vec<Vec<u8>>,
    outgoing_tx: Option<flume::Sender<Vec<u8>>>,
    game_tx: Option<flume::Sender<Vec<u8>>>,
}

impl Connection {
    pub fn new(addr: SocketAddr, mtu: u16, client_guid: i64) -> Self {
        let now = monotonic_now();
        Self {
            addr,
            mtu,
            client_guid,
            connected: false,
            disconnected: false,
            last_seen: now,
            compression: false,
            last_now: now,
            send_seq: 0,
            send_msg_index: 0,
            send_order_index: 0,
            send_split_id: 0,
            unacked: BTreeMap::new(),
            recv_seqs: HashSet::new(),
            recv_max_seq: -1,
            seen_msg_index: HashSet::new(),
            seen_msg_max: -1,
            expect_order: 0,
            order_buffer: HashMap::new(),
            splits: HashMap::new(),
            ack_queue: Vec::new(),
            events: Vec::new(),
            pending_outgoing: Vec::new(),
            outgoing_tx: None,
            game_tx: None,
        }
    }

    /// Channel mode: outgoing datagrams and incoming game packets are
    /// pushed to these senders instead of being returned / queued.
    pub fn with_channels(
        addr: SocketAddr,
        mtu: u16,
        client_guid: i64,
        outgoing: flume::Sender<Vec<u8>>,
        game: flume::Sender<Vec<u8>>,
    ) -> Self {
        let mut c = Self::new(addr, mtu, client_guid);
        c.attach_channels(outgoing, game);
        c
    }

    pub fn attach_channels(
        &mut self,
        outgoing: flume::Sender<Vec<u8>>,
        game: flume::Sender<Vec<u8>>,
    ) {
        self.outgoing_tx = Some(outgoing);
        self.game_tx = Some(game);
        // Anything queued before attaching goes out now.
        for d in std::mem::take(&mut self.pending_outgoing) {
            let _ = self.outgoing_tx.as_ref().unwrap().send(d);
        }
    }

    pub fn set_compression(&mut self, on: bool) {
        self.compression = on;
    }

    pub fn compression(&self) -> bool {
        self.compression
    }

    pub fn drain_events(&mut self) -> Vec<ConnectionEvent> {
        std::mem::take(&mut self.events)
    }

    /// Datagrams queued by `handle_datagram` responses (return-value
    /// mode). `tick` also drains these.
    pub fn take_outgoing(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.pending_outgoing)
    }

    pub fn unacked_count(&self) -> usize {
        self.unacked.len()
    }

    // -- sending ----------------------------------------------------------

    /// Route finished datagrams: channel if attached (returns empty),
    /// otherwise hand them back to the caller.
    fn deliver(&mut self, datagrams: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
        if let Some(tx) = &self.outgoing_tx {
            for d in datagrams {
                let _ = tx.send(d);
            }
            Vec::new()
        } else {
            datagrams
        }
    }

    /// Queue datagrams produced as a side effect of handling input
    /// (pong / accepted / NACK resend): channel if attached, else the
    /// pending queue drained by `take_outgoing` / `tick`.
    fn emit(&mut self, datagrams: Vec<Vec<u8>>) {
        if let Some(tx) = &self.outgoing_tx {
            for d in datagrams {
                let _ = tx.send(d);
            }
        } else {
            self.pending_outgoing.extend(datagrams);
        }
    }

    fn send_datagram_inner(
        &mut self,
        encapsulated: Vec<Vec<u8>>,
        reliable: bool,
        now: f64,
    ) -> Vec<u8> {
        let seq = self.send_seq;
        self.send_seq = (self.send_seq + 1) & 0xFF_FFFF;
        let size = 4 + encapsulated.iter().map(|e| e.len()).sum::<usize>();
        let mut data = Vec::with_capacity(size);
        data.push(0x80);
        data.extend_from_slice(&seq.to_le_bytes()[..3]);
        for enc in &encapsulated {
            data.extend_from_slice(enc);
        }
        if reliable {
            self.unacked.insert(seq, (now, encapsulated));
        }
        data
    }

    /// Python `Session.encapsulate`: split `payload` if it exceeds the
    /// MTU budget and pack the encapsulated packets into frame-set
    /// datagram(s). Header layout per encapsulated packet: flags byte
    /// (`reliability << 5 | split?0x10`), BE u16 length-in-bits, LE24
    /// message index (reliability 2/3/4/6/7), LE24 order index + order
    /// channel 0 (reliability 1/3/4/7), and for splits BE u32 total,
    /// BE u16 split id, BE u32 index.
    pub fn encapsulate(&mut self, payload: &[u8], reliability: u8) -> Vec<Vec<u8>> {
        let now = self.last_now;
        let d = self.encapsulate_inner(payload, reliability, now);
        self.deliver(d)
    }

    fn encapsulate_inner(
        &mut self,
        payload: &[u8],
        reliability: u8,
        now: f64,
    ) -> Vec<Vec<u8>> {
        let budget = (self.mtu as usize).saturating_sub(40).max(64);
        let has_msg_index = matches!(reliability, 2 | 3 | 4 | 6 | 7);
        let has_order = matches!(reliability, 1 | 3 | 4 | 7);
        let header_len = 1 + 2 + if has_msg_index { 3 } else { 0 } + if has_order { 4 } else { 0 };

        // (part, Option<(total, split_id, index)>)
        let parts: Vec<(&[u8], Option<(u32, u16, u32)>)> =
            if payload.len() + header_len <= budget {
                vec![(payload, None)]
            } else {
                let chunk_size = (budget - header_len - 10).max(1);
                self.send_split_id = self.send_split_id.wrapping_add(1);
                let sid = self.send_split_id;
                let total = payload.len().div_ceil(chunk_size) as u32;
                payload
                    .chunks(chunk_size)
                    .enumerate()
                    .map(|(i, c)| (c, Some((total, sid, i as u32))))
                    .collect()
            };

        let order_index = self.send_order_index;
        if has_order {
            self.send_order_index = (self.send_order_index + 1) & 0xFF_FFFF;
        }
        let reliable = has_msg_index;

        let mut datagrams = Vec::new();
        let mut pending: Vec<Vec<u8>> = Vec::new();
        let mut pending_size = 0usize;
        for (part, split) in parts {
            let flags = (reliability << 5) | if split.is_some() { 0x10 } else { 0 };
            let mut enc = Vec::with_capacity(header_len + 10 + part.len());
            enc.push(flags);
            enc.extend_from_slice(&((part.len() * 8) as u16).to_be_bytes());
            if has_msg_index {
                enc.extend_from_slice(&self.send_msg_index.to_le_bytes()[..3]);
                self.send_msg_index = (self.send_msg_index + 1) & 0xFF_FFFF;
            }
            if has_order {
                enc.extend_from_slice(&order_index.to_le_bytes()[..3]);
                enc.push(0); // order channel
            }
            if let Some((total, sid, idx)) = split {
                enc.extend_from_slice(&total.to_be_bytes());
                enc.extend_from_slice(&sid.to_be_bytes());
                enc.extend_from_slice(&idx.to_be_bytes());
            }
            enc.extend_from_slice(part);

            if !pending.is_empty() && pending_size + enc.len() > budget {
                datagrams.push(self.send_datagram_inner(
                    std::mem::take(&mut pending),
                    reliable,
                    now,
                ));
                pending_size = 0;
            }
            pending_size += enc.len();
            pending.push(enc);
        }
        if !pending.is_empty() {
            datagrams.push(self.send_datagram_inner(pending, reliable, now));
        }
        datagrams
    }

    /// Python `send_raw`: one payload at reliability 0 (connected
    /// ping/pong, connection-accepted).
    pub fn send_raw(&mut self, payload: &[u8]) -> Vec<Vec<u8>> {
        self.encapsulate(payload, 0)
    }

    /// Python `send_batch`: group game packets into <=32KB batches,
    /// each `0xFE` + varuint-framed packets, raw-deflate (level 7)
    /// compressed with a `0x00` type byte when compression is on and
    /// the body is >=256 bytes, `0xFF` (stored) when on but smaller,
    /// no type byte when compression is off. Each batch is sent
    /// reliable-ordered. Returns the datagrams (empty in channel mode).
    pub fn encapsulate_batch<P: AsRef<[u8]>>(&mut self, packets: &[P]) -> Vec<Vec<u8>> {
        let now = self.last_now;
        self.encapsulate_batch_at(packets, now)
    }

    pub fn encapsulate_batch_at<P: AsRef<[u8]>>(
        &mut self,
        packets: &[P],
        now: f64,
    ) -> Vec<Vec<u8>> {
        self.last_now = now;
        let mut datagrams = Vec::new();
        let mut group: Vec<&[u8]> = Vec::new();
        let mut group_size = 0usize;
        let flush = |conn: &mut Self, group: &mut Vec<&[u8]>, out: &mut Vec<Vec<u8>>| {
            if group.is_empty() {
                return;
            }
            let mut w = Writer::with_capacity(group.iter().map(|p| p.len() + 5).sum());
            for p in group.iter() {
                w.varuint(p.len() as u64);
                w.bytes(p);
            }
            let body = w.finish();
            let payload = if !conn.compression {
                let mut v = Vec::with_capacity(body.len() + 1);
                v.push(ID_BATCH);
                v.extend_from_slice(&body);
                v
            } else if body.len() >= COMPRESSION_THRESHOLD {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::new(7));
                let _ = enc.write_all(&body);
                let comp = enc.finish().unwrap_or_default();
                let mut v = Vec::with_capacity(comp.len() + 2);
                v.push(ID_BATCH);
                v.push(0); // zlib/deflate
                v.extend_from_slice(&comp);
                v
            } else {
                let mut v = Vec::with_capacity(body.len() + 2);
                v.push(ID_BATCH);
                v.push(0xFF); // none
                v.extend_from_slice(&body);
                v
            };
            out.extend(conn.encapsulate_inner(&payload, RELIABLE_ORDERED, now));
            group.clear();
        };
        for p in packets {
            let p = p.as_ref();
            let size = p.len() + 5;
            if !group.is_empty() && group_size + size > MAX_BATCH_GROUP {
                flush(self, &mut group, &mut datagrams);
                group_size = 0;
            }
            group.push(p);
            group_size += size;
        }
        flush(self, &mut group, &mut datagrams);
        self.deliver(datagrams)
    }

    /// Flush queued ACKs as one `0xC0` datagram, if any. Explicit
    /// drain: always returns the datagram even in channel mode
    /// (`tick` is the channel-aware path).
    pub fn flush_acks(&mut self) -> Option<Vec<u8>> {
        if self.ack_queue.is_empty() {
            return None;
        }
        let seqs = std::mem::take(&mut self.ack_queue);
        Some(build_ack(&seqs))
    }

    /// Python `Session.tick`: flush ACKs, then resend every unacked
    /// frame-set older than 2s under a fresh sequence number. Also
    /// drains responses queued by `handle_datagram`. Returns the
    /// datagrams to send (empty in channel mode). Call frequently
    /// (Python: every server tick) so ACKs go out promptly.
    pub fn tick(&mut self, now: f64) -> Vec<Vec<u8>> {
        self.last_now = now;
        let mut out = std::mem::take(&mut self.pending_outgoing);
        if let Some(ack) = self.flush_acks() {
            out.push(ack);
        }
        let expired: Vec<u32> = self
            .unacked
            .iter()
            .filter(|(_, (sent_at, _))| now - sent_at > RESEND_AFTER_SECS)
            .map(|(seq, _)| *seq)
            .collect();
        for seq in expired {
            if let Some((_, encs)) = self.unacked.remove(&seq) {
                out.push(self.send_datagram_inner(encs, true, now));
            }
        }
        self.deliver(out)
    }

    // -- receiving --------------------------------------------------------

    /// Handle one connected datagram (frame-set `0x80..`, ACK `0xC0`,
    /// NACK `0xA0`). Returns decoded game packets (inner Bedrock
    /// packet bytes, varuint id included), in order; empty in channel
    /// mode (they are pushed to the game sender instead). Response
    /// datagrams are queued for `take_outgoing`/`tick` or pushed to
    /// the outgoing sender.
    pub fn handle_datagram(&mut self, data: &[u8], now: f64) -> Vec<Vec<u8>> {
        self.last_seen = now;
        self.last_now = now;
        let mut game = Vec::new();
        let Some(&first) = data.first() else {
            return game;
        };
        if first & 0x40 != 0 {
            // ACK
            for seq in parse_ack_records(&data[1..]) {
                self.unacked.remove(&seq);
            }
            return game;
        }
        if first & 0x20 != 0 {
            // NACK: resend immediately under a new sequence number.
            let mut resends = Vec::new();
            for seq in parse_ack_records(&data[1..]) {
                if let Some((_, encs)) = self.unacked.remove(&seq) {
                    resends.push(self.send_datagram_inner(encs, true, now));
                }
            }
            self.emit(resends);
            return game;
        }
        // Frame set.
        let Some(seq) = read_le24(data, 1) else {
            return game;
        };
        self.ack_queue.push(seq);
        if !self.recv_seqs.insert(seq) {
            return game; // duplicate datagram: re-ACK, drop payload
        }
        if self.recv_seqs.len() > 4096 {
            let floor = self.recv_max_seq - 2048;
            self.recv_seqs.retain(|s| *s as i64 > floor);
        }
        self.recv_max_seq = self.recv_max_seq.max(seq as i64);

        let mut pos = 4usize;
        while pos < data.len() {
            let (ready, next) = self.parse_encapsulated(data, pos);
            if next <= pos {
                break; // truncated / malformed: stop, keep the ACK
            }
            pos = next;
            for payload in ready {
                self.handle_payload(&payload, now, &mut game);
            }
        }

        if let Some(tx) = &self.game_tx {
            for pkt in game {
                let _ = tx.send(pkt);
            }
            Vec::new()
        } else {
            game
        }
    }

    /// Parse one encapsulated packet at `pos`. Returns payloads ready
    /// for `handle_payload` (0..n: split reassembly and the ordering
    /// buffer can hold or release several) and the next offset.
    /// Returns `next == pos` on truncation.
    fn parse_encapsulated(&mut self, data: &[u8], start: usize) -> (Vec<Vec<u8>>, usize) {
        let mut pos = start;
        let Some(&flags) = data.get(pos) else {
            return (Vec::new(), start);
        };
        pos += 1;
        let reliability = flags >> 5;
        let has_split = flags & 0x10 != 0;
        let Some(len_bytes) = data.get(pos..pos + 2) else {
            return (Vec::new(), start);
        };
        let length = (u16::from_be_bytes([len_bytes[0], len_bytes[1]]) as usize + 7) / 8;
        pos += 2;

        let mut msg_index = None;
        if matches!(reliability, 2 | 3 | 4 | 6 | 7) {
            let Some(v) = read_le24(data, pos) else {
                return (Vec::new(), start);
            };
            msg_index = Some(v);
            pos += 3;
        }
        if matches!(reliability, 1 | 4) {
            pos += 3; // sequence index (unused, as in Python)
        }
        let mut order_index = None;
        if matches!(reliability, 1 | 3 | 4 | 7) {
            let Some(v) = read_le24(data, pos) else {
                return (Vec::new(), start);
            };
            order_index = Some(v);
            pos += 3 + 1; // order index + channel
        }
        let mut split = None;
        if has_split {
            let Some(hdr) = data.get(pos..pos + 10) else {
                return (Vec::new(), start);
            };
            let total = u32::from_be_bytes(hdr[0..4].try_into().unwrap());
            let sid = u16::from_be_bytes(hdr[4..6].try_into().unwrap());
            let idx = u32::from_be_bytes(hdr[6..10].try_into().unwrap());
            pos += 10;
            split = Some((total, sid, idx));
        }
        let Some(payload_slice) = data.get(pos..pos + length) else {
            return (Vec::new(), start);
        };
        let mut payload = payload_slice.to_vec();
        pos += length;

        // Message-index dedup (reliable retransmits inside new datagrams).
        if let Some(mi) = msg_index {
            if !self.seen_msg_index.insert(mi) {
                return (Vec::new(), pos);
            }
            if self.seen_msg_index.len() > 8192 {
                // Python kept this set forever; prune to a recent window.
                let floor = self.seen_msg_max - 4096;
                self.seen_msg_index.retain(|s| *s as i64 > floor);
            }
            self.seen_msg_max = self.seen_msg_max.max(mi as i64);
        }

        // Split reassembly.
        if let Some((total, sid, idx)) = split {
            // Sanity caps Python lacked (a bogus total would pin a
            // bucket forever); real batches are far below these.
            if total == 0 || total > 8192 || idx >= total {
                return (Vec::new(), pos);
            }
            if !self.splits.contains_key(&sid) && self.splits.len() >= 128 {
                return (Vec::new(), pos);
            }
            let bucket = self
                .splits
                .entry(sid)
                .or_insert_with(|| SplitBucket { total, parts: HashMap::new() });
            bucket.total = total;
            bucket.parts.insert(idx, payload);
            if (bucket.parts.len() as u32) < total {
                return (Vec::new(), pos);
            }
            let bucket = self.splits.remove(&sid).unwrap();
            let mut whole = Vec::new();
            for i in 0..total {
                match bucket.parts.get(&i) {
                    Some(part) => whole.extend_from_slice(part),
                    None => return (Vec::new(), pos),
                }
            }
            payload = whole;
        }

        // Reliable-ordered delivery (reliability 3/7 only, as in Python).
        if let Some(order) = order_index {
            if matches!(reliability, 3 | 7) {
                if order < self.expect_order {
                    return (Vec::new(), pos);
                }
                if order > self.expect_order {
                    if self.order_buffer.len() < 4096 {
                        self.order_buffer.insert(order, payload);
                    }
                    return (Vec::new(), pos);
                }
                self.expect_order = (self.expect_order + 1) & 0xFF_FFFF;
                let mut ready = vec![payload];
                while let Some(p) = self.order_buffer.remove(&self.expect_order) {
                    ready.push(p);
                    self.expect_order = (self.expect_order + 1) & 0xFF_FFFF;
                }
                return (ready, pos);
            }
        }
        (vec![payload], pos)
    }

    fn handle_payload(&mut self, payload: &[u8], now: f64, game: &mut Vec<Vec<u8>>) {
        let Some(&pid) = payload.first() else { return };
        match pid {
            ID_CONNECTION_REQUEST => {
                // client guid + ping time, both BE i64.
                let Some(raw) = payload.get(1..17) else { return };
                let client_guid = i64::from_be_bytes(raw[0..8].try_into().unwrap());
                let ping_time = i64::from_be_bytes(raw[8..16].try_into().unwrap());
                self.client_guid = client_guid;
                let mut accepted = Vec::with_capacity(160);
                accepted.push(ID_CONNECTION_REQUEST_ACCEPTED);
                accepted.extend_from_slice(&raknet_address(self.addr));
                accepted.extend_from_slice(&0u16.to_be_bytes()); // system index
                let dummy = raknet_address(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0));
                for _ in 0..20 {
                    accepted.extend_from_slice(&dummy);
                }
                accepted.extend_from_slice(&ping_time.to_be_bytes());
                accepted.extend_from_slice(&now_ms(now).to_be_bytes());
                let d = self.encapsulate_inner(&accepted, 0, now);
                self.emit(d);
            }
            ID_NEW_INCOMING_CONNECTION => {
                self.connected = true;
                self.events.push(ConnectionEvent::Connected);
                let mut ping = Vec::with_capacity(9);
                ping.push(ID_CONNECTED_PING);
                ping.extend_from_slice(&now_ms(now).to_be_bytes());
                let d = self.encapsulate_inner(&ping, 0, now);
                self.emit(d);
            }
            ID_CONNECTED_PING => {
                let Some(ping_time) = payload.get(1..9) else { return };
                let mut pong = Vec::with_capacity(17);
                pong.push(ID_CONNECTED_PONG);
                pong.extend_from_slice(ping_time);
                pong.extend_from_slice(&now_ms(now).to_be_bytes());
                let d = self.encapsulate_inner(&pong, 0, now);
                self.emit(d);
            }
            ID_CONNECTED_PONG => {}
            ID_DISCONNECTION_NOTIFICATION => {
                self.disconnected = true;
                self.events.push(ConnectionEvent::Disconnected);
            }
            ID_BATCH => self.handle_batch(&payload[1..], game),
            _ => {}
        }
    }

    fn handle_batch(&mut self, body: &[u8], game: &mut Vec<Vec<u8>>) {
        let owned: Vec<u8>;
        let body: &[u8] = if self.compression {
            let Some((&ctype, rest)) = body.split_first() else {
                return;
            };
            match ctype {
                0 => {
                    // Raw deflate; cap output (Python had no cap).
                    let mut dec = DeflateDecoder::new(rest).take(16 * 1024 * 1024 + 1);
                    let mut out = Vec::new();
                    if dec.read_to_end(&mut out).is_err() || out.len() > 16 * 1024 * 1024 {
                        return;
                    }
                    owned = out;
                    &owned
                }
                0xFF => rest,
                _ => return, // unknown compression type
            }
        } else {
            body
        };
        let mut r = Reader::new(body);
        while r.remaining() > 0 {
            let Some(ln) = r.varuint() else { break };
            let Some(pkt) = r.bytes(ln as usize) else { break };
            if !pkt.is_empty() {
                game.push(pkt.to_vec());
            }
        }
    }
}

// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    fn addr() -> SocketAddr {
        "192.168.1.50:54321".parse().unwrap()
    }

    fn server() -> RakNetServer {
        RakNetServer::new(0x1122_3344_5566_7788, 1492)
    }

    #[test]
    fn offline_ping_pong_magic_and_layout() {
        let srv = server();
        let cfg = Config::default();
        let motd = srv.motd_string(&cfg, 3);
        assert_eq!(
            motd,
            format!(
                "MCPE;velors Server;766;1.21.50;3;20;{};velors;Survival;",
                0x1122_3344_5566_7788i64
            )
        );
        let mut ping = vec![0x01];
        ping.extend_from_slice(&123456789i64.to_be_bytes());
        ping.extend_from_slice(&MAGIC);
        ping.extend_from_slice(&999i64.to_be_bytes()); // client guid
        let pong = srv.handle_offline(&ping, addr(), &motd).unwrap();
        assert_eq!(pong[0], 0x1C);
        assert_eq!(&pong[1..9], &123456789i64.to_be_bytes());
        assert_eq!(&pong[9..17], &0x1122_3344_5566_7788i64.to_be_bytes());
        assert_eq!(&pong[17..33], &MAGIC);
        let name_len = u16::from_be_bytes(pong[33..35].try_into().unwrap()) as usize;
        assert_eq!(&pong[35..35 + name_len], motd.as_bytes());
        assert_eq!(pong.len(), 35 + name_len);
        // Bad magic / short datagram: no reply.
        let mut bad = ping.clone();
        bad[10] ^= 0xFF;
        assert!(srv.handle_offline(&bad, addr(), &motd).is_none());
        assert!(srv.handle_offline(&ping[..20], addr(), &motd).is_none());
        // 0x02 variant answers too.
        let mut ping2 = ping.clone();
        ping2[0] = 0x02;
        assert_eq!(srv.handle_offline(&ping2, addr(), &motd).unwrap()[0], 0x1C);
    }

    #[test]
    fn ocr1_reply_and_incompatible() {
        let srv = server();
        let mut req = vec![0x05];
        req.extend_from_slice(&MAGIC);
        req.push(11);
        req.resize(1492 - 28, 0); // MTU probe padding
        let reply = srv.handle_offline(&req, addr(), "motd").unwrap();
        assert_eq!(reply[0], 0x06);
        assert_eq!(&reply[1..17], &MAGIC);
        assert_eq!(&reply[17..25], &srv.server_guid.to_be_bytes());
        assert_eq!(reply[25], 0);
        assert_eq!(u16::from_be_bytes(reply[26..28].try_into().unwrap()), 1492);

        let mut old = vec![0x05];
        old.extend_from_slice(&MAGIC);
        old.push(10); // wrong RakNet version
        let reply = srv.handle_offline(&old, addr(), "motd").unwrap();
        assert_eq!(reply[0], 0x19);
        assert_eq!(reply[1], RAKNET_PROTOCOL);
        assert_eq!(&reply[2..18], &MAGIC);
        assert_eq!(&reply[18..26], &srv.server_guid.to_be_bytes());
    }

    #[test]
    fn ocr2_reply_clamps_mtu_and_reports_session() {
        let srv = server();
        let mut req = vec![0x07];
        req.extend_from_slice(&MAGIC);
        req.extend_from_slice(&raknet_address("10.0.0.1:19132".parse().unwrap()));
        req.extend_from_slice(&9000u16.to_be_bytes()); // mtu, over ceiling
        req.extend_from_slice(&(-42i64).to_be_bytes()); // client guid
        let out = srv.handle_offline_outcome(&req, addr(), "motd").unwrap();
        assert_eq!(out.response[0], 0x08);
        assert_eq!(&out.response[1..17], &MAGIC);
        assert_eq!(&out.response[17..25], &srv.server_guid.to_be_bytes());
        let (echoed, pos) = parse_raknet_address(&out.response, 25).unwrap();
        assert_eq!(echoed, addr());
        assert_eq!(u16::from_be_bytes(out.response[pos..pos + 2].try_into().unwrap()), 1492);
        assert_eq!(out.response[pos + 2], 0);
        assert_eq!(
            out.new_connection,
            Some(NewConnection { addr: addr(), mtu: 1492, client_guid: -42 })
        );
        // Tiny MTU clamps up to 400.
        let mut req2 = req.clone();
        let n = req2.len();
        req2[n - 10..n - 8].copy_from_slice(&100u16.to_be_bytes());
        let out2 = srv.handle_offline_outcome(&req2, addr(), "motd").unwrap();
        assert_eq!(out2.new_connection.unwrap().mtu, 400);
    }

    #[test]
    fn address_codec_roundtrip() {
        let v4: SocketAddr = "1.2.3.4:19132".parse().unwrap();
        let enc = raknet_address(v4);
        // Inverted octets, BE port.
        assert_eq!(enc, vec![4, !1, !2, !3, !4, 0x4A, 0xBC]);
        assert_eq!(parse_raknet_address(&enc, 0), Some((v4, 7)));

        let v6: SocketAddr = "[2001:db8::1]:19132".parse().unwrap();
        let enc = raknet_address(v6);
        assert_eq!(enc.len(), 29);
        assert_eq!(enc[0], 6);
        assert_eq!(parse_raknet_address(&enc, 0), Some((v6, 29)));
        assert_eq!(parse_raknet_address(&[9, 0, 0], 0), None);
        assert_eq!(parse_raknet_address(&[4, 1, 2], 0), None);
    }

    #[test]
    fn ack_records_encode_decode() {
        // Singles + ranges coalesce; roundtrip through the parser.
        let ack = build_ack(&[5, 3, 4, 9, 3, 20, 21, 22]);
        assert_eq!(ack[0], 0xC0);
        assert_eq!(u16::from_be_bytes(ack[1..3].try_into().unwrap()), 3);
        assert_eq!(parse_ack_records(&ack[1..]), vec![3, 4, 5, 9, 20, 21, 22]);
        // Exact bytes: range(3,5), single(9), range(20,22).
        assert_eq!(
            ack,
            vec![
                0xC0, 0, 3, //
                0, 3, 0, 0, 5, 0, 0, //
                1, 9, 0, 0, //
                0, 20, 0, 0, 22, 0, 0,
            ]
        );
        assert_eq!(build_nack(&[7])[0], 0xA0);
        // Range cap: a..=a+4096 even if b is far beyond.
        let mut rec = vec![0u8, 1, 0];
        rec.extend_from_slice(&0u32.to_le_bytes()[..3]);
        rec.extend_from_slice(&100_000u32.to_le_bytes()[..3]);
        let seqs = parse_ack_records(&rec);
        assert_eq!(seqs.len(), 4097);
        assert_eq!(*seqs.last().unwrap(), 4096);
        // Truncation is tolerated.
        assert!(parse_ack_records(&[]).is_empty());
        assert!(parse_ack_records(&[0, 2, 1, 5]).is_empty());
    }

    fn pair(mtu: u16) -> (Connection, Connection) {
        (
            Connection::new(addr(), mtu, 111),
            Connection::new("10.0.0.2:19132".parse().unwrap(), mtu, 222),
        )
    }

    #[test]
    fn batch_roundtrip_split_and_reassembly() {
        let (mut a, mut b) = pair(400); // small MTU forces splits
        let big: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        let packets = vec![vec![0x01, 1, 2, 3], big.clone(), vec![0x09, 9]];
        let datagrams = a.encapsulate_batch_at(&packets, 100.0);
        assert!(datagrams.len() > 5, "expected split frame-sets");
        for d in &datagrams {
            assert_eq!(d[0], 0x80);
            assert!(d.len() <= 400, "datagram exceeds MTU: {}", d.len());
        }
        // Deliver out of order + one duplicate: ordering buffer and
        // dedup must still yield each packet exactly once, in order.
        let mut got = Vec::new();
        let mut shuffled = datagrams.clone();
        shuffled.reverse();
        shuffled.push(datagrams[0].clone());
        for d in &shuffled {
            got.extend(b.handle_datagram(d, 100.1));
        }
        assert_eq!(got, packets);
        // ACKs flush on tick and clear the sender's unacked set.
        let ack = b.tick(100.2);
        assert_eq!(ack.len(), 1);
        assert_eq!(ack[0][0], 0xC0);
        assert!(a.unacked_count() > 0);
        a.handle_datagram(&ack[0], 100.3);
        assert_eq!(a.unacked_count(), 0);
        // Nothing to resend after ACK, even long past the timeout.
        assert!(a.tick(200.0).is_empty());
    }

    #[test]
    fn resend_after_timeout_and_nack() {
        let (mut a, mut b) = pair(1492);
        let d = a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        assert_eq!(d.len(), 1);
        assert!(a.tick(1.9).is_empty()); // not yet
        let resent = a.tick(2.1);
        assert_eq!(resent.len(), 1);
        assert_eq!(resent[0][0], 0x80);
        assert_ne!(resent[0][1..4], d[0][1..4]); // fresh sequence
        assert_eq!(&resent[0][4..], &d[0][4..]); // same encapsulated bytes
        // Receiver accepts the resend once; the original is a dup by
        // message index even though its datagram seq is new to it.
        assert_eq!(b.handle_datagram(&resent[0], 2.2).len(), 1);
        assert!(b.handle_datagram(&d[0], 2.3).is_empty());
        // NACK triggers an immediate resend via take_outgoing.
        let nack = build_nack(&[read_le24(&resent[0], 1).unwrap()]);
        a.handle_datagram(&nack, 2.4);
        let out = a.take_outgoing();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0][0], 0x80);
    }

    #[test]
    fn compression_roundtrip_and_markers() {
        let (mut a, mut b) = pair(1492);
        a.set_compression(true);
        b.set_compression(true);
        // >=256B body: deflate marker 0x00 after 0xFE inside payload.
        let big = vec![0x07u8; 2000];
        let d = a.encapsulate_batch_at(&[big.clone()], 0.0);
        // Frame-set(4) + enc header(1+2+3+4=10) -> payload at 14.
        assert_eq!(d[0][14], 0xFE);
        assert_eq!(d[0][15], 0x00);
        let mut got = Vec::new();
        for dg in &d {
            got.extend(b.handle_datagram(dg, 0.1));
        }
        assert_eq!(got, vec![big]);
        // <256B body: stored marker 0xFF.
        let small = vec![0x08u8, 1, 2];
        let d = a.encapsulate_batch_at(&[small.clone()], 0.2);
        assert_eq!(d[0][14], 0xFE);
        assert_eq!(d[0][15], 0xFF);
        assert_eq!(b.handle_datagram(&d[0], 0.3), vec![small]);
        // Compression off: no type byte, body starts with varuint len.
        let (mut c, mut e) = pair(1492);
        let d = c.encapsulate_batch_at(&[vec![0x09u8, 5]], 0.0);
        assert_eq!(d[0][14], 0xFE);
        assert_eq!(d[0][15], 2); // varuint packet length
        assert_eq!(e.handle_datagram(&d[0], 0.1), vec![vec![0x09, 5]]);
    }

    #[test]
    fn batch_grouping_32k() {
        let (mut a, mut b) = pair(1492);
        // Three 20KB packets -> groups of one packet each (>32KB pairs).
        let packets: Vec<Vec<u8>> = (0..3).map(|i| vec![i as u8; 20_000]).collect();
        let datagrams = a.encapsulate_batch_at(&packets, 0.0);
        let mut got = Vec::new();
        for d in &datagrams {
            got.extend(b.handle_datagram(d, 0.1));
        }
        assert_eq!(got, packets);
    }

    /// Wrap a raw payload in a reliability-0 frame-set like a client.
    fn client_frame(payload: &[u8], seq: u32) -> Vec<u8> {
        let mut enc = vec![0u8]; // reliability 0, no split
        enc.extend_from_slice(&((payload.len() * 8) as u16).to_be_bytes());
        enc.extend_from_slice(payload);
        let mut d = vec![0x80];
        d.extend_from_slice(&seq.to_le_bytes()[..3]);
        d.extend_from_slice(&enc);
        d
    }

    #[test]
    fn connected_control_payloads() {
        let mut c = Connection::new(addr(), 1492, 0);
        // ConnectionRequest 0x09 -> accepted 0x10 (rel 0).
        let mut req = vec![0x09];
        req.extend_from_slice(&777i64.to_be_bytes()); // client guid
        req.extend_from_slice(&555i64.to_be_bytes()); // ping time
        c.handle_datagram(&client_frame(&req, 0), 10.0);
        let out = c.take_outgoing();
        assert_eq!(out.len(), 1);
        // frame-set 4 + enc header 3 -> payload at 7.
        let p = &out[0][7..];
        assert_eq!(p[0], 0x10);
        let (echoed, pos) = parse_raknet_address(p, 1).unwrap();
        assert_eq!(echoed, addr());
        assert_eq!(&p[pos..pos + 2], &[0, 0]); // system index
        // 20 dummy 0.0.0.0:0 addresses (7 bytes each).
        let dummy = raknet_address("0.0.0.0:0".parse().unwrap());
        for i in 0..20 {
            assert_eq!(&p[pos + 2 + i * 7..pos + 2 + (i + 1) * 7], &dummy[..]);
        }
        let tail = pos + 2 + 20 * 7;
        assert_eq!(&p[tail..tail + 8], &555i64.to_be_bytes());
        assert_eq!(&p[tail + 8..tail + 16], &10_000i64.to_be_bytes());
        assert_eq!(c.client_guid, 777);

        // ConnectedPing 0x00 -> pong 0x03 echoing ping time.
        let mut ping = vec![0x00];
        ping.extend_from_slice(&4242i64.to_be_bytes());
        c.handle_datagram(&client_frame(&ping, 1), 11.0);
        let out = c.take_outgoing();
        let p = &out[0][7..];
        assert_eq!(p[0], 0x03);
        assert_eq!(&p[1..9], &4242i64.to_be_bytes());
        assert_eq!(&p[9..17], &11_000i64.to_be_bytes());

        // NewIncomingConnection 0x13 -> connected + server ping 0x00.
        c.handle_datagram(&client_frame(&[0x13, 1, 2, 3], 2), 12.0);
        assert!(c.connected);
        let out = c.take_outgoing();
        assert_eq!(out[0][7], 0x00);
        assert_eq!(&out[0][8..16], &12_000i64.to_be_bytes());
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Connected]);

        // Disconnect 0x15.
        c.handle_datagram(&client_frame(&[0x15], 3), 13.0);
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);
    }

    #[test]
    fn exact_bytes_match_python() {
        // Golden bytes captured from server.py Session.send_batch /
        // flush_acks with mtu=400, counters at zero.
        let mut c = Connection::new(addr(), 400, 0);
        let d = c.encapsulate_batch_at(&[vec![0x01, 1, 2, 3]], 0.0);
        assert_eq!(d.len(), 1);
        assert_eq!(
            d[0],
            vec![
                0x80, 0, 0, 0, // frame-set, seq 0
                0x60, 0x00, 0x30, // rel 3, 48 bits
                0, 0, 0, // msg index
                0, 0, 0, 0, // order index + channel
                0xFE, 4, 0x01, 1, 2, 3,
            ]
        );
        // Split: 1000-byte packet, chunk 340, split id starts at 1.
        let mut c = Connection::new(addr(), 400, 0);
        let big: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
        let d = c.encapsulate_batch_at(&[big], 0.0);
        assert_eq!(d.iter().map(|x| x.len()).collect::<Vec<_>>(), vec![364, 364, 347]);
        assert_eq!(
            &d[0][..24],
            &[
                0x80, 0, 0, 0, 0x70, 0x0A, 0xA0, 0, 0, 0, 0, 0, 0, 0, //
                0, 0, 0, 3, 0, 1, 0, 0, 0, 0,
            ]
        );
        assert_eq!(&d[2][4..7], &[0x70, 0x0A, 0x18]); // last part 323*8 bits
        // ACK golden bytes.
        assert_eq!(
            build_ack(&[3, 4, 5, 9, 20, 21, 22]),
            vec![
                0xC0, 0, 3, 0, 3, 0, 0, 5, 0, 0, 1, 9, 0, 0, 0, 20, 0, 0, 22, 0, 0,
            ]
        );
        // IPv6 address golden bytes (Linux AF_INET6 = 10 LE).
        assert_eq!(
            raknet_address("[2001:db8::1]:19132".parse().unwrap()),
            vec![
                0x06, 0x0A, 0x00, 0x4A, 0xBC, 0, 0, 0, 0, 0x20, 0x01, 0x0D, 0xB8, 0, 0, 0, 0,
                0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0,
            ]
        );
    }

    #[test]
    fn channel_mode_delivery() {
        let (out_tx, out_rx) = flume::unbounded();
        let (game_tx, game_rx) = flume::unbounded();
        let mut a = Connection::with_channels(addr(), 1492, 1, out_tx, game_tx);
        let mut b = Connection::new(addr(), 1492, 2);
        // encapsulate_batch returns empty; datagram arrives on channel.
        assert!(a.encapsulate_batch_at(&[vec![0x01, 9]], 0.0).is_empty());
        let d = out_rx.recv().unwrap();
        let game = b.handle_datagram(&d, 0.1);
        assert_eq!(game, vec![vec![0x01, 9]]);
        // And back: b's batch into a arrives on a's game channel.
        let d2 = b.encapsulate_batch_at(&[vec![0x02, 8]], 0.2);
        assert!(a.handle_datagram(&d2[0], 0.3).is_empty());
        assert_eq!(game_rx.recv().unwrap(), vec![0x02, 8]);
    }

    #[test]
    fn malformed_datagrams_do_not_panic() {
        let mut c = Connection::new(addr(), 1492, 0);
        for d in [
            &[][..],
            &[0x80][..],
            &[0x80, 1, 0][..],
            &[0x80, 1, 0, 0, 0x60, 0xFF][..],       // truncated enc header
            &[0x80, 2, 0, 0, 0x60, 0xFF, 0xFF, 1][..], // length beyond data
            &[0xC0][..],
            &[0xA0, 0, 5, 1][..],
            &[0x00, 1, 2][..],
        ] {
            assert!(c.handle_datagram(d, 0.0).is_empty());
        }
        // Truncated batch body is dropped, not dispatched.
        c.set_compression(true);
        let frame = client_frame(&[0xFE, 0x00, 0xFF, 0xFF, 0xFF], 9);
        assert!(c.handle_datagram(&frame, 0.0).is_empty());
    }
}
