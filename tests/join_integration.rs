//! Simulated Bedrock client over UDP loopback: offline ping,
//! OCR1/OCR2, RakNet connection request, RequestNetworkSettings,
//! Login, resource-pack flow, RequestChunkRadius; asserts
//! StartGame + LevelChunk + PLAYER_SPAWN PlayStatus arrive.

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
    /// (packet id, full packet bytes) in arrival order.
    packets: Vec<(u64, Vec<u8>)>,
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
                self.packets.push((id, pkt));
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
        let deadline = Instant::now() + Duration::from_secs(30);
        while !pred(self) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {}; packets seen: {:?}, raknet: {:?}",
                what,
                self.packets.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
                self.raknet_ids
            );
            if let Some(d) = self.recv_raw() {
                self.process_datagram(&d);
            }
        }
    }

    fn has_packet(&self, id: u64) -> bool {
        self.packets.iter().any(|(p, _)| *p == id)
    }

    fn play_statuses(&self) -> Vec<i32> {
        self.packets
            .iter()
            .filter(|(id, _)| *id == PK_PLAY_STATUS)
            .filter_map(|(_, pkt)| {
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

#[test]
fn simulated_client_joins_and_receives_chunks() {
    let mut config = Config::default();
    config.port = 0; // ephemeral
    config.view_distance = 4;
    let handle = pocketrust::start_server(config).expect("server starts");
    let server = SocketAddr::from(([127, 0, 0, 1], handle.local_addr.port()));
    let mut c = Client::new(server);
    let client_guid: i64 = 0x1122_3344_5566_7788;

    // 1. Offline ping -> pong 0x1C with MOTD naming protocol 766.
    let mut ping = vec![0x01];
    ping.extend_from_slice(&12345i64.to_be_bytes());
    ping.extend_from_slice(&MAGIC);
    ping.extend_from_slice(&client_guid.to_be_bytes());
    c.send_raw(&ping);
    let pong = recv_until(&c, 0x1C);
    let pong_text = String::from_utf8_lossy(&pong);
    assert!(pong_text.contains("MCPE;"), "pong: {}", pong_text);
    assert!(pong_text.contains(";766;1.21.50;"), "pong: {}", pong_text);

    // 2. OpenConnectionRequest1 (padded to MTU probe size).
    let mut ocr1 = vec![0x05];
    ocr1.extend_from_slice(&MAGIC);
    ocr1.push(11); // RakNet protocol
    ocr1.resize(1464, 0);
    c.send_raw(&ocr1);
    let reply1 = recv_until(&c, 0x06);
    assert_eq!(reply1[0], 0x06);

    // 3. OpenConnectionRequest2: magic + server address + MTU + GUID.
    let mut ocr2 = vec![0x07];
    ocr2.extend_from_slice(&MAGIC);
    // RakNet IPv4 address: version 4, inverted octets, BE port.
    ocr2.push(4);
    for octet in [127u8, 0, 0, 1] {
        ocr2.push(!octet);
    }
    ocr2.extend_from_slice(&server.port().to_be_bytes());
    ocr2.extend_from_slice(&1492u16.to_be_bytes());
    ocr2.extend_from_slice(&client_guid.to_be_bytes());
    c.send_raw(&ocr2);
    let reply2 = recv_until(&c, 0x08);
    assert_eq!(reply2[0], 0x08);

    // 4. RakNet ConnectionRequest (0x09) reliable-ordered, then
    //    NewIncomingConnection (0x13).
    let mut conn_req = vec![0x09];
    conn_req.extend_from_slice(&client_guid.to_be_bytes());
    conn_req.extend_from_slice(&999i64.to_be_bytes());
    conn_req.push(0); // security off
    c.send_connected(&conn_req, true);
    c.wait_until("connection accepted 0x10", |c| c.raknet_ids.contains(&0x10));

    let mut nic = vec![0x13];
    nic.push(4);
    for octet in [127u8, 0, 0, 1] {
        nic.push(!octet);
    }
    nic.extend_from_slice(&server.port().to_be_bytes());
    nic.extend_from_slice(&0u16.to_be_bytes()); // system addresses count-ish padding
    nic.extend_from_slice(&999i64.to_be_bytes()); // ping time
    nic.extend_from_slice(&1000i64.to_be_bytes()); // pong time
    c.send_connected(&nic, true);

    // 5. RequestNetworkSettings (protocol 766) -> NetworkSettings,
    //    after which compression framing turns on both ways.
    c.send_batch(&[packet(0xC1, &766u32.to_be_bytes())]);
    c.wait_until("NetworkSettings", |c| c.has_packet(PK_NETWORK_SETTINGS));
    // Give the session task a moment to apply the compression toggle
    // queued right behind the NetworkSettings batch.
    std::thread::sleep(Duration::from_millis(100));

    // 6. Login (offline JWT chain) -> PlayStatus 0 + ResourcePacksInfo.
    let auth_claims =
        r#"{"xname":"TestPlayer","xid":"424242","leguuid":"12345678-1234-5678-1234-567812345678"}"#;
    let auth_jwt = format!(
        "{}.{}.sig",
        b64url(br#"{"alg":"none"}"#),
        b64url(auth_claims.as_bytes())
    );
    // Real 1.21.50 clients send {"Token": jwt}, not {"chain": [...]}.
    // Regression: Rust only read "chain", so real players joined as
    // username "Player" with a fallback uuid.
    let auth_json = format!(r#"{{"Token":"{}"}}"#, auth_jwt);
    let client_claims = r#"{"DeviceOS":7,"SkinId":"Standard_Custom","ArmSize":"wide"}"#;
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
    login_payload.extend_from_slice(&766u32.to_be_bytes());
    varuint(blob.len() as u64, &mut login_payload);
    login_payload.extend_from_slice(&blob);
    c.send_batch(&[packet(0x01, &login_payload)]);
    c.wait_until("ResourcePacksInfo", |c| c.has_packet(PK_RESOURCE_PACKS_INFO));
    assert!(
        c.play_statuses().contains(&0),
        "login success PlayStatus, got {:?}",
        c.play_statuses()
    );

    // 7. Resource pack responses: 3 HAVE_ALL_PACKS -> stack,
    //    4 COMPLETED -> pre-spawn burst with StartGame.
    c.send_batch(&[packet(0x08, &[3, 0, 0])]);
    c.wait_until("ResourcePackStack", |c| c.has_packet(PK_RESOURCE_PACK_STACK));
    c.send_batch(&[packet(0x08, &[4, 0, 0])]);
    c.wait_until("StartGame", |c| c.has_packet(PK_START_GAME));

    // 8. RequestChunkRadius (varint 4 -> zigzag 8) -> LevelChunk(s)
    //    and PLAYER_SPAWN PlayStatus (3).
    let mut radius_payload = Vec::new();
    varuint(8, &mut radius_payload);
    c.send_batch(&[packet(0x45, &radius_payload)]);
    c.wait_until("LevelChunk + PLAYER_SPAWN", |c| {
        c.has_packet(PK_LEVEL_CHUNK) && c.play_statuses().contains(&3)
    });

    // 8b. Join-burst parity regression (diffed against the Python
    // server with the same login/seed/spawn): packet ids and order
    // through NetworkChunkPublisherUpdate must match exactly, then
    // 9 LevelChunks, then PLAYER_SPAWN. PlayerList must carry the
    // real username from the Token JWT.
    let expected_prefix: [u64; 29] = [
        0x8F, 0x02, 0x06, 0x07, 0x0B, 0x77, 0x7A, 0x1D, 0x4C, 0xBB,
        0xBC, 0x27, 0x31, 0x31, 0x31, 0x32, 0x32, 0x32, 0x32, 0x32,
        0x1F, 0x30, 0x91, 0x34, 0x3F, 0x0A, 0x2B, 0x46, 0x79,
    ];
    let ids: Vec<u64> = c.packets.iter().map(|(id, _)| *id).collect();
    assert_eq!(&ids[..29], &expected_prefix[..], "join burst prefix");
    assert!(
        ids[29..38].iter().all(|id| *id == PK_LEVEL_CHUNK),
        "9 nearest chunks before PLAYER_SPAWN, got {:?}",
        &ids[29..40]
    );
    assert_eq!(ids[38], PK_PLAY_STATUS, "PLAYER_SPAWN after chunks");
    let player_list = &c.packets[24].1;
    assert!(
        player_list.windows(10).any(|w| w == b"TestPlayer"),
        "PlayerList carries Token username"
    );

    // 9. SetLocalPlayerAsInitialized should not break the session;
    //    a chat packet afterwards still gets processed (echoed back
    //    as a Text packet 0x09).
    c.send_batch(&[packet(0x71, &1u64.to_le_bytes())]);
    let mut text_payload = vec![1u8]; // type chat
    text_payload.push(0); // needs translation
    // source name string
    varuint("TestPlayer".len() as u64, &mut text_payload);
    text_payload.extend_from_slice(b"TestPlayer");
    varuint("hello".len() as u64, &mut text_payload);
    text_payload.extend_from_slice(b"hello");
    varuint(0, &mut text_payload); // xuid
    varuint(0, &mut text_payload); // platform chat id
    text_payload.push(0); // filtered message present flag-ish
    c.send_batch(&[packet(0x09, &text_payload)]);
    c.wait_until("chat echo Text packet", |c| c.has_packet(0x09));

    handle.shutdown();
}
