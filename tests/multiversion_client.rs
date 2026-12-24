//! Multi-version synthetic clients over UDP loopback: one
//! raw RakNet client per supported protocol (23), joining the
//! same server in parallel. Asserts StartGame, LevelChunk,
//! PLAYER_SPAWN, InventoryContent and CreativeContent arrive
//! for every protocol, that the creative menu carries the
//! leaf-litter substitute under its real name on clients that
//! do not know it (<786), that chat echoes in each family's
//! Text shape, and that a family-shaped PlayerAuthInput does
//! not kill the session. This is a synthetic client, NOT a
//! real Minecraft client of each version: wire shapes are
//! constructed from the same family deltas the translator
//! implements, so this proves server flow + identity, not
//! phone playability (see MULTIVERSION_MATRIX.md).

use std::collections::HashMap;
use std::io::Read;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use pocketrust::config::{Config, MAGIC};

const PK_PLAY_STATUS: u64 = 0x02;
const PK_START_GAME: u64 = 0x0B;
const PK_LEVEL_CHUNK: u64 = 0x3A;
const PK_NETWORK_SETTINGS: u64 = 0x8F;
const PK_RESOURCE_PACKS_INFO: u64 = 0x06;
const PK_RESOURCE_PACK_STACK: u64 = 0x07;
// Heavy join packets, staggered after PLAYER_SPAWN (tick_join_packets).
const PK_AVAILABLE_COMMANDS: u64 = 0x4C;
const PK_CREATIVE_CONTENT: u64 = 0x91;
const PK_PLAYER_LIST: u64 = 0x3F;
const PK_CRAFTING_DATA: u64 = 0x34;
const HEAVY_JOIN: [u64; 4] = [
    PK_AVAILABLE_COMMANDS,
    PK_CREATIVE_CONTENT,
    PK_PLAYER_LIST,
    PK_CRAFTING_DATA,
];

fn varuint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let mut b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn read_varuint(data: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result: u64 = 0;
    let mut shift = 0;
    loop {
        let b = *data.get(*pos)?;
        *pos += 1;
        result |= ((b & 0x7F) as u64) << shift;
        if b & 0x80 == 0 {
            return Some(result);
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

fn packet(id: u64, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    varuint(id, &mut out);
    out.extend_from_slice(payload);
    out
}

fn b64url(data: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[n as usize & 63] as char);
        }
    }
    out
}

struct Client {
    sock: UdpSocket,
    seq: u32,
    msg_index: u32,
    order_index: u32,
    /// Server batches carry a compression type byte after NetworkSettings.
    server_compression: bool,
    /// We must send batches with the 0xFF stored marker after that.
    client_compression: bool,
    splits: HashMap<u16, (u32, HashMap<u32, Vec<u8>>)>,
    /// (packet id, full packet bytes, arrival instant) in arrival order.
    packets: Vec<(u64, Vec<u8>, Instant)>,
    /// RakNet-internal payload ids (e.g. 0x10 connection accepted).
    raknet_ids: Vec<u8>,
}

impl Client {
    fn new(server: SocketAddr) -> Self {
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.connect(server).unwrap();
        sock.set_read_timeout(Some(Duration::from_millis(250))).unwrap();
        Self {
            sock,
            seq: 0,
            msg_index: 0,
            order_index: 0,
            server_compression: false,
            client_compression: false,
            splits: HashMap::new(),
            packets: Vec::new(),
            raknet_ids: Vec::new(),
        }
    }

    fn send_raw(&self, data: &[u8]) {
        self.sock.send(data).unwrap();
    }

