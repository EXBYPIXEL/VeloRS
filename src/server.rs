//! Server core: tokio UDP demux -> per-session tasks (RakNet) ->
//! bounded flume queues -> dedicated 20-TPS tick thread (game logic).
//! Chunk generation and per-dimension entity ticking run on rayon.
//!
//! Flow and packet order mirror server.py `Server` (9777-18514).

use crate::codec::{Reader, Writer};
use crate::commands::{
    self, Bossbar, CommandContext, ContextSnapshot, Effect, EntityRef, Objective,
    ScoreboardEffect, Team, World as CommandWorld, WorldBorder,
};
use crate::config::{
    self, Config, GenOptions, MINECRAFT_VERSION, PROTOCOL_VERSION,
};
use crate::dimensions;
use crate::entities::{
    self, BlockAccess, EntityEvent, ItemEntity, Mob, PlayerView, Projectile,
    TargetRef, TickContext, Weather, XpOrb,
};
use crate::inventory::{self, SlotRef, TransactionOutcome};
use crate::packets::*;
use crate::player::{Outbound, Player, PlayerStateKind, MAX_MOVE_PER_PACKET};
use crate::plugins::{player_json, PluginManager};
use serde_json::{json, Value as Json};
use crate::raknet::{monotonic_now, Connection, ConnectionEvent, RakNetServer};
use crate::registry::{air_hash, registry, StateValue};
use crate::structures;
use crate::worldgen::{self, ChunkData, Gen};
use dashmap::DashMap;
use rayon::prelude::*;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Global log buffer (stdout + Android UI drain)
// ---------------------------------------------------------------------------

static LOG_BUFFER: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

fn log_buffer() -> &'static Mutex<Vec<String>> {
    LOG_BUFFER.get_or_init(|| Mutex::new(Vec::new()))
}

/// Formatted log entry point: captures real calling thread/module
/// via the Pumpkin-style console, then prints + buffers once.
#[track_caller]
pub fn log_line(msg: impl Into<String>) {
    let msg = msg.into();
    let (level, _) = crate::console::classify(&msg);
    crate::console::log(level, msg);
}

static LOG_FILE: OnceLock<RwLock<Option<std::fs::File>>> = OnceLock::new();
static CRASH_DIR: OnceLock<RwLock<Option<std::path::PathBuf>>> =
    OnceLock::new();

/// Point the file log at logs/latest.log (log-to-file toggle).
pub fn set_log_file(path: Option<std::path::PathBuf>) {
    let cell = LOG_FILE.get_or_init(|| RwLock::new(None));
    let file = path.and_then(|p| {
        std::fs::OpenOptions::new().create(true).append(true).open(p).ok()
    });
    if let Ok(mut guard) = cell.write() {
        *guard = file;
    }
}

/// Install (once) a panic hook writing crash-reports/crash-<ts>.txt.
pub fn set_crash_reports(dir: Option<std::path::PathBuf>) {
    let cell = CRASH_DIR.get_or_init(|| RwLock::new(None));
    if let Ok(mut guard) = cell.write() {
        *guard = dir;
    }
    static HOOK: OnceLock<()> = OnceLock::new();
    HOOK.get_or_init(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if let Some(cell) = CRASH_DIR.get() {
                if let Ok(guard) = cell.read() {
                    if let Some(dir) = guard.as_ref() {
                        let ts = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs()).unwrap_or(0);
                        let path = dir.join(format!("crash-{}.txt", ts));
                        let _ = std::fs::write(&path, format!(
                            "velors {} crash report\nprotocol {}                              (Minecraft {})\n\n{}\n",
                            config::SOFTWARE_VERSION, PROTOCOL_VERSION,
                            MINECRAFT_VERSION, info));
                    }
                }
            }
            prev(info);
        }));
    });
}

/// Raw sink used by console::log (already formatted): print + buffer.
pub fn log_line_raw(msg: impl Into<String>) {
    let line = msg.into();
    println!("{}", line);
    if let Some(cell) = LOG_FILE.get() {
        if let Ok(mut guard) = cell.write() {
            if let Some(file) = guard.as_mut() {
                use std::io::Write;
                let _ = writeln!(file, "{}", line);
            }
        }
    }
    if let Ok(mut buf) = log_buffer().lock() {
        buf.push(line);
        if buf.len() > 2000 {
            let excess = buf.len() - 2000;
            buf.drain(..excess);
        }
    }
}

/// Drain the log buffer (JNI `nativeLog`).
pub fn drain_log() -> String {
    match log_buffer().lock() {
        Ok(mut buf) => {
            let out = buf.join("\n");
            buf.clear();
            out
        }
        Err(_) => String::new(),
    }
}

// ---------------------------------------------------------------------------
// World: DashMap chunk cache + edited-block overlay per dimension
// ---------------------------------------------------------------------------

pub struct World {
    pub seed: i64,
    /// Modular generation toggles; swapped live by /reload.
    options: RwLock<GenOptions>,
    /// (nether, end) dimension toggles; swapped live by /reload.
    dimensions_enabled: RwLock<(bool, bool)>,
    max_cached_chunks: RwLock<usize>,
    /// Dedicated chunk-generation pool (chunk-generation-threads).
    chunk_pool: Option<Arc<rayon::ThreadPool>>,
    /// (dim, cx, cz) -> generated chunk (edits applied at generation).
    chunks: DashMap<(i32, i32, i32), Arc<ChunkData>>,
    /// (dim, cx, cz) -> encoded LevelChunk packet.
    chunk_packets: DashMap<(i32, i32, i32), Arc<Vec<u8>>>,
    /// Edited blocks per dimension: pos -> (runtime id, block name).
    edits: [DashMap<(i32, i32, i32), (i32, String)>; 3],
    /// (dim, cx, cz) -> edited positions in that chunk (index).
    edit_index: DashMap<(i32, i32, i32), Vec<(i32, i32, i32)>>,
    /// Biome overrides per dimension (fillbiome).
    biome_overrides: [DashMap<(i32, i32, i32), i32>; 3],
}

fn dim_idx(dim: i32) -> usize {
    dim.clamp(0, 2) as usize
}

impl World {
    pub fn new(seed: i64) -> Self {
        Self::from_config(&Config { world_seed: seed,
                                    ..Config::default() }, None)
    }

    pub fn from_config(config: &Config,
                       chunk_pool: Option<Arc<rayon::ThreadPool>>) -> Self {
        World {
            seed: config.world_seed,
            options: RwLock::new(config.gen_options()),
            dimensions_enabled: RwLock::new(
                (config.nether_enabled, config.end_enabled)),
            max_cached_chunks: RwLock::new(config.max_cached_chunks),
            chunk_pool,
            chunks: DashMap::new(),
            chunk_packets: DashMap::new(),
            edits: [DashMap::new(), DashMap::new(), DashMap::new()],
            edit_index: DashMap::new(),
            biome_overrides: [DashMap::new(), DashMap::new(), DashMap::new()],
        }
    }

    pub fn spawn_point(&self) -> Vec3 {
        let options = *self.options.read().unwrap();
        let (x, y, z) =
            Gen::with_options(self.seed, options).spawn_point();
        (x as f32, y as f32, z as f32)
    }

    /// Apply reloaded generation toggles and drop cached chunks so
    /// newly streamed chunks use the new settings. Player edits are
    /// kept and re-applied on regeneration.
    pub fn apply_config(&self, config: &Config) {
        *self.options.write().unwrap() = config.gen_options();
        *self.dimensions_enabled.write().unwrap() =
            (config.nether_enabled, config.end_enabled);
        *self.max_cached_chunks.write().unwrap() =
            config.max_cached_chunks;
        self.chunks.clear();
        self.chunk_packets.clear();
    }

    pub fn edit_count(&self) -> usize {
        self.edits.iter().map(|d| d.len()).sum()
    }

    fn chunk_edits(&self, dim: i32, cx: i32, cz: i32) -> HashMap<(i32, i32, i32), i32> {
        let mut out = HashMap::new();
        if let Some(positions) = self.edit_index.get(&(dim, cx, cz)) {
            for pos in positions.iter() {
                if let Some(e) = self.edits[dim_idx(dim)].get(pos) {
                    out.insert(*pos, e.0);
                }
            }
        }
        out
    }

    fn chunk_biome_overrides(
        &self,
        dim: i32,
        cx: i32,
        cz: i32,
    ) -> HashMap<(i32, i32, i32), i32> {
        let mut out = HashMap::new();
        for entry in self.biome_overrides[dim_idx(dim)].iter() {
            let (x, y, z) = *entry.key();
            if x.div_euclid(16) == cx && z.div_euclid(16) == cz {
                out.insert((x, y, z), *entry.value());
            }
        }
        out
    }

    /// Generate (or fetch) a chunk, with structures + edits applied.
    pub fn chunk(&self, dim: i32, cx: i32, cz: i32) -> Arc<ChunkData> {
        if let Some(c) = self.chunks.get(&(dim, cx, cz)) {
            return c.clone();
        }
        let options = *self.options.read().unwrap();
        let mut chunk = if dim == 0 {
            structures::generate_chunk_with_options(
                cx, cz, self.seed, options)
        } else {
            let (nether, end) = *self.dimensions_enabled.read().unwrap();
            let enabled = if dim == dimensions::DIM_NETHER {
                nether
            } else {
                end
            };
            dimensions::generate_dimension_chunk_options(
                cx, cz, dim, self.seed, options, enabled)
        };
        let edits = self.chunk_edits(dim, cx, cz);
        if !edits.is_empty() {
            chunk.apply_edits(&edits);
        }
        let chunk = Arc::new(chunk);
        if self.chunks.len() > *self.max_cached_chunks.read().unwrap() {
            self.chunks.clear();
            self.chunk_packets.clear();
        }
        self.chunks.insert((dim, cx, cz), chunk.clone());
        chunk
    }

    /// Encoded LevelChunk packet for a chunk (cached).
    pub fn chunk_packet(&self, dim: i32, cx: i32, cz: i32) -> Arc<Vec<u8>> {
        if let Some(p) = self.chunk_packets.get(&(dim, cx, cz)) {
            return p.clone();
        }
        let chunk = self.chunk(dim, cx, cz);
        let overrides = self.chunk_biome_overrides(dim, cx, cz);
        let overrides = if overrides.is_empty() {
            None
        } else {
            Some(&overrides)
        };
        let packet = if dim == 0 {
            worldgen::level_chunk_packet(&chunk, overrides)
        } else {
            encode_dimension_chunk(&chunk, dim, overrides)
        };
        let packet = Arc::new(packet);
        self.chunk_packets
            .insert((dim, cx, cz), packet.clone());
        packet
    }

    /// Parallel chunk generation + encoding (rayon pool). Returns
    /// packets in the same order as `coords` ((dim, cx, cz) each).
    pub fn chunk_packets_parallel(
        &self,
        coords: &[(i32, i32, i32)],
    ) -> Vec<Arc<Vec<u8>>> {
        let _ = registry();
        let work = || {
            coords
                .par_iter()
                .map(|&(dim, cx, cz)| self.chunk_packet(dim, cx, cz))
                .collect()
        };
        match &self.chunk_pool {
            Some(pool) => pool.install(work),
            None => work(),
        }
    }

    pub fn cached_chunks(&self) -> usize {
        self.chunks.len()
    }

    /// (name, runtime) at a position, edits first (Python `get_block`).
    pub fn block(&self, x: i32, y: i32, z: i32, dim: i32) -> (String, i32) {
        if let Some(e) = self.edits[dim_idx(dim)].get(&(x, y, z)) {
            return (e.1.clone(), e.0);
        }
        let chunk = self.chunk(dim, x.div_euclid(16), z.div_euclid(16));
        let runtime = chunk.block_at(x.rem_euclid(16), y, z.rem_euclid(16));
        let name = registry()
            .by_hash
            .get(&runtime)
            .map(|(n, _)| n.clone())
            .unwrap_or_else(|| "minecraft:air".into());
        (name, runtime)
    }

    pub fn block_name(&self, x: i32, y: i32, z: i32, dim: i32) -> String {
        self.block(x, y, z, dim).0
    }

    pub fn block_runtime(&self, x: i32, y: i32, z: i32, dim: i32) -> i32 {
        if let Some(e) = self.edits[dim_idx(dim)].get(&(x, y, z)) {
            return e.0;
        }
        let chunk = self.chunk(dim, x.div_euclid(16), z.div_euclid(16));
        chunk.block_at(x.rem_euclid(16), y, z.rem_euclid(16))
    }

    /// Write an edited block; invalidates the cached chunk + packet.
    pub fn set_block(&self, x: i32, y: i32, z: i32, dim: i32, name: &str, runtime: i32) -> i32 {
        let key = (x, y, z);
        let is_new = !self.edits[dim_idx(dim)].contains_key(&key);
        self.edits[dim_idx(dim)].insert(key, (runtime, name.to_string()));
        if is_new {
            self.edit_index
                .entry((dim, x.div_euclid(16), z.div_euclid(16)))
                .or_default()
                .push(key);
        }
        self.chunks.remove(&(dim, x.div_euclid(16), z.div_euclid(16)));
        self.chunk_packets
            .remove(&(dim, x.div_euclid(16), z.div_euclid(16)));
        runtime
    }

    pub fn set_biome_override(&self, x: i32, y: i32, z: i32, dim: i32, biome: i32) {
        self.biome_overrides[dim_idx(dim)].insert((x, y, z), biome);
        self.chunk_packets
            .remove(&(dim, x.div_euclid(16), z.div_euclid(16)));
    }

    pub fn surface_height(&self, x: i32, z: i32, dim: i32) -> i32 {
        let chunk = self.chunk(dim, x.div_euclid(16), z.div_euclid(16));
        chunk.heights[(x.rem_euclid(16) * 16 + z.rem_euclid(16)) as usize]
    }

    pub fn biome_at(&self, x: i32, z: i32, dim: i32) -> i32 {
        let chunk = self.chunk(dim, x.div_euclid(16), z.div_euclid(16));
        chunk.biomes[(x.rem_euclid(16) * 16 + z.rem_euclid(16)) as usize]
    }
}

impl BlockAccess for World {
    fn block_name(&self, x: i32, y: i32, z: i32, dimension: i32) -> Cow<'_, str> {
        Cow::Owned(self.block_name(x, y, z, dimension))
    }
    fn surface_height(&self, x: i32, z: i32, dimension: i32) -> i32 {
        World::surface_height(self, x, z, dimension)
    }
    fn biome_at(&self, x: i32, z: i32, dimension: i32) -> i32 {
        World::biome_at(self, x, z, dimension)
    }
}

/// LevelChunk encoding for nether/end from an already-generated chunk
/// (mirrors dimensions::dimension_chunk_payload without regenerating).
fn encode_dimension_chunk(
    chunk: &ChunkData,
    dim: i32,
    biome_overrides: Option<&HashMap<(i32, i32, i32), i32>>,
) -> Vec<u8> {
    let sub_ys: Vec<i32> = if dim == dimensions::DIM_NETHER {
        (0..8).collect()
    } else {
        (0..=chunk.top_y.div_euclid(16)).collect()
    };
    let rt_air = air_hash();
    let mut payload = Vec::with_capacity(16 * 1024);
    for &sub_y in &sub_ys {
        let sub = (sub_y + 4) as usize;
        let values = chunk.blocks.get(sub * 4096..(sub + 1) * 4096);
        if values.map(|v| v.iter().all(|&b| b == rt_air))
            .unwrap_or(true) {
            payload.extend_from_slice(&[0x08, 0x00]);
        } else {
            payload.extend_from_slice(&[0x08, 0x01]);
            worldgen::paletted_storage_into(
                &mut payload, values.unwrap());
        }
    }
    let biome_subs = if dim == dimensions::DIM_NETHER { 8 } else { 16 };
    // Dimension biome is constant over y: without overrides every
    // biome subchunk is byte-identical, encode once and repeat.
    let overrides = biome_overrides.filter(|o| !o.is_empty());
    match overrides {
        None => {
            let mut storage = Vec::new();
            worldgen::biome_storage_into(&mut storage, &chunk.biomes);
            for _ in 0..biome_subs {
                payload.extend_from_slice(&storage);
            }
        }
        Some(overrides) => {
            for sub in 0..biome_subs {
                let mut biome_values = [0i32; 4096];
                for lx in 0..16i32 {
                    for lz in 0..16i32 {
                        let biome = chunk.biomes[(lx * 16 + lz) as usize];
                        let base_idx = ((lx << 8) | (lz << 4)) as usize;
                        biome_values[base_idx..base_idx + 16].fill(biome);
                        for ly in 0..16i32 {
                            if let Some(&ov) = overrides.get(&(
                                chunk.cx * 16 + lx,
                                sub * 16 + ly,
                                chunk.cz * 16 + lz,
                            )) {
                                biome_values[base_idx + ly as usize] = ov;
                            }
                        }
                    }
                }
                worldgen::paletted_storage_into(
                    &mut payload, &biome_values);
            }
        }
    }
    payload.push(0x00); // border blocks count
    let mut w = Writer::with_capacity(payload.len() + 16);
    w.packet(PK_LEVEL_CHUNK);
    w.varint(chunk.cx as i64);
    w.varint(chunk.cz as i64);
    w.varint(dim as i64);
    w.varuint(sub_ys.len() as u64);
    w.bool(false);
    w.varuint(payload.len() as u64);
    w.bytes(&payload);
    w.finish()
}

// ---------------------------------------------------------------------------
// Shared state + task plumbing
// ---------------------------------------------------------------------------

enum GameMsg {
    NewSession {
        addr: SocketAddr,
        outbound: flume::Sender<Outbound>,
    },
    Packet {
        addr: SocketAddr,
        packet: Vec<u8>,
    },
    Disconnected {
        addr: SocketAddr,
    },
    /// Console `reload`: re-read server.properties, reply with summary.
    ReloadConfig {
        reply: flume::Sender<String>,
    },
    /// Console `plugins ...`: run on the tick thread, reply summary.
    PluginsCommand {
        args: Vec<String>,
        reply: flume::Sender<String>,
    },
}

struct SessionHandle {
    inbound: flume::Sender<Vec<u8>>,
    peer: PeerSocket,
    /// Millis (monotonic_now*1000) of the last datagram from this addr.
    last_seen_ms: Arc<AtomicU64>,
}

struct Shared {
    /// Live configuration; /reload swaps it atomically.
    config: RwLock<Config>,
    raknet: RakNetServer,
    sessions: DashMap<SocketAddr, SessionHandle>,
    /// Connected per-peer sockets (also used for ping/OCR replies
    /// before a session exists); a receiver task per socket forwards
    /// datagrams back into the demux loop.
    peers: DashMap<SocketAddr, PeerSocket>,
    online: AtomicU32,
    stopping: AtomicBool,
    game_tx: flume::Sender<GameMsg>,
}

pub struct ServerHandle {
    pub local_addr: SocketAddr,
    shared: Arc<Shared>,
}

impl ServerHandle {
    pub fn shutdown(&self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
    }
    /// Current live configuration (post any /reload).
    pub fn config(&self) -> Config {
        self.shared.config.read().unwrap().clone()
    }
    /// Re-read server.properties on the tick thread; returns summary.
    pub fn reload_config(&self) -> String {
        let (reply_tx, reply_rx) = flume::bounded::<String>(1);
        if self.shared.game_tx
            .send(GameMsg::ReloadConfig { reply: reply_tx }).is_err() {
            return "reload failed: server is stopping".into();
        }
        reply_rx.recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| "reload timed out".into())
    }
    /// Console /plugins management on the tick thread.
    pub fn plugins_command(&self, args: Vec<String>) -> String {
        let (reply_tx, reply_rx) = flume::bounded::<String>(1);
        if self.shared.game_tx
            .send(GameMsg::PluginsCommand { args, reply: reply_tx }).is_err() {
            return "plugins command failed: server is stopping".into();
        }
        reply_rx.recv_timeout(Duration::from_secs(15))
            .unwrap_or_else(|_| "plugins command timed out".into())
    }
    pub fn online(&self) -> u32 {
        self.shared.online.load(Ordering::Relaxed)
    }
}

/// Start the server on background threads (tokio runtime + tick
/// thread) and return once the UDP socket is bound.
pub fn start_server(config: Config) -> std::io::Result<ServerHandle> {
    let _ = registry();
    // Data-directory layout: plugins/, datapacks/, resource_packs/,
    // behavior_packs/, worlds/, config/, logs/, players/,
    // crash-reports/ (+ README each) and server.properties.
    match config::ensure_layout(&config) {
        Ok(report) => {
            if !report.created_folders.is_empty() {
                log_line(format!(
                    "[layout] created folders: {}",
                    report.created_folders.join(", ")));
            }
            if report.properties_created {
                log_line(format!(
                    "[layout] wrote default {} ({} properties)",
                    config.properties_path().display(),
                    config::PROPERTIES.len()));
            }
            for (folder, count) in &report.scanned {
                log_line(format!("[layout] {}/: {} entr{}",
                    folder, count, if *count == 1 { "y" } else { "ies" }));
            }
        }
        Err(e) => log_line(format!(
            "[!] cannot create data layout in {}: {}",
            config.data_dir.display(), e)),
    }
    crate::console::set_log_level(&config.log_level);
    set_log_file(if config.log_to_file {
        Some(config.data_dir.join("logs").join("latest.log"))
    } else {
        None
    });
    set_crash_reports(if config.crash_reports_enabled {
        Some(config.data_dir.join("crash-reports"))
    } else {
        None
    });
    if config.online_mode {
        log_line("[!] online-mode=true but Xbox authentication is not                   implemented yet; logins remain offline");
    }
    // Rayon global pool (misc parallel work) + dedicated pools for
    // chunk generation and entity ticking, sized per subsystem.
    let threads = config.worker_threads();
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("velors-rayon-{}", i))
        .build_global();
    let make_pool = |name: &'static str, n: usize| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(n.max(1))
            .thread_name(move |i| format!("{}-{}", name, i))
            .build()
            .ok()
            .map(Arc::new)
    };
    let chunk_pool = make_pool("velors-chunk", config.chunk_thread_count());
    let entity_pool = make_pool("velors-entity", config.entity_thread_count());
    log_line(format!(
        "[threads] worker={} network={} chunk-gen={} entity={}",
        threads, config.network_thread_count(),
        config.chunk_thread_count(), config.entity_thread_count()));

    let guid = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0x504f_434b_4554))
        ^ (std::process::id() as i64) << 17;
    // Unbounded queues: bounded try_send queues silently discarded
    // game packets under load on the phone (join burst), which the
    // client reports as a broken packet. Never drop.
    let (game_tx, game_rx) = flume::unbounded::<GameMsg>();
    let bind_ip = config.server_ip.clone();
    let bind_port = config.port;
    let world = Arc::new(World::from_config(&config, chunk_pool));
    let shared = Arc::new(Shared {
        raknet: RakNetServer::from_config(&config, guid),
        config: RwLock::new(config),
        sessions: DashMap::new(),
        peers: DashMap::new(),
        online: AtomicU32::new(0),
        stopping: AtomicBool::new(false),
        game_tx: game_tx.clone(),
    });

    // Bind synchronously so callers learn the real port (0 = ephemeral).
    let std_sock = bind_main_socket(&bind_ip, bind_port)?;
    let local_addr = std_sock.local_addr()?;

    // Dedicated tick thread (game logic at tick-rate TPS).
    {
        let shared = shared.clone();
        let world = world.clone();
        std::thread::Builder::new()
            .name("velors-tick".into())
            .spawn(move || {
                let mut game = Game::new(shared.clone(), world, entity_pool);
                game.run(game_rx);
            })
            .expect("spawn tick thread");
    }

    // Tokio runtime: UDP demux task + per-session tasks.
    {
        let shared = shared.clone();
        std::thread::Builder::new()
            .name("velors-net".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(
                        shared.config.read().unwrap()
                            .network_thread_count())
                    .thread_name("velors-tokio")
                    .enable_all()
                    .build()
                    .expect("tokio runtime");
                rt.block_on(async move {
                    let sock = tokio::net::UdpSocket::from_std(std_sock)
                        .expect("tokio udp socket");
                    socket_task(Arc::new(sock), shared, game_tx).await;
                });
            })
            .expect("spawn net thread");
    }

    Ok(ServerHandle { local_addr, shared })
}

/// Blocking entry point for the binary / JNI thread.
pub fn run_server(config: Config) -> std::io::Result<()> {
    let handle = start_server(config)?;
    log_line(format!(
        "velors Bedrock server (protocol {}, Minecraft {})",
        PROTOCOL_VERSION, MINECRAFT_VERSION
    ));
    let reg = registry();
    log_line(format!(
        "Registry: {} blocks, {} block states, {} items, {} creative entries",
        reg.blocks.len(),
        reg.state_count,
        reg.items.len(),
        creative_items().len()
    ));
    log_line(format!(
        "Listening on UDP {} — offline mode, seed {}",
        handle.local_addr, handle.config().world_seed
    ));
    log_line("Add this server in Minecraft Bedrock: Play -> Servers -> Add Server");
    while !handle.shared.stopping.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}


/// Per-peer UDP socket. On Unix each session gets its own socket
/// bound to the server port with SO_REUSEPORT and `connect`ed to the
/// client: the kernel then demuxes that client's datagrams straight
/// to the session task, and replies use plain `send` (some sandboxes
/// block `sendto` outright, and connected sockets also get ICMP
/// error reporting). Elsewhere we fall back to the shared socket.
#[derive(Clone)]
enum PeerSocket {
    Connected(Arc<tokio::net::UdpSocket>),
    Shared(Arc<tokio::net::UdpSocket>, SocketAddr),
}

impl PeerSocket {
    async fn send(&self, data: &[u8]) {
        match self {
            PeerSocket::Connected(sock) => {
                let _ = sock.send(data).await;
            }
            PeerSocket::Shared(sock, addr) => {
                let _ = sock.send_to(data, addr).await;
            }
        }
    }

}

fn make_peer_socket(
    main: &Arc<tokio::net::UdpSocket>,
    peer: SocketAddr,
) -> PeerSocket {
    #[cfg(unix)]
    {
        if let Ok(local) = main.local_addr() {
            if local.is_ipv4() == peer.is_ipv4() {
                let made = (|| -> std::io::Result<tokio::net::UdpSocket> {
                    let sock = socket2::Socket::new(
                        socket2::Domain::for_address(local),
                        socket2::Type::DGRAM,
                        None,
                    )?;
                    sock.set_reuse_address(true)?;
                    sock.set_reuse_port(true)?;
                    let _ = sock.set_recv_buffer_size(4 * 1024 * 1024);
                    let _ = sock.set_send_buffer_size(4 * 1024 * 1024);
                    sock.set_nonblocking(true)?;
                    sock.bind(&local.into())?;
                    sock.connect(&peer.into())?;
                    tokio::net::UdpSocket::from_std(sock.into())
                })();
                if let Ok(sock) = made {
                    return PeerSocket::Connected(Arc::new(sock));
                }
            }
        }
    }
    PeerSocket::Shared(main.clone(), peer)
}


/// Cached per-peer socket + receiver task forwarding its datagrams
/// to the demux loop. Receiver exits after 60s idle with no session.
fn get_or_create_peer(
    main: &Arc<tokio::net::UdpSocket>,
    shared: &Arc<Shared>,
    peer_tx: &flume::Sender<(SocketAddr, Vec<u8>)>,
    addr: SocketAddr,
) -> PeerSocket {
    if let Some(peer) = shared.peers.get(&addr) {
        return peer.clone();
    }
    let peer = make_peer_socket(main, addr);
    shared.peers.insert(addr, peer.clone());
    if let PeerSocket::Connected(sock) = &peer {
        let sock = sock.clone();
        let shared = shared.clone();
        let peer_tx = peer_tx.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 65535];
            loop {
                match tokio::time::timeout(Duration::from_secs(60), sock.recv(&mut buf)).await {
                    Ok(Ok(n)) => {
                        if peer_tx.send_async((addr, buf[..n].to_vec())).await.is_err() {
                            return;
                        }
                    }
                    Ok(Err(_)) => return,
                    Err(_) => {
                        if !shared.sessions.contains_key(&addr) {
                            shared.peers.remove(&addr);
                            return;
                        }
                    }
                }
            }
        });
    }
    peer
}

/// Bind the main UDP socket (SO_REUSEPORT on Unix so per-peer
/// connected sockets can share the port).
fn bind_main_socket(ip: &str, port: u16) -> std::io::Result<std::net::UdpSocket> {
    #[cfg(unix)]
    {
        let sock = socket2::Socket::new(
            socket2::Domain::IPV4,
            socket2::Type::DGRAM,
            None,
        )?;
        sock.set_reuse_address(true)?;
        sock.set_reuse_port(true)?;
        // Large buffers: the join burst is ~500 datagrams; default
        // Android UDP buffers drop datagrams while the client (same
        // phone) is busy loading. Python's slow generation paced
        // this naturally; Rust must not burst into a tiny buffer.
        let _ = sock.set_recv_buffer_size(4 * 1024 * 1024);
        let _ = sock.set_send_buffer_size(4 * 1024 * 1024);
        sock.set_nonblocking(true)?;
        let ip_addr: std::net::Ipv4Addr = if ip.trim().is_empty() {
            std::net::Ipv4Addr::UNSPECIFIED
        } else {
            ip.trim().parse().map_err(|_| std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("server-ip '{}' is not an IPv4 address", ip)))?
        };
        let addr: SocketAddr = (ip_addr, port).into();
        sock.bind(&addr.into())?;
        return Ok(sock.into());
    }
    #[allow(unreachable_code)]
    {
        let host = if ip.trim().is_empty() { "0.0.0.0" } else { ip.trim() };
        let sock = std::net::UdpSocket::bind((host, port))?;
        sock.set_nonblocking(true)?;
        Ok(sock)
    }
}

/// UDP receive loop: demux by address. Connected datagrams go to the
/// session's bounded queue; everything else is offline RakNet.
async fn socket_task(
    sock: Arc<tokio::net::UdpSocket>,
    shared: Arc<Shared>,
    game_tx: flume::Sender<GameMsg>,
) {
    let (peer_tx, peer_rx) = flume::unbounded::<(SocketAddr, Vec<u8>)>();
    let mut buf = vec![0u8; 65535];
    loop {
        if shared.stopping.load(Ordering::SeqCst) {
            return;
        }
        let (data_owned, addr) = tokio::select! {
            r = sock.recv_from(&mut buf) => match r {
                Ok((len, addr)) => (buf[..len].to_vec(), addr),
                Err(_) => continue,
            },
            r = peer_rx.recv_async() => match r {
                Ok(v) => (v.1, v.0),
                Err(_) => return,
            },
        };
        if data_owned.is_empty() {
            continue;
        }
        let data = &data_owned[..];
        if crate::raknet::is_connected_datagram(data) {
            if let Some(handle) = shared.sessions.get(&addr) {
                handle
                    .last_seen_ms
                    .store((monotonic_now() * 1000.0) as u64, Ordering::Relaxed);
                // Bounded per-session queue; drop under flood.
                let _ = handle.inbound.try_send(data.to_vec());
                continue;
            }
        }
        // Offline handshake (ping / OCR1 / OCR2).
        let motd = shared.raknet.motd_string(
            &shared.config.read().unwrap(),
            shared.online.load(Ordering::Relaxed));
        if let Some(outcome) = shared.raknet.handle_offline_outcome(data, addr, &motd) {
            let peer = if let Some(new) = outcome.new_connection {
                if let Some(handle) = shared.sessions.get(&addr) {
                    handle.peer.clone()
                } else {
                    spawn_session(&sock, &shared, &game_tx, &peer_tx, new.addr, new.mtu, new.client_guid)
                }
            } else if let Some(handle) = shared.sessions.get(&addr) {
                handle.peer.clone()
            } else {
                // Ping / OCR1 from a stranger: cached connected
                // socket (reused when the session spawns).
                get_or_create_peer(&sock, &shared, &peer_tx, addr)
            };
            peer.send(&outcome.response).await;
        }
    }
}

