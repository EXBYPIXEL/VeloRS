//! Client for the Bedrock worldgen sidecar process
//! (`tools/bedrock-sidecar/`, a separate Go binary that imports the
//! Bedrock worldgen library) plus the multi-version block/biome
//! substitute tables that translate between the Bedrock registry
//! version (1.26.70) and the velors registry version (1.21.50).
//!
//! Status: wired into the server. `lib.rs` declares
//! `pub mod bedrock_sidecar;` and
//! `server.rs::World::bedrock_generate_chunk` is the
//! production caller for the bedrock (default)
//! worldgenerator path: the process-wide shared client
//! ([`generate_chunk_shared`]) discovers the sidecar
//! binary, spawns it lazily on first use, runs the hello
//! handshake, and returns chunks already downgraded to
//! the velors registry (1.21.50) via the embedded
//! substitute tables. A crash mid-request is retried
//! exactly once on a fresh process; a client found dead
//! on a later call is respawned then, so a sidecar that
//! keeps crashing is not restarted in a tight loop, but
//! it is also not given up on permanently.
//! `server.rs` converts [`Chunk`] into
//! `worldgen::ChunkData` (same block order
//! `sub*4096 | lx<<8 | lz<<4 | ly`, same runtime hashes)
//! and carries the waterlogged bitmap / block entities /
//! entity spawns / pending ticks alongside it. A missing,
//! crashed or timed-out sidecar is an [`Error`] there; in
//! production (strict engines, EXBY 2026-12-23) that is a
//! clear boot/generation error -- `worldgenerator=bedrock`
//! never silently falls back to java/local terrain, so no
//! mixed-engine border is produced. The shared
//! client refuses a sidecar whose hello (game version,
//! Bedrock commit, registry state/name counts) does not
//! match the embedded substitute tables, before any
//! chunk is generated: a mismatched sidecar downgraded
//! through the wrong table would silently produce
//! wrong-registry terrain chunk by chunk. Refusing up
//! front makes the error uniform and the log names the
//! mismatch. Startup verifies the client synchronously
//! via [`shared_hello`] only when the bedrock generator
//! is selected (a java-selected server never spawns the
//! sidecar), and server stop calls [`shutdown_shared`].
//! A failed start also arms a cooldown inside the shared
//! slot, so callers already queued behind the spawn lock
//! fail fast with that error instead of each repeating
//! the spawn + hello handshake.
//! Std-only, so it can be reviewed
//! and tested on its own
//! (`rustc --edition=2021 --test src/bedrock_sidecar.rs`).
//!
//! Why a sidecar: Bedrock is PolyForm Noncommercial (with extra
//! permissions for running servers and for plugins that only call
//! its public API). velors is LGPL. Keeping Bedrock in its own
//! process, downloaded and built at install time and never vendored
//! into this repo, keeps the two licenses on their own binaries.
//! See `tools/bedrock-sidecar/README.md` and the `LICENSE.bedrock` /
//! `NOTICE.bedrock.md` / `ADDITIONAL-PERMISSIONS.bedrock.md` copies
//! there.
//!
//! IPC: length-prefixed binary frames over the child's
//! stdin/stdout; the full protocol is documented at the top of
//! `tools/bedrock-sidecar/main.go`. Requests may complete out of
//! order; each carries a request id. A crashed or hung sidecar is a
//! loud [`Error`], never a silently empty chunk.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------
// Dimensions and chunk data
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dimension {
    Overworld,
    Nether,
    End,
}

impl Dimension {
    fn wire(self) -> u8 {
        match self {
            Dimension::Overworld => 0,
            Dimension::Nether => 1,
            Dimension::End => 2,
        }
    }
    fn from_wire(v: u8) -> Option<Dimension> {
        match v {
            0 => Some(Dimension::Overworld),
            1 => Some(Dimension::Nether),
            2 => Some(Dimension::End),
            _ => None,
        }
    }
}

/// One 16x16x16 section: block-state runtime hashes (the same
/// FNV-1a hashes `codec::block_hash` computes) and biome ids, each
/// palette + 4096 indices in Bedrock subchunk order
/// `lx<<8 | lz<<4 | ly`.
#[derive(Clone, Debug)]
pub struct SubChunk {
    pub palette: Vec<i32>,
    pub indices: Box<[u16; 4096]>,
    pub biome_palette: Vec<u16>,
    pub biome_indices: Box<[u16; 4096]>,
}

impl SubChunk {
    pub fn block_hash(&self, lx: usize, ly: usize, lz: usize) -> i32 {
        self.palette[self.indices[lx << 8 | lz << 4 | ly] as usize]
    }
    pub fn biome_id(&self, lx: usize, ly: usize, lz: usize) -> u16 {
        self.biome_palette[self.biome_indices[lx << 8 | lz << 4 | ly] as usize]
    }
}

#[derive(Clone, Debug)]
pub struct BlockEntity {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Loot table path (e.g. `loot_tables/chests/...`), empty if none.
    pub loot_table: String,
    /// `LootTableSeed` from the block entity data, when present.
    pub loot_seed: Option<i64>,
    /// Full block entity data as a JSON object string.
    pub data_json: String,
}

#[derive(Clone, Debug)]
pub struct EntitySpawn {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub identifier: String,
    /// Spawn event, empty for the definition default.
    pub event: String,
    pub persistent: bool,
    /// What placed it (`village`, `end_spike`, ...).
    pub source: String,
    /// When > 0, only a possible spot: roll 1-in-`one_in` on first tick.
    pub one_in: i32,
    pub loot_table: String,
    /// Extra saved fields as a JSON object string, empty if none.
    pub nbt_json: String,
}

#[derive(Clone, Debug)]
pub struct PendingTick {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block_hash: i32,
    pub delay: i32,
}

#[derive(Clone, Debug)]
pub struct Chunk {
    pub dimension: Dimension,
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub min_y: i32,
    /// Bottom to top; `subchunks.len() * 16` is the world height.
    pub subchunks: Vec<SubChunk>,
    /// Waterlogged bitmap, bit `sub*4096 + (lx<<8|lz<<4|ly)`,
    /// LSB-first per byte. Overworld only; empty otherwise.
    pub water: Vec<u8>,
    pub block_entities: Vec<BlockEntity>,
    pub entities: Vec<EntitySpawn>,
    pub ticks: Vec<PendingTick>,
}

impl Chunk {
    pub fn height(&self) -> i32 {
        self.subchunks.len() as i32 * 16
    }
    /// Block-state hash at local (lx, lz) and world y.
    pub fn block_hash(&self, lx: usize, y: i32, lz: usize) -> Option<i32> {
        let ly = y - self.min_y;
        if !(0..self.height()).contains(&ly) {
            return None;
        }
        let sub = &self.subchunks[(ly / 16) as usize];
        Some(sub.block_hash(lx, (ly % 16) as usize, lz))
    }
    pub fn waterlogged(&self, lx: usize, y: i32, lz: usize) -> bool {
        let ly = y - self.min_y;
        if !(0..self.height()).contains(&ly) || self.water.is_empty() {
            return false;
        }
        let bit = (ly as usize / 16) * 4096 + (lx << 8 | lz << 4 | (ly as usize % 16));
        self.water.get(bit >> 3).is_some_and(|b| b & (1 << (bit & 7)) != 0)
    }
    pub fn non_air_count(&self, air_hash: i32) -> usize {
        self.subchunks
            .iter()
            .map(|s| {
                s.indices
                    .iter()
                    .filter(|&&i| s.palette[i as usize] != air_hash)
                    .count()
            })
            .sum()
    }
}

// ---------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------