    fn recv_raw(&self) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; 65536];
        match self.sock.recv(&mut buf) {
            Ok(n) => {
                buf.truncate(n);
                Some(buf)
            }
            Err(_) => None,
        }
    }

    /// Send one connected payload as a reliable-ordered frame-set
    /// (reliability 3), or reliability 0 when `reliable` is false.
    fn send_connected(&mut self, payload: &[u8], reliable: bool) {
        let reliability: u8 = if reliable { 3 } else { 0 };
        let mut enc = Vec::new();
        enc.push(reliability << 5);
        enc.extend_from_slice(&((payload.len() * 8) as u16).to_be_bytes());
        if reliable {
            enc.extend_from_slice(&self.msg_index.to_le_bytes()[..3]);
            self.msg_index += 1;
            enc.extend_from_slice(&self.order_index.to_le_bytes()[..3]);
            self.order_index += 1;
            enc.push(0); // order channel
        }
        enc.extend_from_slice(payload);
        let mut dgram = vec![0x80];
        dgram.extend_from_slice(&self.seq.to_le_bytes()[..3]);
        self.seq += 1;
        dgram.extend_from_slice(&enc);
        self.send_raw(&dgram);
    }

    fn send_batch(&mut self, packets: &[Vec<u8>]) {
        let mut body = Vec::new();
        for p in packets {
            varuint(p.len() as u64, &mut body);
            body.extend_from_slice(p);
        }
        let mut payload = vec![0xFE];
        if self.client_compression {
            payload.push(0xFF); // stored
        }
        payload.extend_from_slice(&body);
        self.send_connected(&payload, true);
    }

    fn send_ack(&self, seq: u32) {
        let mut ack = vec![0xC0];
        ack.extend_from_slice(&1u16.to_be_bytes());
        ack.push(1);
        ack.extend_from_slice(&seq.to_le_bytes()[..3]);
        self.send_raw(&ack);
    }

    fn handle_payload(&mut self, payload: &[u8]) {
        let Some(&first) = payload.first() else { return };
        if first != 0xFE {
            self.raknet_ids.push(first);
            return;
        }
        let mut body: Vec<u8> = payload[1..].to_vec();
        if self.server_compression {
            let Some((&ctype, rest)) = body.split_first() else { return };
            body = match ctype {
                0x00 => {
                    let mut dec = flate2::read::DeflateDecoder::new(rest);
                    let mut out = Vec::new();
                    if dec.read_to_end(&mut out).is_err() {
                        return;
                    }
                    out
                }
                0xFF => rest.to_vec(),
                _ => return,
            };
        }
        let mut pos = 0usize;
        while pos < body.len() {
            let Some(len) = read_varuint(&body, &mut pos) else { break };
            let len = len as usize;
            if pos + len > body.len() {
                break;
            }
            let pkt = body[pos..pos + len].to_vec();
            pos += len;
            let mut p = 0usize;
            if let Some(id) = read_varuint(&pkt, &mut p) {
                let id = id & 0x3FF;
                if id == PK_NETWORK_SETTINGS {
                    // Subsequent server batches are compression-framed,
                    // and ours must be too.
                    self.server_compression = true;
                    self.client_compression = true;
                }
                self.packets.push((id, pkt, Instant::now()));
            }
        }
    }

    fn process_datagram(&mut self, data: &[u8]) {
        let Some(&first) = data.first() else { return };
        if first == 0xC0 || first == 0xA0 {
            return; // ACK/NACK
        }
        if first & 0x80 == 0 {
            return;
        }
        if data.len() < 4 {
            return;
        }
        let seq = data[1] as u32 | (data[2] as u32) << 8 | (data[3] as u32) << 16;
        self.send_ack(seq);
        let mut pos = 4usize;
        while pos < data.len() {
            let flags = data[pos];
            pos += 1;
            if pos + 2 > data.len() {
                break;
            }
            let len_bits = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
            pos += 2;
            let reliability = flags >> 5;
            let has_split = flags & 0x10 != 0;
            if matches!(reliability, 2 | 3 | 4 | 6 | 7) {
                pos += 3; // message index
            }
            if matches!(reliability, 1 | 3 | 4 | 7) {
                pos += 4; // order index + channel
            }
            let mut split = None;
            if has_split {
                if pos + 10 > data.len() {
                    break;
                }
                let total = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap());
                let sid = u16::from_be_bytes(data[pos + 4..pos + 6].try_into().unwrap());
                let idx = u32::from_be_bytes(data[pos + 6..pos + 10].try_into().unwrap());
                pos += 10;
                split = Some((total, sid, idx));
            }
            let len = len_bits / 8;
            if pos + len > data.len() {
                break;
            }
            let part = data[pos..pos + len].to_vec();
            pos += len;
            match split {
                None => self.handle_payload(&part),
                Some((total, sid, idx)) => {
                    let entry = self.splits.entry(sid).or_insert_with(|| (total, HashMap::new()));
                    entry.1.insert(idx, part);
                    if entry.1.len() as u32 >= total {
                        let (_, parts) = self.splits.remove(&sid).unwrap();
                        let mut full = Vec::new();
                        for i in 0..total {
                            if let Some(p) = parts.get(&i) {
                                full.extend_from_slice(p);
                            }
                        }
                        self.handle_payload(&full);
                    }
                }
            }
        }
    }

    /// Pump datagrams until `pred` holds or the deadline passes.
    fn wait_until<F: Fn(&Client) -> bool>(&mut self, what: &str, pred: F) {
        self.wait_until_timeout(what, Duration::from_secs(30), pred)
    }

    fn wait_until_timeout<F: Fn(&Client) -> bool>(
        &mut self,
        what: &str,
        timeout: Duration,
        pred: F,
    ) {
        let deadline = Instant::now() + timeout;
        while !pred(self) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {}; packets seen: {:?}, raknet: {:?}",
                what,
                self.packets.iter().map(|(id, _, _)| *id).collect::<Vec<_>>(),
                self.raknet_ids
            );
            if let Some(d) = self.recv_raw() {
                self.process_datagram(&d);
            }
        }
    }

    fn has_packet(&self, id: u64) -> bool {
        self.packets.iter().any(|(p, _, _)| *p == id)
    }

    /// Index + arrival instant of the first packet with this id.
    fn first_packet(&self, id: u64) -> Option<(usize, Instant)> {
        self.packets
            .iter()
            .position(|(p, _, _)| *p == id)
            .map(|i| (i, self.packets[i].2))
    }

    fn play_statuses(&self) -> Vec<i32> {
        self.packets
            .iter()
            .filter(|(id, _, _)| *id == PK_PLAY_STATUS)
            .filter_map(|(_, pkt, _)| {
                let mut pos = 0usize;
                read_varuint(pkt, &mut pos)?;
                let b: [u8; 4] = pkt.get(pos..pos + 4)?.try_into().ok()?;
                Some(i32::from_be_bytes(b))
            })
            .collect()
    }
}