fn spawn_session(
    sock: &Arc<tokio::net::UdpSocket>,
    shared: &Arc<Shared>,
    game_tx: &flume::Sender<GameMsg>,
    peer_tx: &flume::Sender<(SocketAddr, Vec<u8>)>,
    addr: SocketAddr,
    mtu: u16,
    client_guid: i64,
) -> PeerSocket {
    let (inbound_tx, inbound_rx) = flume::unbounded::<Vec<u8>>();
    let (outbound_tx, outbound_rx) = flume::unbounded::<Outbound>();
    let last_seen_ms = Arc::new(AtomicU64::new((monotonic_now() * 1000.0) as u64));
    let peer = get_or_create_peer(sock, shared, peer_tx, addr);
    shared.sessions.insert(
        addr,
        SessionHandle {
            inbound: inbound_tx,
            peer: peer.clone(),
            last_seen_ms: last_seen_ms.clone(),
        },
    );
    // Register with the tick thread before the session task can
    // forward any game packet (ordering guarantee).
    let _ = game_tx.send(GameMsg::NewSession {
        addr,
        outbound: outbound_tx,
    });
    let shared = shared.clone();
    let game_tx = game_tx.clone();
    let task_peer = peer.clone();
    tokio::spawn(async move {
        session_task(
            task_peer,
            shared,
            game_tx,
            addr,
            mtu,
            client_guid,
            inbound_rx,
            outbound_rx,
            last_seen_ms,
        )
        .await;
    });
    peer
}

/// One RakNet connection: owns the `Connection`, forwards decoded
/// game packets to the tick thread, encapsulates outbound batches.
#[allow(clippy::too_many_arguments)]
async fn session_task(
    peer: PeerSocket,
    shared: Arc<Shared>,
    game_tx: flume::Sender<GameMsg>,
    addr: SocketAddr,
    mtu: u16,
    client_guid: i64,
    inbound_rx: flume::Receiver<Vec<u8>>,
    outbound_rx: flume::Receiver<Outbound>,
    last_seen_ms: Arc<AtomicU64>,
) {
    enum Event {
        Datagram(Vec<u8>),
        Outbound(Outbound),
        Tick,
        Closed,
    }
    let mut conn = Connection::new(addr, mtu, client_guid);
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut close_after_flush = false;
    // Send pacing: cap bursts at 48 datagrams, then yield 4ms so the
    // client (same phone, busy loading chunks) can drain its UDP
    // buffer. Unpaced, the ~500-datagram join burst overflowed the
    // client receive buffer and split packets never reassembled.
    let mut burst: u32 = 0;
    macro_rules! send_paced {
        ($datagrams:expr) => {
            for d in $datagrams {
                peer.send(&d).await;
                burst += 1;
                if burst >= 48 {
                    burst = 0;
                    tokio::time::sleep(Duration::from_millis(4)).await;
                }
            }
        };
    }
    loop {
        let event = tokio::select! {
            datagram = inbound_rx.recv_async() => match datagram {
                Ok(data) => Event::Datagram(data),
                Err(_) => Event::Closed,
            },
            outbound = outbound_rx.recv_async() => match outbound {
                Ok(o) => Event::Outbound(o),
                Err(_) => Event::Closed,
            },
            _ = tick.tick() => Event::Tick,
        };
        match event {
            Event::Closed => return,
            Event::Datagram(data) => {
                last_seen_ms.store((monotonic_now() * 1000.0) as u64, Ordering::Relaxed);
                let now = monotonic_now();
                let packets = conn.handle_datagram(&data, now);
                send_paced!(conn.take_outgoing());
                for pkt in packets {
                    let _ = game_tx.try_send(GameMsg::Packet { addr, packet: pkt });
                }
                for ev in conn.drain_events() {
                    if ev == ConnectionEvent::Disconnected {
                        let _ = game_tx.try_send(GameMsg::Disconnected { addr });
                        shared.sessions.remove(&addr);
                        return;
                    }
                }
            }
            Event::Outbound(Outbound::Batch(packets)) => {
                let now = monotonic_now();
                send_paced!(conn.encapsulate_batch_at(&packets, now));
            }
            Event::Outbound(Outbound::SetCompression(on)) => conn.set_compression(on),
            Event::Outbound(Outbound::Close) => close_after_flush = true,
            Event::Tick => {
                if shared.stopping.load(Ordering::SeqCst) {
                    shared.sessions.remove(&addr);
                    return;
                }
                let now = monotonic_now();
                send_paced!(conn.tick(now));
            }
        }
        if close_after_flush && outbound_rx.is_empty() {
            shared.sessions.remove(&addr);
            return;
        }
    }
}

// ---------------------------------------------------------------------------
// Game state (tick thread)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct DimState {
    mobs: Vec<Mob>,
    items: Vec<ItemEntity>,
    projectiles: Vec<Projectile>,
    xp_orbs: Vec<XpOrb>,
}

struct Game {
    shared: Arc<Shared>,
    world: Arc<World>,
    players: HashMap<SocketAddr, Player>,
    dims: [DimState; 3],
    next_runtime: i64,
    time_of_day: i64,
    total_ticks: u64,
    weather: String,
    difficulty: i32,
    gamerules: Vec<(String, GameRuleValue)>,
    world_spawn: Vec3,
    // command state (Python _init_command_state)
    bans: HashMap<String, String>,
    ip_bans: HashMap<String, String>,
    whitelist_enabled: bool,
    whitelist: HashSet<String>,
    ops: HashSet<String>,
    default_gamemode: i32,
    idle_timeout_minutes: i64,
    worldborder: WorldBorder,
    objectives: Vec<Objective>,
    scores: Vec<(String, String, i32)>,
    score_display: Vec<(String, String)>,
    scoreboard_ids: HashMap<(String, String), i64>,
    next_scoreboard_id: i64,
    teams: Vec<Team>,
    bossbars: Vec<Bossbar>,
    forceload_chunks: HashSet<(i32, i32)>,
    scheduled: Vec<(u64, String)>,
    storage_data: Vec<(String, Vec<(String, String)>)>,
    tick_rate: f64,
    tick_frozen: bool,
    tick_step_remaining: i64,
    tick_sprint_remaining: i64,
    save_enabled: bool,
    tick_durations: Vec<f64>,
    tick_timestamps: Vec<f64>,
    command_count: u64,
    rng: entities::Rng,
    started: Instant,
    last_mob_move: HashMap<i64, (u64, [f64; 3])>,
    /// Dedicated entity-tick pool (entity-threads).
    entity_pool: Option<Arc<rayon::ThreadPool>>,
    last_autosave: Instant,
    last_weather_change: u64,
    /// Plugin API runtime (Phase B); tick-thread owned.
    plugins: PluginManager,
}

/// Gamerules initialised from server.properties gameplay toggles.
fn gamerules_from_config(cfg: &Config) -> Vec<(String, GameRuleValue)> {
    let mut rules = default_gamerules();
    let set = |rules: &mut Vec<(String, GameRuleValue)>,
               name: &str, value: GameRuleValue| {
        if let Some(e) = rules.iter_mut().find(|(n, _)| n == name) {
            e.1 = value;
        }
    };
    use GameRuleValue::{Bool, Int};
    set(&mut rules, "pvp", Bool(cfg.pvp));
    set(&mut rules, "falldamage", Bool(cfg.fall_damage));
    set(&mut rules, "firedamage", Bool(cfg.fire_damage));
    set(&mut rules, "drowningdamage", Bool(cfg.drowning_damage));
    set(&mut rules, "freezedamage", Bool(cfg.freeze_damage));
    set(&mut rules, "naturalregeneration", Bool(cfg.natural_regeneration));
    set(&mut rules, "keepinventory", Bool(cfg.keep_inventory));
    set(&mut rules, "mobgriefing", Bool(cfg.mob_griefing));
    set(&mut rules, "domobloot", Bool(cfg.do_mob_loot));
    set(&mut rules, "dotiledrops", Bool(cfg.do_tile_drops));
    set(&mut rules, "doentitydrops", Bool(cfg.do_entity_drops));
    set(&mut rules, "tntexplodes", Bool(cfg.tnt_explodes));
    set(&mut rules, "respawnblocksexplode",
        Bool(cfg.respawn_blocks_explode));
    set(&mut rules, "showcoordinates", Bool(cfg.show_coordinates));
    set(&mut rules, "showdeathmessages", Bool(cfg.show_death_messages));
    set(&mut rules, "commandblockoutput", Bool(cfg.command_block_output));
    set(&mut rules, "sendcommandfeedback",
        Bool(cfg.send_command_feedback));
    set(&mut rules, "doinsomnia", Bool(cfg.do_insomnia));
    set(&mut rules, "dodaylightcycle", Bool(cfg.do_daylight_cycle));
    set(&mut rules, "doweathercycle", Bool(cfg.do_weather_cycle));
    set(&mut rules, "dofiretick", Bool(cfg.do_fire_tick));
    set(&mut rules, "doimmediaterespawn", Bool(cfg.immediate_respawn));
    set(&mut rules, "domobspawning", Bool(cfg.mob_spawning_enabled));
    set(&mut rules, "randomtickspeed", Int(cfg.random_tick_speed));
    set(&mut rules, "spawnradius", Int(cfg.spawn_radius));
    set(&mut rules, "maxcommandchainlength",
        Int(cfg.max_command_chain_length));
    rules
}

impl Game {
    fn new(shared: Arc<Shared>, world: Arc<World>,
           entity_pool: Option<Arc<rayon::ThreadPool>>) -> Self {
        let world_spawn = world.spawn_point();
        let cfg = shared.config.read().unwrap().clone();
        let mut worldborder = WorldBorder::default();
        if cfg.max_world_size > 0 {
            worldborder.size = cfg.max_world_size as f64;
        }
        Game {
            default_gamemode: cfg.gamemode,
            shared,
            world,
            players: HashMap::new(),
            dims: [DimState::default(), DimState::default(), DimState::default()],
            next_runtime: 1,
            time_of_day: cfg.initial_time_of_day.rem_euclid(24000),
            total_ticks: 0,
            weather: "clear".into(),
            difficulty: cfg.difficulty,
            gamerules: gamerules_from_config(&cfg),
            world_spawn,
            bans: config::read_name_list(
                &cfg.data_dir.join("banned-players.txt"))
                .into_iter().map(|n| (n, "banned".to_string())).collect(),
            ip_bans: HashMap::new(),
            whitelist_enabled: cfg.white_list,
            whitelist: config::read_name_list(
                &cfg.data_dir.join("whitelist.txt")).into_iter().collect(),
            ops: config::read_name_list(
                &cfg.data_dir.join("ops.txt")).into_iter().collect(),
            idle_timeout_minutes: cfg.player_idle_timeout,
            worldborder,
            objectives: Vec::new(),
            scores: Vec::new(),
            score_display: Vec::new(),
            scoreboard_ids: HashMap::new(),
            next_scoreboard_id: 1,
            teams: Vec::new(),
            bossbars: Vec::new(),
            forceload_chunks: HashSet::new(),
            scheduled: Vec::new(),
            storage_data: Vec::new(),
            tick_rate: cfg.tick_rate,
            tick_frozen: false,
            tick_step_remaining: 0,
            tick_sprint_remaining: 0,
            save_enabled: cfg.autosave_enabled,
            tick_durations: Vec::new(),
            tick_timestamps: Vec::new(),
            command_count: 0,
            rng: entities::Rng::new(0x5eed_2026_1214),
            started: Instant::now(),
            last_mob_move: HashMap::new(),
            entity_pool,
            last_autosave: Instant::now(),
            last_weather_change: 0,
            plugins: PluginManager::new(
                cfg.data_dir.clone(), cfg.plugins_enabled),
        }
    }

    /// Snapshot of the live configuration (cheap enough per use;
    /// callers that need several fields bind it once).
    fn config(&self) -> Config {
        self.shared.config.read().unwrap().clone()
    }


    // -- plugin API glue (Phase B) --------------------------------------

    fn plugin_player_json(&self, addr: SocketAddr) -> Json {
        match self.players.get(&addr) {
            Some(p) => player_json(
                p.runtime_id(), p.username(),
                &p.state.uuid.iter().map(|b| format!("{:02x}", b))
                    .collect::<String>(),
                p.state.op, p.state.gamemode, p.dimension,
                p.state.position, p.state.health),
            None => json!({"id": 0, "name": "", "op": false}),
        }
    }

    fn plugin_snapshot(&mut self) {
        let players: Vec<Json> = self.players.values()
            .filter(|p| p.initialized)
            .map(|p| player_json(
                p.runtime_id(), p.username(),
                &p.state.uuid.iter().map(|b| format!("{:02x}", b))
                    .collect::<String>(),
                p.state.op, p.state.gamemode, p.dimension,
                p.state.position, p.state.health))
            .collect();
        let cfg = self.config();
        let server = json!({
            "name": cfg.server_name, "motd": cfg.motd,
            "version": crate::config::SOFTWARE_VERSION,
            "minecraft_version": MINECRAFT_VERSION,
            "protocol": PROTOCOL_VERSION,
            "players_online": players.len(),
            "max_players": cfg.max_players,
            "tick": self.total_ticks,
            "time_of_day": self.time_of_day,
            "weather": self.weather,
        });
        self.plugins.set_snapshot(Json::Array(players), server);
    }

    fn addr_by_name(&self, name: &str) -> Option<SocketAddr> {
        self.players.values()
            .find(|p| p.username().eq_ignore_ascii_case(name))
            .map(|p| p.addr)
    }

    fn addr_by_plugin_ref(&self, v: &Json) -> Option<SocketAddr> {
        if let Some(name) = v.as_str() {
            return self.addr_by_name(name);
        }
        if let Some(id) = v.as_i64() {
            return self.addr_by_runtime(id);
        }
        if let Some(name) = v.get("name").and_then(|n| n.as_str()) {
            return self.addr_by_name(name);
        }
        if let Some(id) = v.get("id").and_then(|n| n.as_i64()) {
            return self.addr_by_runtime(id);
        }
        None
    }

    /// Apply queued world-mutating host actions (see plugins.rs).
    fn apply_plugin_actions(&mut self) {
        for action in self.plugins.drain_actions() {
            let kind = action.get("action")
                .and_then(|a| a.as_str()).unwrap_or("").to_string();
            let msg = action.get("message")
                .and_then(|m| m.as_str()).unwrap_or("").to_string();
            match kind.as_str() {
                "broadcast" => {
                    self.broadcast(text_packet(&msg, None), None, None);
                }
                "player.send_message" => {
                    if let Some(addr) = action.get("player")
                        .and_then(|p| self.addr_by_plugin_ref(p))
                    {
                        if let Some(p) = self.players.get(&addr) {
                            p.send_packet(text_packet(&msg, None));
                        }
                    }
                }
                "player.send_title" => {
                    if let Some(addr) = action.get("player")
                        .and_then(|p| self.addr_by_plugin_ref(p))
                    {
                        let title = action.get("title")
                            .and_then(|t| t.as_str()).unwrap_or("");
                        let subtitle = action.get("subtitle")
                            .and_then(|t| t.as_str()).unwrap_or("");
                        if let Some(p) = self.players.get(&addr) {
                            if !subtitle.is_empty() {
                                p.send_packet(set_title_packet(
                                    3, subtitle, 10, 70, 20));
                            }
                            p.send_packet(set_title_packet(
                                2, title, 10, 70, 20));
                        }
                    }
                }
                "player.kick" => {
                    if let Some(addr) = action.get("player")
                        .and_then(|p| self.addr_by_plugin_ref(p))
                    {
                        let reason = action.get("reason")
                            .and_then(|r| r.as_str())
                            .unwrap_or("Kicked by a plugin");
                        self.disconnect(addr, reason);
                    }
                }
                "player.teleport" => {
                    if let Some(addr) = action.get("player")
                        .and_then(|p| self.addr_by_plugin_ref(p))
                    {
                        let pos = action.get("position")
                            .cloned().unwrap_or_else(|| json!({}));
                        let get = |k: &str| pos.get(k)
                            .and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                        self.teleport(
                            addr, (get("x"), get("y"), get("z")),
                            None, None);
                    }
                }
                "player.give" => {
                    if let Some(addr) = action.get("player")
                        .and_then(|p| self.addr_by_plugin_ref(p))
                    {
                        let item = action.get("item")
                            .and_then(|i| i.as_str()).unwrap_or("");
                        let count = action.get("count")
                            .and_then(|c| c.as_i64()).unwrap_or(1) as i32;
                        if let Some(name) = resolve_item_name(item) {
                            let stack = ItemStack::new(name, count, 0);
                            let leftover = {
                                let player =
                                    self.players.get_mut(&addr).unwrap();
                                player.inv.add_to_inventory(&stack)
                            };
                            if leftover > 0 {
                                let mut rest = stack.clone();
                                rest.count = leftover;
                                self.drop_item(addr, rest, false);
                            }
                            self.sync_inventory(addr);
                        }
                    }
                }
                "player.set_gamemode" => {
                    if let Some(addr) = action.get("player")
                        .and_then(|p| self.addr_by_plugin_ref(p))
                    {
                        let mode = action.get("gamemode")
                            .and_then(|g| g.as_i64()).unwrap_or(0) as i32;
                        self.set_gamemode(addr, mode);
                    }
                }
                "world.set_block" => {
                    let pos = action.get("position")
                        .cloned().unwrap_or_else(|| json!({}));
                    let get = |k: &str| pos.get(k)
                        .and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let dim = action.get("dimension")
                        .and_then(|d| d.as_i64()).unwrap_or(0) as i32;
                    let block = action.get("block")
                        .and_then(|b| b.as_str()).unwrap_or("minecraft:air");
                    let runtime = registry().runtime_id(block, &[]);
                    self.set_block_broadcast(
                        (get("x"), get("y"), get("z")), dim, block, runtime);
                }
                "command.dispatch" => {
                    let line = action.get("command")
                        .and_then(|c| c.as_str()).unwrap_or("")
                        .to_string();
                    if let Some(addr) = action.get("player")
                        .and_then(|p| self.addr_by_plugin_ref(p))
                    {
                        let result = self.execute_command(addr, &line);
                        if let Some(p) = self.players.get(&addr) {
                            for (_, text) in &result.messages {
                                p.send_packet(text_packet(text, None));
                            }
                        }
                    } else {
                        log_line(format!(
                            "[plugins] command.dispatch (console): {}",
                            line));
                    }
                }
                _ => {}
            }
        }
    }

    fn fire_plugin_before(&mut self, event: &str, data: Json) -> Json {
        if !self.plugins.has_listeners(event, "before") {
            let mut data = data;
            if data.get("cancelled").is_none() {
                data["cancelled"] = json!(false);
            }
            return data;
        }
        self.plugin_snapshot();
        let out = self.plugins.fire_before(event, data);
        self.apply_plugin_actions();
        out
    }

    fn fire_plugin_after(&mut self, event: &str, data: Json) {
        if !self.plugins.has_listeners(event, "after") {
            return;
        }
        self.plugin_snapshot();
        self.plugins.fire_after(event, data);
        self.apply_plugin_actions();
    }

    fn resend_available_commands(&mut self) {
        let names: Vec<String> = self.players.values()
            .map(|p| p.username().to_string()).collect();
        let pkt = available_commands_packet(
            &commands::available_commands_def_with(
                &names, self.plugins.command_defs()));
        self.broadcast(pkt, None, None);
    }

    /// /reload: re-read server.properties + name lists, apply live.
    /// Returns a human summary; restart-only changes are named.
    fn reload_config(&mut self) -> String {
        let old = self.config();
        let (fresh, errors, changed) = old.reload();
        for e in &errors {
            log_line(format!("[reload] {}", e));
        }
        // Layout + pack scan with the new toggles.
        if let Ok(report) = config::ensure_layout(&fresh) {
            for (folder, count) in &report.scanned {
                log_line(format!("[reload] {}/: {} entries",
                                 folder, count));
            }
        }
        crate::console::set_log_level(&fresh.log_level);
        set_log_file(if fresh.log_to_file {
            Some(fresh.data_dir.join("logs").join("latest.log"))
        } else {
            None
        });
        set_crash_reports(if fresh.crash_reports_enabled {
            Some(fresh.data_dir.join("crash-reports"))
        } else {
            None
        });
        // World generation toggles + chunk cache flush.
        self.world.apply_config(&fresh);
        // Gameplay state derived from config.
        self.gamerules = gamerules_from_config(&fresh);
        self.difficulty = fresh.difficulty;
        self.default_gamemode = fresh.gamemode;
        self.whitelist_enabled = fresh.white_list;
        self.whitelist = config::read_name_list(
            &fresh.data_dir.join("whitelist.txt")).into_iter().collect();
        self.ops = config::read_name_list(
            &fresh.data_dir.join("ops.txt")).into_iter().collect();
        self.bans = config::read_name_list(
            &fresh.data_dir.join("banned-players.txt"))
            .into_iter().map(|n| (n, "banned".to_string())).collect();
        self.idle_timeout_minutes = fresh.player_idle_timeout;
        self.tick_rate = fresh.tick_rate;
        self.save_enabled = fresh.autosave_enabled;
        if !fresh.weather_enabled {
            self.weather = "clear".into();
        }
        if fresh.max_world_size > 0 {
            self.worldborder.size = fresh.max_world_size as f64;
        }
        *self.shared.config.write().unwrap() = fresh;
        // Tell clients the new gamerules/difficulty.
        let pkt = game_rules_changed_packet(&self.gamerules);
        self.broadcast(pkt, None, None);
        self.broadcast(
            set_difficulty_packet(self.difficulty as u64), None, None);
        let restart: Vec<&str> = changed.iter().map(|c| c.as_str())
            .filter(|c| config::RESTART_PROPERTIES.contains(c)).collect();
        let mut summary = if changed.is_empty() {
            "Reload complete: server.properties re-read, no changes"
                .to_string()
        } else {
            format!("Reload complete: {} changed ({})",
                    changed.len(), changed.join(", "))
        };
        if !restart.is_empty() {
            summary.push_str(&format!(
                "; needs restart to fully apply: {}",
                restart.join(", ")));
        }
        if !errors.is_empty() {
            summary.push_str(&format!(
                "; {} error(s) - see log", errors.len()));
        }
        log_line(format!("[reload] {}", summary));
        summary
    }

