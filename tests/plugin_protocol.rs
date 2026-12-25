//! Plugin API protocol test: simulated Bedrock client joins a
//! server running the showcase Python plugin (mob AI engine
//! OFF) and receives real sidebar/toast/form/bossbar packets;
//! /showcase ai spawns plugin-AI mobs visible as AddActor.
//! Client harness copied from join_integration.rs (same repo).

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


fn contains(c: &Client, id: u64, needle: &[u8]) -> bool {
    c.packets.iter().any(|(p, pkt, _)| {
        *p == id && pkt.windows(needle.len()).any(|w| w == needle)
    })
}

fn send_command(c: &mut Client, command: &str) {
    let mut payload = Vec::new();
    varuint(command.len() as u64, &mut payload);
    payload.extend_from_slice(command.as_bytes());
    varuint(0, &mut payload); // origin type player
    payload.extend_from_slice(&[9u8; 16]); // origin uuid
    varuint(5, &mut payload);
    payload.extend_from_slice(b"req-1");
    payload.push(0); // internal
    varuint(0, &mut payload); // version (zigzag 0)
    c.send_batch(&[packet(0x4D, &payload)]);
}

#[test]
fn showcase_plugin_packets_reach_simulated_client() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut config = pocketrust::config::Config::default();
    config.port = 0;
    config.view_distance = 4;
    config.data_dir = root.join("target/plugin-protocol-test");
    let _ = std::fs::remove_dir_all(&config.data_dir);
    let dst = config.data_dir.join("plugins/showcase-python");
    std::fs::create_dir_all(&dst).unwrap();
    let src = root.join("examples/plugins/showcase-python");
    for f in ["main.py", "velors.py", "velors-plugin.toml"] {
        std::fs::copy(src.join(f), dst.join(f)).unwrap();
    }
    config.seed_specified = true;
    // Flat world: no terrain bundle needed to start.
    config.world_type = "flat".to_string();
    config.mobai_engine =
        pocketrust::config::GenerationEngine::Java;
    // The whole point: vanilla mob AI OFF, plugin AI still runs.
    config.mob_ai_enabled = false;
    config.plugins_enabled = true;
    config.difficulty = 2;
    let handle = pocketrust::start_server(config)
        .expect("server starts");
    let server = SocketAddr::from(
        ([127, 0, 0, 1], handle.local_addr.port()));
    let mut c = Client::new(server);
    let client_guid: i64 = 0x1122_3344_5566_7788;

    let mut ping = vec![0x01];
    ping.extend_from_slice(&12345i64.to_be_bytes());
    ping.extend_from_slice(&MAGIC);
    ping.extend_from_slice(&client_guid.to_be_bytes());
    c.send_raw(&ping);
    recv_until(&c, 0x1C);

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
    ocr2.extend_from_slice(&client_guid.to_be_bytes());
    c.send_raw(&ocr2);
    recv_until(&c, 0x08);

    let mut conn_req = vec![0x09];
    conn_req.extend_from_slice(&client_guid.to_be_bytes());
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

    c.send_batch(&[packet(0xC1, &766u32.to_be_bytes())]);
    c.wait_until("NetworkSettings", |c| {
        c.has_packet(PK_NETWORK_SETTINGS)
    });
    std::thread::sleep(Duration::from_millis(100));

    let auth_claims = r#"{"xname":"TestPlayer","xid":"424242","leguuid":"12345678-1234-5678-1234-567812345678"}"#;
    let auth_jwt = format!("{}.{}.sig",
        b64url(br#"{"alg":"none"}"#),
        b64url(auth_claims.as_bytes()));
    let auth_json = format!(r#"{{"Token":"{}"}}"#, auth_jwt);
    let client_claims =
        r#"{"DeviceOS":7,"SkinId":"Standard_Custom","ArmSize":"wide"}"#;
    let client_jwt = format!("{}.{}.sig",
        b64url(br#"{"alg":"none"}"#),
        b64url(client_claims.as_bytes()));
    let mut blob = Vec::new();
    blob.extend_from_slice(&(auth_json.len() as u32).to_le_bytes());
    blob.extend_from_slice(auth_json.as_bytes());
    blob.extend_from_slice(
        &(client_jwt.len() as u32).to_le_bytes());
    blob.extend_from_slice(client_jwt.as_bytes());
    let mut login_payload = Vec::new();
    login_payload.extend_from_slice(&766u32.to_be_bytes());
    varuint(blob.len() as u64, &mut login_payload);
    login_payload.extend_from_slice(&blob);
    c.send_batch(&[packet(0x01, &login_payload)]);
    c.wait_until("ResourcePacksInfo", |c| {
        c.has_packet(PK_RESOURCE_PACKS_INFO)
    });
    c.send_batch(&[packet(0x08, &[3, 0, 0])]);
    c.wait_until("ResourcePackStack", |c| {
        c.has_packet(PK_RESOURCE_PACK_STACK)
    });
    c.send_batch(&[packet(0x08, &[4, 0, 0])]);
    c.wait_until("StartGame", |c| c.has_packet(PK_START_GAME));
    let mut radius_payload = Vec::new();
    varuint(8, &mut radius_payload);
    c.send_batch(&[packet(0x45, &radius_payload)]);
    c.wait_until("PLAYER_SPAWN", |c| {
        c.play_statuses().contains(&3)
    });
    c.send_batch(&[packet(0x71, &1u64.to_le_bytes())]);

    // Join handler: per-player sidebar objective + lines and a
    // toast must arrive as real packets.
    c.wait_until_timeout(
        "sidebar objective", Duration::from_secs(30),
        |c| contains(c, 0x6B, b"Showcase"));
    c.wait_until_timeout(
        "sidebar lines", Duration::from_secs(30),
        |c| contains(c, 0x6C, b"Welcome"));
    c.wait_until_timeout(
        "toast", Duration::from_secs(30),
        |c| contains(c, 0xBA, b"Try /showcase"));

    // /showcase -> modal form request + bossbar.
    send_command(&mut c, "/showcase");
    c.wait_until_timeout(
        "modal form", Duration::from_secs(30),
        |c| contains(c, 0x64, b"Pick one"));
    c.wait_until_timeout(
        "bossbar", Duration::from_secs(30),
        |c| contains(c, 0x4A, b"Showcase boss"));
    // Answer button 2 (clear UI) -> RemoveObjective arrives,
    // proving the SDK form callback ran server-side.
    let form_pkt = c.packets.iter()
        .find(|(id, pkt, _)| *id == 0x64
            && pkt.windows(8).any(|w| w == b"Pick one"))
        .map(|(_, pkt, _)| pkt.clone()).unwrap();
    let mut pos = 0usize;
    read_varuint(&form_pkt, &mut pos); // packet id
    let form_id = read_varuint(&form_pkt, &mut pos).unwrap();
    let mut resp = Vec::new();
    varuint(form_id, &mut resp);
    resp.push(1); // response present
    varuint(1, &mut resp);
    resp.extend_from_slice(b"2");
    c.send_batch(&[packet(0x65, &resp)]);
    c.wait_until_timeout(
        "sidebar cleared by form callback",
        Duration::from_secs(30),
        |c| c.has_packet(0x6A));

    // /showcase ai -> plugin-AI mobs spawn (AddActor) even
    // though mob-ai-enabled=false.
    let actors_before = c.packets.iter()
        .filter(|(id, _, _)| *id == 0x0D).count();
    send_command(&mut c, "/showcase ai");
    c.wait_until_timeout(
        "plugin-AI mobs AddActor", Duration::from_secs(30),
        |c| c.packets.iter()
            .filter(|(id, _, _)| *id == 0x0D).count()
            >= actors_before + 4);

    // /showcase ui -> custom JSON UI payload in SetTitle
    // actionbar-json packet.
    send_command(&mut c, "/showcase ui");
    c.wait_until_timeout(
        "custom UI payload", Duration::from_secs(30),
        |c| contains(c, 0x58, b"velors-ui:1:showcase_hud:"));

    handle.shutdown();
}