fn recv_until(c: &Client, id: u8) -> Vec<u8> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        assert!(Instant::now() < deadline, "timed out waiting for {:#04x}", id);
        if let Some(d) = c.recv_raw() {
            if d.first() == Some(&id) {
                return d;
            }
        }
    }
}

const PROTOCOLS: [u32; 23] = [
    685, 686, 712, 729, 748, 766, 776, 786, 800, 818, 819,
    827, 844, 859, 898, 924, 944, 975, 1001, 2168, 2169,
    2193, 2225,
];
const PK_TEXT: u64 = 0x09;
const PK_INVENTORY_CONTENT: u64 = 0x31;
const PK_ITEM_REGISTRY: u64 = 162;
const PK_DISCONNECT: u64 = 0x05;

fn string(out: &mut Vec<u8>, value: &str) {
    varuint(value.len() as u64, out);
    out.extend_from_slice(value.as_bytes());
}

fn join_client(server: SocketAddr, protocol: u32) -> Client {
    let mut c = Client::new(server);
    let guid: i64 = 0x1122_3344_0000_0000 | protocol as i64;
    let mut ocr1 = vec![0x05];
    ocr1.extend_from_slice(&MAGIC);
    ocr1.push(11);
    ocr1.resize(1464, 0);
    c.send_raw(&ocr1);
    recv_until(&c, 0x06);
    let mut ocr2 = vec![0x07];
    ocr2.extend_from_slice(&MAGIC);
    ocr2.push(4);
    for octet in [127u8, 0, 0, 1] {
        ocr2.push(!octet);
    }
    ocr2.extend_from_slice(&server.port().to_be_bytes());
    ocr2.extend_from_slice(&1492u16.to_be_bytes());
    ocr2.extend_from_slice(&guid.to_be_bytes());
    c.send_raw(&ocr2);
    recv_until(&c, 0x08);
    let mut conn_req = vec![0x09];
    conn_req.extend_from_slice(&guid.to_be_bytes());
    conn_req.extend_from_slice(&999i64.to_be_bytes());
    conn_req.push(0);
    c.send_connected(&conn_req, true);
    c.wait_until("connection accepted", |c| {
        c.raknet_ids.contains(&0x10)
    });
    let mut nic = vec![0x13];
    nic.push(4);
    for octet in [127u8, 0, 0, 1] {
        nic.push(!octet);
    }
    nic.extend_from_slice(&server.port().to_be_bytes());
    nic.extend_from_slice(&0u16.to_be_bytes());
    nic.extend_from_slice(&999i64.to_be_bytes());
    nic.extend_from_slice(&1000i64.to_be_bytes());
    c.send_connected(&nic, true);
    c.send_batch(&[packet(0xC1, &protocol.to_be_bytes())]);
    c.wait_until("NetworkSettings", |c| {
        c.has_packet(PK_NETWORK_SETTINGS)
    });
    std::thread::sleep(Duration::from_millis(100));
    let name = format!("MV{}", protocol);
    let auth_claims = format!(
        r#"{{"xname":"{}","xid":"{}","leguuid":"12345678-1234-5678-1234-{:012}"}}"#,
        name, protocol, protocol
    );
    let auth_jwt = format!(
        "{}.{}.sig",
        b64url(br#"{"alg":"none"}"#),
        b64url(auth_claims.as_bytes())
    );
    let auth_json = format!(r#"{{"Token":"{}"}}"#, auth_jwt);
    let client_claims =
        r#"{"DeviceOS":7,"SkinId":"Standard_Custom","ArmSize":"wide"}"#;
    let client_jwt = format!(
        "{}.{}.sig",
        b64url(br#"{"alg":"none"}"#),
        b64url(client_claims.as_bytes())
    );
    let mut blob = Vec::new();
    blob.extend_from_slice(&(auth_json.len() as u32).to_le_bytes());
    blob.extend_from_slice(auth_json.as_bytes());
    blob.extend_from_slice(&(client_jwt.len() as u32).to_le_bytes());
    blob.extend_from_slice(client_jwt.as_bytes());
    let mut login_payload = Vec::new();
    login_payload.extend_from_slice(&protocol.to_be_bytes());
    varuint(blob.len() as u64, &mut login_payload);
    login_payload.extend_from_slice(&blob);
    c.send_batch(&[packet(0x01, &login_payload)]);
    c.wait_until("ResourcePacksInfo", |c| {
        c.has_packet(PK_RESOURCE_PACKS_INFO)
    });
    assert!(
        c.play_statuses().contains(&0),
        "protocol {} login success, got {:?}",
        protocol,
        c.play_statuses()
    );
    c.send_batch(&[packet(0x08, &[3, 0, 0])]);
    c.wait_until("ResourcePackStack", |c| {
        c.has_packet(PK_RESOURCE_PACK_STACK)
    });
    c.send_batch(&[packet(0x08, &[4, 0, 0])]);
    c.wait_until("StartGame", |c| c.has_packet(PK_START_GAME));
    let mut radius_payload = Vec::new();
    varuint(4, &mut radius_payload); // zigzag radius 2
    c.send_batch(&[packet(0x45, &radius_payload)]);
    c.wait_until_timeout(
        "LevelChunk + PLAYER_SPAWN",
        Duration::from_secs(60),
        |c| {
            c.has_packet(PK_LEVEL_CHUNK)
                && c.play_statuses().contains(&3)
        },
    );
    c
}

fn chat_packet(protocol: u32, message: &str) -> Vec<u8> {
    let mut p = Vec::new();
    if protocol < 898 {
        p.push(1); // type chat
        p.push(0); // needs translation
        string(&mut p, &format!("MV{}", protocol));
        string(&mut p, message);
        string(&mut p, "");
        string(&mut p, "");
        p.push(0); // filtered present flag
    } else {
        p.push(0); // localize
        p.push(1); // category chat
        for _ in 0..3 {
            string(&mut p, "");
        }
        p.push(1); // text type chat
        string(&mut p, &format!("MV{}", protocol));
        string(&mut p, message);
        string(&mut p, ""); // xuid
        string(&mut p, ""); // platform
        p.push(0); // filtered absent
    }
    packet(0x09, &p)
}

fn auth_input_packet(protocol: u32) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&[0u8; 8]); // rotation
    for v in [0.5f32, 80.0, 0.5] {
        p.extend_from_slice(&v.to_le_bytes());
    }
    p.extend_from_slice(&[0u8; 8]); // move vector
    p.extend_from_slice(&0f32.to_le_bytes()); // head yaw
    if protocol >= 2193 {
        varuint(0, &mut p); // flag list empty
    } else if protocol >= 2168 {
        p.push(0); // flags absent
    } else if protocol >= 766 {
        p.push(0); // LEB128 bitset empty
    } else {
        p.extend_from_slice(&0u64.to_le_bytes());
    }
    varuint(1, &mut p); // input mode
    varuint(0, &mut p); // play mode
    varuint(0, &mut p); // interaction mode
    if protocol >= 748 {
        p.extend_from_slice(&[0u8; 8]); // interact rotation
    }
    varuint(1, &mut p); // tick
    p.extend_from_slice(&[0u8; 12]); // delta
    if protocol >= 2168 {
        // item txn / stack request / block actions /
        // vehicle rotation / predicted vehicle: absent.
        // 2168 wraps each option in a marker bool first.
        let options = if protocol >= 2193 { 5 } else { 5 };
        for _ in 0..options {
            p.push(0);
        }
    }
    p.extend_from_slice(&[0u8; 8]); // analog move
    if protocol >= 748 {
        p.extend_from_slice(&[0u8; 12]); // camera
    }
    if protocol >= 766 {
        p.extend_from_slice(&[0u8; 8]); // raw move
    }
    packet(0x90, &p)
}

#[test]
fn every_protocol_joins_chunks_creative_and_chat() {
    let mut config = Config::default();
    config.port = 0;
    config.view_distance = 4;
    config.max_players = 32;
    config.data_dir = std::env::temp_dir().join(format!(
        "velors-multiversion-client-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&config.data_dir);
    config.seed_specified = true;
    // Flat world + in-process mob engine: this test is
    // about protocol flow, not generation (the lane copy
    // has no sidecar data beside it).
    config.world_type = "flat".to_string();
    config.mobai_engine =
        pocketrust::config::GenerationEngine::Java;
    let handle =
        pocketrust::start_server(config).expect("server starts");
    let server =
        SocketAddr::from(([127, 0, 0, 1], handle.local_addr.port()));
    let mut threads = Vec::new();
    for protocol in PROTOCOLS {
        threads.push(std::thread::spawn(move || {
            let mut c = join_client(server, protocol);
            assert!(
                c.has_packet(PK_INVENTORY_CONTENT),
                "protocol {} inventory content",
                protocol
            );
            if protocol >= 776 {
                assert!(
                    c.has_packet(PK_ITEM_REGISTRY),
                    "protocol {} item registry",
                    protocol
                );
            }
            // CreativeContent is a staggered heavy packet.
            c.wait_until_timeout(
                "CreativeContent",
                Duration::from_secs(90),
                |c| c.has_packet(PK_CREATIVE_CONTENT),
            );
            let creative = c
                .packets
                .iter()
                .find(|(id, _, _)| *id == PK_CREATIVE_CONTENT)
                .map(|(_, pkt, _)| pkt.clone())
                .unwrap();
            if protocol < 786 {
                assert!(
                    creative
                        .windows(11)
                        .any(|w| w == b"Leaf Litter"),
                    "protocol {} creative leaf litter real name",
                    protocol
                );
            }
            // Family-shaped auth input, then chat echo proves
            // the session survived both.
            c.send_batch(&[auth_input_packet(protocol)]);
            let message = format!("hello-mv-{}", protocol);
            c.send_batch(&[chat_packet(protocol, &message)]);
            c.wait_until_timeout(
                "chat echo",
                Duration::from_secs(30),
                |c| {
                    c.packets.iter().any(|(id, pkt, _)| {
                        *id == PK_TEXT
                            && pkt
                                .windows(message.len())
                                .any(|w| w == message.as_bytes())
                    })
                },
            );
            assert!(
                !c.has_packet(PK_DISCONNECT),
                "protocol {} disconnected",
                protocol
            );
            let chunks = c
                .packets
                .iter()
                .filter(|(id, _, _)| *id == PK_LEVEL_CHUNK)
                .count();
            (protocol, chunks, c.packets.len())
        }));
    }
    let mut results = Vec::new();
    for thread in threads {
        results.push(thread.join().expect("client thread"));
    }
    results.sort();
    for (protocol, chunks, packets) in &results {
        println!(
            "MVCLIENT protocol={} chunks={} packets={}",
            protocol, chunks, packets
        );
        assert!(*chunks >= 1);
    }
    assert_eq!(results.len(), 23);
    handle.shutdown();
}