    /// Autosave / save-all snapshot under worlds/<level-name>/.
    fn write_snapshot(&self, reason: &str) {
        let cfg = self.config();
        let dir = cfg.data_dir.join("worlds").join(&cfg.level_name);
        let mobs: usize = self.dims.iter().map(|d| d.mobs.len()).sum();
        let text = format!(
            "# velors world snapshot ({})\nlevel-name={}\n             level-seed={}\nlevel-type={}\ntime-of-day={}\n             total-ticks={}\nweather={}\ndifficulty={}\n             players-online={}\nmobs={}\nblock-edits={}\n             cached-chunks={}\n",
            reason, cfg.level_name, cfg.world_seed, cfg.world_type,
            self.time_of_day, self.total_ticks, self.weather,
            self.difficulty,
            self.players.values().filter(|p| p.spawned).count(),
            mobs, self.world.edit_count(), self.world.cached_chunks());
        match std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(
                dir.join("level-snapshot.txt"), text)) {
            Ok(()) => log_line(format!(
                "[save] snapshot written to {}",
                dir.join("level-snapshot.txt").display())),
            Err(e) => log_line(format!("[!] snapshot failed: {}", e)),
        }
    }

    fn next_runtime_id(&mut self) -> i64 {
        let id = self.next_runtime;
        self.next_runtime += 1;
        id
    }

    fn gamerule_bool(&self, name: &str, default: bool) -> bool {
        self.gamerules
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| match v {
                GameRuleValue::Bool(b) => *b,
                GameRuleValue::Int(i) => *i != 0,
            })
            .unwrap_or(default)
    }

    fn world_state(&self) -> WorldState {
        WorldState {
            seed: self.config().world_seed,
            flat: self.config().world_type != "vanilla",
            gamemode: self.default_gamemode,
            difficulty: self.difficulty,
            spawn: self.world_spawn,
            time_of_day: self.time_of_day,
            weather: self.weather.clone(),
            hardcore: self.config().hardcore,
            gamerules: self.gamerules.clone(),
            world_name: self.config().server_name.clone(),
            software_version: "velors".into(),
        }
    }

    fn run(&mut self, game_rx: flume::Receiver<GameMsg>) {
        self.plugin_snapshot();
        self.plugins.load_all();
        self.apply_plugin_actions();
        let mut next_tick = Instant::now();
        loop {
            if self.shared.stopping.load(Ordering::SeqCst) {
                for player in self.players.values() {
                    player.send_packet(disconnect_packet("Server closed"));
                    let _ = player.outbound.try_send(Outbound::Close);
                }
                return;
            }
            // Drain inbound game messages (bounded per iteration).
            let mut processed = 0;
            while processed < 8192 {
                match game_rx.try_recv() {
                    Ok(msg) => {
                        self.handle_msg(msg);
                        processed += 1;
                    }
                    Err(_) => break,
                }
            }
            let now = Instant::now();
            let interval = if self.tick_sprint_remaining > 0 {
                Duration::ZERO
            } else {
                Duration::from_secs_f64(0.05 * 20.0 / self.tick_rate.max(1.0))
            };
            if now >= next_tick {
                next_tick = now + interval;
                if self.tick_frozen
                    && self.tick_step_remaining <= 0
                    && self.tick_sprint_remaining <= 0
                {
                    // /tick freeze: world does not tick
                } else {
                    if self.tick_step_remaining > 0 {
                        self.tick_step_remaining -= 1;
                    }
                    if self.tick_sprint_remaining > 0 {
                        self.tick_sprint_remaining -= 1;
                    }
                    self.tick_world();
                }
                self.tick_sessions();
            } else {
                // Sleep until the next tick or the next message.
                let wait = (next_tick - now).min(Duration::from_millis(5));
                match game_rx.recv_timeout(wait) {
                    Ok(msg) => self.handle_msg(msg),
                    Err(_) => {}
                }
            }
        }
    }

    fn handle_msg(&mut self, msg: GameMsg) {
        match msg {
            GameMsg::NewSession { addr, outbound } => {
                if self.players.contains_key(&addr) {
                    return;
                }
                let runtime = self.next_runtime_id();
                let player = Player::new(
                    addr,
                    runtime,
                    self.world_spawn,
                    self.default_gamemode,
                    self.config().op_all_players,
                    self.config().view_distance,
                    outbound,
                );
                self.players.insert(addr, player);
            }
            GameMsg::Packet { addr, packet } => {
                if self.players.contains_key(&addr) {
                    self.handle_game_packet(addr, &packet);
                }
            }
            GameMsg::Disconnected { addr } => {
                self.drop_session(addr, "client disconnected");
            }
            GameMsg::ReloadConfig { reply } => {
                let summary = self.reload_config();
                let _ = reply.try_send(summary);
            }
            GameMsg::PluginsCommand { args, reply } => {
                self.plugin_snapshot();
                let arg_refs: Vec<&str> =
                    args.iter().map(|a| a.as_str()).collect();
                let out = self.plugins.plugins_command(&arg_refs);
                self.apply_plugin_actions();
                self.resend_available_commands();
                let _ = reply.try_send(out);
            }
        }
    }

    /// Python `drop_session`: remove + tell same-dimension players.
    fn drop_session(&mut self, addr: SocketAddr, reason: &str) {
        // Plugin event: player.quit (after, observe-only).
        if self.players.get(&addr).map(|p| p.initialized).unwrap_or(false) {
            let data = json!({
                "player": self.plugin_player_json(addr),
                "reason": reason,
            });
            self.fire_plugin_after("player.quit", data);
        }
        if let Some(player) = self.players.remove(&addr) {
            let cfg = self.config();
            if cfg.player_data_saving && player.initialized {
                let safe: String = player.username().chars()
                    .map(|c| if c.is_alphanumeric() || c == '_'
                        { c } else { '_' })
                    .collect();
                let path = cfg.data_dir.join("players")
                    .join(format!("{}.txt", safe));
                let pos = player.state.position;
                let text = format!(
                    "username={}\nuuid={}\ngamemode={}\nhealth={}\n                     hunger={}\ndimension={}\nposition={:.2},{:.2},{:.2}\n",
                    player.username(),
                    player.state.uuid.iter()
                        .map(|b| format!("{:02x}", b)).collect::<String>(),
                    player.state.gamemode, player.state.health,
                    player.state.hunger, player.dimension,
                    pos.0, pos.1, pos.2);
                let _ = std::fs::write(&path, text);
            }
            self.shared.sessions.remove(&addr);
            if player.initialized {
                let packets = vec![
                    remove_actor_packet(player.runtime_id()),
                    player_list_remove_packet(&player.state.uuid),
                ];
                for other in self.players.values() {
                    if other.initialized && other.dimension == player.dimension {
                        other.send_batch(packets.clone());
                    }
                }
            }
            log_line(format!(
                "[-] {} {} left ({})",
                player.username(),
                addr,
                reason
            ));
        }
        self.update_online();
    }

    fn update_online(&self) {
        let online = self.players.values().filter(|p| p.spawned).count() as u32;
        self.shared.online.store(online, Ordering::Relaxed);
    }

    fn disconnect(&mut self, addr: SocketAddr, message: &str) {
        if let Some(player) = self.players.get(&addr) {
            player.send_packet(disconnect_packet(message));
            let _ = player.outbound.try_send(Outbound::Close);
        }
        self.drop_session(addr, message);
    }

    /// Send to spawned sessions; `dimension` restricts to that
    /// dimension (chat/global pass None). Python `broadcast`.
    fn broadcast(&self, packet: Vec<u8>, exclude: Option<SocketAddr>, dimension: Option<i32>) {
        for player in self.players.values() {
            if Some(player.addr) == exclude || !player.spawned {
                continue;
            }
            if let Some(dim) = dimension {
                if player.dimension != dim {
                    continue;
                }
            }
            player.send_packet(packet.clone());
        }
    }

    fn broadcast_batch(&self, packets: Vec<Vec<u8>>, exclude: Option<SocketAddr>, dimension: Option<i32>) {
        for player in self.players.values() {
            if Some(player.addr) == exclude || !player.spawned {
                continue;
            }
            if let Some(dim) = dimension {
                if player.dimension != dim {
                    continue;
                }
            }
            player.send_batch(packets.clone());
        }
    }

    fn broadcast_movement(&mut self, addr: SocketAddr, force: bool) {
        let (packet, dim) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            let pos = player.state.position;
            let rot = (player.state.yaw, player.state.pitch);
            if !force {
                if let (Some(last_pos), Some(last_rot)) =
                    (player.last_broadcast_pos, player.last_broadcast_rot)
                {
                    let delta = dist3(pos, last_pos);
                    let angle =
                        (rot.0 - last_rot.0).abs() + (rot.1 - last_rot.1).abs();
                    if delta * delta <= 0.0001 && angle <= 1.0 {
                        return;
                    }
                }
            }
            player.last_broadcast_pos = Some(pos);
            player.last_broadcast_rot = Some(rot);
            player.sync_state();
            (move_actor_absolute_packet(&player.state), player.dimension)
        };
        self.broadcast(packet, Some(addr), Some(dim));
    }

    // -- game packet dispatch (Python handle_game_packet) -------------------

    fn handle_game_packet(&mut self, addr: SocketAddr, pkt: &[u8]) {
        if pkt.len() > self.config().max_packet_size {
            log_line(format!(
                "[!] dropping oversized packet ({} bytes) from {}",
                pkt.len(), addr));
            return;
        }
        let mut reader = Reader::new(pkt);
        let Some(pid) = reader.varuint() else { return };
        let pid = pid & 0x3FF;
        let payload = &pkt[reader.pos..];
        match pid {
            PK_REQUEST_NETWORK_SETTINGS => {
                let Ok(proto) = parse_request_network_settings(payload) else {
                    return;
                };
                if proto != PROTOCOL_VERSION {
                    let status = if proto < PROTOCOL_VERSION { 1 } else { 2 };
                    if let Some(player) = self.players.get(&addr) {
                        player.send_packet(play_status_packet(status));
                    }
                    self.disconnect(
                        addr,
                        &format!(
                            "Protocol mismatch: client {}, server {} (Minecraft {})",
                            proto, PROTOCOL_VERSION, MINECRAFT_VERSION
                        ),
                    );
                    return;
                }
                if let Some(player) = self.players.get(&addr) {
                    let cfg = self.config();
                    player.send_packet(network_settings_packet_with(
                        cfg.compression_threshold));
                    let _ = player.outbound.try_send(
                        Outbound::SetCompression(cfg.compression_enabled));
                }
            }
            PK_LOGIN => self.handle_login(addr, payload),
            PK_RESOURCE_PACK_CLIENT_RESPONSE => {
                let Some(&status) = payload.first() else { return };
                match status {
                    3 => {
                        // HAVE_ALL_PACKS
                        if let Some(player) = self.players.get(&addr) {
                            player.send_packet(resource_pack_stack_packet());
                        }
                    }
                    4 => self.send_pre_spawn(addr), // COMPLETED
                    _ => {}
                }
            }
            PK_REQUEST_CHUNK_RADIUS => {
                let Ok(radius) = parse_request_chunk_radius(payload) else {
                    return;
                };
                let requested = radius;
                let radius = radius.clamp(2, self.config().view_distance as i64);
                log_line(format!("[join] chunk radius {} -> {}", requested, radius));
                if let Some(player) = self.players.get(&addr) {
                    player.send_packet(chunk_radius_updated_packet(radius));
                }
                self.send_chunks(addr, radius as i32);
            }
            PK_SET_LOCAL_PLAYER_AS_INITIALIZED => self.handle_initialized(addr),
            PK_TEXT => self.handle_chat(addr, payload),
            PK_MOVE_PLAYER => self.handle_move(addr, payload),
            PK_PLAYER_AUTH_INPUT => self.handle_auth_input(addr, payload),
            PK_REQUEST_ABILITY => self.handle_request_ability(addr, payload),
            PK_COMMAND_REQUEST => self.handle_command_request(addr, payload),
            PK_ITEM_STACK_REQUEST => self.handle_item_stack_request(addr, payload),
            PK_INVENTORY_TRANSACTION => self.handle_inventory_transaction(addr, payload),
            PK_PLAYER_HOTBAR => {
                if let Ok(hotbar) = parse_player_hotbar(payload) {
                    if hotbar.selected_slot <= 8 {
                        self.set_selected_slot(addr, hotbar.selected_slot as usize);
                    }
                }
            }
            PK_MOB_EQUIPMENT => {
                if let Ok(eq) = parse_mob_equipment(payload) {
                    if eq.hotbar_slot <= 8 {
                        self.set_selected_slot(addr, eq.hotbar_slot as usize);
                    }
                }
            }
            PK_RESPAWN => self.handle_respawn(addr, payload),
            PK_INTERACT => {
                if let Ok(interact) = parse_interact(payload) {
                    let is_self = self
                        .players
                        .get(&addr)
                        .map(|p| interact.target_runtime_id == p.runtime_id() as u64)
                        .unwrap_or(false);
                    if interact.action == 6 && is_self {
                        self.open_main_inventory(addr);
                    }
                }
            }
            PK_BLOCK_PICK_REQUEST => {
                if let Ok(pick) = parse_block_pick_request(payload) {
                    self.handle_block_pick(addr, pick.block_pos);
                }
            }
            PK_CONTAINER_CLOSE => {
                if let Ok(close) = parse_container_close(payload) {
                    self.handle_container_close(addr, close.window_id);
                }
            }
            PK_PLAYER_ACTION => {
                if let Ok(action) = parse_player_action(payload) {
                    if action.action == ACTION_DIMENSION_CHANGE_ACK {
                        if let Some(player) = self.players.get_mut(&addr) {
                            player.dimension_change_pending = false;
                        }
                    } else if matches!(
                        action.action,
                        ACTION_START_BREAK
                            | ACTION_ABORT_BREAK
                            | ACTION_STOP_BREAK
                            | ACTION_CREATIVE_DESTROY_BLOCK
                            | ACTION_CRACK_BLOCK
                            | ACTION_PREDICT_DESTROY_BLOCK
                            | ACTION_CONTINUE_DESTROY_BLOCK
                    ) {
                        self.handle_block_action(
                            addr,
                            action.action,
                            action.block_pos,
                            action.face,
                        );
                    }
                }
            }
            PK_ANIMATE => {} // client arm-swing echo
            PK_SERVERBOUND_LOADING_SCREEN => {} // tracked only in Python
            _ => {}          // unknown/unimplemented: ignore
        }
    }

    fn handle_login(&mut self, addr: SocketAddr, payload: &[u8]) {
        let info = parse_login(payload);
        let uname = info.username.to_lowercase();
        if let Some(reason) = self.bans.get(&uname).cloned() {
            self.disconnect(addr, &format!("You are banned from this server: {}", reason));
            return;
        }
        if let Some(reason) = self.ip_bans.get(&addr.ip().to_string()).cloned() {
            self.disconnect(
                addr,
                &format!("Your IP address is banned from this server: {}", reason),
            );
            return;
        }
        if self.whitelist_enabled
            && !self.whitelist.contains(&uname)
            && !self.ops.contains(&uname)
        {
            self.disconnect(addr, "You are not white-listed on this server");
            return;
        }
        let online = self.players.values()
            .filter(|p| p.initialized || p.spawned).count() as u32;
        if online >= self.config().max_players
            && !self.ops.contains(&uname) {
            self.disconnect(addr, "Server is full");
            return;
        }
        // Plugin event: player.pre_login (cancellable).
        {
            let ev = self.fire_plugin_before("player.pre_login", json!({
                "player": {"name": info.username.clone(),
                           "uuid": info.uuid.iter()
                               .map(|b| format!("{:02x}", b))
                               .collect::<String>()},
                "address": addr.to_string(),
                "kick_message": "Kicked by a plugin",
            }));
            if ev.get("cancelled").and_then(|c| c.as_bool()).unwrap_or(false) {
                let msg = ev.get("kick_message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("Kicked by a plugin").to_string();
                self.disconnect(addr, &msg);
                return;
            }
        }
        let is_op = self.ops.contains(&uname);
        let default_gamemode = self.default_gamemode;
        let force_gamemode = self.config().force_gamemode;
        let Some(player) = self.players.get_mut(&addr) else {
            return;
        };
        player.state.username = info.username;
        player.state.uuid = info.uuid;
        player.state.skin = info.skin;
        player.state.build_platform = info.build_platform;
        if is_op {
            player.state.op = true;
        }
        if !player.gamemode_set || force_gamemode {
            player.state.gamemode = default_gamemode;
            player.inv.gamemode = default_gamemode;
        }
        log_line(format!("[+] {} logging in (offline mode)", player.username()));
        player.send_packet(play_status_packet(0)); // LOGIN_SUCCESS
        player.send_packet(resource_packs_info_packet());
        player.phase = PlayerStateKind::Packs;
    }

    /// Python `send_pre_spawn`: PocketMine PreSpawnPacketHandler order.
    fn send_pre_spawn(&mut self, addr: SocketAddr) {
        let world = self.world_state();
        let names: Vec<String> = self
            .players
            .values()
            .map(|p| p.username().to_string())
            .collect();
        let Some(player) = self.players.get_mut(&addr) else {
            return;
        };
        player.sync_state();
        let state = &player.state;
        let mut packets = vec![
            start_game_packet(state, &world),
            available_actor_identifiers_packet(),
            biome_definition_list_packet(),
            update_attributes_packet(state),
            available_commands_packet(
                &commands::available_commands_def_with(
                    &names, self.plugins.command_defs())),
            update_abilities_packet(state),
            update_adventure_settings_packet(&AdventureSettings::default()),
            set_actor_data_packet(state),
            inventory_content_packet(0, &state.inventory, 0),
            inventory_content_packet(120, &state.armor, 0),
            inventory_content_packet(119, &state.offhand, 0),
        ];
        packets.extend(ui_inventory_packets(state));
        packets.push(mob_equipment_packet(state));
        packets.push(player_hotbar_packet(state));
        packets.push(creative_content_packet());
        packets.push(crafting_data_empty_packet());
        packets.push(player_list_packet(state));
        packets.push(set_time_packet(world.time_of_day));
        packets.push(set_spawn_position_packet(world.spawn));
        player.send_batch(packets);
        player.phase = PlayerStateKind::Spawn;
    }

    fn send_chunks(&mut self, addr: SocketAddr, radius: i32) {
        let first = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            player.chunk_radius = radius;
            !player.chunks_sent
        };
        self.queue_chunks(addr, true);
        if first {
            self.flush_chunk_queue(addr, self.config().join_chunk_budget);
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            player.chunks_sent = true;
            player.spawned = true;
            player.send_packet(play_status_packet(3)); // PLAYER_SPAWN
            log_line(format!(
                "[+] spawning {} at {:?}, streaming chunks",
                player.username(),
                player.state.position
            ));
            self.update_online();
        }
    }

    /// Python `_queue_chunks`: publisher update + nearest-first queue.
    fn queue_chunks(&mut self, addr: SocketAddr, force: bool) {
        let Some(player) = self.players.get_mut(&addr) else {
            return;
        };
        let cx = (player.state.position.0 as i32).div_euclid(16);
        let cz = (player.state.position.2 as i32).div_euclid(16);
        if !force && player.last_chunk_centre == Some((cx, cz)) {
            return;
        }
        player.last_chunk_centre = Some((cx, cz));
        let radius = player.chunk_radius;
        player.send_packet(network_chunk_publisher_update_packet(
            player.state.position,
            radius as i64,
        ));
        let mut coords: Vec<(i32, i32)> = Vec::new();
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz <= radius * radius + radius
                    && !player.sent_chunks.contains(&(cx + dx, cz + dz))
                {
                    coords.push((cx + dx, cz + dz));
                }
            }
        }
        coords.sort_by_key(|c| (c.0 - cx) * (c.0 - cx) + (c.1 - cz) * (c.1 - cz));
        let queued: HashSet<(i32, i32)> = player.chunk_queue.iter().copied().collect();
        for c in coords {
            if !queued.contains(&c) {
                player.chunk_queue.push_back(c);
            }
        }
    }

    /// Generate + send up to `budget` queued chunks (rayon parallel).
    fn flush_chunk_queue(&mut self, addr: SocketAddr, budget: usize) -> usize {
        let (dim, coords) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return 0;
            };
            let mut coords = Vec::new();
            while coords.len() < budget {
                match player.chunk_queue.pop_front() {
                    Some(c) => {
                        if player.sent_chunks.insert(c) {
                            coords.push(c);
                        }
                    }
                    None => break,
                }
            }
            (player.dimension, coords)
        };
        if coords.is_empty() {
            return 0;
        }
        let keys: Vec<(i32, i32, i32)> =
            coords.iter().map(|&(cx, cz)| (dim, cx, cz)).collect();
        let packets = self.world.chunk_packets_parallel(&keys);
        let sent = packets.len();
        if let Some(player) = self.players.get(&addr) {
            player.send_batch(
                packets.iter().map(|p| (**p).clone()).collect(),
            );
        }
        sent
    }

    /// Flush every player's chunk queue together so generation across
    /// players also parallelises (budget per player per tick).
    fn flush_all_chunk_queues(&mut self, budget: usize) {
        let addrs: Vec<SocketAddr> = self.players.keys().copied().collect();
        // Collect work first, generate in one parallel batch.
        let mut work: Vec<(SocketAddr, Vec<(i32, i32, i32)>)> = Vec::new();
        for addr in addrs {
            let Some(player) = self.players.get_mut(&addr) else {
                continue;
            };
            if player.chunk_queue.is_empty() {
                continue;
            }
            let dim = player.dimension;
            let mut keys = Vec::new();
            while keys.len() < budget {
                match player.chunk_queue.pop_front() {
                    Some((cx, cz)) => {
                        if player.sent_chunks.insert((cx, cz)) {
                            keys.push((dim, cx, cz));
                        }
                    }
                    None => break,
                }
            }
            if !keys.is_empty() {
                work.push((addr, keys));
            }
        }
        if work.is_empty() {
            return;
        }
        let all_keys: Vec<(i32, i32, i32)> =
            work.iter().flat_map(|(_, k)| k.iter().copied()).collect();
        let packets = self.world.chunk_packets_parallel(&all_keys);
        let mut offset = 0;
        for (addr, keys) in work {
            let slice = &packets[offset..offset + keys.len()];
            offset += keys.len();
            if let Some(player) = self.players.get(&addr) {
                player.send_batch(slice.iter().map(|p| (**p).clone()).collect());
            }
        }
    }

    fn handle_initialized(&mut self, addr: SocketAddr) {
        let (dim, username, newcomer_packets) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            player.phase = PlayerStateKind::Play;
            player.initialized = true;
            player.sync_state();
            (
                player.dimension,
                player.username().to_string(),
                vec![
                    player_list_packet(&player.state),
                    add_player_packet(&player.state),
                ],
            )
        };
        // Existing players <-> newcomer see each other (same dimension).
        let others: Vec<SocketAddr> = self
            .players
            .values()
            .filter(|p| p.addr != addr && p.initialized && p.dimension == dim)
            .map(|p| p.addr)
            .collect();
        for other_addr in others {
            let other_packets = {
                let other = self.players.get_mut(&other_addr).unwrap();
                other.sync_state();
                vec![
                    player_list_packet(&other.state),
                    add_player_packet(&other.state),
                ]
            };
            if let Some(other) = self.players.get(&other_addr) {
                other.send_batch(newcomer_packets.clone());
            }
            if let Some(player) = self.players.get(&addr) {
                player.send_batch(other_packets);
            }
        }
        // Item entities + mobs in this dimension.
        let item_packets: Vec<Vec<u8>> = self.dims[dim_idx(dim)]
            .items
            .iter()
            .map(|e| add_item_actor_packet(&e.item_actor_state()))
            .collect();
        if !item_packets.is_empty() {
            if let Some(player) = self.players.get(&addr) {
                player.send_batch(item_packets);
            }
        }
        self.sync_mob_visibility(dim);
        let names: Vec<String> = self
            .players
            .values()
            .filter(|p| p.initialized)
            .map(|p| p.username().to_string())
            .collect();
        self.broadcast(update_soft_enum_packet("Player", &names), None, None);
        // Plugin events: player.join before (mutable join_message,
        // cancellable -> kick) + after.
        let join_ev = self.fire_plugin_before("player.join", json!({
            "player": self.plugin_player_json(addr),
            "join_message": format!("§e{} joined the game", username),
        }));
        if join_ev.get("cancelled").and_then(|c| c.as_bool()).unwrap_or(false) {
            self.disconnect(addr, "Kicked by a plugin");
            return;
        }
        let join_message = join_ev.get("join_message")
            .and_then(|m| m.as_str())
            .unwrap_or("").to_string();
        let join = text_packet(&join_message, None);
        if let Some(player) = self.players.get(&addr) {
            player.send_packet(join.clone());
        }
        self.broadcast(join, Some(addr), None);
        log_line(format!("[+] {} spawned", username));
        self.fire_plugin_after("player.join", json!({
            "player": self.plugin_player_json(addr),
            "join_message": join_message,
        }));
    }

    fn set_selected_slot(&mut self, addr: SocketAddr, slot: usize) {
        let (packet, dim) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            player.inv.selected_slot = slot;
            player.sync_state();
            (mob_equipment_packet(&player.state), player.dimension)
        };
        self.broadcast(packet, Some(addr), Some(dim));
    }
}

fn dist3(a: Vec3, b: Vec3) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2) + (a.2 - b.2).powi(2)).sqrt()
}

// ---------------------------------------------------------------------------
// Chat / movement / abilities
// ---------------------------------------------------------------------------

impl Game {
    fn handle_chat(&mut self, addr: SocketAddr, payload: &[u8]) {
        let Ok(msg) = parse_text(payload) else { return };
        let message = msg.message;
        if message.trim().is_empty() {
            return;
        }
        if let Some(player) = self.players.get_mut(&addr) {
            player.last_activity = Instant::now();
        }
        if message.trim().starts_with('/') {
            let result = self.execute_command(addr, message.trim());
            if let Some(player) = self.players.get(&addr) {
                for (ok, text) in &result.messages {
                    let text = if *ok {
                        text.clone()
                    } else {
                        format!("§c{}", text)
                    };
                    player.send_packet(text_packet(&text, None));
                }
            }
            return;
        }
        let username = self
            .players
            .get(&addr)
            .map(|p| p.username().to_string())
            .unwrap_or_default();
        if !self.config().chat_enabled {
            return;
        }
        // Plugin event: player.chat before (mutable message).
        let ev = self.fire_plugin_before("player.chat", json!({
            "player": self.plugin_player_json(addr),
            "message": message,
        }));
        if ev.get("cancelled").and_then(|c| c.as_bool()).unwrap_or(false) {
            return;
        }
        let message = ev.get("message").and_then(|m| m.as_str())
            .unwrap_or("").to_string();
        if message.trim().is_empty() {
            return;
        }
        log_line(format!("[chat] <{}> {}", username, message));
        self.broadcast(text_packet(&message, Some(&username)), None, None);
        self.fire_plugin_after("player.chat", json!({
            "player": self.plugin_player_json(addr),
            "message": message,
        }));
    }

    fn handle_move(&mut self, addr: SocketAddr, payload: &[u8]) {
        let mut r = Reader::new(payload);
        let (Some(_rid), Some(x), Some(y), Some(z), Some(pitch), Some(yaw), Some(head_yaw)) = (
            r.varuint(),
            r.lef32(),
            r.lef32(),
            r.lef32(),
            r.lef32(),
            r.lef32(),
            r.lef32(),
        ) else {
            return;
        };
        if let Some(player) = self.players.get_mut(&addr) {
            player.state.position = (x, y - EYE_HEIGHT, z);
            player.state.pitch = pitch;
            player.state.yaw = yaw;
            player.state.head_yaw = head_yaw;
        }
        self.broadcast_movement(addr, false);
    }

    fn handle_request_ability(&mut self, addr: SocketAddr, payload: &[u8]) {
        let Ok(req) = parse_request_ability(payload) else {
            return;
        };
        if req.ability_id == 9 {
            // ABILITY_FLYING
            let current = self
                .players
                .get(&addr)
                .map(|p| p.state.flying)
                .unwrap_or(false);
            self.set_flying(
                addr,
                if req.value_type == 1 {
                    req.bool_value
                } else {
                    current
                },
            );
        } else if req.ability_id == 17 {
            // no-clip: spectator only, re-assert abilities
            if let Some(player) = self.players.get_mut(&addr) {
                player.sync_state();
                let pkt = update_abilities_packet(&player.state);
                player.send_packet(pkt);
            }
        }
    }

    fn set_flying(&mut self, addr: SocketAddr, flying: bool) {
        let (packets, meta, dim) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            let flying = if matches!(player.state.gamemode, 1 | 3) {
                flying
            } else {
                false
            };
            if player.state.flying == flying {
                return;
            }
            player.state.flying = flying;
            player.fall_distance = 0.0;
            if flying {
                player.state.velocity.1 = 0.0;
            }
            player.sync_state();
            (
                vec![
                    update_abilities_packet(&player.state),
                    set_actor_motion_packet(player.runtime_id(), player.state.velocity),
                ],
                set_actor_data_movement_packet(&player.state),
                player.dimension,
            )
        };
        if let Some(player) = self.players.get(&addr) {
            player.send_batch(packets);
        }
        self.broadcast(meta, Some(addr), Some(dim));
    }

    fn handle_auth_input(&mut self, addr: SocketAddr, payload: &[u8]) {
        let allow_flight = self.config().allow_flight
            || self.players.get(&addr)
                .map(|p| p.state.gamemode != 0).unwrap_or(true);
        let inp = match parse_player_auth_input(payload) {
            Ok(inp) => inp,
            Err(e) => {
                log_line(format!("[!] bad PlayerAuthInput: {}", e));
                return;
            }
        };
        if ![
            inp.position.0,
            inp.position.1,
            inp.position.2,
            inp.yaw,
            inp.pitch,
            inp.head_yaw,
        ]
        .iter()
        .all(|v| v.is_finite())
        {
            return; // PocketMine rejects NaN/INF movement
        }
        let flags = inp.flags;
        let mut changed_meta = false;
        let mut sprint_changed = false;
        {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            player.state.yaw = inp.yaw.rem_euclid(360.0);
            player.state.pitch = inp.pitch.clamp(-90.0, 90.0);
            player.state.head_yaw = inp.head_yaw.rem_euclid(360.0);
            if auth_flag(flags, FLAG_START_SPRINTING) && !player.state.sprinting {
                player.state.sprinting = true;
                changed_meta = true;
                sprint_changed = true;
            } else if auth_flag(flags, FLAG_STOP_SPRINTING) && player.state.sprinting {
                player.state.sprinting = false;
                changed_meta = true;
                sprint_changed = true;
            }
            if auth_flag(flags, FLAG_START_SNEAKING) && !player.state.sneaking {
                player.state.sneaking = true;
                changed_meta = true;
            } else if auth_flag(flags, FLAG_STOP_SNEAKING) && player.state.sneaking {
                player.state.sneaking = false;
                changed_meta = true;
            } else if auth_flag(flags, FLAG_SNEAKING) != player.state.sneaking
                && !auth_flag(flags, FLAG_START_SNEAKING)
                && !auth_flag(flags, FLAG_STOP_SNEAKING)
            {
                player.state.sneaking = auth_flag(flags, FLAG_SNEAKING);
                changed_meta = true;
            }
            if sprint_changed {
                player.sync_state();
                let pkt = update_attributes_packet(&player.state);
                player.send_packet(pkt);
            }
        }
        if auth_flag(flags, FLAG_START_FLYING) {
            self.set_flying(addr, true);
        } else if auth_flag(flags, FLAG_STOP_FLYING) {
            self.set_flying(addr, false);
        }
        if changed_meta {
            let (meta, dim) = {
                let player = self.players.get_mut(&addr).unwrap();
                player.sync_state();
                (
                    set_actor_data_movement_packet(&player.state),
                    player.dimension,
                )
            };
            self.broadcast(meta, Some(addr), Some(dim));
        }

        let client_feet = (
            inp.position.0,
            inp.position.1 - EYE_HEIGHT,
            inp.position.2,
        );
        let world = self.world.clone();
        let mut correction = false;
        {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            let prev_pos = player.state.position;
            let predicted = player.physics_step(&*world, Some(&inp));
            let _ = predicted;
            player.state.last_auth_tick = inp.tick;
            player.last_auth_tick = inp.tick;
            player.last_auth_time = Some(Instant::now());
            // Fall damage from the physics step.
            let fall = player.last_fall_damage;
            player.last_fall_damage = 0;
            let dist_prev = dist3(client_feet, prev_pos);
            let dist_pred = dist3(client_feet, predicted);
            if player.force_move_sync {
                if dist_pred <= 1.0 {
                    player.force_move_sync = false;
                    player.state.position = client_feet;
                } else {
                    player.state.position = predicted;
                }
            } else if dist_prev as f64 > MAX_MOVE_PER_PACKET
                || dist_pred > if allow_flight { 3.0 } else { 1.5 } {
                player.state.position = predicted;
                player.force_move_sync = true;
                correction = true;
                player.sync_state();
                let packets = vec![
                    move_player_packet(&player.state, 1, inp.tick),
                    correct_player_move_prediction_packet(&player.state, inp.tick),
                ];
                player.send_batch(packets);
                log_line(format!(
                    "[!] {} movement corrected (prev {:.1}, predicted {:.1} blocks)",
                    player.username(),
                    dist_prev,
                    dist_pred
                ));
            } else if player.aabb_collides_at(&*world, client_feet) {
                player.state.position = predicted;
            } else {
                player.state.velocity = (
                    (client_feet.0 - prev_pos.0).clamp(-4.0, 4.0),
                    (client_feet.1 - prev_pos.1).clamp(-4.0, 4.0),
                    (client_feet.2 - prev_pos.2).clamp(-4.0, 4.0),
                );
                player.state.position = client_feet;
                player.state.on_ground = player.on_ground_at(&*world, client_feet)
                    && player.state.velocity.1 <= 0.01;
                if player.state.on_ground {
                    player.fall_distance = 0.0;
                }
            }
            if fall > 0 {
                // Applied after releasing the player borrow below.
                player.last_fall_damage = fall;
            }
        }
        let fall = self
            .players
            .get_mut(&addr)
            .map(|p| std::mem::take(&mut p.last_fall_damage))
            .unwrap_or(0);
        if fall > 0 {
            self.damage_player(addr, fall as f64, "fall");
        }
        self.broadcast_movement(addr, correction);
        self.handle_auth_tail(addr, &inp);
    }

    /// Interactions packed into PlayerAuthInput, PocketMine order:
    /// use-item, item stack request, block actions last.
    fn handle_auth_tail(&mut self, addr: SocketAddr, inp: &PlayerAuthInput) {
        if let Some(err) = &inp.tail_error {
            log_line(format!("[!] unparsed PlayerAuthInput tail: {}", err));
        }
        if let Some(interaction) = &inp.item_interaction {
            let data = interaction.data.clone();
            let request_id = interaction.request_id;
            let changed = interaction.changed_slots.clone();
            self.handle_use_item_data(addr, &data);
            if request_id != 0 {
                self.send_legacy_response(addr, request_id, &changed);
            }
        }
        if let Some(request) = &inp.item_stack_request {
            let request = request.clone();
            self.apply_stack_requests(addr, &[request]);
        }
        for action in &inp.block_actions {
            self.handle_block_action(addr, action.action, action.block_pos, action.face);
        }
    }

    // -- inventory ----------------------------------------------------------

    fn sync_inventory(&mut self, addr: SocketAddr) {
        let (packets, equipment, dim) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            let packets = player.inv.sync_packets(player.runtime_id());
            player.sync_state();
            (
                packets,
                mob_equipment_packet(&player.state),
                player.dimension,
            )
        };
        if let Some(player) = self.players.get(&addr) {
            player.send_batch(packets);
        }
        self.broadcast(equipment, Some(addr), Some(dim));
    }

    fn sync_slot(&mut self, addr: SocketAddr, slot: usize) {
        let Some(player) = self.players.get_mut(&addr) else {
            return;
        };
        let stack = player.inv.inventory.get(slot).and_then(|s| s.as_ref());
        let packets = vec![
            inventory_slot_packet(0, slot as u64, stack, 0),
            mob_equipment_raw(
                player.runtime_id(),
                player.inv.held_item(),
                (player.inv.selected_slot % 9) as u8,
                (player.inv.selected_slot % 9) as u8,
                0,
            ),
        ];
        player.send_batch(packets);
    }

    fn handle_item_stack_request(&mut self, addr: SocketAddr, payload: &[u8]) {
        match parse_item_stack_request(payload) {
            Ok(requests) => self.apply_stack_requests(addr, &requests),
            Err(e) => {
                log_line(format!("[stack-req] unparseable packet ({})", e));
                self.sync_inventory(addr);
            }
        }
    }

    fn apply_stack_requests(&mut self, addr: SocketAddr, requests: &[StackRequest]) {
        let mut entries = Vec::new();
        let mut drops: Vec<(ItemStack, bool)> = Vec::new();
        let held_dirty;
        {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            player.inv.held_dirty = false;
            for request in requests {
                let outcome = player.inv.apply_stack_request(request);
                for note in &outcome.notes {
                    log_line(format!("[stack-req] {} {}", player.username(), note));
                }
                drops.extend(outcome.drops);
                entries.push(outcome.response);
            }
            held_dirty = player.inv.held_dirty;
            player.inv.held_dirty = false;
            player.sync_state();
        }
        if let Some(player) = self.players.get(&addr) {
            player.send_packet(item_stack_response_packet(&entries));
            if held_dirty {
                let mut p = self.players.get_mut(&addr).unwrap();
                p.sync_state();
                let packets = vec![
                    mob_equipment_packet(&p.state),
                    player_hotbar_packet(&p.state),
                ];
                p.send_batch(packets);
            }
        }
        for (stack, randomly) in drops {
            self.drop_item(addr, stack, randomly);
        }
        let (equipment, dim) = {
            let player = self.players.get_mut(&addr).unwrap();
            player.sync_state();
            (mob_equipment_packet(&player.state), player.dimension)
        };
        self.broadcast(equipment, Some(addr), Some(dim));
    }

    fn handle_inventory_transaction(&mut self, addr: SocketAddr, payload: &[u8]) {
        // Plugin event: inventory.click before (cancellable; the
        // transaction payload is opaque in API 0.1 — cancelling
        // resyncs the inventory, it does not apply the click).
        if self.plugins.has_listeners("inventory.click", "before") {
            let ev = self.fire_plugin_before("inventory.click", json!({
                "player": self.plugin_player_json(addr),
            }));
            if ev.get("cancelled").and_then(|c| c.as_bool())
                .unwrap_or(false)
            {
                self.sync_inventory(addr);
                return;
            }
        }
        let txn = match parse_inventory_transaction(payload) {
            Ok(txn) => txn,
            Err(e) => {
                log_line(format!("[!] bad InventoryTransaction: {}", e));
                self.sync_inventory(addr);
                return;
            }
        };
        let outcome = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            let window = player.current_window_id.map(|w| w as i64);
            player.inv.apply_inventory_transaction(&txn, window)
        };
        match outcome {
            TransactionOutcome::Normal { drops, send_response, .. } => {
                for stack in drops {
                    self.drop_item(addr, stack, false);
                }
                self.sync_inventory(addr);
                if send_response {
                    self.send_legacy_response(addr, txn.request_id, &txn.changed_slots);
                }
            }
            TransactionOutcome::Mismatch => self.sync_inventory(addr),
            TransactionOutcome::UseItem => {
                if let Some(TransactionData::UseItem(data)) = &txn.data {
                    let data = data.clone();
                    self.handle_use_item_data(addr, &data);
                }
                if txn.request_id != 0 {
                    self.send_legacy_response(addr, txn.request_id, &txn.changed_slots);
                }
            }
            TransactionOutcome::UseOnEntity { send_response } => {
                if let Some(TransactionData::UseOnEntity(data)) = &txn.data {
                    let (target_id, action) = (data.runtime_id as i64, data.action);
                    let dim = self.players.get(&addr).map(|p| p.dimension).unwrap_or(0);
                    if action == 1 {
                        self.player_attack_mob(addr, dim, target_id);
                    } else {
                        self.interact_mob(addr, dim, target_id);
                    }
                }
                if send_response {
                    self.send_legacy_response(addr, txn.request_id, &txn.changed_slots);
                }
            }
            TransactionOutcome::Release => self.release_item(addr),
        }
    }

    fn send_legacy_response(
        &mut self,
        addr: SocketAddr,
        request_id: i64,
        changed_slots: &[(u8, Vec<u8>)],
    ) {
        let Some(player) = self.players.get(&addr) else {
            return;
        };
        let mut w = Writer::new();
        w.packet(PK_ITEM_STACK_RESPONSE);
        w.varuint(1);
        w.u8(0); // result OK
        w.varint(request_id);
        w.varuint(changed_slots.len() as u64);
        for (container_id, slots) in changed_slots {
            w.bytes(&full_container_name(*container_id));
            w.varuint(slots.len() as u64);
            for slot in slots {
                let stack = player.inv.get_slot(*container_id, *slot);
                w.u8(*slot);
                w.u8(*slot);
                w.u8(stack.map(|s| s.count as u8).unwrap_or(0));
                w.varint(stack.map(|s| s.stack_id).unwrap_or(0));
                w.string("");
                w.string("");
                w.varint(0);
            }
        }
        player.send_packet(w.finish());
    }

    fn handle_block_pick(&mut self, addr: SocketAddr, pos: BlockPos) {
        let dim = self.players.get(&addr).map(|p| p.dimension).unwrap_or(0);
        let block_name = self.world.block_name(pos.0, pos.1, pos.2, dim);
        let picked = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            player.inv.pick_block(&block_name)
        };
        if picked {
            self.sync_inventory(addr);
        }
    }

    // -- containers ---------------------------------------------------------

    fn open_main_inventory(&mut self, addr: SocketAddr) {
        let Some(player) = self.players.get_mut(&addr) else {
            return;
        };
        if player.pending_close_window_id.is_some() {
            player.pending_open_inventory = true;
            return;
        }
        if player.current_window_id.is_some() {
            // Close first; reopen after the close handshake acks.
            let window_id = player.current_window_id.take().unwrap();
            player.pending_close_window_id = Some(window_id);
            player.pending_open_inventory = true;
            let pkt = container_close_packet(window_id, player.current_window_type, true);
            player.send_packet(pkt);
            return;
        }
        player.next_window_id = ((player.next_window_id as u16 + 1) % 100).max(1) as u8;
        let window_id = player.next_window_id;
        player.current_window_id = Some(window_id);
        player.current_window_type = WINDOW_TYPE_INVENTORY;
        let pkt = container_open_packet(window_id, WINDOW_TYPE_INVENTORY, player.runtime_id());
        player.send_packet(pkt);
    }

    fn close_current_window(&mut self, addr: SocketAddr) {
        let Some(player) = self.players.get_mut(&addr) else {
            return;
        };
        if let Some(window_id) = player.current_window_id.take() {
            player.pending_close_window_id = Some(window_id);
            let pkt =
                container_close_packet(window_id, player.current_window_type, true);
            player.send_packet(pkt);
        }
    }

    fn handle_container_close(&mut self, addr: SocketAddr, window_id: u8) {
        let (window_id, reopen, drops) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            let window_id = if window_id == 0xFF {
                player
                    .pending_close_window_id
                    .or(player.current_window_id)
                    .unwrap_or(0)
            } else {
                window_id
            };
            player.current_window_id = None;
            // Always ack (PocketMine), evacuate cursor/crafting, resync.
            let pkt =
                container_close_packet(window_id, player.current_window_type, false);
            player.send_packet(pkt);
            let drops = player.inv.return_cursor_and_crafting();
            let reopen = if player.pending_close_window_id == Some(window_id) {
                player.pending_close_window_id = None;
                std::mem::take(&mut player.pending_open_inventory)
            } else {
                false
            };
            (window_id, reopen, drops)
        };
        let _ = window_id;
        for stack in drops {
            self.drop_item(addr, stack, false);
        }
        self.sync_inventory(addr);
        if reopen {
            self.open_main_inventory(addr);
        }
    }
}

