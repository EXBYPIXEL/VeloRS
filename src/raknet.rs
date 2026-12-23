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
//!   by `tick`, and prepended to the next `encapsulate*` result so a
//!   first send can never overtake an earlier queued resend/ACK on
//!   the wire — generation order is wire order).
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

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Instant;

use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use std::io::Write as _;

use crate::codec::{varuint_len, Reader, Writer};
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
/// BH-wave7: RakNet has 32 ordered streams; order channels
/// are 0..32. A channel byte >= 32 is malformed (RakLib
/// rejects it), not a 33rd..256th stream.
pub const MAX_ORDER_CHANNELS: u8 = 32;
/// BH-wave7: widest span one ACK/NACK range record may
/// cover (`start..=start + MAX_ACK_RANGE_SPAN`). The parser
/// caps a range there (a corrupt range must not invent
/// unbounded seqs), so the builders must split wider runs
/// at the same bound: `flush_nacks` coalescing a full
/// 8192-entry queue into one 0..8191 record emitted a
/// datagram this file's own parser read back as only the
/// first 4097 seqs — the rest were never NACKed (or, for
/// ACKs, never cleared) and recovered only on timeout.
pub const MAX_ACK_RANGE_SPAN: u32 = 4096;
/// Unacked frame-sets are resent after this many seconds (Python: 2.0).
pub const RESEND_AFTER_SECS: f64 = 2.0;
/// `send_batch` group ceiling in Python.
pub const MAX_BATCH_GROUP: usize = 32768;
/// Batches at least this large are deflated once compression is on.
pub const COMPRESSION_THRESHOLD: usize = 256;
/// BH-laneQ: incomplete split buckets idle longer than this are
/// expired (and the oldest is evicted when the bucket table is
/// full). Before, 128 incomplete splits pinned the table forever:
/// every later split part was dropped *after* its datagram was
/// ACKed, so the sender never resent and the ordered stream wedged.
pub const SPLIT_TIMEOUT_SECS: f64 = 30.0;
/// BH-laneQ: max split buckets held at once (evict-oldest beyond).
pub const MAX_SPLIT_BUCKETS: usize = 128;
/// BH-laneQ: cap timeout resends per `tick` (oldest first); the
/// rest stay expired for the next tick. An ACK-loss burst of
/// hundreds of chunk datagrams otherwise re-floods the client in
/// one tick, recreating the loss that caused the timeout.
pub const MAX_RESEND_PER_TICK: usize = 64;
/// BH-laneQ: flush ACKs immediately once this many datagram seqs
/// are queued, instead of waiting for the 50 ms tick — bounds the
/// queue under an inbound flood and ACK latency under load.
pub const ACK_FLUSH_AT: usize = 64;
/// BH-lane13: total bytes held across all incomplete split
/// buckets. Per-bucket (16 MiB) x bucket-count (128) caps alone
/// allowed ~2 GiB of pinned reassembly memory per connection.
pub const MAX_SPLIT_TOTAL_BYTES: usize = 32 * 1024 * 1024;
/// BH-lane13: bytes held in the reliable-ordered gap buffer
/// (count cap alone: 4096 payloads x up to 16 MiB reassembled).
pub const MAX_ORDER_BUFFER_BYTES: usize = 32 * 1024 * 1024;
/// BH-lane13: how far ahead of `expect_order` a payload may be
/// buffered. Far-future orders (spoof/corruption) otherwise fill
/// the gap buffer and legitimate orders behind them are dropped.
pub const MAX_ORDER_AHEAD: u32 = 4096;
/// BH-lane13: missing datagram seqs NACKed per gap. A larger jump
/// is a resync/spoof, not loss; timeout resend is the fallback.
pub const MAX_NACK_GAP: u32 = 2048;
/// BH-lane13: encapsulated packets parsed per datagram. A packed
/// datagram of tiny connected-pings otherwise fans out into
/// hundreds of pong datagrams (amplification); real Bedrock
/// clients pack a handful per frame-set.
pub const MAX_ENCAPSULATED_PER_DATAGRAM: usize = 256;
/// BH-lane13: game packets dispatched per batch. A 16 MiB
/// decompressed batch of 1-byte packets is ~8M allocations.
pub const MAX_PACKETS_PER_BATCH: usize = 65_536;
/// BH-wave9: game packets dispatched per `handle_datagram`
/// call, across every batch it releases. The per-batch cap
/// alone multiplied by the order buffer: one gap-filling
/// datagram could release up to 4096 buffered batches, each
/// dispatching `MAX_PACKETS_PER_BATCH` packets (~268M
/// allocations from one inbound datagram). Same ceiling as
/// one batch; exceeding it is ACKed-but-undispatchable, so
/// it signals teardown like a malformed batch, never a
/// silent drop.
pub const MAX_GAME_PACKETS_PER_DATAGRAM: usize = 65_536;
/// BH-wave9: game packet bytes dispatched per
/// `handle_datagram` call, across every batch it releases.
/// The 16 MiB decompressed-batch ceiling alone multiplied
/// the same way: buffered compressed batches (32 MiB order
/// budget) each expanding to 16 MiB dispatched tens of GiB
/// into one returned `Vec`. Same ceiling as one batch;
/// exceeding it signals teardown (see above).
pub const MAX_GAME_BYTES_PER_DATAGRAM: usize = 16 * 1024 * 1024;
/// BH-wave9: control replies (connection-accepted, server
/// ping, connected pong) emitted per `handle_datagram`
/// call. `MAX_ENCAPSULATED_PER_DATAGRAM` alone let one
/// datagram packed with tiny connected-pings / connection
/// requests fan out into 256 reply datagrams (the ~160-byte
/// accepted reply from a 17-byte request is the worst
/// ratio), repeatable at line rate. A real client sends at
/// most one of each per datagram and retransmits on loss,
/// so excess replies are dropped, not signalled: state
/// transitions (connected, guid) still apply, and the next
/// datagram may reply again.
pub const MAX_CONTROL_REPLIES_PER_DATAGRAM: usize = 4;
/// BH-net: queued gap-NACK seqs held until the next tick. Each
/// gap is capped (MAX_NACK_GAP), but repeated seq jumps before
/// a tick otherwise accumulate missing seqs without bound.
pub const MAX_NACK_QUEUE: usize = 8192;
/// BH-raknet: hard bound on retained unacked frame-sets (count).
/// Flow control lives in the caller (server TransportWindow,
/// max ~256 MTU in flight; join burst ~500 datagrams), so this
/// is a safety bound with ~8x headroom, not a window: reaching
/// it means the peer has stopped ACKing. Overflow evicts the
/// oldest-sent entries and signals `Disconnected` (see
/// `retain_unacked`) — a dropped reliable-ordered datagram can
/// never be recovered in-stream, so teardown + rejoin beats a
/// silent wedge or unbounded retained clones.
pub const MAX_UNACKED_DATAGRAMS: usize = 4096;
/// BH-raknet: hard bound on retained unacked bytes. Binds
/// before the count cap at large MTU (8195-byte datagrams);
/// at MTU 1492 the count cap binds first (~5.9 MiB retained).
pub const MAX_UNACKED_BYTES: usize = 8 * 1024 * 1024;
/// BH-raknet: resends (timeout- or NACK-driven) after which a
/// datagram is given up and the connection signalled
/// disconnected. Timeout path alone takes ~286s to exhaust
/// (2+4+8+16+32*8); a peer still not ACKing it by then is
/// half-dead and the ordered stream is wedged behind it.
pub const MAX_RESEND_RETRIES: u8 = 12;
/// BH-raknet: immediate NACK-triggered resends allowed per
/// `NACK_RESEND_WINDOW_SECS`. Per-datagram cap alone
/// (MAX_RESEND_PER_TICK) let a peer spam NACK datagrams and
/// re-flood itself (or a spoofed source addr) at line rate;
/// beyond the budget, NACKed datagrams are expedited to the
/// next ticks instead (still capped per tick), so legitimate
/// loss bursts recover in ~a tick, not after backoff.
pub const MAX_NACK_RESENDS_PER_SEC: usize = 256;
/// BH-raknet: fixed window for the NACK resend budget.
pub const NACK_RESEND_WINDOW_SECS: f64 = 1.0;
/// BH-raknet: datagrams queued by `emit` in return-value mode
/// before excess is dropped. Per inbound datagram at most
/// ~MAX_RESEND_PER_TICK + a few are emitted and the caller
/// drains per datagram/tick, so this only binds if the caller
/// stops draining; dropped resends stay unacked and recover
/// via tick, dropped pongs are harmless.
pub const MAX_PENDING_OUTGOING: usize = 4096;

/// BH-lane13: timeout-resend delay by retry count: 2s doubling
/// to a 32s cap. Fixed 2s resends re-flooded a dead/stalled
/// client forever at full rate; NACK resends stay immediate.
pub fn resend_delay_secs(retries: u8) -> f64 {
    RESEND_AFTER_SECS * (1u32 << retries.min(4)) as f64
}

/// Process-wide monotonic seconds, the clock `now` parameters expect.
pub fn monotonic_now() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// BH-laneQ: raw-deflate (level 7, as before) but only return the
/// result when it is strictly smaller than the input; `None` tells
/// the caller to send the batch stored (`0xFF`).
fn deflate_smaller(body: &[u8]) -> Option<Vec<u8>> {
    let mut enc = DeflateEncoder::new(
        Vec::with_capacity(body.len() / 2),
        Compression::new(7),
    );
    enc.write_all(body).ok()?;
    let comp = enc.finish().ok()?;
    (comp.len() < body.len()).then_some(comp)
}

/// Compressed single-packet batch payloads, keyed by the
/// shared packet's allocation. A cached LevelChunk sent to
/// N players (or resent) deflates once, not N times; the
/// `Weak` validates the key so a recycled address can
/// never serve another packet's payload. Bounded: the map
/// clears wholesale at the cap (entries are re-derivable).
fn compressed_batch_cache(
) -> &'static Mutex<HashMap<usize, (Weak<[u8]>, Arc<[u8]>)>> {
    static CACHE: OnceLock<
        Mutex<HashMap<usize, (Weak<[u8]>, Arc<[u8]>)>>,
    > = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn compressed_single_payload(
    packet: &Arc<[u8]>,
) -> Option<Arc<[u8]>> {
    let key = Arc::as_ptr(packet) as *const u8 as usize;
    {
        let cache = compressed_batch_cache().lock().unwrap();
        if let Some((weak, payload)) = cache.get(&key) {
            if weak.upgrade().is_some_and(|live| {
                Arc::ptr_eq(&live, packet)
            }) {
                return Some(payload.clone());
            }
        }
    }
    // Frame exactly as encapsulate_batch_group does for a
    // one-packet group, then deflate the framed body.
    let mut w = Writer::with_capacity(packet.len() + 8);
    w.framed(packet);
    let body = w.finish();
    let comp = deflate_smaller(&body)?;
    let mut payload = Vec::with_capacity(comp.len() + 2);
    payload.push(ID_BATCH);
    payload.push(0); // zlib/deflate
    payload.extend_from_slice(&comp);
    let payload: Arc<[u8]> = Arc::from(payload);
    let mut cache = compressed_batch_cache().lock().unwrap();
    if cache.len() >= 1024 {
        cache.clear();
    }
    cache.insert(key, (Arc::downgrade(packet), payload.clone()));
    Some(payload)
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
/// socket.AF_INET6)` does on Linux, plus the address's flow-info and
/// scope-id (both big-endian u32). Those fields used to be written as
/// zero and dropped again on parse, so a link-local peer address
/// (`fe80::…%iface`, scope-id = interface index) did not survive the
/// codec: `parse_raknet_address(raknet_address(a)) != a`, and the
/// echoed OCR2 / connection-accepted address lost the interface the
/// peer is reachable on. Zero flow-info/scope-id (every global
/// address) encodes byte-identically to before.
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
            out.extend_from_slice(&a.flowinfo().to_be_bytes());
            out.extend_from_slice(&a.ip().octets());
            out.extend_from_slice(&a.scope_id().to_be_bytes());
            out
        }
    }
}

/// Parse a RakNet address at `pos`; returns the address and the offset
/// just past it, or `None` on truncation / unknown version (Python
/// raised, and the caller dropped the packet).
pub fn parse_raknet_address(buf: &[u8], pos: usize) -> Option<(SocketAddr, usize)> {
    // BH-lane13: checked offsets — a pub-API caller passing a pos
    // near usize::MAX overflowed pos+29 (panic in debug).
    let at = |off: usize, len: usize| -> Option<&[u8]> {
        let start = pos.checked_add(off)?;
        buf.get(start..start.checked_add(len)?)
    };
    let ver = *buf.get(pos)?;
    match ver {
        4 => {
            let raw = at(1, 4)?;
            let ip = Ipv4Addr::new(!raw[0], !raw[1], !raw[2], !raw[3]);
            let port = u16::from_be_bytes(at(5, 2)?.try_into().ok()?);
            Some((SocketAddr::new(IpAddr::V4(ip), port), pos + 7))
        }
        6 => {
            // ver, family(2), port(2), flow(4), ip(16), scope(4)
            let port = u16::from_be_bytes(at(3, 2)?.try_into().ok()?);
            let flowinfo = u32::from_be_bytes(at(5, 4)?.try_into().ok()?);
            let raw: [u8; 16] = at(9, 16)?.try_into().ok()?;
            let scope_id = u32::from_be_bytes(at(25, 4)?.try_into().ok()?);
            Some((
                SocketAddr::V6(SocketAddrV6::new(
                    Ipv6Addr::from(raw),
                    port,
                    flowinfo,
                    scope_id,
                )),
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
/// `start + MAX_ACK_RANGE_SPAN`, as in Python). Truncated trailing records are
/// ignored instead of raising.
pub fn parse_ack_records(data: &[u8]) -> Vec<u32> {
    parse_ack_records_inner(data).0
}

/// BH-wave13: [`parse_ack_records`] plus whether every
/// declared record was actually present and well-formed.
/// The pub parser stays lenient (truncated trailing records
/// ignored, as documented), but `handle_datagram` must not
/// act on the prefix of a malformed ACK/NACK: a count
/// promising two records with the second truncated or of
/// an invalid type still cleared the first record's
/// unacked entry — stamping a HeavyGate `Acked` clear and
/// perf Acked credit from a corrupt datagram — or, for a
/// NACK, resent it and refreshed `last_seen`. Garbage
/// mutates no state (BH-wave6/11); the sender's next
/// well-formed ACK/NACK (or the resend timer) recovers.
/// BH-wave16: trailing *zero* bytes past the declared
/// records stay tolerated (padding, pinned in BH-wave13),
/// but a nonzero tail is the same atomic garbage as a
/// truncated record — before, `count=1` + one valid record
/// + `[0xFF]` still cleared that record's unacked entry,
/// stamped the HeavyGate `Acked` clear / perf credit, and
/// refreshed `last_seen` (or resent, for a NACK), exactly
/// the corrupt-datagram clear BH-wave13 closed for the
/// truncated-second-record shape; the frame-set path has
/// always judged a nonzero tail incomplete while zero
/// padding stays complete. The 65536-seq expansion cap
/// still truncates seqs without making the datagram
/// malformed — remaining records are still walked for
/// validity, tail included.
fn parse_ack_records_inner(data: &[u8]) -> (Vec<u32>, bool) {
    let mut seqs = Vec::new();
    if data.len() < 2 {
        return (seqs, false);
    }
    let count = u16::from_be_bytes([data[0], data[1]]) as usize;
    let mut pos = 2usize;
    for _ in 0..count {
        let Some(&rtype) = data.get(pos) else {
            return (seqs, false);
        };
        pos += 1;
        if rtype == 1 {
            let Some(s) = read_le24(data, pos) else {
                return (seqs, false);
            };
            pos += 3;
            if seqs.len() < 65536 {
                seqs.push(s);
            }
        } else if rtype == 0 {
            let (Some(a), Some(b)) = (read_le24(data, pos), read_le24(data, pos + 3)) else {
                return (seqs, false);
            };
            pos += 6;
            // BH-lane1: 24-bit sequence numbers wrap; a range may
            // legitimately cross 0xFF_FFFF -> 0 (b < a). Old code
            // dropped it, so those frame-sets were resent forever.
            // Cap the span at 4097 sequences as before.
            let span = b.wrapping_sub(a) & 0xFF_FFFF;
            let span = span.min(MAX_ACK_RANGE_SPAN);
            let room = 65536usize.saturating_sub(seqs.len());
            seqs.extend((0..=span).take(room).map(|i| (a + i) & 0xFF_FFFF));
        } else {
            // BH-lane13: record type is 0=range / 1=single only;
            // other values are corruption, not a range. Stop
            // instead of inventing seqs that clear/resend state.
            return (seqs, false);
        }
    }
    // BH-wave16: nonzero tail past the declared records
    // is malformed (see above); zero padding is not.
    (seqs, data[pos..].iter().all(|b| *b == 0))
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

/// BH-net: coalesce seqs into ACK/NACK records. Seqs are
/// 24-bit on the wire; mask before sort/dedup so a pub-API
/// caller passing >= 2^24 cannot alias onto a live seq (the
/// LE24 write silently truncated) or emit duplicate records.
/// Valid seqs (< 2^24, every internal caller) are unchanged.
fn coalesce_records(seqs: &[u32]) -> Vec<(u32, u32)> {
    // BH-wave23: the common caller is `flush_acks`, whose
    // queue is already non-decreasing 24-bit seqs (datagrams
    // arrive in order; a duplicate re-ACK repeats the last
    // seq). Coalesce that shape in one pass with no sorted
    // copy allocated and no sort; the first out-of-order or
    // >= 2^24 seq (reorder, wrap, pub-API alias) discards
    // the partial records and falls back to the exact
    // mask + sort path below, so output is unchanged for
    // every input.
    fn push_record(records: &mut Vec<(u32, u32)>, s: u32) {
        match records.last_mut() {
            // Duplicate of the previous seq (sorted input
            // keeps duplicates adjacent): already covered.
            Some((_, prev)) if s == *prev => {}
            // BH-wave7: stop extending at the parser's range
            // cap (see MAX_ACK_RANGE_SPAN); the next seq
            // opens a fresh record instead of riding a range
            // record no conforming parser reads in full.
            Some((start, prev))
                if s == prev.wrapping_add(1)
                    && *prev - *start < MAX_ACK_RANGE_SPAN =>
            {
                *prev = s
            }
            _ => records.push((s, s)),
        }
    }
    let mut records: Vec<(u32, u32)> = Vec::new();
    let mut prev: Option<u32> = None;
    for &s in seqs {
        if s > 0xFF_FFFF || matches!(prev, Some(p) if s < p) {
            let mut sorted: Vec<u32> =
                seqs.iter().map(|s| s & 0xFF_FFFF).collect();
            sorted.sort_unstable();
            records.clear();
            for s in sorted {
                push_record(&mut records, s);
            }
            return records;
        }
        prev = Some(s);
        push_record(&mut records, s);
    }
    records
}

fn build_ack_nack(id: u8, seqs: &[u32]) -> Vec<u8> {
    let mut records = coalesce_records(seqs);
    // BH-lane13: record count is BE u16; >65535 records truncated
    // the count and the tail was silently unparseable. Cap the
    // records so count matches bytes (prefer the *_datagrams
    // builders, which split instead of dropping).
    records.truncate(u16::MAX as usize);
    ack_datagram(id, &records)
}

/// BH-laneQ: ACK records split across datagrams of at most
/// `max_len` bytes. `build_ack` alone could emit one datagram far
/// above the negotiated MTU (many non-consecutive seqs queued
/// between ticks), which IP-fragments or is dropped by the client.
/// Records are coalesced exactly as in `build_ack_nack`; at least
/// one record is emitted per datagram even if `max_len` is tiny.
pub fn build_ack_datagrams(seqs: &[u32], max_len: usize) -> Vec<Vec<u8>> {
    build_ack_nack_datagrams(0xC0, seqs, max_len)
}

/// BH-lane13: NACK twin of [`build_ack_datagrams`] (gap recovery).
pub fn build_nack_datagrams(seqs: &[u32], max_len: usize) -> Vec<Vec<u8>> {
    build_ack_nack_datagrams(0xA0, seqs, max_len)
}

fn build_ack_nack_datagrams(id: u8, seqs: &[u32], max_len: usize) -> Vec<Vec<u8>> {
    let records = coalesce_records(seqs);
    let max_len = max_len.max(10); // id + count + one range record
    // BH-wave27: stream records straight into the datagram
    // being built (count placeholder patched on flush).
    // Before, every flush — `flush_acks` runs per tick /
    // inbound datagram — first collected the chunk's
    // records into a growing `Vec<(u32, u32)>`, then
    // `ack_datagram` re-walked it into the byte buffer:
    // one heap allocation plus a second pass per ACK/NACK
    // burst, for bytes written exactly once here. Chunk
    // boundaries (max_len, u16 count ceiling) and wire
    // bytes are unchanged.
    // BH-wave33: size each chunk's buffer from the record
    // bytes still to write, not from `max_len` alone.
    // Before, every chunk reserved the full `max_len`
    // (mtu - 28 from the real callers): the common
    // `flush_acks` shape — 64 consecutive seqs coalesced
    // into one range record, a 10-byte datagram — still
    // allocated 1464 bytes at MTU 1492, and that capacity
    // stayed pinned while the datagram sat in
    // `pending_outgoing` / the writer channel; a pub-API
    // huge `max_len` reserved the 64 KiB cap for an
    // 11-byte datagram. `remaining` is the exact record
    // bytes left (header included below), so a chunk
    // reserves only what it can still fill — never less
    // than its final length, so no chunk regrows except
    // the pre-existing huge-`max_len` case past the
    // 64 KiB hint cap. Wire bytes are unchanged.
    let mut remaining: usize = records
        .iter()
        .map(|(a, b)| if a == b { 4 } else { 7 })
        .sum();
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    let mut cur_records = 0usize;
    for (a, b) in records {
        let rec_len = if a == b { 4 } else { 7 };
        // BH-lane13: also split at the u16 record-count ceiling,
        // not only at max_len (huge max_len truncated the count).
        if cur_records > 0
            && (cur.len() + rec_len > max_len
                || cur_records >= u16::MAX as usize)
        {
            cur[1..3]
                .copy_from_slice(&(cur_records as u16).to_be_bytes());
            out.push(std::mem::take(&mut cur));
            cur_records = 0;
        }
        if cur_records == 0 {
            // Cap the hint: a pub-API max_len may be huge,
            // while the real caller passes mtu - 28.
            // BH-wave33: and never reserve past the bytes
            // this chunk can still hold (see above).
            cur.reserve(
                max_len
                    .min(64 * 1024)
                    .min(3usize.saturating_add(remaining)),
            );
            cur.extend_from_slice(&[id, 0, 0]); // count patched above
        }
        if a == b {
            cur.push(1);
            cur.extend_from_slice(&a.to_le_bytes()[..3]);
        } else {
            cur.push(0);
            cur.extend_from_slice(&a.to_le_bytes()[..3]);
            cur.extend_from_slice(&b.to_le_bytes()[..3]);
        }
        cur_records += 1;
        remaining -= rec_len;
    }
    if cur_records > 0 {
        cur[1..3].copy_from_slice(&(cur_records as u16).to_be_bytes());
        out.push(cur);
    }
    out
}

fn ack_datagram(id: u8, records: &[(u32, u32)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(3 + records.len() * 7);
    out.push(id);
    out.extend_from_slice(&(records.len() as u16).to_be_bytes());
    for &(a, b) in records {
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

/// BH-laneQ: serial-number comparison for 24-bit RakNet counters.
/// `seq_ahead(a, b)` = a is strictly after b within half the
/// 2^24 space. Plain `<`/`max` broke at the wrap: an early
/// order-index 0 arriving while 0xFF_FFFF was still expected was
/// dropped as "old" (after being ACKed), wedging the stream.
fn seq_ahead(a: u32, b: u32) -> bool {
    let diff = a.wrapping_sub(b) & 0xFF_FFFF;
    diff != 0 && diff < 0x80_0000
}

/// How far `seq` lags behind `max_seq` in 24-bit serial space.
fn seq_lag(max_seq: u32, seq: u32) -> u32 {
    max_seq.wrapping_sub(seq) & 0xFF_FFFF
}

fn read_le24(buf: &[u8], pos: usize) -> Option<u32> {
    // BH-lane13: checked end (pos near usize::MAX overflowed).
    let b = buf.get(pos..pos.checked_add(3)?)?;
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

    /// The `MCPE;...` server-list string (only the MOTD field
    /// escapes `;`; gamemode display from velors-core).
    pub fn motd_string(&self, config: &Config, online: u32) -> String {
        let motd = config.motd.replace(';', "\\;");
        // Display spelling owned by velors-core game_mode
        // (adventure/spectator no longer collapse to survival).
        let gamemode = velors_core::game_mode::GameMode::from_id_clamped(
            config.gamemode,
        )
        .bedrock_display_name();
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
            // BH-wave17: the ping is exactly 33 bytes (id,
            // time, magic, client guid); a nonzero tail past
            // it is the same atomic garbage BH-wave16
            // rejected for ACK/NACK, not padding — before, a
            // corrupt/spoofed ping with trailing bytes still
            // drew a pong. Zero padding stays tolerated, as
            // everywhere else in this file. (OCR1 below is
            // exempt: its padding *is* the MTU probe.)
            ID_UNCONNECTED_PING | ID_UNCONNECTED_PING_OPEN_CONNECTIONS
                if data.len() >= 33
                    && data[9..25] == MAGIC
                    && data[33..].iter().all(|b| *b == 0) =>
            {
                // BH-lane13: name length is BE u16; an over-long
                // MOTD/server-name truncated the count and the
                // client parsed a corrupt server-list entry.
                // BH-wave6: back the cut off to a char boundary
                // too — slicing at exactly 65535 bytes could
                // split a multi-byte char and hand the client
                // invalid UTF-8 in the server-list entry.
                let mut name_len = motd.len().min(u16::MAX as usize);
                while name_len > 0 && !motd.is_char_boundary(name_len) {
                    name_len -= 1;
                }
                let name = &motd.as_bytes()[..name_len];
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
                // MTU probe: the client pads the datagram. BH-lane1:
                // clamp to our ceiling like RakLib/PocketMine — the
                // old unclamped reply could promise an MTU above
                // max_mtu that OCR2 then silently renegotiated down.
                let mtu = ((data.len() + 28).min(u16::MAX as usize) as u16)
                    .clamp(400, self.max_mtu.max(400));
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
                // BH-wave17: as with the ping above, a
                // nonzero tail past the client guid is
                // atomic garbage: no reply and, critically,
                // no session reported for creation — before,
                // a corrupt OCR2 still created one. Zero
                // padding stays tolerated.
                if data[pos + 10..].iter().any(|b| *b != 0) {
                    return None;
                }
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

/// BH-raknet: first-send ordinals `start..end` of one
/// encapsulated batch (see
/// [`Connection::encapsulate_batch_at_with_ordinal_range`]).
/// Resends keep their original ordinal under a fresh 24-bit
/// datagram seq, so a range stays valid across NACK/timeout
/// resends. Unreliable datagrams consume ordinals but are
/// never retained, so a range may contain harmless holes;
/// an empty batch produces an empty range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SendOrdinalRange {
    pub start: u64,
    pub end: u64,
}

impl SendOrdinalRange {
    pub fn is_empty(&self) -> bool {
        self.start >= self.end
    }

    /// Ordinal cutoff for the HeavyGate ACK hold: hold the
    /// next heavy until [`Connection::ack_state_before`]
    /// reports `Acked` for this cutoff. The cutoff (every
    /// datagram first sent up to and including this batch),
    /// not just `start..end`, is what must clear: an earlier
    /// ordered gap holds this batch in the client's order
    /// buffer even after this batch itself is ACKed, and
    /// the gap-fill resend would then release both heavies
    /// back-to-back (docs/HEAVYGATE_ACK.md §3.1).
    pub fn cutoff(&self) -> u64 {
        self.end
    }
}

/// BH-raknet: ACK state of an ordinal range / cutoff, for
/// the HeavyGate ACK hold. Unlike
/// [`Connection::has_unacked_between`] returning `false`,
/// `Acked` cannot be produced by a datagram being dropped
/// (resend give-up, unacked overflow, 24-bit seq collision)
/// or by the peer disconnecting: every such path reports
/// `Unrecoverable`, so the gate fails closed instead of
/// stamping an ACK-clear that never happened. `Acked`
/// means the peer's RakNet layer received the datagram(s);
/// it does not prove the game thread processed the packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrdinalAckState {
    /// Every reliable datagram in scope was ACKed (vacuously
    /// true for an empty range on a live connection).
    Acked,
    /// At least one datagram in scope is still unacked, or
    /// the scope extends past the ordinals first sent so
    /// far (a future cutoff cannot be ACKed yet).
    Pending,
    /// The connection is disconnected (peer `0x15`, channel
    /// loss, or a dropped reliable datagram signalled via
    /// `signal_unrecoverable`); the scope will never be
    /// proven ACKed. Never treat as ACK-clear.
    Unrecoverable,
}

/// Lifecycle notifications drained via [`Connection::drain_events`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionEvent {
    /// `0x13` NewIncomingConnection received (Python: state -> login).
    Connected,
    /// `0x15` DisconnectionNotification received.
    Disconnected,
}

/// BH-raknet: exact transport signals accumulated since the last
/// [`Connection::drain_loss_signals`], for `perf::TransportWindow`
/// (see [`LossSignals::transport_events`]). Aggregated counters,
/// not an event queue: a caller that stops draining cannot grow
/// memory, and datagram/byte counts stay exact for QA even though
/// the perf feed coalesces each kind to one event per drain
/// (perf's once-per-ACK-epoch decrease makes a burst of NACK
/// resends one halving either way; one timeout event floors the
/// window either way).
///
/// # Why this exists: NACK/resend vs the session HeavyGate
/// The server's HeavyGate stamps a heavy batch when its FIRST
/// transmission finishes and spaces the next heavy from that
/// stamp. Resends never pass through the gate and never re-stamp
/// it: immediate NACK resends leave via `take_outgoing`,
/// NACK-expedited and timeout resends via `tick`. Worse, wire
/// spacing is not delivery spacing under loss: every batch is
/// reliable-ordered on channel 0, so one lost split part of
/// heavy A holds A *and* every later batch (heavy B, spawn,
/// chunks) in the client's order buffer; the resend that
/// completes A releases A and B back-to-back in one delivery,
/// however far apart the gate sent them. Delaying the resend
/// cannot fix that (it delays both), so this layer deliberately
/// keeps resends immediate/capped as before. What the signal
/// buys: perf can finally see loss (a resend replaces the
/// unacked entry under a fresh seq, so `unacked_count` never
/// moved on loss and `on_loss`/`on_timeout` had no feed) and
/// shrink the chunk window that creates the loss. For the
/// only spacing guarantee that survives loss — hold heavy B
/// until heavy A is ACKed, not merely sent a stagger ago —
/// aggregate ACKed bytes cannot identify A (and a resend
/// replaces A's datagram seq, so tracking seqs breaks). The
/// primitive is the send-ordinal range: encapsulate A via
/// [`Connection::encapsulate_batch_at_with_ordinal_range`],
/// then hold B until `conn.ack_state_before(range.cutoff())`
/// is [`OrdinalAckState::Acked`] — the cutoff, not just A's
/// own range, because an earlier ordered gap holds A in
/// the client's order buffer past its ACK (resends keep
/// their original ordinal, so the cutoff stays valid across
/// NACK/timeout resends; give-up / overflow / seq-collision
/// drops report `Unrecoverable`, never a false `Acked`).
/// The session HeavyGate wires that in for the previous
/// heavy (server.rs `prev_heavy_cutoff`, polled every loop
/// iteration, stagger also from the observed ACK-clear).
/// Remaining gap, owed in server.rs (outside this file):
/// the PLAYER_SPAWN batch's own cutoff is not recorded, so
/// the first heavy after a spawn (join or dimension
/// change) is spaced from the spawn's first send only — a
/// lost spawn datagram resent late can still release the
/// spawn and that heavy back-to-back. The fix there is to
/// record the spawn batch's `ord_after` the same way and
/// hold the next heavy until `ack_state_before` clears it
/// (plus the stagger from the clear), exactly like
/// `prev_heavy_cutoff`; this layer already provides the
/// primitive and needs no change for it. Do not claim
/// client-observed spawn-to-first-heavy spacing under
/// packet loss until that lands.
///
/// Drain after every `handle_datagram` and every `tick`, before
/// the next outbound/window decision: each such drain then
/// contains a single kind (an ACK datagram only ACKs, a NACK
/// only resends, a tick only resends), so coalescing loses no
/// ordering. Draining rarely still yields exact totals, but
/// perf's per-event ACK credit cap then under-credits growth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LossSignals {
    /// Datagrams newly cleared by a peer ACK while the
    /// connection was live (duplicate or unknown ACK seqs
    /// count nothing). A late ACK after teardown still
    /// drains retained accounting but records nothing here:
    /// it must not mint perf `Acked` credit (window growth /
    /// loss-epoch reset) for a dead session, exactly as it
    /// must not stamp a HeavyGate ACK-clear.
    pub acked_datagrams: u64,
    /// Exact retained bytes those live ACKs cleared
    /// (replaces the caller's `count_drop * mtu` estimate).
    pub acked_bytes: u64,
    /// Datagrams resent because the peer NACKed them, immediate
    /// and tick-expedited (`nack_pending`) alike. The expedited
    /// remainder is NACK loss, not a timeout: classifying it as
    /// timeout would floor perf's window instead of halving it.
    pub nack_resent_datagrams: u64,
    pub nack_resent_bytes: u64,
    /// Datagrams resent because their backoff timer expired
    /// with no NACK. Includes ACK-loss false positives (the
    /// client already has the payload; its msg-index dedup
    /// drops the copy) — indistinguishable here from real loss,
    /// and perf treats it as a stall either way.
    pub timeout_resent_datagrams: u64,
    pub timeout_resent_bytes: u64,
    /// Retained datagrams dropped without a resend: retry
    /// give-up, unacked-overflow eviction, 24-bit seq collision
    /// replacing a still-unacked entry. No perf event maps to
    /// this (every drop path signals `Disconnected`); it is
    /// the QA-visible terminal-loss count.
    pub dropped_datagrams: u64,
    pub dropped_bytes: u64,
}

impl LossSignals {
    pub fn is_empty(&self) -> bool {
        *self == LossSignals::default()
    }

    /// The perf feed: at most one event per kind, in
    /// ACK / NACK / timeout order, `None` for kinds that did
    /// not occur. Feed every `Some` to
    /// `TransportWindow::on_event`. Byte counts saturate to
    /// `usize` (unreachable at drain-per-datagram cadence).
    pub fn transport_events(
        &self,
    ) -> [Option<crate::perf::TransportEvent>; 3] {
        use crate::perf::TransportEvent;
        let bytes = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
        [
            (self.acked_datagrams > 0).then(|| TransportEvent::Acked {
                bytes: bytes(self.acked_bytes),
            }),
            (self.nack_resent_datagrams > 0).then(|| {
                TransportEvent::NackResent {
                    bytes: bytes(self.nack_resent_bytes),
                }
            }),
            (self.timeout_resent_datagrams > 0).then(|| {
                TransportEvent::TimeoutResent {
                    bytes: bytes(self.timeout_resent_bytes),
                }
            }),
        ]
    }
}

/// BH-lane13: one unacked frame-set plus its timeout-retry count
/// (drives `resend_delay_secs` backoff).
struct Unacked {
    sent_at: f64,
    data: Vec<u8>,
    retries: u8,
    /// BH-raknet: monotonic first-send ordinal of this
    /// datagram, preserved across resends. `sent_at` ties for
    /// every split part of a heavy batch and the 24-bit seq
    /// wraps, so neither orders resends oldest-first (the
    /// order that unblocks reliable-ordered delivery soonest
    /// under the per-tick/per-second caps); this does. Also
    /// the HeavyGate ACK-tracking key (see [`LossSignals`]).
    ordinal: u64,
    /// BH-raknet: NACKed but beyond the immediate-resend caps;
    /// resent on the next tick regardless of backoff age.
    nack_pending: bool,
}

/// BH-raknet: ordered-delivery state for one non-zero order
/// channel. Channel 0 (every Bedrock batch) keeps the
/// `expect_order` / `order_buffer` fields on [`Connection`];
/// other channels get an entry here on first use. Before
/// this, the order-channel byte was skipped and every
/// channel shared channel 0's `expect_order`: a peer sending
/// reliable-ordered on channel 1 (legal RakNet — 32 ordered
/// streams) consumed channel 0's order 0, so the real
/// channel-0 order 0 (the login batch) was then dropped as
/// "already delivered" after being ACKed, wedging/desyncing
/// the stream with no resend and no disconnect signal.
#[derive(Default)]
struct OrderChannel {
    expect_order: u32,
    buffer: HashMap<u32, Vec<u8>>,
}

/// BH-raknet: reliable-ordered delivery for one channel,
/// shared by channel 0 and [`OrderChannel`]s so the
/// window/caps cannot drift between them. `order_bytes` /
/// `order_buffered` are the connection-wide budgets: the
/// count cap was per-buffer before, so 255 extra channels
/// would each have held 4096 payloads under only the byte
/// cap. Returns payloads ready to dispatch, in order, plus
/// whether the payload was dropped unbuffered by the
/// window/caps (BH-raknet: the caller then withholds the
/// datagram ACK and un-sees the message index, so the
/// sender's resend can land once the gap fills / budget
/// drains — ACKing the drop wedged `expect_order` at the
/// dropped order forever, with no disconnect signal).
/// Already-delivered and duplicate-buffered payloads are
/// not drops: the original is retained/delivered.
fn ordered_deliver<'a>(
    expect_order: &mut u32,
    buffer: &mut HashMap<u32, Vec<u8>>,
    order_bytes: &mut usize,
    order_buffered: &mut usize,
    order: u32,
    // BH-wave22: borrowed from the datagram when the
    // payload was not split-reassembled. It is only
    // materialised (`into_owned`) if it actually enters
    // the gap buffer below; an immediately-ready,
    // already-delivered, duplicate, or cap-dropped
    // payload is dispatched/dropped with no copy at all.
    // Before, `parse_encapsulated` copied every payload
    // into a fresh `Vec` first, so each inbound batch
    // paid one full allocation+memcpy that
    // `handle_batch` then copied out of again packet by
    // packet.
    payload: Cow<'a, [u8]>,
) -> (Vec<Cow<'a, [u8]>>, bool) {
    // BH-laneQ: serial arithmetic. Plain </> dropped an
    // early order 0 while 0xFF_FFFF was expected (wrap),
    // after ACKing it — permanent ordered-stream wedge.
    if order != *expect_order && !seq_ahead(order, *expect_order) {
        return (Vec::new(), false); // already delivered
    }
    if seq_ahead(order, *expect_order) {
        // BH-lane13: buffer only within a sane window
        // and byte budget, first copy wins. Far-future
        // or duplicate orders used to fill/overwrite
        // the gap buffer, dropping legitimate payloads
        // that had already been ACKed.
        if buffer.contains_key(&order) {
            return (Vec::new(), false); // duplicate, first wins
        }
        let ahead = seq_lag(order, *expect_order);
        if ahead <= MAX_ORDER_AHEAD
            && *order_buffered < 4096
            && *order_bytes + payload.len() <= MAX_ORDER_BUFFER_BYTES
        {
            *order_bytes += payload.len();
            *order_buffered += 1;
            buffer.insert(order, payload.into_owned());
            return (Vec::new(), false);
        }
        return (Vec::new(), true); // cap/window drop: withhold ACK
    }
    *expect_order = (*expect_order + 1) & 0xFF_FFFF;
    let mut ready = vec![payload];
    while let Some(p) = buffer.remove(expect_order) {
        *order_bytes = order_bytes.saturating_sub(p.len());
        *order_buffered = order_buffered.saturating_sub(1);
        ready.push(Cow::Owned(p));
        *expect_order = (*expect_order + 1) & 0xFF_FFFF;
    }
    (ready, false)
}

/// BH-wave9: per-`handle_datagram` dispatch budget (see
/// `MAX_GAME_PACKETS_PER_DATAGRAM` /
/// `MAX_GAME_BYTES_PER_DATAGRAM` /
/// `MAX_CONTROL_REPLIES_PER_DATAGRAM`). One budget is
/// threaded through every payload the datagram releases —
/// encapsulated, split-reassembled, and order-buffered
/// alike — so the caps bind the product, not each batch.
#[derive(Default)]
struct DispatchBudget {
    game_packets: usize,
    game_bytes: usize,
    control_replies: usize,
}

impl DispatchBudget {
    /// Claim one control reply; `false` past the cap (the
    /// caller drops that reply only, see the const docs).
    fn claim_control_reply(&mut self) -> bool {
        if self.control_replies >= MAX_CONTROL_REPLIES_PER_DATAGRAM {
            return false;
        }
        self.control_replies += 1;
        true
    }
}

/// BH-wave15: structural completeness of a whole frame-set,
/// judged without touching any connection state. Mirrors the
/// header walk in `Connection::parse_encapsulated` exactly
/// (reliability-dependent message / sequence / order fields,
/// split header, bit length rounded up to bytes) plus the
/// caller's completeness rules: at least one encapsulated
/// packet must parse (BH-wave14: a bare header / 1-2 zero
/// padding bytes claim no seq), trailing zero padding after
/// a parsed packet is complete, and a nonzero tail past
/// `MAX_ENCAPSULATED_PER_DATAGRAM` is not. The caller runs
/// this before dispatching anything, so a truncated or
/// over-cap frame-set is atomic garbage like a malformed
/// ACK/NACK (BH-wave13) or batch (BH-wave10): before, the
/// encapsulated packets ahead of the truncation were parsed
/// and dispatched first — seen message indices, split
/// buckets, order / sequence baselines, `connected`, and
/// control replies all mutated — and only then was the ACK
/// withheld and the seq NACKed. A spoofed truncated datagram
/// could therefore claim a legitimate message index (the
/// real payload was then dedup-dropped and ACKed, wedging
/// the ordered stream), retain a split part, or fire a
/// `0x13`/`0x15`, while a genuine sender's resend of the
/// whole datagram re-dispatched its unreliable payloads a
/// second time. Now nothing ahead of the truncation is
/// processed; the withheld ACK + queued NACK invite the
/// resend, which is parsed whole exactly once.
fn frame_set_structurally_complete(data: &[u8]) -> bool {
    let mut pos = 4usize; // frame-set id + datagram seq
    let mut parsed = 0usize;
    while pos < data.len() && parsed < MAX_ENCAPSULATED_PER_DATAGRAM {
        let start = pos;
        let flags = data[pos];
        // BH-wave21: the frame flags byte is reliability
        // (top 3 bits) + split (0x10) only; the low nibble
        // is reserved zero. Before, a frame with reserved
        // bits set dispatched, claimed its message / order
        // indices, and was ACKed exactly like a well-formed
        // one — the same corrupt-header hole BH-wave21
        // closes for the datagram header, one level in.
        // Zero padding (flags 0) stays complete below.
        if flags & 0x0F != 0 {
            return false;
        }
        let reliability = flags >> 5;
        let Some(len_bytes) = data.get(pos + 1..pos + 3) else {
            // Truncated length: complete only as the 1-2
            // zero padding bytes after a parsed packet.
            return parsed > 0 && data[start..].iter().all(|b| *b == 0);
        };
        let length =
            (u16::from_be_bytes([len_bytes[0], len_bytes[1]]) as usize + 7) / 8;
        let mut header = 3usize; // flags + length-in-bits
        if matches!(reliability, 2 | 3 | 4 | 6 | 7) {
            header += 3; // message index
        }
        if matches!(reliability, 1 | 4) {
            header += 3; // sequence index
        }
        if matches!(reliability, 1 | 3 | 4 | 7) {
            header += 4; // order index + channel
        }
        if flags & 0x10 != 0 {
            header += 10; // split total / id / index
        }
        let end = pos
            .saturating_add(header)
            .saturating_add(length);
        if end > data.len() {
            return parsed > 0 && data[start..].iter().all(|b| *b == 0);
        }
        pos = end;
        parsed += 1;
    }
    // No packet parsed: bare header / zero-padding-only
    // (BH-wave14). Otherwise complete iff the walk consumed
    // the datagram, or only zero padding sits past the cap.
    parsed > 0 && data[pos..].iter().all(|b| *b == 0)
}

struct SplitBucket {
    total: u32,
    parts: HashMap<u32, Vec<u8>>,
    /// BH-laneQ: cached sum of part lengths. The old code re-summed
    /// every part on every arrival — O(parts^2) on a large split.
    bytes: usize,
    /// BH-laneQ: monotonic seconds of the last part (expiry/evict).
    last_part_at: f64,
    /// BH-raknet: the parts arrived reliable (message index
    /// present), so they were ACKed and the sender will not
    /// resend them. Losing such a bucket (expiry, eviction,
    /// oversize) loses an ACKed payload the ordered stream
    /// can never recover — that signals unrecoverable
    /// instead of wedging silently. Unreliable buckets may
    /// still be evicted/expired freely (loss is their
    /// semantics).
    reliable: bool,
    /// BH-raknet: message indices of the retained parts.
    /// If the reassembled payload is then dropped by the
    /// order-buffer caps, every part's index is un-seen
    /// with the withheld ACK, so the sender's resends
    /// reassemble it instead of dying on message dedup
    /// against a bucket that no longer exists.
    msg_indices: Vec<u32>,
    /// BH-wave6: header of the first retained part. Every
    /// part of one split message carries the same
    /// reliability / order / sequence header (see
    /// `encapsulate_inner`); reassembly is judged by the
    /// completing part's header, so a part arriving with a
    /// different one — e.g. final part reliable-ordered at
    /// a later order, or unreliable — would deliver the
    /// payload at the wrong order (or unordered) and wedge
    /// `expect_order` at the order the earlier parts were
    /// ACKed under. Mismatched parts are dropped unACKed
    /// (see `parse_encapsulated`).
    reliability: u8,
    order_index: Option<u32>,
    order_channel: u8,
    sequence_index: Option<u32>,
    /// BH-wave8: datagram seq of the first retained part,
    /// and whether retained parts span more than one
    /// datagram. Parts in earlier datagrams were ACKed as
    /// those datagrams completed, so a reassembled payload
    /// dropped by the order caps is unrecoverable then;
    /// parts packed into the completing datagram ride its
    /// withheld ACK and can still be resent whole.
    first_datagram_seq: u32,
    multi_datagram: bool,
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
    /// BH-raknet: next first-send ordinal (see `Unacked`).
    send_ordinal: u64,
    send_msg_index: u32,
    send_order_index: u32,
    /// BH-raknet: sequence index for sequenced reliabilities
    /// (1/4). The header writer omitted it, so an outgoing
    /// rel-1/4 frame-set was misaligned by 3 bytes against
    /// this file's own parser (and every real RakNet peer).
    send_sequence_index: u32,
    send_split_id: u16,
    /// datagram seq -> retained frame-set. BH-laneQ: one
    /// allocation retained per unacked datagram (was one per
    /// encapsulated packet); a resend clones it and patches the
    /// 24-bit sequence in place instead of rebuilding the frame-set.
    unacked: BTreeMap<u32, Unacked>,
    /// BH-raknet: sum of retained unacked datagram lengths
    /// (byte bound; exact via retain/take helpers).
    unacked_bytes: usize,
    /// BH-wave20: `(first-send ordinal, datagram seq)` for
    /// every entry in `unacked`, kept exact by the same
    /// retain/take helpers. The HeavyGate ACK hold polls
    /// `ack_state_before` every session-loop iteration, and
    /// `has_unacked_between` / `oldest_unacked_ordinal`
    /// answered it by scanning every retained datagram
    /// (up to `MAX_UNACKED_DATAGRAMS`) per poll — the poll
    /// that is supposed to be free while a heavy waits was
    /// O(unacked) at loop rate. Ordinals are unique among
    /// retained entries (a resend takes the old entry out
    /// before re-retaining under a fresh seq), so this set
    /// answers oldest/range queries in O(log n); overflow
    /// eviction likewise takes its oldest from here instead
    /// of a min-scan per evicted entry.
    unacked_ordinals: BTreeSet<(u64, u32)>,

    // receive state
    recv_seqs: HashSet<u32>,
    recv_max_seq: Option<u32>,
    seen_msg_index: HashSet<u32>,
    seen_msg_max: Option<u32>,
    expect_order: u32,
    order_buffer: HashMap<u32, Vec<u8>>,
    /// BH-raknet: ordered state for order channels 1..32
    /// (see `OrderChannel`); at most 31 entries, created
    /// only by a reliable-ordered payload on that channel.
    /// BH-wave7: channels >= 32 are rejected in
    /// `parse_encapsulated`, never allocated here.
    order_channels: HashMap<u8, OrderChannel>,
    /// BH-lane13: sum of order-buffer payload lengths over
    /// every channel (byte cap).
    order_bytes: usize,
    /// BH-raknet: payloads held in every channel's gap
    /// buffer (connection-wide count cap; see
    /// `ordered_deliver`).
    order_buffered: usize,
    /// BH-raknet: highest sequenced (rel 1/4) sequence index
    /// delivered per order channel. The sequence index was
    /// parsed and discarded, so a stale sequenced payload
    /// arriving after a newer one was dispatched anyway —
    /// sequenced semantics are latest-only. At most 32
    /// entries (BH-wave7 channel bound), created only by a
    /// sequenced payload.
    seen_sequence: HashMap<u8, u32>,
    splits: HashMap<u16, SplitBucket>,
    /// BH-lane13: sum of all split-bucket bytes (global cap).
    splits_bytes: usize,
    ack_queue: Vec<u32>,
    /// BH-lane13: datagram seqs seen missing (gap ahead of the
    /// previous max), NACKed once on the next tick if they have
    /// not arrived by then (reordering within a tick is free).
    nack_queue: HashSet<u32>,
    /// BH-raknet: fixed-window NACK immediate-resend budget.
    nack_window_start: f64,
    nack_window_count: usize,

    events: Vec<ConnectionEvent>,
    /// BH-raknet: pending perf loss/ACK signals (see
    /// [`LossSignals`]); drained by the session layer.
    loss_signals: LossSignals,
    /// BH-raknet: a `Disconnected` event was already queued
    /// (0x15, unacked overflow, or resend give-up); signal once.
    disconnect_event_sent: bool,
    /// BH-wave5: private sticky terminal latch. `disconnected`
    /// is a pub field (legacy API), so a caller clearing it
    /// after teardown must not resurrect the connection or
    /// flip `ack_state_*` back to a HeavyGate `Acked` clear
    /// that never happened; this latch is never cleared.
    terminal: bool,
    /// BH-wave5: `Connected` queued once, however many times
    /// a retransmitted `0x13` arrives before teardown.
    connected_event_sent: bool,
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
            send_ordinal: 0,
            send_msg_index: 0,
            send_order_index: 0,
            send_sequence_index: 0,
            send_split_id: 0,
            unacked: BTreeMap::new(),
            unacked_bytes: 0,
            unacked_ordinals: BTreeSet::new(),
            recv_seqs: HashSet::new(),
            recv_max_seq: None,
            seen_msg_index: HashSet::new(),
            seen_msg_max: None,
            expect_order: 0,
            order_buffer: HashMap::new(),
            order_channels: HashMap::new(),
            order_bytes: 0,
            order_buffered: 0,
            seen_sequence: HashMap::new(),
            splits: HashMap::new(),
            splits_bytes: 0,
            ack_queue: Vec::new(),
            nack_queue: HashSet::new(),
            nack_window_start: f64::NEG_INFINITY,
            nack_window_count: 0,
            events: Vec::new(),
            loss_signals: LossSignals::default(),
            disconnect_event_sent: false,
            terminal: false,
            connected_event_sent: false,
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
        // BH-lane13: no unwrap; a dead receiver marks the
        // connection disconnected instead of silently eating
        // datagrams that stay unacked and resend forever.
        // BH-raknet: via signal_unrecoverable (after the
        // borrow ends), so channel loss queues the same
        // exactly-once Disconnected event as give-up /
        // overflow / peer 0x15 — a bare flag set left
        // drain_events empty and the session never tore down.
        // BH-wave5: terminal is terminal — queued datagrams
        // (resends/pongs from before teardown) are dropped,
        // never flushed onto a freshly attached channel.
        if self.is_terminal() {
            self.pending_outgoing.clear();
            self.note_external_disconnect();
            return;
        }
        let mut channel_lost = false;
        if let Some(tx) = &self.outgoing_tx {
            for d in std::mem::take(&mut self.pending_outgoing) {
                if tx.send(d).is_err() {
                    channel_lost = true;
                    break;
                }
            }
        }
        if channel_lost {
            self.signal_unrecoverable();
        }
    }

    pub fn set_compression(&mut self, on: bool) {
        self.compression = on;
    }

    pub fn compression(&self) -> bool {
        self.compression
    }

    /// BH-raknet: drain lifecycle events.
    ///
    /// # Teardown / Tick drain contract (caller obligation)
    /// Every terminal cause — peer `0x15`, resend give-up
    /// (lost ACKs), unacked overflow, 24-bit seq collision,
    /// outgoing/game channel loss — queues exactly one
    /// [`ConnectionEvent::Disconnected`], and nothing queues
    /// another event after it. Producers are not only
    /// datagrams: give-up fires inside [`Self::tick`],
    /// overflow/collision inside `encapsulate*`, channel
    /// loss inside `deliver`/`emit`/`attach_channels`.
    /// `tick` itself never drains events (it returns
    /// datagrams only), so the caller MUST poll
    /// [`Self::teardown_pending`] / drain here after EVERY
    /// `tick`, every `handle_datagram`, and every outbound
    /// encapsulation — before stamping any HeavyGate
    /// ACK-clear, admitting the next outbound batch, or
    /// feeding perf window decisions for the session. A
    /// datagram-only drain leaves a dead session
    /// half-joined with its heavies held forever, because a
    /// dead client sends no further datagram to trigger it
    /// (docs/HEAVYGATE_SUPERVISOR_REVIEW.md OWED-4); the
    /// Tick branch is the bounded-teardown path. Polling
    /// late is safe but not free: until drained,
    /// `teardown_pending` stays true across further ticks,
    /// ticks retransmit nothing, and no second event
    /// queues — the only cost is a session that should
    /// already have ended. On `Disconnected` the session
    /// ends; held heavies are never released by teardown
    /// (fail closed, player rejoins). BH-wave5: teardown is
    /// enforced here, not just signalled — after it,
    /// `encapsulate*` produces nothing and consumes no
    /// ordinals, frame-sets are dropped unACKed and
    /// undispatched, queued resends/NACKs are discarded
    /// (only the ACK flush for already-received datagrams
    /// still goes out), and clearing the pub `disconnected`
    /// flag cannot resurrect the connection or its
    /// `ack_state_*` verdict.
    pub fn drain_events(&mut self) -> Vec<ConnectionEvent> {
        std::mem::take(&mut self.events)
    }

    /// BH-raknet: true while a queued
    /// [`ConnectionEvent::Disconnected`] has not been
    /// drained yet — i.e. teardown is owed (see the drain
    /// contract on [`Self::drain_events`]: poll after every
    /// `tick` / `handle_datagram` / encapsulation).
    /// `false` does NOT mean live: it is also false after
    /// the event was drained. Distinct from the sticky
    /// `disconnected` flag, which stays true after the
    /// event is drained (and keeps `ack_state_*` at
    /// `Unrecoverable` even if a late ACK then clears the
    /// retained datagrams: terminal is terminal, a
    /// lost-ACK give-up never resurrects into an ACK-clear
    /// for the HeavyGate, and records no perf `Acked`
    /// credit either). Liveness is `!disconnected` /
    /// `ack_state_*`, never this poll alone.
    pub fn teardown_pending(&self) -> bool {
        self.events
            .iter()
            .any(|ev| *ev == ConnectionEvent::Disconnected)
    }

    /// Datagrams queued by `handle_datagram` responses (return-value
    /// mode). `tick` also drains these.
    pub fn take_outgoing(&mut self) -> Vec<Vec<u8>> {
        // BH-wave5: after teardown the queue may still hold
        // resends/pongs generated before the terminal cause;
        // handing them out would retransmit into the dead
        // session behind the `Disconnected` event. Drop them
        // (ACK flushes owed for received datagrams still go
        // out via `tick`, which builds them separately).
        if self.is_terminal() {
            self.pending_outgoing.clear();
            self.note_external_disconnect();
            return Vec::new();
        }
        std::mem::take(&mut self.pending_outgoing)
    }

    pub fn unacked_count(&self) -> usize {
        self.unacked.len()
    }

    /// BH-raknet: exact retained unacked bytes (callers no
    /// longer need to estimate in-flight as count * MTU).
    pub fn unacked_bytes(&self) -> usize {
        self.unacked_bytes
    }

    /// BH-raknet: ordinal the next first-sent datagram will
    /// carry. Snapshot around a heavy batch's
    /// `encapsulate_batch_at` to get its ordinal range for
    /// [`Self::has_unacked_between`] (see [`LossSignals`]).
    pub fn next_send_ordinal(&self) -> u64 {
        self.send_ordinal
    }

    /// BH-raknet: true while any datagram first sent with an
    /// ordinal in `start..end` is still unacked — including
    /// after NACK/timeout resends, which keep the original
    /// ordinal under their fresh seq. False alone does NOT
    /// prove ACK: the range may have cleared by resend
    /// give-up / unacked overflow / seq-collision drop, or
    /// `end` may lie past the ordinals sent so far. The
    /// HeavyGate hold must use [`Self::ack_state_before`],
    /// which separates those cases. Unreliable datagrams in
    /// the range are never retained and never make this true.
    pub fn has_unacked_between(&self, start: u64, end: u64) -> bool {
        // BH-wave20: ordinal-index range probe (see the
        // `unacked_ordinals` field); the inverted-range
        // guard preserves the old scan's empty result
        // (`BTreeSet::range` panics on start > end).
        start < end
            && self
                .unacked_ordinals
                .range((start, 0)..(end, 0))
                .next()
                .is_some()
    }

    /// BH-raknet: how many retained datagrams in
    /// `start..end` are still unacked (QA / gate logging;
    /// [`Self::has_unacked_between`] early-exits and is the
    /// cheaper poll).
    pub fn unacked_between_count(&self, start: u64, end: u64) -> usize {
        // BH-wave20: count only the in-range index entries,
        // not every retained datagram (see above).
        if start >= end {
            return 0;
        }
        self.unacked_ordinals.range((start, 0)..(end, 0)).count()
    }

    /// BH-raknet: first-send ordinal of the oldest retained
    /// unacked datagram, if any — the head of the ordered
    /// stream the peer is still missing. A cutoff is ACKed
    /// only once this is `None` or `>= cutoff` (and the
    /// connection is live; see [`Self::ack_state_before`]).
    pub fn oldest_unacked_ordinal(&self) -> Option<u64> {
        // BH-wave20: index head, not a full scan (see above).
        self.unacked_ordinals.first().map(|(ordinal, _)| *ordinal)
    }

    /// BH-raknet: ACK state of `start..end` (see
    /// [`OrdinalAckState`]). `Unrecoverable` (disconnected)
    /// takes precedence over `Pending`: a dropped datagram
    /// is removed from `unacked`, so without this the range
    /// would read as cleared. An `end` past
    /// [`Self::next_send_ordinal`] is `Pending`, never
    /// `Acked` — those datagrams have not been first sent.
    /// An inverted range (`start > end`, only constructible
    /// by hand via the pub fields) is likewise `Pending`:
    /// it contains no datagrams, so the unacked scan alone
    /// would vacuously read `Acked` and could stamp a
    /// HeavyGate clear for a heavy that was never sent.
    pub fn ack_state_between(
        &self,
        start: u64,
        end: u64,
    ) -> OrdinalAckState {
        if self.is_terminal() {
            OrdinalAckState::Unrecoverable
        } else if start > end
            || end > self.send_ordinal
            || self.has_unacked_between(start, end)
        {
            OrdinalAckState::Pending
        } else {
            OrdinalAckState::Acked
        }
    }

    /// BH-raknet: ACK state of a [`SendOrdinalRange`]'s own
    /// datagrams only. For the HeavyGate hold prefer
    /// [`Self::ack_state_before`] with `range.cutoff()`: an
    /// earlier ordered gap can hold this batch in the
    /// client's order buffer after its own ACKs arrive.
    pub fn ack_state_for_range(
        &self,
        range: SendOrdinalRange,
    ) -> OrdinalAckState {
        self.ack_state_between(range.start, range.end)
    }

    /// BH-raknet: ACK state of everything first sent with
    /// ordinal `< cutoff` — the HeavyGate ACK-hold poll
    /// (docs/HEAVYGATE_ACK.md §4.2). Stamp ACK-clear only on
    /// `Acked`; `Pending` keeps holding, `Unrecoverable`
    /// holds forever (fail closed, no timeout release).
    /// A late ACK after teardown can empty `unacked` but
    /// never flips this back to `Acked`.
    pub fn ack_state_before(&self, cutoff: u64) -> OrdinalAckState {
        self.ack_state_between(0, cutoff)
    }

    /// BH-raknet: take the ACK/loss signals accumulated since
    /// the last drain (see [`LossSignals`] for the HeavyGate
    /// audit and the drain cadence the perf feed assumes).
    /// Session wiring: after each `handle_datagram`/`tick`,
    /// feed `signals.transport_events()` into
    /// `perf::TransportWindow::on_event` — that replaces the
    /// `unacked_count` drop estimate and gives `on_loss` /
    /// `on_timeout` their first real feed. First transmissions
    /// record nothing; only ACK clears, resends, and drops do.
    pub fn drain_loss_signals(&mut self) -> LossSignals {
        std::mem::take(&mut self.loss_signals)
    }

    /// BH-raknet: pending signals without draining (QA/logs).
    pub fn pending_loss_signals(&self) -> LossSignals {
        self.loss_signals
    }

    fn record_acked(&mut self, bytes: usize) {
        self.loss_signals.acked_datagrams =
            self.loss_signals.acked_datagrams.saturating_add(1);
        self.loss_signals.acked_bytes = self
            .loss_signals
            .acked_bytes
            .saturating_add(bytes as u64);
    }

    /// `nack` selects the kind: peer-NACKed (immediate or
    /// tick-expedited) vs backoff-timer expiry. See the field
    /// docs on [`LossSignals`] for why the distinction matters
    /// to perf (halve vs floor).
    fn record_resent(&mut self, nack: bool, bytes: usize) {
        let (count, total) = if nack {
            (
                &mut self.loss_signals.nack_resent_datagrams,
                &mut self.loss_signals.nack_resent_bytes,
            )
        } else {
            (
                &mut self.loss_signals.timeout_resent_datagrams,
                &mut self.loss_signals.timeout_resent_bytes,
            )
        };
        *count = count.saturating_add(1);
        *total = total.saturating_add(bytes as u64);
    }

    fn record_dropped(&mut self, bytes: usize) {
        self.loss_signals.dropped_datagrams =
            self.loss_signals.dropped_datagrams.saturating_add(1);
        self.loss_signals.dropped_bytes = self
            .loss_signals
            .dropped_bytes
            .saturating_add(bytes as u64);
    }

    // -- sending ----------------------------------------------------------

    /// Route finished datagrams: channel if attached (returns empty),
    /// otherwise hand them back to the caller.
    /// BH-raknet: datagrams queued earlier by `emit` (NACK
    /// resends, ACK flushes, pongs) go first. In return-value
    /// mode a caller that encapsulates a heavy batch before
    /// draining `take_outgoing` otherwise put that first send
    /// on the wire ahead of the resend of the previous heavy
    /// it was gated behind — generation order is wire order.
    /// (`tick` already took the queue into its own output, so
    /// this is a no-op there; channel mode emits immediately.)
    fn deliver(&mut self, mut datagrams: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
        // H1: teardown tripped mid-batch (overflow /
        // collision inside `encapsulate_inner`, production
        // already stopped) still reached here, and the
        // queued pre-teardown resends/pongs in
        // `pending_outgoing` were prepended and flushed
        // behind the queued `Disconnected` — the one path
        // that escaped the drop `take_outgoing` / `tick` /
        // `attach_channels` already apply after teardown.
        // Drop the queue; `datagrams` itself (the pinned
        // triggering datagram, or tick's honest ACK flush)
        // is still delivered.
        if self.is_terminal() {
            self.pending_outgoing.clear();
            self.note_external_disconnect();
        } else if !self.pending_outgoing.is_empty() {
            let mut out = std::mem::take(&mut self.pending_outgoing);
            out.append(&mut datagrams);
            datagrams = out;
        }
        let mut channel_lost = false;
        let out = if let Some(tx) = &self.outgoing_tx {
            for d in datagrams {
                if tx.send(d).is_err() {
                    // BH-lane13: writer task gone; stop pretending
                    // datagrams are flowing (see attach_channels).
                    // BH-raknet: signal, don't just set the flag,
                    // so drain_events yields the teardown.
                    channel_lost = true;
                    break;
                }
            }
            Vec::new()
        } else {
            datagrams
        };
        if channel_lost {
            self.signal_unrecoverable();
        }
        out
    }

    /// Queue datagrams produced as a side effect of handling input
    /// (pong / accepted / NACK resend): channel if attached, else the
    /// pending queue drained by `take_outgoing` / `tick`.
    fn emit(&mut self, datagrams: Vec<Vec<u8>>) {
        // BH-wave5: no terminal guard here on purpose: the
        // only emit that can run after the latch sets is a
        // NACK resend batch generated while live, before a
        // later seq in the same NACK gave up — same as tick
        // resends generated before a give-up in that tick.
        // New work after teardown is stopped at the entry
        // points (frame-set/NACK drop, encapsulate, tick,
        // take_outgoing, attach_channels).
        let mut channel_lost = false;
        if let Some(tx) = &self.outgoing_tx {
            for d in datagrams {
                if tx.send(d).is_err() {
                    channel_lost = true;
                    break;
                }
            }
        } else {
            // BH-raknet: bound the queue if the caller stops
            // draining (see MAX_PENDING_OUTGOING).
            let room = MAX_PENDING_OUTGOING
                .saturating_sub(self.pending_outgoing.len());
            self.pending_outgoing
                .extend(datagrams.into_iter().take(room));
        }
        if channel_lost {
            self.signal_unrecoverable();
        }
    }

    /// BH-raknet: signal an unrecoverable connection once:
    /// mark disconnected and queue the event the session task
    /// already tears down on. Used when reliable delivery can
    /// no longer be honoured (unacked overflow / resend
    /// give-up / seq-collision drop / peer `0x15` / channel
    /// loss) instead of silently wedging the ordered stream
    /// — and so `ack_state_*` can never report a dropped
    /// range as ACKed. Idempotent: later terminal causes
    /// queue no second event (see [`Self::drain_events`]).
    fn signal_unrecoverable(&mut self) {
        self.disconnected = true;
        self.terminal = true;
        if !self.disconnect_event_sent {
            self.disconnect_event_sent = true;
            self.events.push(ConnectionEvent::Disconnected);
        }
    }

    /// BH-wave5: terminal check that survives a caller
    /// clearing the pub `disconnected` flag (see `terminal`).
    fn is_terminal(&self) -> bool {
        self.terminal || self.disconnected
    }

    /// BH-wave5: a caller setting the pub `disconnected`
    /// flag directly queued no event, so `teardown_pending`
    /// stayed false forever and the session never tore
    /// down. Convert it to the same exactly-once signal at
    /// the next mutating entry point.
    fn note_external_disconnect(&mut self) {
        if self.disconnected && !self.terminal {
            self.signal_unrecoverable();
        }
    }

    /// BH-wave9: a non-finite `now` (NaN / ±∞) must not
    /// poison connection state. Stored verbatim it wedged
    /// the session with no signal: a NaN `sent_at` /
    /// split `last_part_at` / `nack_window_start` never
    /// expires (`now - NaN > delay` is always false), so
    /// resends, split expiry, and the NACK window all
    /// stopped forever, and an infinite `last_seen` never
    /// idles out. Fall back to the last finite clock the
    /// connection saw; finite values pass through
    /// unchanged, so wire behaviour is untouched.
    fn sane_now(&self, now: f64) -> f64 {
        if now.is_finite() {
            now
        } else {
            self.last_now
        }
    }

    /// BH-raknet: retain an unacked datagram under the count +
    /// byte bounds, keeping `unacked_bytes` exact (including a
    /// 24-bit seq collision replacing a still-unacked entry).
    /// Overflow evicts oldest-sent first (never the entry just
    /// retained) and signals unrecoverable: the peer is not
    /// ACKing, and the evicted datagram's ordered payload can
    /// never be recovered in-stream. A seq collision signals
    /// the same way (see below).
    fn retain_unacked(&mut self, seq: u32, entry: Unacked) {
        self.unacked_bytes += entry.data.len();
        let ordinal = entry.ordinal;
        let mut collided = false;
        if let Some(old) = self.unacked.insert(seq, entry) {
            // BH-wave20: the replaced entry leaves the
            // ordinal index with it (see the field docs).
            self.unacked_ordinals.remove(&(old.ordinal, seq));
            self.unacked_bytes =
                self.unacked_bytes.saturating_sub(old.data.len());
            // 24-bit wrap collision: the replaced datagram can
            // never be resent, so its ordered payload is lost
            // exactly as in overflow eviction. Signal
            // unrecoverable like every other drop path: the
            // old no-signal behaviour let an ordinal range
            // clear without an ACK, which the HeavyGate ACK
            // hold would have read as delivery (~16M datagrams
            // in, but a false clear is a false clear).
            self.record_dropped(old.data.len());
            collided = true;
        }
        self.unacked_ordinals.insert((ordinal, seq));
        let mut overflowed = false;
        while self.unacked.len() > MAX_UNACKED_DATAGRAMS
            || self.unacked_bytes > MAX_UNACKED_BYTES
        {
            // Oldest by first-send ordinal: `sent_at` ties
            // across a whole burst and seq order wraps.
            // BH-wave20: the ordinal index head (skipping
            // the entry just retained) instead of a
            // min-scan of every retained datagram per
            // eviction.
            let oldest = self
                .unacked_ordinals
                .iter()
                .find(|(_, s)| *s != seq)
                .map(|(_, s)| *s);
            match oldest {
                Some(s) => {
                    if let Some(evicted) = self.take_unacked(s) {
                        self.record_dropped(evicted.data.len());
                    }
                    overflowed = true;
                }
                None => break,
            }
        }
        if overflowed || collided {
            self.signal_unrecoverable();
        }
        debug_assert_eq!(self.unacked_ordinals.len(), self.unacked.len());
    }

    /// BH-raknet: remove an unacked datagram (ACK / resend /
    /// eviction), keeping `unacked_bytes` exact.
    fn take_unacked(&mut self, seq: u32) -> Option<Unacked> {
        let entry = self.unacked.remove(&seq)?;
        self.unacked_bytes =
            self.unacked_bytes.saturating_sub(entry.data.len());
        // BH-wave20: index entry leaves with the datagram
        // (ACK / resend / eviction / give-up all pass here).
        self.unacked_ordinals.remove(&(entry.ordinal, seq));
        debug_assert_eq!(self.unacked_ordinals.len(), self.unacked.len());
        Some(entry)
    }

    /// BH-lane13: stamp a frame-set built in place by
    /// `encapsulate_inner` (bytes 1..4 are the seq placeholder)
    /// with the next datagram sequence and retain it for resend.
    fn finish_datagram(&mut self, mut data: Vec<u8>, reliable: bool, now: f64) -> Vec<u8> {
        let seq = self.send_seq;
        self.send_seq = (self.send_seq + 1) & 0xFF_FFFF;
        let ordinal = self.send_ordinal;
        self.send_ordinal = self.send_ordinal.wrapping_add(1);
        data[1..4].copy_from_slice(&seq.to_le_bytes()[..3]);
        if reliable {
            self.retain_unacked(
                seq,
                Unacked {
                    sent_at: now,
                    data: data.clone(),
                    retries: 0,
                    ordinal,
                    nack_pending: false,
                },
            );
        }
        data
    }

    /// BH-laneQ: resend a retained datagram under a fresh sequence
    /// number (patch bytes 1..4, re-register as unacked).
    /// BH-lane13: `retries` carries the backoff count forward.
    /// BH-raknet: `ordinal` (first-send order) also carries
    /// forward, so resend ordering and HeavyGate ACK ranges
    /// survive the seq change.
    fn resend_datagram(
        &mut self,
        mut data: Vec<u8>,
        now: f64,
        retries: u8,
        ordinal: u64,
    ) -> Vec<u8> {
        let seq = self.send_seq;
        self.send_seq = (self.send_seq + 1) & 0xFF_FFFF;
        data[1..4].copy_from_slice(&seq.to_le_bytes()[..3]);
        self.retain_unacked(
            seq,
            Unacked {
                sent_at: now,
                data: data.clone(),
                retries,
                ordinal,
                nack_pending: false,
            },
        );
        data
    }

    /// BH-lane13: remove a split bucket, keeping the global
    /// byte accounting exact on every removal path.
    fn remove_split(&mut self, sid: u16) -> Option<SplitBucket> {
        let bucket = self.splits.remove(&sid)?;
        self.splits_bytes = self.splits_bytes.saturating_sub(bucket.bytes);
        Some(bucket)
    }

    /// Python `Session.encapsulate`: split `payload` if it exceeds the
    /// MTU budget and pack the encapsulated packets into frame-set
    /// datagram(s). Header layout per encapsulated packet: flags byte
    /// (`reliability << 5 | split?0x10`), BE u16 length-in-bits, LE24
    /// message index (reliability 2/3/4/6/7), LE24 sequence index
    /// (reliability 1/4), LE24 order index + order
    /// channel 0 (reliability 1/3/4/7), and for splits BE u32 total,
    /// BE u16 split id, BE u32 index.
    pub fn encapsulate(&mut self, payload: &[u8], reliability: u8) -> Vec<Vec<u8>> {
        // BH-wave5: fail closed after teardown — no datagram,
        // no ordinal/seq/order advance, nothing retained. A
        // heavy encapsulated into a dead session could only
        // be sent behind the `Disconnected` event or read as
        // gate progress; `ack_state_*` stays Unrecoverable.
        if self.is_terminal() {
            self.note_external_disconnect();
            return Vec::new();
        }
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
        // BH-raknet: fail closed on entry too, not only in
        // the pub wrappers: `handle_payload` (pong/accepted)
        // and later batch groups reach here directly, and a
        // terminal connection must produce no datagram and
        // consume no ordinal/seq/order index (see
        // `drain_events`). The datagram that itself trips
        // overflow/collision mid-payload is still produced
        // (pinned behaviour); production stops after it,
        // below, instead of evicting another oldest entry
        // per remaining split part.
        if self.is_terminal() {
            self.note_external_disconnect();
            return Vec::new();
        }
        // BH-lane13: reliability is a 3-bit field; an out-of-range
        // caller value overflowed `reliability << 5` (panic in
        // debug, wrapped flags in release).
        let reliability = reliability & 0x07;
        // BH-lane1: encapsulated length is BE u16 *bits*, so one part
        // can carry at most 8191 bytes. With mtu > ~8230 (config
        // max_mtu / OCR2 clamp allow it) part.len()*8 wrapped the u16
        // and corrupted the frame-set. Cap the datagram budget.
        // BH-laneQ: lower clamp 64 -> 32. With a small negotiated
        // MTU (e.g. 80) the old floor produced 68-byte datagrams,
        // above mtu-28 (IP/UDP) and IP-fragmented on the path;
        // 32 still leaves a >=1-byte split chunk for rel-3
        // (32 - header 10 - split header 10 = 12).
        let budget = (self.mtu as usize).saturating_sub(40).clamp(32, 8191);
        let has_msg_index = matches!(reliability, 2 | 3 | 4 | 6 | 7);
        // BH-raknet: sequenced reliabilities (1/4) carry a
        // sequence index between the message index and the
        // order index — the layout `parse_encapsulated`
        // already expects. Omitting it misaligned every
        // outgoing rel-1/4 header by 3 bytes.
        let has_sequence = matches!(reliability, 1 | 4);
        let has_order = matches!(reliability, 1 | 3 | 4 | 7);
        let header_len = 1
            + 2
            + if has_msg_index { 3 } else { 0 }
            + if has_sequence { 3 } else { 0 }
            + if has_order { 4 } else { 0 };

        // BH-wave24: split plan only — (total, split_id,
        // chunk_size) — with each part sliced by index in
        // the loop below. Before, every call collected the
        // parts into a fresh `Vec` first (a heap allocation
        // even for the single-part common case, one entry
        // per split part otherwise) only to iterate it
        // once; the slices, split headers, and packing
        // order are unchanged.
        let split_plan: Option<(u32, u16, usize)> =
            if payload.len() + header_len <= budget {
                None
            } else {
                let chunk_size = (budget - header_len - 10).max(1);
                self.send_split_id = self.send_split_id.wrapping_add(1);
                let sid = self.send_split_id;
                let total = payload.len().div_ceil(chunk_size) as u32;
                Some((total, sid, chunk_size))
            };
        let part_count = split_plan.map_or(1, |(total, _, _)| total as usize);

        let order_index = self.send_order_index;
        // BH-wave8: only ordered reliabilities (3/7) consume
        // an order index. Sequenced reliabilities (1/4) carry
        // the *current* order index without advancing it:
        // the receiver never advances `expect_order` for a
        // sequenced payload, so incrementing here left a
        // hole no payload would ever fill and the next
        // reliable-ordered payload buffered behind it
        // forever (ACKed, so never resent) — a mixed
        // rel-1/4 + rel-3 stream wedged in this file's own
        // pair. A lost unreliable-sequenced payload must
        // not block the ordered stream either.
        if matches!(reliability, 3 | 7) {
            self.send_order_index = (self.send_order_index + 1) & 0xFF_FFFF;
        }
        // One sequence index per payload, shared by its split
        // parts (like the order index), so reassembly is
        // judged once against the receiver's latest.
        let sequence_index = self.send_sequence_index;
        if has_sequence {
            self.send_sequence_index =
                (self.send_sequence_index + 1) & 0xFF_FFFF;
        }
        let reliable = has_msg_index;

        // BH-lane13: build each frame-set in place. The old path
        // allocated one Vec per encapsulated part, copied it into
        // the datagram, then cloned the datagram for `unacked` —
        // three copies of every chunk byte on the hot path. Now:
        // header+part written straight into the datagram buffer
        // (seq placeholder at 1..4), one retained clone remains.
        // BH-wave30: size both buffers from the split plan
        // instead of growing into them. `datagrams` holds
        // exactly one entry per split part (each part fills
        // the budget, so the next part always flushes it;
        // a terminal early return only over-reserves), yet
        // it grew 1-2-4-... reallocating and copying the
        // `Vec<u8>` handles on every heavy split. The first
        // datagram buffer reserved the full `budget + 4`
        // even for a single small payload (connected pong /
        // accepted / small batch: a ~1.5 KiB allocation for
        // a few dozen bytes, at ping rate); a single part
        // now reserves its exact datagram length, and a
        // split still caps at `budget + 4` (the split
        // condition makes the exact sum exceed it).
        let mut datagrams = Vec::with_capacity(part_count);
        let mut data: Vec<u8> = Vec::with_capacity(
            (4 + header_len + payload.len()).min(budget + 4),
        );
        data.extend_from_slice(&[0x80, 0, 0, 0]);
        let mut pending_size = 0usize; // encapsulated bytes in `data`
        for part_index in 0..part_count {
            // BH-wave24: the same slice `chunks(chunk_size)`
            // yielded for this index (last part short).
            let (part, split) = match split_plan {
                Some((total, sid, chunk_size)) => {
                    let start = part_index * chunk_size;
                    let end = (start + chunk_size).min(payload.len());
                    (
                        &payload[start..end],
                        Some((total, sid, part_index as u32)),
                    )
                }
                None => (payload, None),
            };
            let enc_len = header_len + if split.is_some() { 10 } else { 0 } + part.len();
            if pending_size > 0 && pending_size + enc_len > budget {
                // BH-wave30: the replacement buffer likewise
                // reserves only what the remaining parts can
                // fill — the last split part is usually
                // short, and it previously still allocated
                // the full `budget + 4`. Upper bound: frame
                // header + per-part headers + remaining
                // payload, capped at one full datagram.
                let parts_left = part_count - part_index;
                let payload_left = match split_plan {
                    Some((_, _, chunk_size)) => {
                        payload.len() - part_index * chunk_size
                    }
                    None => payload.len(),
                };
                let cap = 4usize
                    .saturating_add(
                        parts_left.saturating_mul(header_len + 10),
                    )
                    .saturating_add(payload_left)
                    .min(budget + 4);
                let full =
                    std::mem::replace(&mut data, Vec::with_capacity(cap));
                data.extend_from_slice(&[0x80, 0, 0, 0]);
                datagrams.push(self.finish_datagram(full, reliable, now));
                pending_size = 0;
                // BH-raknet: retaining that datagram may have
                // tripped unacked overflow / seq collision
                // (terminal, teardown queued). Stop here —
                // tick and the NACK path already break on
                // terminal, but encapsulation kept producing
                // every remaining split part, each evicting
                // another oldest unacked entry and joining a
                // wire burst into the dead session behind the
                // `Disconnected` event. Parts not produced
                // consume no ordinal, so the range/cutoff
                // stays honest and `ack_state_*` reports
                // `Unrecoverable`, never a false clear.
                if self.is_terminal() {
                    return datagrams;
                }
            }
            let flags = (reliability << 5) | if split.is_some() { 0x10 } else { 0 };
            data.push(flags);
            data.extend_from_slice(&((part.len() * 8) as u16).to_be_bytes());
            if has_msg_index {
                data.extend_from_slice(&self.send_msg_index.to_le_bytes()[..3]);
                self.send_msg_index = (self.send_msg_index + 1) & 0xFF_FFFF;
            }
            if has_sequence {
                data.extend_from_slice(&sequence_index.to_le_bytes()[..3]);
            }
            if has_order {
                data.extend_from_slice(&order_index.to_le_bytes()[..3]);
                data.push(0); // order channel
            }
            if let Some((total, sid, idx)) = split {
                data.extend_from_slice(&total.to_be_bytes());
                data.extend_from_slice(&sid.to_be_bytes());
                data.extend_from_slice(&idx.to_be_bytes());
            }
            data.extend_from_slice(part);
            pending_size += enc_len;
        }
        if pending_size > 0 {
            datagrams.push(self.finish_datagram(data, reliable, now));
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
        // BH-wave5: see `encapsulate` — terminal batches
        // produce no datagrams and consume no ordinals, so
        // the ordinal range is empty and its cutoff still
        // reports Unrecoverable, never a vacuous Acked.
        if self.is_terminal() {
            self.note_external_disconnect();
            return Vec::new();
        }
        let now = self.sane_now(now);
        self.last_now = now;
        let mut datagrams = Vec::new();
        // BH-wave25: a group is an index range into
        // `packets`, not a collected `Vec<&[u8]>`. Before,
        // every batch call heap-allocated that vec (growing
        // it packet by packet) only to hand the group
        // builder references it could slice itself, and
        // the builder then re-walked the group recomputing
        // the exact framed size already summed here. The
        // range + `group_size` carry both facts; grouping
        // boundaries and wire bytes are unchanged.
        let mut group_start = 0usize;
        let mut group_size = 0usize;
        for (i, p) in packets.iter().enumerate() {
            let p = p.as_ref();
            // BH-lane13: exact framing size (was flat +5/packet,
            // flushing groups early and paying extra deflate runs
            // and frame-sets per chunk burst).
            let size = p.len() + varuint_len(p.len() as u64);
            if i > group_start && group_size + size > MAX_BATCH_GROUP {
                self.encapsulate_batch_group(
                    &packets[group_start..i],
                    group_size,
                    now,
                    &mut datagrams,
                );
                group_start = i;
                group_size = 0;
                // BH-raknet: that group may have tripped
                // overflow/collision terminal mid-split (see
                // `encapsulate_inner`); later groups of this
                // same batch must not be encapsulated behind
                // the queued `Disconnected` — each would
                // evict another oldest unacked entry. The
                // triggering datagram is still delivered
                // (pre-terminal work, as in tick/NACK).
                if self.is_terminal() {
                    return self.deliver(datagrams);
                }
            }
            group_size += size;
        }
        if group_start < packets.len() {
            self.encapsulate_batch_group(
                &packets[group_start..],
                group_size,
                now,
                &mut datagrams,
            );
        }
        self.deliver(datagrams)
    }

    /// [`Self::encapsulate_batch_at`] for shared packets:
    /// a one-packet batch at/over the compression
    /// threshold (the cached-LevelChunk shape) reuses the
    /// process-wide compressed payload for that packet
    /// allocation instead of deflating again per player.
    /// Wire bytes are identical to the uncached path.
    pub fn encapsulate_shared_batch_at(
        &mut self,
        packets: &[Arc<[u8]>],
        now: f64,
    ) -> Vec<Vec<u8>> {
        if self.compression
            && packets.len() == 1
            && packets[0].len() >= COMPRESSION_THRESHOLD
            && !self.is_terminal()
        {
            if let Some(payload) =
                compressed_single_payload(&packets[0])
            {
                let now = self.sane_now(now);
                self.last_now = now;
                let datagrams = self.encapsulate_inner(
                    &payload, RELIABLE_ORDERED, now);
                return self.deliver(datagrams);
            }
        }
        self.encapsulate_batch_at(packets, now)
    }

    /// BH-raknet: [`Self::encapsulate_batch_at`] plus the
    /// batch's [`SendOrdinalRange`], bracketed here so the
    /// caller cannot snapshot on the wrong side of
    /// encapsulation. This is the HeavyGate send path: keep
    /// `range.cutoff()` and hold the next heavy until
    /// [`Self::ack_state_before`] reports `Acked` for it.
    /// Datagrams queued earlier by `emit` (resends/ACKs) may
    /// be prepended to the returned vec by `deliver`; they
    /// carry older ordinals and are covered by the cutoff,
    /// not by `range` itself. In channel mode the returned
    /// vec is empty but the range is still exact.
    pub fn encapsulate_batch_at_with_ordinal_range<P: AsRef<[u8]>>(
        &mut self,
        packets: &[P],
        now: f64,
    ) -> (Vec<Vec<u8>>, SendOrdinalRange) {
        let start = self.next_send_ordinal();
        let datagrams = self.encapsulate_batch_at(packets, now);
        let end = self.next_send_ordinal();
        (datagrams, SendOrdinalRange { start, end })
    }

    /// One <=32KB batch group -> frame-set datagram(s).
    /// `body_len` is the group's exact framed size, summed
    /// by the caller while grouping (BH-wave25: not
    /// recomputed here).
    fn encapsulate_batch_group<P: AsRef<[u8]>>(
        &mut self,
        group: &[P],
        body_len: usize,
        now: f64,
        out: &mut Vec<Vec<u8>>,
    ) {
        // BH-lane13: frame packets straight into the payload
        // buffer. The old path built `body`, then copied it into
        // `payload` (plus the encapsulate copies): stored and
        // uncompressed batches — the common case — now copy each
        // packet once here. Compression type byte is a placeholder
        // patched after the deflate decision.
        let mut w = Writer::with_capacity(body_len + 2);
        w.u8(ID_BATCH);
        if self.compression {
            w.u8(0xFF); // stored unless deflate wins below
        }
        for p in group {
            w.framed(p.as_ref());
        }
        let mut payload = w.finish();
        // BH-laneQ: deflate once, and only send it when it
        // actually shrinks the body. Incompressible batches
        // (already packed chunk palettes) used to go out
        // *larger* than stored, paying level-7 CPU for extra
        // bytes and extra split datagrams; stored (0xFF) then.
        if self.compression && body_len >= COMPRESSION_THRESHOLD {
            if let Some(comp) = deflate_smaller(&payload[2..]) {
                let mut v = Vec::with_capacity(comp.len() + 2);
                v.push(ID_BATCH);
                v.push(0); // zlib/deflate
                v.extend_from_slice(&comp);
                payload = v;
            }
        }
        out.extend(self.encapsulate_inner(&payload, RELIABLE_ORDERED, now));
    }

    /// Flush queued ACKs as `0xC0` datagram(s), each within the
    /// negotiated MTU (BH-laneQ: was one datagram of unbounded
    /// size). Explicit drain: always returns the datagrams even
    /// in channel mode (`tick` is the channel-aware path).
    pub fn flush_acks(&mut self) -> Vec<Vec<u8>> {
        if self.ack_queue.is_empty() {
            return Vec::new();
        }
        let mut seqs = std::mem::take(&mut self.ack_queue);
        let max_len = (self.mtu as usize).saturating_sub(28).max(64);
        let datagrams = build_ack_datagrams(&seqs, max_len);
        // BH-wave32: reclaim the seq buffer instead of
        // dropping it with `seqs`. `mem::take` left
        // `ack_queue` at capacity 0, so the queue regrew
        // through every doubling (4-8-16-32-64) on every
        // flush cycle — per tick, and per `ACK_FLUSH_AT`
        // burst under inbound load — reallocating and
        // copying the seqs each time for a buffer whose
        // size is already known. The queue is flushed at
        // `ACK_FLUSH_AT`, so the retained capacity stays
        // bounded by that burst (<= 64 seqs); wire bytes
        // are unchanged.
        seqs.clear();
        self.ack_queue = seqs;
        datagrams
    }

    /// BH-lane13: flush queued gap NACKs as `0xA0` datagram(s).
    /// Drained on flush: a missing seq is NACKed once, because
    /// the sender's resend carries a fresh datagram seq — the
    /// hole in seq space never fills, so re-NACKing every tick
    /// would spam forever. Timeout resend is the fallback if
    /// this NACK itself is lost.
    pub fn flush_nacks(&mut self) -> Vec<Vec<u8>> {
        // BH-wave5: a NACK after teardown invites resends
        // into a dead session; drop the queue instead.
        // (Queued ACKs are different: they honestly report
        // datagrams already received, so `flush_acks` and
        // the terminal `tick` still emit them.)
        if self.is_terminal() {
            self.nack_queue.clear();
            self.note_external_disconnect();
            return Vec::new();
        }
        if self.nack_queue.is_empty() {
            return Vec::new();
        }
        let seqs: Vec<u32> = self.nack_queue.drain().collect();
        let max_len = (self.mtu as usize).saturating_sub(28).max(64);
        build_nack_datagrams(&seqs, max_len)
    }

    /// Python `Session.tick`: flush ACKs/NACKs, then resend
    /// NACK-expedited and backoff-expired unacked frame-sets
    /// (capped per tick, giving up after `MAX_RESEND_RETRIES`)
    /// under fresh sequence numbers. Also
    /// drains responses queued by `handle_datagram`. Returns the
    /// datagrams to send (empty in channel mode). Call frequently
    /// (Python: every server tick) so ACKs go out promptly.
    /// BH-raknet: resend give-up inside this call queues the
    /// exactly-once `Disconnected`; `tick` does not drain it.
    /// The Tick branch MUST check
    /// [`Self::teardown_pending`] / [`Self::drain_events`]
    /// (and [`Self::drain_loss_signals`]) after every tick,
    /// before the next outbound/window decision — see the
    /// contract on [`Self::drain_events`].
    pub fn tick(&mut self, now: f64) -> Vec<Vec<u8>> {
        let now = self.sane_now(now);
        self.last_now = now;
        // BH-raknet: teardown is terminal for resends. Once
        // disconnected (lost-ACK give-up, overflow, peer
        // 0x15, channel loss) tick retransmits nothing into
        // the dead session while the caller drains the
        // Disconnected event; retained entries stay for
        // exact accounting / late-ACK drain, and
        // ack_state_* stays Unrecoverable regardless.
        // BH-wave5: that now includes datagrams queued
        // *before* teardown (pending resends/pongs were
        // still returned here, contradicting the above) and
        // queued gap NACKs (they invite resends into the
        // dead session). Only the ACK flush still goes out:
        // it honestly reports datagrams already received.
        if self.is_terminal() {
            self.pending_outgoing.clear();
            self.nack_queue.clear();
            self.note_external_disconnect();
            let acks = self.flush_acks();
            return self.deliver(acks);
        }
        // BH-raknet: expire idle split buckets here, not only
        // under table pressure / same-id reuse. An expired
        // reliable bucket is unrecoverable: its parts were
        // ACKed, so the sender never resends them, and a
        // late part would reset the bucket and lose them —
        // the ordered stream wedges behind that order with
        // no signal. Signal teardown instead (rejoin beats
        // a silent wedge, as with unacked overflow).
        // Expired unreliable buckets just free their budget.
        let expired_splits: Vec<(u16, bool)> = self
            .splits
            .iter()
            .filter(|(_, b)| now - b.last_part_at > SPLIT_TIMEOUT_SECS)
            .map(|(sid, b)| (*sid, b.reliable))
            .collect();
        if !expired_splits.is_empty() {
            let reliable_lost =
                expired_splits.iter().any(|(_, reliable)| *reliable);
            for (sid, _) in expired_splits {
                self.remove_split(sid);
            }
            if reliable_lost {
                self.signal_unrecoverable();
                self.pending_outgoing.clear();
                self.nack_queue.clear();
                let acks = self.flush_acks();
                return self.deliver(acks);
            }
        }
        let mut out = std::mem::take(&mut self.pending_outgoing);
        out.extend(self.flush_acks());
        // BH-lane13: gap NACKs go out with the ACK flush, so a
        // lost chunk datagram is resent within a tick instead of
        // waiting out the 2s timeout (the chunk-stall shape).
        out.extend(self.flush_nacks());
        // BH-laneQ: oldest-first, capped per tick (see
        // MAX_RESEND_PER_TICK); the rest remain expired and go
        // out on the next tick instead of one giant burst.
        // BH-lane13: per-datagram exponential backoff
        // (`resend_delay_secs`) instead of fixed 2s forever.
        // BH-raknet: NACK-expedited entries go first (known
        // loss; a timeout may be an ACK-loss false positive),
        // oldest first-send ordinal within each class; both
        // share the per-tick cap so neither path can burst
        // past it. Ordinal, not `sent_at`/seq: a heavy
        // batch's split parts share one timestamp and seq
        // order wraps, and under the cap the datagram that
        // must go first is the earliest-order one blocking
        // reliable-ordered delivery of everything behind it.
        let mut expired: Vec<(bool, u64, u32)> = self
            .unacked
            .iter()
            .filter(|(_, u)| {
                u.nack_pending
                    || now - u.sent_at > resend_delay_secs(u.retries)
            })
            .map(|(seq, u)| (u.nack_pending, u.ordinal, *seq))
            .collect();
        // BH-wave28: only the first `MAX_RESEND_PER_TICK`
        // expired entries can resend this tick, so partition
        // those out in linear time and sort just them.
        // Before, the whole expired set (up to
        // `MAX_UNACKED_DATAGRAMS` after an ACK-loss burst)
        // was fully sorted on every tick of the recovery,
        // re-sorting thousands of entries that the cap then
        // discarded until the next tick. The comparator is
        // a total order (ordinal unique among retained
        // entries; seq breaks any tie exactly as the old
        // stable sort over BTreeMap seq order did), so the
        // partitioned prefix is the same set, and sorting
        // it yields the same resend order, as before.
        let resend_order = |a: &(bool, u64, u32), b: &(bool, u64, u32)| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        };
        if expired.len() > MAX_RESEND_PER_TICK {
            expired.select_nth_unstable_by(
                MAX_RESEND_PER_TICK - 1,
                resend_order,
            );
            expired.truncate(MAX_RESEND_PER_TICK);
        }
        expired.sort_unstable_by(resend_order);
        for (nack_pending, _, seq) in expired {
            if let Some(u) = self.take_unacked(seq) {
                if u.retries >= MAX_RESEND_RETRIES {
                    // BH-raknet: backoff exhausted; drop and
                    // signal instead of resending forever.
                    // Stop the tick here: teardown is terminal
                    // (see above), the remaining expired
                    // entries are not resent behind it.
                    self.record_dropped(u.data.len());
                    self.signal_unrecoverable();
                    break;
                }
                let retries = u.retries.saturating_add(1);
                // BH-raknet: NACK-expedited entries are NACK
                // loss even though they resend from tick (see
                // LossSignals); only pure timer expiry is a
                // timeout signal for perf.
                self.record_resent(nack_pending, u.data.len());
                out.push(self.resend_datagram(u.data, now, retries, u.ordinal));
                if self.is_terminal() {
                    // Retaining the resend overflowed /
                    // collided: same terminal stop.
                    break;
                }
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
        let mut game = Vec::new();
        let Some(&first) = data.first() else {
            return game;
        };
        // BH-lane13: the RakNet valid bit (0x80) is mandatory.
        // Without it, a stray offline datagram (0x00..) was parsed
        // as a frame-set and its payload dispatched, a bare 0x40
        // cleared unacked state as an "ACK", and any garbage
        // refreshed `last_seen`, keeping a dead session alive.
        // ACK+NACK bits together are likewise malformed.
        // BH-wave21: the reserved header bits are atomic
        // garbage too. ACK / NACK datagrams are exactly
        // `0xC0` / `0xA0` — the congestion-hint bits
        // (packet-pair / continuous-send / needs-B-and-AS,
        // 0x1C) belong to frame-set datagrams only, and the
        // low two bits are padding everywhere. Before, any
        // `0xC1..=0xDC` header cleared unacked entries and
        // stamped a HeavyGate `Acked` clear + perf credit,
        // and any `0xA1..=0xBC` header resent and refreshed
        // `last_seen`: a single flipped bit turned a
        // frame-set header (`0x84`) into an "ACK" (`0xC4`)
        // whose seq bytes then parsed as records. A
        // frame-set header with padding bits set (`0x83`)
        // likewise dispatched and claimed its seq / message
        // / order indices. Garbage mutates no state
        // (BH-wave6/11/13); the sender's next well-formed
        // datagram (hints on a frame-set included) recovers.
        if first & 0x80 == 0
            || (first & 0x60) == 0x60
            || ((first & 0x60) != 0 && first != 0xC0 && first != 0xA0)
            || ((first & 0x60) == 0 && first & 0x03 != 0)
        {
            return game;
        }
        // BH-wave5: a truncated ACK/NACK (no record count)
        // or frame-set (no datagram seq) is garbage; it must
        // not refresh `last_seen` and keep a dead session
        // alive past the caller's idle timeout.
        if (first & 0x60) != 0 && data.len() < 3 {
            return game;
        }
        if (first & 0x60) == 0 && data.len() < 4 {
            return game;
        }
        let now = self.sane_now(now);
        self.last_now = now;
        if first & 0x40 != 0 {
            // ACK. Only a seq that actually clears a retained
            // datagram records a signal: duplicate/unknown ACK
            // seqs must not inflate perf's window credit.
            // BH-raknet: a late ACK after teardown still
            // drains retained accounting, but disconnected is
            // sticky, so ack_state_* stays Unrecoverable —
            // it can never stamp a HeavyGate ACK-clear. It
            // also records no LossSignals Acked credit:
            // feeding perf an Acked event for a dead session
            // would grow its window and reset its loss epoch
            // (cosmetic once teardown drains, wrong if any
            // branch reads the window first). Safe to skip:
            // `disconnected` is terminal, so no live ACK
            // credit can be lost by this guard.
            // BH-wave6: refresh `last_seen` only on a
            // structurally valid ACK: at least one record,
            // or a well-formed empty ACK (count 0, pinned
            // liveness in BH-wave5). A garbage-records
            // datagram (count > 0, nothing parseable)
            // refreshed it before, keeping a dead session
            // alive past the caller's idle timeout — the
            // same hole BH-wave5 closed for truncated
            // headers.
            // BH-wave13: a malformed ACK (declared records
            // truncated / invalid type) is atomic garbage:
            // its parseable prefix clears nothing, records
            // no Acked credit, and refreshes nothing — a
            // corrupt datagram must not stamp the HeavyGate
            // ACK-clear (see `parse_ack_records_inner`).
            let (seqs, complete) = parse_ack_records_inner(&data[1..]);
            if !complete {
                self.note_external_disconnect();
                return game;
            }
            // BH-wave17: count 0 is well-formed-empty
            // however much zero padding follows (`complete`
            // above already judged any nonzero tail
            // malformed); requiring exactly 3 bytes made a
            // padded empty ACK/NACK the one zero-padded
            // datagram in this file that did not refresh
            // `last_seen`, unlike a padded non-empty one.
            let well_formed_empty = data[1] == 0 && data[2] == 0;
            if !self.is_terminal() && (!seqs.is_empty() || well_formed_empty)
            {
                self.last_seen = now;
            }
            for seq in seqs {
                if let Some(u) = self.take_unacked(seq) {
                    if !self.is_terminal() {
                        self.record_acked(u.data.len());
                    }
                }
            }
            self.note_external_disconnect();
            return game;
        }
        if first & 0x20 != 0 {
            // NACK: resend immediately under a new sequence number.
            // BH-lane13: capped like timeout resends — one NACK
            // naming hundreds of seqs otherwise re-floods the
            // client in a single burst, recreating the loss.
            // BH-raknet: also capped per second across NACK
            // datagrams (spam / spoofed-source amplification);
            // seqs beyond either cap are expedited to the next
            // ticks (nack_pending) instead of waiting out the
            // backoff delay, which could be 32s.
            // BH-wave5: after teardown a NACK resends nothing
            // and refreshes nothing (see frame-set drop).
            if self.is_terminal() {
                self.note_external_disconnect();
                return game;
            }
            // BH-wave13: as with ACK, a malformed NACK is
            // atomic garbage — its parseable prefix resends
            // nothing, refreshes nothing, and does not even
            // reset the per-second resend window (the next
            // well-formed NACK resets it by elapsed time,
            // so no budget is lost).
            let (seqs, complete) = parse_ack_records_inner(&data[1..]);
            if !complete {
                return game;
            }
            if now - self.nack_window_start >= NACK_RESEND_WINDOW_SECS {
                self.nack_window_start = now;
                self.nack_window_count = 0;
            }
            // BH-raknet: resend oldest-first, not in peer
            // record order. Records may arrive reversed or
            // shuffled (ranges + singles); under the caps
            // below, record order could spend the whole
            // immediate budget on later-order datagrams and
            // defer the earliest one — the one blocking
            // ordered delivery of the heavies behind it — to
            // a later tick. Unknown/duplicate seqs consume
            // no budget, as before.
            // BH-wave6: as with ACK, a garbage-records NACK
            // must not refresh `last_seen`; a well-formed
            // empty one still counts as liveness.
            // BH-wave17: count 0 is well-formed-empty
            // however much zero padding follows (`complete`
            // above already judged any nonzero tail
            // malformed); requiring exactly 3 bytes made a
            // padded empty ACK/NACK the one zero-padded
            // datagram in this file that did not refresh
            // `last_seen`, unlike a padded non-empty one.
            let well_formed_empty = data[1] == 0 && data[2] == 0;
            if !seqs.is_empty() || well_formed_empty {
                self.last_seen = now;
            }
            // BH-raknet2: resolve each ordinal once.
            // `sort_by_key` re-ran the `unacked` BTreeMap
            // lookup on every comparison (O(n log^2 n)
            // for one NACK datagram); keying the
            // pairs first is one lookup per seq.
            // BH-wave26: that keyed sort is the only sort.
            // Before, `seqs` was sorted + deduped first and
            // the keyed pairs then sorted again and
            // collected back into a second seq vec — two
            // sorts and an extra allocation per NACK
            // datagram, work the per-second resend cap
            // below does not bound (one datagram expands
            // to up to 65536 seqs, repeatable at line
            // rate). A duplicate seq keys to the identical
            // tuple either way, so duplicates land
            // adjacent in the keyed sort and one `dedup`
            // there yields exactly the set and order the
            // two-sort path produced; the loop iterates
            // the pairs directly.
            // BH-wave31: unknown seqs are dropped before
            // the sort, not keyed `u64::MAX` into it. A
            // stale/spoofed NACK naming only seqs already
            // ACKed or resent under fresh seqs (one range
            // record expands to 4097, one datagram to
            // 65536) still paid a full sort of tuples the
            // loop below then discarded one by one:
            // unknown seqs resend nothing, consume no
            // immediate/window budget, and set no
            // `nack_pending`, so filtering them here is
            // observably identical and bounds the sorted
            // set by the retained datagrams (plus any
            // duplicates of them). The initial capacity
            // is bounded the same way instead of growing
            // from empty through every doubling, and a
            // NACK arriving with nothing retained (every
            // datagram already ACKed) skips the lookups
            // entirely.
            let mut keyed: Vec<(u64, u32)> =
                Vec::with_capacity(seqs.len().min(self.unacked.len()));
            if !self.unacked.is_empty() {
                for seq in seqs {
                    if let Some(u) = self.unacked.get(&seq) {
                        keyed.push((u.ordinal, seq));
                    }
                }
            }
            keyed.sort_unstable();
            keyed.dedup();
            let mut resends = Vec::new();
            for (_, seq) in keyed {
                // BH-raknet: teardown is terminal for resends
                // (see tick): a NACK arriving after give-up /
                // overflow / 0x15, or naming a give-up entry
                // mid-list, resends nothing further.
                if self.is_terminal() {
                    break;
                }
                let immediate = resends.len() < MAX_RESEND_PER_TICK
                    && self.nack_window_count < MAX_NACK_RESENDS_PER_SEC;
                if !immediate {
                    if let Some(u) = self.unacked.get_mut(&seq) {
                        u.nack_pending = true;
                    }
                    continue;
                }
                if let Some(u) = self.take_unacked(seq) {
                    if u.retries >= MAX_RESEND_RETRIES {
                        self.record_dropped(u.data.len());
                        self.signal_unrecoverable();
                        break;
                    }
                    self.nack_window_count += 1;
                    let retries = u.retries.saturating_add(1);
                    self.record_resent(true, u.data.len());
                    resends.push(self.resend_datagram(u.data, now, retries, u.ordinal));
                }
            }
            self.emit(resends);
            return game;
        }
        // Frame set.
        // BH-wave5: after teardown, frame-sets are dropped
        // whole: no game dispatch (a late batch must not
        // re-enter login/gameplay behind the Disconnected
        // event), no pong/accepted, no `last_seen` refresh,
        // and no ACK — we do not claim receipt of a payload
        // we discard. The peer's resends die with the
        // session; rejoin is the recovery path.
        if self.is_terminal() {
            self.note_external_disconnect();
            return game;
        }
        // BH-wave6: `last_seen` refreshes below, only once
        // the frame-set proves structurally complete (or is
        // a duplicate of one already received). Refreshing
        // on arrival let truncated/garbage frame-sets keep
        // a dead session alive past the idle timeout.
        let Some(seq) = read_le24(data, 1) else {
            return game;
        };
        // BH-wave15: structural completeness of the whole
        // frame-set is judged before anything in it is
        // parsed (see `frame_set_structurally_complete`).
        // An incomplete frame-set — truncated encapsulated
        // header/payload, nonzero tail past the per-datagram
        // cap, or the BH-wave14 bare header — is atomic
        // garbage: no payload ahead of the truncation is
        // dispatched, no message-index / split / order /
        // sequence baseline is claimed, no control state
        // flips, `last_seen` does not refresh, and no ACK is
        // queued (the HeavyGate ACK-clear can therefore
        // never be stamped by it). Its seq is NACKed for
        // the next tick exactly as the incomplete branch
        // below always did, so the sender's resend is
        // parsed whole. A truncated datagram reusing an
        // already-received seq proves nothing either: it
        // earns no duplicate re-ACK and no `last_seen`
        // refresh (a genuine retransmit is byte-complete
        // and still re-ACKs below), and its seq is not
        // NACKed — that payload really was received.
        if !frame_set_structurally_complete(data) {
            if !self.recv_seqs.contains(&seq)
                && self.nack_queue.len() < MAX_NACK_QUEUE
            {
                self.nack_queue.insert(seq);
            }
            return game;
        }
        // BH-raknet: the ACK is queued only after the whole
        // frame-set parses (below), not on arrival. ACKing
        // first claimed receipt of encapsulated payloads the
        // parser then dropped as truncated / past the
        // per-datagram cap: the sender cleared its unacked
        // entry and never resent, so a reliable-ordered
        // payload behind the truncation wedged
        // `expect_order` for the life of the session with no
        // disconnect signal. Withholding the ACK keeps the
        // sender's copy alive for its NACK/timeout resend
        // (BH-wave15: nothing in an incomplete frame-set is
        // dispatched, so the resend is parsed whole).
        // A duplicate of a fully received datagram is still
        // re-ACKed at once: its payload really was received,
        // and the peer is resending because that ACK was lost.
        if self.recv_seqs.contains(&seq) {
            // Duplicate of a fully received datagram: the
            // peer is alive and resending (its ACK was lost).
            self.last_seen = now;
            self.ack_queue.push(seq);
            // BH-laneQ: don't let ACKs wait for the tick under load.
            if self.ack_queue.len() >= ACK_FLUSH_AT {
                let acks = self.flush_acks();
                self.emit(acks);
            }
            // BH-lane13: this seq is no longer missing.
            self.nack_queue.remove(&seq);
            return game; // duplicate datagram: re-ACK, drop payload
        }
        // BH-wave11: gap-NACK queueing, `recv_max_seq`
        // advance, and the `recv_seqs` prune are deferred
        // until after the parse below proves this frame-set
        // structurally complete. Running them on arrival let
        // one truncated/garbage datagram with a far-future
        // seq poison the baseline: gap detection stayed
        // disabled until the legit seq caught up (~1M
        // datagrams for a 1M jump, loss recovering only on
        // sender backoff), the prune then retained only
        // seqs near the poisoned max and forgot every legit
        // duplicate, and up to MAX_NACK_GAP gap seqs nobody
        // sent were queued for NACK. Same rule BH-wave6
        // applied to `last_seen`: garbage mutates no state.
        // Nothing in the parse reads `recv_max_seq` /
        // `nack_queue`, so deferring changes no complete-
        // datagram behaviour (cap-dropped payloads included:
        // their datagram parsed whole, so they still advance
        // the baseline and queue their gap).
        let mut pos = 4usize;
        let mut parsed = 0usize;
        // BH-wave14: whether at least one encapsulated
        // packet actually parsed. A bare frame-set header
        // (4 bytes, or header + 1-2 zero padding bytes) is
        // an exact-boundary truncation, not a complete
        // datagram: it used to claim its seq in
        // `recv_seqs`, advance `recv_max_seq`, queue gap
        // NACKs, refresh `last_seen`, and be ACKed — so the
        // real datagram later arriving under that seq was
        // dropped as a duplicate and re-ACKed, its payload
        // lost and the ordered stream wedged with no
        // signal (the BH-wave11 baseline-poison shape at
        // the one truncation length that parsed as
        // "complete"). No sender here emits an empty
        // frame-set (`encapsulate_inner` always writes at
        // least one encapsulated header); garbage mutates
        // no state, the ACK is withheld, and the seq is
        // NACKed like any other incomplete frame-set.
        let mut parsed_any = false;
        // BH-raknet: structurally incomplete = a truncated
        // encapsulated packet, or nonzero bytes left past
        // the per-datagram cap. Trailing zero padding after
        // a parsed packet is complete (it parses as empty
        // rel-0 packets until fewer than 3 bytes remain).
        // A terminal `0x15` mid-datagram is also complete
        // for ACK purposes: the session is over either way
        // (BH-wave5).
        let mut incomplete = false;
        // BH-raknet: a payload dropped by a receive cap
        // (order-buffer window/count/bytes, split table /
        // budget, malformed split header) withholds the ACK
        // like `incomplete`, but without the NACK: the
        // sender's backoff-paced resend is the retry, and
        // NACKing would burn its retry cap in ticks while
        // the cap is still pinned. The dropped payload's
        // message index is un-seen in `parse_encapsulated`,
        // so the resend is reprocessed, not deduped.
        let mut withhold_ack = false;
        // BH-wave9: one dispatch budget for every payload
        // this datagram releases (see `DispatchBudget`).
        let mut budget = DispatchBudget::default();
        while pos < data.len() && parsed < MAX_ENCAPSULATED_PER_DATAGRAM {
            parsed += 1;
            let (ready, next, dropped) =
                self.parse_encapsulated(data, pos, now, seq);
            withhold_ack |= dropped;
            if next <= pos {
                incomplete = data[pos..].iter().any(|b| *b != 0);
                break; // truncated / malformed: stop, withhold ACK
            }
            parsed_any = true;
            pos = next;
            for payload in ready {
                // BH-wave5: a `0x15` earlier in this datagram
                // (or in this order-buffer release) ends it:
                // later payloads are not dispatched.
                if self.is_terminal() {
                    break;
                }
                // BH-wave22: `payload` is a `Cow` (borrowed
                // from `data` unless split-reassembled or
                // order-buffered); `&payload` derefs to the
                // same `&[u8]` as before.
                self.handle_payload(&payload, now, &mut game, &mut budget);
            }
            if self.is_terminal() {
                break;
            }
        }
        if !incomplete
            && !self.is_terminal()
            && pos < data.len()
            && data[pos..].iter().any(|b| *b != 0)
        {
            incomplete = true; // nonzero tail past the cap
        }
        if !parsed_any {
            // BH-wave14: bare header / zero-padding-only
            // frame-set (see `parsed_any` above).
            incomplete = true;
        }
        // BH-wave6: structurally complete frame-set (cap
        // drops included — the datagram itself parsed)
        // proves the peer alive; an incomplete one does
        // not, and neither does anything after teardown.
        if !incomplete && !self.is_terminal() {
            self.last_seen = now;
        }
        if !incomplete {
            // BH-laneQ: wrap-aware max/prune (24-bit serial space).
            // BH-lane13: a jump past the previous max means datagrams
            // in between are missing (or reordered): queue them for a
            // NACK on the next tick. Complete arrivals before the
            // tick remove themselves below, so reordering is free;
            // real loss recovers in a tick, not after the 2s timeout.
            if let Some(prev_max) = self.recv_max_seq {
                if seq_ahead(seq, prev_max) {
                    let gap = seq_lag(seq, prev_max).saturating_sub(1);
                    if gap >= 1 && gap <= MAX_NACK_GAP {
                        for i in 1..=gap {
                            // BH-net: bound the queue across repeated
                            // jumps before a tick drains it.
                            if self.nack_queue.len() >= MAX_NACK_QUEUE {
                                break;
                            }
                            let missing = (prev_max + i) & 0xFF_FFFF;
                            if !self.recv_seqs.contains(&missing) {
                                self.nack_queue.insert(missing);
                            }
                        }
                    }
                    self.recv_max_seq = Some(seq);
                }
            } else {
                // BH-raknet: the peer's datagram seq starts at 0
                // (as `send_seq` / `expect_order` do here), so a
                // first frame-set with seq > 0 means seqs
                // 0..seq were lost or reordered before we ever
                // saw one — typically the connection-request
                // datagram itself. Queue them for the same
                // tick NACK as any later gap; before, the first
                // seq silently became the baseline and those
                // datagrams recovered only on the sender's
                // 2s+ backoff resend, stalling login behind the
                // reliable-ordered gap. Same caps as a later
                // jump: a first seq past MAX_NACK_GAP is a
                // resync/spoof, not a NACK list, and arrivals
                // before the tick remove themselves below, so
                // plain reordering still costs nothing.
                if seq >= 1 && seq <= MAX_NACK_GAP {
                    for missing in 0..seq {
                        if self.nack_queue.len() >= MAX_NACK_QUEUE {
                            break;
                        }
                        if !self.recv_seqs.contains(&missing) {
                            self.nack_queue.insert(missing);
                        }
                    }
                }
                self.recv_max_seq = Some(seq);
            }
            if self.recv_seqs.len() > 4096 {
                if let Some(max_seq) = self.recv_max_seq {
                    self.recv_seqs.retain(|s| seq_lag(max_seq, *s) <= 2048);
                }
            }
        }
        if incomplete {
            // BH-raknet: no ACK and no `recv_seqs` entry, so
            // a retransmit (fresh seq, or the same seq from a
            // peer that resends datagrams verbatim) is parsed
            // again instead of dropped as a duplicate; queue
            // a gap-style NACK so the resend comes on the
            // next tick instead of after the sender's backoff.
            // A permanently malformed datagram thus resends
            // until the sender's retry cap disconnects it —
            // bounded, and honest, where ACKing it wedged the
            // ordered stream silently forever.
            if self.nack_queue.len() < MAX_NACK_QUEUE {
                self.nack_queue.insert(seq);
            }
        } else if withhold_ack && !self.is_terminal() {
            // BH-raknet: cap-dropped payload (see above): no
            // ACK and no `recv_seqs` entry, so the sender's
            // resend is parsed again; no NACK, so its retry
            // budget is spent at backoff pace while the cap
            // drains. ACKing here claimed receipt of a
            // payload that was discarded — the sender cleared
            // it and the ordered stream wedged at that order.
        } else {
            self.recv_seqs.insert(seq);
            // BH-lane13: this seq is no longer missing.
            self.nack_queue.remove(&seq);
            self.ack_queue.push(seq);
            // BH-laneQ: don't let ACKs wait for the tick under load.
            if self.ack_queue.len() >= ACK_FLUSH_AT {
                let acks = self.flush_acks();
                self.emit(acks);
            }
        }

        let mut channel_lost = false;
        let out = if let Some(tx) = &self.game_tx {
            for pkt in game {
                if tx.send(pkt).is_err() {
                    channel_lost = true;
                    break;
                }
            }
            Vec::new()
        } else {
            game
        };
        if channel_lost {
            self.signal_unrecoverable();
        }
        out
    }

    /// Parse one encapsulated packet at `pos`. Returns payloads ready
    /// for `handle_payload` (0..n: split reassembly and the ordering
    /// buffer can hold or release several), the next offset, and
    /// whether the payload was dropped by a receive cap (the caller
    /// withholds the datagram ACK; see `handle_datagram`).
    /// Returns `next == pos` on truncation.
    fn parse_encapsulated<'a>(
        &mut self,
        data: &'a [u8],
        start: usize,
        now: f64,
        datagram_seq: u32,
    ) -> (Vec<Cow<'a, [u8]>>, usize, bool) {
        let mut pos = start;
        let Some(&flags) = data.get(pos) else {
            return (Vec::new(), start, false);
        };
        pos += 1;
        // BH-wave21: reserved low-nibble bits are malformed
        // (see `frame_set_structurally_complete`, which
        // already rejects the whole frame-set before this
        // runs; defence in depth so the two walks cannot
        // drift). Truncation shape: the caller withholds
        // the ACK and queues the seq for NACK.
        if flags & 0x0F != 0 {
            return (Vec::new(), start, false);
        }
        let reliability = flags >> 5;
        let has_split = flags & 0x10 != 0;
        let Some(len_bytes) = data.get(pos..pos + 2) else {
            return (Vec::new(), start, false);
        };
        let length = (u16::from_be_bytes([len_bytes[0], len_bytes[1]]) as usize + 7) / 8;
        pos += 2;

        let mut msg_index = None;
        if matches!(reliability, 2 | 3 | 4 | 6 | 7) {
            let Some(v) = read_le24(data, pos) else {
                return (Vec::new(), start, false);
            };
            msg_index = Some(v);
            pos += 3;
        }
        let mut sequence_index = None;
        if matches!(reliability, 1 | 4) {
            // BH-raknet: bounds-checked — the unchecked
            // `pos += 3` let a datagram truncated inside
            // the sequence index parse its remaining bytes
            // as a shifted order index/channel and be
            // ACKed as complete. The value is now kept:
            // sequenced delivery is latest-only per order
            // channel (checked after split reassembly).
            let Some(v) = read_le24(data, pos) else {
                return (Vec::new(), start, false);
            };
            sequence_index = Some(v);
            pos += 3;
        }
        let mut order_index = None;
        let mut order_channel = 0u8;
        if matches!(reliability, 1 | 3 | 4 | 7) {
            let Some(v) = read_le24(data, pos) else {
                return (Vec::new(), start, false);
            };
            // BH-raknet: the channel byte is part of the
            // header, not padding. A zero-length payload
            // truncated exactly after the order index used
            // to parse as complete (payload slice empty)
            // and be ACKed; now it is incomplete, so the
            // ACK is withheld and the resend is invited.
            let Some(&channel) = data.get(pos + 3) else {
                return (Vec::new(), start, false);
            };
            order_index = Some(v);
            order_channel = channel;
            pos += 3 + 1; // order index + channel
        }
        let mut split = None;
        if has_split {
            let Some(hdr) = data.get(pos..pos + 10) else {
                return (Vec::new(), start, false);
            };
            let total = u32::from_be_bytes(hdr[0..4].try_into().unwrap());
            let sid = u16::from_be_bytes(hdr[4..6].try_into().unwrap());
            let idx = u32::from_be_bytes(hdr[6..10].try_into().unwrap());
            pos += 10;
            split = Some((total, sid, idx));
        }
        let Some(payload_slice) = data.get(pos..pos + length) else {
            return (Vec::new(), start, false);
        };
        // BH-raknet2: no copy yet. Every drop below this
        // point (bad order channel, message-index dedup,
        // malformed / header-mismatched / duplicate split
        // part, split caps, stale sequenced payload) used
        // to copy the whole payload first and then throw
        // it away — a retransmit flood paid a full MTU
        // allocation+memcpy per duplicate. `payload` is
        // only materialised when retained in a split
        // bucket or reassembled; BH-wave22: delivery
        // itself borrows `payload_slice` (see below), so
        // a non-split payload is copied only if the
        // order buffer actually retains it.
        let mut payload: Option<Vec<u8>> = None;
        pos += length;

        // BH-wave7: order channel >= 32 is malformed, not a
        // new stream (see MAX_ORDER_CHANNELS). Before, a
        // reliable-ordered payload on channel 200 allocated
        // its own expect_order/gap buffer (up to 255 extra
        // channels of state, sequenced map included) and
        // delivered/buffered there — a spoofed or corrupt
        // header could pin the shared order budget behind
        // orders no real peer will ever fill, and a payload
        // the sender believes is on a legal stream was
        // ACKed into a stream that does not exist. Drop it
        // unACKed like a cap drop, before message-index
        // dedup / split reassembly, so no state is touched
        // and a corrected resend is reprocessed whole.
        if order_index.is_some() && order_channel >= MAX_ORDER_CHANNELS {
            return (Vec::new(), pos, true);
        }

        // Message-index dedup (reliable retransmits inside new datagrams).
        if let Some(mi) = msg_index {
            if !self.seen_msg_index.insert(mi) {
                return (Vec::new(), pos, false);
            }
            // BH-laneQ: wrap-aware max/prune (24-bit serial space;
            // the old i64 floor deleted fresh wrapped indices and
            // kept stale pre-wrap ones, re-admitting duplicates).
            if self.seen_msg_max.map(|m| seq_ahead(mi, m)).unwrap_or(true) {
                self.seen_msg_max = Some(mi);
            }
            if self.seen_msg_index.len() > 8192 {
                if let Some(max_mi) = self.seen_msg_max {
                    self.seen_msg_index
                        .retain(|s| seq_lag(max_mi, *s) <= 4096);
                }
            }
        }

        // BH-raknet: message indices behind a reassembled
        // payload, un-seen if the order caps then drop it
        // (see `SplitBucket::msg_indices`).
        let mut split_msg_indices: Vec<u32> = Vec::new();
        // BH-wave8: retained split parts spanned datagrams
        // (see `SplitBucket::first_datagram_seq`).
        let mut split_multi_datagram = false;

        // Split reassembly.
        if let Some((total, sid, idx)) = split {
            // Sanity caps Python lacked (a bogus total would pin a
            // bucket forever); real batches are far below these.
            // BH-raknet: dropped unACKed with the message index
            // un-seen, not ACKed-and-discarded — the sender's
            // resend is then reprocessed (and a spoofed malformed
            // part costs the real session nothing).
            if total == 0 || total > 8192 || idx >= total {
                if let Some(mi) = msg_index {
                    self.seen_msg_index.remove(&mi);
                }
                return (Vec::new(), pos, true);
            }
            // BH-lane1: a reused split id with a different total used
            // to merge stale parts from the previous message; and the
            // bucket had no byte cap (8192 parts x MTU x 128 buckets).
            // Reset on total change; cap reassembled size at the same
            // 16 MiB ceiling handle_batch enforces after decompression.
            // BH-laneQ: also reset a bucket idle past the split
            // timeout (same-total id reuse merging stale parts).
            // BH-raknet: resetting a *reliable* bucket loses parts
            // that were ACKed and will never be resent (message
            // dedup blocks even an ACK-loss retransmit), so the
            // ordered stream can never recover that order — signal
            // unrecoverable instead of wedging silently. Only an
            // unreliable bucket resets freely.
            // BH-lane13: all removals go through `remove_split` so
            // the global byte budget stays exact; duplicate parts
            // are first-wins (a second copy under a fresh message
            // index used to overwrite the original part).
            let stale = self.splits.get(&sid).map(|b| {
                (
                    b.total != total
                        || now - b.last_part_at > SPLIT_TIMEOUT_SECS,
                    b.reliable,
                )
            });
            if let Some((true, reliable)) = stale {
                self.remove_split(sid);
                if reliable {
                    self.signal_unrecoverable();
                    return (Vec::new(), pos, false);
                }
            }
            // BH-wave6: header consistency (see `SplitBucket`).
            // A mismatched part is dropped unACKed with its
            // message index un-seen and the bucket untouched
            // (idle clock included: a spoofed part must not
            // keep the bucket alive), so the sender's correct
            // resend still reassembles the message. ACKing it
            // into the bucket delivered the payload under the
            // completing part's header and wedged the ordered
            // stream at the earlier parts' order.
            if let Some(bucket) = self.splits.get(&sid) {
                if bucket.reliability != reliability
                    || bucket.order_index != order_index
                    || bucket.order_channel != order_channel
                    || bucket.sequence_index != sequence_index
                {
                    if let Some(mi) = msg_index {
                        self.seen_msg_index.remove(&mi);
                    }
                    return (Vec::new(), pos, true);
                }
            }
            if self
                .splits
                .get(&sid)
                .map(|b| b.parts.contains_key(&idx))
                .unwrap_or(false)
            {
                // Duplicate part, first wins. BH-wave11: do
                // NOT refresh the idle clock. A genuine
                // reliable retransmit reuses its message
                // index and is deduped above, before split
                // reassembly; a duplicate part that reaches
                // here carries a fresh message index (or is
                // unreliable, whose sender never resends), so
                // it is corruption/spoof, not progress.
                // Refreshing let one repeated part every
                // <SPLIT_TIMEOUT_SECS pin the bucket forever
                // and suppress the reliable-expiry teardown
                // signal, wedging the ordered stream behind
                // the missing parts with no disconnect — the
                // same hole BH-wave6 closed for header-
                // mismatched parts. Expiry is judged from the
                // last *new* part retained.
                return (Vec::new(), pos, false);
            }
            if !self.splits.contains_key(&sid)
                && self.splits.len() >= MAX_SPLIT_BUCKETS
            {
                // BH-raknet: make room only from unreliable
                // buckets (expired first, then oldest). The old
                // evict-oldest-anything freed the slot by losing
                // an ACKed reliable message — the new split then
                // reassembled behind the evicted order and the
                // stream wedged anyway. With no unreliable
                // bucket to evict, this part is dropped unACKed
                // (message index un-seen) and the sender's
                // backoff resend lands once a bucket completes
                // or expires; an already-expired reliable bucket
                // is unrecoverable and signals teardown.
                let mut evictable: Vec<(u16, f64)> = self
                    .splits
                    .iter()
                    .filter(|(_, b)| !b.reliable)
                    .map(|(k, b)| (*k, b.last_part_at))
                    .collect();
                evictable.sort_by(|a, b| {
                    a.1.partial_cmp(&b.1)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                for (k, _) in evictable {
                    if self.splits.len() < MAX_SPLIT_BUCKETS {
                        break;
                    }
                    self.remove_split(k);
                }
                if self.splits.len() >= MAX_SPLIT_BUCKETS {
                    let expired_reliable = self.splits.values().any(|b| {
                        b.reliable
                            && now - b.last_part_at > SPLIT_TIMEOUT_SECS
                    });
                    if expired_reliable {
                        self.signal_unrecoverable();
                        return (Vec::new(), pos, false);
                    }
                    if let Some(mi) = msg_index {
                        self.seen_msg_index.remove(&mi);
                    }
                    return (Vec::new(), pos, true);
                }
            }
            // Per-bucket ceiling (16 MiB, as handle_batch).
            // BH-raknet: a reliable message that can never fit
            // the ceiling is unrecoverable within the caps —
            // signal instead of ACK-dropping it into a wedge.
            // An unreliable bucket is simply discarded.
            let bucket_bytes = self.splits.get(&sid).map(|b| b.bytes).unwrap_or(0);
            if bucket_bytes + payload_slice.len() > 16 * 1024 * 1024 {
                let reliable = msg_index.is_some()
                    || self
                        .splits
                        .get(&sid)
                        .map(|b| b.reliable)
                        .unwrap_or(false);
                self.remove_split(sid);
                if reliable {
                    self.signal_unrecoverable();
                }
                return (Vec::new(), pos, false);
            }
            // BH-lane13: global reassembly budget.
            // BH-raknet: evict only unreliable other buckets;
            // evicting a reliable one loses an ACKed message
            // and wedges its order. If the budget stays pinned
            // by reliable buckets, drop this part unACKed
            // (message index un-seen) for the sender's
            // backoff resend. BH-wave12: the drop does NOT
            // refresh this bucket's idle clock — only a new
            // part actually retained does (the BH-wave11
            // duplicate-part rule). Refreshing here let the
            // same dropped part repeated every
            // <SPLIT_TIMEOUT_SECS pin a reliable bucket for
            // as long as the budget stayed full and suppress
            // the expiry teardown, wedging the ordered
            // stream behind the missing parts with no
            // disconnect. A sender whose resend lands once
            // the budget drains still completes the bucket
            // before expiry; one pinned past it fails closed
            // exactly once, never a HeavyGate ACK-clear.
            while self.splits_bytes + payload_slice.len() > MAX_SPLIT_TOTAL_BYTES {
                let oldest_unreliable = self
                    .splits
                    .iter()
                    .filter(|(k, b)| **k != sid && !b.reliable)
                    .min_by(|a, b| {
                        a.1.last_part_at
                            .partial_cmp(&b.1.last_part_at)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map(|(k, _)| *k);
                match oldest_unreliable {
                    Some(k) => {
                        self.remove_split(k);
                    }
                    None => break,
                }
            }
            if self.splits_bytes + payload_slice.len() > MAX_SPLIT_TOTAL_BYTES {
                if let Some(mi) = msg_index {
                    self.seen_msg_index.remove(&mi);
                }
                return (Vec::new(), pos, true);
            }
            self.splits_bytes += payload_slice.len();
            let bucket = self.splits.entry(sid).or_insert_with(|| SplitBucket {
                total,
                parts: HashMap::new(),
                bytes: 0,
                last_part_at: now,
                reliable: msg_index.is_some(),
                msg_indices: Vec::new(),
                reliability,
                order_index,
                order_channel,
                sequence_index,
                first_datagram_seq: datagram_seq,
                multi_datagram: false,
            });
            if datagram_seq != bucket.first_datagram_seq {
                bucket.multi_datagram = true;
            }
            bucket.last_part_at = now;
            bucket.bytes += payload_slice.len();
            if let Some(mi) = msg_index {
                bucket.msg_indices.push(mi);
            }
            bucket.parts.insert(idx, payload_slice.to_vec());
            if (bucket.parts.len() as u32) < total {
                return (Vec::new(), pos, false);
            }
            let bucket = self.remove_split(sid).unwrap();
            split_msg_indices = bucket.msg_indices;
            split_multi_datagram = bucket.multi_datagram;
            let mut whole = Vec::with_capacity(bucket.bytes);
            for i in 0..total {
                match bucket.parts.get(&i) {
                    Some(part) => whole.extend_from_slice(part),
                    // Unreachable: parts.len() == total with
                    // every idx < total. Withhold the ACK
                    // rather than claim a payload we lost.
                    None => return (Vec::new(), pos, true),
                }
            }
            payload = Some(whole);
        }

        // BH-raknet: sequenced delivery (reliability 1/4) is
        // latest-only per order channel: a payload whose
        // sequence index is not ahead of the last delivered
        // one on that channel is stale and dropped (ACKed —
        // the drop is the semantics, and a reliable-sequenced
        // sender must stop resending it). Checked here, after
        // split reassembly, so split parts sharing one
        // sequence index are judged once as a whole. Serial
        // comparison keeps the 24-bit wrap working.
        if let Some(sequence) = sequence_index {
            // BH-wave8: a sequenced payload also goes stale
            // against the ordered stream on its channel. It
            // carries the order index current at send time
            // (see `encapsulate_inner`), so an order index
            // behind `expect_order` means an ordered payload
            // sent after it has already been delivered:
            // delivering the sequenced payload now would
            // regress state past that ordered payload. Drop
            // it ACKed (the drop is the semantics, as with a
            // stale sequence) and do not record its sequence
            // index, so it cannot poison `seen_sequence` for
            // the current order epoch.
            if let Some(order) = order_index {
                let expect = if order_channel == 0 {
                    self.expect_order
                } else {
                    self.order_channels
                        .get(&order_channel)
                        .map(|c| c.expect_order)
                        .unwrap_or(0)
                };
                if order != expect && !seq_ahead(order, expect) {
                    return (Vec::new(), pos, false);
                }
            }
            if let Some(&latest) = self.seen_sequence.get(&order_channel) {
                if !seq_ahead(sequence, latest) {
                    return (Vec::new(), pos, false);
                }
            }
            self.seen_sequence.insert(order_channel, sequence);
        }

        // BH-wave22: a reassembled split already owns its
        // bytes; anything else borrows the datagram slice
        // instead of copying it (see `ordered_deliver`).
        // The caller dispatches every ready payload
        // before parsing the next encapsulated packet, so
        // the borrow never outlives `data`.
        let payload: Cow<'a, [u8]> = match payload {
            Some(whole) => Cow::Owned(whole),
            None => Cow::Borrowed(payload_slice),
        };

        // Reliable-ordered delivery (reliability 3/7 only, as in
        // Python), per order channel (BH-raknet: see
        // `OrderChannel` — channels must not share one
        // `expect_order`). Channel 0 keeps the fields above;
        // the shared budgets live on the connection either way.
        if let Some(order) = order_index {
            if matches!(reliability, 3 | 7) {
                let (ready, dropped) = if order_channel == 0 {
                    ordered_deliver(
                        &mut self.expect_order,
                        &mut self.order_buffer,
                        &mut self.order_bytes,
                        &mut self.order_buffered,
                        order,
                        payload,
                    )
                } else {
                    let channel = self
                        .order_channels
                        .entry(order_channel)
                        .or_default();
                    ordered_deliver(
                        &mut channel.expect_order,
                        &mut channel.buffer,
                        &mut self.order_bytes,
                        &mut self.order_buffered,
                        order,
                        payload,
                    )
                };
                if dropped {
                    // BH-raknet: cap/window drop — un-see every
                    // message index behind the payload (all
                    // split parts, or the single message) and
                    // withhold the ACK, so the sender's resend
                    // reassembles/re-buffers it once the gap
                    // fills instead of dying on dedup.
                    // BH-wave8: that recovery only exists when
                    // the whole payload rides the withheld
                    // datagram (non-split, a one-part split,
                    // or parts packed into this one datagram).
                    // A multi-datagram split's earlier part
                    // datagrams were already ACKed as their
                    // buckets filled, so the sender cleared
                    // them and will never resend those parts:
                    // un-seeing the indices cannot reassemble
                    // a payload whose parts are gone, and the
                    // ordered stream wedged at this order
                    // until bucket expiry / sender give-up
                    // minutes later. Signal unrecoverable at
                    // once, as with every other ACKed-but-lost
                    // reliable payload (split bucket
                    // expiry/oversize, malformed batch) —
                    // teardown + rejoin beats a silent wedge.
                    if split_msg_indices.len() > 1 && split_multi_datagram {
                        self.signal_unrecoverable();
                    }
                    if split_msg_indices.is_empty() {
                        if let Some(mi) = msg_index {
                            self.seen_msg_index.remove(&mi);
                        }
                    } else {
                        for mi in &split_msg_indices {
                            self.seen_msg_index.remove(mi);
                        }
                    }
                }
                return (ready, pos, dropped);
            }
        }
        (vec![payload], pos, false)
    }

    fn handle_payload(
        &mut self,
        payload: &[u8],
        now: f64,
        game: &mut Vec<Vec<u8>>,
        budget: &mut DispatchBudget,
    ) {
        let Some(&pid) = payload.first() else { return };
        match pid {
            ID_CONNECTION_REQUEST => {
                // BH-wave6: once `0x13` landed, a repeated
                // `0x09` is not a retransmit (the client only
                // sends `0x13` after receiving the accepted
                // reply): ignore it instead of overwriting
                // `client_guid` and re-emitting the ~160-byte
                // accepted payload — a spoofed `0x09` flood
                // was free amplification into a live session.
                // Pre-`0x13` retransmits still re-reply below,
                // as UDP loss of the accepted reply requires.
                if self.connected {
                    return;
                }
                // client guid + ping time, both BE i64.
                let Some(raw) = payload.get(1..17) else { return };
                // BH-wave19: the fixed layout is guid +
                // ping time + one trailing security byte
                // (18 bytes; the 17-byte form without it
                // stays tolerated). A nonzero tail past it
                // is the same atomic garbage BH-wave18
                // rejected for ping/disconnect — before, it
                // still overwrote `client_guid`, drew the
                // ~160-byte accepted reply, and spent a
                // control-reply budget slot. Zero padding
                // stays tolerated, as everywhere else here.
                if payload
                    .get(18..)
                    .map(|tail| tail.iter().any(|b| *b != 0))
                    .unwrap_or(false)
                {
                    return;
                }
                let client_guid = i64::from_be_bytes(raw[0..8].try_into().unwrap());
                let ping_time = i64::from_be_bytes(raw[8..16].try_into().unwrap());
                self.client_guid = client_guid;
                // BH-wave9: reply fan-out cap (see
                // `MAX_CONTROL_REPLIES_PER_DATAGRAM`); the
                // guid above still applies, a retransmitted
                // request in a later datagram re-replies.
                if !budget.claim_control_reply() {
                    return;
                }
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
                // BH-raknet: terminal is terminal — a late or
                // retransmitted 0x13 after teardown must not
                // queue Connected behind Disconnected (the
                // drain contract in drain_events).
                if self.is_terminal() {
                    return;
                }
                // BH-wave19: the fixed layout is server
                // address + ping time + pong time (24
                // bytes with an IPv4 address, 46 with
                // IPv6); a nonzero tail past it is atomic
                // garbage as in BH-wave18 — before, it
                // still set `connected`, queued the
                // exactly-once `Connected` event (login
                // entry in the session layer), drew a
                // server ping, and spent a control-reply
                // budget slot. Short legacy forms that do
                // not carry the full layout stay tolerated
                // (pinned behaviour), as does zero padding
                // past the layout.
                let fixed_end = match parse_raknet_address(payload, 1) {
                    Some((_, pos)) if payload.len() >= pos + 16 => pos + 16,
                    // Longest fixed layout (IPv6 form).
                    _ => 46,
                };
                if payload
                    .get(fixed_end..)
                    .map(|tail| tail.iter().any(|b| *b != 0))
                    .unwrap_or(false)
                {
                    return;
                }
                self.connected = true;
                // BH-wave5: retransmitted `0x13` still gets
                // its ping reply below, but queues Connected
                // only once — a duplicate must not re-enter
                // login in the session layer.
                if !self.connected_event_sent {
                    self.connected_event_sent = true;
                    self.events.push(ConnectionEvent::Connected);
                }
                // BH-wave9: reply fan-out cap; connected
                // state/event above still apply.
                if !budget.claim_control_reply() {
                    return;
                }
                let mut ping = Vec::with_capacity(9);
                ping.push(ID_CONNECTED_PING);
                ping.extend_from_slice(&now_ms(now).to_be_bytes());
                let d = self.encapsulate_inner(&ping, 0, now);
                self.emit(d);
            }
            ID_CONNECTED_PING => {
                // BH-wave18: connected twin of BH-wave16/17.
                // The ping is exactly 9 bytes (id + ping
                // time); a nonzero tail past it is atomic
                // garbage, not padding — before, it still
                // drew a pong (and spent a control-reply
                // budget slot a well-formed ping behind it
                // in the same datagram then lost). Zero
                // padding stays tolerated, as everywhere
                // else in this file. (`0x09`/`0x13` tails
                // past their longer fixed layouts are
                // BH-wave19.)
                let Some(ping_time) = payload.get(1..9) else { return };
                if payload[9..].iter().any(|b| *b != 0) {
                    return;
                }
                // BH-wave9: reply fan-out cap; a dropped
                // pong is harmless (next ping re-replies).
                if !budget.claim_control_reply() {
                    return;
                }
                let mut pong = Vec::with_capacity(17);
                pong.push(ID_CONNECTED_PONG);
                pong.extend_from_slice(ping_time);
                pong.extend_from_slice(&now_ms(now).to_be_bytes());
                let d = self.encapsulate_inner(&pong, 0, now);
                self.emit(d);
            }
            ID_CONNECTED_PONG => {}
            ID_DISCONNECTION_NOTIFICATION => {
                // BH-wave18: the notification is exactly
                // 1 byte (the id alone); a nonzero tail is
                // the same atomic garbage as above, not a
                // disconnect — before, `[0x15, 0xFF]` tore
                // the session down and, mid-datagram, also
                // swallowed every payload packed behind it
                // via the terminal break. Zero padding
                // stays tolerated. A genuine retransmit is
                // the bare id and still disconnects below.
                if payload[1..].iter().any(|b| *b != 0) {
                    return;
                }
                // BH-raknet: via signal_unrecoverable so a later
                // overflow/give-up cannot queue a second event.
                self.signal_unrecoverable();
            }
            ID_BATCH => self.handle_batch(&payload[1..], game, budget),
            _ => {}
        }
    }

    fn handle_batch(
        &mut self,
        body: &[u8],
        game: &mut Vec<Vec<u8>>,
        budget: &mut DispatchBudget,
    ) {
        // BH-wave6: a malformed batch is unrecoverable, not
        // a silent drop. The payload already advanced the
        // reliable-ordered stream and its datagram is ACKed,
        // so the sender never resends it: unknown compression
        // type / deflate failure / oversize / truncated
        // framing / packet-cap tail each lost game packets
        // (possibly the login packet) and left the session
        // hanging with no signal. Signal teardown instead,
        // as with every other ACKed-but-lost payload here.
        // An empty uncompressed batch stays a harmless no-op.
        let owned: Vec<u8>;
        let body: &[u8] = if self.compression {
            let Some((&ctype, rest)) = body.split_first() else {
                self.signal_unrecoverable();
                return;
            };
            match ctype {
                0 => {
                    // Raw deflate; cap output (Python had no cap).
                    let mut dec = DeflateDecoder::new(rest).take(16 * 1024 * 1024 + 1);
                    // BH-laneQ: pre-size (bounded) instead of
                    // reallocating through every doubling.
                    let mut out =
                        Vec::with_capacity((rest.len() * 3).min(1024 * 1024));
                    if dec.read_to_end(&mut out).is_err() || out.len() > 16 * 1024 * 1024 {
                        self.signal_unrecoverable();
                        return;
                    }
                    owned = out;
                    &owned
                }
                0xFF => rest,
                _ => {
                    self.signal_unrecoverable();
                    return;
                }
            }
        } else {
            body
        };
        let mut r = Reader::new(body);
        // BH-wave29: single-pass dispatch with rollback,
        // replacing BH-wave10's whole-batch pre-validation
        // (`validate_framed_batch`) plus a second frame-by-
        // frame dispatch walk over the same bytes — every
        // inbound batch paid two varuint-prefix parses per
        // packet, and only the second one's slices were
        // ever read. The wave10 atomicity is preserved by
        // checkpointing `game` and the dispatch budget
        // here: packets are staged into `game` (not yet
        // handed to the game layer — `handle_datagram`
        // returns / channel-sends it only after every
        // payload in the datagram is handled), and a
        // truncated / over-cap tail truncates them back
        // out and restores the budget, so a malformed
        // batch still dispatches nothing and charges
        // nothing. `framed_packet`'s plain tolerance is
        // exactly what the plain validator judged
        // (overlong prefixes inside 5 bytes pass, a body
        // must fit the remaining batch — which also makes
        // the old `body.len()` per-packet cap redundant),
        // so the malformed set is unchanged.
        let game_checkpoint = game.len();
        let budget_checkpoint = (budget.game_packets, budget.game_bytes);
        // BH-lane13: zero-copy framed parsing via codec (length
        // guard lives there now) plus a per-batch packet ceiling.
        let mut count = 0usize;
        // BH-wave29: set once the per-datagram budget
        // (below) is crossed. The rest of the batch is
        // then walked validate-only — framing and the
        // packet cap still judged, nothing dispatched or
        // charged — because pre-validation judged the
        // whole batch before the budget ever fired: a
        // malformed tail behind the crossing packet made
        // the batch atomic garbage (rollback above),
        // while a well-formed tail kept the packets
        // before the crossing dispatched and signalled
        // teardown for the ACKed-but-lost remainder.
        // Signalling at the crossing without the tail
        // walk would dispatch ahead of that teardown
        // exactly as the pre-wave10 loop did.
        let mut over_budget = false;
        while r.remaining() > 0 {
            if count >= MAX_PACKETS_PER_BATCH {
                // Packet-cap tail: malformed, atomic.
                game.truncate(game_checkpoint);
                budget.game_packets = budget_checkpoint.0;
                budget.game_bytes = budget_checkpoint.1;
                self.signal_unrecoverable();
                return;
            }
            let Some(pkt) = r.framed_packet() else {
                // Truncated framing: malformed, atomic.
                game.truncate(game_checkpoint);
                budget.game_packets = budget_checkpoint.0;
                budget.game_bytes = budget_checkpoint.1;
                self.signal_unrecoverable();
                return;
            };
            count += 1;
            if over_budget {
                continue; // validate-only tail (see above)
            }
            // BH-wave9: per-datagram dispatch budget,
            // checked before the copy. Past it the
            // remaining packets are ACKed-but-lost, so
            // signal teardown (after the tail walk
            // above) instead of silently dropping them
            // (or dispatching unbounded allocations from
            // one datagram). Empty framed packets charge
            // the packet budget too: they dispatch
            // nothing, but skipping them uncounted let
            // order-buffered batches of exact-fit empty
            // framing (each under the per-batch cap,
            // highly compressible) multiply past the
            // per-datagram ceiling — the same product
            // the budget exists to bound, paid in
            // parse/decompress work instead of
            // allocations.
            if budget.game_packets >= MAX_GAME_PACKETS_PER_DATAGRAM
                || budget.game_bytes + pkt.len()
                    > MAX_GAME_BYTES_PER_DATAGRAM
            {
                over_budget = true;
                continue;
            }
            budget.game_packets += 1;
            budget.game_bytes += pkt.len();
            if !pkt.is_empty() {
                game.push(pkt.to_vec());
            }
        }
        if over_budget {
            self.signal_unrecoverable();
        }
    }
}

// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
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
                "MCPE;velors Server;766;1.21.50;3;10;{};velors;Survival;",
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
        // Link-local peer: scope-id (interface index) and
        // flow-info must survive the codec, at their wire
        // offsets (flow 5..9, scope 25..29, both BE u32);
        // before they were zeroed on encode and dropped on
        // parse, so this roundtrip returned a different
        // address than it was given.
        let scoped = SocketAddr::V6(SocketAddrV6::new(
            "fe80::1".parse().unwrap(),
            19132,
            0x0001_2345,
            7,
        ));
        let enc = raknet_address(scoped);
        assert_eq!(enc.len(), 29);
        assert_eq!(&enc[5..9], &[0x00, 0x01, 0x23, 0x45]);
        assert_eq!(&enc[25..29], &[0, 0, 0, 7]);
        assert_eq!(parse_raknet_address(&enc, 0), Some((scoped, 29)));
        // Same bytes at a nonzero offset (OCR2 layout).
        let mut padded = vec![0x07, 0, 0];
        padded.extend_from_slice(&enc);
        assert_eq!(parse_raknet_address(&padded, 3), Some((scoped, 32)));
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
    fn bh_wave24_encapsulate_parts_sliced_by_index() {
        // BH-wave24: parts are sliced by index from the
        // split plan instead of collected into a `Vec`
        // first; pin the exact wire shape that refactor
        // must preserve. MTU 400 => budget 360, rel-3
        // header 10, split chunk 340.
        let (mut a, _b) = pair(400);
        let payload: Vec<u8> =
            (0..1000u32).map(|i| (i % 251) as u8).collect();
        let datagrams = a.encapsulate(&payload, RELIABLE_ORDERED);
        assert_eq!(datagrams.len(), 3);
        let mut sid = None;
        for (i, d) in datagrams.iter().enumerate() {
            assert_eq!(d[4], 0x70); // rel 3 + split flag
            let part = &payload[i * 340..((i + 1) * 340).min(1000)];
            assert_eq!(
                u16::from_be_bytes(d[5..7].try_into().unwrap()) as usize,
                part.len() * 8
            );
            // Split header after frame-set (4) + enc header (10).
            assert_eq!(u32::from_be_bytes(d[14..18].try_into().unwrap()), 3);
            let this_sid = u16::from_be_bytes(d[18..20].try_into().unwrap());
            assert_eq!(*sid.get_or_insert(this_sid), this_sid);
            assert_eq!(
                u32::from_be_bytes(d[20..24].try_into().unwrap()),
                i as u32
            );
            assert_eq!(&d[24..], part);
        }
        // Exact fit (350 = budget - header) stays one
        // unsplit part; one byte over splits 340 + 11.
        let (mut a, _b) = pair(400);
        let exact = vec![0x5Au8; 350];
        let datagrams = a.encapsulate(&exact, RELIABLE_ORDERED);
        assert_eq!(datagrams.len(), 1);
        assert_eq!(datagrams[0][4], 0x60); // rel 3, no split
        assert_eq!(&datagrams[0][14..], &exact[..]);
        let over = vec![0x5Au8; 351];
        let datagrams = a.encapsulate(&over, RELIABLE_ORDERED);
        assert_eq!(datagrams.len(), 2);
        assert_eq!(datagrams[0][4], 0x70);
        assert_eq!(&datagrams[0][24..], &over[..340]);
        assert_eq!(datagrams[1][4], 0x70);
        assert_eq!(
            u32::from_be_bytes(datagrams[1][14..18].try_into().unwrap()),
            2
        );
        assert_eq!(
            u32::from_be_bytes(datagrams[1][20..24].try_into().unwrap()),
            1
        );
        assert_eq!(&datagrams[1][24..], &over[340..]);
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

    #[test]
    fn ack_range_wraps_24bit() {
        // Range 0xFF_FFFE..=0x000001 crosses the wrap.
        let mut rec = vec![0u8, 1, 0];
        rec.extend_from_slice(&0xFF_FFFEu32.to_le_bytes()[..3]);
        rec.extend_from_slice(&1u32.to_le_bytes()[..3]);
        assert_eq!(parse_ack_records(&rec), vec![0xFF_FFFE, 0xFF_FFFF, 0, 1]);
    }

    #[test]
    fn huge_mtu_parts_stay_within_length_bits() {
        // mtu 9000: parts must stay <= 8191 bytes or len*8 wraps u16.
        let (mut a, mut b) = pair(9000);
        let big = vec![0x5Au8; 60_000];
        let dgrams = a.encapsulate_batch(&[big.clone()]);
        for d in &dgrams {
            assert!(d.len() <= 8191 + 4, "datagram {} too large", d.len());
        }
        let mut got = Vec::new();
        for d in &dgrams {
            got.extend(b.handle_datagram(d, 1.0));
        }
        assert_eq!(got, vec![big]);
    }

    // -- BH-laneQ -----------------------------------------------------

    /// One reliability-3 frame-set, optionally one split part.
    fn rel3_frame(
        seq: u32,
        msg: u32,
        order: u32,
        split: Option<(u32, u16, u32)>,
        part: &[u8],
    ) -> Vec<u8> {
        rel3_frame_ch(seq, msg, order, 0, split, part)
    }

    fn rel3_frame_ch(
        seq: u32,
        msg: u32,
        order: u32,
        channel: u8,
        split: Option<(u32, u16, u32)>,
        part: &[u8],
    ) -> Vec<u8> {
        let mut d = vec![0x80];
        d.extend_from_slice(&seq.to_le_bytes()[..3]);
        d.push(0x60 | if split.is_some() { 0x10 } else { 0 });
        d.extend_from_slice(&((part.len() * 8) as u16).to_be_bytes());
        d.extend_from_slice(&msg.to_le_bytes()[..3]);
        d.extend_from_slice(&order.to_le_bytes()[..3]);
        d.push(channel);
        if let Some((total, sid, idx)) = split {
            d.extend_from_slice(&total.to_be_bytes());
            d.extend_from_slice(&sid.to_be_bytes());
            d.extend_from_slice(&idx.to_be_bytes());
        }
        d.extend_from_slice(part);
        d
    }

    #[test]
    fn bh_q_incompressible_batch_sent_stored_not_deflated() {
        let (mut a, mut b) = pair(1492);
        a.set_compression(true);
        b.set_compression(true);
        // Deterministic xorshift bytes: deflate cannot shrink these.
        let mut x = 0x1234_5678u32;
        let big: Vec<u8> = (0..4000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x >> 24) as u8
            })
            .collect();
        let d = a.encapsulate_batch_at(&[big.clone()], 0.0);
        // Stored 4 KB payload splits: frame-set(4) + enc header(10)
        // + split header(10) -> payload at 24.
        assert_eq!(d[0][24], 0xFE);
        assert_eq!(d[0][25], 0xFF, "incompressible batch must be stored");
        let mut got = Vec::new();
        for dg in &d {
            got.extend(b.handle_datagram(dg, 0.1));
        }
        assert_eq!(got, vec![big]);
    }

    #[test]
    fn bh_q_ack_datagrams_stay_within_mtu() {
        // 1000 non-consecutive seqs: one ACK would be ~4 KB.
        let seqs: Vec<u32> = (0..2000).step_by(2).collect();
        let mut c = Connection::new(addr(), 400, 0);
        c.ack_queue = seqs.clone();
        let acks = c.flush_acks();
        assert!(acks.len() > 1);
        let mut seen = Vec::new();
        for ack in &acks {
            assert!(ack.len() <= 400 - 28, "ACK {} over MTU", ack.len());
            assert_eq!(ack[0], 0xC0);
            seen.extend(parse_ack_records(&ack[1..]));
        }
        seen.sort_unstable();
        assert_eq!(seen, seqs);
    }

    #[test]
    fn bh_q_small_mtu_datagrams_fit_path() {
        let (mut a, mut b) = pair(128);
        let big = vec![0x33u8; 5000];
        let dgrams = a.encapsulate_batch_at(&[big.clone()], 0.0);
        for d in &dgrams {
            assert!(d.len() <= 128 - 28, "datagram {} over mtu-28", d.len());
        }
        let mut got = Vec::new();
        for d in &dgrams {
            got.extend(b.handle_datagram(d, 0.1));
        }
        assert_eq!(got, vec![big]);
    }

    #[test]
    fn bh_raknet_split_table_full_withholds_not_evicts_reliable() {
        // BH-raknet: the table-full path used to evict the
        // oldest bucket even when reliable — losing an ACKed
        // message whose order then wedged everything behind
        // it. Now the new part is dropped unACKed (message
        // index un-seen) and the sender's resend lands once
        // a bucket completes.
        let mut b = Connection::new(addr(), 1492, 0);
        // Pin the table with 128 incomplete reliable splits.
        for i in 0..MAX_SPLIT_BUCKETS as u32 {
            let f = rel3_frame(i, i, 0, Some((2, i as u16, 0)), &[0xFE, 2]);
            assert!(b.handle_datagram(&f, i as f64 * 0.01).is_empty());
        }
        assert_eq!(b.splits.len(), MAX_SPLIT_BUCKETS);
        b.ack_queue.clear();
        // A new split cannot evict a reliable bucket: both
        // parts are withheld (no ACK, message index un-seen,
        // no disconnect — the pinned buckets are not expired).
        let base = MAX_SPLIT_BUCKETS as u32;
        let f1 = rel3_frame(base, base, 1, Some((2, 999, 0)), &[0xFE, 2]);
        let f2 = rel3_frame(base + 1, base + 1, 1, Some((2, 999, 1)), &[0x0A, 5]);
        assert!(b.handle_datagram(&f1, 2.0).is_empty());
        assert!(b.handle_datagram(&f2, 2.0).is_empty());
        assert!(b.ack_queue.is_empty(), "{:?}", b.ack_queue);
        assert!(!b.seen_msg_index.contains(&base));
        assert!(!b.seen_msg_index.contains(&(base + 1)));
        assert_eq!(b.splits.len(), MAX_SPLIT_BUCKETS);
        assert!(!b.disconnected);
        // Completing one pinned bucket frees a slot (and
        // delivers its order 0).
        let done = rel3_frame(base + 2, base + 2, 0, Some((2, 0, 1)), &[0x09, 5]);
        assert_eq!(b.handle_datagram(&done, 2.0), vec![vec![0x09, 5]]);
        assert_eq!(b.splits.len(), MAX_SPLIT_BUCKETS - 1);
        // The sender's resends (fresh datagram seqs, same
        // message indices) now reassemble and deliver.
        let r1 = rel3_frame(base + 3, base, 1, Some((2, 999, 0)), &[0xFE, 2]);
        let r2 = rel3_frame(base + 4, base + 1, 1, Some((2, 999, 1)), &[0x0A, 5]);
        assert!(b.handle_datagram(&r1, 2.1).is_empty());
        assert_eq!(b.handle_datagram(&r2, 2.1), vec![vec![0x0A, 5]]);
    }

    #[test]
    fn bh_raknet_split_bucket_expiry_reliable_signals() {
        // BH-raknet: a reliable bucket idle past the split
        // timeout is unrecoverable (its ACKed parts will
        // never be resent; a late part resetting the bucket
        // loses them and wedges the order). Reuse of the id
        // signals teardown instead of merging/resetting
        // silently.
        let mut b = Connection::new(addr(), 1492, 0);
        let stale = rel3_frame(0, 0, 0, Some((2, 7, 0)), &[0xFE, 3]);
        assert!(b.handle_datagram(&stale, 0.0).is_empty());
        let t = SPLIT_TIMEOUT_SECS + 1.0;
        let p1 = rel3_frame(1, 1, 0, Some((2, 7, 1)), &[0x09, 5]);
        assert!(b.handle_datagram(&p1, t).is_empty());
        assert!(b.disconnected);
        assert!(b.splits.is_empty());
        assert_eq!(b.drain_events(), vec![ConnectionEvent::Disconnected]);
    }

    #[test]
    fn bh_q_order_index_wrap_buffers_early_zero() {
        let mut b = Connection::new(addr(), 1492, 0);
        b.expect_order = 0xFF_FFFF;
        // Order 0 arrives before 0xFF_FFFF: buffer, don't drop.
        let early = rel3_frame(0, 0, 0, None, &[0xFE, 2, 0x0B, 2]);
        assert!(b.handle_datagram(&early, 0.0).is_empty());
        let last = rel3_frame(1, 1, 0xFF_FFFF, None, &[0xFE, 2, 0x0A, 1]);
        assert_eq!(
            b.handle_datagram(&last, 0.1),
            vec![vec![0x0A, 1], vec![0x0B, 2]]
        );
        assert_eq!(b.expect_order, 1);
    }

    #[test]
    fn bh_q_resend_burst_capped_per_tick() {
        let (mut a, _b) = pair(1492);
        for i in 0..100u8 {
            a.encapsulate_batch_at(&[vec![0x2A, i]], 0.0);
        }
        assert_eq!(a.unacked_count(), 100);
        let first = a.tick(3.0);
        assert_eq!(first.len(), MAX_RESEND_PER_TICK);
        // Remainder next tick; resent ones are not yet re-expired.
        let second = a.tick(3.1);
        assert_eq!(second.len(), 100 - MAX_RESEND_PER_TICK);
        assert_eq!(a.unacked_count(), 100);
    }

    #[test]
    fn bh_q_ack_flushes_at_threshold_without_tick() {
        let mut c = Connection::new(addr(), 1492, 0);
        for seq in 0..ACK_FLUSH_AT as u32 - 1 {
            c.handle_datagram(&client_frame(&[0x7F], seq), 0.0);
        }
        assert!(c.take_outgoing().is_empty());
        c.handle_datagram(
            &client_frame(&[0x7F], ACK_FLUSH_AT as u32 - 1),
            0.0,
        );
        let out = c.take_outgoing();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0][0], 0xC0);
        assert_eq!(
            parse_ack_records(&out[0][1..]).len(),
            ACK_FLUSH_AT
        );
    }
    // -- BH-lane13 ----------------------------------------------------

    #[test]
    fn bh_13_invalid_datagrams_dropped_state_untouched() {
        let (mut a, _b) = pair(1492);
        a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        assert_eq!(a.unacked_count(), 1);
        let seen_before = a.last_seen;
        // Bare ACK bit without valid bit must not clear unacked.
        let mut bare_ack = build_ack(&[0]);
        bare_ack[0] = 0x40;
        assert!(a.handle_datagram(&bare_ack, 5.0).is_empty());
        assert_eq!(a.unacked_count(), 1);
        // ACK+NACK bits together: malformed, no resend.
        let mut both = build_nack(&[0]);
        both[0] = 0xE0;
        assert!(a.handle_datagram(&both, 5.0).is_empty());
        assert!(a.take_outgoing().is_empty());
        // Offline-shaped datagram is not a frame-set: no dispatch,
        // no last_seen refresh keeping a dead session alive.
        let mut c = Connection::new(addr(), 1492, 0);
        c.last_seen = 1.0;
        let mut frame = client_frame(&[0xFE, 2, 0x09, 5], 0);
        frame[0] = 0x00;
        assert!(c.handle_datagram(&frame, 9.0).is_empty());
        assert_eq!(c.last_seen, 1.0);
        assert_eq!(a.last_seen, seen_before);
    }

    #[test]
    fn bh_13_gap_nacked_once_on_tick_reorder_free() {
        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(&client_frame(&[0x7F], 0), 0.0);
        c.handle_datagram(&client_frame(&[0x7F], 2), 0.0); // seq 1 missing
        let out = c.tick(0.1);
        let nacks: Vec<_> = out.iter().filter(|d| d[0] == 0xA0).collect();
        assert_eq!(nacks.len(), 1);
        assert_eq!(parse_ack_records(&nacks[0][1..]), vec![1]);
        // NACKed once only: the seq hole never fills (resend gets
        // a fresh seq), so re-NACKing would spam every tick.
        let out = c.tick(0.2);
        assert!(out.iter().all(|d| d[0] != 0xA0));
        // Reorder within a tick: gap fills before tick, no NACK.
        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(&client_frame(&[0x7F], 0), 0.0);
        c.handle_datagram(&client_frame(&[0x7F], 2), 0.0);
        c.handle_datagram(&client_frame(&[0x7F], 1), 0.0);
        let out = c.tick(0.1);
        assert!(out.iter().all(|d| d[0] != 0xA0), "{out:?}");
        // Huge jump is a resync, not a 100k-seq NACK.
        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(&client_frame(&[0x7F], 0), 0.0);
        c.handle_datagram(&client_frame(&[0x7F], 100_000), 0.0);
        assert!(c.nack_queue.is_empty());
    }

    #[test]
    fn bh_13_resend_backoff_and_nack_cap() {
        assert_eq!(resend_delay_secs(0), 2.0);
        assert_eq!(resend_delay_secs(1), 4.0);
        assert_eq!(resend_delay_secs(4), 32.0);
        assert_eq!(resend_delay_secs(200), 32.0);
        let (mut a, _b) = pair(1492);
        a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        assert_eq!(a.tick(2.1).len(), 1); // first timeout resend
        assert!(a.tick(4.5).is_empty()); // backoff: next at >6.1
        assert_eq!(a.tick(6.2).len(), 1);
        // One NACK naming 100 seqs resends at most the per-tick cap.
        let (mut a, _b) = pair(1492);
        for i in 0..100u8 {
            a.encapsulate_batch_at(&[vec![0x2A, i]], 0.0);
        }
        let nack = build_nack(&(0..100).collect::<Vec<_>>());
        a.handle_datagram(&nack, 1.0);
        assert_eq!(a.take_outgoing().len(), MAX_RESEND_PER_TICK);
        assert_eq!(a.unacked_count(), 100); // rest stay for tick
    }

    #[test]
    fn bh_13_split_and_order_first_wins_window() {
        // Duplicate split part under a fresh message index must
        // not overwrite the original part.
        let mut b = Connection::new(addr(), 1492, 0);
        let p0 = rel3_frame(0, 0, 0, Some((2, 7, 0)), &[0xFE, 2]);
        let p0_dup = rel3_frame(1, 1, 0, Some((2, 7, 0)), &[0xFE, 3]);
        let p1 = rel3_frame(2, 2, 0, Some((2, 7, 1)), &[0x09, 5]);
        assert!(b.handle_datagram(&p0, 0.0).is_empty());
        assert!(b.handle_datagram(&p0_dup, 0.0).is_empty());
        assert_eq!(b.handle_datagram(&p1, 0.0), vec![vec![0x09, 5]]);
        assert_eq!(b.splits_bytes, 0);
        // Far-future order is not buffered; duplicate order keeps
        // the first payload.
        let mut b = Connection::new(addr(), 1492, 0);
        let far = rel3_frame(0, 0, MAX_ORDER_AHEAD + 1, None, &[0xFE, 2, 0x0C, 3]);
        assert!(b.handle_datagram(&far, 0.0).is_empty());
        assert!(b.order_buffer.is_empty());
        // BH-raknet: the cap drop withholds the ACK and
        // un-sees the message index, so the sender's resend
        // can land once expect_order catches up — it is not
        // ACKed-and-discarded into a wedge.
        assert!(b.ack_queue.is_empty(), "{:?}", b.ack_queue);
        assert!(!b.seen_msg_index.contains(&0));
        assert!(!b.disconnected);
        let o1 = rel3_frame(1, 1, 1, None, &[0xFE, 2, 0x0B, 2]);
        let o1_dup = rel3_frame(2, 2, 1, None, &[0xFE, 2, 0x0D, 4]);
        let o0 = rel3_frame(3, 3, 0, None, &[0xFE, 2, 0x0A, 1]);
        assert!(b.handle_datagram(&o1, 0.0).is_empty());
        assert!(b.handle_datagram(&o1_dup, 0.0).is_empty());
        assert_eq!(
            b.handle_datagram(&o0, 0.0),
            vec![vec![0x0A, 1], vec![0x0B, 2]]
        );
        assert_eq!(b.order_bytes, 0);
    }

    #[test]
    fn bh_13_ack_record_guards_and_batch_cap() {
        // Unknown record type stops parsing instead of inventing
        // a range that clears/resends state.
        let mut rec = vec![0u8, 2, 7];
        rec.extend_from_slice(&0u32.to_le_bytes()[..3]);
        rec.extend_from_slice(&50u32.to_le_bytes()[..3]);
        assert!(parse_ack_records(&rec).is_empty());
        // NACK datagrams split at MTU and at the u16 count ceiling.
        let seqs: Vec<u32> = (0..2000).step_by(2).collect();
        let dgrams = build_nack_datagrams(&seqs, 372);
        assert!(dgrams.iter().all(|d| d[0] == 0xA0 && d.len() <= 372));
        let many: Vec<u32> = (0..140_000).step_by(2).collect();
        let dgrams = build_nack_datagrams(&many, usize::MAX);
        assert!(dgrams.len() >= 2);
        let total: usize = dgrams
            .iter()
            .map(|d| parse_ack_records(&d[1..]).len())
            .sum();
        assert_eq!(total, many.len());
        // Out-of-range reliability is masked to 3 bits, not overflow.
        let mut c = Connection::new(addr(), 1492, 0);
        let d = c.encapsulate(&[0x09, 1], 11);
        assert_eq!(d[0][4], 0x60);
        // Batch packet ceiling. BH-wave10: pre-validation
        // rejects the over-cap batch whole — nothing
        // dispatches ahead of the teardown it signals.
        let mut c = Connection::new(addr(), 1492, 0);
        let body: Vec<u8> = [1u8, 0x09].repeat(MAX_PACKETS_PER_BATCH + 100);
        let mut game = Vec::new();
        c.handle_batch(&body, &mut game, &mut DispatchBudget::default());
        assert!(game.is_empty());
        assert!(c.disconnected);
        // Over-long MOTD truncates to the u16 name length.
        let srv = server();
        let mut ping = vec![0x01];
        ping.extend_from_slice(&1i64.to_be_bytes());
        ping.extend_from_slice(&MAGIC);
        ping.extend_from_slice(&2i64.to_be_bytes());
        let pong = srv.handle_offline(&ping, addr(), &"x".repeat(70_000)).unwrap();
        assert_eq!(pong.len(), 35 + u16::MAX as usize);
    }

    #[test]
    fn bh_net_ack_seq_masked_and_nack_queue_capped() {
        // Seqs >= 2^24 mask onto their 24-bit wire value instead
        // of aliasing via LE24 truncation / duplicate records.
        assert_eq!(build_ack(&[0x100_0005, 5]), build_ack(&[5]));
        assert_eq!(
            build_nack_datagrams(&[0x100_0005, 5, 6], 372),
            build_nack_datagrams(&[5, 6], 372)
        );
        // Golden bytes for valid seqs are unchanged (see
        // exact_bytes_match_python).
        assert_eq!(
            build_ack(&[3, 4, 5]),
            vec![0xC0, 0, 1, 0, 3, 0, 0, 5, 0, 0]
        );
        // Repeated 2048-seq gaps before a tick cannot grow the
        // NACK queue past its cap.
        let mut c = Connection::new(addr(), 1492, 0);
        for k in 0..6u32 {
            c.handle_datagram(&client_frame(&[0x7F], k * 2049), 0.0);
        }
        assert_eq!(c.nack_queue.len(), MAX_NACK_QUEUE);
    }

    // -- BH-raknet ----------------------------------------------------

    #[test]
    fn bh_raknet_unacked_count_bound_evicts_oldest_and_signals() {
        let (mut a, _b) = pair(1492);
        for i in 0..MAX_UNACKED_DATAGRAMS + 10 {
            let out =
                a.encapsulate_batch_at(&[vec![0x2A, i as u8]], 0.0);
            // The datagram that crosses the bound is produced
            // and evicts seq 0; BH-wave5 teardown is terminal,
            // so every later attempt produces nothing (and
            // consumes no ordinal) instead of evicting further.
            if i <= MAX_UNACKED_DATAGRAMS {
                assert_eq!(out.len(), 1, "send {i}");
            } else {
                assert!(out.is_empty(), "send {i} after teardown");
            }
        }
        // Bound holds exactly; only the oldest was evicted,
        // seqs 1..=MAX_UNACKED_DATAGRAMS are retained.
        assert_eq!(a.unacked_count(), MAX_UNACKED_DATAGRAMS);
        assert!(!a.unacked.contains_key(&0));
        assert!(a.unacked.contains_key(&1));
        assert!(a
            .unacked
            .contains_key(&(MAX_UNACKED_DATAGRAMS as u32)));
        assert!(!a
            .unacked
            .contains_key(&((MAX_UNACKED_DATAGRAMS + 1) as u32)));
        assert_eq!(
            a.next_send_ordinal(),
            (MAX_UNACKED_DATAGRAMS + 1) as u64
        );
        assert!(a.unacked_bytes() <= MAX_UNACKED_BYTES);
        assert_eq!(a.drain_loss_signals().dropped_datagrams, 1);
        // Overflow signals teardown exactly once, however many
        // further sends are attempted past the bound.
        assert!(a.disconnected);
        assert_eq!(a.drain_events(), vec![ConnectionEvent::Disconnected]);
        assert!(a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0).is_empty());
        assert!(a.drain_events().is_empty());
        assert_eq!(a.unacked_count(), MAX_UNACKED_DATAGRAMS);
        // ACKing everything retained zeroes the byte accounting.
        let seqs: Vec<u32> = a.unacked.keys().copied().collect();
        for ack in build_ack_datagrams(&seqs, 1400) {
            a.handle_datagram(&ack, 1.0);
        }
        assert_eq!(a.unacked_count(), 0);
        assert_eq!(a.unacked_bytes(), 0);
    }

    #[test]
    fn bh_raknet_unacked_byte_bound_and_accounting() {
        let mut c = Connection::new(addr(), 1492, 0);
        // 1 MiB entries: byte cap binds well before count cap.
        for seq in 0..12u32 {
            c.retain_unacked(
                seq,
                Unacked {
                    sent_at: seq as f64,
                    data: vec![0u8; 1024 * 1024],
                    retries: 0,
                    ordinal: seq as u64,
                    nack_pending: false,
                },
            );
        }
        assert_eq!(c.unacked_bytes(), MAX_UNACKED_BYTES);
        assert_eq!(c.unacked_count(), 8);
        assert!(!c.unacked.contains_key(&0)); // oldest evicted
        assert!(c.unacked.contains_key(&11));
        assert!(c.disconnected);
        // Seq collision replaces, accounting stays exact.
        c.retain_unacked(
            11,
            Unacked {
                sent_at: 99.0,
                data: vec![0u8; 100],
                retries: 0,
                ordinal: 11,
                nack_pending: false,
            },
        );
        assert_eq!(c.unacked_count(), 8);
        assert_eq!(
            c.unacked_bytes(),
            MAX_UNACKED_BYTES - 1024 * 1024 + 100
        );
        // Take path subtracts exactly, and only once.
        assert!(c.take_unacked(11).is_some());
        assert_eq!(c.unacked_bytes(), MAX_UNACKED_BYTES - 1024 * 1024);
        assert!(c.take_unacked(11).is_none());
        assert_eq!(c.unacked_bytes(), MAX_UNACKED_BYTES - 1024 * 1024);
    }

    #[test]
    fn bh_raknet_nack_remainder_expedited_to_tick() {
        let (mut a, _b) = pair(1492);
        for i in 0..100u8 {
            a.encapsulate_batch_at(&[vec![0x2A, i]], 0.0);
        }
        // NACK all 100 well before any timeout: 64 immediate,
        // the other 36 expedited — next tick resends them
        // without waiting out the 2s backoff.
        let nack = build_nack(&(0..100).collect::<Vec<_>>());
        a.handle_datagram(&nack, 0.1);
        assert_eq!(a.take_outgoing().len(), MAX_RESEND_PER_TICK);
        let ticked = a.tick(0.15);
        assert_eq!(ticked.len(), 100 - MAX_RESEND_PER_TICK);
        assert_eq!(a.unacked_count(), 100);
        // Expedited flags consumed: an immediate re-tick resends
        // nothing (backoff ages have not elapsed).
        assert!(a.tick(0.2).is_empty());
    }

    #[test]
    fn bh_raknet_nack_immediate_budget_per_second() {
        let (mut a, _b) = pair(1492);
        for i in 0..320u32 {
            a.encapsulate_batch_at(&[vec![0x2A, i as u8]], 0.0);
        }
        // Five NACK datagrams naming 64 fresh seqs each, all in
        // one window: first four spend the 256 budget, fifth
        // gets no immediate resends (expedited instead).
        for chunk in 0..5u32 {
            let seqs: Vec<u32> =
                (chunk * 64..chunk * 64 + 64).collect();
            a.handle_datagram(&build_nack(&seqs), 0.1);
            let immediate = a.take_outgoing().len();
            if chunk < 4 {
                assert_eq!(immediate, MAX_RESEND_PER_TICK);
            } else {
                assert_eq!(immediate, 0);
            }
        }
        // Budget-exhausted seqs still recover via tick, capped.
        let ticked = a.tick(0.15);
        assert_eq!(ticked.len(), MAX_RESEND_PER_TICK);
        // Next window: immediate NACK resends work again.
        let seq = read_le24(&ticked[0], 1).unwrap();
        a.handle_datagram(&build_nack(&[seq]), 1.2);
        assert_eq!(a.take_outgoing().len(), 1);
    }

    #[test]
    fn bh_raknet_backoff_gives_up_and_signals_once() {
        let (mut a, _b) = pair(1492);
        a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        let mut now = 0.0;
        let mut resends = 0;
        // Each expiry resends until the retry cap; the next
        // expiry drops the datagram and signals disconnected.
        for retries in 0..=MAX_RESEND_RETRIES {
            now += resend_delay_secs(retries) + 0.1;
            resends += a.tick(now).len();
        }
        assert_eq!(resends, MAX_RESEND_RETRIES as usize);
        assert_eq!(a.unacked_count(), 0);
        assert_eq!(a.unacked_bytes(), 0);
        assert!(a.disconnected);
        assert_eq!(a.drain_events(), vec![ConnectionEvent::Disconnected]);
        // Nothing left to resend or re-signal, ever.
        assert!(a.tick(now + 1000.0).is_empty());
        assert!(a.drain_events().is_empty());
        // NACK path gives up the same way instead of resending.
        let (mut a, _b) = pair(1492);
        a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        a.unacked.get_mut(&0).unwrap().retries = MAX_RESEND_RETRIES;
        a.handle_datagram(&build_nack(&[0]), 0.1);
        assert!(a.take_outgoing().is_empty());
        assert_eq!(a.unacked_count(), 0);
        assert_eq!(a.drain_events(), vec![ConnectionEvent::Disconnected]);
    }

    #[test]
    fn bh_raknet_unacked_bytes_track_ack_nack_tick() {
        let (mut a, _b) = pair(1492);
        let mut lens = Vec::new();
        for i in 0..3u8 {
            let d = a.encapsulate_batch_at(&[vec![0x2A, i]], 0.0);
            lens.push(d[0].len());
        }
        assert_eq!(a.unacked_bytes(), lens.iter().sum::<usize>());
        // ACK one: bytes drop by exactly its length.
        a.handle_datagram(&build_ack(&[0]), 0.1);
        assert_eq!(a.unacked_bytes(), lens[1] + lens[2]);
        // NACK one: resent under fresh seq, same retained bytes.
        a.handle_datagram(&build_nack(&[1]), 0.1);
        assert_eq!(a.take_outgoing().len(), 1);
        assert_eq!(a.unacked_bytes(), lens[1] + lens[2]);
        // Timeout resend of the last original: bytes unchanged,
        // and the accounting equals the retained sum.
        assert_eq!(a.tick(2.1).len(), 1);
        assert_eq!(a.unacked_bytes(), lens[1] + lens[2]);
        assert_eq!(
            a.unacked_bytes(),
            a.unacked.values().map(|u| u.data.len()).sum::<usize>()
        );
    }

    #[test]
    fn bh_raknet_pending_outgoing_capped() {
        let mut c = Connection::new(addr(), 1492, 0);
        c.emit(vec![vec![0x80]; MAX_PENDING_OUTGOING + 10]);
        assert_eq!(c.pending_outgoing.len(), MAX_PENDING_OUTGOING);
        assert_eq!(c.take_outgoing().len(), MAX_PENDING_OUTGOING);
    }

    #[test]
    fn bh_raknet_loss_signals_ack_nack_timeout_exact() {
        use crate::perf::TransportEvent;
        let (mut a, _b) = pair(1492);
        let mut lens = Vec::new();
        for i in 0..3u8 {
            let d = a.encapsulate_batch_at(&[vec![0x2A, i]], 0.0);
            lens.push(d[0].len() as u64);
        }
        // First transmissions are not loss and not ACK progress.
        assert!(a.pending_loss_signals().is_empty());
        // ACK seq 0 twice plus an unknown seq: counted once,
        // exact bytes, no window-credit inflation.
        a.handle_datagram(&build_ack(&[0, 0, 999]), 0.1);
        let s = a.drain_loss_signals();
        assert_eq!(s.acked_datagrams, 1);
        assert_eq!(s.acked_bytes, lens[0]);
        assert_eq!(
            s.transport_events(),
            [
                Some(TransportEvent::Acked {
                    bytes: lens[0] as usize
                }),
                None,
                None,
            ]
        );
        // Drain resets; peek does not.
        assert!(a.drain_loss_signals().is_empty());
        // NACK seq 1 (plus unknown seq): one NACK resend signal.
        a.handle_datagram(&build_nack(&[1, 999]), 0.1);
        assert_eq!(a.take_outgoing().len(), 1);
        let s = a.pending_loss_signals();
        assert_eq!(s.nack_resent_datagrams, 1);
        assert_eq!(s.nack_resent_bytes, lens[1]);
        assert_eq!(s.timeout_resent_datagrams, 0);
        assert_eq!(a.drain_loss_signals(), s);
        // Seq 2 expires on the timer: timeout signal, distinct
        // from the NACK kind perf halves on. The NACK resent
        // copy (retries=1, 4s backoff) does not also expire.
        assert_eq!(a.tick(2.1).len(), 1);
        let s = a.drain_loss_signals();
        assert_eq!(s.timeout_resent_datagrams, 1);
        assert_eq!(s.timeout_resent_bytes, lens[2]);
        assert_eq!(s.nack_resent_datagrams, 0);
        assert_eq!(
            s.transport_events(),
            [
                None,
                None,
                Some(TransportEvent::TimeoutResent {
                    bytes: lens[2] as usize
                }),
            ]
        );
        assert_eq!(s.dropped_datagrams, 0);
    }

    #[test]
    fn bh_raknet_loss_signals_nack_remainder_not_timeout() {
        // The tick-expedited NACK remainder must stay NACK
        // loss: perf floors its window on TimeoutResent but
        // only halves on NackResent, so misclassifying the
        // remainder would punish ordinary loss as a stall.
        let (mut a, _b) = pair(1492);
        let mut total = 0u64;
        for i in 0..100u8 {
            let d = a.encapsulate_batch_at(&[vec![0x2A, i]], 0.0);
            total += d[0].len() as u64;
        }
        a.handle_datagram(
            &build_nack(&(0..100).collect::<Vec<_>>()),
            0.1,
        );
        assert_eq!(a.take_outgoing().len(), MAX_RESEND_PER_TICK);
        let s = a.drain_loss_signals();
        assert_eq!(
            s.nack_resent_datagrams,
            MAX_RESEND_PER_TICK as u64
        );
        assert_eq!(a.tick(0.15).len(), 100 - MAX_RESEND_PER_TICK);
        let s = a.drain_loss_signals();
        assert_eq!(
            s.nack_resent_datagrams,
            (100 - MAX_RESEND_PER_TICK) as u64
        );
        assert_eq!(s.timeout_resent_datagrams, 0);
        // Byte total across both drains is every datagram once.
        assert!(s.nack_resent_bytes < total);
    }

    #[test]
    fn bh_raknet_loss_signals_give_up_is_dropped_not_resent() {
        // Retry exhaustion drops without resending: terminal
        // loss for QA, no perf resend event, disconnect as
        // before. Both the NACK and timeout paths.
        let (mut a, _b) = pair(1492);
        let d = a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        a.unacked.get_mut(&0).unwrap().retries = MAX_RESEND_RETRIES;
        a.handle_datagram(&build_nack(&[0]), 0.1);
        assert!(a.take_outgoing().is_empty());
        let s = a.drain_loss_signals();
        assert_eq!(s.dropped_datagrams, 1);
        assert_eq!(s.dropped_bytes, d[0].len() as u64);
        assert_eq!(s.nack_resent_datagrams, 0);
        assert_eq!(s.transport_events(), [None, None, None]);

        let (mut a, _b) = pair(1492);
        let d = a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        a.unacked.get_mut(&0).unwrap().retries = MAX_RESEND_RETRIES;
        assert!(a.tick(100.0).is_empty());
        let s = a.drain_loss_signals();
        assert_eq!(s.dropped_datagrams, 1);
        assert_eq!(s.dropped_bytes, d[0].len() as u64);
        assert_eq!(s.timeout_resent_datagrams, 0);
    }

    #[test]
    fn bh_raknet_resend_releases_ordered_batches_adjacent() {
        // HeavyGate audit pin: gate spacing is wire spacing of
        // first sends, not delivery spacing. Heavy A sent at
        // t=0, heavy B a full stagger later; one lost split
        // part of A holds B in the order buffer, and the
        // missing part's arrival (the resend) delivers A and
        // B in the same call — client-observed gap ~0.
        let (mut a, mut b) = pair(400); // small MTU forces splits
        let heavy_a: Vec<u8> =
            (0..3000u32).map(|i| (i % 251) as u8).collect();
        let heavy_b: Vec<u8> =
            (0..2000u32).map(|i| (i % 241) as u8).collect();
        let da = a.encapsulate_batch_at(&[heavy_a.clone()], 0.0);
        let db = a.encapsulate_batch_at(&[heavy_b.clone()], 5.0);
        assert!(da.len() > 1 && db.len() > 1);
        // All of B, all of A except its last part: nothing is
        // deliverable, B included.
        let mut got = Vec::new();
        for d in &db {
            got.extend(b.handle_datagram(d, 5.1));
        }
        for d in &da[..da.len() - 1] {
            got.extend(b.handle_datagram(d, 5.1));
        }
        assert!(got.is_empty(), "B must wait behind incomplete A");
        // The resent part completes A and releases B with it.
        let got = b.handle_datagram(da.last().unwrap(), 5.2);
        assert_eq!(got, vec![heavy_a, heavy_b]);
    }

    /// Marker byte of a `vec![0x2A, i]` batch datagram:
    /// frame-set(4) + enc header(10) + 0xFE + len + 0x2A.
    fn marker(d: &[u8]) -> u8 {
        d[17]
    }

    #[test]
    fn bh_raknet_nack_resends_oldest_first_under_cap() {
        // Peer records in reverse order (plus a duplicate and
        // an unknown seq): the immediate budget must still go
        // to the oldest datagrams — record order would defer
        // the earliest-order one blocking delivery behind the
        // cap — and duplicates/unknowns consume no budget.
        let (mut a, _b) = pair(1492);
        for i in 0..100u8 {
            a.encapsulate_batch_at(&[vec![0x2A, i]], 0.0);
        }
        let mut seqs: Vec<u32> = (0..100).rev().collect();
        seqs.push(0); // duplicate
        seqs.push(9999); // unknown
        let mut nack = vec![0xA0];
        nack.extend_from_slice(&(seqs.len() as u16).to_be_bytes());
        for seq in &seqs {
            nack.push(1); // single record, order preserved
            nack.extend_from_slice(&seq.to_le_bytes()[..3]);
        }
        a.handle_datagram(&nack, 0.1);
        let immediate = a.take_outgoing();
        assert_eq!(immediate.len(), MAX_RESEND_PER_TICK);
        let markers: Vec<u8> = immediate.iter().map(|d| marker(d)).collect();
        assert_eq!(markers, (0..MAX_RESEND_PER_TICK as u8).collect::<Vec<_>>());
        // Remainder expedited to tick, still oldest-first.
        let ticked = a.tick(0.15);
        let markers: Vec<u8> = ticked.iter().map(|d| marker(d)).collect();
        assert_eq!(
            markers,
            (MAX_RESEND_PER_TICK as u8..100).collect::<Vec<_>>()
        );
    }

    #[test]
    fn bh_raknet_tick_resend_order_survives_seq_wrap() {
        // Same-timestamp burst straddling the 24-bit seq wrap:
        // BTree seq order is [0, 0xFF_FFFE, 0xFF_FFFF], so
        // sent_at/seq ordering resent marker 2 first. Ordinal
        // order is first-send order.
        let (mut a, _b) = pair(1492);
        a.send_seq = 0xFF_FFFE;
        for i in 0..3u8 {
            a.encapsulate_batch_at(&[vec![0x2A, i]], 0.0);
        }
        let resent = a.tick(2.1);
        let markers: Vec<u8> = resent.iter().map(|d| marker(d)).collect();
        assert_eq!(markers, vec![0, 1, 2]);
    }

    #[test]
    fn bh_raknet_heavy_ordinal_range_tracks_ack_across_resend() {
        // The HeavyGate primitive: snapshot ordinals around
        // heavy A; the range stays unacked across a NACK
        // resend (fresh seq, same ordinal), an ACK of the
        // original seq does not clear the resent copy, and
        // only ACKing the resent seq clears the range.
        let (mut a, _b) = pair(1492);
        let before = a.next_send_ordinal();
        let da = a.encapsulate_batch_at(&[vec![0x2A, 7]], 0.0);
        let after = a.next_send_ordinal();
        assert!(a.has_unacked_between(before, after));
        assert!(!a.has_unacked_between(0, before));
        assert!(!a.has_unacked_between(after, after + 10));
        let orig_seq = read_le24(&da[0], 1).unwrap();
        a.handle_datagram(&build_nack(&[orig_seq]), 0.1);
        let resent = a.take_outgoing();
        assert_eq!(resent.len(), 1);
        let resent_seq = read_le24(&resent[0], 1).unwrap();
        assert_ne!(resent_seq, orig_seq);
        assert!(a.has_unacked_between(before, after));
        // Stale ACK for the pre-resend seq clears nothing.
        a.handle_datagram(&build_ack(&[orig_seq]), 0.2);
        assert!(a.has_unacked_between(before, after));
        assert_eq!(a.unacked_count(), 1);
        a.handle_datagram(&build_ack(&[resent_seq]), 0.3);
        assert!(!a.has_unacked_between(before, after));
        assert_eq!(a.unacked_count(), 0);
    }

    #[test]
    fn bh_raknet_first_send_never_overtakes_queued_resend() {
        // Return-value mode: a NACK resend queued by
        // handle_datagram must precede the next heavy first
        // send in the returned datagrams, even if the caller
        // encapsulates before draining take_outgoing.
        let (mut a, _b) = pair(1492);
        let da = a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        let seq = read_le24(&da[0], 1).unwrap();
        a.handle_datagram(&build_nack(&[seq]), 0.1);
        assert_eq!(a.pending_outgoing.len(), 1);
        let queued_resend = a.pending_outgoing[0].clone();
        let out = a.encapsulate_batch_at(&[vec![0x2A, 2]], 5.0);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], queued_resend);
        assert_eq!(marker(&out[1]), 2);
        assert!(a.take_outgoing().is_empty());
    }

    #[test]
    fn bh_raknet_ack_cutoff_covers_earlier_ordered_gap() {
        // HeavyGate ACK hold (docs/HEAVYGATE_ACK.md §3.1/§7.7-8):
        // ACKing every split part of heavy A is not enough
        // while an earlier chunk datagram is still unacked —
        // A sits in the client's order buffer behind it, so
        // the cutoff (0..A.end) must stay Pending even though
        // A's own range reads Acked. Partial ACK of A's parts
        // likewise never clears either scope.
        let (mut a, _b) = pair(400); // small MTU forces splits
        // Empty batch: empty range, vacuously Acked live.
        let (none, empty) =
            a.encapsulate_batch_at_with_ordinal_range::<Vec<u8>>(&[], 0.0);
        assert!(none.is_empty() && empty.is_empty());
        assert_eq!(a.ack_state_before(empty.cutoff()), OrdinalAckState::Acked);

        let chunk = a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        assert_eq!(chunk.len(), 1);
        let (heavy, range) = a.encapsulate_batch_at_with_ordinal_range(
            &[vec![0x2Au8; 3000]],
            0.0,
        );
        assert!(heavy.len() > 1);
        assert_eq!(range.start, 1);
        assert_eq!(range.end, 1 + heavy.len() as u64);
        assert_eq!(range.cutoff(), range.end);
        assert_eq!(a.oldest_unacked_ordinal(), Some(0));
        assert_eq!(
            a.unacked_between_count(range.start, range.end),
            heavy.len()
        );
        assert_eq!(
            a.ack_state_before(range.cutoff()),
            OrdinalAckState::Pending
        );
        // A future cutoff cannot be ACKed before first send.
        assert_eq!(
            a.ack_state_before(range.end + 1),
            OrdinalAckState::Pending
        );

        // ACK all but one split part: still Pending.
        for d in &heavy[..heavy.len() - 1] {
            let seq = read_le24(d, 1).unwrap();
            a.handle_datagram(&build_ack(&[seq]), 0.1);
        }
        assert_eq!(
            a.ack_state_for_range(range),
            OrdinalAckState::Pending
        );
        // ACK the last part: A's range clears, cutoff does
        // not (earlier chunk still missing).
        let seq = read_le24(heavy.last().unwrap(), 1).unwrap();
        a.handle_datagram(&build_ack(&[seq]), 0.2);
        assert_eq!(a.ack_state_for_range(range), OrdinalAckState::Acked);
        assert_eq!(
            a.ack_state_before(range.cutoff()),
            OrdinalAckState::Pending
        );
        assert_eq!(a.oldest_unacked_ordinal(), Some(0));
        // ACK the chunk: cutoff finally clears.
        let seq = read_le24(&chunk[0], 1).unwrap();
        a.handle_datagram(&build_ack(&[seq]), 0.3);
        assert_eq!(
            a.ack_state_before(range.cutoff()),
            OrdinalAckState::Acked
        );
        assert_eq!(a.oldest_unacked_ordinal(), None);
        assert_eq!(a.unacked_between_count(0, range.end), 0);
        // Disconnect after the fact revokes the proof:
        // fail closed, never stamp ACK-clear on a dead conn.
        a.disconnected = true;
        assert_eq!(
            a.ack_state_before(range.cutoff()),
            OrdinalAckState::Unrecoverable
        );
    }

    #[test]
    fn bh_raknet_ack_state_give_up_is_unrecoverable_not_acked() {
        // A range cleared by resend give-up has no unacked
        // entries left, so has_unacked_between reads false —
        // ack_state_* must still refuse to call it Acked.
        let (mut a, _b) = pair(1492);
        let (_d, range) = a.encapsulate_batch_at_with_ordinal_range(
            &[vec![0x2A, 1]],
            0.0,
        );
        assert_eq!(
            a.ack_state_before(range.cutoff()),
            OrdinalAckState::Pending
        );
        a.unacked.get_mut(&0).unwrap().retries = MAX_RESEND_RETRIES;
        assert!(a.tick(100.0).is_empty());
        assert!(!a.has_unacked_between(range.start, range.end));
        assert_eq!(
            a.ack_state_before(range.cutoff()),
            OrdinalAckState::Unrecoverable
        );
        assert!(a.disconnected);
    }

    #[test]
    fn bh_raknet_seq_collision_signals_unrecoverable() {
        // 24-bit seq wrap replacing a still-unacked entry
        // drops its ordered payload; that must signal like
        // overflow/give-up, not silently clear the ordinal
        // range (the HeavyGate false-clear hole).
        let mut c = Connection::new(addr(), 1492, 0);
        c.send_ordinal = 2;
        c.retain_unacked(
            7,
            Unacked {
                sent_at: 0.0,
                data: vec![0u8; 10],
                retries: 0,
                ordinal: 0,
                nack_pending: false,
            },
        );
        assert_eq!(c.ack_state_before(1), OrdinalAckState::Pending);
        assert!(!c.disconnected);
        c.retain_unacked(
            7,
            Unacked {
                sent_at: 1.0,
                data: vec![0u8; 10],
                retries: 0,
                ordinal: 1,
                nack_pending: false,
            },
        );
        assert!(!c.has_unacked_between(0, 1));
        assert_eq!(
            c.ack_state_before(1),
            OrdinalAckState::Unrecoverable
        );
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);
        assert_eq!(c.drain_loss_signals().dropped_datagrams, 1);
        // Byte accounting stays exact across the replacement.
        assert_eq!(c.unacked_bytes(), 10);
        assert_eq!(c.unacked_count(), 1);
    }

    #[test]
    fn bh_raknet_channel_loss_signals_teardown_once() {
        // Channel loss used to set only the disconnected
        // flag: ack_state failed closed, but drain_events
        // stayed empty and the session never tore down.
        // Every terminal cause now queues exactly one
        // Disconnected, teardown_pending tracks the undrained
        // event, and no second cause re-queues it.
        let (out_tx, out_rx) = flume::unbounded();
        let (game_tx, _game_rx) = flume::unbounded();
        drop(out_rx);
        let mut c =
            Connection::with_channels(addr(), 1492, 0, out_tx, game_tx);
        assert!(!c.teardown_pending());
        c.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        assert!(c.disconnected);
        assert!(c.teardown_pending());
        assert_eq!(
            c.ack_state_before(c.next_send_ordinal()),
            OrdinalAckState::Unrecoverable
        );
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);
        assert!(!c.teardown_pending());
        // Sticky flag, no re-signal, tick resends nothing.
        assert!(c.disconnected);
        assert!(c.tick(1000.0).is_empty());
        assert!(c.drain_events().is_empty());
    }

    #[test]
    fn bh_raknet_lost_ack_teardown_terminal_for_resends() {
        // Lost-ACK give-up on tick: teardown_pending is the
        // Tick-branch drain signal, remaining expired
        // datagrams are not resent behind the give-up, a
        // later NACK resends nothing, and a late ACK drains
        // accounting without resurrecting an ACK-clear.
        let (mut a, _b) = pair(1492);
        let (_d, range) = a.encapsulate_batch_at_with_ordinal_range(
            &[vec![0x2A, 1], vec![0x2A, 2]],
            0.0,
        );
        // Two batches would be one datagram; force a second
        // retained datagram behind the give-up entry.
        a.encapsulate_batch_at(&[vec![0x2A, 3]], 0.0);
        assert_eq!(a.unacked_count(), 2);
        a.unacked.get_mut(&0).unwrap().retries = MAX_RESEND_RETRIES;
        assert!(a.tick(100.0).is_empty());
        assert!(a.teardown_pending());
        assert_eq!(a.unacked_count(), 1);
        assert_eq!(
            a.ack_state_before(range.cutoff()),
            OrdinalAckState::Unrecoverable
        );
        // NACK for the survivor: no resend after teardown.
        a.handle_datagram(&build_nack(&[1]), 101.0);
        assert!(a.take_outgoing().is_empty());
        assert_eq!(a.unacked_count(), 1);
        // Late ACK clears accounting, never the verdict,
        // and mints no perf Acked credit for the dead
        // session (the give-up drop is the only signal).
        a.handle_datagram(&build_ack(&[1]), 102.0);
        assert_eq!(a.unacked_count(), 0);
        let signals = a.drain_loss_signals();
        assert_eq!(signals.acked_datagrams, 0);
        assert_eq!(signals.acked_bytes, 0);
        assert_eq!(signals.dropped_datagrams, 1);
        assert_eq!(
            signals.transport_events(),
            [None, None, None]
        );
        assert_eq!(
            a.ack_state_before(range.cutoff()),
            OrdinalAckState::Unrecoverable
        );
        assert_eq!(a.drain_events(), vec![ConnectionEvent::Disconnected]);
        assert!(!a.teardown_pending());
        assert!(a.tick(200.0).is_empty());
        assert!(a.drain_events().is_empty());
    }
    #[test]
    fn bh_wave5_terminal_latch_never_fake_ack_clear() {
        // Clearing the pub `disconnected` flag after teardown
        // must not resurrect the connection or flip a proven
        // ACK back into a HeavyGate clear on a dead session.
        let (mut a, _b) = pair(1492);
        let (d, range) = a.encapsulate_batch_at_with_ordinal_range(
            &[vec![0x2A, 1]],
            0.0,
        );
        let seq = read_le24(&d[0], 1).unwrap();
        a.handle_datagram(&build_ack(&[seq]), 0.1);
        assert_eq!(
            a.ack_state_before(range.cutoff()),
            OrdinalAckState::Acked
        );
        a.handle_datagram(&client_frame(&[0x15], 0), 0.2);
        assert!(a.teardown_pending());
        a.disconnected = false; // caller tries to resurrect
        assert_eq!(
            a.ack_state_before(range.cutoff()),
            OrdinalAckState::Unrecoverable
        );
        // Encapsulating into the dead session: no datagrams,
        // no ordinal consumed, empty range still refuses to
        // read as a vacuous Acked clear.
        let ord = a.next_send_ordinal();
        let (out, dead_range) = a
            .encapsulate_batch_at_with_ordinal_range(
                &[vec![0x2A, 2]],
                0.3,
            );
        assert!(out.is_empty() && dead_range.is_empty());
        assert_eq!(a.next_send_ordinal(), ord);
        assert_eq!(
            a.ack_state_before(dead_range.cutoff()),
            OrdinalAckState::Unrecoverable
        );
        assert!(a.encapsulate(&[0x00], 0).is_empty());
        assert_eq!(a.drain_events(), vec![ConnectionEvent::Disconnected]);
        assert!(a.drain_events().is_empty());

        // A caller setting the pub flag directly queues no
        // event by itself; the next mutating entry point
        // converts it to the exactly-once teardown signal.
        let mut c = Connection::new(addr(), 1492, 0);
        c.disconnected = true;
        assert!(!c.teardown_pending());
        assert_eq!(c.ack_state_before(0), OrdinalAckState::Unrecoverable);
        c.tick(1.0);
        assert!(c.teardown_pending());
        c.disconnected = false;
        assert_eq!(c.ack_state_before(0), OrdinalAckState::Unrecoverable);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);
    }

    #[test]
    fn bh_wave5_frame_after_teardown_dropped_unacked() {
        // After 0x15: later frame-sets dispatch nothing, queue
        // no ACK (no receipt claim for a discarded payload),
        // refresh no last_seen; tick emits only the honest
        // ACK flush, dropping queued pongs and gap NACKs.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut ping = vec![0x00];
        ping.extend_from_slice(&7i64.to_be_bytes());
        c.handle_datagram(&client_frame(&ping, 0), 5.0);
        assert_eq!(c.pending_outgoing.len(), 1); // queued pong
        c.handle_datagram(&client_frame(&[0x15], 1), 6.0);
        assert!(c.disconnected);
        let ack_queued = c.ack_queue.len();
        c.nack_queue.insert(99);
        let game = c.handle_datagram(
            &client_frame(&[0xFE, 2, 0x0A, 1], 2),
            20.0,
        );
        assert!(game.is_empty());
        assert_eq!(c.ack_queue.len(), ack_queued);
        assert_eq!(c.last_seen, 6.0);
        assert!(c.take_outgoing().is_empty()); // pong dropped
        let out = c.tick(21.0);
        assert!(!out.is_empty());
        assert!(out.iter().all(|d| d[0] == 0xC0)); // ACKs only
        assert!(c.nack_queue.is_empty());
        assert!(c.flush_nacks().is_empty());

        // Same datagram: 0x15 first ends it, the batch behind
        // it in the same frame-set is not dispatched.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut d = vec![0x80, 0, 0, 0];
        for payload in [&[0x15][..], &[0xFE, 2, 0x0A, 1][..]] {
            d.push(0); // reliability 0
            d.extend_from_slice(
                &((payload.len() * 8) as u16).to_be_bytes(),
            );
            d.extend_from_slice(payload);
        }
        assert!(c.handle_datagram(&d, 0.0).is_empty());
        assert!(c.disconnected);
    }

    #[test]
    fn bh_wave5_duplicate_0x13_connected_once_truncated_no_refresh() {
        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(&client_frame(&[0x13], 0), 1.0);
        c.handle_datagram(&client_frame(&[0x13], 1), 2.0);
        // Ping reply each time, Connected event only once.
        assert_eq!(c.take_outgoing().len(), 2);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Connected]);

        // Truncated ACK / frame-set garbage refreshes nothing;
        // a well-formed empty ACK still counts as liveness.
        c.last_seen = 3.0;
        c.handle_datagram(&[0xC0], 50.0);
        c.handle_datagram(&[0x80, 0], 51.0);
        assert_eq!(c.last_seen, 3.0);
        c.handle_datagram(&build_ack(&[]), 52.0);
        assert_eq!(c.last_seen, 52.0);
    }

    #[test]
    fn bh_raknet_terminal_mid_batch_stops_production() {
        // Overflow tripped mid-heavy (split parts + later
        // 32KB groups still to go): the triggering datagram
        // is produced (pinned), then production stops.
        // Before, every remaining part/group was still
        // encapsulated, each evicting another oldest unacked
        // entry and bursting onto the wire behind the
        // queued Disconnected — tick/NACK already broke on
        // terminal, encapsulation did not.
        fn near_cap() -> Connection {
            let mut c = Connection::new(addr(), 400, 0);
            for seq in 0..(MAX_UNACKED_DATAGRAMS as u32 - 1) {
                c.retain_unacked(
                    seq,
                    Unacked {
                        sent_at: 0.0,
                        data: vec![0u8; 10],
                        retries: 0,
                        ordinal: seq as u64,
                        nack_pending: false,
                    },
                );
            }
            assert!(!c.disconnected);
            assert_eq!(c.unacked_count(), MAX_UNACKED_DATAGRAMS - 1);
            c.send_seq = 10_000; // clear of the prefilled keys
            c.send_ordinal = (MAX_UNACKED_DATAGRAMS - 1) as u64;
            c
        }

        // Multi-group batch of split heavies: part 1 fills
        // the cap, part 2 crosses it (evict + terminal),
        // the ~90 remaining parts and later groups never
        // exist and consume no ordinals.
        let mut c = near_cap();
        let packets: Vec<Vec<u8>> =
            (0..9).map(|_| vec![0x2Au8; 8000]).collect();
        let (out, range) =
            c.encapsulate_batch_at_with_ordinal_range(&packets, 0.0);
        assert_eq!(out.len(), 2);
        assert_eq!(range.end, range.start + 2);
        assert!(c.disconnected && c.teardown_pending());
        assert_eq!(c.unacked_count(), MAX_UNACKED_DATAGRAMS);
        assert_eq!(c.drain_loss_signals().dropped_datagrams, 1);
        assert_eq!(
            c.ack_state_before(range.cutoff()),
            OrdinalAckState::Unrecoverable
        );
        let ord = c.next_send_ordinal();
        assert!(c.encapsulate_batch_at(&packets, 1.0).is_empty());
        assert_eq!(c.next_send_ordinal(), ord);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);

        // Same stop on the single-payload split path.
        let mut c = near_cap();
        let out = c.encapsulate(&vec![0x2Au8; 3000], RELIABLE_ORDERED);
        assert_eq!(out.len(), 2);
        assert!(c.disconnected);
        assert_eq!(c.drain_loss_signals().dropped_datagrams, 1);
    }

    #[test]
    fn bh_raknet_h1_mid_batch_teardown_pending_never_escapes() {
        // H1: overflow tripped mid-batch stopped production
        // (see the test above), but `deliver` then prepended
        // the queued pre-teardown resends/pongs in
        // `pending_outgoing` and flushed them behind the
        // queued Disconnected — escaping the drop
        // take_outgoing/tick/attach_channels apply. Only
        // the pinned triggering datagrams may leave.
        fn near_cap(c: &mut Connection) {
            for seq in 0..(MAX_UNACKED_DATAGRAMS as u32 - 1) {
                c.retain_unacked(
                    seq,
                    Unacked {
                        sent_at: 0.0,
                        data: vec![0u8; 10],
                        retries: 0,
                        ordinal: seq as u64,
                        nack_pending: false,
                    },
                );
            }
            assert!(!c.disconnected);
            c.send_seq = 10_000; // clear of the prefilled keys
            c.send_ordinal = (MAX_UNACKED_DATAGRAMS - 1) as u64;
            // Queued pre-teardown resend/pong marker.
            c.pending_outgoing.push(vec![0x80, 0xEE, 0xEE, 0xEE]);
        }
        let packets: Vec<Vec<u8>> =
            (0..9).map(|_| vec![0x2Au8; 8000]).collect();

        // Return-value mode: marker not in the returned vec.
        let mut c = Connection::new(addr(), 400, 0);
        near_cap(&mut c);
        let out = c.encapsulate_batch_at(&packets, 0.0);
        assert!(c.disconnected && c.teardown_pending());
        assert_eq!(out.len(), 2); // triggering datagrams only
        assert!(out.iter().all(|d| d[1] != 0xEE));
        assert!(c.pending_outgoing.is_empty());
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);

        // Channel mode: marker never reaches the wire channel.
        let (out_tx, out_rx) = flume::unbounded();
        let (game_tx, _game_rx) = flume::unbounded();
        let mut c =
            Connection::with_channels(addr(), 400, 0, out_tx, game_tx);
        near_cap(&mut c);
        assert!(c.encapsulate_batch_at(&packets, 0.0).is_empty());
        assert!(c.disconnected && c.teardown_pending());
        let mut sent = Vec::new();
        while let Ok(d) = out_rx.try_recv() {
            sent.push(d);
        }
        assert_eq!(sent.len(), 2);
        assert!(sent.iter().all(|d| d[1] != 0xEE));
        assert!(c.pending_outgoing.is_empty());
    }

    #[test]
    fn bh_raknet_inverted_ack_range_never_acked() {
        // A hand-built inverted range contains no datagrams,
        // so the unacked scan alone read it as vacuously
        // Acked — a HeavyGate clear for a heavy never sent.
        // Fail closed as Pending; a legit empty range on a
        // live connection still reads Acked.
        let (mut a, _b) = pair(1492);
        let d = a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        let seq = read_le24(&d[0], 1).unwrap();
        a.handle_datagram(&build_ack(&[seq]), 0.1);
        assert_eq!(a.ack_state_before(1), OrdinalAckState::Acked);
        assert_eq!(a.ack_state_between(1, 1), OrdinalAckState::Acked);
        assert_eq!(a.ack_state_between(5, 3), OrdinalAckState::Pending);
        assert_eq!(
            a.ack_state_for_range(SendOrdinalRange { start: 5, end: 3 }),
            OrdinalAckState::Pending
        );
    }

    #[test]
    fn bh_raknet_incomplete_frame_set_not_acked_nacked() {
        // A truncated encapsulated packet was ACKed on
        // arrival and its seq recorded as received: the
        // sender cleared its unacked entry, never resent,
        // and the reliable-ordered payload wedged
        // `expect_order` silently for the session. Now the
        // ACK is withheld, the seq stays unreceived, and a
        // NACK on the next tick invites the resend.
        let mut c = Connection::new(addr(), 1492, 0);
        // Rel-3 header declaring a 10-byte payload, 2 present.
        let mut trunc = vec![0x80, 5, 0, 0, 0x60];
        trunc.extend_from_slice(&80u16.to_be_bytes());
        trunc.extend_from_slice(&[0, 0, 0]); // msg index
        trunc.extend_from_slice(&[0, 0, 0, 0]); // order + channel
        trunc.extend_from_slice(&[0xFE, 2]);
        assert!(c.handle_datagram(&trunc, 0.0).is_empty());
        assert!(c.ack_queue.is_empty());
        assert!(!c.recv_seqs.contains(&5));
        let out = c.tick(0.1);
        assert!(out.iter().all(|d| d[0] != 0xC0), "{out:?}");
        let nacks: Vec<_> = out.iter().filter(|d| d[0] == 0xA0).collect();
        assert_eq!(nacks.len(), 1);
        // BH-wave11: seq 5 itself only. The incomplete
        // datagram proves nothing about 0..5, so it queues
        // no gap and sets no baseline (see
        // `bh_wave11_incomplete_frame_set_does_not_poison_recv_baseline`);
        // the 0..5 gap is queued below, when the first
        // *complete* frame-set at seq 5 proves the earlier
        // datagrams never arrived.
        assert_eq!(parse_ack_records(&nacks[0][1..]), vec![5]);

        // The retransmit under the same seq is parsed, not
        // dropped as a duplicate, and only then ACKed.
        let valid = rel3_frame(5, 0, 0, None, &[0xFE, 2, 0x2A, 1]);
        assert_eq!(c.handle_datagram(&valid, 0.2), vec![vec![0x2A, 1]]);
        assert_eq!(c.ack_queue, vec![5]);
        // A duplicate of the complete datagram re-ACKs
        // (the first ACK may have been lost) and redispatches
        // nothing.
        assert!(c.handle_datagram(&valid, 0.3).is_empty());
        assert_eq!(c.ack_queue, vec![5, 5]);
        // BH-wave11: this tick flushes the re-ACK plus the
        // 0..5 gap the first complete seq-5 frame-set
        // queued (the truncated one queued only seq 5,
        // NACKed on the tick above; resends carry fresh
        // seqs, so the gap is NACKed once here).
        let out = c.tick(0.4);
        assert_eq!(parse_ack_records(&out[0][1..]), vec![5]);
        let nacks: Vec<_> = out.iter().filter(|d| d[0] == 0xA0).collect();
        assert_eq!(nacks.len(), 1);
        assert_eq!(
            parse_ack_records(&nacks[0][1..]),
            vec![0, 1, 2, 3, 4]
        );

        // Nonzero tail past the per-datagram encapsulated
        // cap is likewise unACKed; trailing zero padding
        // after a valid packet is complete and ACKed.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut packed = vec![0x80, 0, 0, 0];
        for _ in 0..=MAX_ENCAPSULATED_PER_DATAGRAM {
            packed.push(0); // reliability 0
            packed.extend_from_slice(&8u16.to_be_bytes());
            packed.push(0x7F);
        }
        assert!(c.handle_datagram(&packed, 0.0).is_empty());
        assert!(c.ack_queue.is_empty());
        let mut padded = client_frame(&[0x7F], 1);
        padded.extend_from_slice(&[0, 0]);
        assert!(c.handle_datagram(&padded, 0.1).is_empty());
        assert_eq!(c.ack_queue, vec![1]);
    }

    #[test]
    fn bh_raknet_order_channels_do_not_share_expect_order() {
        // The order-channel byte was skipped: every channel
        // shared channel 0's expect_order. A reliable-ordered
        // payload on channel 1 consumed channel 0's order 0,
        // so the real channel-0 order 0 was dropped as
        // already delivered after being ACKed — no resend,
        // no disconnect, ordered stream desynced/wedged.
        let mut c = Connection::new(addr(), 1492, 0);
        // Channel 1, order 0: delivered on its own stream.
        let f = rel3_frame_ch(0, 0, 0, 1, None, &[0xFE, 2, 0x11, 1]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x11, 1]]);
        // Channel 0, order 0: still expected, not a duplicate.
        let f = rel3_frame_ch(1, 1, 0, 0, None, &[0xFE, 2, 0x22, 2]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x22, 2]]);
        assert_eq!(c.expect_order, 1);
        // Channel 1, order 2 buffers behind its own gap;
        // channel 0 keeps flowing meanwhile.
        let f = rel3_frame_ch(2, 2, 2, 1, None, &[0xFE, 2, 0x13, 3]);
        assert!(c.handle_datagram(&f, 0.0).is_empty());
        assert_eq!(c.order_buffered, 1);
        let f = rel3_frame_ch(3, 3, 1, 0, None, &[0xFE, 2, 0x24, 4]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x24, 4]]);
        // Channel 1, order 1 releases 1 then the buffered 2.
        let f = rel3_frame_ch(4, 4, 1, 1, None, &[0xFE, 2, 0x12, 5]);
        assert_eq!(
            c.handle_datagram(&f, 0.0),
            vec![vec![0x12, 5], vec![0x13, 3]]
        );
        assert_eq!(c.expect_order, 2);
        assert_eq!(c.order_channels[&1].expect_order, 3);
        assert_eq!(c.order_bytes, 0);
        assert_eq!(c.order_buffered, 0);
        // A replayed channel-1 order 0 (fresh msg index) is
        // already delivered on that channel: dropped.
        let f = rel3_frame_ch(5, 5, 0, 1, None, &[0xFE, 2, 0x11, 1]);
        assert!(c.handle_datagram(&f, 0.0).is_empty());
        // A split on a non-zero channel reassembles and
        // delivers on that channel, not channel 0.
        let f = rel3_frame_ch(6, 6, 3, 1, Some((2, 9, 0)), &[0xFE, 2]);
        assert!(c.handle_datagram(&f, 0.0).is_empty());
        let f = rel3_frame_ch(7, 7, 3, 1, Some((2, 9, 1)), &[0x15, 6]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x15, 6]]);
        assert_eq!(c.expect_order, 2);
    }

    #[test]
    fn bh_raknet_order_buffer_cap_is_connection_wide() {
        // The 4096-payload gap-buffer cap is shared across
        // channels: filling it on channel 1 must not leave
        // channel 0 (or 2) room for another 4096 payloads
        // under only the byte cap.
        let mut c = Connection::new(addr(), 1492, 0);
        for i in 0..4096u32 {
            // Orders 1..=4096 on channel 1, all behind the
            // missing order 0.
            let f = rel3_frame_ch(i, i, i + 1, 1, None, &[0xFE, 2, 0x11, 1]);
            assert!(c.handle_datagram(&f, 0.0).is_empty());
        }
        assert_eq!(c.order_buffered, 4096);
        // Channel 0's first ahead payload no longer buffers.
        let f = rel3_frame_ch(4096, 4096, 1, 0, None, &[0xFE, 2, 0x22, 2]);
        assert!(c.handle_datagram(&f, 0.0).is_empty());
        assert!(c.order_buffer.is_empty());
        assert_eq!(c.order_buffered, 4096);
        // BH-raknet: the cap drop withholds the ACK and
        // un-sees the message index (not ACK-and-discard).
        assert!(!c.ack_queue.contains(&4096));
        assert!(!c.seen_msg_index.contains(&4096));
        // In-order delivery still works and drains the
        // shared accounting exactly.
        let f = rel3_frame_ch(4097, 4097, 0, 1, None, &[0xFE, 2, 0x10, 0]);
        let got = c.handle_datagram(&f, 0.0);
        assert_eq!(got.len(), 4097);
        assert_eq!(c.order_buffered, 0);
        assert_eq!(c.order_bytes, 0);
        // The sender's resend of the dropped payload (same
        // message index) now buffers behind channel 0's
        // missing order 0, then delivers in order.
        let f = rel3_frame_ch(4098, 4096, 1, 0, None, &[0xFE, 2, 0x22, 2]);
        assert!(c.handle_datagram(&f, 0.1).is_empty());
        assert_eq!(c.order_buffered, 1);
        let f = rel3_frame_ch(4099, 4098, 0, 0, None, &[0xFE, 2, 0x21, 0]);
        assert_eq!(
            c.handle_datagram(&f, 0.1),
            vec![vec![0x21, 0], vec![0x22, 2]]
        );
    }

    #[test]
    fn bh_raknet_truncated_order_header_not_acked() {
        // A zero-length rel-3 payload truncated exactly after
        // the order index (channel byte missing) parsed as
        // complete and was ACKed; likewise a rel-1 datagram
        // truncated inside its sequence index had its tail
        // read as a shifted order header. Both are now
        // incomplete: ACK withheld, seq NACKed on tick, and
        // the retransmit is parsed instead of dropped.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut trunc = vec![0x80, 3, 0, 0, 0x60];
        trunc.extend_from_slice(&0u16.to_be_bytes()); // 0-bit payload
        trunc.extend_from_slice(&[0, 0, 0]); // msg index
        trunc.extend_from_slice(&[0, 0, 0]); // order index, no channel
        assert!(c.handle_datagram(&trunc, 0.0).is_empty());
        assert!(c.ack_queue.is_empty());
        assert!(!c.recv_seqs.contains(&3));
        assert!(c.nack_queue.contains(&3));
        // Retransmit of the same seq/msg, complete: delivered
        // and only then ACKed (msg index was not consumed by
        // the truncated parse).
        let valid = rel3_frame(3, 0, 0, None, &[0xFE, 2, 0x2A, 1]);
        assert_eq!(c.handle_datagram(&valid, 0.1), vec![vec![0x2A, 1]]);
        assert_eq!(c.ack_queue, vec![3]);

        // Rel-1 truncated inside the sequence index.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut trunc = vec![0x80, 4, 0, 0, 0x20];
        trunc.extend_from_slice(&0u16.to_be_bytes());
        trunc.extend_from_slice(&[0, 0]); // 2 of 3 sequence-index bytes
        assert!(c.handle_datagram(&trunc, 0.0).is_empty());
        assert!(c.ack_queue.is_empty());
        assert!(!c.recv_seqs.contains(&4));
        assert!(c.nack_queue.contains(&4));
    }

    #[test]
    fn bh_raknet_first_frame_set_gap_nacked() {
        // Datagram seq starts at 0: a first frame-set at
        // seq 3 means 0..3 (e.g. the connection request)
        // were lost/reordered before we saw anything.
        // They are NACKed on the next tick like any later
        // gap, instead of recovering only on the sender's
        // 2s+ backoff resend.
        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(&client_frame(&[0x7F], 3), 0.0);
        let out = c.tick(0.1);
        let nacks: Vec<_> =
            out.iter().filter(|d| d[0] == 0xA0).collect();
        assert_eq!(nacks.len(), 1);
        assert_eq!(parse_ack_records(&nacks[0][1..]), vec![0, 1, 2]);
        // NACKed once only, as with later gaps.
        let out = c.tick(0.2);
        assert!(out.iter().all(|d| d[0] != 0xA0), "{out:?}");

        // Reordering within a tick is free: the missing
        // seqs arriving before the tick cancel the NACK.
        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(&client_frame(&[0x7F], 2), 0.0);
        c.handle_datagram(&client_frame(&[0x7F], 0), 0.0);
        c.handle_datagram(&client_frame(&[0x7F], 1), 0.0);
        let out = c.tick(0.1);
        assert!(out.iter().all(|d| d[0] != 0xA0), "{out:?}");

        // First seq 0 is the normal join: no gap. A first
        // seq past the gap cap is a resync/spoof, not a
        // giant NACK list (same rule as a later jump).
        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(&client_frame(&[0x7F], 0), 0.0);
        assert!(c.nack_queue.is_empty());
        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(
            &client_frame(&[0x7F], MAX_NACK_GAP + 1),
            0.0,
        );
        assert!(c.nack_queue.is_empty());
        assert_eq!(c.recv_max_seq, Some(MAX_NACK_GAP + 1));
    }

    fn seq_frame(
        seq: u32,
        sequence: u32,
        order: u32,
        channel: u8,
        part: &[u8],
    ) -> Vec<u8> {
        // Reliability 1 (unreliable sequenced): flags, length
        // bits, sequence index, order index, order channel.
        let mut d = vec![0x80];
        d.extend_from_slice(&seq.to_le_bytes()[..3]);
        d.push(0x20);
        d.extend_from_slice(&((part.len() * 8) as u16).to_be_bytes());
        d.extend_from_slice(&sequence.to_le_bytes()[..3]);
        d.extend_from_slice(&order.to_le_bytes()[..3]);
        d.push(channel);
        d.extend_from_slice(part);
        d
    }

    #[test]
    fn bh_raknet_sequenced_header_and_latest_only() {
        // Outgoing rel-1/4 headers carry the sequence index:
        // a peer (here, this file's own parser) must read
        // the payload back unshifted.
        let (mut a, mut b) = pair(1492);
        let d = a.encapsulate(&[0xFE, 2, 0x11, 1], 1);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0][4], 0x20); // reliability 1, no split
        // frame-set 4 + flags/len 3 + sequence 3 + order 4.
        assert_eq!(&d[0][14..], &[0xFE, 2, 0x11, 1]);
        assert_eq!(b.handle_datagram(&d[0], 0.0), vec![vec![0x11, 1]]);
        let d = a.encapsulate(&[0xFE, 2, 0x12, 2], 4);
        assert_eq!(d[0][4], 0x80); // reliability 4, no split
        // frame-set 4 + flags/len 3 + msg 3 + sequence 3 +
        // order 4; sequence index advanced to 1.
        assert_eq!(&d[0][10..13], &[1, 0, 0]);
        assert_eq!(&d[0][17..], &[0xFE, 2, 0x12, 2]);
        assert_eq!(b.handle_datagram(&d[0], 0.1), vec![vec![0x12, 2]]);

        // Inbound sequenced is latest-only per order channel:
        // stale and duplicate sequence indices drop, a newer
        // one delivers, channels are independent, and the
        // 24-bit wrap still counts as ahead.
        let mut c = Connection::new(addr(), 1492, 0);
        let f = seq_frame(0, 5, 0, 0, &[0xFE, 2, 0x15, 5]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x15, 5]]);
        let f = seq_frame(1, 4, 0, 0, &[0xFE, 2, 0x14, 4]);
        assert!(c.handle_datagram(&f, 0.0).is_empty()); // stale
        let f = seq_frame(2, 5, 0, 0, &[0xFE, 2, 0x15, 5]);
        assert!(c.handle_datagram(&f, 0.0).is_empty()); // duplicate
        let f = seq_frame(3, 6, 0, 0, &[0xFE, 2, 0x16, 6]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x16, 6]]);
        let f = seq_frame(4, 0, 0, 1, &[0xFE, 2, 0x10, 0]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x10, 0]]);
        let f = seq_frame(5, 0xFF_FFFF, 0, 2, &[0xFE, 2, 0x1F, 0]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x1F, 0]]);
        let f = seq_frame(6, 0, 0, 2, &[0xFE, 2, 0x20, 0]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x20, 0]]);
        let f = seq_frame(7, 0xFF_FFFE, 0, 2, &[0xFE, 2, 0x1E, 0]);
        assert!(c.handle_datagram(&f, 0.0).is_empty()); // pre-wrap stale
    }

    #[test]
    fn bh_wave8_split_order_cap_drop_signals_unrecoverable() {
        // BH-wave8: a multi-part split payload dropped by
        // the order window cannot be recovered by un-seeing
        // message indices: the earlier part datagram was
        // already ACKed (ack_queue holds seq 0), so a real
        // sender cleared it and resends only the completing
        // part — the payload is ACKed-but-lost and the
        // ordered stream would wedge at this order. Signal
        // teardown at once instead of pretending the resend
        // reassembles it.
        let mut c = Connection::new(addr(), 1492, 0);
        let order = MAX_ORDER_AHEAD + 1;
        let p0 = rel3_frame(0, 10, order, Some((2, 7, 0)), &[0xFE, 2]);
        let p1 = rel3_frame(1, 11, order, Some((2, 7, 1)), &[0x2A, 9]);
        assert!(c.handle_datagram(&p0, 0.0).is_empty());
        assert!(c.ack_queue.contains(&0));
        assert!(!c.disconnected);
        assert!(c.handle_datagram(&p1, 0.0).is_empty());
        assert!(c.splits.is_empty());
        assert!(!c.seen_msg_index.contains(&10));
        assert!(!c.seen_msg_index.contains(&11));
        assert!(c.disconnected);
        assert!(c.teardown_pending());
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);
        // Terminal: a later resend of either part is dropped
        // whole, never reassembled behind the teardown.
        c.expect_order = order;
        let r0 = rel3_frame(2, 10, order, Some((2, 7, 0)), &[0xFE, 2]);
        assert!(c.handle_datagram(&r0, 0.1).is_empty());
        assert!(c.splits.is_empty());

        // A one-part split rides the single withheld
        // datagram, so it stays recoverable: no signal, ACK
        // withheld, message index un-seen, and the sender's
        // resend delivers once expect_order catches up.
        let mut c = Connection::new(addr(), 1492, 0);
        let p = rel3_frame(0, 10, order, Some((1, 7, 0)), &[0xFE, 2, 0x2A, 9]);
        assert!(c.handle_datagram(&p, 0.0).is_empty());
        assert!(!c.disconnected);
        assert!(!c.ack_queue.contains(&0));
        assert!(!c.seen_msg_index.contains(&10));
        c.expect_order = order;
        let r = rel3_frame(1, 10, order, Some((1, 7, 0)), &[0xFE, 2, 0x2A, 9]);
        assert_eq!(c.handle_datagram(&r, 0.1), vec![vec![0x2A, 9]]);

        // Parts packed into the completing datagram also
        // ride its withheld ACK whole: recoverable, no
        // signal, and the resend reassembles + delivers.
        let packed = |seq: u32| {
            let mut d = vec![0x80];
            d.extend_from_slice(&seq.to_le_bytes()[..3]);
            for (msg, idx, part) in
                [(10u32, 0u32, &[0xFE, 2][..]), (11, 1, &[0x2A, 9][..])]
            {
                d.push(0x70); // reliability 3 + split
                d.extend_from_slice(&((part.len() * 8) as u16).to_be_bytes());
                d.extend_from_slice(&msg.to_le_bytes()[..3]);
                d.extend_from_slice(&order.to_le_bytes()[..3]);
                d.push(0); // order channel
                d.extend_from_slice(&2u32.to_be_bytes()); // total
                d.extend_from_slice(&7u16.to_be_bytes()); // split id
                d.extend_from_slice(&idx.to_be_bytes());
                d.extend_from_slice(part);
            }
            d
        };
        let mut c = Connection::new(addr(), 1492, 0);
        assert!(c.handle_datagram(&packed(0), 0.0).is_empty());
        assert!(!c.disconnected);
        assert!(!c.ack_queue.contains(&0));
        assert!(!c.seen_msg_index.contains(&10));
        assert!(!c.seen_msg_index.contains(&11));
        c.expect_order = order;
        assert_eq!(
            c.handle_datagram(&packed(1), 0.1),
            vec![vec![0x2A, 9]]
        );
    }

    #[test]
    fn bh_raknet_tick_expires_split_buckets() {
        // Reliable bucket idle past the timeout: tick signals
        // teardown (the ACKed parts can never be recovered).
        let mut c = Connection::new(addr(), 1492, 0);
        let p0 = rel3_frame(0, 0, 0, Some((2, 7, 0)), &[0xFE, 2]);
        assert!(c.handle_datagram(&p0, 0.0).is_empty());
        c.tick(SPLIT_TIMEOUT_SECS + 1.0);
        assert!(c.disconnected);
        assert!(c.splits.is_empty());
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);

        // Unreliable bucket: expiry just frees the budget.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut d = vec![0x80, 0, 0, 0, 0x10]; // rel 0 + split
        d.extend_from_slice(&(2u16 * 8).to_be_bytes());
        d.extend_from_slice(&2u32.to_be_bytes()); // total
        d.extend_from_slice(&7u16.to_be_bytes()); // split id
        d.extend_from_slice(&0u32.to_be_bytes()); // index
        d.extend_from_slice(&[0xFE, 2]);
        assert!(c.handle_datagram(&d, 0.0).is_empty());
        assert_eq!(c.splits.len(), 1);
        c.tick(SPLIT_TIMEOUT_SECS + 1.0);
        assert!(!c.disconnected);
        assert!(c.splits.is_empty());
        assert_eq!(c.splits_bytes, 0);
    }

    #[test]
    fn bh_raknet_invalid_split_withheld_not_acked() {
        // Malformed split header (total 0): dropped unACKed
        // with the message index un-seen and no disconnect,
        // so a spoofed part cannot kill the session and the
        // sender's corrected resend is reprocessed.
        let mut c = Connection::new(addr(), 1492, 0);
        let bad = rel3_frame(0, 0, 0, Some((0, 7, 0)), &[0xFE, 2]);
        assert!(c.handle_datagram(&bad, 0.0).is_empty());
        assert!(c.ack_queue.is_empty());
        assert!(!c.seen_msg_index.contains(&0));
        assert!(!c.disconnected);
        let good = rel3_frame(1, 0, 0, None, &[0xFE, 2, 0x33, 3]);
        assert_eq!(c.handle_datagram(&good, 0.1), vec![vec![0x33, 3]]);
    }

    // -- BH-wave6 -----------------------------------------------------

    #[test]
    fn bh_wave6_split_header_mismatch_withheld_not_wedged() {
        // Completing part under a different order index:
        // dropped unACKed, bucket untouched, message index
        // un-seen; the correct resend reassembles at order 0.
        // Before, the payload delivered at order 1 and
        // expect_order wedged at 0 behind ACKed parts.
        let mut c = Connection::new(addr(), 1492, 0);
        let p0 = rel3_frame(0, 10, 0, Some((2, 7, 0)), &[0xFE, 2]);
        assert!(c.handle_datagram(&p0, 0.0).is_empty());
        let bad = rel3_frame(1, 11, 1, Some((2, 7, 1)), &[0x2A, 9]);
        assert!(c.handle_datagram(&bad, 0.0).is_empty());
        assert!(!c.ack_queue.contains(&1));
        assert!(!c.seen_msg_index.contains(&11));
        assert_eq!(c.splits[&7].parts.len(), 1);
        assert!(!c.disconnected);
        let good = rel3_frame(2, 11, 0, Some((2, 7, 1)), &[0x2A, 9]);
        assert_eq!(c.handle_datagram(&good, 0.1), vec![vec![0x2A, 9]]);
        assert_eq!(c.expect_order, 1);

        // Mixed reliability: unreliable first part, reliable
        // completing part is likewise withheld, then the
        // unreliable completion delivers unordered.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut d = vec![0x80, 0, 0, 0, 0x10]; // rel 0 + split
        d.extend_from_slice(&(2u16 * 8).to_be_bytes());
        d.extend_from_slice(&2u32.to_be_bytes());
        d.extend_from_slice(&7u16.to_be_bytes());
        d.extend_from_slice(&0u32.to_be_bytes());
        d.extend_from_slice(&[0xFE, 2]);
        assert!(c.handle_datagram(&d, 0.0).is_empty());
        let bad = rel3_frame(1, 0, 0, Some((2, 7, 1)), &[0x2A, 9]);
        assert!(c.handle_datagram(&bad, 0.0).is_empty());
        assert!(!c.ack_queue.contains(&1));
        assert!(!c.seen_msg_index.contains(&0));
        assert!(!c.disconnected);
        let mut d = vec![0x80, 2, 0, 0, 0x10];
        d.extend_from_slice(&(2u16 * 8).to_be_bytes());
        d.extend_from_slice(&2u32.to_be_bytes());
        d.extend_from_slice(&7u16.to_be_bytes());
        d.extend_from_slice(&1u32.to_be_bytes());
        d.extend_from_slice(&[0x2A, 9]);
        assert_eq!(c.handle_datagram(&d, 0.1), vec![vec![0x2A, 9]]);
    }

    #[test]
    fn bh_wave6_garbage_datagrams_do_not_refresh_last_seen() {
        let mut c = Connection::new(addr(), 1492, 0);
        c.last_seen = 3.0;
        // ACK/NACK with count > 0 but no parseable record.
        c.handle_datagram(&[0xC0, 0, 5, 9, 9], 50.0);
        c.handle_datagram(&[0xA0, 0, 5, 9, 9], 51.0);
        // Truncated encapsulated payload (incomplete frame-set).
        let mut trunc = rel3_frame(0, 0, 0, None, &[0xFE, 2, 0x2A, 1]);
        trunc.truncate(trunc.len() - 2);
        c.handle_datagram(&trunc, 52.0);
        assert_eq!(c.last_seen, 3.0);
        // Well-formed empty ACK still counts (BH-wave5 pin),
        // as does a complete frame-set.
        c.handle_datagram(&build_ack(&[]), 53.0);
        assert_eq!(c.last_seen, 53.0);
        let good = rel3_frame(1, 0, 0, None, &[0xFE, 2, 0x2A, 1]);
        assert_eq!(c.handle_datagram(&good, 54.0), vec![vec![0x2A, 1]]);
        assert_eq!(c.last_seen, 54.0);
    }

    #[test]
    fn bh_wave6_connection_request_after_connected_ignored() {
        let mut c = Connection::new(addr(), 1492, 0);
        let mut req = vec![0x09];
        req.extend_from_slice(&777i64.to_be_bytes());
        req.extend_from_slice(&555i64.to_be_bytes());
        c.handle_datagram(&client_frame(&req, 0), 10.0);
        assert_eq!(c.take_outgoing().len(), 1);
        assert_eq!(c.client_guid, 777);
        // Pre-0x13 retransmit still re-replies (accepted lost).
        c.handle_datagram(&client_frame(&req, 1), 10.1);
        assert_eq!(c.take_outgoing().len(), 1);
        c.handle_datagram(&client_frame(&[0x13], 2), 10.2);
        assert!(c.connected);
        let _ = c.take_outgoing();
        let _ = c.drain_events();
        // Post-0x13 repeat: no accepted re-emit, no guid swap.
        let mut req2 = vec![0x09];
        req2.extend_from_slice(&999i64.to_be_bytes());
        req2.extend_from_slice(&555i64.to_be_bytes());
        c.handle_datagram(&client_frame(&req2, 3), 10.3);
        assert!(c.take_outgoing().is_empty());
        assert_eq!(c.client_guid, 777);
        assert!(!c.disconnected);
    }

    #[test]
    fn bh_wave6_malformed_batch_signals_unrecoverable() {
        // Unknown compression type after the toggle.
        let mut c = Connection::new(addr(), 1492, 0);
        c.set_compression(true);
        let frame = client_frame(&[0xFE, 0x01, 1, 2, 3], 0);
        assert!(c.handle_datagram(&frame, 0.0).is_empty());
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);

        // Truncated framing: tail lost after ACK, teardown
        // signalled exactly once. BH-wave10: the valid first
        // packet no longer dispatches ahead of that teardown
        // (whole-batch pre-validation makes it atomic).
        let mut c = Connection::new(addr(), 1492, 0);
        let frame = client_frame(&[0xFE, 2, 0x2A, 1, 9, 0x2B], 0);
        assert!(c.handle_datagram(&frame, 0.0).is_empty());
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);

        // Empty uncompressed batch stays a harmless no-op,
        // and a well-formed batch never signals.
        let mut c = Connection::new(addr(), 1492, 0);
        assert!(c.handle_datagram(&client_frame(&[0xFE], 0), 0.0).is_empty());
        let frame = client_frame(&[0xFE, 2, 0x2A, 1], 1);
        assert_eq!(c.handle_datagram(&frame, 0.1), vec![vec![0x2A, 1]]);
        assert!(!c.disconnected);
    }

    #[test]
    fn bh_wave6_motd_pong_truncation_on_char_boundary() {
        // 40000 x 2-byte char = 80000 bytes; the u16 cut at
        // 65535 would split a char, so it backs off to 65534.
        let srv = server();
        let mut ping = vec![0x01];
        ping.extend_from_slice(&1i64.to_be_bytes());
        ping.extend_from_slice(&MAGIC);
        ping.extend_from_slice(&2i64.to_be_bytes());
        let pong = srv
            .handle_offline(&ping, addr(), &"é".repeat(40_000))
            .unwrap();
        let name_len =
            u16::from_be_bytes(pong[33..35].try_into().unwrap()) as usize;
        assert_eq!(name_len, 65_534);
        assert_eq!(pong.len(), 35 + name_len);
        assert!(std::str::from_utf8(&pong[35..]).is_ok());
    }

    #[test]
    fn bh_wave7_ack_nack_wide_range_roundtrips_in_full() {
        // Builders coalesced an arbitrarily wide consecutive
        // run into one range record, but the parser caps a
        // range at start+4096: a full 8192-entry NACK queue
        // flushed as 0..8191 was read back as 4097 seqs and
        // the rest never resent except on timeout. Wide
        // runs now split into parser-readable records.
        let seqs: Vec<u32> = (0..8192).collect();
        let dgrams = build_nack_datagrams(&seqs, 1464);
        let mut got: Vec<u32> = dgrams
            .iter()
            .flat_map(|d| parse_ack_records(&d[1..]))
            .collect();
        got.sort_unstable();
        assert_eq!(got, seqs);
        // Same for the single-datagram ACK builder.
        let ack = build_ack(&(0..5000).collect::<Vec<_>>());
        assert_eq!(parse_ack_records(&ack[1..]).len(), 5000);
        // Boundary: 4097 seqs fit one record, 4098 need two.
        let one = build_ack(&(0..=4096).collect::<Vec<_>>());
        assert_eq!(u16::from_be_bytes(one[1..3].try_into().unwrap()), 1);
        let two = build_ack(&(0..=4097).collect::<Vec<_>>());
        assert_eq!(u16::from_be_bytes(two[1..3].try_into().unwrap()), 2);
        assert_eq!(parse_ack_records(&two[1..]).len(), 4098);
        // Small ranges keep their exact golden bytes.
        assert_eq!(
            build_ack(&[3, 4, 5]),
            vec![0xC0, 0, 1, 0, 3, 0, 0, 5, 0, 0]
        );
    }

    #[test]
    fn bh_wave7_order_channel_past_31_dropped_unacked() {
        // RakNet has 32 ordered streams (channels 0..32);
        // channel 32..=255 allocated phantom per-channel
        // order/sequence state and ACKed payloads into a
        // stream that does not exist. Now dropped unACKed
        // with no state touched; channel 31 stays legal.
        let mut c = Connection::new(addr(), 1492, 0);
        for (i, ch) in [32u8, 200, 255].iter().enumerate() {
            let f = rel3_frame_ch(
                i as u32,
                i as u32,
                0,
                *ch,
                None,
                &[0xFE, 2, 0x11, 1],
            );
            assert!(c.handle_datagram(&f, 0.0).is_empty());
            assert!(!c.ack_queue.contains(&(i as u32)));
            assert!(!c.seen_msg_index.contains(&(i as u32)));
        }
        assert!(c.order_channels.is_empty());
        assert_eq!(c.order_buffered, 0);
        // A split part on a phantom channel pins no bucket.
        let f = rel3_frame_ch(3, 3, 0, 99, Some((2, 7, 0)), &[0xFE, 2]);
        assert!(c.handle_datagram(&f, 0.0).is_empty());
        assert!(c.splits.is_empty());
        assert!(!c.ack_queue.contains(&3));
        // Channel 31 (last legal) and channel 0 still deliver.
        let f = rel3_frame_ch(4, 4, 0, 31, None, &[0xFE, 2, 0x22, 2]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x22, 2]]);
        let f = rel3_frame_ch(5, 5, 0, 0, None, &[0xFE, 2, 0x33, 3]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x33, 3]]);
        assert!(c.ack_queue.contains(&4) && c.ack_queue.contains(&5));
    }

    #[test]
    fn bh_wave8_sequenced_does_not_consume_order_index() {
        // Sequenced reliabilities (1/4) carry the current
        // order index without advancing it. Before, the
        // sender incremented it for sequenced payloads the
        // receiver never ordered, so the next rel-3 payload
        // buffered behind a hole nothing would fill (ACKed,
        // never resent) and the mixed stream wedged.
        let (mut a, mut b) = pair(1492);
        let feed = |b: &mut Connection, dgrams: Vec<Vec<u8>>| {
            let mut got = Vec::new();
            for d in &dgrams {
                got.extend(b.handle_datagram(d, 0.0));
            }
            got
        };
        let d = a.encapsulate(&[0xFE, 2, 0x11, 1], 3);
        assert_eq!(feed(&mut b, d), vec![vec![0x11, 1]]);
        let d = a.encapsulate(&[0xFE, 2, 0x12, 2], 1);
        assert_eq!(feed(&mut b, d), vec![vec![0x12, 2]]);
        // Split reliable-sequenced: parts share one sequence
        // and the current order index; reassembly delivers
        // whole and still consumes no order slot.
        let packet = vec![0x2Au8; 3000];
        let mut payload = vec![0xFE, 0xB8, 0x17]; // framed len 3000
        payload.extend_from_slice(&packet);
        let d = a.encapsulate(&payload, 4);
        assert!(d.len() > 1, "payload must split: {}", d.len());
        assert_eq!(feed(&mut b, d), vec![packet]);
        // The next ordered payload is order 1, not order 3:
        // it delivers at once instead of buffering forever.
        let d = a.encapsulate(&[0xFE, 2, 0x13, 3], 3);
        assert_eq!(feed(&mut b, d), vec![vec![0x13, 3]]);
        assert_eq!(b.expect_order, 2);
        assert_eq!(b.order_buffered, 0);
        // Rel-7 (ordered with ack receipt) still consumes
        // an order slot, and the rel-3 behind it follows.
        let d = a.encapsulate(&[0xFE, 2, 0x14, 4], 7);
        assert_eq!(feed(&mut b, d), vec![vec![0x14, 4]]);
        let d = a.encapsulate(&[0xFE, 2, 0x15, 5], 3);
        assert_eq!(feed(&mut b, d), vec![vec![0x15, 5]]);
        assert_eq!(b.expect_order, 4);
    }

    #[test]
    fn bh_wave8_sequenced_stale_against_ordered_stream_dropped() {
        // A sequenced payload whose order index is behind
        // the channel's expect_order was sent before an
        // ordered payload that has already been delivered:
        // it is stale against the ordered stream even when
        // its sequence index is new. Drop it ACKed without
        // recording its sequence, so the current epoch's
        // sequenced payloads still deliver.
        let mut c = Connection::new(addr(), 1492, 0);
        let f = rel3_frame(0, 0, 0, None, &[0xFE, 2, 0x11, 1]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x11, 1]]);
        assert_eq!(c.expect_order, 1);
        // Sent before that ordered payload (order 0), newest
        // sequence on the channel: still stale, dropped.
        let f = seq_frame(1, 9, 0, 0, &[0xFE, 2, 0x19, 9]);
        assert!(c.handle_datagram(&f, 0.0).is_empty());
        assert!(c.ack_queue.contains(&1));
        assert!(!c.seen_sequence.contains_key(&0));
        // Current epoch (order 1), lower sequence than the
        // stale payload's: delivers, unpoisoned.
        let f = seq_frame(2, 0, 1, 0, &[0xFE, 2, 0x10, 0]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x10, 0]]);
        // Another channel's ordered stream is independent:
        // channel 1 still expects order 0, so its sequenced
        // payload at order 0 is current there.
        let f = seq_frame(3, 0, 0, 1, &[0xFE, 2, 0x1A, 0]);
        assert_eq!(c.handle_datagram(&f, 0.0), vec![vec![0x1A, 0]]);
    }

    // -- BH-wave9 -----------------------------------------------------

    #[test]
    fn bh_wave9_dispatch_budget_across_released_batches() {
        // Order-buffer release multiplies the per-batch cap:
        // 17 buffered batches of 4000 packets each (every one
        // far under MAX_PACKETS_PER_BATCH) plus the gap
        // filler would dispatch 68_001 packets from the one
        // datagram that fills the gap. The per-datagram
        // budget caps dispatch at the ceiling and signals
        // teardown for the ACKed-but-undispatched tail,
        // instead of silently dropping it.
        let batch = |n: usize| {
            let mut p = vec![0xFE];
            p.extend([1u8, 0x2A].repeat(n)); // framed 1-byte packets
            p
        };
        let mut c = Connection::new(addr(), 1492, 0);
        for k in 1..=17u32 {
            let f = rel3_frame(100 + k, k, k, None, &batch(4000));
            assert!(c.handle_datagram(&f, 0.0).is_empty());
            assert!(!c.disconnected);
        }
        let f = rel3_frame(200, 100, 0, None, &batch(1));
        let got = c.handle_datagram(&f, 0.0);
        assert_eq!(got.len(), MAX_GAME_PACKETS_PER_DATAGRAM);
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);

        // Byte budget: exact fit dispatches, one byte over
        // signals and dispatches nothing further.
        let body = [vec![11u8], vec![0x2A; 11]].concat();
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget {
            game_bytes: MAX_GAME_BYTES_PER_DATAGRAM - 11,
            ..Default::default()
        };
        let mut game = Vec::new();
        c.handle_batch(&body, &mut game, &mut budget);
        assert_eq!(game.len(), 1);
        assert!(!c.disconnected);
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget {
            game_bytes: MAX_GAME_BYTES_PER_DATAGRAM - 10,
            ..Default::default()
        };
        let mut game = Vec::new();
        c.handle_batch(&body, &mut game, &mut budget);
        assert!(game.is_empty());
        assert!(c.disconnected);

        // Packet budget: the packet that crosses it is not
        // dispatched and the loss is signalled, not silent.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget {
            game_packets: MAX_GAME_PACKETS_PER_DATAGRAM - 1,
            ..Default::default()
        };
        let mut game = Vec::new();
        c.handle_batch(&[1, 0x2A, 1, 0x2B], &mut game, &mut budget);
        assert_eq!(game, vec![vec![0x2A]]);
        assert!(c.disconnected);
    }

    #[test]
    fn bh_wave9_control_reply_fanout_capped_per_datagram() {
        // One datagram packed with tiny control payloads
        // must not fan out into a reply per payload.
        fn packed(seq: u32, payload: &[u8], n: usize) -> Vec<u8> {
            let mut d = vec![0x80];
            d.extend_from_slice(&seq.to_le_bytes()[..3]);
            for _ in 0..n {
                d.push(0); // reliability 0, no split
                d.extend_from_slice(&((payload.len() * 8) as u16).to_be_bytes());
                d.extend_from_slice(payload);
            }
            d
        }
        // Connected pings -> pongs, capped; the next
        // datagram replies again (budget is per datagram,
        // and a dropped pong never disconnects).
        let mut ping = vec![0x00];
        ping.extend_from_slice(&7i64.to_be_bytes());
        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(&packed(0, &ping, 32), 0.0);
        assert_eq!(
            c.take_outgoing().len(),
            MAX_CONTROL_REPLIES_PER_DATAGRAM
        );
        assert!(!c.disconnected);
        c.handle_datagram(&packed(1, &ping, 1), 0.0);
        assert_eq!(c.take_outgoing().len(), 1);
        // Connection requests -> ~160-byte accepted replies,
        // capped the same way; guid state still applies.
        let mut req = vec![0x09];
        req.extend_from_slice(&777i64.to_be_bytes());
        req.extend_from_slice(&555i64.to_be_bytes());
        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(&packed(0, &req, 16), 0.0);
        assert_eq!(
            c.take_outgoing().len(),
            MAX_CONTROL_REPLIES_PER_DATAGRAM
        );
        assert_eq!(c.client_guid, 777);
        assert!(!c.disconnected);
        // Repeated 0x13 -> server pings, capped; connected
        // state and the exactly-once event still apply.
        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(&packed(0, &[0x13, 1, 2, 3], 16), 0.0);
        assert_eq!(
            c.take_outgoing().len(),
            MAX_CONTROL_REPLIES_PER_DATAGRAM
        );
        assert!(c.connected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Connected]);
    }

    #[test]
    fn bh_wave9_empty_framed_packets_charge_dispatch_budget() {
        // Empty framed packets dispatch nothing, but they
        // must still charge the per-datagram packet budget:
        // uncounted, order-buffered batches of exact-fit
        // empty framing multiplied past the ceiling (parse
        // + decompress work from one gap-filling datagram)
        // with no teardown signal.
        let batch = |n: usize| {
            let mut p = vec![0xFE];
            p.extend(vec![0u8; n]); // framed empty packets
            p
        };
        let mut c = Connection::new(addr(), 1492, 0);
        for k in 1..=17u32 {
            let f = rel3_frame(100 + k, k, k, None, &batch(4000));
            assert!(c.handle_datagram(&f, 0.0).is_empty());
            assert!(!c.disconnected);
        }
        let f = rel3_frame(200, 100, 0, None, &batch(1));
        assert!(c.handle_datagram(&f, 0.0).is_empty());
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);

        // Exact fit is still a harmless no-op: one empty
        // packet charges the last budget slot and signals
        // nothing; the next one crosses and signals.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget {
            game_packets: MAX_GAME_PACKETS_PER_DATAGRAM - 1,
            ..Default::default()
        };
        let mut game = Vec::new();
        c.handle_batch(&[0], &mut game, &mut budget);
        assert!(game.is_empty());
        assert!(!c.disconnected);
        c.handle_batch(&[0], &mut game, &mut budget);
        assert!(game.is_empty());
        assert!(c.disconnected);
    }

    #[test]
    fn bh_wave9_nonfinite_now_does_not_poison_connection() {
        // A NaN/infinite clock stored verbatim wedged the
        // session silently: NaN sent_at / split clocks
        // never expire, infinite last_seen never idles
        // out. Non-finite `now` falls back to the last
        // finite clock at every entry point.
        let (mut a, mut b) = pair(1492);
        let d = a.encapsulate_batch_at(&[vec![0x2A, 1]], 10.0);
        assert_eq!(d.len(), 1);
        assert!(a.tick(f64::NAN).is_empty());
        assert_eq!(a.last_now, 10.0);
        // Resend timing still works after the NaN tick.
        assert_eq!(a.tick(12.1).len(), 1);
        // A batch stamped with an infinite clock is sent
        // (not dropped, no vacuous ordinal range) and its
        // retained copy still resends on the finite clock.
        let d2 = a.encapsulate_batch_at(&[vec![0x2A, 2]], f64::INFINITY);
        assert_eq!(d2.len(), 1);
        assert_eq!(a.last_now, 12.1);
        assert_eq!(a.tick(14.2).len(), 1);
        assert!(!a.disconnected);
        // Infinite receive clock: packet still dispatches,
        // last_seen stays finite.
        assert_eq!(b.handle_datagram(&d[0], f64::INFINITY).len(), 1);
        assert!(b.last_seen.is_finite());
        // A reliable split part received on a non-finite
        // clock still expires (and signals) on the finite
        // clock instead of pinning its bucket forever.
        let mut c = Connection::new(addr(), 1492, 0);
        let part = rel3_frame(0, 0, 0, Some((2, 7, 0)), &[0xFE, 2]);
        assert!(c.handle_datagram(&part, f64::NAN).is_empty());
        assert!(!c.disconnected);
        c.tick(c.last_now + SPLIT_TIMEOUT_SECS + 1.0);
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);
    }

    #[test]
    fn bh_wave10_framed_batch_prevalidation_is_atomic() {
        // Truncated tail: the valid prefix must not dispatch
        // ahead of the teardown, and no wave9 dispatch budget
        // is charged for a batch that never dispatched.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget::default();
        let mut game = Vec::new();
        c.handle_batch(&[2, 0x2A, 1, 9, 0x2B], &mut game, &mut budget);
        assert!(game.is_empty());
        assert_eq!(budget.game_packets, 0);
        assert_eq!(budget.game_bytes, 0);
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);

        // Same atomicity behind the compression toggle
        // (stored 0xFF body with a truncated tail).
        let mut c = Connection::new(addr(), 1492, 0);
        c.set_compression(true);
        let mut budget = DispatchBudget::default();
        let mut game = Vec::new();
        c.handle_batch(
            &[0xFF, 2, 0x2A, 1, 9, 0x2B],
            &mut game,
            &mut budget,
        );
        assert!(game.is_empty());
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);

        // Packet-cap tail: one frame past the per-batch cap
        // rejects the whole batch (before, the first
        // MAX_PACKETS_PER_BATCH frames dispatched, then the
        // teardown signalled behind them).
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget::default();
        let mut game = Vec::new();
        c.handle_batch(
            &vec![0u8; MAX_PACKETS_PER_BATCH + 1],
            &mut game,
            &mut budget,
        );
        assert!(game.is_empty());
        assert_eq!(budget.game_packets, 0);
        assert!(c.disconnected);

        // Exact cap is still accepted whole: empty frames
        // charge the budget, dispatch nothing, signal nothing.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget::default();
        let mut game = Vec::new();
        c.handle_batch(
            &vec![0u8; MAX_PACKETS_PER_BATCH],
            &mut game,
            &mut budget,
        );
        assert!(game.is_empty());
        assert_eq!(budget.game_packets, MAX_PACKETS_PER_BATCH);
        assert!(!c.disconnected);

        // Valid batches dispatch unchanged, in order — and
        // plain (non-canonical) validation keeps the
        // overlong length-prefix tolerance framed dispatch
        // always had (0x82 0x00 is a 2-byte encoding of 2).
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget::default();
        let mut game = Vec::new();
        c.handle_batch(
            &[0x82, 0x00, 0x2A, 1, 1, 0x2B],
            &mut game,
            &mut budget,
        );
        assert_eq!(game, vec![vec![0x2A, 1], vec![0x2B]]);
        assert!(!c.disconnected);
    }

    #[test]
    fn bh_wave11_incomplete_frame_set_does_not_poison_recv_baseline() {
        // Gap queueing / `recv_max_seq` advance / prune ran
        // on arrival, before the parse proved the frame-set
        // complete: one truncated datagram at a far-future
        // seq disabled gap-NACK detection until the legit
        // seq caught up and pruned every legit duplicate
        // record. Garbage now mutates no baseline state
        // (its own seq is still NACKed, as before).
        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(&client_frame(&[0x7F], 0), 0.0);
        assert_eq!(c.recv_max_seq, Some(0));
        let mut trunc =
            rel3_frame(100_000, 0, 0, None, &[0xFE, 2, 0x2A, 1]);
        trunc.truncate(trunc.len() - 2);
        assert!(c.handle_datagram(&trunc, 10.0).is_empty());
        assert_eq!(c.recv_max_seq, Some(0));
        assert_eq!(c.last_seen, 0.0);
        assert_eq!(c.ack_queue, vec![0]);
        assert!(c.nack_queue.contains(&100_000));
        assert!(!c.nack_queue.contains(&1));
        // The next complete datagram still gap-detects
        // against the unpoisoned baseline: seq 1 is missing
        // and NACKed on tick, alongside the truncated seq.
        c.handle_datagram(&client_frame(&[0x7F], 2), 11.0);
        assert_eq!(c.recv_max_seq, Some(2));
        assert!(c.nack_queue.contains(&1));
        let out = c.tick(11.1);
        let mut nacked: Vec<u32> = out
            .iter()
            .filter(|d| d[0] == 0xA0)
            .flat_map(|d| parse_ack_records(&d[1..]))
            .collect();
        nacked.sort_unstable();
        assert_eq!(nacked, vec![1, 100_000]);
        assert!(!c.disconnected);

        // A truncated first frame-set sets no baseline at
        // all: the first complete seq 0 is the normal join,
        // not a 5000-seq gap behind a garbage baseline.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut trunc =
            rel3_frame(5_000, 0, 0, None, &[0xFE, 2, 0x2A, 1]);
        trunc.truncate(trunc.len() - 2);
        assert!(c.handle_datagram(&trunc, 0.0).is_empty());
        assert_eq!(c.recv_max_seq, None);
        c.handle_datagram(&client_frame(&[0x7F], 0), 1.0);
        assert_eq!(c.recv_max_seq, Some(0));
        assert_eq!(c.nack_queue.len(), 1);
        assert!(c.nack_queue.contains(&5_000));
    }

    #[test]
    fn bh_wave11_duplicate_split_part_does_not_refresh_expiry() {
        // A duplicate part reaching reassembly carries a
        // fresh message index (a genuine retransmit is
        // deduped by message index first), so refreshing
        // the bucket idle clock on it let a repeated part
        // pin a reliable bucket forever and suppress the
        // expiry teardown. Expiry runs from the last new
        // part; completing before it still delivers whole.
        let mut c = Connection::new(addr(), 1492, 0);
        let p0 = rel3_frame(0, 0, 0, Some((2, 7, 0)), &[0xFE, 2]);
        let p0_dup = rel3_frame(1, 1, 0, Some((2, 7, 0)), &[0xFE, 3]);
        assert!(c.handle_datagram(&p0, 0.0).is_empty());
        assert!(c.handle_datagram(&p0_dup, 29.0).is_empty());
        assert_eq!(c.splits.get(&7).unwrap().last_part_at, 0.0);
        c.tick(SPLIT_TIMEOUT_SECS + 1.0);
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);
        // Fail closed, never a HeavyGate ACK-clear.
        assert_eq!(
            c.ack_state_before(0),
            OrdinalAckState::Unrecoverable
        );

        // Duplicate before expiry does not block completion:
        // first part still wins, payload delivers whole.
        let mut c = Connection::new(addr(), 1492, 0);
        let p1 = rel3_frame(2, 2, 0, Some((2, 7, 1)), &[0x09, 5]);
        assert!(c.handle_datagram(&p0, 0.0).is_empty());
        assert!(c.handle_datagram(&p0_dup, 29.0).is_empty());
        assert_eq!(c.handle_datagram(&p1, 29.5), vec![vec![0x09, 5]]);
        assert!(!c.disconnected);
        assert_eq!(c.splits_bytes, 0);
    }

    #[test]
    fn bh_wave12_budget_dropped_split_part_does_not_refresh_expiry() {
        // A part dropped by the global split budget used to
        // refresh the bucket idle clock, so repeating that
        // part every <SPLIT_TIMEOUT_SECS while the budget
        // stayed pinned by reliable buckets kept the bucket
        // alive forever and suppressed the expiry teardown
        // (the BH-wave11 duplicate-part hole, budget path).
        // Only a new part actually retained refreshes the
        // clock; the drop still withholds the ACK and
        // un-sees the message index, so the sender's resend
        // is reprocessed once the budget drains.
        let p0 = rel3_frame(0, 0, 0, Some((2, 7, 0)), &[0xFE, 2]);
        let p1 = rel3_frame(1, 1, 0, Some((2, 7, 1)), &[0x09, 5]);

        let mut c = Connection::new(addr(), 1492, 0);
        assert!(c.handle_datagram(&p0, 0.0).is_empty());
        // Simulate other reliable buckets pinning the whole
        // global budget: p1 cannot be retained.
        c.splits_bytes = MAX_SPLIT_TOTAL_BYTES;
        assert!(c.handle_datagram(&p1, 15.0).is_empty());
        assert!(c.handle_datagram(&p1, 29.0).is_empty());
        assert_eq!(c.splits.get(&7).unwrap().last_part_at, 0.0);
        // ACK withheld for the dropped datagram, not claimed.
        assert_eq!(c.ack_queue, vec![0]);
        c.tick(SPLIT_TIMEOUT_SECS + 1.0);
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);
        // Fail closed, never a HeavyGate ACK-clear.
        assert_eq!(
            c.ack_state_before(0),
            OrdinalAckState::Unrecoverable
        );

        // Budget drains before expiry: the same resend
        // (message index un-seen by the drop) is retained,
        // completes the bucket, and delivers whole.
        let mut c = Connection::new(addr(), 1492, 0);
        assert!(c.handle_datagram(&p0, 0.0).is_empty());
        c.splits_bytes = MAX_SPLIT_TOTAL_BYTES;
        assert!(c.handle_datagram(&p1, 29.0).is_empty());
        assert_eq!(c.splits.get(&7).unwrap().last_part_at, 0.0);
        c.splits_bytes = c.splits.get(&7).unwrap().bytes;
        assert_eq!(c.handle_datagram(&p1, 29.5), vec![vec![0x09, 5]]);
        assert!(!c.disconnected);
        assert_eq!(c.ack_queue, vec![0, 1]);
        assert_eq!(c.splits_bytes, 0);
    }

    #[test]
    fn bh_wave13_malformed_ack_nack_records_are_atomic() {
        // Declared record count promises two records; the
        // second is truncated / of an invalid type. The
        // parseable prefix used to clear (ACK) or resend
        // (NACK) anyway and refresh `last_seen` — a corrupt
        // ACK stamped a HeavyGate `Acked` clear and perf
        // Acked credit for a datagram it never proved
        // received. Malformed is now atomic garbage; the
        // next well-formed ACK/NACK still works whole.
        fn two_records(id: u8, seq: u32, tail: &[u8]) -> Vec<u8> {
            let mut d = vec![id, 0, 2, 1];
            d.extend_from_slice(&seq.to_le_bytes()[..3]);
            d.extend_from_slice(tail);
            d
        }
        // ACK: truncated second record, then invalid type.
        let (mut a, _b) = pair(1492);
        let d = a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        let seq = read_le24(&d[0], 1).unwrap();
        a.last_seen = 3.0;
        a.handle_datagram(&two_records(0xC0, seq, &[1, 0]), 50.0);
        a.handle_datagram(&two_records(0xC0, seq, &[9, 0, 0, 0]), 51.0);
        assert_eq!(a.unacked_count(), 1);
        assert_eq!(a.ack_state_before(1), OrdinalAckState::Pending);
        assert_eq!(a.last_seen, 3.0);
        assert_eq!(a.drain_loss_signals().acked_datagrams, 0);
        assert!(!a.disconnected);
        // Well-formed ACK still clears and refreshes; a
        // trailing padding tail past the declared records
        // stays tolerated (not malformed).
        let d2 = a.encapsulate_batch_at(&[vec![0x2A, 2]], 52.0);
        let seq2 = read_le24(&d2[0], 1).unwrap();
        let mut padded = build_ack(&[seq]);
        padded.extend_from_slice(&[0, 0, 0]);
        a.handle_datagram(&padded, 53.0);
        assert_eq!(a.unacked_count(), 1);
        assert_eq!(a.last_seen, 53.0);
        a.handle_datagram(&build_ack(&[seq2]), 54.0);
        assert_eq!(a.unacked_count(), 0);
        assert_eq!(a.ack_state_before(2), OrdinalAckState::Acked);
        assert_eq!(a.drain_loss_signals().acked_datagrams, 2);

        // NACK: truncated second record resends nothing,
        // refreshes nothing, spends/resets no window budget.
        let (mut a, _b) = pair(1492);
        let d = a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        let seq = read_le24(&d[0], 1).unwrap();
        a.last_seen = 3.0;
        a.handle_datagram(&two_records(0xA0, seq, &[1, 0]), 50.0);
        assert!(a.take_outgoing().is_empty());
        assert_eq!(a.unacked_count(), 1);
        assert_eq!(a.last_seen, 3.0);
        assert_eq!(a.nack_window_count, 0);
        assert_eq!(a.drain_loss_signals().nack_resent_datagrams, 0);
        assert!(!a.disconnected);
        // Well-formed NACK still resends immediately.
        a.handle_datagram(&build_nack(&[seq]), 51.0);
        assert_eq!(a.take_outgoing().len(), 1);
        assert_eq!(a.last_seen, 51.0);
        assert_eq!(a.drain_loss_signals().nack_resent_datagrams, 1);
        // The pub parser stays lenient as documented: the
        // prefix of a truncated record list still parses.
        assert_eq!(
            parse_ack_records(&two_records(0xC0, seq, &[1, 0])[1..]),
            vec![seq]
        );
    }

    #[test]
    fn bh_wave14_empty_frame_set_claims_no_seq() {
        // A bare frame-set header (exact-boundary
        // truncation) or header + zero padding only used
        // to parse as complete: it claimed its seq,
        // advanced the receive baseline, refreshed
        // `last_seen`, and was ACKed — the real datagram
        // under that seq was then dropped as a duplicate
        // and re-ACKed, payload lost, ordered stream
        // wedged with no signal. It is incomplete now:
        // no claim, no baseline, no refresh, ACK withheld,
        // seq NACKed on tick like any truncated frame-set.
        let mut c = Connection::new(addr(), 1492, 0);
        c.last_seen = 3.0;
        assert!(c.handle_datagram(&[0x80, 5, 0, 0], 50.0).is_empty());
        assert!(c
            .handle_datagram(&[0x80, 6, 0, 0, 0, 0], 51.0)
            .is_empty());
        assert!(c.ack_queue.is_empty());
        assert!(!c.recv_seqs.contains(&5));
        assert!(!c.recv_seqs.contains(&6));
        assert_eq!(c.recv_max_seq, None);
        assert_eq!(c.last_seen, 3.0);
        assert!(!c.disconnected);
        let out = c.tick(52.0);
        assert!(out.iter().all(|d| d[0] != 0xC0), "{out:?}");
        let mut nacked: Vec<u32> = out
            .iter()
            .filter(|d| d[0] == 0xA0)
            .flat_map(|d| parse_ack_records(&d[1..]))
            .collect();
        nacked.sort_unstable();
        assert_eq!(nacked, vec![5, 6]);

        // The real datagrams under those seqs are parsed
        // and delivered, not dropped as duplicates, and
        // only then ACKed. (First complete seq 5 queues
        // the 0..5 gap NACK as usual; seq 6 cancels its
        // own queued NACK.)
        let valid = rel3_frame(5, 0, 0, None, &[0xFE, 2, 0x2A, 1]);
        assert_eq!(c.handle_datagram(&valid, 53.0), vec![vec![0x2A, 1]]);
        assert_eq!(c.ack_queue, vec![5]);
        assert_eq!(c.recv_max_seq, Some(5));
        assert_eq!(c.last_seen, 53.0);
        let valid = rel3_frame(6, 1, 1, None, &[0xFE, 2, 0x2B, 2]);
        assert_eq!(c.handle_datagram(&valid, 54.0), vec![vec![0x2B, 2]]);
        assert_eq!(c.ack_queue, vec![5, 6]);
        assert!(!c.nack_queue.contains(&6));
        assert!(!c.disconnected);

        // A parsed empty rel-0 frame is still a frame:
        // complete and ACKed, as is zero padding after a
        // real packet (pinned trailing-padding behaviour).
        let mut c = Connection::new(addr(), 1492, 0);
        assert!(c
            .handle_datagram(&[0x80, 0, 0, 0, 0, 0, 0], 0.0)
            .is_empty());
        assert_eq!(c.ack_queue, vec![0]);
        let mut padded = client_frame(&[0x7F], 1);
        padded.extend_from_slice(&[0, 0]);
        assert!(c.handle_datagram(&padded, 0.1).is_empty());
        assert_eq!(c.ack_queue, vec![0, 1]);
        assert!(!c.disconnected);
    }

    #[test]
    fn bh_wave15_incomplete_frame_set_is_atomic() {
        // Encapsulated packets ahead of a truncation used
        // to be parsed and dispatched before the frame-set
        // was judged incomplete: a spoofed truncated
        // datagram could claim a legitimate message index
        // (the real payload then dedup-dropped and ACKed,
        // wedging the ordered stream), retain a split part,
        // or flip control state, and a genuine resend
        // re-dispatched the unreliable payloads. Structural
        // completeness is now judged whole, before any
        // parsing (BH-wave10/13 atomicity, frame-set path):
        // incomplete mutates nothing, ACK is withheld (no
        // HeavyGate clear can be stamped), the seq is
        // NACKed, and the complete resend delivers once.
        // Rel-3 header claiming a 4-byte payload, 1 present.
        let truncated_tail: &[u8] =
            &[0x60, 0, 32, 1, 0, 0, 1, 0, 0, 0, 0xFE];

        // Reliable batch ahead of the truncation.
        let mut c = Connection::new(addr(), 1492, 0);
        c.last_seen = 3.0;
        let sent = c.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        assert_eq!(sent.len(), 1);
        let mut d = rel3_frame(0, 0, 0, None, &[0xFE, 2, 0x2A, 1]);
        d.extend_from_slice(truncated_tail);
        assert!(c.handle_datagram(&d, 50.0).is_empty());
        assert!(c.ack_queue.is_empty());
        assert!(c.nack_queue.contains(&0));
        assert_eq!(c.recv_max_seq, None);
        assert!(c.recv_seqs.is_empty());
        assert!(c.seen_msg_index.is_empty());
        assert_eq!(c.seen_msg_max, None);
        assert_eq!(c.expect_order, 0);
        assert_eq!(c.last_seen, 3.0);
        assert!(c.take_outgoing().is_empty());
        assert!(!c.disconnected);
        // Outbound HeavyGate state is untouched too.
        assert_eq!(c.unacked_count(), 1);
        assert_eq!(c.ack_state_before(1), OrdinalAckState::Pending);
        assert_eq!(c.drain_loss_signals().acked_datagrams, 0);
        // The complete resend under the same seq delivers
        // exactly once and only then ACKs.
        let valid = rel3_frame(0, 0, 0, None, &[0xFE, 2, 0x2A, 1]);
        assert_eq!(c.handle_datagram(&valid, 51.0), vec![vec![0x2A, 1]]);
        assert_eq!(c.ack_queue, vec![0]);
        assert_eq!(c.expect_order, 1);
        assert_eq!(c.last_seen, 51.0);
        // A truncated datagram reusing the received seq
        // earns no duplicate re-ACK and no refresh; the
        // byte-complete duplicate still does both.
        assert!(c.handle_datagram(&d, 60.0).is_empty());
        assert_eq!(c.ack_queue, vec![0]);
        assert_eq!(c.last_seen, 51.0);
        assert!(!c.nack_queue.contains(&0));
        assert!(c.handle_datagram(&valid, 61.0).is_empty());
        assert_eq!(c.ack_queue, vec![0, 0]);
        assert_eq!(c.last_seen, 61.0);

        // Control payload ahead of the truncation flips
        // nothing: no teardown until the complete resend.
        let mut c = Connection::new(addr(), 1492, 0);
        c.last_seen = 3.0;
        let mut d = client_frame(&[0x15], 0);
        d.extend_from_slice(truncated_tail);
        assert!(c.handle_datagram(&d, 50.0).is_empty());
        assert!(!c.disconnected);
        assert!(c.drain_events().is_empty());
        assert!(c.ack_queue.is_empty());
        assert!(c.nack_queue.contains(&0));
        assert_eq!(c.last_seen, 3.0);
        assert!(c.handle_datagram(&client_frame(&[0x15], 0), 51.0).is_empty());
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);

        // Split part ahead of the truncation retains
        // nothing; the complete parts still reassemble.
        let mut c = Connection::new(addr(), 1492, 0);
        let p0 = rel3_frame(0, 0, 0, Some((2, 7, 0)), &[0xFE, 2]);
        let mut d = p0.clone();
        d.extend_from_slice(truncated_tail);
        assert!(c.handle_datagram(&d, 0.0).is_empty());
        assert!(c.splits.is_empty());
        assert_eq!(c.splits_bytes, 0);
        assert!(c.seen_msg_index.is_empty());
        assert!(c.ack_queue.is_empty());
        assert!(c.nack_queue.contains(&0));
        assert!(c.handle_datagram(&p0, 1.0).is_empty());
        let p1 = rel3_frame(1, 1, 0, Some((2, 7, 1)), &[0x09, 5]);
        assert_eq!(c.handle_datagram(&p1, 2.0), vec![vec![0x09, 5]]);
        assert_eq!(c.ack_queue, vec![0, 1]);
        assert_eq!(c.splits_bytes, 0);
        assert!(!c.disconnected);

        // Nonzero tail past the encapsulated cap is the
        // same atomic garbage: the batch at the head is
        // not dispatched ahead of it.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut d = rel3_frame(0, 0, 0, None, &[0xFE, 2, 0x2A, 1]);
        for _ in 0..255 {
            d.extend_from_slice(&[0, 0, 0]); // empty rel-0 frames
        }
        d.extend_from_slice(&client_frame(&[0x7F], 0)[4..]);
        assert!(c.handle_datagram(&d, 0.0).is_empty());
        assert!(c.ack_queue.is_empty());
        assert!(c.nack_queue.contains(&0));
        assert!(c.seen_msg_index.is_empty());
        assert_eq!(c.expect_order, 0);
        let valid = rel3_frame(0, 0, 0, None, &[0xFE, 2, 0x2A, 1]);
        assert_eq!(c.handle_datagram(&valid, 1.0), vec![vec![0x2A, 1]]);
        assert_eq!(c.ack_queue, vec![0]);
        assert!(!c.disconnected);
    }

    #[test]
    fn bh_wave16_ack_nack_nonzero_tail_is_atomic() {
        // A nonzero tail past the declared ACK/NACK
        // records used to be tolerated as "padding": one
        // valid record + `[0xFF]` cleared the unacked
        // entry, stamped a HeavyGate `Acked` clear and
        // perf credit, and refreshed `last_seen` — the
        // corrupt-datagram clear BH-wave13 closed for a
        // truncated second record, via the tail instead.
        // Zero padding stays tolerated (BH-wave13 pin);
        // a nonzero tail is atomic garbage, and the next
        // well-formed ACK/NACK still works whole.
        let (mut a, _b) = pair(1492);
        let d = a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        let seq = read_le24(&d[0], 1).unwrap();
        a.last_seen = 3.0;
        let mut corrupt = build_ack(&[seq]);
        corrupt.push(0xFF);
        a.handle_datagram(&corrupt, 50.0);
        // Empty ACK with a nonzero tail refreshes nothing.
        a.handle_datagram(&[0xC0, 0, 0, 0xFF], 51.0);
        assert_eq!(a.unacked_count(), 1);
        assert_eq!(a.ack_state_before(1), OrdinalAckState::Pending);
        assert_eq!(a.last_seen, 3.0);
        assert_eq!(a.drain_loss_signals().acked_datagrams, 0);
        assert!(!a.disconnected);
        // Zero-padded ACK still clears and refreshes.
        let mut padded = build_ack(&[seq]);
        padded.extend_from_slice(&[0, 0]);
        a.handle_datagram(&padded, 52.0);
        assert_eq!(a.unacked_count(), 0);
        assert_eq!(a.ack_state_before(1), OrdinalAckState::Acked);
        assert_eq!(a.last_seen, 52.0);
        assert_eq!(a.drain_loss_signals().acked_datagrams, 1);

        // NACK twin: nonzero tail resends nothing,
        // refreshes nothing, resets/spends no window.
        let (mut a, _b) = pair(1492);
        let d = a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        let seq = read_le24(&d[0], 1).unwrap();
        a.last_seen = 3.0;
        let mut corrupt = build_nack(&[seq]);
        corrupt.extend_from_slice(&[0, 0xFF]);
        a.handle_datagram(&corrupt, 50.0);
        a.handle_datagram(&[0xA0, 0, 0, 0xFF], 51.0);
        assert!(a.take_outgoing().is_empty());
        assert_eq!(a.unacked_count(), 1);
        assert_eq!(a.last_seen, 3.0);
        assert_eq!(a.nack_window_count, 0);
        assert_eq!(a.nack_window_start, f64::NEG_INFINITY);
        assert_eq!(a.drain_loss_signals().nack_resent_datagrams, 0);
        assert!(!a.disconnected);
        // Well-formed (zero-padded) NACK still resends.
        let mut padded = build_nack(&[seq]);
        padded.push(0);
        a.handle_datagram(&padded, 52.0);
        assert_eq!(a.take_outgoing().len(), 1);
        assert_eq!(a.last_seen, 52.0);
        assert_eq!(a.drain_loss_signals().nack_resent_datagrams, 1);
        // The pub parser stays lenient as documented.
        assert_eq!(parse_ack_records(&corrupt[1..]), vec![seq]);
    }

    #[test]
    fn bh_wave17_offline_nonzero_tail_and_padded_empty_ack_nack() {
        // Offline twin of BH-wave16: a nonzero tail past
        // the fixed ping / OCR2 layout is atomic garbage
        // (no pong, no reply, no session to create), while
        // zero padding stays tolerated exactly as on the
        // connected path. And a zero-padded empty ACK/NACK
        // is well-formed-empty liveness like the bare
        // 3-byte form, not the one padded datagram that
        // refreshed nothing.
        let srv = server();
        let mut ping = vec![0x01];
        ping.extend_from_slice(&7i64.to_be_bytes());
        ping.extend_from_slice(&MAGIC);
        ping.extend_from_slice(&9i64.to_be_bytes());
        assert_eq!(ping.len(), 33);
        let mut corrupt = ping.clone();
        corrupt.extend_from_slice(&[0, 0xFF]);
        assert!(srv.handle_offline(&corrupt, addr(), "motd").is_none());
        let mut corrupt2 = corrupt.clone();
        corrupt2[0] = 0x02;
        assert!(srv.handle_offline(&corrupt2, addr(), "motd").is_none());
        let mut padded = ping.clone();
        padded.extend_from_slice(&[0, 0, 0]);
        assert_eq!(
            srv.handle_offline(&padded, addr(), "motd").unwrap()[0],
            0x1C
        );

        // OCR2, IPv4 and IPv6 server-address forms.
        for server_addr in ["10.0.0.1:19132", "[2001:db8::1]:19132"] {
            let mut req = vec![0x07];
            req.extend_from_slice(&MAGIC);
            req.extend_from_slice(
                &raknet_address(server_addr.parse().unwrap()),
            );
            req.extend_from_slice(&1492u16.to_be_bytes());
            req.extend_from_slice(&(-42i64).to_be_bytes());
            let mut corrupt = req.clone();
            corrupt.push(0xFF);
            assert!(
                srv.handle_offline_outcome(&corrupt, addr(), "motd")
                    .is_none(),
                "{server_addr}"
            );
            let mut padded = req;
            padded.extend_from_slice(&[0, 0]);
            let out = srv
                .handle_offline_outcome(&padded, addr(), "motd")
                .unwrap();
            assert_eq!(out.response[0], 0x08);
            assert_eq!(
                out.new_connection,
                Some(NewConnection {
                    addr: addr(),
                    mtu: 1492,
                    client_guid: -42
                })
            );
        }

        // Padded empty ACK/NACK refresh `last_seen` (and
        // resend/clear nothing); the bare form still does.
        let mut c = Connection::new(addr(), 1492, 0);
        c.last_seen = 3.0;
        c.handle_datagram(&[0xC0, 0, 0, 0, 0], 50.0);
        assert_eq!(c.last_seen, 50.0);
        c.handle_datagram(&[0xA0, 0, 0, 0], 51.0);
        assert_eq!(c.last_seen, 51.0);
        assert!(c.take_outgoing().is_empty());
        assert!(!c.disconnected);
        assert_eq!(c.drain_loss_signals(), LossSignals::default());
    }

    #[test]
    fn bh_wave18_connected_ping_disconnect_nonzero_tail_is_atomic() {
        // Connected twin of BH-wave16/17: the fixed-layout
        // connected ping (9 bytes) and disconnection
        // notification (1 byte) used to ignore a nonzero
        // tail — the ping still drew a pong and spent a
        // control-reply budget slot, and `[0x15, 0xFF]`
        // tore the session down, swallowing payloads
        // packed behind it. Zero padding stays tolerated;
        // the bare/zero-padded forms still work whole.
        fn packed(seq: u32, payloads: &[&[u8]]) -> Vec<u8> {
            let mut d = vec![0x80];
            d.extend_from_slice(&seq.to_le_bytes()[..3]);
            for payload in payloads {
                d.push(0); // reliability 0, no split
                d.extend_from_slice(
                    &((payload.len() * 8) as u16).to_be_bytes(),
                );
                d.extend_from_slice(payload);
            }
            d
        }
        let mut ping = vec![0x00];
        ping.extend_from_slice(&7i64.to_be_bytes());
        let mut corrupt_ping = ping.clone();
        corrupt_ping.extend_from_slice(&[0, 0xFF]);

        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(&client_frame(&corrupt_ping, 0), 50.0);
        assert!(c.take_outgoing().is_empty());
        assert!(!c.disconnected);
        // Corrupt pings spend no control-reply budget: a
        // well-formed ping packed behind a full budget's
        // worth of them still gets its pong.
        let payloads: Vec<&[u8]> = (0..MAX_CONTROL_REPLIES_PER_DATAGRAM)
            .map(|_| corrupt_ping.as_slice())
            .chain([ping.as_slice()])
            .collect();
        c.handle_datagram(&packed(1, &payloads), 51.0);
        let out = c.take_outgoing();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0][7], ID_CONNECTED_PONG);
        // Zero-padded ping still pongs.
        let mut padded_ping = ping.clone();
        padded_ping.extend_from_slice(&[0, 0]);
        c.handle_datagram(&client_frame(&padded_ping, 2), 52.0);
        let out = c.take_outgoing();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0][7], ID_CONNECTED_PONG);

        // Corrupt disconnect: no teardown, and the batch
        // packed behind it in the same datagram still
        // dispatches instead of dying on the terminal
        // break.
        let game = c.handle_datagram(
            &packed(3, &[&[0x15, 0xFF], &[0xFE, 2, 0x0A, 1]]),
            53.0,
        );
        assert_eq!(game, vec![vec![0x0A, 1]]);
        assert!(!c.disconnected);
        assert!(c.drain_events().is_empty());
        // Zero-padded disconnect still disconnects, once.
        c.handle_datagram(&client_frame(&[0x15, 0, 0], 4), 54.0);
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);
    }

    #[test]
    fn bh_wave19_connection_request_new_incoming_nonzero_tail_is_atomic() {
        // Remaining fixed-layout control payloads with
        // state/reply effects: `0x09` (guid + ping time +
        // security byte) and `0x13` (server address + ping
        // / pong times) used to ignore a nonzero tail past
        // the layout — the request still overwrote
        // `client_guid` and drew the accepted reply, and
        // the new-incoming still set `connected`, queued
        // `Connected`, and drew a server ping, each
        // spending a control-reply budget slot. Zero
        // padding and the pinned short forms stay
        // tolerated; corrupt forms mutate nothing.
        fn packed(seq: u32, payloads: &[&[u8]]) -> Vec<u8> {
            let mut d = vec![0x80];
            d.extend_from_slice(&seq.to_le_bytes()[..3]);
            for payload in payloads {
                d.push(0); // reliability 0, no split
                d.extend_from_slice(
                    &((payload.len() * 8) as u16).to_be_bytes(),
                );
                d.extend_from_slice(payload);
            }
            d
        }
        let mut req = vec![0x09];
        req.extend_from_slice(&777i64.to_be_bytes());
        req.extend_from_slice(&555i64.to_be_bytes());
        let mut corrupt_req = req.clone();
        corrupt_req.extend_from_slice(&[0, 0, 0xFF]); // security + tail

        let mut c = Connection::new(addr(), 1492, 42);
        c.handle_datagram(&client_frame(&corrupt_req, 0), 50.0);
        assert!(c.take_outgoing().is_empty());
        assert_eq!(c.client_guid, 42);
        assert!(!c.connected);
        // Corrupt requests spend no control-reply budget:
        // a well-formed one packed behind a full budget's
        // worth of them still gets its accepted reply.
        let payloads: Vec<&[u8]> = (0..MAX_CONTROL_REPLIES_PER_DATAGRAM)
            .map(|_| corrupt_req.as_slice())
            .chain([req.as_slice()])
            .collect();
        c.handle_datagram(&packed(1, &payloads), 51.0);
        let out = c.take_outgoing();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0][7], ID_CONNECTION_REQUEST_ACCEPTED);
        assert_eq!(c.client_guid, 777);

        // Full IPv4 `0x13` layout + nonzero tail: no
        // connected state, no event, no ping, no budget.
        let mut incoming = vec![0x13];
        incoming.extend_from_slice(&raknet_address(addr()));
        incoming.extend_from_slice(&555i64.to_be_bytes());
        incoming.extend_from_slice(&556i64.to_be_bytes());
        assert_eq!(incoming.len(), 24);
        let mut corrupt_incoming = incoming.clone();
        corrupt_incoming.extend_from_slice(&[0, 0xFF]);
        c.handle_datagram(&client_frame(&corrupt_incoming, 2), 52.0);
        assert!(c.take_outgoing().is_empty());
        assert!(!c.connected);
        assert!(c.drain_events().is_empty());
        let mut padded_incoming = incoming.clone();
        padded_incoming.extend_from_slice(&[0, 0]);
        let payloads: Vec<&[u8]> = (0..MAX_CONTROL_REPLIES_PER_DATAGRAM)
            .map(|_| corrupt_incoming.as_slice())
            .chain([padded_incoming.as_slice()])
            .collect();
        c.handle_datagram(&packed(3, &payloads), 53.0);
        let out = c.take_outgoing();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0][7], ID_CONNECTED_PING);
        assert!(c.connected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Connected]);

        // IPv6-address form (46-byte layout) on a fresh
        // connection: corrupt tail rejected, zero-padded
        // form still connects.
        let mut incoming6 = vec![0x13];
        incoming6.extend_from_slice(&raknet_address(
            "[2001:db8::1]:19132".parse().unwrap(),
        ));
        incoming6.extend_from_slice(&555i64.to_be_bytes());
        incoming6.extend_from_slice(&556i64.to_be_bytes());
        assert_eq!(incoming6.len(), 46);
        let mut corrupt6 = incoming6.clone();
        corrupt6.push(0xFF);
        let mut c = Connection::new(addr(), 1492, 0);
        c.handle_datagram(&client_frame(&corrupt6, 0), 60.0);
        assert!(c.take_outgoing().is_empty());
        assert!(!c.connected);
        assert!(c.drain_events().is_empty());
        let mut padded6 = incoming6;
        padded6.extend_from_slice(&[0, 0]);
        c.handle_datagram(&client_frame(&padded6, 1), 61.0);
        assert_eq!(c.take_outgoing().len(), 1);
        assert!(c.connected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Connected]);
    }

    #[test]
    fn bh_wave20_unacked_ordinal_index_tracks_ack_resend_and_eviction() {
        // BH-wave20: the HeavyGate poll answers from the
        // ordinal index now, so it must stay exact across
        // ACK (middle first), NACK resend (ordinal kept
        // under a fresh seq), overflow eviction, and seq
        // collision — a stale index entry would hold the
        // gate forever or clear it early.
        let (mut a, _b) = pair(1492);
        let mut seqs = Vec::new();
        for i in 0..3u8 {
            let d = a.encapsulate_batch_at(&[vec![0x2A, i]], 0.0);
            seqs.push(read_le24(&d[0], 1).unwrap());
        }
        assert_eq!(a.oldest_unacked_ordinal(), Some(0));
        assert_eq!(a.unacked_between_count(0, 3), 3);
        assert!(a.has_unacked_between(1, 2));
        assert!(!a.has_unacked_between(3, 9));
        // Inverted range stays empty (no range panic).
        assert!(!a.has_unacked_between(2, 1));
        assert_eq!(a.unacked_between_count(2, 1), 0);

        // ACK the middle datagram first.
        a.handle_datagram(&build_ack(&[seqs[1]]), 0.1);
        assert_eq!(a.oldest_unacked_ordinal(), Some(0));
        assert_eq!(a.unacked_between_count(0, 3), 2);
        assert!(!a.has_unacked_between(1, 2));
        assert_eq!(a.ack_state_before(3), OrdinalAckState::Pending);

        // NACK-resend the oldest: fresh seq, ordinal 0 kept.
        a.handle_datagram(&build_nack(&[seqs[0]]), 0.2);
        let resent = a.take_outgoing();
        assert_eq!(resent.len(), 1);
        let resent_seq = read_le24(&resent[0], 1).unwrap();
        assert_ne!(resent_seq, seqs[0]);
        assert_eq!(a.oldest_unacked_ordinal(), Some(0));
        assert!(a.has_unacked_between(0, 1));

        // ACK the resent copy: oldest jumps past the
        // already-ACKed middle to ordinal 2.
        a.handle_datagram(&build_ack(&[resent_seq]), 0.3);
        assert_eq!(a.oldest_unacked_ordinal(), Some(2));
        assert_eq!(a.ack_state_before(2), OrdinalAckState::Acked);
        assert_eq!(a.ack_state_before(3), OrdinalAckState::Pending);
        a.handle_datagram(&build_ack(&[seqs[2]]), 0.4);
        assert_eq!(a.oldest_unacked_ordinal(), None);
        assert_eq!(a.unacked_between_count(0, 3), 0);
        assert_eq!(a.ack_state_before(3), OrdinalAckState::Acked);

        // Overflow eviction (byte bound, oldest first)
        // removes the evicted ordinal from the index too.
        let mut c = Connection::new(addr(), 1492, 0);
        c.retain_unacked(
            0,
            Unacked {
                sent_at: 0.0,
                data: vec![0u8; MAX_UNACKED_BYTES],
                retries: 0,
                ordinal: 0,
                nack_pending: false,
            },
        );
        c.retain_unacked(
            1,
            Unacked {
                sent_at: 0.0,
                data: vec![0u8; 10],
                retries: 0,
                ordinal: 1,
                nack_pending: false,
            },
        );
        assert_eq!(c.oldest_unacked_ordinal(), Some(1));
        assert!(!c.has_unacked_between(0, 1));
        assert!(c.has_unacked_between(1, 2));
        assert_eq!(c.unacked_between_count(0, 2), 1);

        // Seq collision replaces the index entry as well.
        c.retain_unacked(
            1,
            Unacked {
                sent_at: 1.0,
                data: vec![0u8; 10],
                retries: 0,
                ordinal: 5,
                nack_pending: false,
            },
        );
        assert_eq!(c.oldest_unacked_ordinal(), Some(5));
        assert!(!c.has_unacked_between(1, 2));
        assert!(c.has_unacked_between(5, 6));
        assert_eq!(c.unacked_between_count(0, 6), 1);
    }

    #[test]
    fn bh_wave21_reserved_header_bits_are_atomic_garbage() {
        // BH-wave21: ACK / NACK datagrams are exactly
        // 0xC0 / 0xA0 and a frame-set header's low two
        // bits are padding; a frame flags byte is
        // reliability + split only. Before, reserved bits
        // in any of the three were ignored: a corrupt
        // 0xC4 "ACK" cleared unacked entries and stamped
        // a HeavyGate `Acked` clear + perf credit, a
        // 0xA4 "NACK" resent and refreshed `last_seen`,
        // a 0x83 frame-set dispatched and claimed its
        // seq / message / order indices, and a frame
        // with low-nibble bits set did the same one
        // level in. Reserved bits are now atomic
        // garbage; congestion hints on a frame-set
        // header (0x1C) and the next well-formed
        // datagram still work whole.
        // ACK: every reserved-bit shape clears nothing.
        let (mut a, _b) = pair(1492);
        let d = a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        let seq = read_le24(&d[0], 1).unwrap();
        a.last_seen = 3.0;
        for id in [0xC1u8, 0xC4, 0xC8, 0xD0, 0xDC] {
            let mut corrupt = build_ack(&[seq]);
            corrupt[0] = id;
            a.handle_datagram(&corrupt, 50.0);
        }
        assert_eq!(a.unacked_count(), 1);
        assert_eq!(a.ack_state_before(1), OrdinalAckState::Pending);
        assert_eq!(a.last_seen, 3.0);
        assert_eq!(a.drain_loss_signals().acked_datagrams, 0);
        assert!(!a.disconnected);
        a.handle_datagram(&build_ack(&[seq]), 51.0);
        assert_eq!(a.unacked_count(), 0);
        assert_eq!(a.ack_state_before(1), OrdinalAckState::Acked);
        assert_eq!(a.last_seen, 51.0);

        // NACK: resends nothing, refreshes nothing,
        // spends/resets no window budget.
        let (mut a, _b) = pair(1492);
        let d = a.encapsulate_batch_at(&[vec![0x2A, 1]], 0.0);
        let seq = read_le24(&d[0], 1).unwrap();
        a.last_seen = 3.0;
        for id in [0xA1u8, 0xA4, 0xA8, 0xB0, 0xBC] {
            let mut corrupt = build_nack(&[seq]);
            corrupt[0] = id;
            a.handle_datagram(&corrupt, 50.0);
        }
        assert!(a.take_outgoing().is_empty());
        assert_eq!(a.unacked_count(), 1);
        assert_eq!(a.last_seen, 3.0);
        assert_eq!(a.nack_window_count, 0);
        assert_eq!(a.drain_loss_signals().nack_resent_datagrams, 0);
        assert!(!a.disconnected);
        a.handle_datagram(&build_nack(&[seq]), 51.0);
        assert_eq!(a.take_outgoing().len(), 1);
        assert_eq!(a.last_seen, 51.0);

        // Frame-set padding bits: nothing dispatched,
        // no seq / message / order claim, no ACK.
        let (_a, mut b) = pair(1492);
        let mut frame = rel3_frame(0, 0, 0, None, &[0xFE, 2, 0x11, 1]);
        b.last_seen = 3.0;
        frame[0] = 0x83;
        assert!(b.handle_datagram(&frame, 50.0).is_empty());
        assert!(b.ack_queue.is_empty());
        assert!(!b.recv_seqs.contains(&0));
        assert!(b.seen_msg_index.is_empty());
        assert_eq!(b.expect_order, 0);
        assert_eq!(b.last_seen, 3.0);
        // Congestion hints (continuous-send +
        // needs-B-and-AS) on the same frame-set are
        // legal and dispatch whole.
        frame[0] = 0x8C;
        assert_eq!(
            b.handle_datagram(&frame, 51.0),
            vec![vec![0x11, 1]]
        );
        assert_eq!(b.ack_queue, vec![0]);
        assert_eq!(b.expect_order, 1);
        assert_eq!(b.last_seen, 51.0);

        // Frame flags low nibble: atomic even behind a
        // well-formed frame in the same datagram — the
        // first frame neither dispatches nor claims its
        // indices, and the seq is NACKed for the resend.
        let (_a, mut b) = pair(1492);
        let frame = rel3_frame(0, 0, 0, None, &[0xFE, 2, 0x11, 1]);
        let mut corrupt = frame.clone();
        corrupt.extend_from_slice(&[0x01, 0, 0]);
        b.last_seen = 3.0;
        assert!(b.handle_datagram(&corrupt, 50.0).is_empty());
        assert!(b.ack_queue.is_empty());
        assert!(b.nack_queue.contains(&0));
        assert!(!b.recv_seqs.contains(&0));
        assert!(b.seen_msg_index.is_empty());
        assert_eq!(b.expect_order, 0);
        assert_eq!(b.last_seen, 3.0);
        // The clean resend under the same seq is parsed
        // whole exactly once.
        assert_eq!(
            b.handle_datagram(&frame, 51.0),
            vec![vec![0x11, 1]]
        );
        assert_eq!(b.ack_queue, vec![0]);
        assert!(!b.nack_queue.contains(&0));
        assert_eq!(b.expect_order, 1);
        assert_eq!(b.last_seen, 51.0);
    }

    #[test]
    fn bh_wave22_borrowed_payload_dispatch_paths_exact() {
        // BH-wave22: a non-split payload now reaches
        // dispatch borrowed from the datagram (`Cow`),
        // materialising only if the order gap buffer
        // retains it; split reassembly stays owned. Pin
        // every path's observable behaviour exactly:
        // buffered-then-released, immediate, an
        // already-delivered duplicate under a fresh
        // message index, split-reassembled, and a
        // reliability-0 payload each dispatch exactly
        // once, in order, with the same ACKs and order
        // accounting as the copying version.
        let (_a, mut b) = pair(1492);
        let batch = |n: u8| vec![0xFE, 2, 0x2A, n];
        // Order 1 first: retained in the gap buffer
        // (the one path that still copies), nothing yet.
        let frame = rel3_frame(0, 0, 1, None, &batch(1));
        assert!(b.handle_datagram(&frame, 10.0).is_empty());
        assert_eq!(b.order_buffered, 1);
        assert_eq!(b.order_bytes, batch(1).len());
        assert_eq!(b.expect_order, 0);
        // Order 0: borrowed immediate payload, then the
        // buffered order 1 releases behind it.
        let frame = rel3_frame(1, 1, 0, None, &batch(0));
        assert_eq!(
            b.handle_datagram(&frame, 10.1),
            vec![vec![0x2A, 0], vec![0x2A, 1]]
        );
        assert_eq!(b.order_buffered, 0);
        assert_eq!(b.order_bytes, 0);
        assert_eq!(b.expect_order, 2);
        // Already-delivered order 1 under a fresh
        // message index: dropped, still ACKed, no
        // redispatch and no order movement.
        let frame = rel3_frame(2, 2, 1, None, &batch(1));
        assert!(b.handle_datagram(&frame, 10.2).is_empty());
        assert_eq!(b.expect_order, 2);
        // Split order 2 in two parts: owned reassembly
        // dispatches once the second part lands.
        let whole = batch(2);
        let frame =
            rel3_frame(3, 3, 2, Some((2, 7, 0)), &whole[..2]);
        assert!(b.handle_datagram(&frame, 10.3).is_empty());
        let frame =
            rel3_frame(4, 4, 2, Some((2, 7, 1)), &whole[2..]);
        assert_eq!(
            b.handle_datagram(&frame, 10.4),
            vec![vec![0x2A, 2]]
        );
        assert_eq!(b.expect_order, 3);
        assert!(b.splits.is_empty());
        assert_eq!(b.splits_bytes, 0);
        // Reliability-0 payload: borrowed, unordered.
        let frame = client_frame(&batch(3), 5);
        assert_eq!(
            b.handle_datagram(&frame, 10.5),
            vec![vec![0x2A, 3]]
        );
        // Every datagram above was ACKed exactly once,
        // in arrival order, and nothing was NACKed or
        // signalled.
        assert_eq!(b.ack_queue, vec![0, 1, 2, 3, 4, 5]);
        assert!(b.nack_queue.is_empty());
        assert!(!b.disconnected);
        assert!(b.drain_events().is_empty());
    }

    #[test]
    fn bh_wave23_coalesce_sorted_fast_path_matches_sort_path() {
        // BH-wave23: non-decreasing 24-bit seqs (the
        // `flush_acks` shape) coalesce without the sorted
        // copy; every other shape falls back to mask +
        // sort. Both must produce identical records,
        // duplicates and the range-cap split included.
        // Sorted with duplicates (duplicate re-ACK shape).
        assert_eq!(
            coalesce_records(&[5, 5, 6, 6, 8, 9, 9]),
            vec![(5, 6), (8, 9)]
        );
        // Same set shuffled: fallback, same records.
        assert_eq!(
            coalesce_records(&[9, 5, 8, 6, 5, 9, 6]),
            vec![(5, 6), (8, 9)]
        );
        // Range-cap split on the fast path: 0..=4097 is
        // one full record plus a single, and a duplicate
        // of the split point stays covered.
        let mut wide: Vec<u32> = (0..=4097).collect();
        wide.push(4097);
        assert_eq!(coalesce_records(&wide), vec![(0, 4096), (4097, 4097)]);
        // Wrap order is not non-decreasing: fallback sorts
        // it, exactly as before (no wrap-merged record).
        assert_eq!(
            coalesce_records(&[0xFF_FFFF, 0, 1]),
            vec![(0, 1), (0xFF_FFFF, 0xFF_FFFF)]
        );
        // >= 2^24 aliases mask on the fallback, whether
        // they arrive first or after a sorted prefix.
        assert_eq!(coalesce_records(&[0x100_0005, 6]), vec![(5, 6)]);
        assert_eq!(coalesce_records(&[5, 0x100_0006]), vec![(5, 6)]);
        assert_eq!(coalesce_records(&[0x100_0005, 0x100_0005]), vec![(5, 5)]);
        // Empty and single stay exact.
        assert!(coalesce_records(&[]).is_empty());
        assert_eq!(coalesce_records(&[7]), vec![(7, 7)]);
        // Wire bytes through the pub builder are unchanged.
        assert_eq!(build_ack(&[5, 5, 6, 8]), build_ack(&[8, 6, 5, 5]));
    }

    #[test]
    fn bh_wave25_batch_groups_by_index_range_exact() {
        // BH-wave25: batch grouping is an index range +
        // pre-summed framed size, no collected reference
        // vec and no size recompute in the group builder.
        // Pin the grouping boundaries that refactor must
        // preserve: an exact-fit group, the packet that
        // overflows it into a second group, a single
        // packet larger than the whole group ceiling
        // (its own group, never an empty flush before
        // it), and the empty batch.
        let (mut a, mut b) = pair(1492);
        a.set_compression(true);
        b.set_compression(true);
        // Framed size 8190 + 2-byte varuint = 8192; four
        // fill MAX_BATCH_GROUP (32768) exactly, the fifth
        // must open a second group.
        let packets: Vec<Vec<u8>> = (0..5u8)
            .map(|i| {
                let mut p = vec![i; 8190];
                p[0] = 0x2A;
                p[1] = i;
                p
            })
            .collect();
        assert_eq!(
            packets[0].len() + varuint_len(packets[0].len() as u64),
            MAX_BATCH_GROUP / 4
        );
        // One order index per group (split parts share
        // it), at datagram bytes 10..13: the exact-fit
        // four are order 0, the fifth alone is order 1.
        let orders = |ds: &[Vec<u8>]| -> Vec<u32> {
            let mut seen: Vec<u32> = Vec::new();
            for d in ds {
                let order =
                    u32::from_le_bytes([d[10], d[11], d[12], 0]);
                if seen.last() != Some(&order) {
                    seen.push(order);
                }
            }
            seen
        };
        let datagrams = a.encapsulate_batch_at(&packets, 0.0);
        assert_eq!(orders(&datagrams), vec![0, 1]);
        let mut got = Vec::new();
        for d in &datagrams {
            got.extend(b.handle_datagram(d, 0.1));
        }
        assert_eq!(got, packets);
        // One packet past the ceiling, then a small one:
        // the oversize packet is a group of its own and
        // the small packet a second, both delivered.
        let big = vec![0x5Au8; MAX_BATCH_GROUP + 1000];
        let packets = vec![big, vec![0x2A, 9]];
        let datagrams = a.encapsulate_batch_at(&packets, 1.0);
        assert_eq!(orders(&datagrams), vec![2, 3]);
        let mut got = Vec::new();
        for d in &datagrams {
            got.extend(b.handle_datagram(d, 1.1));
        }
        assert_eq!(got, packets);
        // Empty batch: no datagrams, no ordinal consumed.
        let before = a.next_send_ordinal();
        assert!(a
            .encapsulate_batch_at::<Vec<u8>>(&[], 2.0)
            .is_empty());
        assert_eq!(a.next_send_ordinal(), before);
    }

    #[test]
    fn bh_wave26_nack_single_sort_dedup_exact() {
        // BH-wave26: the NACK path sorts once, on
        // (ordinal, seq) pairs, and dedups there instead
        // of sorting + deduping the seqs first. Pin the
        // exact observable result for the shapes that
        // dedup must collapse: a range record overlapping
        // reversed, duplicated single records, plus
        // duplicated unknown seqs. Oldest-first order,
        // the per-tick cap, the per-second window count,
        // and the loss-signal totals must match the
        // two-sort path exactly — duplicates and
        // unknowns consume no budget and resend nothing.
        let (mut a, _b) = pair(1492);
        for i in 0..70u8 {
            a.encapsulate_batch_at(&[vec![0x2A, i]], 0.0);
        }
        // 1 range (0..=69) + each seq twice as singles in
        // reverse + unknown 9999 twice and 8888 once.
        let mut nack = vec![0xA0];
        nack.extend_from_slice(&144u16.to_be_bytes());
        nack.push(0); // range record
        nack.extend_from_slice(&0u32.to_le_bytes()[..3]);
        nack.extend_from_slice(&69u32.to_le_bytes()[..3]);
        for seq in (0..70u32).rev() {
            for _ in 0..2 {
                nack.push(1); // single record
                nack.extend_from_slice(&seq.to_le_bytes()[..3]);
            }
        }
        for seq in [9999u32, 9999, 8888] {
            nack.push(1);
            nack.extend_from_slice(&seq.to_le_bytes()[..3]);
        }
        a.handle_datagram(&nack, 0.1);
        let immediate = a.take_outgoing();
        assert_eq!(immediate.len(), MAX_RESEND_PER_TICK);
        let markers: Vec<u8> =
            immediate.iter().map(|d| marker(d)).collect();
        assert_eq!(
            markers,
            (0..MAX_RESEND_PER_TICK as u8).collect::<Vec<_>>()
        );
        assert_eq!(a.nack_window_count, MAX_RESEND_PER_TICK);
        // Remainder expedited to tick, still oldest-first,
        // each exactly once.
        let ticked = a.tick(0.15);
        let markers: Vec<u8> = ticked.iter().map(|d| marker(d)).collect();
        assert_eq!(
            markers,
            (MAX_RESEND_PER_TICK as u8..70).collect::<Vec<_>>()
        );
        let signals = a.drain_loss_signals();
        assert_eq!(signals.nack_resent_datagrams, 70);
        assert_eq!(
            signals.nack_resent_bytes,
            70 * immediate[0].len() as u64
        );
        // Second NACK naming the resent copies (fresh seqs
        // 70..=139, oldest ordinal = seq 70 / marker 0,
        // newest = seq 139 / marker 69), duplicated and
        // reversed: exactly two resends, oldest first.
        let mut nack = vec![0xA0];
        nack.extend_from_slice(&5u16.to_be_bytes());
        for seq in [139u32, 70, 139, 70, 9999] {
            nack.push(1);
            nack.extend_from_slice(&seq.to_le_bytes()[..3]);
        }
        a.handle_datagram(&nack, 0.2);
        let resent = a.take_outgoing();
        let markers: Vec<u8> = resent.iter().map(|d| marker(d)).collect();
        assert_eq!(markers, vec![0, 69]);
        assert_eq!(a.nack_window_count, MAX_RESEND_PER_TICK + 2);
        assert_eq!(a.drain_loss_signals().nack_resent_datagrams, 2);
        assert!(!a.disconnected);
    }

    #[test]
    fn bh_wave27_ack_nack_datagrams_streamed_exact() {
        // BH-wave27: records stream into the datagram with
        // the count patched on flush, no intermediate
        // record vec. Pin chunk boundaries and patched
        // counts exactly: exact-fit max_len, tiny max_len
        // (clamped to one range record), empty input, and
        // the u16 record-count ceiling under a huge
        // max_len.
        assert!(build_ack_datagrams(&[], 1464).is_empty());
        assert!(build_nack_datagrams(&[], 0).is_empty());
        // Records: range 0..=2 (7B), single 10 (4B),
        // range 20..=21 (7B), single 100 (4B).
        let seqs = [0, 1, 2, 10, 20, 21, 100];
        let d = build_ack_datagrams(&seqs, 14);
        assert_eq!(d.len(), 2);
        assert!(d.iter().all(|x| x.len() == 14 && x[0] == 0xC0));
        assert_eq!(u16::from_be_bytes([d[0][1], d[0][2]]), 2);
        assert_eq!(u16::from_be_bytes([d[1][1], d[1][2]]), 2);
        assert_eq!(parse_ack_records(&d[0][1..]), vec![0, 1, 2, 10]);
        assert_eq!(parse_ack_records(&d[1][1..]), vec![20, 21, 100]);
        // Tiny max_len clamps to 10: no datagram exceeds
        // it, nothing is lost or reordered, NACK id kept.
        let d = build_nack_datagrams(&seqs, 1);
        assert!(d.iter().all(|x| x.len() <= 10 && x[0] == 0xA0));
        let flat: Vec<u32> = d
            .iter()
            .flat_map(|x| parse_ack_records(&x[1..]))
            .collect();
        assert_eq!(flat, seqs);
        // 70_000 single records, huge max_len: split only
        // at the u16 ceiling, counts patched per chunk.
        let many: Vec<u32> = (0..140_000).step_by(2).collect();
        let d = build_ack_datagrams(&many, usize::MAX);
        assert_eq!(d.len(), 2);
        assert_eq!(
            u16::from_be_bytes([d[0][1], d[0][2]]),
            u16::MAX
        );
        assert_eq!(
            u16::from_be_bytes([d[1][1], d[1][2]]),
            (70_000u32 - u16::MAX as u32) as u16
        );
        let flat: Vec<u32> = d
            .iter()
            .flat_map(|x| parse_ack_records(&x[1..]))
            .collect();
        assert_eq!(flat, many);
    }

    #[test]
    fn bh_wave28_tick_resend_partition_exact_over_cap() {
        // BH-wave28: tick partitions the per-tick resend
        // prefix out of the expired set instead of sorting
        // all of it. Pin the exact set and order across
        // the cap boundary when both classes are expired:
        // 150 timeout-expired datagrams, the newest 50
        // also NACK-expedited. Tick 1 must resend those 50
        // (oldest first) then the 14 oldest timeout-only
        // entries; the remaining timeout entries follow
        // oldest-first over the next ticks, each exactly
        // once, with loss signals split by class.
        let (mut a, _b) = pair(1492);
        for i in 0..150u8 {
            a.encapsulate_batch_at(&[vec![0x2A, i]], 0.0);
        }
        assert_eq!(a.unacked_count(), 150);
        for seq in 100..150u32 {
            a.unacked.get_mut(&seq).unwrap().nack_pending = true;
        }
        let first = a.tick(3.0);
        assert_eq!(first.len(), MAX_RESEND_PER_TICK);
        let markers: Vec<u8> =
            first.iter().map(|d| marker(d)).collect();
        let mut expected: Vec<u8> = (100..150).collect();
        expected.extend(0..14);
        assert_eq!(markers, expected);
        let second = a.tick(3.1);
        assert_eq!(second.len(), MAX_RESEND_PER_TICK);
        let markers: Vec<u8> =
            second.iter().map(|d| marker(d)).collect();
        assert_eq!(markers, (14..78).collect::<Vec<_>>());
        let third = a.tick(3.2);
        let markers: Vec<u8> =
            third.iter().map(|d| marker(d)).collect();
        assert_eq!(markers, (78..100).collect::<Vec<_>>());
        assert_eq!(a.unacked_count(), 150);
        let signals = a.drain_loss_signals();
        assert_eq!(signals.nack_resent_datagrams, 50);
        assert_eq!(signals.timeout_resent_datagrams, 100);
        assert!(!a.disconnected);
    }

    #[test]
    fn bh_wave29_single_pass_batch_dispatch_exact() {
        // BH-wave29: batch dispatch is one frame walk
        // with checkpoint/rollback instead of BH-wave10
        // pre-validation plus a second dispatch walk.
        // Pin every observable the two walks produced:
        // valid dispatch (overlong prefix included),
        // malformed atomicity (staged packets rolled
        // back, budget restored, packets staged by an
        // earlier payload in the same datagram kept),
        // budget crossing with a well-formed tail
        // (earlier packets dispatch, teardown signalled)
        // vs a malformed tail (malformed wins: nothing
        // from the batch dispatches), and the per-batch
        // packet cap at exact fit and one past it.
        // Valid: empty frame charges budget, dispatches
        // nothing; overlong length prefix still passes.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget::default();
        let mut game = vec![vec![0x01]];
        c.handle_batch(
            &[0, 0x82, 0x00, 0x2A, 1, 1, 0x2B],
            &mut game,
            &mut budget,
        );
        assert_eq!(game, vec![vec![0x01], vec![0x2A, 1], vec![0x2B]]);
        assert_eq!(budget.game_packets, 3);
        assert_eq!(budget.game_bytes, 3);
        assert!(!c.disconnected);
        // Malformed tail: the valid first packet is
        // rolled back, the earlier staged packet stays,
        // no budget is charged, teardown signals once.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget::default();
        let mut game = vec![vec![0x01]];
        c.handle_batch(&[2, 0x2A, 1, 9, 0x2B], &mut game, &mut budget);
        assert_eq!(game, vec![vec![0x01]]);
        assert_eq!(budget.game_packets, 0);
        assert_eq!(budget.game_bytes, 0);
        assert!(c.disconnected);
        assert_eq!(c.drain_events(), vec![ConnectionEvent::Disconnected]);
        // Budget crossing, well-formed tail: the packet
        // before the crossing dispatches, the crossing
        // packet charges nothing, teardown signals.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget {
            game_packets: MAX_GAME_PACKETS_PER_DATAGRAM - 1,
            ..Default::default()
        };
        let mut game = Vec::new();
        c.handle_batch(&[1, 0x2A, 1, 0x2B, 1, 0x2C], &mut game, &mut budget);
        assert_eq!(game, vec![vec![0x2A]]);
        assert_eq!(budget.game_packets, MAX_GAME_PACKETS_PER_DATAGRAM);
        assert_eq!(budget.game_bytes, 1);
        assert!(c.disconnected);
        // Budget crossing, malformed tail: pre-validation
        // judged the whole batch first, so the malformed
        // tail still makes it atomic — even the packet
        // before the crossing is rolled back and the
        // budget restored to the checkpoint.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget {
            game_packets: MAX_GAME_PACKETS_PER_DATAGRAM - 1,
            ..Default::default()
        };
        let mut game = Vec::new();
        c.handle_batch(&[1, 0x2A, 1, 0x2B, 9, 0x2C], &mut game, &mut budget);
        assert!(game.is_empty());
        assert_eq!(
            budget.game_packets,
            MAX_GAME_PACKETS_PER_DATAGRAM - 1
        );
        assert_eq!(budget.game_bytes, 0);
        assert!(c.disconnected);
        // Byte-budget crossing behind a malformed tail
        // is atomic the same way.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget {
            game_bytes: MAX_GAME_BYTES_PER_DATAGRAM - 1,
            ..Default::default()
        };
        let mut game = Vec::new();
        c.handle_batch(
            &[1, 0x2A, 2, 0x2B, 0x2C, 9, 0x2D],
            &mut game,
            &mut budget,
        );
        assert!(game.is_empty());
        assert_eq!(budget.game_bytes, MAX_GAME_BYTES_PER_DATAGRAM - 1);
        assert_eq!(budget.game_packets, 0);
        assert!(c.disconnected);
        // Packet cap exact fit: MAX empty frames charge
        // the whole packet budget and signal nothing.
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget::default();
        let mut game = Vec::new();
        c.handle_batch(
            &vec![0u8; MAX_PACKETS_PER_BATCH],
            &mut game,
            &mut budget,
        );
        assert!(game.is_empty());
        assert_eq!(budget.game_packets, MAX_PACKETS_PER_BATCH);
        assert!(!c.disconnected);
        // One past the cap: malformed, rolled back whole
        // (no budget charged for the exact-fit prefix).
        let mut c = Connection::new(addr(), 1492, 0);
        let mut budget = DispatchBudget::default();
        let mut game = Vec::new();
        c.handle_batch(
            &vec![0u8; MAX_PACKETS_PER_BATCH + 1],
            &mut game,
            &mut budget,
        );
        assert!(game.is_empty());
        assert_eq!(budget.game_packets, 0);
        assert!(c.disconnected);
    }

    #[test]
    fn bh_wave30_encapsulate_buffers_exact_sized() {
        // BH-wave30: datagram buffers reserve what they
        // will hold, not the full MTU budget, and the
        // datagram vec is sized from the split plan.
        // Wire bytes are unchanged.
        // Single small payload (rel 0): exact bytes, and
        // capacity near the datagram length instead of
        // budget + 4 = 1456 at MTU 1492.
        let mut a = Connection::new(addr(), 1492, 111);
        let payload = [0x03u8, 1, 2, 3, 4, 5, 6, 7];
        let datagrams = a.encapsulate(&payload, 0);
        assert_eq!(datagrams.len(), 1);
        assert_eq!(
            datagrams[0],
            vec![0x80, 0, 0, 0, 0x00, 0, 64, 0x03, 1, 2, 3, 4, 5, 6, 7]
        );
        assert!(
            datagrams[0].capacity() <= 64,
            "small datagram over-reserved: {}",
            datagrams[0].capacity()
        );
        // Split payload: budget 1452, rel-3 header 10,
        // chunk 1432; 13 full parts + a 10-byte tail part
        // = 14 datagrams, reserved in one allocation
        // (capacity == count, not the doubling growth's
        // 16), and the tail datagram reserves only its
        // own length (4 + 10 + 10 split header + 10).
        let payload: Vec<u8> =
            (0..18_626u32).map(|i| (i % 251) as u8).collect();
        let datagrams = a.encapsulate(&payload, RELIABLE_ORDERED);
        assert_eq!(datagrams.len(), 14);
        assert_eq!(datagrams.capacity(), datagrams.len());
        for d in &datagrams[..13] {
            assert_eq!(d.len(), 1456);
        }
        let last = datagrams.last().unwrap();
        assert_eq!(last.len(), 34);
        assert_eq!(&last[24..], &payload[18_616..]);
        assert!(
            last.capacity() <= 64,
            "tail datagram over-reserved: {}",
            last.capacity()
        );
    }

    #[test]
    fn bh_wave31_nack_unknown_seqs_filtered_before_sort_exact() {
        // BH-wave31: unknown NACK seqs are dropped before
        // the keyed sort instead of keyed `u64::MAX` into
        // it. Pin the exact observable result when a
        // 4097-seq unknown range (one range record, the
        // parser's span cap) rides with reversed,
        // duplicated known seqs: oldest-first immediate
        // resends under the per-tick cap, the remainder
        // expedited to tick, window count and loss
        // signals charged only for known seqs — the
        // unknowns consume no budget and resend nothing,
        // exactly as when they sorted last and were
        // discarded by the loop.
        let (mut a, _b) = pair(1492);
        for i in 0..70u8 {
            a.encapsulate_batch_at(&[vec![0x2A, i]], 0.0);
        }
        // 1 unknown range record (1000..=5096) + each
        // known seq twice as singles, reversed.
        let mut nack = vec![0xA0];
        nack.extend_from_slice(&141u16.to_be_bytes());
        nack.push(0); // range record
        nack.extend_from_slice(&1000u32.to_le_bytes()[..3]);
        nack.extend_from_slice(&5096u32.to_le_bytes()[..3]);
        for seq in (0..70u32).rev() {
            for _ in 0..2 {
                nack.push(1); // single record
                nack.extend_from_slice(&seq.to_le_bytes()[..3]);
            }
        }
        a.handle_datagram(&nack, 0.1);
        let immediate = a.take_outgoing();
        assert_eq!(immediate.len(), MAX_RESEND_PER_TICK);
        let markers: Vec<u8> =
            immediate.iter().map(|d| marker(d)).collect();
        assert_eq!(
            markers,
            (0..MAX_RESEND_PER_TICK as u8).collect::<Vec<_>>()
        );
        assert_eq!(a.nack_window_count, MAX_RESEND_PER_TICK);
        let ticked = a.tick(0.15);
        let markers: Vec<u8> = ticked.iter().map(|d| marker(d)).collect();
        assert_eq!(
            markers,
            (MAX_RESEND_PER_TICK as u8..70).collect::<Vec<_>>()
        );
        assert_eq!(a.drain_loss_signals().nack_resent_datagrams, 70);
        // All-unknown NACK (the resent copies now carry
        // seqs 70..=139, so 1000..=5096 names nothing
        // retained): no resend, no window charge, no
        // loss signal, no teardown.
        let mut nack = vec![0xA0];
        nack.extend_from_slice(&1u16.to_be_bytes());
        nack.push(0); // range record
        nack.extend_from_slice(&1000u32.to_le_bytes()[..3]);
        nack.extend_from_slice(&5096u32.to_le_bytes()[..3]);
        a.handle_datagram(&nack, 0.2);
        assert!(a.take_outgoing().is_empty());
        assert_eq!(a.nack_window_count, MAX_RESEND_PER_TICK);
        assert!(a.drain_loss_signals().is_empty());
        assert_eq!(a.unacked_count(), 70);
        assert!(!a.disconnected);
    }

    #[test]
    fn bh_wave32_flush_acks_reclaims_queue_buffer_exact() {
        // BH-wave32: `flush_acks` reclaims the seq buffer
        // into `ack_queue` instead of dropping it, so the
        // queue does not regrow through every doubling on
        // each flush cycle. Pin the exact wire bytes and
        // the retained capacity across two full
        // `ACK_FLUSH_AT` cycles plus a small flush.
        let mut c = Connection::new(addr(), 1492, 111);
        c.ack_queue = (0..64u32).collect();
        let cap = c.ack_queue.capacity();
        assert!(cap >= 64);
        let first = c.flush_acks();
        // One range record 0..=63 in one datagram.
        assert_eq!(
            first,
            vec![vec![0xC0, 0, 1, 0, 0, 0, 0, 63, 0, 0]]
        );
        assert!(c.ack_queue.is_empty());
        assert_eq!(c.ack_queue.capacity(), cap);
        // Second cycle refills the retained buffer with
        // no growth and emits identical bytes.
        c.ack_queue.extend(0..64u32);
        assert_eq!(c.ack_queue.capacity(), cap);
        assert_eq!(c.flush_acks(), first);
        assert!(c.ack_queue.is_empty());
        assert_eq!(c.ack_queue.capacity(), cap);
        // Small non-consecutive flush: two single
        // records, buffer still retained (bounded by the
        // `ACK_FLUSH_AT` burst, never regrown from zero).
        c.ack_queue.extend([5u32, 7]);
        assert_eq!(
            c.flush_acks(),
            vec![vec![0xC0, 0, 2, 1, 5, 0, 0, 1, 7, 0, 0]]
        );
        assert!(c.ack_queue.is_empty());
        assert_eq!(c.ack_queue.capacity(), cap);
        // Empty flush stays a no-op and keeps the buffer.
        assert!(c.flush_acks().is_empty());
        assert_eq!(c.ack_queue.capacity(), cap);
    }

    #[test]
    fn bh_wave33_ack_nack_datagram_buffers_exact_sized() {
        // BH-wave33: ACK/NACK chunk buffers reserve the
        // record bytes they will hold, not the full
        // `max_len`. Before, the common flush shape below
        // allocated mtu - 28 = 1464 bytes for a 10-byte
        // datagram (and the 64 KiB hint cap for a huge
        // pub-API `max_len`), capacity that stayed pinned
        // in `pending_outgoing` / the writer channel.
        // Wire bytes are unchanged in every case.
        // One range record (64 consecutive seqs, the
        // `ACK_FLUSH_AT` burst) at MTU 1492.
        let d = build_ack_datagrams(&(0..64u32).collect::<Vec<_>>(), 1464);
        assert_eq!(d, vec![vec![0xC0, 0, 1, 0, 0, 0, 0, 63, 0, 0]]);
        assert!(
            d[0].capacity() <= 64,
            "range ACK over-reserved: {}",
            d[0].capacity()
        );
        // One single record, and two singles under a huge
        // pub-API max_len (was the 64 KiB hint cap).
        let d = build_ack_datagrams(&[5], 1464);
        assert_eq!(d, vec![vec![0xC0, 0, 1, 1, 5, 0, 0]]);
        assert!(d[0].capacity() <= 64);
        let d = build_nack_datagrams(&[5, 7], usize::MAX);
        assert_eq!(d, vec![vec![0xA0, 0, 2, 1, 5, 0, 0, 1, 7, 0, 0]]);
        assert!(d[0].capacity() <= 64);
        // Chunked singles: every chunk reserves at most
        // its own fill (<= max_len, the short tail chunk
        // only its remaining bytes), boundaries and
        // patched counts exactly as BH-wave27 pinned.
        let seqs: Vec<u32> = (0..200).step_by(2).collect();
        let d = build_ack_datagrams(&seqs, 64);
        assert_eq!(d.len(), 7);
        assert!(d[..6].iter().all(|x| x.len() == 63));
        assert_eq!(d[6].len(), 43);
        assert!(d.iter().all(|x| x.capacity() <= 64));
        assert!(d[6].capacity() <= 48);
        let flat: Vec<u32> = d
            .iter()
            .flat_map(|x| parse_ack_records(&x[1..]))
            .collect();
        assert_eq!(flat, seqs);
        // The real caller path: `flush_acks` at MTU 1492
        // emits the same 10 bytes with no MTU-sized
        // allocation behind them.
        let mut c = Connection::new(addr(), 1492, 111);
        c.ack_queue = (0..64u32).collect();
        let d = c.flush_acks();
        assert_eq!(d, vec![vec![0xC0, 0, 1, 0, 0, 0, 0, 63, 0, 0]]);
        assert!(d[0].capacity() <= 64);
        // Empty input still allocates no datagram at all.
        assert!(build_ack_datagrams(&[], 1464).is_empty());
        assert!(build_nack_datagrams(&[], usize::MAX).is_empty());
    }
}