#[derive(Debug)]
pub enum Error {
    /// Could not start the sidecar binary.
    Spawn(std::io::Error),
    /// The sidecar process died (or its stdout closed). Carries the
    /// tail of its stderr for diagnosis.
    Crashed { stderr_tail: String },
    /// No response within the caller's timeout. The request may
    /// still complete inside the sidecar; its late answer is dropped.
    Timeout { request_id: u32 },
    /// The sidecar answered with an error frame.
    Sidecar(String),
    /// Framing/decoding violation: the peer is not speaking the
    /// documented protocol (wrong binary/version?).
    Protocol(String),
    /// Substitute-table parse/validation failure.
    Table(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Spawn(e) => write!(f, "bedrock sidecar: spawn failed: {e}"),
            Error::Crashed { stderr_tail } => {
                write!(f, "bedrock sidecar: process crashed; stderr tail:\n{stderr_tail}")
            }
            Error::Timeout { request_id } => {
                write!(f, "bedrock sidecar: request {request_id} timed out")
            }
            Error::Sidecar(m) => write!(f, "bedrock sidecar: {m}"),
            Error::Protocol(m) => write!(f, "bedrock sidecar: protocol error: {m}"),
            Error::Table(m) => write!(f, "substitute table: {m}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

// ---------------------------------------------------------------------
// Sidecar process client
// ---------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct SidecarConfig {
    /// Path to the built `bedrock-sidecar` binary.
    pub program: PathBuf,
    /// Bedrock registry data dir (`overworld/testdata` in the pinned
    /// Bedrock checkout). `None` lets the sidecar search its defaults
    /// (env vars, `./.bedrock/worldgen/...`).
    pub data_dir: Option<PathBuf>,
    /// Per-generator chunk cache size inside the sidecar.
    pub cache_size: usize,
}

impl SidecarConfig {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        SidecarConfig {
            program: program.into(),
            data_dir: None,
            cache_size: 512,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Hello {
    pub protocol: u16,
    pub game_version: String,
    pub bedrock_commit: String,
    pub state_count: u32,
    pub block_name_count: u32,
    pub biome_count: u32,
}

#[derive(Clone, Debug)]
pub struct RegistryState {
    pub hash: i32,
    pub name: String,
    pub is_default: bool,
    /// (key, NBT tag, canonical value) sorted by key. Tag 1 = byte
    /// (value "true"/"false"), 3 = int, 8 = string.
    pub props: Vec<(String, u8, String)>,
}

#[derive(Clone, Debug)]
pub struct RegistryDump {
    pub states: Vec<RegistryState>,
    /// (id, "minecraft:name") sorted by id.
    pub biomes: Vec<(u32, String)>,
}

type Pending = Arc<Mutex<HashMap<u32, mpsc::Sender<Result<Vec<u8>>>>>>;

pub struct BedrockSidecar {
    config: SidecarConfig,
    child: Mutex<Child>,
    stdin: Mutex<ChildStdin>,
    pending: Pending,
    next_id: AtomicU32,
    dead: Arc<AtomicBool>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
}

const MAX_FRAME: usize = 64 << 20;

impl BedrockSidecar {
    pub fn spawn(config: SidecarConfig) -> Result<BedrockSidecar> {
        let mut cmd = Command::new(&config.program);
        if let Some(dir) = &config.data_dir {
            cmd.arg("--data-dir").arg(dir);
        }
        cmd.arg("--cache").arg(config.cache_size.to_string());
        // perf: Go defaults to every core; on a phone that starves
        // the Minecraft client + tick thread sharing the SoC, so
        // Android caps the sidecar. Desktop is explicit the
        // other way: every core available_parallelism reports.
        if cfg!(target_os = "android") {
            cmd.env("GOMAXPROCS", "2");
        } else if let Ok(cores) =
            std::thread::available_parallelism()
        {
            cmd.env("GOMAXPROCS", cores.get().to_string());
        }
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Name the program in the error: a discovered
        // Android libvelors_engine.so that cannot exec
        // (not extracted executable, wrong ABI) must be
        // identifiable from the fallback log alone. The
        // io error kind is preserved for callers/tests
        // that match on it.
        let mut child = cmd.spawn().map_err(|e| {
            Error::Spawn(std::io::Error::new(
                e.kind(),
                format!("{}: {e}", config.program.display()),
            ))
        })?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");

        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let dead = Arc::new(AtomicBool::new(false));
        let stderr_tail: Arc<Mutex<VecDeque<String>>> =
            Arc::new(Mutex::new(VecDeque::new()));

        {
            let tail = Arc::clone(&stderr_tail);
            std::thread::spawn(move || {
                for line in BufReader::new(stderr).lines() {
                    match line {
                        Ok(line) => {
                            let mut t = tail.lock().unwrap();
                            if t.len() >= 50 {
                                t.pop_front();
                            }
                            t.push_back(line);
                        }
                        Err(_) => break,
                    }
                }
            });
        }
        {
            let pending = Arc::clone(&pending);
            let dead = Arc::clone(&dead);
            let tail = Arc::clone(&stderr_tail);
            std::thread::spawn(move || {
                let mut rd = BufReader::with_capacity(1 << 16, stdout);
                loop {
                    let mut hdr = [0u8; 4];
                    if rd.read_exact(&mut hdr).is_err() {
                        break;
                    }
                    let n = u32::from_le_bytes(hdr) as usize;
                    if n == 0 || n > MAX_FRAME {
                        break;
                    }
                    let mut payload = vec![0u8; n];
                    if rd.read_exact(&mut payload).is_err() {
                        break;
                    }
                    if payload.len() < 5 {
                        // Too short to carry type + request
                        // id: the peer is not speaking the
                        // protocol. Kill the connection (the
                        // drain below fails every pending
                        // request as Crashed) instead of
                        // skipping the frame and leaving the
                        // request it belonged to hanging
                        // until its timeout.
                        break;
                    }
                    let req_id = u32::from_le_bytes(payload[1..5].try_into().unwrap());
                    let sender = pending.lock().unwrap().remove(&req_id);
                    if let Some(tx) = sender {
                        let _ = tx.send(Ok(payload));
                    }
                    // Unknown id = late answer to a timed-out
                    // request; drop it.
                }
                dead.store(true, Ordering::SeqCst);
                let tail_text = tail
                    .lock()
                    .unwrap()
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n");
                let mut map = pending.lock().unwrap();
                for (_, tx) in map.drain() {
                    let _ = tx.send(Err(Error::Crashed {
                        stderr_tail: tail_text.clone(),
                    }));
                }
            });
        }

        Ok(BedrockSidecar {
            config,
            child: Mutex::new(child),
            stdin: Mutex::new(stdin),
            pending,
            next_id: AtomicU32::new(1),
            dead,
            stderr_tail,
        })
    }

    pub fn is_dead(&self) -> bool {
        self.dead.load(Ordering::SeqCst)
    }

    fn crashed_error(&self) -> Error {
        Error::Crashed {
            stderr_tail: self
                .stderr_tail
                .lock()
                .unwrap()
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }

    /// The connection is unusable (the peer closed its
    /// stdin / died mid-write): mark it dead and fail
    /// every in-flight request as [`Error::Crashed`], the
    /// same drain the reader thread runs on stdout EOF.
    /// `dead` is set before the drain so a request racing
    /// in behind it sees the flag on its post-insert
    /// recheck instead of inserting into a drained map
    /// and hanging until its timeout. Returns the
    /// `Crashed` error for the caller itself.
    fn fail_connection(&self, why: String) -> Error {
        self.dead.store(true, Ordering::SeqCst);
        let Error::Crashed { stderr_tail } = self.crashed_error()
        else {
            unreachable!("crashed_error builds Crashed")
        };
        let text = if stderr_tail.is_empty() {
            why
        } else {
            format!("{why}\n{stderr_tail}")
        };
        let mut map = self.pending.lock().unwrap();
        for (_, tx) in map.drain() {
            let _ = tx.send(Err(Error::Crashed {
                stderr_tail: text.clone(),
            }));
        }
        Error::Crashed { stderr_tail: text }
    }

    /// Restart after a crash with the same configuration. The old
    /// process is killed if it is somehow still alive.
    pub fn restart(&mut self) -> Result<()> {
        let _ = self.child.lock().unwrap().kill();
        let fresh = BedrockSidecar::spawn(self.config.clone())?;
        *self = fresh;
        Ok(())
    }

    fn request(&self, typ: u8, body: &[u8], timeout: Duration) -> Result<Vec<u8>> {
        if self.is_dead() {
            return Err(self.crashed_error());
        }
        // Id 0 is reserved (shutdown frame, unknown-id error
        // frames); skip it on wraparound so a late error frame
        // can never be mistaken for this request's answer.
        let mut req_id = self.next_id.fetch_add(1, Ordering::SeqCst);
        if req_id == 0 {
            req_id = self.next_id.fetch_add(1, Ordering::SeqCst);
        }
        let (tx, rx) = mpsc::channel();
        self.pending.lock().unwrap().insert(req_id, tx);
        if self.is_dead() {
            // Died between the check above and the insert:
            // the reader/fail drain may already have run,
            // so nobody would ever answer this entry.
            self.pending.lock().unwrap().remove(&req_id);
            return Err(self.crashed_error());
        }
        let mut payload = Vec::with_capacity(5 + body.len());
        payload.push(typ);
        payload.extend_from_slice(&req_id.to_le_bytes());
        payload.extend_from_slice(body);
        let write_result = {
            let mut stdin = self.stdin.lock().unwrap();
            stdin
                .write_all(&(payload.len() as u32).to_le_bytes())
                .and_then(|()| stdin.write_all(&payload))
                .and_then(|()| stdin.flush())
        };
        if let Err(e) = write_result {
            // The peer died (or closed its stdin) between
            // the is_dead check and this write. That is a
            // crash, not a protocol violation: only
            // `Crashed` gets the restart-and-retry-once in
            // `generate_chunk_shared`; `Protocol` here sent
            // the server to its 60s java fallback instead.
            self.pending.lock().unwrap().remove(&req_id);
            return Err(self.fail_connection(format!(
                "write to sidecar stdin: {e}"
            )));
        }
        match rx.recv_timeout(timeout) {
            Ok(result) => {
                let payload = result?;
                if payload.first() == Some(&0xFF) {
                    let mut rd = Reader::new(&payload);
                    let _ = rd.u8();
                    let _ = rd.u32();
                    let msg = rd.str32().unwrap_or_else(|_| "<undecodable>".into());
                    return Err(Error::Sidecar(msg));
                }
                Ok(payload)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.pending.lock().unwrap().remove(&req_id);
                Err(Error::Timeout { request_id: req_id })
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(self.crashed_error()),
        }
    }

    pub fn hello(&self, timeout: Duration) -> Result<Hello> {
        let payload = self.request(0x01, &[], timeout)?;
        let mut rd = Reader::new(&payload);
        expect_type(&mut rd, 0x81)?;
        let hello = Hello {
            protocol: rd.u16()?,
            game_version: rd.string()?,
            bedrock_commit: rd.string()?,
            state_count: rd.u32()?,
            block_name_count: rd.u32()?,
            biome_count: rd.u32()?,
        };
        rd.done()?;
        if hello.protocol != 1 {
            return Err(Error::Protocol(format!(
                "sidecar protocol {} != client protocol 1",
                hello.protocol
            )));
        }
        Ok(hello)
    }

    /// Full Bedrock registry dump: every block state (hash, name,
    /// props, default flag) and every biome id. Feeds substitute
    /// table validation against the live registry.
    pub fn registry(&self, timeout: Duration) -> Result<RegistryDump> {
        let payload = self.request(0x03, &[], timeout)?;
        let mut rd = Reader::new(&payload);
        expect_type(&mut rd, 0x83)?;
        // Min state record: hash i32 + name len u16 + default
        // u8 + prop count u8.
        let n = rd.count(8, "registry states")?;
        let mut states = Vec::with_capacity(n);
        for _ in 0..n {
            let hash = rd.i32()?;
            let name = rd.string()?;
            let is_default = rd.u8()? != 0;
            let prop_count = rd.u8()? as usize;
            let mut props = Vec::with_capacity(prop_count);
            for _ in 0..prop_count {
                let key = rd.string()?;
                let tag = rd.u8()?;
                let value = match tag {
                    1 => {
                        if rd.u8()? != 0 {
                            "true".to_string()
                        } else {
                            "false".to_string()
                        }
                    }
                    3 => rd.i32()?.to_string(),
                    8 => rd.string()?,
                    other => {
                        return Err(Error::Protocol(format!(
                            "registry prop {key}: unknown NBT tag {other}"
                        )))
                    }
                };
                props.push((key, tag, value));
            }
            states.push(RegistryState {
                hash,
                name,
                is_default,
                props,
            });
        }
        // Min biome record: id u32 + name len u16.
        let nb = rd.count(6, "registry biomes")?;
        let mut biomes = Vec::with_capacity(nb);
        for _ in 0..nb {
            biomes.push((rd.u32()?, rd.string()?));
        }
        rd.done()?;
        Ok(RegistryDump { states, biomes })
    }

    pub fn generate(
        &self,
        dimension: Dimension,
        seed: i64,
        chunk_x: i32,
        chunk_z: i32,
        timeout: Duration,
    ) -> Result<Chunk> {
        let mut body = Vec::with_capacity(17);
        body.push(dimension.wire());
        body.extend_from_slice(&seed.to_le_bytes());
        body.extend_from_slice(&chunk_x.to_le_bytes());
        body.extend_from_slice(&chunk_z.to_le_bytes());
        let payload = self.request(0x02, &body, timeout)?;
        decode_chunk(&payload, dimension, chunk_x, chunk_z)
    }

    /// Ask the sidecar to exit, wait briefly, kill if it lingers.
    pub fn shutdown(&self) {
        let payload = [0x04u8, 0, 0, 0, 0];
        if let Ok(mut stdin) = self.stdin.lock() {
            let _ = stdin.write_all(&(payload.len() as u32).to_le_bytes());
            let _ = stdin.write_all(&payload);
            let _ = stdin.flush();
        }
        let mut child = self.child.lock().unwrap();
        for _ in 0..50 {
            match child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => return,
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Drop for BedrockSidecar {
    fn drop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn expect_type(rd: &mut Reader, want: u8) -> Result<()> {
    let got = rd.u8()?;
    let _req_id = rd.u32()?;
    if got != want {
        return Err(Error::Protocol(format!(
            "response type 0x{got:02x} != expected 0x{want:02x}"
        )));
    }
    Ok(())
}

fn decode_chunk(
    payload: &[u8],
    want_dim: Dimension,
    want_cx: i32,
    want_cz: i32,
) -> Result<Chunk> {
    let mut rd = Reader::new(payload);
    expect_type(&mut rd, 0x82)?;
    let dim = Dimension::from_wire(rd.u8()?)
        .ok_or_else(|| Error::Protocol("chunk: bad dimension".into()))?;
    let chunk_x = rd.i32()?;
    let chunk_z = rd.i32()?;
    if dim != want_dim || chunk_x != want_cx || chunk_z != want_cz {
        return Err(Error::Protocol(format!(
            "chunk: asked {want_dim:?} ({want_cx},{want_cz}), got {dim:?} ({chunk_x},{chunk_z})"
        )));
    }
    let min_y = rd.i16()? as i32;
    let subs = rd.u8()? as usize;
    if subs == 0 || subs > 32 {
        return Err(Error::Protocol(format!("chunk: bad subchunk count {subs}")));
    }
    let mut block_layers = Vec::with_capacity(subs);
    for _ in 0..subs {
        let plen = rd.u16()? as usize;
        if plen == 0 {
            return Err(Error::Protocol("chunk: empty block palette".into()));
        }
        let mut palette = Vec::with_capacity(plen);
        for _ in 0..plen {
            palette.push(rd.i32()?);
        }
        let indices = rd.indices(plen)?;
        block_layers.push((palette, indices));
    }
    let mut subchunks = Vec::with_capacity(subs);
    for (palette, indices) in block_layers {
        let plen = rd.u16()? as usize;
        if plen == 0 {
            return Err(Error::Protocol("chunk: empty biome palette".into()));
        }
        let mut biome_palette = Vec::with_capacity(plen);
        for _ in 0..plen {
            biome_palette.push(rd.u16()?);
        }
        let biome_indices = rd.indices(plen)?;
        subchunks.push(SubChunk {
            palette,
            indices,
            biome_palette,
            biome_indices,
        });
    }
    let water_len = rd.u32()? as usize;
    // Present water is exactly one bit per block
    // (subs * 4096 / 8 bytes); anything else is a peer bug
    // and fails closed instead of silently misreading
    // waterlogged state.
    if water_len != 0 && water_len != subs * 512 {
        return Err(Error::Protocol(format!(
            "chunk: water_len {water_len} != 0 or {} for {subs} subchunks",
            subs * 512
        )));
    }
    let water = rd.take(water_len)?.to_vec();
    // Min block-entity record: x/y/z i32 + loot len u16 +
    // has_seed u8 + seed i64 + data len u32.
    let be_count = rd.count(25, "chunk block entities")?;
    let mut block_entities = Vec::with_capacity(be_count);
    for _ in 0..be_count {
        let x = rd.i32()?;
        let y = rd.i32()?;
        let z = rd.i32()?;
        let loot_table = rd.string()?;
        let has_seed = rd.u8()? != 0;
        let seed = rd.i64()?;
        let data_json = rd.str32()?;
        block_entities.push(BlockEntity {
            x,
            y,
            z,
            loot_table,
            loot_seed: has_seed.then_some(seed),
            data_json,
        });
    }
    // Min entity record: x/y/z f64 + yaw/pitch f32 + three
    // u16-len strings + persistent u8 + one_in i32 + loot
    // u16 len + nbt u32 len.
    let ent_count = rd.count(49, "chunk entities")?;
    let mut entities = Vec::with_capacity(ent_count);
    for _ in 0..ent_count {
        entities.push(EntitySpawn {
            x: rd.f64()?,
            y: rd.f64()?,
            z: rd.f64()?,
            yaw: rd.f32()?,
            pitch: rd.f32()?,
            identifier: rd.string()?,
            event: rd.string()?,
            persistent: rd.u8()? != 0,
            source: rd.string()?,
            one_in: rd.i32()?,
            loot_table: rd.string()?,
            nbt_json: rd.str32()?,
        });
    }
    // Pending tick record: five i32.
    let tick_count = rd.count(20, "chunk pending ticks")?;
    let mut ticks = Vec::with_capacity(tick_count);
    for _ in 0..tick_count {
        ticks.push(PendingTick {
            x: rd.i32()?,
            y: rd.i32()?,
            z: rd.i32()?,
            block_hash: rd.i32()?,
            delay: rd.i32()?,
        });
    }
    rd.done()?;
    Ok(Chunk {
        dimension: dim,
        chunk_x,
        chunk_z,
        min_y,
        subchunks,
        water,
        block_entities,
        entities,
        ticks,
    })
}

// ---------------------------------------------------------------------
// Little-endian reader
// ---------------------------------------------------------------------

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Reader { buf, pos: 0 }
    }
    fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }
    /// A peer-supplied record count must fit in the bytes
    /// left at the record's minimum encoded size; otherwise
    /// it is a protocol violation, never a huge allocation.
    fn count(&mut self, min_record_bytes: usize, what: &str) -> Result<usize> {
        let n = self.u32()? as usize;
        if n > self.remaining() / min_record_bytes {
            return Err(Error::Protocol(format!(
                "{what}: count {n} cannot fit in {} remaining bytes",
                self.remaining()
            )));
        }
        Ok(n)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.buf.len() - self.pos {
            return Err(Error::Protocol(format!(
                "short payload: want {n} bytes at {}, have {}",
                self.pos,
                self.buf.len() - self.pos
            )));
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn i16(&mut self) -> Result<i16> {
        Ok(i16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn f64(&mut self) -> Result<f64> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String> {
        let n = self.u16()? as usize;
        String::from_utf8(self.take(n)?.to_vec())
            .map_err(|e| Error::Protocol(format!("bad UTF-8 string: {e}")))
    }
    fn str32(&mut self) -> Result<String> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec())
            .map_err(|e| Error::Protocol(format!("bad UTF-8 string: {e}")))
    }
    /// Palette indices: bits_per_index byte + LSB-first packed
    /// 4096 entries; bits=0 means uniform (all zero).
    fn indices(&mut self, palette_len: usize) -> Result<Box<[u16; 4096]>> {
        let bits = self.u8()? as usize;
        let mut out = Box::new([0u16; 4096]);
        if bits == 0 {
            if palette_len != 1 {
                return Err(Error::Protocol(format!(
                    "uniform indices with palette_len {palette_len}"
                )));
            }
            return Ok(out);
        }
        if bits > 16 {
            return Err(Error::Protocol(format!("bits_per_index {bits} > 16")));
        }
        let raw = self.take((4096 * bits).div_ceil(8))?;
        // LSB-first bitstream: keep the next bits in a u64
        // accumulator and refill a byte at a time. This is
        // the per-chunk hot loop (48 layers x 4096 entries
        // for an overworld chunk), so avoid recomputing
        // byte/shift and bounds-checked neighbour loads for
        // every entry. Refill is always in bounds: while
        // `avail < bits`, the unread bytes still hold at
        // least the bits this entry needs.
        let mask = (1u64 << bits) - 1;
        let mut acc: u64 = 0;
        let mut avail: u32 = 0;
        let mut pos = 0usize;
        for slot in out.iter_mut() {
            while avail < bits as u32 {
                acc |= (raw[pos] as u64) << avail;
                pos += 1;
                avail += 8;
            }
            let v = (acc & mask) as u16;
            acc >>= bits;
            avail -= bits as u32;
            if v as usize >= palette_len {
                return Err(Error::Protocol(format!(
                    "palette index {v} >= palette_len {palette_len}"
                )));
            }
            *slot = v;
        }
        Ok(out)
    }
    fn done(&self) -> Result<()> {
        if self.pos != self.buf.len() {
            return Err(Error::Protocol(format!(
                "{} trailing bytes in payload",
                self.buf.len() - self.pos
            )));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------
// Multi-version substitute tables
// ---------------------------------------------------------------------

/// FNV-1a 64 over the sorted state hashes (little-endian), the
/// registry fingerprint recorded in table headers. The generator
/// (`cmd/gen-substitutes`) computes it identically.
pub fn registry_fingerprint(hashes: &HashSet<i32>) -> String {
    let mut sorted: Vec<i32> = hashes.iter().copied().collect();
    sorted.sort_unstable();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for v in sorted {
        for b in v.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{h:016x}")
}

/// One version-pair block substitute table
/// (`tools/bedrock-sidecar/substitutes/blocks-<new>-to-<old>.tsv`),
/// generated by diffing the two real registries. Identity rows are
/// implicit: a hash with no row maps to itself — which is only
/// sound after [`SubstituteTable::validate`] against both live
/// registries, so prefer the `_strict` lookups on the wire path.
#[derive(Clone, Debug)]
pub struct SubstituteTable {
    pub new_version: String,
    pub old_version: String,
    pub bedrock_commit: String,
    pub new_fingerprint: String,
    pub old_fingerprint: String,
    /// Registry sizes recorded in the table header
    /// (`new_states` / `new_names`); 0 when the header
    /// does not carry them. The shared client compares
    /// them against the sidecar hello before generating
    /// any chunk (see `check_sidecar_matches_tables`).
    pub new_state_count: u32,
    pub new_name_count: u32,
    /// new-version hash -> old-version hash (non-identity only).
    pub downgrade: HashMap<i32, i32>,
    /// old-version hash -> new-version hash (non-identity only).
    pub upgrade: HashMap<i32, i32>,
    /// Row counts by provenance ("same-name", "family-suffix",
    /// "family-prefix", "family-strip", "curated", "placeholder").
    pub provenance_counts: HashMap<String, usize>,
    /// Block names that fell back to the placeholder target and
    /// still need manual curation. Empty for the shipped table.
    pub placeholder_names: Vec<String>,
}

impl SubstituteTable {
    pub fn parse(text: &str) -> Result<SubstituteTable> {
        let mut table = SubstituteTable {
            new_version: String::new(),
            old_version: String::new(),
            bedrock_commit: String::new(),
            new_fingerprint: String::new(),
            old_fingerprint: String::new(),
            new_state_count: 0,
            new_name_count: 0,
            downgrade: HashMap::new(),
            upgrade: HashMap::new(),
            provenance_counts: HashMap::new(),
            placeholder_names: Vec::new(),
        };
        for (lineno, line) in text.lines().enumerate() {
            if let Some(meta) = line.strip_prefix("# ") {
                for kv in meta.split_whitespace() {
                    if let Some((k, v)) = kv.split_once('=') {
                        match k {
                            "new_version" => table.new_version = v.to_string(),
                            "old_version" => table.old_version = v.to_string(),
                            "bedrock_commit" => table.bedrock_commit = v.to_string(),
                            "new_fingerprint" => table.new_fingerprint = v.to_string(),
                            "old_fingerprint" => table.old_fingerprint = v.to_string(),
                            // A malformed count stays 0, which
                            // the shared-client check refuses
                            // as unverifiable instead of
                            // silently trusting the sidecar.
                            "new_states" => {
                                table.new_state_count = v.parse().unwrap_or(0)
                            }
                            "new_names" => {
                                table.new_name_count = v.parse().unwrap_or(0)
                            }
                            "placeholder_names" if !v.is_empty() => {
                                table.placeholder_names =
                                    v.split(',').map(str::to_string).collect()
                            }
                            _ => {}
                        }
                    }
                }
                continue;
            }
            if line.is_empty() {
                continue;
            }
            // Split into a stack array: collecting a Vec per
            // row allocated ~13k times for the shipped table.
            let field_count = line.matches('\t').count() + 1;
            if field_count != 8 {
                return Err(Error::Table(format!(
                    "line {}: want 8 TSV fields, got {}",
                    lineno + 1,
                    field_count
                )));
            }
            let mut split = line.split('\t');
            let f: [&str; 8] =
                std::array::from_fn(|_| split.next().unwrap_or(""));
            let from: i32 = f[1].parse().map_err(|_| {
                Error::Table(format!("line {}: bad from_hash {:?}", lineno + 1, f[1]))
            })?;
            let to: i32 = f[4].parse().map_err(|_| {
                Error::Table(format!("line {}: bad to_hash {:?}", lineno + 1, f[4]))
            })?;
            if from == to {
                return Err(Error::Table(format!(
                    "line {}: identity row for {} (identity is implicit)",
                    lineno + 1,
                    f[2]
                )));
            }
            let map = match f[0] {
                "downgrade" => &mut table.downgrade,
                "upgrade" => &mut table.upgrade,
                other => {
                    return Err(Error::Table(format!(
                        "line {}: unknown direction {other:?}",
                        lineno + 1
                    )))
                }
            };
            if map.insert(from, to).is_some() {
                return Err(Error::Table(format!(
                    "line {}: duplicate {} row for hash {from}",
                    lineno + 1,
                    f[0]
                )));
            }
            // get_mut first: entry() would allocate a String
            // key for every row even when the key exists.
            match table.provenance_counts.get_mut(f[7]) {
                Some(c) => *c += 1,
                None => {
                    table.provenance_counts.insert(f[7].to_string(), 1);
                }
            }
        }
        if table.new_version.is_empty() || table.old_version.is_empty() {
            return Err(Error::Table(
                "missing new_version/old_version header".into(),
            ));
        }
        Ok(table)
    }

    /// Fail-closed check against both live registries: fingerprints
    /// must match, every row source must exist on its side, every
    /// row target must exist on the other side, and every source
    /// state must be covered (row or exact identity on the other
    /// side). A table built for different registries is refused,
    /// never partially applied.
    pub fn validate(&self, new_hashes: &HashSet<i32>, old_hashes: &HashSet<i32>) -> Result<()> {
        let new_fp = registry_fingerprint(new_hashes);
        if new_fp != self.new_fingerprint {
            return Err(Error::Table(format!(
                "new registry fingerprint {new_fp} != table {} ({} states)",
                self.new_fingerprint,
                new_hashes.len()
            )));
        }
        let old_fp = registry_fingerprint(old_hashes);
        if old_fp != self.old_fingerprint {
            return Err(Error::Table(format!(
                "old registry fingerprint {old_fp} != table {} ({} states)",
                self.old_fingerprint,
                old_hashes.len()
            )));
        }
        for (&from, &to) in &self.downgrade {
            if !new_hashes.contains(&from) || !old_hashes.contains(&to) {
                return Err(Error::Table(format!(
                    "downgrade row {from} -> {to} not in registries"
                )));
            }
        }
        for (&from, &to) in &self.upgrade {
            if !old_hashes.contains(&from) || !new_hashes.contains(&to) {
                return Err(Error::Table(format!(
                    "upgrade row {from} -> {to} not in registries"
                )));
            }
        }
        for &h in new_hashes {
            if !self.downgrade.contains_key(&h) && !old_hashes.contains(&h) {
                return Err(Error::Table(format!(
                    "new state {h} has no downgrade row and no exact old match"
                )));
            }
        }
        for &h in old_hashes {
            if !self.upgrade.contains_key(&h) && !new_hashes.contains(&h) {
                return Err(Error::Table(format!(
                    "old state {h} has no upgrade row and no exact new match"
                )));
            }
        }
        Ok(())
    }

    /// New-version hash -> old-version hash. Identity when no row;
    /// sound only for hashes known to be in the new registry of a
    /// validated table (see `downgrade_strict`).
    pub fn downgrade_hash(&self, hash: i32) -> i32 {
        self.downgrade.get(&hash).copied().unwrap_or(hash)
    }

    /// Old-version hash -> new-version hash. Identity when no row;
    /// see `upgrade_strict`.
    pub fn upgrade_hash(&self, hash: i32) -> i32 {
        self.upgrade.get(&hash).copied().unwrap_or(hash)
    }

    /// Fail-closed downgrade: the hash must be a real new-registry
    /// state, and the result a real old-registry state.
    pub fn downgrade_strict(
        &self,
        hash: i32,
        new_hashes: &HashSet<i32>,
        old_hashes: &HashSet<i32>,
    ) -> Result<i32> {
        if !new_hashes.contains(&hash) {
            return Err(Error::Table(format!(
                "downgrade: hash {hash} is not a {} state",
                self.new_version
            )));
        }
        let out = self.downgrade_hash(hash);
        if !old_hashes.contains(&out) {
            return Err(Error::Table(format!(
                "downgrade: {hash} -> {out} is not a {} state",
                self.old_version
            )));
        }
        Ok(out)
    }

    /// Fail-closed upgrade: the hash must be a real old-registry
    /// state, and the result a real new-registry state. An old block
    /// with no new counterpart is an error here, never a guess.
    pub fn upgrade_strict(
        &self,
        hash: i32,
        new_hashes: &HashSet<i32>,
        old_hashes: &HashSet<i32>,
    ) -> Result<i32> {
        if !old_hashes.contains(&hash) {
            return Err(Error::Table(format!(
                "upgrade: hash {hash} is not a {} state",
                self.old_version
            )));
        }
        let out = self.upgrade_hash(hash);
        if !new_hashes.contains(&out) {
            return Err(Error::Table(format!(
                "upgrade: {hash} -> {out} is not a {} state",
                self.new_version
            )));
        }
        Ok(out)
    }
}

/// A chain of version-pair tables, applied step by step
/// (ViaVersion-style): to reach a client several versions below
/// native, downgrade through each intermediate version's table in
/// order. A missing link is an error, not a skip. Today the chain
/// has one link (1.26.70 -> 1.21.50); adding a version means
/// generating one more table file, not changing this code.
#[derive(Clone, Debug, Default)]
pub struct SubstituteChain {
    /// Tables keyed by their new (higher) version.
    by_new_version: HashMap<String, SubstituteTable>,
}

impl SubstituteChain {
    pub fn new(tables: Vec<SubstituteTable>) -> Result<SubstituteChain> {
        let mut by_new_version = HashMap::new();
        for t in tables {
            if by_new_version.insert(t.new_version.clone(), t).is_some() {
                return Err(Error::Table("duplicate table for a version".into()));
            }
        }
        Ok(SubstituteChain { by_new_version })
    }

    /// Downgrade `hash` from `from_version` down to `to_version`,
    /// one table at a time. Equal versions are identity.
    pub fn downgrade(
        &self,
        mut hash: i32,
        from_version: &str,
        to_version: &str,
    ) -> Result<i32> {
        let mut current = from_version.to_string();
        let mut steps = 0;
        while current != to_version {
            let table = self.by_new_version.get(&current).ok_or_else(|| {
                Error::Table(format!(
                    "no substitute table from {current} toward {to_version} (chain gap)"
                ))
            })?;
            hash = table.downgrade_hash(hash);
            current = table.old_version.clone();
            steps += 1;
            if steps > 64 {
                return Err(Error::Table("substitute chain too long (cycle?)".into()));
            }
        }
        Ok(hash)
    }

    /// Upgrade `hash` from `from_version` up to `to_version`.
    pub fn upgrade(&self, mut hash: i32, from_version: &str, to_version: &str) -> Result<i32> {
        // Walk the chain downward from the target collecting tables,
        // then apply their upgrade maps in reverse.
        let mut tables: Vec<&SubstituteTable> = Vec::new();
        let mut current = to_version.to_string();
        while current != from_version {
            let table = self.by_new_version.get(&current).ok_or_else(|| {
                Error::Table(format!(
                    "no substitute table from {current} toward {from_version} (chain gap)"
                ))
            })?;
            tables.push(table);
            current = table.old_version.clone();
            if tables.len() > 64 {
                return Err(Error::Table("substitute chain too long (cycle?)".into()));
            }
        }
        for table in tables.iter().rev() {
            hash = table.upgrade_hash(hash);
        }
        Ok(hash)
    }
}

/// Biome id substitute table (`biomes-<new>-to-<old>.tsv`).
#[derive(Clone, Debug)]
pub struct BiomeTable {
    pub new_version: String,
    pub old_version: String,
    /// Bedrock commit recorded in the table header; empty
    /// when absent. Must agree with the block table and
    /// the sidecar hello on the shared-client path.
    pub bedrock_commit: String,
    pub downgrade: HashMap<u32, u32>,
    pub upgrade: HashMap<u32, u32>,
}

impl BiomeTable {
    pub fn parse(text: &str) -> Result<BiomeTable> {
        let mut table = BiomeTable {
            new_version: String::new(),
            old_version: String::new(),
            bedrock_commit: String::new(),
            downgrade: HashMap::new(),
            upgrade: HashMap::new(),
        };
        for (lineno, line) in text.lines().enumerate() {
            if let Some(meta) = line.strip_prefix("# ") {
                for kv in meta.split_whitespace() {
                    if let Some((k, v)) = kv.split_once('=') {
                        match k {
                            "new_version" => table.new_version = v.to_string(),
                            "old_version" => table.old_version = v.to_string(),
                            "bedrock_commit" => table.bedrock_commit = v.to_string(),
                            _ => {}
                        }
                    }
                }
                continue;
            }
            if line.is_empty() {
                continue;
            }
            let field_count = line.matches('\t').count() + 1;
            if field_count != 6 {
                return Err(Error::Table(format!(
                    "biome line {}: want 6 TSV fields, got {}",
                    lineno + 1,
                    field_count
                )));
            }
            let mut split = line.split('\t');
            let f: [&str; 6] =
                std::array::from_fn(|_| split.next().unwrap_or(""));
            let from: u32 = f[1].parse().map_err(|_| {
                Error::Table(format!("biome line {}: bad from_id", lineno + 1))
            })?;
            let to: u32 = f[3].parse().map_err(|_| {
                Error::Table(format!("biome line {}: bad to_id", lineno + 1))
            })?;
            let map = match f[0] {
                "downgrade" => &mut table.downgrade,
                "upgrade" => &mut table.upgrade,
                other => {
                    return Err(Error::Table(format!(
                        "biome line {}: unknown direction {other:?}",
                        lineno + 1
                    )))
                }
            };
            if map.insert(from, to).is_some() {
                return Err(Error::Table(format!(
                    "biome line {}: duplicate row for id {from}",
                    lineno + 1
                )));
            }
        }
        Ok(table)
    }

    pub fn downgrade_id(&self, id: u32) -> u32 {
        self.downgrade.get(&id).copied().unwrap_or(id)
    }
    pub fn upgrade_id(&self, id: u32) -> u32 {
        self.upgrade.get(&id).copied().unwrap_or(id)
    }
}

// ---------------------------------------------------------------------
// Embedded substitute tables + chunk downgrade
// ---------------------------------------------------------------------

/// Shipped 1.26.70 -> 1.21.50 block substitute table,
/// embedded so the APK/single-binary builds carry it
/// without a sidecar data dir. Generated from the two real
/// registries; see `tools/bedrock-sidecar/substitutes/`.
const BLOCKS_TSV: &str =
    include_str!("../tools/bedrock-sidecar/substitutes/blocks-1.26.70-to-1.21.50.tsv");
const BIOMES_TSV: &str =
    include_str!("../tools/bedrock-sidecar/substitutes/biomes-1.26.70-to-1.21.50.tsv");

pub fn embedded_block_table() -> Result<&'static SubstituteTable> {
    static TABLE: OnceLock<std::result::Result<SubstituteTable, String>> =
        OnceLock::new();
    TABLE
        .get_or_init(|| SubstituteTable::parse(BLOCKS_TSV).map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| Error::Table(e.clone()))
}

pub fn embedded_biome_table() -> Result<&'static BiomeTable> {
    static TABLE: OnceLock<std::result::Result<BiomeTable, String>> = OnceLock::new();
    TABLE
        .get_or_init(|| BiomeTable::parse(BIOMES_TSV).map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| Error::Table(e.clone()))
}

/// Refuse a sidecar/table combination that cannot
/// honestly downgrade terrain, before any chunk is
/// generated. Without this, `generate_chunk_shared`
/// trusted the hello blindly: a stale or wrong-data
/// sidecar (different game version, Bedrock commit, or
/// registry size than the embedded tables were built
/// from) produced chunks downgraded through the wrong
/// table, where identity fallback passes unknown hashes
/// through untouched. Chunks whose hashes happened to
/// exist in the velors registry were accepted as
/// bedrock terrain and the rest fell back to java, a
/// silent mixed-engine world. Failing here instead
/// makes the server's java fallback uniform for the
/// whole failure episode and the log names the
/// mismatch. Table-internal defects that would
/// otherwise surface per chunk (placeholder rows, biome
/// targets outside the u16 wire space, block/biome
/// tables built for different versions) are refused
/// here too, for the same reason. The biome table
/// header carries no biome count, so `biome_count` can
/// only be checked nonzero; biome identity rests on
/// the version + commit match.
fn check_sidecar_matches_tables(
    hello: &Hello,
    blocks: &SubstituteTable,
    biomes: &BiomeTable,
) -> Result<()> {
    if blocks.new_version != biomes.new_version
        || blocks.old_version != biomes.old_version
        || blocks.bedrock_commit != biomes.bedrock_commit
    {
        return Err(Error::Table(format!(
            "block table {} -> {} @ {} and biome table \
             {} -> {} @ {} were not built together",
            blocks.new_version,
            blocks.old_version,
            blocks.bedrock_commit,
            biomes.new_version,
            biomes.old_version,
            biomes.bedrock_commit
        )));
    }
    if !blocks.placeholder_names.is_empty()
        || blocks.provenance_counts.contains_key("placeholder")
    {
        return Err(Error::Table(format!(
            "block table still has {} placeholder \
             substitute row(s) for {:?}; refusing to pass \
             placeholder terrain off as downgraded {} \
             terrain",
            blocks
                .provenance_counts
                .get("placeholder")
                .copied()
                .unwrap_or(0),
            blocks.placeholder_names,
            blocks.old_version
        )));
    }
    for (&from, &to) in biomes.downgrade.iter().chain(&biomes.upgrade) {
        if to > u16::MAX as u32 {
            return Err(Error::Table(format!(
                "biome substitute {from} -> {to} does not \
                 fit the u16 wire space"
            )));
        }
    }
    if blocks.new_state_count == 0 || blocks.new_name_count == 0 {
        return Err(Error::Table(
            "block table header carries no new_states/\
             new_names; cannot verify the sidecar registry \
             against it"
                .into(),
        ));
    }
    if hello.game_version != blocks.new_version
        || hello.bedrock_commit != blocks.bedrock_commit
        || hello.state_count != blocks.new_state_count
        || hello.block_name_count != blocks.new_name_count
        || hello.biome_count == 0
    {
        return Err(Error::Protocol(format!(
            "sidecar hello ({} @ {}, {} states, {} names, \
             {} biomes) does not match the substitute \
             tables ({} @ {}, {} states, {} names); \
             refusing to downgrade its terrain with the \
             wrong table",
            hello.game_version,
            hello.bedrock_commit,
            hello.state_count,
            hello.block_name_count,
            hello.biome_count,
            blocks.new_version,
            blocks.bedrock_commit,
            blocks.new_state_count,
            blocks.new_name_count
        )));
    }
    Ok(())
}

/// Remap every palette entry through `map`, deduplicating
/// entries that land on the same value (first-seen order
/// kept) and rewriting indices to match.
fn remap_palette<T: Copy + Eq + std::hash::Hash>(
    palette: &mut Vec<T>,
    indices: &mut [u16; 4096],
    mut map: impl FnMut(T) -> T,
) {
    // Map the (small) palette first. The common biome case
    // is an identity mapping for every entry; then the 4096
    // indices are already correct and neither a hash map
    // nor an index rewrite is needed. (A pre-existing
    // duplicate palette entry is left in place in that
    // case: indices still resolve to the same values.)
    let mut mapped: Vec<T> = Vec::with_capacity(palette.len());
    let mut changed = false;
    for &entry in palette.iter() {
        let m = map(entry);
        changed |= m != entry;
        mapped.push(m);
    }
    if !changed {
        return;
    }
    // Dedupe `mapped` in place: the unique entries, in
    // first-seen order, compact into its front (the write
    // index never passes the read index), so a changed
    // palette needs no second palette Vec per subchunk.
    let mut remap: Vec<u16> = Vec::with_capacity(palette.len());
    let mut unique = 0usize;
    if palette.len() <= 64 {
        // Palettes are usually a handful of entries (biomes)
        // to a few dozen (blocks): linear dedupe beats
        // allocating and hashing into a HashMap.
        for i in 0..mapped.len() {
            let m = mapped[i];
            let slot = match mapped[..unique].iter().position(|&e| e == m) {
                Some(s) => s as u16,
                None => {
                    mapped[unique] = m;
                    unique += 1;
                    (unique - 1) as u16
                }
            };
            remap.push(slot);
        }
    } else {
        let mut slot_of: HashMap<T, u16> =
            HashMap::with_capacity(palette.len());
        for i in 0..mapped.len() {
            let m = mapped[i];
            let slot = *slot_of.entry(m).or_insert_with(|| {
                let s = unique;
                mapped[unique] = m;
                unique += 1;
                s as u16
            });
            remap.push(slot);
        }
    }
    mapped.truncate(unique);
    // Changed values but no collision (the common
    // downgrade case): every entry kept its slot, so the
    // 4096 indices are already correct and rewriting
    // them per subchunk is pure waste.
    if remap
        .iter()
        .enumerate()
        .all(|(slot, &mapped)| mapped as usize == slot)
    {
        *palette = mapped;
        return;
    }
    for idx in indices.iter_mut() {
        *idx = remap[*idx as usize];
    }
    *palette = mapped;
}

impl Chunk {
    /// Translate this chunk in place from the Bedrock registry
    /// (1.26.70) to the velors registry (1.21.50): block
    /// palettes, biome palettes, and pending-tick block
    /// hashes. After this, palette entries are velors
    /// runtime hashes in the same `sub*4096 | lx<<8 | lz<<4
    /// | ly` order `worldgen::ChunkData::blocks` uses.
    /// Block-entity/entity payloads carry names, not hashes,
    /// and pass through untouched.
    pub fn downgrade_to_velors(
        &mut self,
        blocks: &SubstituteTable,
        biomes: &BiomeTable,
    ) -> Result<()> {
        // Biome ids must stay inside the u16 wire space; a
        // table row outside it is refused, not truncated.
        // Validate every subchunk before mutating any of
        // them: refusing midway left earlier subchunks (and
        // their indices) already downgraded while later
        // ones and the pending ticks were not, so a caller
        // retrying after fixing the table would downgrade
        // the early palettes a second time. The reported
        // id keeps the old choice (last bad entry of the
        // first subchunk that has one).
        for sub in &self.subchunks {
            let mut bad: Option<u32> = None;
            for &id in &sub.biome_palette {
                let target = biomes.downgrade_id(id as u32);
                if target > u16::MAX as u32 {
                    bad = Some(target);
                }
            }
            if let Some(id) = bad {
                return Err(Error::Table(format!(
                    "biome downgrade target {id} does not fit u16"
                )));
            }
        }
        for sub in &mut self.subchunks {
            remap_palette(&mut sub.palette, &mut sub.indices, |h| {
                blocks.downgrade_hash(h)
            });
            remap_palette(
                &mut sub.biome_palette,
                &mut sub.biome_indices,
                // Validated above; the fallback only keeps
                // this panic-free if that ever changes.
                |id| {
                    u16::try_from(biomes.downgrade_id(id as u32))
                        .unwrap_or(id)
                },
            );
        }
        for tick in &mut self.ticks {
            tick.block_hash = blocks.downgrade_hash(tick.block_hash);
        }
        Ok(())
    }

    /// Highest non-air block y per column, index
    /// `lx*16 + lz` (the `ChunkData::heights` layout);
    /// `min_y - 1` for an all-air column. Water counts as
    /// non-air (it is a real palette block); the server
    /// conversion decides how this maps onto vanilla
    /// heightmap semantics.
    pub fn highest_non_air_y(&self, air_hash: i32) -> [i32; 256] {
        let mut heights = [self.min_y - 1; 256];
        // Columns not yet resolved (`min_y - 1` is the
        // unresolved sentinel; a resolved height is always
        // >= min_y). Scanning subchunk by subchunk from the
        // top lets all-air sections (the usual case above
        // the surface: roughly half an overworld column) be
        // skipped by palette alone, without touching their
        // 4096 indices, and the scan stops as soon as every
        // column is resolved. The per-column rescan this
        // replaces walked down from the world top with a
        // division/modulo per cell, and `surface_biomes`
        // paid it a second time per chunk.
        let mut remaining = 256usize;
        for (sub_idx, sub) in self.subchunks.iter().enumerate().rev() {
            if remaining == 0 {
                break;
            }
            if sub.palette.iter().all(|&h| h == air_hash) {
                continue;
            }
            // Palette slot -> is air, resolved once per
            // section instead of per cell. Palettes are
            // usually a handful of entries, so resolve into
            // a stack buffer; only a palette wider than the
            // buffer allocates.
            let mut stack_is_air = [false; 64];
            let heap_is_air: Vec<bool>;
            let is_air: &[bool] =
                if sub.palette.len() <= stack_is_air.len() {
                    for (dst, &h) in
                        stack_is_air.iter_mut().zip(sub.palette.iter())
                    {
                        *dst = h == air_hash;
                    }
                    &stack_is_air[..sub.palette.len()]
                } else {
                    heap_is_air = sub
                        .palette
                        .iter()
                        .map(|&h| h == air_hash)
                        .collect();
                    &heap_is_air
                };
            let base_y = self.min_y + sub_idx as i32 * 16;
            for lx in 0..16usize {
                for lz in 0..16usize {
                    let col = lx * 16 + lz;
                    if heights[col] != self.min_y - 1 {
                        continue;
                    }
                    // Index layout lx<<8 | lz<<4 | ly: this
                    // column's 16 cells are contiguous.
                    let col_base = lx << 8 | lz << 4;
                    for ly in (0..16usize).rev() {
                        if !is_air[sub.indices[col_base | ly] as usize] {
                            heights[col] = base_y + ly as i32;
                            remaining -= 1;
                            break;
                        }
                    }
                }
            }
        }
        heights
    }

    /// Biome id at each column's highest non-air block
    /// (surface biome, `ChunkData::biomes` layout
    /// `lx*16 + lz`); all-air columns read the biome at
    /// `min_y`. Cave biomes stay available per-cell via
    /// [`SubChunk::biome_id`] for the quart table.
    pub fn surface_biomes(&self, air_hash: i32) -> [i32; 256] {
        self.surface_biomes_with_heights(&self.highest_non_air_y(air_hash))
    }

    /// [`Chunk::surface_biomes`] for a caller that already
    /// computed [`Chunk::highest_non_air_y`] (the server
    /// conversion needs both): reusing its heights avoids
    /// scanning the column tops a second time per chunk.
    /// `heights` must be this chunk's heights for the same
    /// air hash; values below `min_y` (all-air columns)
    /// read the biome at `min_y`, as in `surface_biomes`.
    pub fn surface_biomes_with_heights(
        &self,
        heights: &[i32; 256],
    ) -> [i32; 256] {
        if self.subchunks.is_empty() {
            // No section to read a biome from; the indexing
            // below would panic on a hand-built empty chunk
            // (decode_chunk already refuses zero sections).
            return [0; 256];
        }
        let mut biomes = [0i32; 256];
        for lx in 0..16 {
            for lz in 0..16 {
                // Clamp both ends: a stale height from a
                // taller chunk must not index past the top
                // section (real heights never exceed it).
                let y = heights[lx * 16 + lz]
                    .clamp(self.min_y, self.min_y + self.height() - 1);
                let ly = (y - self.min_y) as usize;
                biomes[lx * 16 + lz] = self.subchunks[ly / 16]
                    .biome_id(lx, ly % 16, lz) as i32;
            }
        }
        biomes
    }
}

// ---------------------------------------------------------------------
// Shared process-wide client (the server's entry point)
// ---------------------------------------------------------------------

/// Default per-chunk generate timeout. Cold sidecar starts
/// and structure-heavy chunks are slow; a timeout is a loud
/// error (the server logs and falls back), never a hang.
/// Override with `BEDROCK_SIDECAR_TIMEOUT_MS`, read once on
/// first use (process env does not change under a running
/// server, and re-reading + re-parsing it allocated a
/// `String` on every chunk generation).
pub const DEFAULT_GENERATE_TIMEOUT: Duration = Duration::from_secs(180);

fn parse_generate_timeout(value: Option<&str>) -> Duration {
    value
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&ms| ms > 0)
        .map(Duration::from_millis)
        .unwrap_or(DEFAULT_GENERATE_TIMEOUT)
}

fn generate_timeout() -> Duration {
    static TIMEOUT: OnceLock<Duration> = OnceLock::new();
    *TIMEOUT.get_or_init(|| {
        parse_generate_timeout(
            std::env::var("BEDROCK_SIDECAR_TIMEOUT_MS").ok().as_deref(),
        )
    })
}

/// File name the sidecar must carry inside an Android
/// APK: Android only extracts (and only lets the app
/// execute) native payloads packaged as
/// `lib/<abi>/lib*.so`, landing them in the app's
/// `nativeLibraryDir`. So the Go sidecar binary is
/// packaged under this name — it is still a standalone
/// executable, not a library velors links or loads.
/// NOTE: discovery knowing this route does not mean any
/// APK ships it yet; packaging (cross-compiled
/// `android/arm64` sidecar, `extractNativeLibs`, launcher
/// passing `nativeLibraryDir`) is separate APK work.
pub const ANDROID_SIDECAR_LIB_NAME: &str = "libvelors_engine.so";

/// Env var the Android launcher sets to
/// `ApplicationInfo.nativeLibraryDir` before starting
/// velors, so [`discover_sidecar`] can find
/// [`ANDROID_SIDECAR_LIB_NAME`] there. Needed because on
/// Android `current_exe()` is the app process, not a
/// path inside the app's native lib dir, and the working
/// directory is not the install dir either.
pub const BEDROCK_NATIVE_LIBRARY_DIR_ENV: &str = "BEDROCK_NATIVE_LIBRARY_DIR";

/// Sidecar binary search order after the
/// `BEDROCK_SIDECAR_BIN` / `BEDROCK_NATIVE_LIBRARY_DIR`
/// overrides: beside the velors executable (installed
/// layout), the Android `.so` name beside it (exe dir
/// already being `nativeLibraryDir`), then the repo
/// layout under the executable dir and the working
/// directory (dev runs).
pub fn sidecar_candidates(exe_dir: Option<&Path>, cwd: &Path) -> Vec<PathBuf> {
    let exe_name = format!("bedrock-sidecar{}", std::env::consts::EXE_SUFFIX);
    let mut out = Vec::new();
    if let Some(dir) = exe_dir {
        out.push(dir.join(".velors/bin").join(format!(
            "velors-engine-bedrock{}",
            std::env::consts::EXE_SUFFIX
        )));
        out.push(dir.join(&exe_name));
        out.push(dir.join(ANDROID_SIDECAR_LIB_NAME));
        out.push(dir.join("tools/bedrock-sidecar").join(&exe_name));
    }
    out.push(cwd.join("tools/bedrock-sidecar").join(&exe_name));
    out.push(cwd.join(&exe_name));
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

/// [`discover_sidecar`] with its inputs injected, so the
/// Android route is regression-testable without mutating
/// process env (which races parallel tests).
fn discover_sidecar_from(
    env_bin: Option<&str>,
    env_native_library_dir: Option<&str>,
    exe_dir: Option<&Path>,
    cwd: &Path,
    is_file: impl Fn(&Path) -> bool,
) -> Result<PathBuf> {
    if let Some(bin) = env_bin {
        let path = PathBuf::from(bin);
        if is_file(&path) {
            return Ok(path);
        }
        return Err(Error::Spawn(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("BEDROCK_SIDECAR_BIN={bin} does not exist"),
        )));
    }
    if let Some(dir) = env_native_library_dir {
        if !Path::new(dir).is_absolute() {
            // nativeLibraryDir is always absolute. An empty
            // or relative value is a launcher bug: joining
            // it would resolve libvelors_engine.so against
            // the process cwd (not the install dir on
            // Android) and could silently pick a stray
            // binary there, so refuse it by name instead.
            return Err(Error::Spawn(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "{BEDROCK_NATIVE_LIBRARY_DIR_ENV}={dir:?} is not an \
                     absolute nativeLibraryDir; expected the \
                     directory containing {ANDROID_SIDECAR_LIB_NAME}"
                ),
            )));
        }
        // Android route, authoritative like BEDROCK_SIDECAR_BIN:
        // the launcher said where nativeLibraryDir is, so a
        // missing .so there is an APK packaging bug (sidecar
        // not packaged as lib/<abi>/libvelors_engine.so, or
        // not extracted) and must fail loud naming the exact
        // expected path — never silently fall through to some
        // other binary that happens to exist.
        let path = Path::new(dir).join(ANDROID_SIDECAR_LIB_NAME);
        if is_file(&path) {
            return Ok(path);
        }
        return Err(Error::Spawn(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!(
                "{BEDROCK_NATIVE_LIBRARY_DIR_ENV}={dir} set but {} does not exist; \
                 the APK must package the sidecar as \
                 lib/<abi>/{ANDROID_SIDECAR_LIB_NAME} extracted into \
                 nativeLibraryDir",
                path.display()
            ),
        )));
    }
    let candidates = sidecar_candidates(exe_dir, cwd);
    for candidate in &candidates {
        if is_file(candidate) {
            return Ok(candidate.clone());
        }
    }
    Err(Error::Spawn(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        format!(
            "bedrock engine binary not found; tried: {} \
             (set BEDROCK_SIDECAR_BIN, or on Android set \
             {BEDROCK_NATIVE_LIBRARY_DIR_ENV} to nativeLibraryDir \
             containing {ANDROID_SIDECAR_LIB_NAME})",
            candidates
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    )))
}

/// Resolve the sidecar binary. `BEDROCK_SIDECAR_BIN`, when
/// set, is authoritative: a set-but-missing path is a loud
/// error naming it, never a silent fallthrough to another
/// binary. Next, `BEDROCK_NATIVE_LIBRARY_DIR` (the Android
/// launcher passing `ApplicationInfo.nativeLibraryDir`)
/// resolves to `libvelors_engine.so` inside it, likewise
/// authoritative and fail-loud (an empty/relative value
/// is refused, never resolved against the cwd). Without
/// either, the first
/// existing candidate wins; none existing is a loud error
/// listing every path tried, so the server's fallback log
/// says exactly what to install where.
pub fn discover_sidecar() -> Result<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    discover_sidecar_from(
        std::env::var("BEDROCK_SIDECAR_BIN").ok().as_deref(),
        std::env::var(BEDROCK_NATIVE_LIBRARY_DIR_ENV)
            .ok()
            .as_deref(),
        exe_dir.as_deref(),
        &cwd,
        |p| p.is_file(),
    )
}

fn shared_config() -> Result<SidecarConfig> {
    let mut config = SidecarConfig::new(discover_sidecar()?);
    if let Ok(dir) = std::env::var("BEDROCK_DATA_DIR") {
        config.data_dir = Some(PathBuf::from(dir));
    }
    if let Some(cache) = std::env::var("BEDROCK_SIDECAR_CACHE")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&n| n > 0)
    {
        config.cache_size = cache;
    }
    Ok(config)
}

struct Shared {
    client: Arc<BedrockSidecar>,
    hello: Hello,
}

/// How long a failed shared start suppresses the next
/// spawn attempt. Mirrors the server's 60s java-fallback
/// retry cooldown: the warmup failure (or a crashed
/// client's failed respawn) must arm the same pause, or
/// every chunk thread that queued behind the slot lock
/// during the failed spawn + hello (up to the 60s hello
/// timeout each) repeats the whole attempt before the
/// first failure can arm the server-side cooldown.
const SPAWN_RETRY_COOLDOWN: Duration = Duration::from_secs(60);

#[derive(Default)]
struct SharedSlot {
    shared: Option<Shared>,
    spawn_failed_at: Option<Instant>,
    spawn_error: Option<String>,
}

impl SharedSlot {
    /// The cached start failure while its cooldown is
    /// running; an expired cooldown clears itself so the
    /// caller retries the spawn.
    fn cooldown_error(&mut self, now: Instant) -> Option<Error> {
        let failed_at = self.spawn_failed_at?;
        if now < failed_at + SPAWN_RETRY_COOLDOWN {
            let msg = self.spawn_error.as_deref().unwrap_or("unknown");
            return Some(Error::Sidecar(format!(
                "start failed recently; retry cooldown: {msg}"
            )));
        }
        self.clear_cooldown();
        None
    }

    fn record_spawn_failure(&mut self, err: &Error, now: Instant) {
        self.spawn_failed_at = Some(now);
        self.spawn_error = Some(err.to_string());
    }

    fn clear_cooldown(&mut self) {
        self.spawn_failed_at = None;
        self.spawn_error = None;
    }

    /// Spawn a fresh shared client into the slot,
    /// recording a failure so queued callers fail fast
    /// for [`SPAWN_RETRY_COOLDOWN`] instead of respawning.
    fn spawn_into(&mut self) -> Result<()> {
        match spawn_shared() {
            Ok(fresh) => {
                self.shared = Some(fresh);
                self.clear_cooldown();
                Ok(())
            }
            Err(e) => {
                self.record_spawn_failure(&e, Instant::now());
                Err(e)
            }
        }
    }
}

fn shared_slot() -> &'static Mutex<SharedSlot> {
    static SLOT: OnceLock<Mutex<SharedSlot>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(SharedSlot::default()))
}

/// Spawn + hello handshake, verified against the
/// embedded substitute tables
/// (`check_sidecar_matches_tables`). A failed handshake
/// or mismatch drops the child (killed by `Drop`), so a
/// wrong/stale binary never lingers half-connected and
/// never generates a chunk that would be downgraded
/// with the wrong table.
fn spawn_shared() -> Result<Shared> {
    let client = BedrockSidecar::spawn(shared_config()?)?;
    let hello = client.hello(Duration::from_secs(60))?;
    check_sidecar_matches_tables(
        &hello,
        embedded_block_table()?,
        embedded_biome_table()?,
    )?;
    Ok(Shared {
        client: Arc::new(client),
        hello,
    })
}

/// Ensure the slot holds a live shared client, spawning
/// it on first use (and respawning if the previous one
/// died). A recent failed start short-circuits to its
/// cached error until the cooldown expires.
fn ensure_shared(slot: &mut SharedSlot) -> Result<()> {
    let alive = matches!(&slot.shared, Some(s) if !s.client.is_dead());
    if alive {
        return Ok(());
    }
    if let Some(err) = slot.cooldown_error(Instant::now()) {
        return Err(err);
    }
    slot.spawn_into()
}

/// The live shared client. The `Arc` is cloned out of the
/// lock so parallel chunk generations run concurrently
/// over the one IPC connection; request ids correlate the
/// out-of-order answers. The cached [`Hello`] is NOT
/// cloned here: chunk generation discarded it, so cloning
/// its three `String`s was three allocations per chunk.
/// [`shared_hello`] clones it only for its callers.
fn shared_client() -> Result<Arc<BedrockSidecar>> {
    let mut slot = shared_slot().lock().unwrap();
    ensure_shared(&mut slot)?;
    let shared = slot.shared.as_ref().expect("just spawned");
    Ok(Arc::clone(&shared.client))
}

/// After `old` crashed: install a fresh sidecar unless
/// another thread already replaced it, and return the
/// client to retry on.
fn replace_crashed(old: &Arc<BedrockSidecar>) -> Result<Arc<BedrockSidecar>> {
    let mut slot = shared_slot().lock().unwrap();
    if let Some(shared) = &slot.shared {
        if !Arc::ptr_eq(&shared.client, old) && !shared.client.is_dead() {
            return Ok(Arc::clone(&shared.client));
        }
    }
    // Another thread's respawn already failed: fail fast
    // on its cached error instead of spawning again.
    if let Some(err) = slot.cooldown_error(Instant::now()) {
        return Err(err);
    }
    slot.spawn_into()?;
    let shared = slot.shared.as_ref().expect("just spawned");
    Ok(Arc::clone(&shared.client))
}

/// Hello of the shared sidecar (spawning it if needed):
/// protocol/game version and registry sizes for the
/// startup log.
pub fn shared_hello() -> Result<Hello> {
    let mut slot = shared_slot().lock().unwrap();
    ensure_shared(&mut slot)?;
    Ok(slot.shared.as_ref().expect("just spawned").hello.clone())
}

/// Generate one chunk on the shared sidecar, downgraded
/// to the velors registry (1.21.50) and ready for the
/// server's `ChunkData` conversion. This is the call
/// `server.rs::World::bedrock_generate_chunk` makes for the
/// bedrock (default) worldgenerator path; `Err` is its
/// loud-fallback signal (the fallback chunk is java
/// terrain in a bedrock-selected world: mixed-engine
/// borders are the honest cost of a failure episode,
/// see the module doc).
///
/// A crashed sidecar is restarted and the request retried
/// exactly once. A timeout is NOT retried (the request may
/// still complete inside the sidecar; its late answer is
/// dropped by request id) and protocol/sidecar errors
/// propagate as-is.
pub fn generate_chunk_shared(
    dimension: Dimension,
    seed: i64,
    chunk_x: i32,
    chunk_z: i32,
) -> Result<Chunk> {
    let timeout = generate_timeout();
    let client = shared_client()?;
    let mut chunk = match client.generate(dimension, seed, chunk_x, chunk_z, timeout) {
        Ok(chunk) => chunk,
        Err(Error::Crashed { .. }) => {
            let fresh = replace_crashed(&client)?;
            fresh.generate(dimension, seed, chunk_x, chunk_z, timeout)?
        }
        Err(e) => return Err(e),
    };
    chunk.downgrade_to_velors(embedded_block_table()?, embedded_biome_table()?)?;
    Ok(chunk)
}

/// Shut the shared sidecar down (server stop). A later
/// [`generate_chunk_shared`] respawns it; the spawn
/// cooldown is cleared too, so a restarted server (or a
/// fixed install) retries immediately instead of waiting
/// out the previous run's failed start.
pub fn shutdown_shared() {
    let mut slot = shared_slot().lock().unwrap();
    slot.clear_cooldown();
    if let Some(shared) = slot.shared.take() {
        shared.client.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_block_table_parses_with_expected_shape() {
        let t = SubstituteTable::parse(BLOCKS_TSV).unwrap();
        assert_eq!(t.new_version, "1.26.70");
        assert_eq!(t.old_version, "1.21.50");
        // 6206 same-name + 224 family + 4949 curated downgrade;
        // 1491 same-name + 3 curated upgrade. Exact-identity states
        // (13668) have no row.
        assert_eq!(t.downgrade.len(), 6206 + 224 + 4949);
        assert_eq!(t.upgrade.len(), 1491 + 3);
        assert!(t.placeholder_names.is_empty());
        assert_eq!(t.provenance_counts.get("placeholder"), None);
        // Curated rows: 4949 downgrade + 3 upgrade (chain ->
        // iron_chain, the one renamed block).
        assert_eq!(t.provenance_counts.get("curated"), Some(&(4949 + 3)));
        assert_eq!(t.provenance_counts.get("same-name"), Some(&(6206 + 1491)));
    }

    #[test]
    fn shipped_biome_table_parses() {
        let t = BiomeTable::parse(BIOMES_TSV).unwrap();
        assert_eq!(t.new_version, "1.26.70");
        assert_eq!(t.old_version, "1.21.50");
        assert_eq!(t.downgrade_id(194), 188); // sulfur_caves -> dripstone_caves
        assert_eq!(t.downgrade_id(195), 4); // dappled_forest -> forest
        assert_eq!(t.downgrade_id(196), 188); // ice_caves -> dripstone_caves
        assert_eq!(t.downgrade_id(1), 1); // plains identity
    }

    #[test]
    fn chain_applies_stepwise_and_refuses_gaps() {
        let t = SubstituteTable::parse(BLOCKS_TSV).unwrap();
        let some_new = *t.downgrade.keys().next().unwrap();
        let expect = t.downgrade_hash(some_new);
        let chain = SubstituteChain::new(vec![t]).unwrap();
        assert_eq!(
            chain.downgrade(some_new, "1.26.70", "1.21.50").unwrap(),
            expect
        );
        assert_eq!(chain.downgrade(some_new, "1.26.70", "1.26.70").unwrap(), some_new);
        assert!(chain.downgrade(some_new, "1.26.70", "1.20.0").is_err());
        assert!(chain.upgrade(expect, "1.21.50", "1.27.0").is_err());
    }

    #[test]
    fn strict_lookups_fail_closed() {
        let t = SubstituteTable::parse(BLOCKS_TSV).unwrap();
        let empty = HashSet::new();
        assert!(t.downgrade_strict(12345, &empty, &empty).is_err());
        assert!(t.upgrade_strict(12345, &empty, &empty).is_err());
        // Fingerprint mismatch refuses validation.
        assert!(t.validate(&empty, &empty).is_err());
    }

    #[test]
    fn embedded_tables_parse_once() {
        let blocks = embedded_block_table().unwrap();
        assert_eq!(blocks.new_version, "1.26.70");
        assert_eq!(blocks.old_version, "1.21.50");
        assert!(std::ptr::eq(blocks, embedded_block_table().unwrap()));
        let biomes = embedded_biome_table().unwrap();
        assert_eq!(biomes.downgrade_id(194), 188);
    }

    /// Hello that matches the embedded tables, built from
    /// the table headers themselves (biome_count is only
    /// checked nonzero: the biome header has no count).
    fn matching_hello(blocks: &SubstituteTable) -> Hello {
        Hello {
            protocol: 1,
            game_version: blocks.new_version.clone(),
            bedrock_commit: blocks.bedrock_commit.clone(),
            state_count: blocks.new_state_count,
            block_name_count: blocks.new_name_count,
            biome_count: 1,
        }
    }

    #[test]
    fn sidecar_hello_must_match_embedded_tables() {
        let blocks = embedded_block_table().unwrap();
        let biomes = embedded_biome_table().unwrap();
        // Header counts are parsed, not ignored.
        assert_eq!(blocks.new_state_count, 25047);
        assert_eq!(blocks.new_name_count, 1507);
        assert_eq!(biomes.bedrock_commit, blocks.bedrock_commit);
        let hello = matching_hello(blocks);
        check_sidecar_matches_tables(&hello, blocks, biomes).unwrap();
        // Each identity field refused on its own: a
        // mismatched sidecar must fail before generating
        // any chunk, not downgrade through the wrong
        // table and mix wrong-registry terrain with java
        // fallback chunks.
        for bad in [
            Hello {
                game_version: "1.21.50".into(),
                ..hello.clone()
            },
            Hello {
                bedrock_commit: "0".repeat(40),
                ..hello.clone()
            },
            Hello {
                state_count: hello.state_count + 1,
                ..hello.clone()
            },
            Hello {
                block_name_count: hello.block_name_count + 1,
                ..hello.clone()
            },
            Hello {
                biome_count: 0,
                ..hello.clone()
            },
        ] {
            assert!(
                check_sidecar_matches_tables(&bad, blocks, biomes)
                    .is_err(),
                "mismatched hello accepted: {bad:?}"
            );
        }
    }

    #[test]
    fn table_defects_refused_before_any_chunk() {
        // Placeholder rows, biome targets outside u16,
        // and block/biome tables built apart are refused
        // up front instead of surfacing per chunk (where
        // each affected chunk would fall back to java
        // beside accepted bedrock chunks).
        let header = "# new_version=9 old_version=8 \
                      bedrock_commit=abc new_states=2 \
                      new_names=2\n";
        let hello = Hello {
            protocol: 1,
            game_version: "9".into(),
            bedrock_commit: "abc".into(),
            state_count: 2,
            block_name_count: 2,
            biome_count: 1,
        };
        let blocks = SubstituteTable::parse(&format!(
            "{header}downgrade\t10\tminecraft:a\t0\t99\t\
             minecraft:z\t0\tcurated\n"
        ))
        .unwrap();
        let biomes = BiomeTable::parse(
            "# new_version=9 old_version=8 bedrock_commit=abc\n\
             downgrade\t194\tsulfur_caves\t188\t\
             dripstone_caves\tcurated\n",
        )
        .unwrap();
        check_sidecar_matches_tables(&hello, &blocks, &biomes)
            .unwrap();

        let placeholder = SubstituteTable::parse(&format!(
            "{header}# placeholder_names=minecraft:a\n\
             downgrade\t10\tminecraft:a\t0\t99\t\
             minecraft:z\t0\tplaceholder\n"
        ))
        .unwrap();
        assert!(
            check_sidecar_matches_tables(&hello, &placeholder, &biomes)
                .is_err()
        );

        let wide_biome = BiomeTable::parse(
            "# new_version=9 old_version=8 bedrock_commit=abc\n\
             downgrade\t194\tsulfur_caves\t70000\t\
             dripstone_caves\tcurated\n",
        )
        .unwrap();
        assert!(
            check_sidecar_matches_tables(&hello, &blocks, &wide_biome)
                .is_err()
        );

        let apart = BiomeTable::parse(
            "# new_version=9 old_version=8 bedrock_commit=def\n",
        )
        .unwrap();
        assert!(
            check_sidecar_matches_tables(&hello, &blocks, &apart)
                .is_err()
        );

        // No header counts: unverifiable, refused.
        let bare = SubstituteTable::parse(
            "# new_version=9 old_version=8 bedrock_commit=abc\n",
        )
        .unwrap();
        assert!(
            check_sidecar_matches_tables(&hello, &bare, &biomes)
                .is_err()
        );
    }

    #[test]
    fn downgrade_dedupes_palettes_and_ticks() {
        // Two new hashes landing on one old hash collapse
        // into a single palette slot; indices follow.
        let blocks = SubstituteTable::parse(
            "# new_version=9 old_version=8\n\
             downgrade\t10\tminecraft:a\t0\t99\tminecraft:z\t0\tcurated\n\
             downgrade\t11\tminecraft:b\t0\t99\tminecraft:z\t0\tcurated\n",
        )
        .unwrap();
        let biomes = BiomeTable::parse(
            "# new_version=9 old_version=8\n\
             downgrade\t194\tsulfur_caves\t188\tdripstone_caves\tcurated\n",
        )
        .unwrap();
        let mut indices = Box::new([0u16; 4096]);
        indices[1] = 1;
        indices[2] = 2;
        let mut chunk = Chunk {
            dimension: Dimension::Overworld,
            chunk_x: 0,
            chunk_z: 0,
            min_y: -64,
            subchunks: vec![SubChunk {
                palette: vec![10, 11, 42],
                indices,
                biome_palette: vec![194, 1],
                biome_indices: Box::new([0u16; 4096]),
            }],
            water: vec![],
            block_entities: vec![],
            entities: vec![],
            ticks: vec![PendingTick {
                x: 0,
                y: 0,
                z: 0,
                block_hash: 11,
                delay: 1,
            }],
        };
        chunk.downgrade_to_velors(&blocks, &biomes).unwrap();
        let sub = &chunk.subchunks[0];
        assert_eq!(sub.palette, vec![99, 42]);
        assert_eq!(sub.indices[0], 0);
        assert_eq!(sub.indices[1], 0);
        assert_eq!(sub.indices[2], 1);
        assert_eq!(sub.biome_palette, vec![188, 1]);
        assert_eq!(chunk.ticks[0].block_hash, 99);
        // Heights/biomes read the downgraded palettes.
        let heights = chunk.highest_non_air_y(42);
        assert_eq!(heights[0], -64 + 15);
        assert_eq!(chunk.surface_biomes(42)[0], 188);
    }

    #[test]
    fn downgrade_refusal_leaves_chunk_untouched_for_retry() {
        // A biome target outside u16 in the *second*
        // subchunk must refuse before the first subchunk
        // (or the pending ticks) is downgraded: a
        // half-downgraded chunk retried with a fixed table
        // would downgrade the early palettes twice.
        let blocks = SubstituteTable::parse(
            "# new_version=9 old_version=8\n\
             downgrade\t10\tminecraft:a\t0\t99\tminecraft:z\t0\tcurated\n",
        )
        .unwrap();
        let wide_biomes = BiomeTable::parse(
            "# new_version=9 old_version=8\n\
             downgrade\t194\tsulfur_caves\t70000\t\
             dripstone_caves\tcurated\n",
        )
        .unwrap();
        let sub = |biome: u16| SubChunk {
            palette: vec![10],
            indices: Box::new([0u16; 4096]),
            biome_palette: vec![biome],
            biome_indices: Box::new([0u16; 4096]),
        };
        let mut chunk = Chunk {
            dimension: Dimension::Overworld,
            chunk_x: 0,
            chunk_z: 0,
            min_y: -64,
            subchunks: vec![sub(1), sub(194)],
            water: vec![],
            block_entities: vec![],
            entities: vec![],
            ticks: vec![PendingTick {
                x: 0,
                y: 0,
                z: 0,
                block_hash: 10,
                delay: 1,
            }],
        };
        let err = chunk
            .downgrade_to_velors(&blocks, &wide_biomes)
            .unwrap_err()
            .to_string();
        assert!(err.contains("70000"), "{err}");
        assert_eq!(chunk.subchunks[0].palette, vec![10]);
        assert_eq!(chunk.subchunks[1].palette, vec![10]);
        assert_eq!(chunk.subchunks[0].biome_palette, vec![1]);
        assert_eq!(chunk.subchunks[1].biome_palette, vec![194]);
        assert_eq!(chunk.ticks[0].block_hash, 10);
        // Retry with a fixed table downgrades exactly once.
        let biomes = BiomeTable::parse(
            "# new_version=9 old_version=8\n\
             downgrade\t194\tsulfur_caves\t188\t\
             dripstone_caves\tcurated\n",
        )
        .unwrap();
        chunk.downgrade_to_velors(&blocks, &biomes).unwrap();
        assert_eq!(chunk.subchunks[0].palette, vec![99]);
        assert_eq!(chunk.subchunks[1].palette, vec![99]);
        assert_eq!(chunk.subchunks[1].biome_palette, vec![188]);
        assert_eq!(chunk.ticks[0].block_hash, 99);
    }

    #[test]
    fn sidecar_candidates_order_and_dedup() {
        let exe = Path::new("/opt/velors");
        let cwd = Path::new("/home/x/velors");
        let got = sidecar_candidates(Some(exe), cwd);
        let name = format!("bedrock-sidecar{}", std::env::consts::EXE_SUFFIX);
        assert_eq!(
            got,
            vec![
                exe.join(".velors/bin").join(format!(
                    "velors-engine-bedrock{}", std::env::consts::EXE_SUFFIX)),
                exe.join(&name),
                // Android name beside the exe (exe dir ==
                // nativeLibraryDir) is a known route too.
                exe.join(ANDROID_SIDECAR_LIB_NAME),
                exe.join("tools/bedrock-sidecar").join(&name),
                cwd.join("tools/bedrock-sidecar").join(&name),
                cwd.join(&name),
            ]
        );
        // exe dir == cwd collapses duplicates.
        assert_eq!(sidecar_candidates(Some(cwd), cwd).len(), 4);
        assert_eq!(sidecar_candidates(None, cwd).len(), 2);
    }

    #[test]
    fn discover_sidecar_android_native_library_dir_route() {
        // Regression: on Android the sidecar only exists as
        // libvelors_engine.so inside nativeLibraryDir, which
        // neither current_exe() nor cwd points at; the
        // launcher passes it via BEDROCK_NATIVE_LIBRARY_DIR.
        let native_dir = "/data/app/com.example.velors-1/lib/arm64";
        let expected = Path::new(native_dir).join(ANDROID_SIDECAR_LIB_NAME);
        let got = discover_sidecar_from(
            None,
            Some(native_dir),
            Some(Path::new("/system/bin")),
            Path::new("/"),
            |p| p == expected,
        )
        .unwrap();
        assert_eq!(got, expected);

        // Set-but-missing is fail-loud and authoritative: it
        // names the expected .so path and does NOT fall
        // through to an existing cwd candidate (that would
        // hide an APK packaging bug behind a stray binary).
        let cwd = Path::new("/home/x/velors");
        let stray = cwd.join(format!(
            "bedrock-sidecar{}",
            std::env::consts::EXE_SUFFIX
        ));
        let err = discover_sidecar_from(
            None,
            Some(native_dir),
            None,
            cwd,
            |p| p == stray,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains(BEDROCK_NATIVE_LIBRARY_DIR_ENV), "{err}");
        assert!(err.contains(&expected.display().to_string()), "{err}");

        // Empty/relative nativeLibraryDir is a launcher bug,
        // not a route: joining it would resolve
        // libvelors_engine.so against the process cwd and
        // could silently pick a stray binary there. It must
        // fail loud naming the env var even when that
        // relative .so (or a cwd candidate) exists.
        for bad_dir in ["", "relative/lib/arm64"] {
            let relative_so =
                Path::new(bad_dir).join(ANDROID_SIDECAR_LIB_NAME);
            let err = discover_sidecar_from(
                None,
                Some(bad_dir),
                None,
                cwd,
                |p| p == relative_so || p == stray,
            )
            .unwrap_err()
            .to_string();
            assert!(err.contains(BEDROCK_NATIVE_LIBRARY_DIR_ENV), "{err}");
            assert!(err.contains(ANDROID_SIDECAR_LIB_NAME), "{err}");
        }

        // BEDROCK_SIDECAR_BIN still wins over the Android route.
        let got = discover_sidecar_from(
            Some("/opt/bedrock-sidecar"),
            Some(native_dir),
            None,
            cwd,
            |p| p == Path::new("/opt/bedrock-sidecar"),
        )
        .unwrap();
        assert_eq!(got, PathBuf::from("/opt/bedrock-sidecar"));

        // Nothing found: the error teaches the Android route
        // instead of only naming BEDROCK_SIDECAR_BIN.
        let err = discover_sidecar_from(None, None, None, cwd, |_| false)
            .unwrap_err()
            .to_string();
        assert!(err.contains(BEDROCK_NATIVE_LIBRARY_DIR_ENV), "{err}");
        assert!(err.contains(ANDROID_SIDECAR_LIB_NAME), "{err}");
    }

    #[test]
    fn spawn_failure_names_the_program_path() {
        // On Android a discovered libvelors_engine.so can
        // still fail to exec (not extracted executable,
        // wrong ABI): the log must name the exact path
        // that failed, not a bare OS error.
        let program =
            "/data/app/com.example.velors-1/lib/arm64/libvelors_engine.so";
        let err = match BedrockSidecar::spawn(SidecarConfig::new(program)) {
            Ok(_) => panic!("missing program must fail to spawn"),
            Err(e) => e.to_string(),
        };
        assert!(err.contains(program), "{err}");
    }

    #[test]
    fn decode_chunk_refuses_impossible_counts_and_water() {
        // Header: type, req id, dim, cx, cz, min_y, subs=1,
        // then uniform block + biome layers, then a bogus
        // water_len, then an impossible entity count.
        let mut payload = vec![0x82u8];
        payload.extend_from_slice(&7u32.to_le_bytes());
        payload.push(0);
        payload.extend_from_slice(&0i32.to_le_bytes());
        payload.extend_from_slice(&0i32.to_le_bytes());
        payload.extend_from_slice(&(-64i16).to_le_bytes());
        payload.push(1);
        payload.extend_from_slice(&1u16.to_le_bytes());
        payload.extend_from_slice(&123i32.to_le_bytes());
        payload.push(0); // uniform indices
        payload.extend_from_slice(&1u16.to_le_bytes());
        payload.extend_from_slice(&1u16.to_le_bytes());
        payload.push(0);
        // water_len 7 is neither 0 nor 512 for one subchunk.
        payload.extend_from_slice(&7u32.to_le_bytes());
        payload.extend_from_slice(&[0u8; 7]);
        assert!(decode_chunk(&payload, Dimension::Overworld, 0, 0).is_err());
        // Valid water (0), then entity count that cannot fit.
        let mut payload2 = payload[..payload.len() - 11].to_vec();
        payload2.extend_from_slice(&0u32.to_le_bytes()); // water
        payload2.extend_from_slice(&0u32.to_le_bytes()); // block entities
        payload2.extend_from_slice(&u32::MAX.to_le_bytes()); // entities
        assert!(decode_chunk(&payload2, Dimension::Overworld, 0, 0).is_err());
    }

    #[test]
    fn indices_unpack_matches_naive_packing() {
        // Every legal width, values spanning the full range,
        // packed LSB-first by hand and read back through the
        // bit-accumulator unpacker.
        for bits in 1..=16usize {
            let mask = ((1u32 << bits) - 1) as u16;
            let values: Vec<u16> = (0..4096u32)
                .map(|i| ((i.wrapping_mul(2_654_435_761) >> 16) as u16) & mask)
                .collect();
            let mut payload = vec![bits as u8];
            let mut acc: u32 = 0;
            let mut avail = 0usize;
            for &v in &values {
                acc |= (v as u32) << avail;
                avail += bits;
                while avail >= 8 {
                    payload.push(acc as u8);
                    acc >>= 8;
                    avail -= 8;
                }
            }
            if avail > 0 {
                payload.push(acc as u8);
            }
            let mut rd = Reader::new(&payload);
            let got = rd.indices(1usize << bits).unwrap();
            assert_eq!(&got[..], &values[..], "bits={bits}");
            rd.done().unwrap();
        }
        // Out-of-range index still refused.
        let mut payload = vec![1u8];
        payload.extend([0xFFu8; 512]);
        let mut rd = Reader::new(&payload);
        assert!(rd.indices(1).is_err());
    }

    #[test]
    fn remap_identity_palette_leaves_indices_untouched() {
        let mut palette = vec![10, 20, 20];
        let mut indices = Box::new([0u16; 4096]);
        indices[1] = 1;
        indices[2] = 2;
        remap_palette(&mut palette, &mut indices, |h| h);
        assert_eq!(palette, vec![10, 20, 20]);
        assert_eq!(indices[2], 2);
        // Changed values with no collision keep every
        // slot (the common downgrade case): palette is
        // rewritten, indices stay as they were.
        let mut palette2 = vec![10, 11, 42];
        let mut indices2 = Box::new([0u16; 4096]);
        indices2[1] = 1;
        indices2[2] = 2;
        remap_palette(&mut palette2, &mut indices2, |h| h + 100);
        assert_eq!(palette2, vec![110, 111, 142]);
        assert_eq!(indices2[1], 1);
        assert_eq!(indices2[2], 2);
        // A changed mapping still dedupes (small-palette path).
        remap_palette(&mut palette, &mut indices, |h| {
            if h == 20 {
                10
            } else {
                h
            }
        });
        assert_eq!(palette, vec![10]);
        assert_eq!(indices[1], 0);
        assert_eq!(indices[2], 0);
    }

    #[test]
    fn remap_large_palette_dedupes_in_place() {
        // >64 entries take the HashMap dedupe branch, which
        // compacts the mapped palette in place: a collision
        // late in the palette must still collapse onto the
        // first-seen slot and rewrite indices to match.
        let mut palette: Vec<i32> = (0..100).collect();
        let mut indices = Box::new([0u16; 4096]);
        indices[1] = 1;
        indices[2] = 99;
        indices[3] = 50;
        remap_palette(&mut palette, &mut indices, |h| {
            if h == 99 {
                1000 // collides with 0 -> 1000
            } else {
                h + 1000
            }
        });
        assert_eq!(palette.len(), 99);
        assert_eq!(palette[0], 1000);
        assert_eq!(palette[98], 1098);
        assert_eq!(indices[0], 0);
        assert_eq!(indices[1], 1);
        assert_eq!(indices[2], 0);
        assert_eq!(indices[3], 50);
        // Large palette, changed values, no collision:
        // every entry keeps its slot, indices untouched.
        let mut palette: Vec<i32> = (0..100).collect();
        let mut indices = Box::new([0u16; 4096]);
        indices[1] = 99;
        remap_palette(&mut palette, &mut indices, |h| h + 1000);
        assert_eq!(palette.len(), 100);
        assert_eq!(palette[99], 1099);
        assert_eq!(indices[1], 99);
    }

    #[test]
    fn heights_large_palette_air_lookup() {
        // Palette wider than the stack is-air buffer: air
        // and stone sit past slot 64, so the heap fallback
        // must resolve them, not the stack prefix.
        let mut palette = vec![200i32; 72];
        palette[70] = 100; // air
        palette[71] = 201; // stone
        let mut indices = Box::new([70u16; 4096]);
        indices[1 << 8 | 2 << 4 | 3] = 71;
        let chunk = Chunk {
            dimension: Dimension::Overworld,
            chunk_x: 0,
            chunk_z: 0,
            min_y: 0,
            subchunks: vec![SubChunk {
                palette,
                indices,
                biome_palette: vec![7],
                biome_indices: Box::new([0u16; 4096]),
            }],
            water: vec![],
            block_entities: vec![],
            entities: vec![],
            ticks: vec![],
        };
        let heights = chunk.highest_non_air_y(100);
        assert_eq!(heights[1 * 16 + 2], 3);
        assert_eq!(heights[0], -1);
    }

    #[test]
    fn heights_skip_air_sections_and_empty_chunk_is_safe() {
        // Bottom section: one stone at (lx=2, lz=3, ly=5);
        // top section all air. Every other column all air.
        let mut indices = Box::new([0u16; 4096]);
        indices[2 << 8 | 3 << 4 | 5] = 1;
        let chunk = Chunk {
            dimension: Dimension::Overworld,
            chunk_x: 0,
            chunk_z: 0,
            min_y: -64,
            subchunks: vec![
                SubChunk {
                    palette: vec![100, 200],
                    indices,
                    biome_palette: vec![7],
                    biome_indices: Box::new([0u16; 4096]),
                },
                SubChunk {
                    palette: vec![100],
                    indices: Box::new([0u16; 4096]),
                    biome_palette: vec![9],
                    biome_indices: Box::new([0u16; 4096]),
                },
            ],
            water: vec![],
            block_entities: vec![],
            entities: vec![],
            ticks: vec![],
        };
        let heights = chunk.highest_non_air_y(100);
        assert_eq!(heights[2 * 16 + 3], -64 + 5);
        assert_eq!(heights[0], -65);
        assert_eq!(chunk.surface_biomes(100)[2 * 16 + 3], 7);
        // All-air column reads the biome at min_y.
        assert_eq!(chunk.surface_biomes(100)[0], 7);
        // Empty chunk: sentinel heights, zero biomes, no panic.
        let empty = Chunk {
            subchunks: vec![],
            ..chunk.clone()
        };
        assert_eq!(empty.highest_non_air_y(100), [-65; 256]);
        assert_eq!(empty.surface_biomes(100), [0; 256]);
        // Reusing precomputed heights (the server
        // conversion path) gives identical biomes without
        // rescanning the column tops, empty chunk included.
        assert_eq!(
            chunk.surface_biomes_with_heights(&heights),
            chunk.surface_biomes(100)
        );
        assert_eq!(
            empty.surface_biomes_with_heights(&[-65; 256]),
            [0; 256]
        );
        // A stale height above this chunk's top clamps to
        // the top section instead of panicking.
        let mut stale = heights;
        stale[0] = 10_000;
        assert_eq!(chunk.surface_biomes_with_heights(&stale)[0], 9);
    }

    /// A failed shared start (the startup warmup, or a
    /// crashed client's respawn) arms the spawn cooldown:
    /// callers queued behind the slot lock get the cached
    /// failure immediately instead of each repeating the
    /// spawn + hello, the cooldown expires on schedule,
    /// and shutdown's clear retries at once.
    #[test]
    fn spawn_failure_cooldown_blocks_then_expires() {
        let mut slot = SharedSlot::default();
        let t0 = Instant::now();
        assert!(slot.cooldown_error(t0).is_none());
        slot.record_spawn_failure(
            &Error::Spawn(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "binary missing",
            )),
            t0,
        );
        let err = slot
            .cooldown_error(t0 + Duration::from_secs(59))
            .expect("cooldown still running");
        assert!(
            err.to_string().contains("binary missing"),
            "cached failure named: {err}"
        );
        assert!(
            slot.cooldown_error(t0 + SPAWN_RETRY_COOLDOWN)
                .is_none(),
            "expired cooldown lets the next caller retry"
        );
        slot.record_spawn_failure(&Error::Sidecar("boom".into()), t0);
        slot.clear_cooldown();
        assert!(slot.cooldown_error(t0).is_none());
    }

    #[test]
    fn generate_timeout_parse_falls_back_safely() {
        assert_eq!(parse_generate_timeout(None), DEFAULT_GENERATE_TIMEOUT);
        assert_eq!(
            parse_generate_timeout(Some("")),
            DEFAULT_GENERATE_TIMEOUT
        );
        assert_eq!(
            parse_generate_timeout(Some("0")),
            DEFAULT_GENERATE_TIMEOUT
        );
        assert_eq!(
            parse_generate_timeout(Some("-5")),
            DEFAULT_GENERATE_TIMEOUT
        );
        assert_eq!(
            parse_generate_timeout(Some("abc")),
            DEFAULT_GENERATE_TIMEOUT
        );
        assert_eq!(
            parse_generate_timeout(Some("2500")),
            Duration::from_millis(2500)
        );
    }

    /// Spawn a fake sidecar: a shell script with the given
    /// body (the `--cache` argument is ignored by `sh`).
    /// Returns the client and the script path to remove.
    #[cfg(unix)]
    fn fake_sidecar(name: &str, body: &str) -> (BedrockSidecar, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!(
            "velors-bedrock-fake-{name}-{}",
            std::process::id()
        ));
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(
            &path,
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        // Executing a just-written script can transiently
        // fail with ETXTBSY; retry briefly.
        let mut client = None;
        for _ in 0..50 {
            match BedrockSidecar::spawn(SidecarConfig::new(&path)) {
                Ok(c) => {
                    client = Some(c);
                    break;
                }
                Err(Error::Spawn(e))
                    if e.kind()
                        == std::io::ErrorKind::ExecutableFileBusy =>
                {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => panic!("spawn fake sidecar: {e}"),
            }
        }
        (client.expect("fake sidecar spawn"), path)
    }

    /// A sidecar that dies between the `is_dead` check and
    /// the stdin write surfaces as `Crashed`, not
    /// `Protocol`: only `Crashed` gets the restart-and-
    /// retry-once in `generate_chunk_shared`, anything else
    /// sends the server to its 60s java fallback. The fake
    /// closes stdin but keeps stdout open, so the reader
    /// thread never sees EOF and only the write can fail;
    /// the stderr marker (printed after the close) makes
    /// that ordering deterministic. In-flight requests on
    /// the same connection are failed too, not left to
    /// their timeouts.
    #[cfg(unix)]
    #[test]
    fn stdin_write_failure_is_crashed_and_fails_pending() {
        let (sc, script) = fake_sidecar(
            "closed-stdin",
            "exec 0<&-\necho ready >&2\nexec sleep 30",
        );
        for _ in 0..250 {
            if sc
                .stderr_tail
                .lock()
                .unwrap()
                .iter()
                .any(|l| l == "ready")
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let (tx, rx) = mpsc::channel();
        sc.pending.lock().unwrap().insert(999, tx);
        let err = sc.hello(Duration::from_secs(5)).unwrap_err();
        assert!(
            matches!(err, Error::Crashed { .. }),
            "write failure must be Crashed, got {err:?}"
        );
        assert!(sc.is_dead(), "connection must be marked dead");
        let pending_err = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("pending request must be failed, not left hanging")
            .unwrap_err();
        assert!(matches!(pending_err, Error::Crashed { .. }));
        drop(sc);
        let _ = std::fs::remove_file(script);
    }

    /// A frame too short to carry type + request id is a
    /// dead connection, not a frame to skip: skipping it
    /// leaves the request it belonged to hanging until its
    /// timeout (180s on the generate path).
    #[cfg(unix)]
    #[test]
    fn short_frame_is_crashed_not_a_hang() {
        let (sc, script) = fake_sidecar(
            "short-frame",
            "printf '\\002\\000\\000\\000\\201\\001'\nexec sleep 30",
        );
        let err = sc.hello(Duration::from_secs(5)).unwrap_err();
        assert!(
            matches!(err, Error::Crashed { .. }),
            "short frame must be Crashed, got {err:?}"
        );
        drop(sc);
        let _ = std::fs::remove_file(script);
    }

    /// Live IPC test against a built sidecar. Set
    /// BEDROCK_SIDECAR_BIN to the binary path (and run from the
    /// sidecar dir or set BEDROCK_WORLDGEN_DIR) to enable; skipped
    /// otherwise so the crate test suite stays hermetic.
    #[test]
    fn live_ipc_all_dimensions() {
        let Ok(bin) = std::env::var("BEDROCK_SIDECAR_BIN") else {
            return;
        };
        let mut config = SidecarConfig::new(bin);
        if let Ok(dir) = std::env::var("BEDROCK_DATA_DIR") {
            config.data_dir = Some(PathBuf::from(dir));
        }
        let sc = BedrockSidecar::spawn(config).unwrap();
        let hello = sc.hello(Duration::from_secs(60)).unwrap();
        assert_eq!(hello.state_count, 25047);
        assert_eq!(hello.block_name_count, 1507);
        assert_eq!(hello.biome_count, 90);
        let dump = sc.registry(Duration::from_secs(60)).unwrap();
        assert_eq!(dump.states.len(), 25047);
        let air = dump
            .states
            .iter()
            .find(|s| s.name == "minecraft:air")
            .unwrap()
            .hash;
        // Deterministic non-air counts, seed 12345 chunk (0,0),
        // cross-checked with tools/bedrock-sidecar/test_ipc.py.
        for (dim, want_non_air, want_subs) in [
            (Dimension::Overworld, 32161usize, 24usize),
            (Dimension::Nether, 31529, 8),
            (Dimension::End, 14084, 16),
        ] {
            let chunk = sc
                .generate(dim, 12345, 0, 0, Duration::from_secs(300))
                .unwrap();
            assert_eq!(chunk.subchunks.len(), want_subs, "{dim:?}");
            assert_eq!(chunk.non_air_count(air), want_non_air, "{dim:?}");
        }
        sc.shutdown();
        // Shared-client path (discovery via BEDROCK_SIDECAR_BIN,
        // lazy spawn + hello, downgrade to 1.21.50).
        assert_eq!(shared_hello().unwrap().protocol, 1);
        let chunk =
            generate_chunk_shared(Dimension::Overworld, 12345, 0, 0).unwrap();
        assert_eq!(chunk.subchunks.len(), 24);
        assert_eq!(chunk.min_y, -64);
        let heights = chunk.highest_non_air_y(air);
        assert!(heights.iter().all(|&y| (-64..320).contains(&y)));
        assert!(chunk.surface_biomes(air).iter().all(|&b| b >= 0));
        shutdown_shared();
    }
}