// ---------------------------------------------------------------------------
// Block interaction: break (crack timing/drops) + place (orientation)
// ---------------------------------------------------------------------------

pub const FACE_OFFSETS: [(i32, i32, i32); 6] = [
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
    (-1, 0, 0),
    (1, 0, 0),
];

const INTERACTIVE_BLOCKS: &[&str] = &[
    "minecraft:crafting_table", "minecraft:furnace", "minecraft:lit_furnace",
    "minecraft:blast_furnace", "minecraft:smoker", "minecraft:chest",
    "minecraft:trapped_chest", "minecraft:ender_chest", "minecraft:barrel",
    "minecraft:anvil", "minecraft:chipped_anvil", "minecraft:damaged_anvil",
    "minecraft:enchanting_table", "minecraft:brewing_stand",
    "minecraft:grindstone", "minecraft:stonecutter_block", "minecraft:loom",
    "minecraft:cartography_table", "minecraft:smithing_table",
    "minecraft:lectern", "minecraft:beehive", "minecraft:bee_nest",
    "minecraft:composter", "minecraft:cauldron", "minecraft:jukebox",
    "minecraft:bed", "minecraft:fletching_table", "minecraft:crafter",
    "minecraft:chiseled_bookshelf", "minecraft:decorated_pot",
];

fn is_replaceable(name: &str) -> bool {
    matches!(
        name,
        "minecraft:air"
            | "minecraft:cave_air"
            | "minecraft:water"
            | "minecraft:flowing_water"
            | "minecraft:lava"
            | "minecraft:flowing_lava"
            | "minecraft:fire"
            | "minecraft:soul_fire"
            | "minecraft:short_grass"
            | "minecraft:tall_grass"
            | "minecraft:fern"
            | "minecraft:large_fern"
            | "minecraft:dead_bush"
            | "minecraft:snow_layer"
            | "minecraft:vine"
            | "minecraft:glow_lichen"
            | "minecraft:seagrass"
            | "minecraft:tall_seagrass"
            | "minecraft:kelp"
            | "minecraft:bubble_column"
            | "minecraft:light_block"
    )
}

/// (hardness, tool type, harvest level) from the registry.
fn block_break_info(name: &str) -> (f64, i32, i32) {
    match registry().block(name) {
        Some(d) => (d.hardness, d.tool, d.level),
        None => (1.0, 0, 0),
    }
}

const TOOL_NONE: i32 = 0;
// Registry tool ids follow Python TOOL_* (see block registry data).
fn held_tool_info(held: Option<&str>) -> (i32, i32, f64) {
    let Some(held) = held else {
        return (TOOL_NONE, 0, 1.0);
    };
    let short = held.rsplit(':').next().unwrap_or(held);
    if short == "shears" {
        return (5, 0, 1.0); // TOOL_SHEARS
    }
    for (suffix, tool) in [
        ("_pickaxe", 1),
        ("_axe", 2),
        ("_shovel", 3),
        ("_hoe", 4),
        ("_sword", 6),
    ] {
        if let Some(tier) = short.strip_suffix(suffix) {
            let (level, efficiency) = match tier {
                "wooden" => (1, 2.0),
                "golden" => (2, 12.0),
                "stone" => (3, 4.0),
                "iron" => (4, 6.0),
                "diamond" => (5, 8.0),
                "netherite" => (6, 9.0),
                _ => (0, 1.0),
            };
            return (tool, level, efficiency);
        }
    }
    (TOOL_NONE, 0, 1.0)
}

fn tool_compatible(block_name: &str, held: Option<&str>) -> bool {
    let (hardness, tool, level) = block_break_info(block_name);
    if hardness < 0.0 {
        return false;
    }
    if tool == TOOL_NONE || level == 0 {
        return true;
    }
    let (held_tool, held_level, _) = held_tool_info(held);
    held_tool == tool && held_level >= level
}

/// Vanilla survival break time; -1 unbreakable, 0 instant.
fn break_time_seconds(block_name: &str, held: Option<&str>) -> f64 {
    let (hardness, tool, _level) = block_break_info(block_name);
    if hardness < 0.0 {
        return -1.0;
    }
    if hardness == 0.0 {
        return 0.0;
    }
    let base = hardness
        * if tool_compatible(block_name, held) {
            1.5
        } else {
            5.0
        };
    let (held_tool, _lvl, mut efficiency) = held_tool_info(held);
    if held_tool == 5 && block_name.ends_with("_leaves") {
        efficiency = 15.0;
    } else if held_tool == 6 && block_name == "minecraft:cobweb" {
        efficiency = 15.0;
    } else if held_tool != tool {
        efficiency = 1.0;
    }
    base / efficiency
}

impl Game {
    fn can_interact(&self, addr: SocketAddr, pos: BlockPos) -> bool {
        let Some(player) = self.players.get(&addr) else {
            return false;
        };
        // Spawn protection: non-ops cannot modify blocks near spawn.
        let cfg = self.config();
        if cfg.spawn_protection > 0 && !player.state.op
            && player.dimension == 0 {
            let dx = (pos.0 as f32 - self.world_spawn.0).abs();
            let dz = (pos.2 as f32 - self.world_spawn.2).abs();
            if dx.max(dz) <= cfg.spawn_protection as f32 {
                return false;
            }
        }
        // Command blocks: operators only, and only when enabled.
        let block = self.world.block_name(
            pos.0, pos.1, pos.2, player.dimension);
        if block.contains("command_block")
            && (!cfg.command_blocks_enabled || !player.state.op) {
            return false;
        }
        let reach = if player.state.gamemode == 1 { 13.0 } else { 7.0 };
        let eye = (
            player.state.position.0,
            player.state.position.1 + EYE_HEIGHT,
            player.state.position.2,
        );
        let centre = (pos.0 as f32 + 0.5, pos.1 as f32 + 0.5, pos.2 as f32 + 0.5);
        dist3(eye, centre) <= reach
    }

    fn resync_blocks(&self, addr: SocketAddr, pos: BlockPos) {
        let Some(player) = self.players.get(&addr) else {
            return;
        };
        let dim = player.dimension;
        let packets: Vec<Vec<u8>> = [
            (0, 0, 0),
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ]
        .iter()
        .map(|(dx, dy, dz)| {
            let (x, y, z) = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
            update_block_packet(x, y, z, self.world.block_runtime(x, y, z, dim))
        })
        .collect();
        player.send_batch(packets);
    }

    fn broadcast_block_update(&self, pos: BlockPos, dim: i32) {
        let runtime = self.world.block_runtime(pos.0, pos.1, pos.2, dim);
        self.broadcast(
            update_block_packet(pos.0, pos.1, pos.2, runtime),
            None,
            Some(dim),
        );
    }

    fn set_block_broadcast(&self, pos: BlockPos, dim: i32, name: &str, runtime: i32) {
        self.world.set_block(pos.0, pos.1, pos.2, dim, name, runtime);
        self.broadcast_block_update(pos, dim);
    }

    fn swing_arm(&mut self, addr: SocketAddr) {
        let (packet, dim) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            player.sync_state();
            (animate_swing_packet(&player.state), player.dimension)
        };
        self.broadcast(packet, Some(addr), Some(dim));
    }

    fn handle_block_action(&mut self, addr: SocketAddr, action: i64, pos: BlockPos, face: i64) {
        match action {
            ACTION_START_BREAK | ACTION_CONTINUE_DESTROY_BLOCK => {
                let duplicate = {
                    let Some(player) = self.players.get(&addr) else {
                        return;
                    };
                    action == ACTION_CONTINUE_DESTROY_BLOCK
                        && player.break_target == Some(pos)
                        && player.last_attacked_block == Some(pos)
                };
                if duplicate {
                    return;
                }
                if !self.attack_block(addr, pos, face) {
                    self.resync_blocks(addr, pos);
                }
                if let Some(player) = self.players.get_mut(&addr) {
                    player.last_attacked_block = Some(pos);
                }
            }
            ACTION_ABORT_BREAK | ACTION_STOP_BREAK => {
                self.stop_break(addr, Some(pos));
                if let Some(player) = self.players.get_mut(&addr) {
                    player.last_attacked_block = None;
                }
            }
            ACTION_CRACK_BLOCK => {
                let same = self
                    .players
                    .get(&addr)
                    .map(|p| p.break_target == Some(pos))
                    .unwrap_or(false);
                if same {
                    if let Some(player) = self.players.get_mut(&addr) {
                        player.break_face = face;
                    }
                } else if !self.attack_block(addr, pos, face) {
                    self.resync_blocks(addr, pos);
                }
                if let Some(player) = self.players.get_mut(&addr) {
                    player.last_attacked_block = Some(pos);
                }
            }
            ACTION_PREDICT_DESTROY_BLOCK | ACTION_CREATIVE_DESTROY_BLOCK => {
                if !self.break_block(addr, pos) {
                    self.resync_blocks(addr, pos);
                }
                if let Some(player) = self.players.get_mut(&addr) {
                    player.last_attacked_block = None;
                }
            }
            _ => {}
        }
    }

    fn break_speed(&self, addr: SocketAddr, block_name: &str) -> f64 {
        let Some(player) = self.players.get(&addr) else {
            return 0.0;
        };
        let held = player.held_name();
        let break_time = break_time_seconds(block_name, held.as_deref());
        if break_time < 0.0 {
            return 0.0;
        }
        if break_time == 0.0 {
            return 1.0;
        }
        let mut ticks = break_time * 20.0;
        if !player.state.on_ground && !player.state.flying {
            ticks *= 5.0; // airborne mining penalty
        }
        1.0 / ticks
    }

    fn attack_block(&mut self, addr: SocketAddr, pos: BlockPos, face: i64) -> bool {
        let (mode, dim, dead) = {
            let Some(player) = self.players.get(&addr) else {
                return false;
            };
            (player.state.gamemode, player.dimension, player.dead)
        };
        if mode == 3 || dead {
            return false;
        }
        let (name, runtime) = self.world.block(pos.0, pos.1, pos.2, dim);
        if name == "minecraft:air" || !self.can_interact(addr, pos) {
            return false;
        }
        self.swing_arm(addr);
        if mode == 1 || mode == 2 {
            return true; // creative instant / adventure cannot break
        }
        let held = self.players.get(&addr).and_then(|p| p.held_name());
        if break_time_seconds(&name, held.as_deref()) == 0.0 {
            return true; // instant: predict-destroy follows
        }
        let speed = self.break_speed(addr, &name);
        let previous = self.players.get(&addr).and_then(|p| p.break_target);
        if let Some(prev) = previous {
            if prev != pos {
                self.stop_break(addr, Some(prev));
            }
        }
        if let Some(player) = self.players.get_mut(&addr) {
            player.break_target = Some(pos);
            player.break_face = face;
            player.break_block_name = Some(name);
            player.break_block_runtime = Some(runtime);
            player.break_progress = 0.0;
            player.break_fx_ticks = 0;
            player.break_speed = speed;
        }
        if speed > 0.0 {
            self.broadcast(
                level_event_packet(
                    LEVEL_EVENT_BLOCK_START_BREAK,
                    (pos.0 as f32, pos.1 as f32, pos.2 as f32),
                    (65535.0 * speed) as i64,
                ),
                None,
                Some(dim),
            );
        }
        true
    }

    fn stop_break(&mut self, addr: SocketAddr, pos: Option<BlockPos>) {
        let (target, dim) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            let Some(target) = player.break_target else {
                return;
            };
            if let Some(pos) = pos {
                if pos != target && pos != (0, 0, 0) {
                    return;
                }
            }
            player.break_target = None;
            player.break_progress = 0.0;
            player.break_speed = 0.0;
            (target, player.dimension)
        };
        self.broadcast(
            level_event_packet(
                LEVEL_EVENT_BLOCK_STOP_BREAK,
                (target.0 as f32, target.1 as f32, target.2 as f32),
                0,
            ),
            None,
            Some(dim),
        );
    }

    fn tick_block_breaking(&mut self, addr: SocketAddr) {
        let (target, dim, expected_name, expected_runtime) = {
            let Some(player) = self.players.get(&addr) else {
                return;
            };
            let Some(target) = player.break_target else {
                return;
            };
            (
                target,
                player.dimension,
                player.break_block_name.clone(),
                player.break_block_runtime,
            )
        };
        let (name, runtime) = self.world.block(target.0, target.1, target.2, dim);
        if Some(&name) != expected_name.as_ref() || Some(runtime) != expected_runtime {
            self.stop_break(addr, Some(target));
            return;
        }
        let centre = (
            target.0 as f32 + 0.5,
            target.1 as f32 + 0.5,
            target.2 as f32 + 0.5,
        );
        let player_pos = self.players.get(&addr).unwrap().state.position;
        if dist3(player_pos, centre) > 16.0 {
            self.stop_break(addr, Some(target));
            return;
        }
        let speed = self.break_speed(addr, &name);
        let (progress, fx_ticks, face, speed_changed) = {
            let player = self.players.get_mut(&addr).unwrap();
            let changed = (speed - player.break_speed).abs() > 0.0001;
            player.break_speed = speed;
            player.break_progress += speed;
            player.break_fx_ticks += 1;
            (
                player.break_progress,
                player.break_fx_ticks,
                player.break_face,
                changed,
            )
        };
        if speed_changed {
            self.broadcast(
                level_event_packet(
                    LEVEL_EVENT_BLOCK_BREAK_SPEED,
                    (target.0 as f32, target.1 as f32, target.2 as f32),
                    (65535.0 * speed) as i64,
                ),
                None,
                Some(dim),
            );
        }
        if progress >= 1.0 {
            self.break_block(addr, target);
            return;
        }
        if fx_ticks % 5 == 0 {
            let mut data = ((runtime as i64) & 0xFF_FFFF) | ((face & 0xFF) << 24);
            if data >= 1 << 31 {
                data -= 1 << 32;
            }
            self.broadcast(
                level_event_packet(
                    LEVEL_EVENT_PARTICLE_PUNCH_BLOCK,
                    (target.0 as f32, target.1 as f32, target.2 as f32),
                    data,
                ),
                None,
                Some(dim),
            );
            self.swing_arm(addr);
        }
    }

    fn break_block(&mut self, addr: SocketAddr, pos: BlockPos) -> bool {
        let (mode, dim, dead) = {
            let Some(player) = self.players.get(&addr) else {
                return false;
            };
            (player.state.gamemode, player.dimension, player.dead)
        };
        if matches!(mode, 2 | 3) || dead {
            return false;
        }
        let (name, runtime) = self.world.block(pos.0, pos.1, pos.2, dim);
        if name == "minecraft:air" || !self.can_interact(addr, pos) {
            return false;
        }
        let (hardness, _, _) = block_break_info(&name);
        if hardness < 0.0 && mode != 1 {
            return false;
        }
        // Plugin event: block.break before (cancellable, drop_items).
        let break_ev = self.fire_plugin_before("block.break", json!({
            "player": self.plugin_player_json(addr),
            "block": name, "dimension": dim,
            "position": {"x": pos.0, "y": pos.1, "z": pos.2},
            "drop_items": true,
        }));
        if break_ev.get("cancelled").and_then(|c| c.as_bool())
            .unwrap_or(false)
        {
            self.resync_blocks(addr, pos);
            return false;
        }
        let plugin_drop_items = break_ev.get("drop_items")
            .and_then(|d| d.as_bool()).unwrap_or(true);
        self.close_current_window(addr);
        if self
            .players
            .get(&addr)
            .map(|p| p.break_target == Some(pos))
            .unwrap_or(false)
        {
            self.stop_break(addr, Some(pos));
        }
        self.swing_arm(addr);
        self.set_block_broadcast(pos, dim, "minecraft:air", air_hash());
        if name == "minecraft:obsidian" || name == "minecraft:portal" {
            for (dx, dy, dz) in FACE_OFFSETS {
                let neighbour = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
                if self.world.block_name(neighbour.0, neighbour.1, neighbour.2, dim)
                    == "minecraft:portal"
                {
                    self.extinguish_portal_at(dim, neighbour);
                }
            }
        }
        self.remove_block_partner(pos, &name, runtime, dim);
        let centre = (pos.0 as f32 + 0.5, pos.1 as f32 + 0.5, pos.2 as f32 + 0.5);
        self.broadcast(
            level_event_packet(LEVEL_EVENT_PARTICLE_DESTROY, centre, runtime as i64),
            None,
            Some(dim),
        );
        if mode == 0 && hardness > 0.0 {
            self.damage_held(addr, 1);
        }
        if mode == 0 && plugin_drop_items && self.gamerule_bool("dotiledrops", true) {
            let held = self.players.get(&addr).and_then(|p| p.held_name());
            for (item_name, count) in self.block_drops(&name, held.as_deref()) {
                if count <= 0 || resolve_item_name(&item_name).is_none() {
                    continue;
                }
                let velocity = [
                    self.rng.uniform(-0.05, 0.05),
                    0.15,
                    self.rng.uniform(-0.05, 0.05),
                ];
                self.spawn_item_entity(
                    ItemStack::new(item_name, count, 0),
                    [centre.0 as f64, centre.1 as f64, centre.2 as f64],
                    velocity,
                    10,
                    dim,
                );
            }
        }
        self.fire_plugin_after("block.break", json!({
            "player": self.plugin_player_json(addr),
            "block": name, "dimension": dim,
            "position": {"x": pos.0, "y": pos.1, "z": pos.2},
        }));
        true
    }

    fn remove_block_partner(&mut self, pos: BlockPos, name: &str, runtime: i32, dim: i32) {
        // Door/bed/tall-plant partner cell (no extra drop).
        let states = registry()
            .by_hash
            .get(&runtime)
            .and_then(|(n, i)| {
                registry()
                    .block(n)
                    .map(|d| d.states[*i].clone().into_iter().zip(d.state_keys.clone()).collect::<Vec<_>>())
            })
            .unwrap_or_default();
        let state_int = |key: &str| -> i64 {
            states
                .iter()
                .find(|(_, k)| k == key)
                .map(|(v, _)| match v {
                    StateValue::Int(i) => *i,
                    StateValue::Str(_) => 0,
                })
                .unwrap_or(0)
        };
        let mut candidates = Vec::new();
        if name.ends_with("_door") || is_tall_block(name) {
            let dy = if state_int("upper_block_bit") != 0 { -1 } else { 1 };
            candidates.push((pos.0, pos.1 + dy, pos.2));
        } else if name == "minecraft:bed" {
            let direction = state_int("direction");
            let mut face = match direction {
                0 => 3,
                1 => 4,
                2 => 2,
                _ => 5,
            };
            if state_int("head_piece_bit") != 0 {
                face = opposite_face(face);
            }
            let off = FACE_OFFSETS[face as usize];
            candidates.push((pos.0 + off.0, pos.1, pos.2 + off.2));
        }
        for cell in candidates {
            if self.world.block_name(cell.0, cell.1, cell.2, dim) == name {
                self.set_block_broadcast(cell, dim, "minecraft:air", air_hash());
            }
        }
    }

    /// Vanilla drops for common blocks (Python `block_drops` subset;
    /// registry drops are the fallback). No silk touch/fortune.
    fn block_drops(&mut self, block_name: &str, held: Option<&str>) -> Vec<(String, i32)> {
        if matches!(
            block_name,
            "minecraft:air"
                | "minecraft:bedrock"
                | "minecraft:barrier"
                | "minecraft:command_block"
                | "minecraft:structure_block"
                | "minecraft:end_portal_frame"
                | "minecraft:reinforced_deepslate"
                | "minecraft:fire"
                | "minecraft:soul_fire"
                | "minecraft:water"
                | "minecraft:lava"
                | "minecraft:ice"
                | "minecraft:packed_ice"
                | "minecraft:blue_ice"
                | "minecraft:budding_amethyst"
        ) || block_name.ends_with("_glass")
            || block_name.ends_with("_glass_pane")
            || block_name == "minecraft:glass"
        {
            return Vec::new();
        }
        let one = |n: &str| vec![(n.to_string(), 1)];
        match block_name {
            "minecraft:grass_block" | "minecraft:podzol" | "minecraft:mycelium"
            | "minecraft:grass_path" => return one("minecraft:dirt"),
            "minecraft:stone" => {
                return if tool_compatible(block_name, held) {
                    one("minecraft:cobblestone")
                } else {
                    Vec::new()
                }
            }
            "minecraft:deepslate" => {
                return if tool_compatible(block_name, held) {
                    one("minecraft:cobbled_deepslate")
                } else {
                    Vec::new()
                }
            }
            "minecraft:gravel" => {
                return if self.rng.chance(0.1) {
                    one("minecraft:flint")
                } else {
                    one("minecraft:gravel")
                }
            }
            "minecraft:glowstone" => {
                return vec![("minecraft:glowstone_dust".into(), self.rng.randint(2, 4))]
            }
            "minecraft:clay" => return vec![("minecraft:clay_ball".into(), 4)],
            "minecraft:bookshelf" => return vec![("minecraft:book".into(), 3)],
            "minecraft:melon_block" => {
                return vec![("minecraft:melon_slice".into(), self.rng.randint(3, 7))]
            }
            "minecraft:snow" => return one("minecraft:snowball"),
            "minecraft:snow_block" => return vec![("minecraft:snowball".into(), 4)],
            _ => {}
        }
        if block_name.ends_with("_leaves") {
            let (held_tool, _, _) = held_tool_info(held);
            if held_tool == 5 {
                return one(block_name);
            }
            let wood = &block_name["minecraft:".len()..block_name.len() - "_leaves".len()];
            let mut drops = Vec::new();
            let chance = if wood == "jungle" { 0.025 } else { 0.05 };
            if self.rng.chance(chance) {
                drops.push((format!("minecraft:{}_sapling", wood), 1));
            }
            if wood == "oak" && self.rng.chance(0.005) {
                drops.push(("minecraft:apple".into(), 1));
            }
            if self.rng.chance(0.02) {
                drops.push(("minecraft:stick".into(), self.rng.randint(1, 2)));
            }
            return drops;
        }
        let ore: Option<(&str, i32, i32)> = match block_name {
            "minecraft:coal_ore" | "minecraft:deepslate_coal_ore" => {
                Some(("minecraft:coal", 1, 1))
            }
            "minecraft:iron_ore" | "minecraft:deepslate_iron_ore" => {
                Some(("minecraft:raw_iron", 1, 1))
            }
            "minecraft:copper_ore" | "minecraft:deepslate_copper_ore" => {
                Some(("minecraft:raw_copper", 2, 5))
            }
            "minecraft:gold_ore" | "minecraft:deepslate_gold_ore" => {
                Some(("minecraft:raw_gold", 1, 1))
            }
            "minecraft:diamond_ore" | "minecraft:deepslate_diamond_ore" => {
                Some(("minecraft:diamond", 1, 1))
            }
            "minecraft:emerald_ore" | "minecraft:deepslate_emerald_ore" => {
                Some(("minecraft:emerald", 1, 1))
            }
            "minecraft:lapis_ore" | "minecraft:deepslate_lapis_ore" => {
                Some(("minecraft:lapis_lazuli", 4, 9))
            }
            "minecraft:redstone_ore" | "minecraft:deepslate_redstone_ore" => {
                Some(("minecraft:redstone", 4, 5))
            }
            "minecraft:nether_quartz_ore" => Some(("minecraft:quartz", 1, 1)),
            "minecraft:nether_gold_ore" => Some(("minecraft:gold_nugget", 2, 6)),
            "minecraft:gilded_blackstone" => Some(("minecraft:gold_nugget", 2, 5)),
            _ => None,
        };
        if let Some((item, lo, hi)) = ore {
            if !tool_compatible(block_name, held) {
                return Vec::new();
            }
            if block_name == "minecraft:gilded_blackstone" && !self.rng.chance(0.1) {
                return one("minecraft:blackstone");
            }
            return vec![(item.to_string(), self.rng.randint(lo, hi))];
        }
        let (_, tool, level) = block_break_info(block_name);
        if tool != TOOL_NONE && level > 0 && !tool_compatible(block_name, held) {
            return Vec::new();
        }
        match registry().block(block_name) {
            Some(d) => {
                if d.drops.is_empty() {
                    Vec::new()
                } else {
                    vec![(d.drops[0].clone(), 1)]
                }
            }
            None => one(block_name),
        }
    }

    // -- placing / using items ----------------------------------------------

    fn handle_use_item_data(&mut self, addr: SocketAddr, data: &UseItemData) {
        if (0..=8).contains(&data.hotbar_slot) {
            let current = self
                .players
                .get(&addr)
                .map(|p| p.inv.selected_slot)
                .unwrap_or(0);
            if data.hotbar_slot as usize != current {
                self.set_selected_slot(addr, data.hotbar_slot as usize);
            }
        }
        match data.action {
            0 => {
                // Click block: place / interact (spam-filtered).
                let signature = (
                    data.face,
                    data.block_pos,
                    (
                        (data.click_pos.0 * 1000.0) as i64,
                        (data.click_pos.1 * 1000.0) as i64,
                        (data.click_pos.2 * 1000.0) as i64,
                    ),
                );
                let spam = {
                    let Some(player) = self.players.get_mut(&addr) else {
                        return;
                    };
                    let spam = player
                        .last_use_item
                        .as_ref()
                        .map(|(sig, at)| *sig == signature && at.elapsed() < Duration::from_millis(90))
                        .unwrap_or(false);
                    if !spam {
                        player.last_use_item = Some((signature, Instant::now()));
                    }
                    spam
                };
                if spam {
                    return;
                }
                if !self.interact_block(addr, data.block_pos, data.face, data.click_pos) {
                    self.use_item_air(addr);
                }
            }
            2 => {
                if !self.break_block(addr, data.block_pos) {
                    self.resync_blocks(addr, data.block_pos);
                }
            }
            1 | 3 => {
                self.use_item_air(addr);
            }
            _ => {}
        }
    }

    fn interact_block(
        &mut self,
        addr: SocketAddr,
        pos: BlockPos,
        face: i64,
        click_pos: Vec3,
    ) -> bool {
        let (mode, dim, dead, sneaking, held_name) = {
            let Some(player) = self.players.get(&addr) else {
                return false;
            };
            (
                player.state.gamemode,
                player.dimension,
                player.dead,
                player.state.sneaking,
                player.held_name(),
            )
        };
        if mode == 3 || dead || !(0..=5).contains(&face) || !self.can_interact(addr, pos) {
            self.resync_blocks(addr, pos);
            return false;
        }
        let clicked_name = self.world.block_name(pos.0, pos.1, pos.2, dim);
        self.swing_arm(addr);
        if held_name.as_deref() == Some("minecraft:flint_and_steel") && mode != 2 {
            let off = FACE_OFFSETS[face as usize];
            let target = (pos.0 + off.0, pos.1 + off.1, pos.2 + off.2);
            if self.try_ignite_portal(addr, target) {
                self.damage_held(addr, 1);
                return true;
            }
            if is_replaceable(&self.world.block_name(target.0, target.1, target.2, dim)) {
                let runtime = registry().runtime_id("minecraft:fire", &[]);
                self.set_block_broadcast(target, dim, "minecraft:fire", runtime);
                self.damage_held(addr, 1);
                return true;
            }
            return false;
        }
        if (INTERACTIVE_BLOCKS.contains(&clicked_name.as_str())
            || clicked_name.ends_with("_shulker_box"))
            && !sneaking
        {
            // Block containers are not implemented; roll back prediction.
            self.resync_blocks(addr, pos);
            return false;
        }
        let Some(held_name) = held_name else {
            return false;
        };
        let Some(mut block_name) = inventory::item_to_block_name(&held_name) else {
            self.resync_blocks(addr, pos);
            return false;
        };
        if (2..=5).contains(&face) {
            if held_name == "minecraft:banner" {
                block_name = "minecraft:wall_banner".into();
            } else if held_name.ends_with("_sign") && !held_name.contains("hanging") {
                let wood = held_name
                    .rsplit(':')
                    .next()
                    .unwrap_or("")
                    .trim_end_matches("_sign");
                let candidate = match wood {
                    "oak" => "minecraft:wall_sign".to_string(),
                    "dark_oak" => "minecraft:darkoak_wall_sign".to_string(),
                    _ => format!("minecraft:{}_wall_sign", wood),
                };
                if registry().blocks.contains_key(&candidate) {
                    block_name = candidate;
                }
            }
        }
        let target = if is_replaceable(&clicked_name) && clicked_name != "minecraft:snow_layer" {
            pos
        } else {
            let off = FACE_OFFSETS[face as usize];
            (pos.0 + off.0, pos.1 + off.1, pos.2 + off.2)
        };
        let (lo_y, hi_y) = dimension_heights(dim);
        if !(lo_y..=hi_y).contains(&target.1) {
            self.resync_blocks(addr, pos);
            return false;
        }
        if !is_replaceable(&self.world.block_name(target.0, target.1, target.2, dim)) {
            self.resync_blocks(addr, pos);
            return false;
        }
        let states = self.placement_states(addr, &block_name, face, click_pos);
        // Partner cell for doors/beds/tall plants.
        let mut partner: Option<(BlockPos, Vec<(String, StateValue)>)> = None;
        if block_name.ends_with("_door") && has_state(&block_name, "upper_block_bit") {
            let mut ps = states.clone();
            set_state(&mut ps, "upper_block_bit", StateValue::Int(1));
            partner = Some(((target.0, target.1 + 1, target.2), ps));
        } else if block_name == "minecraft:bed" {
            let look = self.look_facing(addr);
            let off = FACE_OFFSETS[look as usize];
            let mut ps = states.clone();
            set_state(&mut ps, "head_piece_bit", StateValue::Int(1));
            partner = Some(((target.0 + off.0, target.1, target.2 + off.2), ps));
        } else if is_tall_block(&block_name) && has_state(&block_name, "upper_block_bit") {
            let mut ps = states.clone();
            set_state(&mut ps, "upper_block_bit", StateValue::Int(1));
            partner = Some(((target.0, target.1 + 1, target.2), ps));
        }
        if let Some((cell, _)) = &partner {
            if !(lo_y..=hi_y).contains(&cell.1)
                || !is_replaceable(&self.world.block_name(cell.0, cell.1, cell.2, dim))
            {
                self.resync_blocks(addr, pos);
                return false;
            }
        }
        // Do not place a solid block inside a player.
        if entities::is_solid_block_name(&block_name) {
            let mut cells = vec![target];
            if let Some((cell, _)) = &partner {
                cells.push(*cell);
            }
            for cell in cells {
                for other in self.players.values() {
                    if !other.spawned || other.dimension != dim {
                        continue;
                    }
                    let p = other.state.position;
                    if (cell.0 as f32) < p.0 + 0.3
                        && (cell.0 as f32 + 1.0) > p.0 - 0.3
                        && (cell.1 as f32) < p.1 + 1.8
                        && (cell.1 as f32 + 1.0) > p.1
                        && (cell.2 as f32) < p.2 + 0.3
                        && (cell.2 as f32 + 1.0) > p.2 - 0.3
                    {
                        self.resync_blocks(addr, pos);
                        return false;
                    }
                }
            }
        }
        // Plugin event: block.place before (cancellable).
        let place_ev = self.fire_plugin_before("block.place", json!({
            "player": self.plugin_player_json(addr),
            "block": block_name, "dimension": dim,
            "position": {"x": target.0, "y": target.1, "z": target.2},
            "clicked": {"x": pos.0, "y": pos.1, "z": pos.2},
        }));
        if place_ev.get("cancelled").and_then(|c| c.as_bool())
            .unwrap_or(false)
        {
            self.resync_blocks(addr, target);
            return false;
        }
        let runtime = registry().runtime_id(&block_name, &states);
        self.set_block_broadcast(target, dim, &block_name, runtime);
        self.fire_plugin_after("block.place", json!({
            "player": self.plugin_player_json(addr),
            "block": block_name, "dimension": dim,
            "position": {"x": target.0, "y": target.1, "z": target.2},
        }));
        if let Some((cell, ps)) = partner {
            let runtime = registry().runtime_id(&block_name, &ps);
            self.set_block_broadcast(cell, dim, &block_name, runtime);
        }
        self.consume_held_for_place(addr, &held_name);
        true
    }

    fn consume_held_for_place(&mut self, addr: SocketAddr, held_name: &str) {
        let slot = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            if !matches!(player.state.gamemode, 0 | 2) {
                return;
            }
            let slot = player.inv.selected_slot % 9;
            if matches!(
                held_name,
                "minecraft:water_bucket"
                    | "minecraft:lava_bucket"
                    | "minecraft:powder_snow_bucket"
            ) {
                player.inv.inventory[slot] =
                    Some(ItemStack::new("minecraft:bucket", 1, 0));
            } else if let Some(stack) = &mut player.inv.inventory[slot] {
                stack.count -= 1;
                if stack.count <= 0 {
                    player.inv.inventory[slot] = None;
                } else {
                    stack.stack_id = new_stack_id();
                }
            }
            slot
        };
        self.sync_slot(addr, slot);
    }

    fn look_facing(&self, addr: SocketAddr) -> i64 {
        // 2 N, 3 S, 4 W, 5 E (yaw 0 south, 90 west, 180 north, 270 east)
        let yaw = self
            .players
            .get(&addr)
            .map(|p| p.state.yaw.rem_euclid(360.0))
            .unwrap_or(0.0);
        if yaw < 45.0 || yaw >= 315.0 {
            3
        } else if yaw < 135.0 {
            4
        } else if yaw < 225.0 {
            2
        } else {
            5
        }
    }

    /// Orientation basics (Python `placement_states` subset): pillar
    /// axis, stairs, slab half, cardinal/facing direction, torch.
    fn placement_states(
        &self,
        addr: SocketAddr,
        block_name: &str,
        face: i64,
        click_pos: Vec3,
    ) -> Vec<(String, StateValue)> {
        let Some(def) = registry().block(block_name) else {
            return Vec::new();
        };
        let mut states = def.default_states();
        if states.is_empty() {
            return states;
        }
        let look = self.look_facing(addr);
        let opposite = opposite_face(look);
        let pitch = self
            .players
            .get(&addr)
            .map(|p| p.state.pitch)
            .unwrap_or(0.0);
        let short = block_name.rsplit(':').next().unwrap_or(block_name);
        let face_name = |f: i64| match f {
            0 => "down",
            1 => "up",
            2 => "north",
            3 => "south",
            4 => "west",
            _ => "east",
        };
        if has_state(block_name, "pillar_axis") {
            let axis = if matches!(face, 0 | 1) {
                "y"
            } else if matches!(face, 2 | 3) {
                "z"
            } else {
                "x"
            };
            set_state(&mut states, "pillar_axis", StateValue::Str(axis.into()));
        }
        if has_state(block_name, "weirdo_direction") {
            let weirdo = match opposite {
                5 => 0,
                4 => 1,
                3 => 2,
                _ => 3,
            };
            set_state(&mut states, "weirdo_direction", StateValue::Int(weirdo));
            let upside = face == 0 || ((2..=5).contains(&face) && click_pos.1 > 0.5);
            set_state(
                &mut states,
                "upside_down_bit",
                StateValue::Int(upside as i64),
            );
        }
        if has_state(block_name, "minecraft:vertical_half") {
            let top = face == 0 || ((2..=5).contains(&face) && click_pos.1 > 0.5);
            set_state(
                &mut states,
                "minecraft:vertical_half",
                StateValue::Str(if top { "top" } else { "bottom" }.into()),
            );
        }
        if has_state(block_name, "torch_facing_direction") {
            let dir = if matches!(face, 0 | 1) {
                "top"
            } else {
                face_name(face)
            };
            set_state(
                &mut states,
                "torch_facing_direction",
                StateValue::Str(dir.into()),
            );
        }
        if has_state(block_name, "minecraft:cardinal_direction") {
            let facing = if matches!(
                short,
                "unpowered_repeater"
                    | "powered_repeater"
                    | "unpowered_comparator"
                    | "powered_comparator"
                    | "calibrated_sculk_sensor"
                    | "campfire"
                    | "soul_campfire"
                    | "small_dripleaf_block"
                    | "big_dripleaf"
                    | "pink_petals"
            ) {
                look
            } else {
                opposite
            };
            set_state(
                &mut states,
                "minecraft:cardinal_direction",
                StateValue::Str(face_name(facing).into()),
            );
        }
        if has_state(block_name, "minecraft:facing_direction") {
            let dir = if pitch < -60.0 {
                "up"
            } else if pitch > 60.0 {
                "down"
            } else {
                face_name(look)
            };
            set_state(
                &mut states,
                "minecraft:facing_direction",
                StateValue::Str(dir.into()),
            );
        }
        if has_state(block_name, "direction") {
            // Bedrock direction: 0 south, 1 west, 2 north, 3 east.
            let dir = match look {
                3 => 0,
                4 => 1,
                2 => 2,
                _ => 3,
            };
            set_state(&mut states, "direction", StateValue::Int(dir));
        }
        if has_state(block_name, "facing_direction")
            && (short.ends_with("_button")
                || short.ends_with("_wall_sign")
                || short.ends_with("_wall_banner")
                || matches!(
                    short,
                    "wooden_button"
                        | "stone_button"
                        | "wall_sign"
                        | "wall_banner"
                        | "ladder"
                        | "end_rod"
                        | "lightning_rod"
                        | "frame"
                        | "glow_frame"
                )
                || short.contains("hanging_sign"))
        {
            set_state(&mut states, "facing_direction", StateValue::Int(face));
        }
        states
    }

    // -- functional items -----------------------------------------------------

    fn use_item_air(&mut self, addr: SocketAddr) -> bool {
        let (held, mode, dead, hunger) = {
            let Some(player) = self.players.get(&addr) else {
                return false;
            };
            (
                player.held_name(),
                player.state.gamemode,
                player.dead,
                player.state.hunger,
            )
        };
        let Some(name) = held else { return false };
        if dead {
            return false;
        }
        if let Some(_) = food_value(&name) {
            if mode == 0 && hunger >= 20.0 && name != "minecraft:enchanted_golden_apple" {
                return false;
            }
            let player = self.players.get_mut(&addr).unwrap();
            if player.eating.is_none() {
                player.eating = Some((name, self.total_ticks + 32));
                let pkt = actor_event_packet(player.runtime_id(), 57, 0);
                let dim = player.dimension;
                self.broadcast(pkt, None, Some(dim));
            }
            return true;
        }
        match name.as_str() {
            "minecraft:bow" => {
                let has_arrow = self
                    .players
                    .get(&addr)
                    .map(|p| p.inv.count_item("minecraft:arrow") > 0)
                    .unwrap_or(false);
                if mode == 1 || has_arrow {
                    self.players.get_mut(&addr).unwrap().bow_draw_tick =
                        Some(self.total_ticks);
                    true
                } else {
                    false
                }
            }
            "minecraft:ender_pearl" | "minecraft:snowball" | "minecraft:egg" => {
                self.consume_one_held(addr);
                let kind = name.clone();
                self.throw_projectile(addr, &kind, 1.5, 0.0);
                true
            }
            "minecraft:experience_bottle" => {
                self.consume_one_held(addr);
                self.throw_projectile(addr, "minecraft:xp_bottle", 0.7, 0.0);
                true
            }
            "minecraft:fishing_rod" => {
                let fishing = self.players.get(&addr).and_then(|p| p.fishing);
                if let Some(hook_id) = fishing {
                    self.reel_fishing(addr, hook_id);
                } else {
                    let hook = self.throw_projectile(addr, "minecraft:fishing_hook", 1.2, 0.0);
                    self.players.get_mut(&addr).unwrap().fishing = Some(hook);
                }
                true
            }
            "minecraft:milk_bucket" => {
                self.players.get_mut(&addr).unwrap().eating =
                    Some((name, self.total_ticks + 32));
                true
            }
            _ => {
                if let Some((slot, _points)) = inventory::armor_info(&name) {
                    let player = self.players.get_mut(&addr).unwrap();
                    let held_slot = player.inv.selected_slot % 9;
                    let held_stack = player.inv.inventory[held_slot].take();
                    let old_armor = player.inv.armor[slot].take();
                    player.inv.armor[slot] = held_stack;
                    player.inv.inventory[held_slot] = old_armor;
                    player.inv.held_dirty = true;
                    self.sync_inventory(addr);
                    return true;
                }
                false
            }
        }
    }

    fn consume_one_held(&mut self, addr: SocketAddr) -> Option<String> {
        let (name, slot) = {
            let player = self.players.get_mut(&addr)?;
            let slot = player.inv.selected_slot % 9;
            (player.inv.consume_one_held()?, slot)
        };
        self.sync_slot(addr, slot);
        Some(name)
    }

    fn damage_held(&mut self, addr: SocketAddr, amount: i64) {
        let slot = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            let slot = player.inv.selected_slot % 9;
            player.inv.damage_held(amount);
            slot
        };
        self.sync_slot(addr, slot);
    }

    fn throw_projectile(
        &mut self,
        addr: SocketAddr,
        kind: &str,
        speed: f64,
        damage: f64,
    ) -> i64 {
        let (pos, look, dim, runtime) = {
            let player = self.players.get(&addr).unwrap();
            let look = player.look_vector();
            let p = player.state.position;
            (
                [
                    p.0 as f64 + look.0 * 0.3,
                    p.1 as f64 + EYE_HEIGHT as f64 - 0.1,
                    p.2 as f64 + look.2 * 0.3,
                ],
                look,
                player.dimension,
                player.runtime_id(),
            )
        };
        let id = self.next_runtime_id();
        let mut projectile = Projectile::new(
            id,
            kind,
            pos,
            [look.0 * speed, look.1 * speed, look.2 * speed],
            Some(TargetRef::Player(runtime)),
            damage,
            dim,
        );
        projectile.dimension = dim;
        let packet = add_actor_packet(&projectile.actor_state());
        self.dims[dim_idx(dim)].projectiles.push(projectile);
        self.broadcast(packet, None, Some(dim));
        id
    }

    fn release_item(&mut self, addr: SocketAddr) {
        let (eating, bow_draw) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            (player.eating.clone(), player.bow_draw_tick)
        };
        if let Some((_, finish)) = eating {
            if self.total_ticks >= finish.saturating_sub(8) {
                self.complete_eating(addr);
            } else if let Some(player) = self.players.get_mut(&addr) {
                player.eating = None;
            }
            return;
        }
        if let Some(drawn_since) = bow_draw {
            self.players.get_mut(&addr).unwrap().bow_draw_tick = None;
            let drawn = self.total_ticks.saturating_sub(drawn_since);
            if drawn < 3 {
                return;
            }
            let mut power = (drawn as f64 / 20.0).min(1.0);
            power = (power * power + power * 2.0) / 3.0;
            if power < 0.1 {
                return;
            }
            let mode = self.players.get(&addr).unwrap().state.gamemode;
            if mode != 1 {
                // consume one arrow
                let consumed = {
                    let player = self.players.get_mut(&addr).unwrap();
                    let mut done = false;
                    for i in 0..36 {
                        if let Some(stack) = &mut player.inv.inventory[i] {
                            if stack.name == "minecraft:arrow" {
                                stack.count -= 1;
                                if stack.count <= 0 {
                                    player.inv.inventory[i] = None;
                                } else {
                                    stack.stack_id = new_stack_id();
                                }
                                done = true;
                                break;
                            }
                        }
                    }
                    done
                };
                if !consumed {
                    return;
                }
                self.sync_inventory(addr);
            }
            self.throw_projectile(addr, "minecraft:arrow", 3.0 * power, 2.0 + 8.0 * power);
            self.damage_held(addr, 1);
        }
    }

    fn complete_eating(&mut self, addr: SocketAddr) {
        let eating = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            player.eating.take()
        };
        let Some((name, _)) = eating else { return };
        let held = self.players.get(&addr).and_then(|p| p.held_name());
        if held.as_deref() != Some(name.as_str()) {
            return;
        }
        if name == "minecraft:milk_bucket" {
            let slot = {
                let player = self.players.get_mut(&addr).unwrap();
                if player.state.gamemode != 1 {
                    let slot = player.inv.selected_slot % 9;
                    player.inv.inventory[slot] =
                        Some(ItemStack::new("minecraft:bucket", 1, 0));
                    Some(slot)
                } else {
                    None
                }
            };
            if let Some(slot) = slot {
                self.sync_slot(addr, slot);
            }
            return;
        }
        let (hunger, saturation) = food_value(&name).unwrap_or((0.0, 0.0));
        {
            let player = self.players.get_mut(&addr).unwrap();
            player.state.hunger = (player.state.hunger + hunger).min(20.0);
            player.state.saturation =
                (player.state.saturation + saturation).min(player.state.hunger);
            if matches!(
                name.as_str(),
                "minecraft:golden_apple" | "minecraft:enchanted_golden_apple"
            ) {
                player.state.health = (player.state.health + 4.0).min(20.0);
            }
        }
        if name == "minecraft:chorus_fruit" {
            let pos = self.players.get(&addr).unwrap().state.position;
            let target = (
                pos.0 + self.rng.uniform(-8.0, 8.0) as f32,
                pos.1,
                pos.2 + self.rng.uniform(-8.0, 8.0) as f32,
            );
            self.teleport(addr, target, None, None);
        }
        self.consume_one_held(addr);
        let player = self.players.get_mut(&addr).unwrap();
        player.sync_state();
        let packets = vec![
            set_health_packet(player.state.health.ceil()),
            update_attributes_packet(&player.state),
        ];
        player.send_batch(packets);
    }

    fn reel_fishing(&mut self, addr: SocketAddr, hook_id: i64) {
        let dim = self.players.get(&addr).map(|p| p.dimension).unwrap_or(0);
        if let Some(player) = self.players.get_mut(&addr) {
            player.fishing = None;
        }
        let idx = dim_idx(dim);
        if let Some(pos) = self.dims[idx]
            .projectiles
            .iter()
            .position(|p| p.runtime_id == hook_id)
        {
            let hook = self.dims[idx].projectiles.remove(pos);
            self.broadcast(remove_actor_packet(hook_id), None, Some(dim));
            // Catch: simple loot table (Python _reel_fishing basics).
            let in_water = matches!(
                self.world.block_name(
                    hook.position[0].floor() as i32,
                    hook.position[1].floor() as i32,
                    hook.position[2].floor() as i32,
                    dim,
                )
                .as_str(),
                "minecraft:water" | "minecraft:flowing_water"
            );
            if in_water && hook.catch_tick.map(|t| self.total_ticks >= t).unwrap_or(false) {
                let loot = *self.rng.choice(&[
                    "minecraft:cod",
                    "minecraft:salmon",
                    "minecraft:tropical_fish",
                    "minecraft:pufferfish",
                    "minecraft:leather_boots",
                    "minecraft:stick",
                    "minecraft:string",
                    "minecraft:bone",
                ]);
                let player_pos = self.players.get(&addr).unwrap().state.position;
                self.spawn_item_entity(
                    ItemStack::new(loot, 1, 0),
                    [
                        hook.position[0],
                        hook.position[1] + 0.5,
                        hook.position[2],
                    ],
                    [
                        (player_pos.0 as f64 - hook.position[0]) * 0.1,
                        0.4,
                        (player_pos.2 as f64 - hook.position[2]) * 0.1,
                    ],
                    0,
                    dim,
                );
            }
        }
        self.damage_held(addr, 1);
    }

    // -- item entities --------------------------------------------------------

    fn drop_item(&mut self, addr: SocketAddr, stack: ItemStack, randomly: bool) {
        let (pos, velocity, dim, username) = {
            let Some(player) = self.players.get(&addr) else {
                return;
            };
            let look = player.look_vector();
            let p = player.state.position;
            let velocity = if randomly {
                [
                    self.rng.uniform(-0.1, 0.1),
                    0.2,
                    self.rng.uniform(-0.1, 0.1),
                ]
            } else {
                [
                    look.0 * 0.3 + self.rng.uniform(-0.01, 0.01),
                    look.1 * 0.3 + 0.1,
                    look.2 * 0.3 + self.rng.uniform(-0.01, 0.01),
                ]
            };
            (
                [p.0 as f64, p.1 as f64 + EYE_HEIGHT as f64 - 0.3, p.2 as f64],
                velocity,
                player.dimension,
                player.username().to_string(),
            )
        };
        let id = self.next_runtime_id();
        let mut entity = ItemEntity::new(id, stack, pos, velocity, 40, dim);
        entity.thrower = Some(username);
        let packet = add_item_actor_packet(&entity.item_actor_state());
        self.dims[dim_idx(dim)].items.push(entity);
        self.broadcast(packet, None, Some(dim));
    }

    fn spawn_item_entity(
        &mut self,
        stack: ItemStack,
        position: [f64; 3],
        velocity: [f64; 3],
        pickup_delay: i32,
        dim: i32,
    ) -> i64 {
        let id = self.next_runtime_id();
        let entity = ItemEntity::new(id, stack, position, velocity, pickup_delay, dim);
        let packet = add_item_actor_packet(&entity.item_actor_state());
        self.dims[dim_idx(dim)].items.push(entity);
        self.broadcast(packet, None, Some(dim));
        id
    }

    // -- damage / death / respawn ---------------------------------------------

    fn damage_player(&mut self, addr: SocketAddr, amount: f64, cause: &str) -> f64 {
        // Gameplay damage toggles (config + matching gamerule).
        let cfg = self.config();
        let blocked = match cause {
            "fall" => !cfg.fall_damage
                || !self.gamerule_bool("falldamage", true),
            "fire" | "lava" | "on_fire" | "in_fire" => !cfg.fire_damage
                || !self.gamerule_bool("firedamage", true),
            "drown" | "drowning" => !cfg.drowning_damage
                || !self.gamerule_bool("drowningdamage", true),
            "freeze" | "freezing" => !cfg.freeze_damage
                || !self.gamerule_bool("freezedamage", true),
            "starve" => !cfg.hunger_enabled,
            _ => false,
        };
        if blocked {
            return 0.0;
        }
        // Plugin event: entity.damage before (player target,
        // mutable amount, cancellable).
        let amount = if self.plugins.has_listeners("entity.damage", "before") {
            let ev = self.fire_plugin_before("entity.damage", json!({
                "entity": self.plugin_player_json(addr),
                "is_player": true, "amount": amount, "cause": cause,
            }));
            if ev.get("cancelled").and_then(|c| c.as_bool())
                .unwrap_or(false)
            {
                return 0.0;
            }
            ev.get("amount").and_then(|a| a.as_f64()).unwrap_or(amount)
        } else {
            amount
        };
        let (dealt, dead, dim) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return 0.0;
            };
            if player.dead || matches!(player.state.gamemode, 1 | 3) {
                return 0.0;
            }
            let resistance = player
                .effects
                .get("resistance")
                .map(|(a, _)| a + 1)
                .unwrap_or(0);
            let dealt = entities::damage_player_amount(
                amount,
                player.inv.armor_points(),
                resistance,
            );
            if dealt <= 0.0 {
                return 0.0;
            }
            player.state.health -= dealt as f32;
            // Armor durability on hit (Python damage_player).
            if player.inv.armor_points() > 0 {
                for i in 0..4 {
                    player.inv.damage_ref(SlotRef::Armor(i), 1);
                }
            }
            let dead = player.state.health <= 0.0;
            let packets = {
                player.sync_state();
                vec![
                    set_health_packet(player.state.health.max(0.0).ceil()),
                    update_attributes_packet(&player.state),
                ]
            };
            player.send_batch(packets);
            (dealt, dead, player.dimension)
        };
        let _ = dim;
        self.fire_plugin_after("entity.damage", json!({
            "entity": self.plugin_player_json(addr),
            "is_player": true, "amount": dealt, "cause": cause,
            "dead": dead,
        }));
        if dead {
            let username = self
                .players
                .get(&addr)
                .map(|p| p.username().to_string())
                .unwrap_or_default();
            let message = if cause.is_empty() {
                format!("{} died", username)
            } else {
                format!("{} died ({})", username, cause)
            };
            let message = if self.config().show_death_messages
                && self.gamerule_bool("showdeathmessages", true) {
                Some(message)
            } else {
                None
            };
            self.kill_player(addr, message);
        }
        dealt
    }

    fn kill_player(&mut self, addr: SocketAddr, message: Option<String>) {
        let keep_inventory = self.gamerule_bool("keepinventory", false);
        let (drops, dim, pos, username) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            let mut drops = Vec::new();
            if !keep_inventory {
                for i in 0..36 {
                    if let Some(stack) = player.inv.inventory[i].take() {
                        drops.push(stack);
                    }
                }
            }
            player.state.health = 0.0;
            player.dead = true;
            player.sync_state();
            let packets = vec![
                set_health_packet(0.0),
                update_attributes_packet(&player.state),
                respawn_packet(&player.state, 0),
            ];
            player.send_batch(packets);
            (
                drops,
                player.dimension,
                player.state.position,
                player.username().to_string(),
            )
        };
        if !drops.is_empty() {
            self.sync_inventory(addr);
        }
        for stack in drops {
            let velocity = [
                self.rng.uniform(-0.1, 0.1),
                0.2,
                self.rng.uniform(-0.1, 0.1),
            ];
            self.spawn_item_entity(
                stack,
                [pos.0 as f64, pos.1 as f64 + 0.5, pos.2 as f64],
                velocity,
                40,
                dim,
            );
        }
        let death_message =
            message.unwrap_or_else(|| format!("{} died", username));
        // Plugin events: player.death + entity.death (after).
        let death_data = json!({
            "player": self.plugin_player_json(addr),
            "entity": self.plugin_player_json(addr),
            "is_player": true,
            "death_message": death_message,
            "dimension": dim,
            "position": {"x": pos.0, "y": pos.1, "z": pos.2},
        });
        self.fire_plugin_after("player.death", death_data.clone());
        self.fire_plugin_after("entity.death", death_data);
        self.broadcast(text_packet(&death_message, None), None, None);
    }

    fn handle_respawn(&mut self, addr: SocketAddr, payload: &[u8]) {
        // position vec3 + state byte; state 1 = client ready.
        if payload.get(12) != Some(&1) {
            return;
        }
        let (spawn, spawn_dim, current_dim) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            let spawn = player.spawnpoint.unwrap_or(self.world_spawn);
            let spawn_dim = if player.spawnpoint.is_some() {
                player.spawnpoint_dimension
            } else {
                0
            };
            player.state.health = 20.0;
            player.state.hunger = 20.0;
            player.dead = false;
            player.state.position = spawn;
            player.sync_state();
            let packets = vec![
                respawn_packet(&player.state, 2),
                set_health_packet(20.0),
                update_attributes_packet(&player.state),
            ];
            player.send_batch(packets);
            (spawn, spawn_dim, player.dimension)
        };
        if current_dim != spawn_dim {
            self.change_dimension(addr, spawn_dim, spawn, true, None, None, 0);
        } else {
            self.teleport(addr, spawn, None, None);
        }
        // Plugin event: player.respawn (after).
        self.fire_plugin_after("player.respawn", json!({
            "player": self.plugin_player_json(addr),
            "dimension": spawn_dim,
            "position": {"x": spawn.0, "y": spawn.1, "z": spawn.2},
        }));
    }

    // -- gamemode / teleport / dimensions -------------------------------------

    fn set_gamemode(&mut self, addr: SocketAddr, mode: i32) {
        let (packets, broadcast_packets) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            player.state.gamemode = mode;
            player.inv.gamemode = mode;
            player.gamemode_set = true;
            if mode == 3 {
                player.state.flying = true;
            } else if mode != 1 {
                player.state.flying = false;
            }
            player.fall_distance = 0.0;
            player.sync_state();
            (
                vec![
                    set_player_game_type_packet(mode as i64),
                    update_abilities_packet(&player.state),
                    set_actor_data_packet(&player.state),
                    update_attributes_packet(&player.state),
                ],
                vec![
                    update_player_game_type_packet(&player.state),
                    set_actor_data_movement_packet(&player.state),
                ],
            )
        };
        if let Some(player) = self.players.get(&addr) {
            player.send_batch(packets);
        }
        self.broadcast_batch(broadcast_packets, Some(addr), None);
    }

    fn teleport(&mut self, addr: SocketAddr, position: Vec3, yaw: Option<f32>, pitch: Option<f32>) {
        let world = self.world.clone();
        {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            player.state.position = position;
            player.state.velocity = (0.0, 0.0, 0.0);
            player.fall_distance = 0.0;
            player.state.on_ground = player.on_ground_at(&*world, position);
            if let Some(yaw) = yaw {
                player.state.yaw = yaw.rem_euclid(360.0);
                player.state.head_yaw = player.state.yaw;
            }
            if let Some(pitch) = pitch {
                player.state.pitch = pitch.clamp(-90.0, 90.0);
            }
            player.force_move_sync = true;
            player.sync_state();
            let packets = vec![
                move_player_packet(&player.state, 2, player.last_auth_tick),
                set_actor_motion_packet(player.runtime_id(), (0.0, 0.0, 0.0)),
            ];
            player.send_batch(packets);
        }
        self.queue_chunks(addr, false);
        self.broadcast_movement(addr, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn change_dimension(
        &mut self,
        addr: SocketAddr,
        dimension: i32,
        position: Vec3,
        respawn: bool,
        yaw: Option<f32>,
        pitch: Option<f32>,
        portal_cooldown: i32,
    ) {
        let old = self.players.get(&addr).map(|p| p.dimension).unwrap_or(0);
        if dimension == old {
            self.teleport(addr, position, yaw, pitch);
            return;
        }
        // Remove old-dimension actors from the client; tell old
        // dimension players this player left.
        let mut removals: Vec<Vec<u8>> = Vec::new();
        let runtime = self.players.get(&addr).unwrap().runtime_id();
        let others: Vec<SocketAddr> = self
            .players
            .values()
            .filter(|p| p.addr != addr && p.initialized)
            .map(|p| p.addr)
            .collect();
        for other_addr in &others {
            let other = self.players.get(other_addr).unwrap();
            if other.dimension == old {
                other.send_packet(remove_actor_packet(runtime));
                removals.push(remove_actor_packet(other.runtime_id()));
            }
        }
        for entity in &self.dims[dim_idx(old)].items {
            removals.push(remove_actor_packet(entity.runtime_id));
        }
        for entity in &self.dims[dim_idx(old)].projectiles {
            removals.push(remove_actor_packet(entity.runtime_id));
        }
        {
            let player = self.players.get_mut(&addr).unwrap();
            for mob in &self.dims[dim_idx(old)].mobs {
                if player.seen_mobs.remove(&mob.runtime_id) {
                    removals.push(remove_actor_packet(mob.runtime_id));
                }
            }
            let old_pos = player.state.position;
            player.dimension_positions.insert(old, old_pos);
            player.dimension = dimension;
            player.state.position = position;
            player.dimension_positions.insert(dimension, position);
            player.state.velocity = (0.0, 0.0, 0.0);
            player.fall_distance = 0.0;
            player.state.on_ground = false;
            player.portal_ticks = 0;
            player.portal_cooldown = portal_cooldown;
            player.break_target = None;
            player.force_move_sync = true;
            player.sent_chunks.clear();
            player.chunk_queue.clear();
            player.last_chunk_centre = None;
            player.last_broadcast_pos = None;
            if let Some(yaw) = yaw {
                player.state.yaw = yaw.rem_euclid(360.0);
                player.state.head_yaw = player.state.yaw;
            }
            if let Some(pitch) = pitch {
                player.state.pitch = pitch.clamp(-90.0, 90.0);
            }
            player.loading_screen_id += 1;
            player.dimension_change_pending = true;
            let loading_id = player.loading_screen_id;
            let mut packets = removals;
            packets.push(change_dimension_packet(
                dimension as i64,
                position,
                respawn,
                Some(loading_id),
            ));
            packets.push(stop_sound_packet("", true));
            player.send_batch(packets);
        }
        self.queue_chunks(addr, true);
        self.flush_chunk_queue(addr, 9);
        let mut packets = vec![
            player_action_packet(
                runtime,
                ACTION_DIMENSION_CHANGE_ACK,
                (
                    position.0 as i32,
                    position.1 as i32,
                    position.2 as i32,
                ),
                0,
            ),
            play_status_packet(3), // PLAYER_SPAWN
        ];
        {
            let player = self.players.get_mut(&addr).unwrap();
            player.sync_state();
            packets.push(move_player_packet(&player.state, 2, player.last_auth_tick));
            packets.push(set_actor_motion_packet(runtime, (0.0, 0.0, 0.0)));
            packets.push(set_time_packet(self.time_of_day));
        }
        // New dimension's players both ways.
        let newcomer = {
            let player = self.players.get_mut(&addr).unwrap();
            player.sync_state();
            vec![
                player_list_packet(&player.state),
                add_player_packet(&player.state),
            ]
        };
        for other_addr in &others {
            let other_packets = {
                let other = self.players.get_mut(other_addr).unwrap();
                if other.dimension != dimension {
                    continue;
                }
                other.sync_state();
                vec![
                    player_list_packet(&other.state),
                    add_player_packet(&other.state),
                ]
            };
            if let Some(other) = self.players.get(other_addr) {
                other.send_batch(newcomer.clone());
            }
            packets.extend(other_packets);
        }
        for entity in &self.dims[dim_idx(dimension)].items {
            packets.push(add_item_actor_packet(&entity.item_actor_state()));
        }
        if let Some(player) = self.players.get(&addr) {
            player.send_batch(packets);
        }
        self.sync_mob_visibility(dimension);
        let username = self
            .players
            .get(&addr)
            .map(|p| p.username().to_string())
            .unwrap_or_default();
        log_line(format!(
            "[dimension] {} {} -> {} at {:?}",
            username,
            dimension_name(old),
            dimension_name(dimension),
            position
        ));
    }

    fn try_ignite_portal(&mut self, addr: SocketAddr, target: BlockPos) -> bool {
        let dim = self.players.get(&addr).map(|p| p.dimension).unwrap_or(0);
        if dim == dimensions::DIM_END {
            return false;
        }
        let world = self.world.clone();
        let name_at = |x: i32, y: i32, z: i32| world.block_name(x, y, z, dim);
        let mut frame = dimensions::find_portal_frame(dim, target, &name_at);
        if frame.is_none() {
            for (dx, dy, dz) in FACE_OFFSETS {
                frame = dimensions::find_portal_frame(
                    dim,
                    (target.0 + dx, target.1 + dy, target.2 + dz),
                    &name_at,
                );
                if frame.is_some() {
                    break;
                }
            }
        }
        let Some(frame) = frame else { return false };
        let runtime = dimensions::portal_block_runtime(frame.axis);
        for pos in dimensions::fill_portal_frame(&frame) {
            self.set_block_broadcast(pos, dim, "minecraft:portal", runtime);
        }
        if let Some(player) = self.players.get(&addr) {
            player.send_packet(play_sound_packet(
                "portal.trigger",
                player.state.position,
                1.0,
                1.0,
            ));
        }
        true
    }

    fn extinguish_portal_at(&mut self, dim: i32, pos: BlockPos) {
        let mut stack = vec![pos];
        let mut seen: HashSet<BlockPos> = HashSet::new();
        let mut removed = Vec::new();
        while let Some(cell) = stack.pop() {
            if !seen.insert(cell) || seen.len() >= 600 {
                continue;
            }
            if self.world.block_name(cell.0, cell.1, cell.2, dim) != "minecraft:portal" {
                continue;
            }
            self.world
                .set_block(cell.0, cell.1, cell.2, dim, "minecraft:air", air_hash());
            removed.push(cell);
            for (dx, dy, dz) in FACE_OFFSETS {
                stack.push((cell.0 + dx, cell.1 + dy, cell.2 + dz));
            }
        }
        for cell in removed {
            self.broadcast_block_update(cell, dim);
        }
    }

    fn portal_block_at_feet(&self, addr: SocketAddr) -> Option<String> {
        let player = self.players.get(&addr)?;
        let x = player.state.position.0.floor() as i32;
        let y = player.state.position.1.floor() as i32;
        let z = player.state.position.2.floor() as i32;
        for dy in [0, 1] {
            let name = self.world.block_name(x, y + dy, z, player.dimension);
            if matches!(
                name.as_str(),
                "minecraft:portal" | "minecraft:end_portal" | "minecraft:end_gateway"
            ) {
                return Some(name);
            }
        }
        None
    }

    fn tick_portals(&mut self, addr: SocketAddr) {
        let (spawned, dead, cooldown, mode) = {
            let Some(player) = self.players.get(&addr) else {
                return;
            };
            (
                player.spawned,
                player.dead,
                player.portal_cooldown,
                player.state.gamemode,
            )
        };
        if !spawned || dead {
            return;
        }
        if cooldown > 0 {
            if self.portal_block_at_feet(addr).is_none() {
                if let Some(player) = self.players.get_mut(&addr) {
                    player.portal_cooldown -= 1;
                }
            }
            if let Some(player) = self.players.get_mut(&addr) {
                player.portal_ticks = 0;
            }
            return;
        }
        let Some(name) = self.portal_block_at_feet(addr) else {
            if let Some(player) = self.players.get_mut(&addr) {
                player.portal_ticks = 0;
            }
            return;
        };
        match name.as_str() {
            "minecraft:end_portal" => self.travel_end_portal(addr),
            "minecraft:end_gateway" => self.travel_gateway(addr),
            _ => {
                let ticks = {
                    let player = self.players.get_mut(&addr).unwrap();
                    player.portal_ticks += 1;
                    player.portal_ticks
                };
                let threshold = if matches!(mode, 1 | 3) { 1 } else { 80 };
                if ticks >= threshold {
                    if let Some(player) = self.players.get_mut(&addr) {
                        player.portal_ticks = 0;
                    }
                    self.travel_nether_portal(addr);
                }
            }
        }
    }

    fn travel_nether_portal(&mut self, addr: SocketAddr) {
        let (dim, pos) = {
            let Some(player) = self.players.get(&addr) else {
                return;
            };
            (player.dimension, player.state.position)
        };
        if !matches!(dim, dimensions::DIM_OVERWORLD | dimensions::DIM_NETHER) {
            return;
        }
        let (dest, target) = dimensions::portal_target(
            dim,
            pos.0 as f64,
            pos.1 as f64,
            pos.2 as f64,
        );
        // Known portal blocks in the destination (from edits) + search.
        let world = self.world.clone();
        let name_at = |x: i32, y: i32, z: i32| world.block_name(x, y, z, dest);
        let known: Vec<BlockPos> = Vec::new();
        let arrival = dimensions::find_destination_portal(
            dest,
            (
                target.0.floor() as i32,
                target.1.floor() as i32,
                target.2.floor() as i32,
            ),
            &known,
            &name_at,
        );
        let (arrival, created) = match arrival {
            Some(a) => ((a.0 as f32, a.1 as f32, a.2 as f32), false),
            None => {
                let px = target.0.floor() as i32;
                let pz = target.2.floor() as i32;
                let py = dimensions::safe_portal_y(dest, px, pz, self.world.seed);
                let (arrival, placements) =
                    dimensions::build_portal(px, py, pz, 'x', &name_at);
                for ((x, y, z), name, runtime) in placements {
                    self.world.set_block(x, y, z, dest, name, runtime);
                    self.broadcast_block_update((x, y, z), dest);
                }
                ((arrival.0 as f32, arrival.1 as f32, arrival.2 as f32), true)
            }
        };
        self.change_dimension(addr, dest, arrival, false, None, None, 200);
        log_line(format!(
            "[portal] -> {} at {:?} ({})",
            dimension_name(dest),
            arrival,
            if created { "created" } else { "linked" }
        ));
    }

    fn travel_end_portal(&mut self, addr: SocketAddr) {
        let dim = self.players.get(&addr).map(|p| p.dimension).unwrap_or(0);
        if dim == dimensions::DIM_END {
            let (spawn, mut spawn_dim) = {
                let player = self.players.get(&addr).unwrap();
                (
                    player.spawnpoint.unwrap_or(self.world_spawn),
                    if player.spawnpoint.is_some() {
                        player.spawnpoint_dimension
                    } else {
                        0
                    },
                )
            };
            let spawn = if spawn_dim == dimensions::DIM_END {
                spawn_dim = dimensions::DIM_OVERWORLD;
                self.world_spawn
            } else {
                spawn
            };
            self.change_dimension(addr, spawn_dim, spawn, false, None, None, 100);
        } else {
            self.ensure_end_entities();
            let (sx, sy, sz) = dimensions::END_SPAWN_PLATFORM;
            self.change_dimension(
                addr,
                dimensions::DIM_END,
                (sx as f32 + 0.5, sy as f32 + 1.0, sz as f32 + 0.5),
                false,
                Some(90.0),
                None,
                100,
            );
        }
    }

    fn travel_gateway(&mut self, addr: SocketAddr) {
        let (dim, x) = {
            let Some(player) = self.players.get(&addr) else {
                return;
            };
            (player.dimension, player.state.position.0)
        };
        if dim != dimensions::DIM_END {
            return;
        }
        if x < 500.0 {
            let mut target = (1100.5, 80.0, 0.5);
            let mut probe = 1000;
            while probe < 1600 {
                let top = dimensions::end_surface_height(
                    &Gen::new(self.world.seed),
                    probe,
                    0,
                );
                if top > 40 {
                    target = (probe as f32 + 0.5, top as f32 + 1.0, 0.5);
                    break;
                }
                probe += 8;
            }
            self.teleport(addr, target, None, None);
        } else {
            let (sx, sy, sz) = dimensions::END_SPAWN_PLATFORM;
            self.teleport(
                addr,
                (sx as f32 + 0.5, sy as f32 + 1.0, sz as f32 + 0.5),
                Some(90.0),
                None,
            );
        }
        if let Some(player) = self.players.get_mut(&addr) {
            player.portal_cooldown = 100;
        }
    }

    fn ensure_end_entities(&mut self) {
        let idx = dim_idx(dimensions::DIM_END);
        let kinds: HashSet<String> = self.dims[idx]
            .mobs
            .iter()
            .map(|m| m.kind.clone())
            .collect();
        if !kinds.contains("minecraft:ender_crystal") {
            for (px, pz, _radius, top, _caged) in dimensions::END_PILLARS {
                let id = self.spawn_mob(
                    "ender_crystal",
                    [px as f64 + 0.5, top as f64 + 1.0, pz as f64 + 0.5],
                    dimensions::DIM_END,
                    false,
                    false,
                    None,
                    None,
                );
                if let Some(mob) = self.dims[idx]
                    .mobs
                    .iter_mut()
                    .find(|m| m.runtime_id == id)
                {
                    mob.no_gravity = true;
                }
            }
        }
        if !kinds.contains("minecraft:ender_dragon") {
            let id = self.spawn_mob(
                "ender_dragon",
                [40.0, 84.0, 0.0],
                dimensions::DIM_END,
                false,
                false,
                None,
                None,
            );
            if let Some(mob) = self.dims[idx]
                .mobs
                .iter_mut()
                .find(|m| m.runtime_id == id)
            {
                mob.no_gravity = true;
            }
        }
    }
}

fn opposite_face(face: i64) -> i64 {
    match face {
        0 => 1,
        1 => 0,
        2 => 3,
        3 => 2,
        4 => 5,
        _ => 4,
    }
}

fn has_state(block_name: &str, key: &str) -> bool {
    registry()
        .block(block_name)
        .map(|d| d.state_keys.iter().any(|k| k == key))
        .unwrap_or(false)
}

fn set_state(states: &mut [(String, StateValue)], key: &str, value: StateValue) {
    if let Some(entry) = states.iter_mut().find(|(k, _)| k == key) {
        entry.1 = value;
    }
}

fn is_tall_block(name: &str) -> bool {
    matches!(
        name,
        "minecraft:tall_grass"
            | "minecraft:large_fern"
            | "minecraft:sunflower"
            | "minecraft:lilac"
            | "minecraft:rose_bush"
            | "minecraft:peony"
            | "minecraft:pitcher_plant"
            | "minecraft:small_dripleaf_block"
    )
}

fn dimension_heights(dim: i32) -> (i32, i32) {
    match dim {
        dimensions::DIM_NETHER => (0, 127),
        dimensions::DIM_END => (0, 255),
        _ => (worldgen::MIN_Y, worldgen::MAX_Y),
    }
}

fn dimension_name(dim: i32) -> &'static str {
    match dim {
        dimensions::DIM_NETHER => "nether",
        dimensions::DIM_END => "end",
        _ => "overworld",
    }
}

fn food_value(name: &str) -> Option<(f32, f32)> {
    Some(match name {
        "minecraft:apple" => (4.0, 2.4),
        "minecraft:baked_potato" => (5.0, 6.0),
        "minecraft:beef" => (3.0, 1.8),
        "minecraft:cooked_beef" => (8.0, 12.8),
        "minecraft:beetroot" => (1.0, 1.2),
        "minecraft:beetroot_soup" => (6.0, 7.2),
        "minecraft:bread" => (5.0, 6.0),
        "minecraft:carrot" => (3.0, 3.6),
        "minecraft:golden_carrot" => (6.0, 14.4),
        "minecraft:chicken" => (2.0, 1.2),
        "minecraft:cooked_chicken" => (6.0, 7.2),
        "minecraft:cod" => (2.0, 0.4),
        "minecraft:cooked_cod" => (5.0, 6.0),
        "minecraft:salmon" => (2.0, 0.4),
        "minecraft:cooked_salmon" => (6.0, 9.6),
        "minecraft:cookie" => (2.0, 0.4),
        "minecraft:dried_kelp" => (1.0, 0.6),
        "minecraft:enchanted_golden_apple" => (4.0, 9.6),
        "minecraft:glow_berries" => (2.0, 0.4),
        "minecraft:golden_apple" => (4.0, 9.6),
        "minecraft:honey_bottle" => (6.0, 1.2),
        "minecraft:melon_slice" => (2.0, 1.2),
        "minecraft:mushroom_stew" => (6.0, 7.2),
        "minecraft:mutton" => (2.0, 1.2),
        "minecraft:cooked_mutton" => (6.0, 9.6),
        "minecraft:poisonous_potato" => (2.0, 1.2),
        "minecraft:potato" => (1.0, 0.6),
        "minecraft:porkchop" => (3.0, 1.8),
        "minecraft:cooked_porkchop" => (8.0, 12.8),
        "minecraft:pumpkin_pie" => (8.0, 4.8),
        "minecraft:rabbit" => (3.0, 1.8),
        "minecraft:cooked_rabbit" => (5.0, 6.0),
        "minecraft:rabbit_stew" => (10.0, 12.0),
        "minecraft:rotten_flesh" => (4.0, 0.8),
        "minecraft:spider_eye" => (2.0, 3.2),
        "minecraft:steak" => (8.0, 12.8),
        "minecraft:suspicious_stew" => (6.0, 7.2),
        "minecraft:sweet_berries" => (2.0, 0.4),
        "minecraft:tropical_fish" => (1.0, 0.2),
        "minecraft:pufferfish" => (1.0, 0.2),
        "minecraft:chorus_fruit" => (4.0, 2.4),
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// World tick (Python tick_world + run loop session upkeep)
// ---------------------------------------------------------------------------

impl Game {
    fn tick_sessions(&mut self) {
        // Idle physics + 15s timeout + idle-timeout kick.
        let now_ms = (monotonic_now() * 1000.0) as u64;
        let addrs: Vec<SocketAddr> = self.players.keys().copied().collect();
        for addr in addrs {
            let last_seen = self
                .shared
                .sessions
                .get(&addr)
                .map(|h| h.last_seen_ms.load(Ordering::Relaxed));
            if let Some(last_seen) = last_seen {
                if now_ms.saturating_sub(last_seen)
                    > self.config().session_timeout_seconds * 1000 {
                    self.drop_session(addr, "timeout");
                    continue;
                }
            }
            let idle_kick = self.idle_timeout_minutes > 0
                && self
                    .players
                    .get(&addr)
                    .map(|p| {
                        p.spawned
                            && p.last_activity.elapsed()
                                > Duration::from_secs(
                                    (self.idle_timeout_minutes * 60) as u64,
                                )
                    })
                    .unwrap_or(false);
            if idle_kick {
                self.disconnect(addr, "You have been idle for too long!");
                continue;
            }
            // Gravity/friction for idle airborne players.
            let needs_physics = self
                .players
                .get(&addr)
                .map(|p| {
                    p.spawned
                        && !p.state.on_ground
                        && p.last_auth_time
                            .map(|t| t.elapsed() > Duration::from_millis(100))
                            .unwrap_or(true)
                })
                .unwrap_or(false);
            if needs_physics {
                let world = self.world.clone();
                if let Some(player) = self.players.get_mut(&addr) {
                    player.physics_step(&*world, None);
                }
                self.broadcast_movement(addr, false);
            }
        }
        self.update_online();
    }

    fn tick_world(&mut self) {
        let tick_start = Instant::now();
        self.total_ticks += 1;
        // Plugin scheduler + unsolicited host calls (Phase B).
        self.plugin_snapshot();
        self.plugins.tick(self.total_ticks);
        self.apply_plugin_actions();
        self.tick_timestamps.push(monotonic_now());
        if self.tick_timestamps.len() > 18000 {
            self.tick_timestamps.drain(..9000);
        }
        if self.gamerule_bool("dodaylightcycle", true) {
            self.time_of_day = (self.time_of_day + 1) % 24000;
            if self.total_ticks % 20 == 0 {
                self.broadcast(set_time_packet(self.time_of_day), None, None);
            }
        }
        let addrs: Vec<SocketAddr> = self.players.keys().copied().collect();
        for addr in &addrs {
            let spawned = self.players.get(addr).map(|p| p.spawned).unwrap_or(false);
            if spawned && self.total_ticks % 20 == 0 {
                self.queue_chunks(*addr, false);
            }
            if self
                .players
                .get(addr)
                .map(|p| p.break_target.is_some())
                .unwrap_or(false)
            {
                self.tick_block_breaking(*addr);
            }
            let eating_done = self
                .players
                .get(addr)
                .and_then(|p| p.eating.as_ref().map(|(_, finish)| self.total_ticks >= *finish))
                .unwrap_or(false);
            if eating_done {
                self.complete_eating(*addr);
            }
            self.tick_vitals(*addr);
            self.tick_effects(*addr);
            self.tick_worldborder(*addr);
            self.tick_portals(*addr);
        }
        self.flush_all_chunk_queues(self.config().chunk_send_budget);
        self.tick_entities();
        self.tick_weather_cycle();
        self.tick_autosave();
        if !self.scheduled.is_empty() {
            let now = self.total_ticks;
            let (due, pending): (Vec<_>, Vec<_>) =
                self.scheduled.drain(..).partition(|(t, _)| *t <= now);
            self.scheduled = pending;
            for (_, fname) in due {
                log_line(format!(
                    "[schedule] function {} due (no datapack functions exist to run)",
                    fname
                ));
            }
        }
        self.tick_durations
            .push(tick_start.elapsed().as_secs_f64() * 1000.0);
        if self.tick_durations.len() > 1200 {
            self.tick_durations.drain(..600);
        }
    }

    /// Automatic weather changes (weather-enabled + doweathercycle).
    /// Note: like /weather, this changes server weather state (mob
    /// logic + StartGame for joiners); a LevelEvent visual update is
    /// not sent yet.
    fn tick_weather_cycle(&mut self) {
        let cfg = self.config();
        if !cfg.weather_enabled {
            if self.weather != "clear" {
                self.weather = "clear".into();
            }
            return;
        }
        if !self.gamerule_bool("doweathercycle", true) {
            return;
        }
        if self.total_ticks - self.last_weather_change
            < cfg.weather_cycle_interval_ticks {
            return;
        }
        self.last_weather_change = self.total_ticks;
        let roll = self.rng.f64();
        let next = if roll < 0.65 {
            "clear"
        } else if roll < 0.9 {
            "rain"
        } else {
            "thunder"
        };
        if next != self.weather {
            self.weather = next.into();
            log_line(format!("[weather] changed to {}", next));
        }
    }

    fn tick_autosave(&mut self) {
        let cfg = self.config();
        if !cfg.autosave_enabled || !self.save_enabled {
            return;
        }
        if cfg.autosave_interval_seconds == 0 {
            return;
        }
        if self.last_autosave.elapsed().as_secs()
            >= cfg.autosave_interval_seconds {
            self.last_autosave = Instant::now();
            self.write_snapshot("autosave");
        }
    }

    fn tick_vitals(&mut self, addr: SocketAddr) {
        if !self.config().hunger_enabled {
            // Hunger module off: keep the bar full, no starvation.
            if let Some(player) = self.players.get_mut(&addr) {
                if player.spawned && player.state.hunger < 20.0 {
                    player.state.hunger = 20.0;
                    player.state.saturation = 5.0;
                    player.sync_state();
                    let pkt = update_attributes_packet(&player.state);
                    player.send_packet(pkt);
                }
            }
            return;
        }
        let natural_regen = self.gamerule_bool("naturalregeneration", true);
        let difficulty = self.difficulty;
        let mut starve = false;
        {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            if !player.spawned || player.dead || player.state.gamemode != 0 {
                return;
            }
            if player.state.sprinting && player.state.on_ground {
                player.state.exhaustion += 0.1;
            }
            if player.state.exhaustion >= 4.0 {
                player.state.exhaustion -= 4.0;
                if player.state.saturation > 0.0 {
                    player.state.saturation = (player.state.saturation - 1.0).max(0.0);
                } else if player.state.hunger > 0.0 {
                    player.state.hunger = (player.state.hunger - 1.0).max(0.0);
                }
                player.sync_state();
                let pkt = update_attributes_packet(&player.state);
                player.send_packet(pkt);
            }
            player.regen_timer += 1;
            if player.state.hunger >= 18.0 && player.state.health < 20.0 && natural_regen {
                if player.regen_timer >= 80 {
                    player.regen_timer = 0;
                    player.state.health = (player.state.health + 1.0).min(20.0);
                    player.state.exhaustion += 6.0;
                    player.sync_state();
                    let packets = vec![
                        set_health_packet(player.state.health.ceil()),
                        update_attributes_packet(&player.state),
                    ];
                    player.send_batch(packets);
                }
            } else if player.state.hunger <= 0.0 && difficulty > 0 {
                if player.regen_timer >= 80 && player.state.health > 1.0 {
                    player.regen_timer = 0;
                    starve = true;
                }
            }
        }
        if starve {
            self.damage_player(addr, 1.0, "starve");
        }
    }

    fn tick_effects(&mut self, addr: SocketAddr) {
        let names: Vec<String> = {
            let Some(player) = self.players.get(&addr) else {
                return;
            };
            if player.effects.is_empty() || !player.spawned {
                return;
            }
            player.effects.keys().cloned().collect()
        };
        for name in names {
            let mut expired = false;
            let mut amplifier = 0;
            {
                let player = self.players.get_mut(&addr).unwrap();
                if let Some((amp, remaining)) = player.effects.get_mut(&name) {
                    amplifier = *amp;
                    if *remaining > 0 {
                        *remaining -= 1;
                        if *remaining <= 0 {
                            expired = true;
                        }
                    }
                }
                if expired {
                    player.effects.remove(&name);
                    player.sync_state();
                    let mut packets = Vec::new();
                    if let Some(pkt) =
                        mob_effect_packet(&player.state, 3, &name, 0, false, 0)
                    {
                        packets.push(pkt);
                    }
                    packets.push(update_attributes_packet(&player.state));
                    player.send_batch(packets);
                    continue;
                }
            }
            let level = amplifier + 1;
            match name.as_str() {
                "regeneration" => {
                    let interval = (50 >> amplifier).max(1) as u64;
                    if self.total_ticks % interval == 0 {
                        let player = self.players.get_mut(&addr).unwrap();
                        if player.state.health > 0.0 {
                            let max = max_health_value(&player.state);
                            player.state.health = (player.state.health + 1.0).min(max);
                            player.sync_state();
                            let packets = vec![
                                set_health_packet(player.state.health.ceil()),
                                update_attributes_packet(&player.state),
                            ];
                            player.send_batch(packets);
                        }
                    }
                }
                "poison" => {
                    let interval = (25 >> amplifier).max(1) as u64;
                    if self.total_ticks % interval == 0 {
                        let player = self.players.get_mut(&addr).unwrap();
                        if player.state.health > 1.0 {
                            player.state.health = (player.state.health - 1.0).max(1.0);
                            player.sync_state();
                            let packets = vec![
                                set_health_packet(player.state.health.ceil()),
                                update_attributes_packet(&player.state),
                            ];
                            player.send_batch(packets);
                        }
                    }
                }
                "wither" => {
                    let interval = (40 >> amplifier).max(1) as u64;
                    if self.total_ticks % interval == 0 {
                        self.damage_player(addr, 1.0, "wither");
                    }
                }
                "hunger" => {
                    if let Some(player) = self.players.get_mut(&addr) {
                        player.state.exhaustion += 0.005 * level as f32;
                    }
                }
                "saturation" => {
                    if self.total_ticks % 20 == 0 {
                        let player = self.players.get_mut(&addr).unwrap();
                        player.state.hunger =
                            (player.state.hunger + level as f32).min(20.0);
                        player.state.saturation = (player.state.saturation
                            + 2.0 * level as f32)
                            .min(player.state.hunger);
                        player.sync_state();
                        let pkt = update_attributes_packet(&player.state);
                        player.send_packet(pkt);
                    }
                }
                "levitation" => {
                    let player = self.players.get_mut(&addr).unwrap();
                    player.state.velocity.1 = 0.05 * level as f32;
                    let pkt = set_actor_motion_packet(
                        player.runtime_id(),
                        player.state.velocity,
                    );
                    player.send_packet(pkt);
                }
                _ => {}
            }
        }
    }

    fn tick_worldborder(&mut self, addr: SocketAddr) {
        let damage = {
            let Some(player) = self.players.get(&addr) else {
                return;
            };
            if !player.spawned || player.dead {
                return;
            }
            let half = self.worldborder.size / 2.0;
            let dx = ((player.state.position.0 as f64 - self.worldborder.center.0).abs()
                - half)
                .max(0.0);
            let dz = ((player.state.position.2 as f64 - self.worldborder.center.1).abs()
                - half)
                .max(0.0);
            let outside = dx.max(dz);
            if outside > self.worldborder.damage_buffer && self.total_ticks % 20 == 0 {
                Some(
                    self.worldborder.damage_amount
                        * (outside - self.worldborder.damage_buffer),
                )
            } else {
                None
            }
        };
        if let Some(damage) = damage {
            self.damage_player(addr, damage, "worldborder");
        }
    }

    // -- entities -------------------------------------------------------------

    fn tick_context(&self) -> TickContext {
        TickContext {
            tick: self.total_ticks,
            difficulty: self.difficulty,
            time_of_day: self.time_of_day as i32,
            weather: match self.weather.as_str() {
                "rain" => Weather::Rain,
                "thunder" => Weather::Thunder,
                _ => Weather::Clear,
            },
            mob_griefing: self.gamerule_bool("mobgriefing", true),
            do_mob_loot: self.gamerule_bool("domobloot", true),
            do_mob_spawning: self.gamerule_bool("domobspawning", true),
            do_tile_drops: self.gamerule_bool("dotiledrops", true),
            lighting: self.config().lighting_enabled,
        }
    }

    fn player_views(&self) -> Vec<PlayerView> {
        self.players.values().map(|p| p.view()).collect()
    }

    fn addr_by_runtime(&self, runtime_id: i64) -> Option<SocketAddr> {
        self.players
            .values()
            .find(|p| p.runtime_id() == runtime_id)
            .map(|p| p.addr)
    }

    /// Parallel per-dimension entity tick (rayon): mobs (AI), items,
    /// projectiles, XP orbs. Events are applied sequentially after.
    fn tick_entities(&mut self) {
        let ctx = self.tick_context();
        let views = self.player_views();
        let world = self.world.clone();
        let cfg = self.config();
        let mob_ai = cfg.mob_ai_enabled;
        let entities_on = cfg.entities_enabled;
        let sim_blocks = cfg.simulation_distance as f64 * 16.0;
        let despawn_ticks = cfg.item_despawn_seconds * 20;
        let work = |dims: &mut [DimState; 3]| -> Vec<Vec<EntityEvent>> {
            dims.par_iter_mut()
                .enumerate()
                .map(|(dim_idx_, dim)| {
                    let mut events = Vec::new();
                    if mob_ai && !dim.mobs.is_empty() {
                        // Simulation distance: only mobs near a player
                        // in this dimension tick their AI.
                        let dim_views: Vec<&PlayerView> = views.iter()
                            .filter(|v| v.dimension == dim_idx_ as i32)
                            .collect();
                        if !dim_views.is_empty() {
                            let (mut near, far): (Vec<Mob>, Vec<Mob>) =
                                std::mem::take(&mut dim.mobs)
                                    .into_iter()
                                    .partition(|m| {
                                        dim_views.iter().any(|v| {
                                            entities::dist(
                                                m.position, v.position)
                                                <= sim_blocks
                                        })
                                    });
                            events.extend(entities::tick_mobs_single(
                                &mut near, &*world, &views, &ctx, 0.05));
                            near.extend(far);
                            dim.mobs = near;
                        }
                    }
                    if entities_on && !dim.items.is_empty() {
                        events.extend(entities::tick_item_entities_with(
                            &mut dim.items, &*world, &views,
                            despawn_ticks));
                    }
                    if entities_on && !dim.projectiles.is_empty() {
                        let mobs_snapshot: Vec<Mob> = dim.mobs.clone();
                        events.extend(entities::tick_projectiles(
                            &mut dim.projectiles, &*world, &views,
                            &mobs_snapshot, &ctx));
                    }
                    if entities_on && !dim.xp_orbs.is_empty() {
                        events.extend(entities::tick_xp_orbs(
                            &mut dim.xp_orbs, &*world, &views));
                    }
                    events
                })
                .collect()
        };
        let per_dim_events: Vec<Vec<EntityEvent>> =
            match &self.entity_pool {
                Some(pool) => pool.install(|| work(&mut self.dims)),
                None => work(&mut self.dims),
            };
        for events in per_dim_events {
            for event in events {
                self.apply_entity_event(event);
            }
        }
        // Natural spawning every 20 ticks (vanilla attempt cadence;
        // every-tick filled all mob caps within seconds of join and
        // flooded same-phone clients with AddActor/movement packets).
        if ctx.do_mob_spawning && cfg.mob_spawning_enabled
            && !views.is_empty()
            && self.total_ticks % cfg.natural_spawn_interval_ticks == 0 {
            for dim in 0..3 {
                let dim_views: Vec<PlayerView> =
                    views.iter().filter(|v| v.dimension == dim).cloned().collect();
                if dim_views.is_empty() {
                    continue;
                }
                let mut next = self.next_runtime;
                let spawned = {
                    let mut alloc = || {
                        let id = next;
                        next += 1;
                        id
                    };
                    entities::natural_spawn_tick(
                        &self.dims[dim_idx(dim)].mobs,
                        &dim_views,
                        &*self.world,
                        &ctx,
                        &mut self.rng,
                        &mut alloc,
                    )
                };
                self.next_runtime = next;
                // spawn-animals/monsters/npcs + peaceful + cap scale.
                let mut spawned: Vec<Mob> = spawned.into_iter()
                    .filter(|m| {
                        let Some(def) = entities::mob_def(&m.kind)
                        else { return true };
                        match def.category {
                            entities::Category::Hostile =>
                                cfg.spawn_monsters && self.difficulty > 0,
                            entities::Category::Passive
                            | entities::Category::Water
                            | entities::Category::WaterAmbient =>
                                cfg.spawn_animals,
                            entities::Category::Neutral =>
                                if def.behavior
                                    == entities::Behavior::Villager {
                                    cfg.spawn_npcs
                                } else {
                                    cfg.spawn_animals
                                        || cfg.spawn_monsters
                                },
                        }
                    })
                    .collect();
                if cfg.mob_cap_multiplier < 1.0 {
                    let keep = ((spawned.len() as f64
                        * cfg.mob_cap_multiplier).ceil() as usize)
                        .min(spawned.len());
                    spawned.truncate(keep);
                }
                self.dims[dim_idx(dim)].mobs.extend(spawned);
            }
        }
        // Reap dead entities + sync visibility / item movement.
        for dim in 0..3 {
            let idx = dim_idx(dim);
            let dead_mobs: Vec<i64> = self.dims[idx]
                .mobs
                .iter()
                .filter(|m| m.dead)
                .map(|m| m.runtime_id)
                .collect();
            if !dead_mobs.is_empty() {
                self.dims[idx].mobs.retain(|m| !m.dead);
                for player in self.players.values_mut() {
                    for id in &dead_mobs {
                        if player.seen_mobs.remove(id) && player.dimension == dim {
                            player.send_packet(remove_actor_packet(*id));
                        }
                    }
                }
            }
            let dead_items: Vec<i64> = self.dims[idx]
                .items
                .iter()
                .filter(|e| e.dead)
                .map(|e| e.runtime_id)
                .collect();
            self.dims[idx].items.retain(|e| !e.dead);
            for id in dead_items {
                self.broadcast(remove_actor_packet(id), None, Some(dim));
            }
            let dead_projectiles: Vec<i64> = self.dims[idx]
                .projectiles
                .iter()
                .filter(|p| p.dead)
                .map(|p| p.runtime_id)
                .collect();
            self.dims[idx].projectiles.retain(|p| !p.dead);
            for id in dead_projectiles {
                self.broadcast(remove_actor_packet(id), None, Some(dim));
            }
            self.dims[idx].xp_orbs.retain(|o| !o.dead);
            // Item entity movement sync.
            let move_packets: Vec<Vec<u8>> = self.dims[idx]
                .items
                .iter()
                .map(|e| move_item_actor_packet(&e.item_actor_state()))
                .collect();
            if !move_packets.is_empty() {
                self.broadcast_batch(move_packets, None, Some(dim));
            }
        }
        for dim in 0..3 {
            self.sync_mob_visibility(dim);
        }
    }

    fn apply_entity_event(&mut self, event: EntityEvent) {
        match event {
            EntityEvent::PlayerDamage {
                player_id,
                amount,
                cause,
                knockback_from,
                knockback_strength,
            } => {
                if let Some(addr) = self.addr_by_runtime(player_id) {
                    self.damage_player(addr, amount, &cause);
                    if let Some(from) = knockback_from {
                        self.knockback_player(addr, from, knockback_strength);
                    }
                }
            }
            EntityEvent::PlayerEffect {
                player_id,
                name,
                amplifier,
                ticks,
            } => {
                if let Some(addr) = self.addr_by_runtime(player_id) {
                    self.apply_effect_player(addr, &name, amplifier, ticks);
                }
            }
            EntityEvent::PlayerTeleport {
                player_id,
                position,
                damage,
            } => {
                if let Some(addr) = self.addr_by_runtime(player_id) {
                    self.teleport(
                        addr,
                        (position[0] as f32, position[1] as f32, position[2] as f32),
                        None,
                        None,
                    );
                    if damage > 0.0 {
                        self.damage_player(addr, damage, "ender_pearl");
                    }
                }
            }
            EntityEvent::MobDamage {
                target_id,
                amount,
                source,
                cause,
                knockback,
            } => {
                // Plugin event: entity.damage before (mob target).
                // Note: mob-on-mob damage resolved inside tick_mobs
                // does not pass through here (API 0.1 limit).
                let amount = if self.plugins
                    .has_listeners("entity.damage", "before")
                {
                    let ev = self.fire_plugin_before("entity.damage", json!({
                        "entity": {"id": target_id},
                        "is_player": false, "amount": amount,
                        "cause": cause,
                    }));
                    if ev.get("cancelled").and_then(|c| c.as_bool())
                        .unwrap_or(false)
                    {
                        return;
                    }
                    ev.get("amount").and_then(|a| a.as_f64())
                        .unwrap_or(amount)
                } else {
                    amount
                };
                self.fire_plugin_after("entity.damage", json!({
                    "entity": {"id": target_id},
                    "is_player": false, "amount": amount, "cause": cause,
                }));
                // tick_mobs already applies these in its post-phase;
                // projectile hits arrive here.
                let ctx = self.tick_context();
                let world = self.world.clone();
                for dim in 0..3 {
                    if let Some(mob) = self.dims[dim_idx(dim)]
                        .mobs
                        .iter_mut()
                        .find(|m| m.runtime_id == target_id)
                    {
                        let (_, events) = entities::damage_mob(
                            mob,
                            amount,
                            source,
                            &cause,
                            knockback,
                            &ctx,
                            Some(&*world),
                        );
                        for ev in events {
                            self.apply_entity_event(ev);
                        }
                        break;
                    }
                }
            }
            EntityEvent::MobHurt { id } => {
                self.broadcast_to_seers(id, actor_event_packet(id, 2, 0));
            }
            EntityEvent::MobDied { id, kind, position, dimension, cause } => {
                // Plugin event: entity.death (after, mob).
                self.fire_plugin_after("entity.death", json!({
                    "entity": {"id": id,
                               "kind": format!("minecraft:{}", kind)},
                    "is_player": false, "cause": cause,
                    "dimension": dimension,
                    "position": {"x": position[0], "y": position[1],
                                 "z": position[2]},
                }));
            }
            EntityEvent::RemoveMob { id } => {
                for dim in 0..3 {
                    self.dims[dim_idx(dim)]
                        .mobs
                        .retain(|m| m.runtime_id != id);
                    self.dims[dim_idx(dim)]
                        .xp_orbs
                        .retain(|o| o.runtime_id != id);
                }
                for player in self.players.values_mut() {
                    if player.seen_mobs.remove(&id) {
                        player.send_packet(remove_actor_packet(id));
                    }
                }
            }
            EntityEvent::MobMoved {
                id,
                position,
                yaw,
                head_yaw,
                pitch,
                on_ground,
            } => {
                // Throttle mob movement flood: at most every 2 ticks
                // per mob, and skip sub-millimetre jitter. Unthrottled
                // this was ~1000 pkt/s to a same-phone client.
                let now_tick = self.total_ticks;
                if let Some((last_tick, last_pos)) = self.last_mob_move.get(&id) {
                    let dx = position[0] - last_pos[0];
                    let dy = position[1] - last_pos[1];
                    let dz = position[2] - last_pos[2];
                    let moved2 = dx * dx + dy * dy + dz * dz;
                    if now_tick.saturating_sub(*last_tick) < 2 && moved2 < 0.25 {
                        return;
                    }
                    if moved2 < 1e-6 && now_tick.saturating_sub(*last_tick) < 10 {
                        return;
                    }
                }
                self.last_mob_move.insert(id, (now_tick, position));
                // MoveActorAbsolute is FEET-based (+ per-type wire
                // offset), like AddActor. This used to add the
                // player eye offset (+1.621), so every mob floated
                // ~1.6 blocks above the ground once it moved, even
                // though it spawned at the correct height.
                let kind_offset = (0..3)
                    .find_map(|dim| {
                        self.dims[dim_idx(dim)]
                            .mobs
                            .iter()
                            .find(|m| m.runtime_id == id)
                            .map(|m| entity_wire_y_offset(&m.kind))
                    })
                    .unwrap_or(0.0);
                let packet = move_actor_absolute_raw(
                    id,
                    (
                        position[0] as f32,
                        position[1] as f32 + kind_offset,
                        position[2] as f32,
                    ),
                    on_ground,
                    pitch as f32,
                    yaw as f32,
                    head_yaw as f32,
                );
                self.broadcast_to_seers(id, packet);
            }
            EntityEvent::MobMetadataDirty { id } => {
                for dim in 0..3 {
                    if let Some(mob) = self.dims[dim_idx(dim)]
                        .mobs
                        .iter()
                        .find(|m| m.runtime_id == id)
                    {
                        let mut w = Writer::new();
                        w.packet(PK_SET_ACTOR_DATA);
                        w.varuint(id as u64);
                        w.bytes(&entities::mob_metadata_bytes(mob));
                        w.varuint(0);
                        w.varuint(0);
                        w.varuint(0);
                        self.broadcast_to_seers(id, w.finish());
                        break;
                    }
                }
            }
            EntityEvent::ActorEvent { id, event, data } => {
                self.broadcast_to_seers(id, actor_event_packet(id, event, data));
            }
            EntityEvent::Sound {
                name,
                position,
                volume,
                pitch,
                dimension,
            } => {
                self.broadcast(
                    play_sound_packet(
                        &name,
                        (position[0] as f32, position[1] as f32, position[2] as f32),
                        volume as f32,
                        pitch as f32,
                    ),
                    None,
                    Some(dimension),
                );
            }
            EntityEvent::Particle {
                name,
                position,
                dimension,
            } => {
                self.broadcast(
                    spawn_particle_effect_packet(
                        &name,
                        (position[0] as f32, position[1] as f32, position[2] as f32),
                    ),
                    None,
                    Some(dimension),
                );
            }
            EntityEvent::SpawnMob {
                kind,
                position,
                dimension,
                baby,
                size,
                persistent,
                natural,
                velocity,
                color,
            } => {
                let id = self.spawn_mob(
                    &kind,
                    position,
                    dimension,
                    natural,
                    baby,
                    size,
                    Some(persistent),
                );
                if let Some(mob) = self.dims[dim_idx(dimension)]
                    .mobs
                    .iter_mut()
                    .find(|m| m.runtime_id == id)
                {
                    mob.velocity = velocity;
                    if let Some(color) = color {
                        mob.color = color;
                    }
                }
            }
            EntityEvent::SpawnItem {
                name,
                count,
                position,
                velocity,
                pickup_delay,
                dimension,
            } => {
                if count > 0 {
                    self.spawn_item_entity(
                        ItemStack::new(name, count, 0),
                        position,
                        velocity,
                        pickup_delay,
                        dimension,
                    );
                }
            }
            EntityEvent::SpawnXp {
                position,
                total,
                dimension,
            } => {
                self.spawn_xp_orbs(position, total, dimension);
            }
            EntityEvent::SpawnProjectile {
                kind,
                position,
                velocity,
                damage,
                thrower,
                dimension,
                effect,
            } => {
                let id = self.next_runtime_id();
                let mut projectile =
                    Projectile::new(id, &kind, position, velocity, thrower, damage, dimension);
                projectile.effect = effect;
                let packet = add_actor_packet(&projectile.actor_state());
                self.dims[dim_idx(dimension)].projectiles.push(projectile);
                self.broadcast(packet, None, Some(dimension));
            }
            EntityEvent::Explode {
                position,
                power,
                dimension,
                griefing,
                source,
            } => {
                self.explode(position, power, dimension, griefing, source);
            }
            EntityEvent::SetBlock {
                x,
                y,
                z,
                name,
                dimension,
            } => {
                let runtime = registry().runtime_id(&name, &[]);
                self.set_block_broadcast((x, y, z), dimension, &name, runtime);
            }
            EntityEvent::BreedComplete { .. } | EntityEvent::PiglinAggro { .. } => {}
            EntityEvent::EndermanDodge { .. } => {}
            EntityEvent::MobFire { .. } => {}
            EntityEvent::XpPickup {
                player_id,
                value,
                orb_id,
            } => {
                if let Some(addr) = self.addr_by_runtime(player_id) {
                    let player = self.players.get_mut(&addr).unwrap();
                    player.state.xp_total += value as i64;
                    player.sync_state();
                    let pkt = update_attributes_packet(&player.state);
                    player.send_packet(pkt);
                }
                for dim in 0..3 {
                    self.dims[dim_idx(dim)]
                        .xp_orbs
                        .retain(|o| o.runtime_id != orb_id);
                }
                self.broadcast(remove_actor_packet(orb_id), None, None);
            }
            EntityEvent::ItemPickup { item_id, player_id } => {
                self.try_pickup_item(item_id, player_id);
            }
            EntityEvent::RemoveItem { id } => {
                for dim in 0..3 {
                    self.dims[dim_idx(dim)].items.retain(|e| e.runtime_id != id);
                }
            }
            EntityEvent::RemoveProjectile { id } => {
                for dim in 0..3 {
                    self.dims[dim_idx(dim)]
                        .projectiles
                        .retain(|p| p.runtime_id != id);
                }
            }
            EntityEvent::ProjectileMoved {
                id,
                position,
                on_ground,
            } => {
                let found = (0..3).find_map(|d| {
                    self.dims[dim_idx(d)]
                        .projectiles
                        .iter()
                        .find(|p| p.runtime_id == id)
                        .map(|p| (d, entity_wire_y_offset(&p.kind)))
                });
                if let Some((dim, kind_offset)) = found {
                    let packet = move_actor_absolute_raw(
                        id,
                        (
                            position[0] as f32,
                            position[1] as f32 + kind_offset,
                            position[2] as f32,
                        ),
                        on_ground,
                        0.0,
                        0.0,
                        0.0,
                    );
                    self.broadcast(packet, None, Some(dim));
                }
            }
            EntityEvent::ConsumeHeld { player_id } => {
                if let Some(addr) = self.addr_by_runtime(player_id) {
                    self.consume_one_held(addr);
                }
            }
            EntityEvent::DamageHeld { player_id } => {
                if let Some(addr) = self.addr_by_runtime(player_id) {
                    self.damage_held(addr, 1);
                }
            }
            EntityEvent::Message { player_id, text } => {
                if let Some(addr) = self.addr_by_runtime(player_id) {
                    if let Some(player) = self.players.get(&addr) {
                        player.send_packet(text_packet(&text, None));
                    }
                }
            }
        }
    }

    fn broadcast_to_seers(&self, mob_id: i64, packet: Vec<u8>) {
        for player in self.players.values() {
            if player.spawned && player.seen_mobs.contains(&mob_id) {
                player.send_packet(packet.clone());
            }
        }
    }

    fn knockback_player(&mut self, addr: SocketAddr, from: [f64; 3], strength: f64) {
        let player = match self.players.get_mut(&addr) {
            Some(p) => p,
            None => return,
        };
        let dx = player.state.position.0 as f64 - from[0];
        let dz = player.state.position.2 as f64 - from[2];
        let len = (dx * dx + dz * dz).sqrt().max(0.001);
        player.state.velocity = (
            (dx / len * strength) as f32,
            0.4,
            (dz / len * strength) as f32,
        );
        let pkt = set_actor_motion_packet(player.runtime_id(), player.state.velocity);
        player.send_packet(pkt);
    }

    fn apply_effect_player(
        &mut self,
        addr: SocketAddr,
        name: &str,
        amplifier: i32,
        ticks: i64,
    ) {
        let player = match self.players.get_mut(&addr) {
            Some(p) => p,
            None => return,
        };
        player
            .effects
            .insert(name.to_string(), (amplifier, ticks));
        player.sync_state();
        let mut packets = Vec::new();
        if let Some(pkt) = mob_effect_packet(
            &player.state,
            1,
            name,
            amplifier as i64,
            true,
            ticks,
        ) {
            packets.push(pkt);
        }
        packets.push(update_attributes_packet(&player.state));
        player.send_batch(packets);
    }

    fn explode(
        &mut self,
        pos: [f64; 3],
        power: f64,
        dim: i32,
        griefing: bool,
        source: Option<TargetRef>,
    ) {
        let ctx = self.tick_context();
        let views = self.player_views();
        let world = self.world.clone();
        let events = {
            let mobs = &mut self.dims[dim_idx(dim)].mobs;
            entities::explode(
                mobs,
                &views,
                &*world,
                pos,
                power,
                dim,
                griefing,
                source,
                &ctx,
                &mut self.rng,
            )
        };
        for event in events {
            self.apply_entity_event(event);
        }
    }

    fn spawn_xp_orbs(&mut self, position: [f64; 3], total: i32, dim: i32) {
        let mut next = self.next_runtime;
        let orbs = {
            let mut alloc = || {
                let id = next;
                next += 1;
                id
            };
            entities::spawn_xp_orbs(position, total, dim, &mut alloc, &mut self.rng)
        };
        self.next_runtime = next;
        for orb in &orbs {
            self.broadcast(add_actor_packet(&orb.actor_state()), None, Some(dim));
        }
        self.dims[dim_idx(dim)].xp_orbs.extend(orbs);
    }

    fn try_pickup_item(&mut self, item_id: i64, player_id: i64) {
        let Some(addr) = self.addr_by_runtime(player_id) else {
            return;
        };
        let dim = self.players.get(&addr).map(|p| p.dimension).unwrap_or(0);
        let idx = dim_idx(dim);
        let Some(pos) = self.dims[idx]
            .items
            .iter()
            .position(|e| e.runtime_id == item_id)
        else {
            return;
        };
        let stack = self.dims[idx].items[pos].stack.clone();
        let leftover = {
            let player = self.players.get_mut(&addr).unwrap();
            player.inv.add_to_inventory(&stack)
        };
        if leftover == stack.count {
            return; // inventory full
        }
        self.broadcast(
            take_item_actor_packet(item_id, player_id),
            None,
            Some(dim),
        );
        if leftover == 0 {
            self.dims[idx].items.remove(pos);
            self.broadcast(remove_actor_packet(item_id), None, Some(dim));
        } else {
            self.dims[idx].items[pos].stack.count = leftover;
            let packet =
                add_item_actor_packet(&self.dims[idx].items[pos].item_actor_state());
            self.broadcast(packet, None, Some(dim));
        }
        self.sync_inventory(addr);
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_mob(
        &mut self,
        kind: &str,
        position: [f64; 3],
        dim: i32,
        natural: bool,
        baby: bool,
        size: Option<i32>,
        persistent: Option<bool>,
    ) -> i64 {
        // Plugin event: entity.spawn before (cancellable -> id 0).
        // Natural spawning is frequent; has_listeners keeps this
        // free when no plugin subscribes.
        if self.plugins.has_listeners("entity.spawn", "before") {
            let ev = self.fire_plugin_before("entity.spawn", json!({
                "entity": {"kind": format!("minecraft:{}", kind)},
                "dimension": dim, "natural": natural,
                "position": {"x": position[0], "y": position[1],
                             "z": position[2]},
            }));
            if ev.get("cancelled").and_then(|c| c.as_bool())
                .unwrap_or(false)
            {
                return 0;
            }
        }
        let id = self.next_runtime_id();
        let mob = entities::spawn_mob(id, kind, position, dim, natural, baby, size, persistent);
        self.dims[dim_idx(dim)].mobs.push(mob);
        self.sync_mob_visibility(dim);
        self.fire_plugin_after("entity.spawn", json!({
            "entity": {"id": id, "kind": format!("minecraft:{}", kind)},
            "dimension": dim, "natural": natural,
            "position": {"x": position[0], "y": position[1],
                         "z": position[2]},
        }));
        id
    }

    fn remove_mob(&mut self, dim: i32, mob_id: i64) {
        self.dims[dim_idx(dim)]
            .mobs
            .retain(|m| m.runtime_id != mob_id);
        for player in self.players.values_mut() {
            if player.seen_mobs.remove(&mob_id) {
                player.send_packet(remove_actor_packet(mob_id));
            }
        }
    }

    /// AddActor at <=96 blocks, RemoveActor at >112 (hysteresis).
    fn sync_mob_visibility(&mut self, dim: i32) {
        let vis_distance = self.config().entity_visibility_distance;
        let mobs: Vec<(i64, [f64; 3], String, Vec<u8>)> = self.dims[dim_idx(dim)]
            .mobs
            .iter()
            .filter(|m| !m.dead)
            .map(|m| {
                (
                    m.runtime_id,
                    m.position,
                    m.short.clone(),
                    add_actor_packet(&m.actor_state()),
                )
            })
            .collect();
        for player in self.players.values_mut() {
            if !player.spawned {
                continue;
            }
            if player.dimension != dim {
                // Drop sight of mobs from other dimensions silently
                // (removal packets are sent on dimension change).
                continue;
            }
            let ppos = [
                player.state.position.0 as f64,
                player.state.position.1 as f64,
                player.state.position.2 as f64,
            ];
            for (id, mpos, short, packet) in &mobs {
                let seen = player.seen_mobs.contains(id);
                if short == "ender_dragon" || short == "ender_crystal" {
                    if !seen {
                        player.seen_mobs.insert(*id);
                        player.send_packet(packet.clone());
                    }
                    continue;
                }
                let dist = entities::dist(ppos, *mpos);
                match entities::visibility_transition_at(
                    dist, seen, vis_distance) {
                    Some(true) => {
                        player.seen_mobs.insert(*id);
                        player.send_packet(packet.clone());
                    }
                    Some(false) => {
                        player.seen_mobs.remove(id);
                        player.send_packet(remove_actor_packet(*id));
                    }
                    None => {}
                }
            }
        }
    }

    fn player_attack_mob(&mut self, addr: SocketAddr, dim: i32, mob_id: i64) {
        let view = match self.players.get(&addr) {
            Some(p) => p.view(),
            None => return,
        };
        // PvP: target is another player (pvp toggle + gamerule).
        if let Some(target) = self.addr_by_runtime(mob_id) {
            if target != addr {
                let cfg = self.config();
                if cfg.pvp && self.gamerule_bool("pvp", true) {
                    let damage = view.held_item.as_deref()
                        .and_then(entities::weapon_damage)
                        .unwrap_or(1.0);
                    self.swing_arm(addr);
                    self.damage_player(target, damage, "player");
                }
                return;
            }
        }
        let ctx = self.tick_context();
        let world = self.world.clone();
        let events = {
            let Some(mob) = self.dims[dim_idx(dim)]
                .mobs
                .iter_mut()
                .find(|m| m.runtime_id == mob_id)
            else {
                return;
            };
            let (_hit, events) =
                entities::player_attack_mob(mob, &view, &ctx, Some(&*world));
            events
        };
        self.swing_arm(addr);
        for event in events {
            self.apply_entity_event(event);
        }
    }

    fn interact_mob(&mut self, addr: SocketAddr, dim: i32, mob_id: i64) {
        let view = match self.players.get(&addr) {
            Some(p) => p.view(),
            None => return,
        };
        let ctx = self.tick_context();
        let events = {
            let Some(mob) = self.dims[dim_idx(dim)]
                .mobs
                .iter_mut()
                .find(|m| m.runtime_id == mob_id)
            else {
                return;
            };
            let (_ok, events) = entities::interact_mob(mob, &view, &ctx);
            events
        };
        for event in events {
            self.apply_entity_event(event);
        }
    }
}

// ---------------------------------------------------------------------------
// Commands (commands.rs executor + effect application)
// ---------------------------------------------------------------------------

struct CmdCtx<'a> {
    game: &'a mut Game,
    sender: SocketAddr,
}

impl CommandWorld for CmdCtx<'_> {
    fn block_name(&mut self, pos: BlockPos, dimension: i32) -> String {
        self.game.world.block_name(pos.0, pos.1, pos.2, dimension)
    }
    fn block_runtime(&mut self, pos: BlockPos, dimension: i32) -> i32 {
        self.game.world.block_runtime(pos.0, pos.1, pos.2, dimension)
    }
    fn set_block(
        &mut self,
        pos: BlockPos,
        dimension: i32,
        name: &str,
        states: &[(String, String)],
    ) -> i32 {
        let runtime = commands::block_runtime_for(name, states);
        self.game
            .world
            .set_block(pos.0, pos.1, pos.2, dimension, name, runtime)
    }
    fn set_block_runtime(
        &mut self,
        pos: BlockPos,
        dimension: i32,
        name: &str,
        runtime_id: i32,
    ) -> i32 {
        self.game
            .world
            .set_block(pos.0, pos.1, pos.2, dimension, name, runtime_id)
    }
    fn surface_height(&mut self, x: i32, z: i32, dimension: i32) -> i32 {
        self.game.world.surface_height(x, z, dimension)
    }
    fn biome_at(&mut self, x: i32, z: i32, dimension: i32) -> Option<String> {
        let id = self.game.world.biome_at(x, z, dimension);
        worldgen::biome_name(id).map(|n| n.to_string())
    }
    fn locate_structure(
        &mut self,
        structure: &str,
        from: Vec3,
        dimension: i32,
    ) -> Option<BlockPos> {
        if dimension != 0 {
            // Dimension structures (fortress/bastion/end city...).
            let mut best: Option<(i64, BlockPos)> = None;
            for rx in -4..=4 {
                for rz in -4..=4 {
                    if let Some((ox, oz)) = dimensions::dimension_structure_origin(
                        structure,
                        rx,
                        rz,
                        self.game.world.seed,
                    ) {
                        let dx = ox as i64 - from.0 as i64;
                        let dz = oz as i64 - from.2 as i64;
                        let dist = dx * dx + dz * dz;
                        if best.map(|(d, _)| dist < d).unwrap_or(true) {
                            best = Some((dist, (ox, 64, oz)));
                        }
                    }
                }
            }
            return best.map(|(_, p)| p);
        }
        let def = structures::STRUCTURES
            .iter()
            .find(|d| d.name == structure)?;
        let centre_rx = (from.0 as i32).div_euclid(16 * def.spacing);
        let centre_rz = (from.2 as i32).div_euclid(16 * def.spacing);
        let mut best: Option<(i64, BlockPos)> = None;
        for rx in centre_rx - 3..=centre_rx + 3 {
            for rz in centre_rz - 3..=centre_rz + 3 {
                if let Some((ox, oz)) =
                    structures::structure_origin(structure, rx, rz, self.game.world.seed)
                {
                    let dx = ox as i64 - from.0 as i64;
                    let dz = oz as i64 - from.2 as i64;
                    let dist = dx * dx + dz * dz;
                    if best.map(|(d, _)| dist < d).unwrap_or(true) {
                        let y = self.game.world.surface_height(ox, oz, 0);
                        best = Some((dist, (ox, y, oz)));
                    }
                }
            }
        }
        best.map(|(_, p)| p)
    }
    fn place_structure(
        &mut self,
        structure: &str,
        pos: BlockPos,
        dimension: i32,
    ) -> Result<usize, String> {
        if dimension != 0 {
            return Err("structure placement is overworld-only here".into());
        }
        let mut overlay = worldgen::Overlay::default();
        let bounds = (pos.0 - 80, pos.2 - 80, pos.0 + 80, pos.2 + 80);
        let mut rng = worldgen::PyRandom::new(worldgen::seed_mix(
            self.game.world.seed,
            &[
                worldgen::SeedPart::Str(structure),
                worldgen::SeedPart::Int(pos.0 as i64),
                worldgen::SeedPart::Int(pos.2 as i64),
            ],
        ));
        let mut gen = Gen::new(self.game.world.seed);
        structures::build_structure(
            structure,
            &mut overlay,
            bounds,
            pos.0,
            pos.2,
            &mut rng,
            &mut gen,
        );
        let count = overlay.len();
        if count == 0 {
            return Err(format!("unknown structure {}", structure));
        }
        for ((x, y, z), runtime) in overlay {
            let name = registry()
                .by_hash
                .get(&runtime)
                .map(|(n, _)| n.clone())
                .unwrap_or_else(|| "minecraft:stone".into());
            self.game.world.set_block(x, y, z, dimension, &name, runtime);
        }
        Ok(count)
    }
}

impl CommandContext for CmdCtx<'_> {
    fn snapshot(&mut self) -> ContextSnapshot {
        let game = &*self.game;
        let sender_id = game
            .players
            .get(&self.sender)
            .map(|p| p.runtime_id() as u64)
            .unwrap_or(1);
        let players: Vec<EntityRef> = game
            .players
            .values()
            .filter(|p| p.spawned)
            .map(|p| p.entity_ref())
            .collect();
        let mut entities: Vec<EntityRef> = Vec::new();
        for dim in 0..3 {
            for mob in &game.dims[dim_idx(dim)].mobs {
                let mut e = EntityRef::new_mob(
                    mob.runtime_id as u64,
                    mob.kind.clone(),
                    (
                        mob.position[0] as f32,
                        mob.position[1] as f32,
                        mob.position[2] as f32,
                    ),
                );
                e.dimension = dim;
                e.health = mob.health as f32;
                e.custom_name = mob.custom_name.clone();
                e.tags = mob.tags.iter().cloned().collect();
                e.team = mob.team.clone();
                entities.push(e);
            }
        }
        let (tps, mspt, mspt_min, mspt_max, samples) = game.tps_mspt();
        ContextSnapshot {
            sender_id,
            players,
            entities,
            item_entity_count: game.dims.iter().map(|d| d.items.len()).sum(),
            projectile_count: game.dims.iter().map(|d| d.projectiles.len()).sum(),
            seed: game.world.seed,
            time_of_day: game.time_of_day,
            total_ticks: game.total_ticks as i64,
            weather: game.weather.clone(),
            difficulty: game.difficulty,
            gamerules: game.gamerules.clone(),
            world_spawn: game.world_spawn,
            default_gamemode: game.default_gamemode,
            max_players: game.config().max_players,
            port: game.config().port,
            software_version: "velors".into(),
            bans: game.bans.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            ip_bans: game
                .ip_bans
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            whitelist_enabled: game.whitelist_enabled,
            whitelist: game.whitelist.iter().cloned().collect(),
            ops: game.ops.iter().cloned().collect(),
            idle_timeout_minutes: game.idle_timeout_minutes,
            objectives: game.objectives.clone(),
            scores: game.scores.clone(),
            score_display: game.score_display.clone(),
            teams: game.teams.clone(),
            bossbars: game.bossbars.clone(),
            worldborder: game.worldborder.clone(),
            forceload_chunks: game.forceload_chunks.iter().copied().collect(),
            loaded_chunks: game.world.cached_chunks(),
            cached_chunk_payloads: game.world.cached_chunks(),
            storage_data: game.storage_data.clone(),
            scheduled_functions: game
                .scheduled
                .iter()
                .map(|(_, f)| f.clone())
                .collect(),
            tick_rate: game.tick_rate,
            tick_frozen: game.tick_frozen,
            save_enabled: game.save_enabled,
            tps,
            mspt,
            mspt_min,
            mspt_max,
            tick_samples: samples,
            command_count: game.command_count,
            random_seed: 0x5eed ^ game.total_ticks,
        }
    }
}

impl Game {
    fn tps_mspt(&self) -> (f64, f64, f64, f64, usize) {
        let samples = self.tick_durations.len();
        if samples == 0 {
            return (20.0, 0.0, 0.0, 0.0, 0);
        }
        let mspt = self.tick_durations.iter().sum::<f64>() / samples as f64;
        let min = self
            .tick_durations
            .iter()
            .cloned()
            .fold(f64::INFINITY, f64::min);
        let max = self
            .tick_durations
            .iter()
            .cloned()
            .fold(f64::NEG_INFINITY, f64::max);
        let tps = if self.tick_timestamps.len() >= 2 {
            let span = self.tick_timestamps.last().unwrap()
                - self.tick_timestamps.first().unwrap();
            if span > 0.0 {
                ((self.tick_timestamps.len() - 1) as f64 / span).min(20.0)
            } else {
                20.0
            }
        } else {
            20.0
        };
        (tps, mspt, min, max, samples)
    }

    fn handle_command_request(&mut self, addr: SocketAddr, payload: &[u8]) {
        let request = match parse_command_request(payload) {
            Ok(r) => r,
            Err(e) => {
                log_line(format!("[!] bad CommandRequest: {}", e));
                return;
            }
        };
        let result = self.execute_command(addr, &request.command);
        if let Some(player) = self.players.get(&addr) {
            player.send_packet(command_output_packet(
                &request.origin.raw,
                &result.messages,
                if result.success { 1 } else { 0 },
            ));
        }
    }

    fn execute_command(
        &mut self,
        addr: SocketAddr,
        command_line: &str,
    ) -> commands::CommandResult {
        self.command_count += 1;
        // Plugin event: player.command before (cancellable/rewrite),
        // then /plugins + plugin-registered commands.
        let command_line_owned: String;
        let command_line = if self.plugins
            .has_listeners("player.command", "before")
        {
            let ev = self.fire_plugin_before("player.command", json!({
                "player": self.plugin_player_json(addr),
                "command": command_line,
            }));
            if ev.get("cancelled").and_then(|c| c.as_bool())
                .unwrap_or(false)
            {
                return commands::CommandResult {
                    success: false,
                    messages: vec![(false,
                        "Command cancelled by a plugin".into())],
                    effects: Vec::new(),
                };
            }
            command_line_owned = ev.get("command")
                .and_then(|c| c.as_str()).unwrap_or(command_line)
                .to_string();
            &command_line_owned
        } else {
            command_line
        };
        {
            let trimmed = command_line.trim().trim_start_matches('/');
            let mut parts = trimmed.split_whitespace();
            let head = parts.next().unwrap_or("").to_lowercase();
            let rest: Vec<&str> = parts.collect();
            let is_op = self.players.get(&addr)
                .map(|p| p.state.op).unwrap_or(false);
            let player_name = self.players.get(&addr)
                .map(|p| p.username().to_string()).unwrap_or_default();
            if head == "plugins" || head == "pl" {
                if !is_op
                    && !self.plugins.has_permission(
                        &player_name, "velors.plugins", false)
                {
                    return commands::CommandResult {
                        success: false,
                        messages: vec![(false,
                            "You do not have permission to use this                              command".into())],
                        effects: Vec::new(),
                    };
                }
                self.plugin_snapshot();
                let out = self.plugins.plugins_command(&rest);
                self.apply_plugin_actions();
                self.resend_available_commands();
                return commands::CommandResult {
                    success: true,
                    messages: out.lines()
                        .map(|l| (true, l.to_string())).collect(),
                    effects: Vec::new(),
                };
            }
            if let Some((plugin_id, cmd)) =
                self.plugins.find_command(&head)
            {
                if let Some(node) = &cmd.permission {
                    if !self.plugins.has_permission(
                        &player_name, node, is_op)
                    {
                        return commands::CommandResult {
                            success: false,
                            messages: vec![(false, format!(
                                "You do not have permission ({})", node))],
                            effects: Vec::new(),
                        };
                    }
                }
                self.plugin_snapshot();
                let sender = self.plugin_player_json(addr);
                let args: Vec<String> =
                    rest.iter().map(|a| a.to_string()).collect();
                let result = self.plugins.execute_plugin_command(
                    &plugin_id, &cmd.name, sender, args);
                self.apply_plugin_actions();
                return match result {
                    Ok(message) => commands::CommandResult {
                        success: true,
                        messages: if message.is_empty() {
                            Vec::new()
                        } else {
                            message.lines()
                                .map(|l| (true, l.to_string())).collect()
                        },
                        effects: Vec::new(),
                    },
                    Err(e) => commands::CommandResult {
                        success: false,
                        messages: vec![(false, e)],
                        effects: Vec::new(),
                    },
                };
            }
        }
        if !self.config().allow_cheats {
            let is_op = self.players.get(&addr)
                .map(|p| p.state.op).unwrap_or(false);
            if !is_op {
                return commands::CommandResult {
                    success: false,
                    messages: vec![(false,
                        "Cheats are disabled on this server                          (allow-cheats=false)".into())],
                    effects: Vec::new(),
                };
            }
        }
        let result = {
            let mut ctx = CmdCtx {
                game: self,
                sender: addr,
            };
            commands::execute_command(&mut ctx, command_line)
        };
        for effect in &result.effects {
            self.apply_command_effect(addr, effect.clone());
        }
        result
    }

    fn apply_command_effect(&mut self, sender: SocketAddr, effect: Effect) {
        match effect {
            Effect::Broadcast(text) => {
                self.broadcast(text_packet(&text, None), None, None);
            }
            Effect::Message { targets, text } => {
                for target in targets {
                    if let Some(addr) = self.addr_by_runtime(target as i64) {
                        if let Some(player) = self.players.get(&addr) {
                            player.send_packet(text_packet(&text, None));
                        }
                    }
                }
            }
            Effect::Teleport {
                target,
                position,
                yaw,
                pitch,
            } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    self.teleport(addr, position, yaw, pitch);
                }
            }
            Effect::ChangeDimension {
                target,
                dimension,
                position,
            } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    self.change_dimension(addr, dimension, position, false, None, None, 0);
                }
            }
            Effect::SetGamemode { target, mode } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    self.set_gamemode(addr, mode);
                }
            }
            Effect::Give { target, stack } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    let leftover = {
                        let player = self.players.get_mut(&addr).unwrap();
                        player.inv.add_to_inventory(&stack)
                    };
                    if leftover > 0 {
                        let mut rest = stack.clone();
                        rest.count = leftover;
                        self.drop_item(addr, rest, false);
                    }
                    self.sync_inventory(addr);
                }
            }
            Effect::DropItem { stack, position } => {
                let dim = self.players.get(&sender).map(|p| p.dimension).unwrap_or(0);
                self.spawn_item_entity(
                    stack,
                    [position.0 as f64, position.1 as f64, position.2 as f64],
                    [0.0, 0.0, 0.0],
                    10,
                    dim,
                );
            }
            Effect::ClearInventory {
                target,
                item,
                max_count,
                ..
            } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    if let Some(player) = self.players.get_mut(&addr) {
                        player.inv.clear_items(item.as_deref(), max_count);
                    }
                    self.sync_inventory(addr);
                }
            }
            Effect::Kill { target } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    self.kill_player(addr, None);
                } else {
                    // Mob target.
                    let ctx = self.tick_context();
                    for dim in 0..3 {
                        if let Some(mob) = self.dims[dim_idx(dim)]
                            .mobs
                            .iter_mut()
                            .find(|m| m.runtime_id == target as i64)
                        {
                            let events =
                                entities::kill_mob(mob, None, "command", &ctx);
                            for ev in events {
                                self.apply_entity_event(ev);
                            }
                            break;
                        }
                    }
                }
            }
            Effect::Damage {
                target,
                amount,
                cause,
            } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    self.damage_player(addr, amount as f64, &cause);
                } else {
                    self.apply_entity_event(EntityEvent::MobDamage {
                        target_id: target as i64,
                        amount: amount as f64,
                        source: None,
                        cause,
                        knockback: None,
                    });
                }
            }
            Effect::SetHealth { target, health } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    let player = self.players.get_mut(&addr).unwrap();
                    player.state.health = health;
                    if health > 0.0 {
                        player.dead = false;
                    }
                    player.sync_state();
                    let packets = vec![
                        set_health_packet(health.ceil()),
                        update_attributes_packet(&player.state),
                    ];
                    player.send_batch(packets);
                }
            }
            Effect::ApplyEffect {
                target,
                effect,
                amplifier,
                seconds,
                ..
            } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    self.apply_effect_player(addr, &effect, amplifier, seconds * 20);
                }
            }
            Effect::ClearEffects { target, effect } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    let player = self.players.get_mut(&addr).unwrap();
                    let removed: Vec<String> = match &effect {
                        Some(name) => {
                            if player.effects.remove(name).is_some() {
                                vec![name.clone()]
                            } else {
                                Vec::new()
                            }
                        }
                        None => player.effects.drain().map(|(k, _)| k).collect(),
                    };
                    player.sync_state();
                    let mut packets = Vec::new();
                    for name in removed {
                        if let Some(pkt) =
                            mob_effect_packet(&player.state, 3, &name, 0, false, 0)
                        {
                            packets.push(pkt);
                        }
                    }
                    packets.push(update_attributes_packet(&player.state));
                    player.send_batch(packets);
                }
            }
            Effect::EnchantHeld { .. } => {
                // No enchantment storage (matches Python partial).
            }
            Effect::SetXp { target, total } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    let player = self.players.get_mut(&addr).unwrap();
                    player.state.xp_total = total;
                    player.sync_state();
                    let pkt = update_attributes_packet(&player.state);
                    player.send_packet(pkt);
                }
            }
            Effect::SetAttribute {
                target,
                name,
                value,
            } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    let player = self.players.get_mut(&addr).unwrap();
                    player.state.attr_overrides.insert(name, value);
                    player.sync_state();
                    let pkt = update_attributes_packet(&player.state);
                    player.send_packet(pkt);
                }
            }
            Effect::AttributeModifier {
                target, modifier, ..
            } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    if let Some(player) = self.players.get_mut(&addr) {
                        player
                            .attr_modifiers
                            .insert(modifier.clone(), modifier);
                    }
                }
            }
            Effect::RemoveAttributeModifier { target, modifier } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    if let Some(player) = self.players.get_mut(&addr) {
                        player.attr_modifiers.remove(&modifier);
                    }
                }
            }
            Effect::SetItemSlot {
                target,
                slot,
                stack,
            } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    if let Some(player) = self.players.get_mut(&addr) {
                        player.inv.set_ref(slot, stack);
                    }
                    self.sync_inventory(addr);
                }
            }
            Effect::ModifyItem {
                target,
                slot,
                count,
                ..
            } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    if let Some(player) = self.players.get_mut(&addr) {
                        if let Some(count) = count {
                            let current = player.inv.get_ref(slot).cloned();
                            if let Some(mut stack) = current {
                                stack.count = count;
                                player.inv.set_ref(slot, Some(stack));
                            }
                        }
                    }
                    self.sync_inventory(addr);
                }
            }
            Effect::SetSpawnpoint {
                target,
                position,
                dimension,
            } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    if let Some(player) = self.players.get_mut(&addr) {
                        player.spawnpoint = Some(position);
                        player.spawnpoint_dimension = dimension;
                    }
                }
            }
            Effect::SetWorldSpawn { position } => {
                self.world_spawn = position;
                self.broadcast(set_spawn_position_packet(position), None, None);
            }
            Effect::SetTime { time_of_day } => {
                self.time_of_day = time_of_day.rem_euclid(24000);
                self.broadcast(set_time_packet(self.time_of_day), None, None);
            }
            Effect::SetWeather { weather, .. } => {
                if self.config().weather_enabled {
                    self.weather = weather;
                    self.last_weather_change = self.total_ticks;
                } else {
                    log_line("[weather] /weather refused:                               weather-enabled=false");
                }
            }
            Effect::SetDifficulty { difficulty } => {
                self.difficulty = difficulty;
                self.broadcast(
                    set_difficulty_packet(difficulty as u64),
                    None,
                    None,
                );
            }
            Effect::SetGameRule { rule, value } => {
                if let Some(entry) = self.gamerules.iter_mut().find(|(n, _)| *n == rule) {
                    entry.1 = value;
                } else {
                    self.gamerules.push((rule, value));
                }
                let pkt = game_rules_changed_packet(&self.gamerules);
                self.broadcast(pkt, None, None);
            }
            Effect::SetDefaultGamemode { mode } => {
                self.default_gamemode = mode;
            }
            Effect::SetIdleTimeout { minutes } => {
                self.idle_timeout_minutes = minutes;
            }
            Effect::BlocksChanged {
                dimension,
                positions,
            } => {
                // Resync changed blocks (cap broadcast size; big fills
                // resend chunks instead).
                if positions.len() > 4096 {
                    let mut chunks: HashSet<(i32, i32)> = HashSet::new();
                    for pos in &positions {
                        chunks.insert((pos.0.div_euclid(16), pos.2.div_euclid(16)));
                    }
                    self.resend_chunks(&chunks, dimension);
                } else {
                    let packets: Vec<Vec<u8>> = positions
                        .iter()
                        .map(|pos| {
                            update_block_packet(
                                pos.0,
                                pos.1,
                                pos.2,
                                self.world.block_runtime(pos.0, pos.1, pos.2, dimension),
                            )
                        })
                        .collect();
                    self.broadcast_batch(packets, None, Some(dimension));
                }
            }
            Effect::FillBiome {
                dimension,
                from,
                to,
                biome_id,
                ..
            } => {
                let (x0, x1) = (from.0.min(to.0), from.0.max(to.0));
                let (y0, y1) = (from.1.min(to.1), from.1.max(to.1));
                let (z0, z1) = (from.2.min(to.2), from.2.max(to.2));
                let mut chunks: HashSet<(i32, i32)> = HashSet::new();
                for x in x0..=x1 {
                    for y in y0..=y1 {
                        for z in z0..=z1 {
                            self.world.set_biome_override(x, y, z, dimension, biome_id);
                        }
                    }
                    for z in z0..=z1 {
                        chunks.insert((x.div_euclid(16), z.div_euclid(16)));
                    }
                }
                self.resend_chunks(&chunks, dimension);
            }
            Effect::Summon {
                kind,
                position,
                dimension,
            } => {
                self.spawn_mob(
                    &kind,
                    [position.0 as f64, position.1 as f64, position.2 as f64],
                    dimension,
                    false,
                    false,
                    None,
                    None,
                );
            }
            Effect::Title {
                targets,
                action,
                text,
                times,
            } => {
                let (fade_in, stay, fade_out) = times.unwrap_or((10, 70, 20));
                let title_type = match action.as_str() {
                    "title" => 2,
                    "subtitle" => 3,
                    "actionbar" => 4,
                    "clear" => 0,
                    "reset" => 1,
                    _ => 2,
                };
                let pkt = set_title_packet(title_type, &text, fade_in, stay, fade_out);
                for target in targets {
                    if let Some(addr) = self.addr_by_runtime(target as i64) {
                        if let Some(player) = self.players.get(&addr) {
                            player.send_packet(pkt.clone());
                        }
                    }
                }
            }
            Effect::PlaySound {
                targets,
                sound,
                position,
                volume,
                pitch,
            } => {
                for target in targets {
                    if let Some(addr) = self.addr_by_runtime(target as i64) {
                        let pos = position.unwrap_or_else(|| {
                            self.players
                                .get(&addr)
                                .map(|p| p.state.position)
                                .unwrap_or((0.0, 0.0, 0.0))
                        });
                        if let Some(player) = self.players.get(&addr) {
                            player.send_packet(play_sound_packet(
                                &sound, pos, volume, pitch,
                            ));
                        }
                    }
                }
            }
            Effect::StopSound { targets, sound } => {
                for target in targets {
                    if let Some(addr) = self.addr_by_runtime(target as i64) {
                        if let Some(player) = self.players.get(&addr) {
                            player.send_packet(stop_sound_packet(&sound, sound.is_empty()));
                        }
                    }
                }
            }
            Effect::Particle {
                name,
                position,
                ..
            } => {
                let dim = self.players.get(&sender).map(|p| p.dimension).unwrap_or(0);
                self.broadcast(
                    spawn_particle_effect_packet(&name, position),
                    None,
                    Some(dim),
                );
            }
            Effect::Kick { target, reason } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    self.disconnect(addr, &reason);
                }
            }
            Effect::Ban { name, reason } => {
                self.bans.insert(name.to_lowercase(), reason.clone());
                let addrs: Vec<SocketAddr> = self
                    .players
                    .values()
                    .filter(|p| p.username().eq_ignore_ascii_case(&name))
                    .map(|p| p.addr)
                    .collect();
                for addr in addrs {
                    self.disconnect(
                        addr,
                        &format!("You are banned from this server: {}", reason),
                    );
                }
            }
            Effect::BanIp { address, reason } => {
                self.ip_bans.insert(address.clone(), reason.clone());
                let addrs: Vec<SocketAddr> = self
                    .players
                    .values()
                    .filter(|p| p.addr.ip().to_string() == address)
                    .map(|p| p.addr)
                    .collect();
                for addr in addrs {
                    self.disconnect(
                        addr,
                        &format!("Your IP address is banned from this server: {}", reason),
                    );
                }
            }
            Effect::Pardon { name } => {
                self.bans.remove(&name.to_lowercase());
            }
            Effect::PardonIp { address } => {
                self.ip_bans.remove(&address);
            }
            Effect::SetOp { name, op } => {
                if op {
                    self.ops.insert(name.to_lowercase());
                } else {
                    self.ops.remove(&name.to_lowercase());
                }
                for player in self.players.values_mut() {
                    if player.username().eq_ignore_ascii_case(&name) {
                        player.state.op = op;
                        player.sync_state();
                        let pkt = update_abilities_packet(&player.state);
                        player.send_packet(pkt);
                    }
                }
            }
            Effect::Whitelist { action, name } => match action.as_str() {
                "on" => self.whitelist_enabled = true,
                "off" => self.whitelist_enabled = false,
                "add" => {
                    if let Some(name) = name {
                        self.whitelist.insert(name.to_lowercase());
                    }
                }
                "remove" => {
                    if let Some(name) = name {
                        self.whitelist.remove(&name.to_lowercase());
                    }
                }
                _ => {}
            },
            Effect::Tag {
                targets,
                action,
                name,
            } => {
                for target in targets {
                    if let Some(addr) = self.addr_by_runtime(target as i64) {
                        if let Some(player) = self.players.get_mut(&addr) {
                            if action == "add" {
                                player.tags.insert(name.clone());
                            } else if action == "remove" {
                                player.tags.remove(&name);
                            }
                        }
                    } else {
                        for dim in 0..3 {
                            if let Some(mob) = self.dims[dim_idx(dim)]
                                .mobs
                                .iter_mut()
                                .find(|m| m.runtime_id == target as i64)
                            {
                                if action == "add" {
                                    mob.tags.insert(name.clone());
                                } else if action == "remove" {
                                    mob.tags.remove(&name);
                                }
                            }
                        }
                    }
                }
            }
            Effect::Spectate {
                target,
                spectating,
            } => {
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    if let Some(player) = self.players.get_mut(&addr) {
                        player.spectating = spectating;
                    }
                }
            }
            Effect::Ride { rider, vehicle } => {
                if let Some(addr) = self.addr_by_runtime(rider as i64) {
                    if let Some(player) = self.players.get_mut(&addr) {
                        player.riding = vehicle.map(|v| v as i64);
                    }
                    let pkt = set_actor_link_packet(
                        rider as i64,
                        vehicle.map(|v| v as i64).unwrap_or(0),
                        if vehicle.is_some() { 1 } else { 0 },
                    );
                    self.broadcast(pkt, None, None);
                }
            }
            Effect::Transfer {
                targets,
                address,
                port,
            } => {
                for target in targets {
                    if let Some(addr) = self.addr_by_runtime(target as i64) {
                        if let Some(player) = self.players.get(&addr) {
                            player.send_packet(transfer_packet(&address, port));
                        }
                    }
                }
            }
            Effect::Scoreboard(effect) => self.apply_scoreboard_effect(effect),
            Effect::Team(effect) => self.apply_team_effect(effect),
            Effect::Bossbar(effect) => self.apply_bossbar_effect(effect),
            Effect::WorldBorder(border) => {
                self.worldborder = border;
            }
            Effect::Forceload { chunks, add } => {
                for chunk in chunks {
                    if add {
                        self.forceload_chunks.insert(chunk);
                    } else {
                        self.forceload_chunks.remove(&chunk);
                    }
                }
            }
            Effect::DataStorage {
                storage_id,
                pairs,
                remove,
            } => {
                if let Some(entry) = self
                    .storage_data
                    .iter_mut()
                    .find(|(id, _)| *id == storage_id)
                {
                    entry.1 = pairs;
                    if let Some(path) = remove {
                        entry.1.retain(|(p, _)| *p != path);
                    }
                } else {
                    self.storage_data.push((storage_id, pairs));
                }
            }
            Effect::DataEntity {
                target,
                field,
                value,
            } => {
                if field == "CustomName" {
                    if let Some(addr) = self.addr_by_runtime(target as i64) {
                        if let Some(player) = self.players.get_mut(&addr) {
                            player.display_name = value;
                        }
                    } else {
                        for dim in 0..3 {
                            if let Some(mob) = self.dims[dim_idx(dim)]
                                .mobs
                                .iter_mut()
                                .find(|m| m.runtime_id == target as i64)
                            {
                                mob.custom_name = value.clone();
                            }
                        }
                    }
                }
            }
            Effect::Advancement {
                targets,
                action,
                name,
            } => {
                for target in targets {
                    if let Some(addr) = self.addr_by_runtime(target as i64) {
                        if let Some(player) = self.players.get_mut(&addr) {
                            if action == "grant" {
                                player.advancements.insert(name.clone());
                            } else {
                                player.advancements.remove(&name);
                            }
                        }
                    }
                }
            }
            Effect::Recipe {
                targets,
                action,
                name,
            } => {
                for target in targets {
                    if let Some(addr) = self.addr_by_runtime(target as i64) {
                        if let Some(player) = self.players.get_mut(&addr) {
                            if action == "give" {
                                player.recipes.insert(name.clone());
                            } else {
                                player.recipes.remove(&name);
                            }
                        }
                    }
                }
            }
            Effect::ScheduleClear { function } => {
                self.scheduled.retain(|(_, f)| *f != function);
            }
            Effect::RandomReset { .. } | Effect::Debug { .. } => {}
            Effect::Tick(effect) => match effect {
                commands::TickEffect::Rate(rate) => self.tick_rate = rate,
                commands::TickEffect::Freeze(frozen) => self.tick_frozen = frozen,
                commands::TickEffect::Step(n) => self.tick_step_remaining = n,
                commands::TickEffect::Sprint(n) => self.tick_sprint_remaining = n,
            },
            Effect::SaveAll => {
                self.write_snapshot("save-all");
                self.last_autosave = Instant::now();
            }
            Effect::SetSaveEnabled { enabled } => {
                self.save_enabled = enabled;
            }
            Effect::Stop { .. } => {
                log_line("Stopping server");
                self.shared.stopping.store(true, Ordering::SeqCst);
            }
            Effect::Reload => {
                let summary = self.reload_config();
                self.broadcast(text_packet(&summary, None), None, None);
            }
            Effect::Timings { .. } => {}
        }
    }

    fn resend_chunks(&mut self, chunks: &HashSet<(i32, i32)>, dim: i32) {
        let keys: Vec<(i32, i32, i32)> =
            chunks.iter().map(|&(cx, cz)| (dim, cx, cz)).collect();
        let packets = self.world.chunk_packets_parallel(&keys);
        for player in self.players.values() {
            if player.spawned && player.dimension == dim {
                player.send_batch(packets.iter().map(|p| (**p).clone()).collect());
            }
        }
    }

    fn apply_scoreboard_effect(&mut self, effect: ScoreboardEffect) {
        match effect {
            ScoreboardEffect::AddObjective {
                name,
                criteria,
                display,
            } => {
                if !self.objectives.iter().any(|o| o.name == name) {
                    self.objectives.push(Objective {
                        name,
                        criteria,
                        display,
                    });
                }
            }
            ScoreboardEffect::RemoveObjective { name } => {
                self.objectives.retain(|o| o.name != name);
                self.scores.retain(|(o, _, _)| *o != name);
                self.score_display.retain(|(_, o)| *o != name);
                self.broadcast(remove_objective_packet(&name), None, None);
            }
            ScoreboardEffect::SetDisplay { slot, objective } => {
                self.score_display.retain(|(s, _)| *s != slot);
                if let Some(objective) = objective {
                    let display = self
                        .objectives
                        .iter()
                        .find(|o| o.name == objective)
                        .map(|o| o.display.clone())
                        .unwrap_or_else(|| objective.clone());
                    self.score_display.push((slot.clone(), objective.clone()));
                    self.broadcast(
                        set_display_objective_packet(&slot, &objective, &display, "dummy", 0),
                        None,
                        None,
                    );
                    // Send current scores for the objective.
                    let current: Vec<(String, String, i32)> = self
                        .scores
                        .iter()
                        .filter(|(o, _, _)| *o == objective)
                        .cloned()
                        .collect();
                    let entries: Vec<ScoreEntry> = current
                        .iter()
                        .map(|(o, holder, value)| ScoreEntry {
                            scoreboard_id: self.scoreboard_id(o, holder),
                            objective: o.clone(),
                            score: *value,
                            entry_type: 3,
                            value: ScoreValue::Name(holder.clone()),
                        })
                        .collect();
                    if !entries.is_empty() {
                        self.broadcast(set_score_packet(&entries, false), None, None);
                    }
                }
            }
            ScoreboardEffect::ModifyDisplayName { name, display } => {
                if let Some(objective) = self.objectives.iter_mut().find(|o| o.name == name) {
                    objective.display = display;
                }
            }
            ScoreboardEffect::SetScore {
                objective,
                holder,
                value,
            } => {
                if let Some(entry) = self
                    .scores
                    .iter_mut()
                    .find(|(o, h, _)| *o == objective && *h == holder)
                {
                    entry.2 = value;
                } else {
                    self.scores.push((objective.clone(), holder.clone(), value));
                }
                let id = self.scoreboard_id(&objective, &holder);
                self.broadcast(
                    set_score_packet(
                        &[ScoreEntry {
                            scoreboard_id: id,
                            objective,
                            score: value,
                            entry_type: 3,
                            value: ScoreValue::Name(holder),
                        }],
                        false,
                    ),
                    None,
                    None,
                );
            }
            ScoreboardEffect::ResetScore { objective, holder } => {
                self.scores
                    .retain(|(o, h, _)| !(*o == objective && *h == holder));
                let id = self.scoreboard_id(&objective, &holder);
                self.broadcast(
                    set_score_packet(
                        &[ScoreEntry {
                            scoreboard_id: id,
                            objective,
                            score: 0,
                            entry_type: 3,
                            value: ScoreValue::Name(holder),
                        }],
                        true,
                    ),
                    None,
                    None,
                );
            }
            ScoreboardEffect::EnableTrigger { objective, holder } => {
                for player in self.players.values_mut() {
                    if player.username() == holder {
                        player.trigger_enabled.insert(objective.clone());
                    }
                }
            }
        }
    }

    fn scoreboard_id(&mut self, objective: &str, holder: &str) -> i64 {
        let key = (objective.to_string(), holder.to_string());
        if let Some(id) = self.scoreboard_ids.get(&key) {
            return *id;
        }
        let id = self.next_scoreboard_id;
        self.next_scoreboard_id += 1;
        self.scoreboard_ids.insert(key, id);
        id
    }

    fn apply_team_effect(&mut self, effect: commands::TeamEffect) {
        match effect {
            commands::TeamEffect::Add { name, display } => {
                if !self.teams.iter().any(|t| t.name == name) {
                    self.teams.push(Team {
                        name,
                        display,
                        ..Team::default()
                    });
                }
            }
            commands::TeamEffect::Remove { name } => {
                self.teams.retain(|t| t.name != name);
                for player in self.players.values_mut() {
                    if player.team.as_deref() == Some(name.as_str()) {
                        player.team = None;
                    }
                }
            }
            commands::TeamEffect::Empty { name } => {
                if let Some(team) = self.teams.iter_mut().find(|t| t.name == name) {
                    team.members.clear();
                }
                for player in self.players.values_mut() {
                    if player.team.as_deref() == Some(name.as_str()) {
                        player.team = None;
                    }
                }
            }
            commands::TeamEffect::Join { name, targets } => {
                for target in targets {
                    if let Some(addr) = self.addr_by_runtime(target as i64) {
                        let username = self
                            .players
                            .get(&addr)
                            .map(|p| p.username().to_string())
                            .unwrap_or_default();
                        if let Some(player) = self.players.get_mut(&addr) {
                            player.team = Some(name.clone());
                        }
                        if let Some(team) = self.teams.iter_mut().find(|t| t.name == name) {
                            if !team.members.contains(&username) {
                                team.members.push(username);
                            }
                        }
                    }
                }
            }
            commands::TeamEffect::Leave { targets } => {
                for target in targets {
                    if let Some(addr) = self.addr_by_runtime(target as i64) {
                        if let Some(player) = self.players.get_mut(&addr) {
                            player.team = None;
                        }
                    }
                }
            }
            commands::TeamEffect::Modify {
                name,
                option,
                value,
            } => {
                if let Some(team) = self.teams.iter_mut().find(|t| t.name == name) {
                    match option.as_str() {
                        "displayName" => team.display = value,
                        "prefix" => team.prefix = value,
                        "suffix" => team.suffix = value,
                        "color" => team.color = value,
                        "friendlyFire" => team.friendly_fire = value == "true",
                        _ => {}
                    }
                }
            }
        }
    }

    fn apply_bossbar_effect(&mut self, effect: commands::BossbarEffect) {
        match effect {
            commands::BossbarEffect::Add { id, name, players } => {
                if !self.bossbars.iter().any(|b| b.id == id) {
                    self.bossbars.push(Bossbar {
                        id: id.clone(),
                        name: name.clone(),
                        value: 0,
                        max: 100,
                        color: 5,
                        overlay: 0,
                        visible: true,
                        players,
                    });
                }
                self.send_bossbar(&id, 0);
            }
            commands::BossbarEffect::Remove { id } => {
                self.send_bossbar(&id, 2);
                self.bossbars.retain(|b| b.id != id);
            }
            commands::BossbarEffect::Set { id, option, value } => {
                if let Some(bar) = self.bossbars.iter_mut().find(|b| b.id == id) {
                    match option.as_str() {
                        "name" => bar.name = value,
                        "value" => bar.value = value.parse().unwrap_or(bar.value),
                        "max" => bar.max = value.parse().unwrap_or(bar.max),
                        "color" => bar.color = value.parse().unwrap_or(bar.color),
                        "style" => bar.overlay = value.parse().unwrap_or(bar.overlay),
                        "visible" => bar.visible = value == "true",
                        "players" => {
                            bar.players =
                                value.split(',').map(|s| s.trim().to_string()).collect()
                        }
                        _ => {}
                    }
                }
                self.send_bossbar(&id, 1);
            }
        }
    }

    fn send_bossbar(&self, id: &str, event: u8) {
        let Some(bar) = self.bossbars.iter().find(|b| b.id == id) else {
            return;
        };
        let percent = if bar.max > 0 {
            bar.value as f32 / bar.max as f32
        } else {
            1.0
        };
        for player in self.players.values() {
            if !player.spawned {
                continue;
            }
            if !bar.players.is_empty()
                && !bar.players.iter().any(|n| n == player.username())
            {
                continue;
            }
            player.send_packet(boss_event_packet(
                player.runtime_id(),
                event,
                &bar.name,
                percent,
                bar.color,
                bar.overlay,
                player.runtime_id(),
            ));
        }
    }
}
