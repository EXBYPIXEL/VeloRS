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
use crate::containers::{self, ContainerKind, ContainerStore};
use crate::crafting::{self, RecipeKind};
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
    // Pumpkin parity: gzip the previous run's latest.log once per
    // process (console owns the rotation; see docs/CONSOLE_SPEC.md).
    if let Some(p) = &path {
        crate::console::prepare_log_file(p);
    }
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

/// Three-way log sink used by console::log / console::reply:
/// `desktop` (coloured, printed above the rustyline prompt),
/// `plain` (Android in-app log mirror), `file` (`[LEVEL] msg` for
/// logs/latest.log; empty = not a file-log event, e.g. replies).
pub fn log_sink(desktop: String, plain: String, file: String) {
    crate::console::print_desktop(&desktop);
    if !file.is_empty() {
        if let Some(cell) = LOG_FILE.get() {
            if let Ok(mut guard) = cell.write() {
                if let Some(f) = guard.as_mut() {
                    use std::io::Write;
                    let _ = writeln!(f, "{}", file);
                }
            }
        }
    }
    if let Ok(mut buf) = log_buffer().lock() {
        for line in plain.lines() {
            buf.push(line.to_string());
        }
        if buf.len() > 2000 {
            let excess = buf.len() - 2000;
            buf.drain(..excess);
        }
    }
}

/// Raw sink (already formatted): print + buffer + file, same text.
pub fn log_line_raw(msg: impl Into<String>) {
    let line = msg.into();
    log_sink(line.clone(), line.clone(), line);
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
        // Black-screen guard (0.6.1 real-client report): the column
        // height used for spawn can disagree with the assembled
        // chunk (density carving, tree/structure overlay), leaving
        // the camera inside a solid block — first frame renders,
        // then the screen goes black without a disconnect. Lift
        // spawn above the highest solid block in the actual chunk
        // column so feet/head are always in air.
        let (bx, bz) = (x.floor() as i32, z.floor() as i32);
        let mut safe_y = y as i32;
        for yy in (safe_y - 2)..=320 {
            let solid = |dy: i32| {
                crate::entities::is_solid_block_name(
                    &self.block_name(bx, dy, bz, 0))
            };
            if !solid(yy) && !solid(yy + 1) {
                safe_y = yy;
                break;
            }
        }
        (x as f32, safe_y as f32, z as f32)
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
pub fn start_server(mut config: Config) -> std::io::Result<ServerHandle> {
    let _ = registry();
    // Seed: manual level-seed pins the world; empty rolls/persists
    // a random seed in worlds/<level-name>/seed.txt.
    match config.resolve_world_seed() {
        Ok(msg) => log_line(format!("[world] {}", msg)),
        Err(e) => log_line(format!(
            "[!] cannot persist world seed: {} (using {})",
            e, config.world_seed)),
    }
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
    crate::console::configure(&config);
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
    /// Active raid (Horizon raid state machine in entities.rs,
    /// adapted LGPL-3.0-or-later; see NOTICE.md). Was previously
    /// never stored or ticked, so raids could not happen at all.
    raid: Option<entities::Raid>,
    raid_boss_shown: bool,
    /// Lingering potion clouds: (cloud, pos, effect, amplifier, ticks).
    clouds: Vec<(inventory::items::LingeringCloud, [f64; 3],
                 String, i32, i64)>,
}

/// A block container a player currently has open (server.rs-side
/// tracking; `Player` only knows the window id/type).
#[derive(Clone, Debug)]
struct OpenContainer {
    pos: containers::BlockPos,
    kind: ContainerKind,
    window_id: u8,
    /// Owner name for ender-chest contents.
    player_name: String,
}

/// One enchanting-table option as sent in PlayerEnchantOptions
/// (protocol 766, gophertunnel `protocol.EnchantmentOption`).
/// The client echoes `recipe_network_id` in a CraftRecipe stack
/// action when the option is clicked.
/// Enchants/name/damage/patterns riding alongside a container slot.
#[derive(Clone, Debug, Default)]
struct ContainerSideData {
    enchants: Vec<(String, i32)>,
    name: Option<String>,
    damage: i64,
    patterns: Vec<(String, u32)>,
}

#[derive(Clone, Debug)]
struct EnchantOptionState {
    /// XP levels required (also the lapis count, vanilla).
    cost: i32,
    enchants: Vec<(String, i32)>,
    recipe_network_id: u32,
}

struct Game {
    shared: Arc<Shared>,
    world: Arc<World>,
    players: HashMap<SocketAddr, Player>,
    /// Block entities / containers (chests, furnaces, hoppers, ...).
    containers: ContainerStore,
    open_containers: HashMap<SocketAddr, OpenContainer>,
    /// Container to open once the current window-close handshake acks.
    pending_open_container:
        HashMap<SocketAddr, (containers::BlockPos, ContainerKind)>,
    /// Enchanting options last sent to each player (option index ->
    /// cost/enchants/recipe network id), validated on selection.
    enchant_options: HashMap<SocketAddr, Vec<EnchantOptionState>>,
    /// Brewing stand fuel: brews remaining from the current blaze
    /// powder (vanilla 20 per powder; containers.rs does not track
    /// the counter, so the server owns it for ContainerSetData).
    brew_fuel: HashMap<containers::BlockPos, i32>,
    /// Custom item names (anvil rename) by stack id. ItemStack has
    /// no NBT field; names are re-emitted as display NBT in the
    /// inline InventorySlot packets built in this file.
    item_names: HashMap<i64, String>,
    /// Banner patterns (loom) by stack id: (pattern id, dye meta).
    banner_patterns: HashMap<i64, Vec<(String, u32)>>,
    /// Per-container-slot side data (enchants/name/damage/patterns)
    /// that containers::Stack cannot carry. Keyed by
    /// (player name for ender-chest isolation, container pos,
    /// view slot index). Captured when a stack moves into a
    /// container, injected back when it moves out, so an enchanted
    /// sword stored in a chest / put on an anvil keeps its enchants.
    container_side: HashMap<
        (String, containers::BlockPos, usize), ContainerSideData>,
    /// Loom pattern last selected per player (CraftLoom action).
    loom_pattern: HashMap<SocketAddr, String>,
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
    /// Delayed block-state resets (button un-press): (due tick, pos,
    /// dimension, state key). 0.6.1 item-interaction wiring.
    pending_block_resets: Vec<(u64, BlockPos, i32, String)>,
    /// Primed TNT: (explode tick, pos, dim). Fuse 80t, power 4.
    pending_explosions: Vec<(u64, [f64; 3], i32)>,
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
        // Pre-generate the spawn area in the background: density
        // generation is heavy enough on a phone that generating the
        // join chunks on demand left the client on the black
        // loading screen (fly buttons, no hotbar/joystick) long
        // after PLAYER_SPAWN. Warm packets are cached in World, so
        // the first join streams from cache.
        {
            let world = world.clone();
            let radius = cfg.view_distance.clamp(2, 10);
            let (scx, scz) = ((world_spawn.0 as i32).div_euclid(16),
                              (world_spawn.2 as i32).div_euclid(16));
            std::thread::Builder::new()
                .name("velors-warmup".into())
                .spawn(move || {
                    let t = std::time::Instant::now();
                    let mut keys = Vec::new();
                    for dx in -radius..=radius {
                        for dz in -radius..=radius {
                            if dx * dx + dz * dz <= radius * radius + radius {
                                keys.push((0, scx + dx, scz + dz));
                            }
                        }
                    }
                    keys.sort_by_key(|&(_, cx, cz)| {
                        (cx - scx) * (cx - scx) + (cz - scz) * (cz - scz)
                    });
                    let n = keys.len();
                    // Nearest-first in small batches so a player
                    // joining mid-warmup still gets spawn chunks
                    // from cache first.
                    for batch in keys.chunks(12) {
                        let _ = world.chunk_packets_parallel(batch);
                    }
                    log_line(format!(
                        "[warmup] spawn area ready: {n} chunks in {:?}",
                        t.elapsed()));
                })
                .ok();
        }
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
            pending_block_resets: Vec::new(),
            pending_explosions: Vec::new(),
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
            containers: {
                // Restore persisted block entities (written by
                // write_snapshot); missing file = fresh world.
                let path = cfg.data_dir.join("worlds")
                    .join(&cfg.level_name).join("containers.txt");
                match std::fs::read_to_string(&path) {
                    Ok(text) => {
                        let store = ContainerStore::deserialize(&text);
                        log_line(format!(
                            "[containers] restored {} block entities, \
                             {} ender chests from {}",
                            store.entities.len(), store.ender_chests.len(),
                            path.display()));
                        store
                    }
                    Err(_) => ContainerStore::new(),
                }
            },
            open_containers: HashMap::new(),
            pending_open_container: HashMap::new(),
            enchant_options: HashMap::new(),
            brew_fuel: HashMap::new(),
            item_names: HashMap::new(),
            banner_patterns: HashMap::new(),
            container_side: HashMap::new(),
            loom_pattern: HashMap::new(),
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
                    self.on_block_replaced(
                        (get("x"), get("y"), get("z")), dim, block);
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
        crate::console::configure(&fresh);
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
        // Persist block entities alongside the snapshot so chest /
        // furnace contents survive restarts (loaded in Game::new).
        if std::fs::create_dir_all(&dir).is_ok() {
            let _ = std::fs::write(
                dir.join("containers.txt"), self.containers.serialize());
        }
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
        self.dismount_vehicle(addr, false);
        self.forget_open_container(addr);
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
                    } else if interact.action == 3 {
                        // Leave vehicle.
                        self.dismount_vehicle(addr, true);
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
        let _ = &names;
        // Black-screen fix (permanent, EXBY testD/E 2026-12-15):
        // heavy packets AvailableCommands (~94KB), CreativeContent
        // (~35KB), PlayerList (~19KB skin) and CraftingData (~115KB)
        // are NOT in the pre-spawn burst; they are sent stepwise
        // after PLAYER_SPAWN, one every ~3s (tick_join_packets).
        // Packet contents were proven fine; the simultaneous burst
        // during join left the phone client on the black screen.
        let mut packets = vec![
            start_game_packet(state, &world),
            available_actor_identifiers_packet(),
            biome_definition_list_packet(),
            update_attributes_packet(state),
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
            // Heavy join packets stepwise after spawn (testE):
            // AvailableCommands, CreativeContent, PlayerList (own
            // skin), CraftingData — one every ~3s.
            player.join_step = Some(0);
            player.join_next_at =
                Some(Instant::now() + Duration::from_secs(3));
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
        // Re-send the newcomer's own PlayerList entry to themselves.
        // The pre-spawn copy goes out before PLAYER_SPAWN, while the
        // local player entity does not exist yet, and the client
        // then keeps the default skin until the pause menu reloads
        // it. SetLocalPlayerAsInitialized is the first moment the
        // local player is guaranteed to exist. (No AddPlayer to
        // self: the local player is created by StartGame.)
        // While the staggered join packets are still pending, the
        // PlayerList step sends the own-skin entry; an extra copy
        // here would re-create the burst. After the steps finish
        // this resend keeps the skin fix.
        if self.players.get(&addr)
            .map(|p| p.join_step.is_none()).unwrap_or(false)
        {
            if let Some(player) = self.players.get(&addr) {
                player.send_packet(newcomer_packets[0].clone());
            }
        }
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
                .map(|p| p.state.gamemode != 0 || p.gliding)
                .unwrap_or(true);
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
        // Elytra: jump while airborne with elytra on chest starts
        // gliding; landing stops it (tick_world glide step).
        if auth_flag(flags, FLAG_START_JUMPING) {
            if let Some(player) = self.players.get_mut(&addr) {
                let elytra = player.inv.armor.get(1)
                    .and_then(|s| s.as_ref())
                    .map(|s| s.name.as_str())
                    == Some("minecraft:elytra");
                if elytra && !player.state.on_ground
                    && !player.state.flying
                {
                    player.gliding = true;
                }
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

        // Riding a boat/minecart: capture steering input, sneak
        // dismounts, and the vehicle tick owns the position
        // (client-predicted vehicle movement is not trusted).
        let riding = self.players.get(&addr)
            .map(|p| p.riding.is_some()).unwrap_or(false);
        if riding {
            if auth_flag(flags, FLAG_START_SNEAKING) {
                self.dismount_vehicle(addr, true);
            } else {
                let f = |flag: u32| {
                    if auth_flag(flags, flag) { 1.0f32 } else { 0.0 }
                };
                let mut fwd = f(FLAG_UP) - f(FLAG_DOWN);
                let mut strafe = f(FLAG_RIGHT) - f(FLAG_LEFT);
                if fwd == 0.0 && strafe == 0.0 {
                    fwd = inp.move_vec.1;
                    strafe = -inp.move_vec.0;
                }
                if let Some(player) = self.players.get_mut(&addr) {
                    player.vehicle_input = (
                        fwd.clamp(-1.0, 1.0),
                        strafe.clamp(-1.0, 1.0));
                    player.state.last_auth_tick = inp.tick;
                    player.last_auth_tick = inp.tick;
                    player.last_auth_time = Some(Instant::now());
                }
                self.handle_auth_tail(addr, &inp);
                return;
            }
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
            // Station actions embedded in auth input: packets.rs
            // collapsed them to Noop (recipe id / loom pattern
            // lost), but rename filter strings survive, and
            // grindstone/loom need no id. Enchant option choice
            // needs the recipe id, which only the standalone
            // ItemStackRequest packet path preserves.
            let raw = raw_from_parsed(&request);
            if raw.special().is_some()
                && self.handle_station_request(addr, &raw)
            {
                // handled
            } else {
                self.apply_stack_requests(addr, &[request]);
            }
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
        // Station actions first, parsed raw (recipe ids, loom
        // pattern, grindstone field order — see worker-D block).
        let mut handled_ids: Vec<i64> = Vec::new();
        if let Some(raw_requests) = parse_raw_stack_requests(payload) {
            for raw in &raw_requests {
                if raw.special().is_some()
                    && self.handle_station_request(addr, raw)
                {
                    handled_ids.push(raw.request_id);
                }
            }
            if handled_ids.len() == raw_requests.len()
                && !handled_ids.is_empty()
            {
                return;
            }
        }
        match parse_item_stack_request(payload) {
            Ok(requests) => {
                let rest: Vec<StackRequest> = requests.into_iter()
                    .filter(|r| !handled_ids.contains(&r.request_id))
                    .collect();
                if !rest.is_empty() {
                    self.apply_stack_requests(addr, &rest);
                }
            }
            Err(e) => {
                if handled_ids.is_empty() {
                    log_line(format!(
                        "[stack-req] unparseable packet ({})", e));
                    self.sync_inventory(addr);
                }
            }
        }
    }

    fn apply_stack_requests(&mut self, addr: SocketAddr, requests: &[StackRequest]) {
        // Requests touching the open container (or the crafting
        // output preview) go through the unified container path;
        // pure player-inventory requests keep the inventory.rs path.
        let mut entry_bytes: Vec<Vec<u8>> = Vec::new();
        let mut drops: Vec<(ItemStack, bool)> = Vec::new();
        let mut container_touched = false;
        let held_dirty;
        {
            if !self.players.contains_key(&addr) {
                return;
            }
            if let Some(player) = self.players.get_mut(&addr) {
                player.inv.held_dirty = false;
            }
            for request in requests {
                let touches_container = request.actions.iter().any(|a| {
                    match a {
                        StackAction::Move { src, dst, .. } =>
                            self.is_container_side(addr, *src)
                                || self.is_container_side(addr, *dst),
                        StackAction::Swap { src, dst } =>
                            self.is_container_side(addr, *src)
                                || self.is_container_side(addr, *dst),
                        StackAction::Drop { src, .. }
                        | StackAction::Destroy { src, .. } =>
                            self.is_container_side(addr, *src),
                        _ => false,
                    }
                });
                if touches_container {
                    container_touched = true;
                    let (bytes, d) =
                        self.apply_container_stack_request(addr, request);
                    entry_bytes.push(bytes);
                    drops.extend(d);
                } else if let Some(player) = self.players.get_mut(&addr) {
                    let outcome = player.inv.apply_stack_request(request);
                    for note in &outcome.notes {
                        log_line(format!(
                            "[stack-req] {} {}", player.username(), note));
                    }
                    drops.extend(outcome.drops);
                    entry_bytes.push(
                        stack_response_entry_bytes(&outcome.response));
                }
            }
            let player = self.players.get_mut(&addr).unwrap();
            held_dirty = player.inv.held_dirty || container_touched;
            player.inv.held_dirty = false;
            player.sync_state();
        }
        if let Some(player) = self.players.get(&addr) {
            let mut w = Writer::new();
            w.packet(PK_ITEM_STACK_RESPONSE);
            w.varuint(entry_bytes.len() as u64);
            for bytes in &entry_bytes {
                w.bytes(bytes);
            }
            player.send_packet(w.finish());
            if held_dirty {
                let p = self.players.get_mut(&addr).unwrap();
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
        // 2x2 inventory crafting preview (container 14): ingredient
        // moves are player-side requests, so without this the
        // result slot never refreshed outside a crafting table.
        if self.open_containers.get(&addr).is_none() {
            let grid = self.craft_grid(addr, None);
            let out = crafting::match_grid(&grid)
                .map(|(_, o)| ItemStack::new(o.name, o.count, o.meta));
            if let Some(player) = self.players.get(&addr) {
                player.send_packet(inventory_slot_packet(
                    WINDOW_ID_UI, 0, out.as_ref(), 14));
            }
        }
        let (equipment, dim) = {
            let player = self.players.get_mut(&addr).unwrap();
            player.sync_state();
            (mob_equipment_packet(&player.state), player.dimension)
        };
        self.broadcast(equipment, Some(addr), Some(dim));
        if container_touched {
            // Refresh contents + result preview for the viewer and
            // any other viewers of the same container.
            let pos = self.open_containers.get(&addr).map(|o| o.pos);
            if let Some(pos) = pos {
                let viewers: Vec<SocketAddr> = self.open_containers
                    .iter()
                    .filter(|(_, o)| o.pos == pos)
                    .map(|(a, _)| *a)
                    .collect();
                for viewer in viewers {
                    self.sync_container(viewer);
                }
            }
        }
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
        // Legacy normal transaction against an open block container:
        // actions whose window is the container window set container
        // slots directly (inventory.rs would misread them as player
        // inventory slots); the rest delegate to inventory.rs.
        if txn.transaction_type == 0 {
            if let Some(open) = self.open_containers.get(&addr).cloned() {
                let touches = txn.actions.iter().any(|a| {
                    a.window == Some(open.window_id as i64)
                });
                if touches {
                    let mut drops = Vec::new();
                    for action in &txn.actions {
                        if action.window == Some(open.window_id as i64)
                            && matches!(action.source, 0 | 99999)
                        {
                            let idx = action.slot as usize;
                            let valid = action.new_item.as_ref()
                                .map(|s| s.count
                                    <= max_stack_size(&s.name))
                                .unwrap_or(true);
                            if valid {
                                self.container_set(
                                    &open, idx, action.new_item.clone());
                            }
                        } else if let Some(player) =
                            self.players.get_mut(&addr)
                        {
                            let out = player.inv.apply_legacy_actions(
                                std::slice::from_ref(action), None);
                            drops.extend(out.drops);
                        }
                    }
                    for stack in drops {
                        self.drop_item(addr, stack, false);
                    }
                    self.sync_inventory(addr);
                    self.sync_container(addr);
                    if txn.request_id != 0 {
                        self.send_legacy_response(
                            addr, txn.request_id, &txn.changed_slots);
                    }
                    return;
                }
            }
        }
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
    //
    // Block containers (containers.rs) wired to the wire protocol:
    // ContainerOpen carries the REAL block position (packets::
    // container_open_packet hardcodes 0,0,0, so it is built here),
    // InventoryContent carries the container's stacks, and slot
    // transactions (ItemStackRequest + legacy InventoryTransaction)
    // are applied against the open container + player inventory.
    // Chest-family slots use the dynamic container id (63) with a
    // position-derived dynamic id, echoed back in stack responses.

    /// Window type for ContainerOpen (gophertunnel ContainerType*;
    /// containers::ContainerKind::window_type lacks the last two).
    fn container_window_type(kind: ContainerKind) -> i32 {
        match kind {
            ContainerKind::DecoratedPot => 35,
            ContainerKind::Crafter => 36,
            _ => kind.window_type(),
        }
    }

    /// Primary FullContainerName id for InventoryContent.
    fn container_name_id(kind: ContainerKind) -> u8 {
        match kind {
            ContainerKind::Barrel => 58,
            ContainerKind::ShulkerBox => 30,
            ContainerKind::Crafter => 62,
            ContainerKind::Furnace => 25,       // furnace_ingredient
            ContainerKind::BlastFurnace => 45,  // blast_furnace_ingredient
            ContainerKind::Smoker => 46,        // smoker_ingredient
            ContainerKind::BrewingStand => 10,  // brewing_result
            ContainerKind::EnchantingTable => 22,
            ContainerKind::Anvil => 0,
            ContainerKind::SmithingTable => 3,
            ContainerKind::Grindstone => 50,
            ContainerKind::Stonecutter => 53,
            ContainerKind::CartographyTable => 55,
            ContainerKind::Loom => 41,
            ContainerKind::Beacon => 8,
            ContainerKind::CraftingTable => 13, // crafting_input
            // chest / trapped / ender / hopper / dispenser / dropper /
            // lectern / jukebox / decorated pot: dynamic container.
            _ => 63,
        }
    }

    fn container_dynamic_id(pos: containers::BlockPos) -> u32 {
        let mut h: u32 = 0x9e37_79b9;
        for v in [pos.dimension, pos.x, pos.y, pos.z] {
            h = (h ^ v as u32).wrapping_mul(0x85eb_ca6b);
            h ^= h >> 13;
        }
        h.max(1)
    }

    /// Deterministic stack id for a container slot, so InventoryContent
    /// and ItemStackResponse agree (containers::Stack has no stack_id).
    fn container_stack_id(
        pos: containers::BlockPos,
        slot: usize,
        stack: &containers::Stack,
    ) -> i64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |b: u8| {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        for v in [pos.dimension, pos.x, pos.y, pos.z, slot as i32,
                  stack.count, stack.meta as i32] {
            for b in v.to_le_bytes() { mix(b); }
        }
        for b in stack.name.bytes() { mix(b); }
        (h & 0x3fff_ffff_ffff) as i64 + 1
    }

    fn cstack_to_item(
        pos: containers::BlockPos,
        slot: usize,
        stack: &containers::Stack,
    ) -> ItemStack {
        ItemStack::with_id(
            stack.name.clone(), stack.count, stack.meta,
            Self::container_stack_id(pos, slot, stack))
    }

    fn item_to_cstack(stack: &ItemStack) -> containers::Stack {
        containers::Stack {
            name: stack.name.clone(),
            count: stack.count,
            meta: stack.meta,
        }
    }

    /// ContainerOpen with the real block position.
    fn container_open_at_packet(
        window_id: u8,
        window_type: i32,
        pos: containers::BlockPos,
        runtime_id: i64,
    ) -> Vec<u8> {
        let mut w = Writer::new();
        w.packet(PK_CONTAINER_OPEN);
        w.u8(window_id);
        w.u8(window_type as u8);
        w.block_pos(pos.x, pos.y, pos.z);
        w.varint(runtime_id);
        w.finish()
    }

    /// InventoryContent for an open container (dynamic id included
    /// for chest-family containers).
    fn container_content_packet(
        window_id: u8,
        stacks: &[Option<ItemStack>],
        kind: ContainerKind,
        pos: containers::BlockPos,
    ) -> Vec<u8> {
        let mut w = Writer::new();
        w.packet(PK_INVENTORY_CONTENT);
        w.varuint(window_id as u64);
        w.varuint(stacks.len() as u64);
        for stack in stacks {
            w.bytes(&item_wrapper_bytes(stack.as_ref()));
        }
        let name_id = Self::container_name_id(kind);
        w.u8(name_id);
        if name_id == 63 {
            w.u8(1); // dynamic id present
            w.le32(Self::container_dynamic_id(pos));
        } else {
            w.u8(0);
        }
        w.bytes(&item_wrapper_bytes(None)); // storage item
        w.finish()
    }

    /// Full slot view of an open container (double chest = 54,
    /// ender chest = the player's per-player store).
    fn container_view(&mut self, open: &OpenContainer)
        -> Vec<Option<ItemStack>>
    {
        let raw: Vec<Option<containers::Stack>> = match open.kind {
            ContainerKind::EnderChest => self.containers
                .ender_slots(&open.player_name).clone(),
            ContainerKind::Chest | ContainerKind::TrappedChest => {
                self.containers.try_pair_chest(open.pos);
                self.containers.chest_slots(&open.pos)
            }
            _ => self.containers.get(&open.pos)
                .map(|e| e.slots.clone())
                .unwrap_or_else(|| vec![None; open.kind.slot_count()]),
        };
        raw.iter().enumerate().map(|(i, s)| {
            s.as_ref().filter(|s| !s.is_empty())
                .map(|s| Self::cstack_to_item(open.pos, i, s))
        }).collect()
    }

    fn container_get(&mut self, open: &OpenContainer, idx: usize)
        -> Option<ItemStack>
    {
        self.container_view(open).into_iter().nth(idx).flatten()
    }

    fn container_set(
        &mut self,
        open: &OpenContainer,
        idx: usize,
        stack: Option<ItemStack>,
    ) -> bool {
        let value = stack.as_ref()
            .filter(|s| s.count > 0)
            .map(Self::item_to_cstack);
        match open.kind {
            ContainerKind::EnderChest => {
                let slots = self.containers.ender_slots(&open.player_name);
                match slots.get_mut(idx) {
                    Some(cell) => { *cell = value; true }
                    None => false,
                }
            }
            ContainerKind::Chest | ContainerKind::TrappedChest
                if idx >= 27 =>
            {
                let partner = self.containers.get(&open.pos)
                    .and_then(|e| e.paired_with);
                match partner {
                    Some(p) => match self.containers.get_mut(&p) {
                        Some(e) => match e.slots.get_mut(idx - 27) {
                            Some(cell) => {
                                *cell = value;
                                e.dirty = true;
                                true
                            }
                            None => false,
                        },
                        None => false,
                    },
                    None => false,
                }
            }
            _ => {
                let e = self.containers.get_or_create(open.kind, open.pos);
                match e.slots.get_mut(idx) {
                    Some(cell) => {
                        *cell = value;
                        e.dirty = true;
                        true
                    }
                    None => false,
                }
            }
        }
    }

    /// Send the open container's current contents (+ result preview
    /// for crafting/smithing/stonecutter) to its viewer.
    fn sync_container(&mut self, addr: SocketAddr) {
        let Some(open) = self.open_containers.get(&addr).cloned() else {
            return;
        };
        let view = self.container_view(&open);
        let mut packets = vec![Self::container_content_packet(
            open.window_id, &view, open.kind, open.pos)];
        let preview = match open.kind {
            ContainerKind::CraftingTable | ContainerKind::Crafter =>
                self.craft_output(Some(&open)).map(|s| (14u8, s)),
            ContainerKind::SmithingTable =>
                self.smithing_output(&open).map(|s| (5u8, s)),
            ContainerKind::Stonecutter =>
                self.stonecut_output(&open).map(|s| (54u8, s)),
            _ => None,
        };
        // Always send the preview slot, even when empty: sending
        // only Some(..) left a stale result icon after the last
        // ingredient was removed (0.6.1 preview fix).
        let preview_id = match open.kind {
            ContainerKind::CraftingTable | ContainerKind::Crafter =>
                Some(14u8),
            ContainerKind::SmithingTable => Some(5u8),
            ContainerKind::Stonecutter => Some(54u8),
            _ => None,
        };
        if let Some(container_id) = preview_id {
            let stack = preview.as_ref().map(|(_, s)| s);
            packets.push(inventory_slot_packet(
                open.window_id as u64, 0, stack, container_id));
        }
        // Anvil/grindstone/loom/cartography result preview, with
        // NBT so enchants/rename/pattern render in the preview.
        if let Some(preview_id) = Self::station_preview_id(open.kind) {
            let output = self.station_output(addr, &open, None, None);
            let (stack, side) = match &output {
                Some(o) => (Some(&o.stack), o.side.clone()),
                None => (None, ContainerSideData::default()),
            };
            packets.push(inventory_slot_nbt_packet(
                open.window_id as u64, 0, preview_id, stack, &side));
        }
        // Furnace/brewing progress bars.
        packets.extend(self.container_data_packets(&open));
        if let Some(player) = self.players.get(&addr) {
            player.send_batch(packets);
        }
        // Enchanting options follow every input change.
        if open.kind == ContainerKind::EnchantingTable {
            self.sync_enchant_options(addr);
        }
    }

    /// Forget a player's open container (viewer count--).
    fn forget_open_container(&mut self, addr: SocketAddr) {
        if let Some(open) = self.open_containers.remove(&addr) {
            if let Some(e) = self.containers.get_mut(&open.pos) {
                e.viewers = e.viewers.saturating_sub(1);
            }
        }
        self.pending_open_container.remove(&addr);
    }

    /// Open a block container for a player. If another window is
    /// open, close it first and open after the close ack (same
    /// handshake as open_main_inventory).
    fn open_container(
        &mut self,
        addr: SocketAddr,
        pos: BlockPos,
        dim: i32,
        kind: ContainerKind,
    ) -> bool {
        let cpos = containers::BlockPos::new(dim, pos.0, pos.1, pos.2);
        let (pending_close, current) = match self.players.get(&addr) {
            Some(p) => (p.pending_close_window_id.is_some(),
                        p.current_window_id),
            None => return false,
        };
        if pending_close {
            self.pending_open_container.insert(addr, (cpos, kind));
            return true;
        }
        if current.is_some() {
            self.pending_open_container.insert(addr, (cpos, kind));
            self.close_current_window(addr);
            // close_current_window clears pending_open_container via
            // forget_open_container; restore the queued open.
            self.pending_open_container.insert(addr, (cpos, kind));
            return true;
        }
        self.do_open_container(addr, cpos, kind)
    }

    fn do_open_container(
        &mut self,
        addr: SocketAddr,
        cpos: containers::BlockPos,
        kind: ContainerKind,
    ) -> bool {
        // Materialise the block entity (worldgen containers have no
        // entity until first opened/placed).
        self.containers.get_or_create(kind, cpos);
        if matches!(kind, ContainerKind::Chest
                    | ContainerKind::TrappedChest) {
            self.containers.try_pair_chest(cpos);
        }
        if let Some(e) = self.containers.get_mut(&cpos) {
            e.viewers += 1;
        }
        let window_type = Self::container_window_type(kind);
        let (window_id, player_name, runtime_id) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return false;
            };
            player.next_window_id =
                ((player.next_window_id as u16 + 1) % 100).max(1) as u8;
            let window_id = player.next_window_id;
            player.current_window_id = Some(window_id);
            player.current_window_type = window_type;
            (window_id, player.username().to_string(),
             player.runtime_id())
        };
        self.open_containers.insert(addr, OpenContainer {
            pos: cpos, kind, window_id, player_name,
        });
        let pkt = Self::container_open_at_packet(
            window_id, window_type, cpos, runtime_id);
        if let Some(player) = self.players.get(&addr) {
            player.send_packet(pkt);
        }
        self.sync_inventory(addr);
        self.sync_container(addr);
        true
    }

    /// Per-tick container logic: furnaces (crafting cook/fuel),
    /// brewing stands, hoppers (containers::tick_all), campfire
    /// cooking, lit-block swaps, content refresh for viewers
    /// whose container changed, and ContainerSetData progress
    /// bars (furnace smelt/flame, brewing bubbles/fuel) sent to
    /// viewers every tick while values move.
    fn tick_containers(&mut self) {
        if self.containers.entities.is_empty() {
            return;
        }
        // Brewing fuel bookkeeping: snapshot ingredient counts so
        // a completed brew (ingredient consumed by tick_all) can
        // decrement the 20-brews-per-blaze-powder counter.
        let brew_before: Vec<(containers::BlockPos, i32)> = self
            .containers.entities.values()
            .filter(|e| e.kind == ContainerKind::BrewingStand)
            .map(|e| (e.pos, e.slots.get(3)
                .and_then(|s| s.as_ref())
                .map(|s| s.count).unwrap_or(0)))
            .collect();
        let cook = |kind: ContainerKind, input: &str| {
            let rk = match kind {
                ContainerKind::Furnace => RecipeKind::Smelting,
                ContainerKind::BlastFurnace => RecipeKind::Blasting,
                ContainerKind::Smoker => RecipeKind::Smoking,
                _ => return None,
            };
            crafting::cook_result(rk, input)
                .map(|r| (r.output.name.clone(), r.cook_ticks, r.xp))
        };
        let lit_changed = self.containers.tick_all(
            &cook, &crafting::fuel_ticks, &|n| max_stack_size(n));
        for cpos in lit_changed {
            let (name, runtime) =
                self.world.block(cpos.x, cpos.y, cpos.z, cpos.dimension);
            let lit = self.containers.get(&cpos)
                .map(|e| e.is_lit()).unwrap_or(false);
            let new_name = match (name.as_str(), lit) {
                ("minecraft:furnace", true) => "minecraft:lit_furnace",
                ("minecraft:lit_furnace", false) => "minecraft:furnace",
                ("minecraft:blast_furnace", true) =>
                    "minecraft:lit_blast_furnace",
                ("minecraft:lit_blast_furnace", false) =>
                    "minecraft:blast_furnace",
                ("minecraft:smoker", true) => "minecraft:lit_smoker",
                ("minecraft:lit_smoker", false) => "minecraft:smoker",
                _ => continue,
            };
            // Preserve facing etc. from the current block state.
            let states: Vec<(String, StateValue)> = registry()
                .by_hash.get(&runtime)
                .and_then(|(n, i)| registry().block(n).map(|d| {
                    d.state_keys.iter().cloned()
                        .zip(d.states[*i].iter().cloned())
                        .collect::<Vec<_>>()
                }))
                .unwrap_or_default();
            let new_runtime = registry().runtime_id(new_name, &states);
            self.set_block_broadcast(
                (cpos.x, cpos.y, cpos.z), cpos.dimension,
                new_name, new_runtime);
        }
        // Campfire cooking (not in containers::tick_all): shared
        // 600-tick timer, one item per slot per cycle.
        let campfires: Vec<containers::BlockPos> = self.containers
            .entities.values()
            .filter(|e| e.kind == ContainerKind::Campfire)
            .map(|e| e.pos)
            .collect();
        for cpos in campfires {
            let done: Vec<String> = {
                let Some(e) = self.containers.get_mut(&cpos) else {
                    continue;
                };
                let cookable = e.slots.iter().flatten().any(|s| {
                    crafting::cook_result(RecipeKind::Campfire, &s.name)
                        .is_some()
                });
                if !cookable {
                    e.cook_progress = 0;
                    continue;
                }
                e.cook_progress += 1;
                if e.cook_progress < 600 {
                    continue;
                }
                e.cook_progress = 0;
                let mut done: Vec<(usize, String)> = Vec::new();
                for (i, slot) in e.slots.iter().enumerate() {
                    if let Some(s) = slot {
                        if let Some(r) = crafting::cook_result(
                            RecipeKind::Campfire, &s.name)
                        {
                            done.push((i, r.output.name.clone()));
                        }
                    }
                }
                let mut outs = Vec::new();
                for (i, out) in done {
                    e.take_slot(i, 1);
                    outs.push(out);
                }
                outs
            };
            for out in done {
                // Cooked food pops off the campfire (vanilla).
                self.spawn_item_entity(
                    ItemStack::new(out, 1, 0),
                    [cpos.x as f64 + 0.5, cpos.y as f64 + 0.5,
                     cpos.z as f64 + 0.5],
                    [0.0, 0.1, 0.0], 10, cpos.dimension);
            }
        }
        // Refresh viewers of containers whose contents changed
        // (furnace finished, hopper moved an item, ...).
        let dirty: Vec<containers::BlockPos> = self.containers
            .entities.values()
            .filter(|e| e.dirty)
            .map(|e| e.pos)
            .collect();
        if !dirty.is_empty() {
            for cpos in &dirty {
                if let Some(e) = self.containers.get_mut(cpos) {
                    e.dirty = false;
                }
            }
            let viewers: Vec<SocketAddr> = self.open_containers
                .iter()
                .filter(|(_, o)| dirty.contains(&o.pos)
                    || self.containers.get(&o.pos)
                        .and_then(|e| e.paired_with)
                        .map(|p| dirty.contains(&p)).unwrap_or(false))
                .map(|(a, _)| *a)
                .collect();
            for addr in viewers {
                self.sync_container(addr);
            }
        }
        // Brewing fuel: a completed brew consumed one ingredient;
        // count it against the blaze powder (20 brews each,
        // vanilla), consuming the powder when the counter empties.
        for (cpos, before) in brew_before {
            let after = self.containers.get(&cpos)
                .and_then(|e| e.slots.get(3).cloned().flatten())
                .map(|s| s.count).unwrap_or(0);
            if after < before {
                let left = self.brew_fuel.get(&cpos).copied()
                    .unwrap_or(20) - 1;
                if left <= 0 {
                    if let Some(e) = self.containers.get_mut(&cpos) {
                        e.take_slot(4, 1);
                        e.dirty = true;
                    }
                    self.brew_fuel.remove(&cpos);
                } else {
                    self.brew_fuel.insert(cpos, left);
                }
            }
        }
        // Progress bars: ContainerSetData to furnace/brewing
        // viewers every tick (values move every tick while lit).
        let progress_viewers: Vec<SocketAddr> = self.open_containers
            .iter()
            .filter(|(_, o)| matches!(
                o.kind,
                ContainerKind::Furnace
                    | ContainerKind::BlastFurnace
                    | ContainerKind::Smoker
                    | ContainerKind::BrewingStand))
            .map(|(a, _)| *a)
            .collect();
        for addr in progress_viewers {
            if let Some(open) =
                self.open_containers.get(&addr).cloned()
            {
                let packets = self.container_data_packets(&open);
                if let Some(player) = self.players.get(&addr) {
                    player.send_batch(packets);
                }
            }
        }
    }

    // -- container slot transactions -------------------------------------
    //
    // ItemStackRequest actions that reference the open container
    // (or the crafting output preview) are applied here against a
    // unified player-inventory + container slot space; everything
    // else keeps going through inventory::apply_stack_request.

    /// Crafting grid stacks (3x3 table/crafter, else 2x2 inventory).
    fn craft_grid(&mut self, addr: SocketAddr,
                  open: Option<&OpenContainer>)
        -> Vec<Option<crafting::Stack>>
    {
        let items: Vec<Option<ItemStack>> = match open {
            Some(o) if matches!(o.kind, ContainerKind::CraftingTable
                                 | ContainerKind::Crafter) =>
                self.container_view(o),
            _ => self.players.get(&addr)
                .map(|p| p.inv.crafting.clone())
                .unwrap_or_else(|| vec![None; 4]),
        };
        items.iter().map(|s| s.as_ref().map(|s| crafting::Stack {
            name: s.name.clone(), count: s.count, meta: s.meta,
        })).collect()
    }

    fn craft_output(&mut self, open: Option<&OpenContainer>)
        -> Option<ItemStack>
    {
        // Address-less variant for sync_container preview: table
        // grids only (2x2 preview needs the player, handled in
        // unified_get via craft_grid).
        let open = open?;
        let grid = self.craft_grid(SocketAddr::from(([0, 0, 0, 0], 0)),
                                   Some(open));
        crafting::match_grid(&grid)
            .map(|(_, out)| ItemStack::new(out.name, out.count, out.meta))
    }

    fn smithing_output(&mut self, open: &OpenContainer)
        -> Option<ItemStack>
    {
        let view = self.container_view(open);
        let name = |i: usize| view.get(i).and_then(|s| s.as_ref())
            .map(|s| s.name.clone());
        let (t, b, a) = (name(0)?, name(1)?, name(2)?);
        crafting::smithing_result(&t, &b, &a)
            .map(|r| ItemStack::new(
                r.output.name.clone(), r.output.count, r.output.meta))
    }

    fn stonecut_output(&mut self, open: &OpenContainer)
        -> Option<ItemStack>
    {
        let input = self.container_get(open, 0)?;
        crafting::stonecut_results(&input.name).first()
            .map(|r| ItemStack::new(
                r.output.name.clone(), r.output.count, r.output.meta))
    }

    /// Translate a client container_id/slot to an open-container
    /// slot index. None = player-side slot (inventory.rs handles).
    /// Some(None) = result-preview slot (read-only, computed).
    fn container_slot_index(
        kind: ContainerKind,
        container_id: u8,
        slot: u8,
    ) -> Option<Option<usize>> {
        let slot = slot as usize;
        let real = |i: usize| Some(Some(i));
        match container_id {
            // Player-side containers (inventory::resolve_slot).
            6 | 12 | 28 | 29 | 34 | 59 | 60 => None,
            15..=21 | 64..=66 => None, // recipe book grids
            13 => {
                // crafting_input: table grid when a table is open,
                // else the 2x2 inventory grid (player-side).
                if matches!(kind, ContainerKind::CraftingTable
                            | ContainerKind::Crafter) {
                    if slot < 9 {
                        real(slot)
                    } else if (32..=40).contains(&slot) {
                        real(slot - 32)
                    } else {
                        Some(None)
                    }
                } else {
                    None
                }
            }
            14 => Some(None), // crafting_output_preview
            // Furnace family: ingredient/fuel/result.
            25 | 45 | 46 => real(0),
            24 => real(1),
            26 => real(2),
            // Brewing: result bottles 0-2, ingredient, fuel.
            10 => real(slot.min(2)),
            9 => real(3),
            11 => real(4),
            // Enchanting input/material.
            22 => real(0),
            23 => real(1),
            // Anvil input/material, result preview.
            0 => real(0),
            1 => real(1),
            2 => Some(None),
            // Smithing template/input/material, result preview.
            61 => real(0),
            3 => real(1),
            4 => real(2),
            5 => Some(None),
            // Grindstone input/additional, preview.
            50 => real(0),
            51 => real(1),
            52 => Some(None),
            // Stonecutter input, preview.
            53 => real(0),
            54 => Some(None),
            // Cartography input/additional, preview.
            55 => real(0),
            56 => real(1),
            57 => Some(None),
            // Loom input/dye/material, preview.
            41 => real(0),
            42 => real(1),
            43 => real(2),
            44 => Some(None),
            // Beacon payment.
            8 => real(0),
            // Barrel / shulker / crafter / dynamic (chest family):
            // slot is the container slot index directly.
            58 | 30 | 62 | 63 => real(slot),
            // Anything else unresolvable while a container is open
            // is treated as a direct container slot.
            _ => real(slot),
        }
    }

    /// Is this SlotInfo container-side for the player's open
    /// container (or a crafting-output take with no container)?
    fn is_container_side(
        &self,
        addr: SocketAddr,
        info: SlotInfo,
    ) -> bool {
        if info.container_id == 14 {
            return true; // crafting output preview (2x2 or table)
        }
        match self.open_containers.get(&addr) {
            Some(open) => Self::container_slot_index(
                open.kind, info.container_id, info.slot).is_some(),
            None => false,
        }
    }

    fn unified_get(
        &mut self,
        addr: SocketAddr,
        open: Option<&OpenContainer>,
        info: SlotInfo,
    ) -> Option<ItemStack> {
        if info.container_id == 14 {
            let grid = self.craft_grid(addr, open);
            return crafting::match_grid(&grid).map(|(_, out)| {
                ItemStack::new(out.name, out.count, out.meta)
            });
        }
        if let Some(open) = open {
            if let Some(mapped) = Self::container_slot_index(
                open.kind, info.container_id, info.slot)
            {
                return match mapped {
                    Some(idx) => {
                        let stack = self.container_get(open, idx);
                        // Register side data under the handed-out
                        // stack id so moving it back to the player
                        // restores enchants/rename/damage/patterns.
                        if let Some(stack) = &stack {
                            self.inject_side(addr, open, idx, stack);
                        }
                        stack
                    }
                    None => match info.container_id {
                        5 => self.smithing_output(open),
                        54 => self.stonecut_output(open),
                        // Anvil 2 / grindstone 52 / loom 44 /
                        // cartography 57 result previews.
                        2 | 52 | 44 | 57 => self
                            .station_output(addr, open, None, None)
                            .map(|o| o.stack),
                        _ => None,
                    },
                };
            }
        }
        self.players.get(&addr)
            .and_then(|p| p.inv.get_slot(info.container_id, info.slot))
            .cloned()
    }

    fn unified_set(
        &mut self,
        addr: SocketAddr,
        open: Option<&OpenContainer>,
        info: SlotInfo,
        stack: Option<ItemStack>,
    ) -> bool {
        if info.container_id == 14 {
            return false; // output preview is read-only
        }
        if let Some(open) = open {
            if let Some(mapped) = Self::container_slot_index(
                open.kind, info.container_id, info.slot)
            {
                return match mapped {
                    Some(idx) => {
                        // Preserve enchants/rename/damage/patterns
                        // the container stack itself cannot hold.
                        self.capture_side(
                            addr, open, idx, stack.as_ref());
                        self.container_set(open, idx, stack)
                    }
                    None => false, // preview slot
                };
            }
        }
        // Player-side delivery: restore side data recorded under
        // the stack id the container handed out.
        match self.players.get_mut(&addr) {
            Some(p) => p.inv.set_slot(info.container_id, info.slot, stack),
            None => false,
        }
    }

    /// Take crafted/smithed/stonecut output into `dst`, consuming
    /// the inputs. Returns items delivered (0 = cannot).
    fn take_result_output(
        &mut self,
        addr: SocketAddr,
        open: Option<&OpenContainer>,
        src: SlotInfo,
        dst: SlotInfo,
        count: i32,
    ) -> i32 {
        // Anvil/grindstone/loom/cartography preview take (the
        // CraftRecipeOptional/Grindstone/Loom action path is
        // handle_station_request; this covers plain moves).
        if matches!(src.container_id, 2 | 52 | 44 | 57) {
            let Some(open) = open else { return 0 };
            let Some(output) =
                self.station_output(addr, open, None, None)
            else {
                return 0;
            };
            let gamemode = self.players.get(&addr)
                .map(|p| p.state.gamemode).unwrap_or(0);
            if gamemode != 1
                && (output.xp_cost >= 40
                    || self.xp_level(addr) < output.xp_cost as i64)
            {
                return 0;
            }
            self.consume_station_inputs(open, output.consumed);
            self.deduct_xp_levels(addr, output.xp_cost);
            let delivered = self.deliver_output(
                addr, Some(open), dst, &output);
            if output.xp_gain > 0 {
                let (pos, dim) = self.players.get(&addr)
                    .map(|p| (p.state.position, p.dimension))
                    .unwrap_or(((0.0, 64.0, 0.0), 0));
                self.spawn_xp_orbs(
                    [pos.0 as f64, pos.1 as f64 + 0.5, pos.2 as f64],
                    output.xp_gain, dim);
            }
            if open.kind == ContainerKind::Anvil {
                self.degrade_anvil(open);
            }
            if let Some(stack) = delivered {
                let n = stack.count;
                self.send_output_nbt_slot(addr, dst, &stack,
                                          &output.side);
                return n;
            }
            return 0;
        }
        let mut delivered = 0;
        // crafting_preview caps repeat crafts to what the grid can
        // actually produce (shift-click / recipe book).
        let max_crafts = if src.container_id == 14 {
            let grid = self.craft_grid(addr, open);
            crafting::crafting_preview(&grid)
                .map(|(_, _, times)| times).unwrap_or(0)
        } else {
            64
        };
        // Repeat crafts while the client asked for more than one
        // output stack (shift-click sends one request per craft
        // usually; cap the loop regardless).
        for _ in 0..max_crafts.min(64) {
            if delivered >= count.max(1) && delivered > 0 {
                break;
            }
            let Some(output) = self.unified_get(addr, open, src) else {
                break;
            };
            let dst_stack = self.unified_get(addr, open, dst);
            let room = max_stack_size(&output.name)
                - dst_stack.as_ref().map(|d| d.count).unwrap_or(0);
            if room < output.count {
                break;
            }
            if let Some(d) = &dst_stack {
                if !d.same_item(&output) {
                    break;
                }
            }
            // Consume inputs.
            match src.container_id {
                14 => {
                    let mut grid = self.craft_grid(addr, open);
                    let Some((recipe, _)) =
                        crafting::match_grid(&grid) else { break };
                    let recipe = recipe.clone();
                    let remainders =
                        crafting::consume_grid(&mut grid, &recipe);
                    // Write the grid back.
                    match open {
                        Some(o) if matches!(
                            o.kind, ContainerKind::CraftingTable
                            | ContainerKind::Crafter) => {
                            for (i, cell) in grid.iter().enumerate() {
                                self.container_set(o, i, cell.as_ref()
                                    .map(|s| ItemStack::new(
                                        s.name.clone(), s.count, s.meta)));
                            }
                        }
                        _ => {
                            if let Some(p) = self.players.get_mut(&addr) {
                                for (i, cell) in grid.iter().enumerate() {
                                    if i < p.inv.crafting.len() {
                                        p.inv.crafting[i] =
                                            cell.as_ref().map(|s| {
                                                ItemStack::new(
                                                    s.name.clone(),
                                                    s.count, s.meta)
                                            });
                                    }
                                }
                            }
                        }
                    }
                    for rem in remainders {
                        let stack = ItemStack::new(
                            rem.name, rem.count, rem.meta);
                        let leftover = self.players.get_mut(&addr)
                            .map(|p| p.inv.add_to_inventory(&stack))
                            .unwrap_or(stack.count);
                        if leftover > 0 {
                            self.drop_item(addr, ItemStack::new(
                                stack.name.clone(), leftover, stack.meta),
                                false);
                        }
                    }
                }
                5 => {
                    // Smithing: template + base + addition, one each.
                    let Some(o) = open else { break };
                    for i in 0..3 {
                        if let Some(mut s) = self.container_get(o, i) {
                            s.count -= 1;
                            self.container_set(o, i,
                                (s.count > 0).then_some(s));
                        }
                    }
                }
                54 => {
                    let Some(o) = open else { break };
                    if let Some(mut s) = self.container_get(o, 0) {
                        s.count -= 1;
                        self.container_set(o, 0,
                            (s.count > 0).then_some(s));
                    }
                }
                _ => break,
            }
            // Deliver output to dst.
            let new_dst = match dst_stack {
                Some(mut d) => {
                    d.count += output.count;
                    d
                }
                None => output.clone(),
            };
            if !self.unified_set(addr, open, dst, Some(new_dst)) {
                break;
            }
            delivered += output.count;
        }
        delivered
    }

    /// Apply one ItemStackRequest that touches the open container
    /// (or crafting output). Builds the ItemStackResponse entry
    /// bytes directly so dynamic container ids are echoed.
    fn apply_container_stack_request(
        &mut self,
        addr: SocketAddr,
        request: &StackRequest,
    ) -> (Vec<u8>, Vec<(ItemStack, bool)>) {
        let open = self.open_containers.get(&addr).cloned();
        let mut touched: Vec<(u8, Option<[u8; 4]>, u8)> = Vec::new();
        let mut drops: Vec<(ItemStack, bool)> = Vec::new();
        let touch = |touched: &mut Vec<(u8, Option<[u8; 4]>, u8)>,
                         info: SlotInfo| {
            let key = (info.container_id, info.dynamic_id, info.slot);
            if !touched.contains(&key) {
                touched.push(key);
            }
        };
        for action in &request.actions {
            match action {
                StackAction::Move { count, src, dst, .. } => {
                    let (count, src, dst) =
                        (*count as i32, *src, *dst);
                    touch(&mut touched, src);
                    touch(&mut touched, dst);
                    // Result-preview take (crafting/smithing/stone).
                    let src_is_preview = src.container_id == 14
                        || open.as_ref().map(|o| {
                            matches!(Self::container_slot_index(
                                o.kind, src.container_id, src.slot),
                                Some(None))
                        }).unwrap_or(false);
                    if src_is_preview {
                        self.take_result_output(
                            addr, open.as_ref(), src, dst, count);
                        continue;
                    }
                    let Some(src_stack) =
                        self.unified_get(addr, open.as_ref(), src)
                    else { continue };
                    if count <= 0 {
                        continue;
                    }
                    let dst_stack =
                        self.unified_get(addr, open.as_ref(), dst);
                    if let Some(d) = &dst_stack {
                        if !d.same_item(&src_stack) {
                            if count >= src_stack.count {
                                // Click-swap expressed as a place.
                                self.unified_set(addr, open.as_ref(),
                                    src, Some(d.clone()));
                                self.unified_set(addr, open.as_ref(),
                                    dst, Some(src_stack.clone()));
                            }
                            continue;
                        }
                    }
                    let room = max_stack_size(&src_stack.name)
                        - dst_stack.as_ref().map(|d| d.count)
                            .unwrap_or(0);
                    let moved = count.min(src_stack.count).min(room);
                    if moved <= 0 {
                        continue;
                    }
                    let new_dst = match dst_stack {
                        Some(mut d) => { d.count += moved; d }
                        None => src_stack.clone_count(moved),
                    };
                    if !self.unified_set(
                        addr, open.as_ref(), dst, Some(new_dst))
                    {
                        continue;
                    }
                    let mut new_src = src_stack.clone();
                    new_src.count -= moved;
                    self.unified_set(addr, open.as_ref(), src,
                        (new_src.count > 0).then_some(new_src));
                }
                StackAction::Swap { src, dst } => {
                    let (a, b) = (*src, *dst);
                    touch(&mut touched, a);
                    touch(&mut touched, b);
                    let stack_a =
                        self.unified_get(addr, open.as_ref(), a);
                    let stack_b =
                        self.unified_get(addr, open.as_ref(), b);
                    self.unified_set(addr, open.as_ref(), a, stack_b);
                    self.unified_set(addr, open.as_ref(), b, stack_a);
                }
                StackAction::Drop { count, src, randomly } => {
                    touch(&mut touched, *src);
                    if let Some(stack) =
                        self.unified_get(addr, open.as_ref(), *src)
                    {
                        let dropped =
                            (*count as i32).min(stack.count);
                        if dropped > 0 {
                            drops.push((
                                stack.clone_count(dropped), *randomly));
                            let mut rest = stack.clone();
                            rest.count -= dropped;
                            self.unified_set(addr, open.as_ref(), *src,
                                (rest.count > 0).then_some(rest));
                        }
                    }
                }
                StackAction::Destroy { count, src, .. } => {
                    touch(&mut touched, *src);
                    if let Some(mut stack) =
                        self.unified_get(addr, open.as_ref(), *src)
                    {
                        stack.count -= *count as i32;
                        self.unified_set(addr, open.as_ref(), *src,
                            (stack.count > 0).then_some(stack));
                    }
                }
                // Creative create / mine-block / craft-recipe etc.:
                // delegate to the inventory implementation.
                other => {
                    if let Some(player) = self.players.get_mut(&addr) {
                        let (_, _, d) = player.inv
                            .apply_stack_actions(std::slice::from_ref(other));
                        drops.extend(d);
                    }
                }
            }
        }
        // Response entry: confirm touched slots with final
        // count/stack-id (dynamic container ids echoed verbatim).
        let mut containers_out:
            Vec<(u8, Option<[u8; 4]>, Vec<(u8, u8, i64)>)> = Vec::new();
        for (container_id, dynamic_id, slot) in &touched {
            if inventory::is_created_container(*container_id) {
                continue;
            }
            let info = SlotInfo {
                container_id: *container_id,
                slot: *slot,
                stack_id: 0,
                dynamic_id: *dynamic_id,
            };
            let stack = self.unified_get(addr, open.as_ref(), info);
            let entry = match containers_out.iter_mut().find(|(c, d, _)| {
                c == container_id && d == dynamic_id
            }) {
                Some(e) => e,
                None => {
                    containers_out.push(
                        (*container_id, *dynamic_id, Vec::new()));
                    containers_out.last_mut().unwrap()
                }
            };
            if entry.2.iter().any(|(s, _, _)| s == slot) {
                continue;
            }
            entry.2.push((
                *slot,
                stack.as_ref().map(|s| s.count as u8).unwrap_or(0),
                stack.as_ref().map(|s| s.stack_id).unwrap_or(0),
            ));
        }
        let mut w = Writer::new();
        w.u8(0); // result OK
        w.varint(request.request_id);
        w.varuint(containers_out.len() as u64);
        for (container_id, dynamic_id, slots) in &containers_out {
            w.u8(*container_id);
            match dynamic_id {
                Some(bytes) => { w.u8(1); w.bytes(bytes); }
                None => { w.u8(0); }
            }
            w.varuint(slots.len() as u64);
            for (slot, count, stack_id) in slots {
                w.u8(*slot);
                w.u8(*slot);
                w.u8(*count);
                w.varint(*stack_id);
                w.string("");
                w.string("");
                w.varint(0); // damage
            }
        }
        (w.finish(), drops)
    }

    /// Vanilla: closing a crafting table returns the grid items.
    fn evacuate_table_grid(&mut self, addr: SocketAddr) -> Vec<ItemStack> {
        let Some(open) = self.open_containers.get(&addr).cloned() else {
            return Vec::new();
        };
        if !matches!(open.kind, ContainerKind::CraftingTable
                      | ContainerKind::Crafter) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for i in 0..9 {
            if let Some(stack) = self.container_get(&open, i) {
                self.container_set(&open, i, None);
                out.push(stack);
            }
        }
        out
    }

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
            let grid = self.evacuate_table_grid(addr);
            self.forget_open_container(addr);
            for stack in grid {
                self.drop_item(addr, stack, false);
            }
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
        let grid = self.evacuate_table_grid(addr);
        self.forget_open_container(addr);
        for stack in grid {
            self.drop_item(addr, stack, false);
        }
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
        // Container closed by the client: forget it (table grid
        // items return to the world, vanilla-style).
        let grid = self.evacuate_table_grid(addr);
        let pending_container = self.pending_open_container
            .get(&addr).copied();
        self.forget_open_container(addr);
        for stack in grid {
            self.drop_item(addr, stack, false);
        }
        self.sync_inventory(addr);
        if reopen {
            self.open_main_inventory(addr);
        } else if let Some((cpos, kind)) = pending_container {
            self.do_open_container(addr, cpos, kind);
        }
    }
}

// ---------------------------------------------------------------------------
// Worker D: station previews (anvil/grindstone/loom/cartography),
// enchanting options, ContainerSetData progress bars, vehicle
// physics/riding, painting/frame attachment, player fire state,
// container-content drops on block removal.
//
// Packet ids / layouts verified against gophertunnel v1.43.0
// (protocol 766) in tools/gopath module cache:
//   ContainerSetData   0x33  packet/container_set_data.go
//   PlayerEnchantOptions 0x92 packet/player_enchant_options.go
//   AddPainting        0x16  packet/add_painting.go
//   SetActorLink       0x29  packet/set_actor_link.go + entity_link.go
//   ItemStackRequest actions protocol/item_stack.go
// Behaviour references: PocketMine-MP (Furnace/BrewingStand tile
// syncData properties, Painting facing data, anvil/grindstone/
// loom/cartography inventories), PowerNukkitX, Paper (enchanting
// level formula, grindstone XP, boat/minecart physics constants).
// packets.rs is owned by another worker, so these packets are
// built inline here.
// ---------------------------------------------------------------------------

const PK_CONTAINER_SET_DATA: u64 = 0x33;
const PK_PLAYER_ENCHANT_OPTIONS: u64 = 0x92;
const PK_ADD_PAINTING: u64 = 0x16;

/// ContainerSetData (766): window id u8, property varint32,
/// value varint32. Furnace properties (PocketMine
/// ContainerSetDataPacket): 0 smelt progress ticks, 1 remaining
/// fuel ticks, 2 max fuel ticks, 3 stored XP, 4 fuel aux.
/// Brewing: 0 brew ticks left, 1 fuel amount (brews left),
/// 2 fuel total.
fn container_set_data_packet(window_id: u8, key: i32, value: i32)
    -> Vec<u8>
{
    let mut w = Writer::new();
    w.packet(PK_CONTAINER_SET_DATA);
    w.u8(window_id);
    w.varint(key as i64);
    w.varint(value as i64);
    w.finish()
}

/// SetActorLink (766) with correct immediate/rider-initiated
/// flags (packets::set_actor_link_packet hardcodes immediate=true,
/// which is the dismount form). Link type: 0 remove, 1 rider
/// (controlling, minecart/boat driver), 2 passenger (boat rear).
fn set_actor_link_packet_d(
    vehicle_id: i64,
    rider_id: i64,
    link_type: u8,
    immediate: bool,
) -> Vec<u8> {
    let mut w = Writer::new();
    w.packet(PK_SET_ACTOR_LINK);
    w.varint(vehicle_id);
    w.varint(rider_id);
    w.u8(link_type);
    w.bool(immediate);
    w.bool(true); // rider initiated
    w.lef32(0.0); // vehicle angular velocity
    w.finish()
}

/// AddPainting (766): unique id varint64, runtime id varuint64,
/// position vec3, direction varint32 (0 south, 1 west, 2 north,
/// 3 east — PocketMine Painting::FACING_TO_DATA), title string.
/// SetActorData for a mob (frame rotation / attach face updates).
fn mob_data_packet(mob: &Mob) -> Vec<u8> {
    let mut w = Writer::new();
    w.packet(PK_SET_ACTOR_DATA);
    w.varuint(mob.runtime_id as u64);
    w.bytes(&entities::mob_metadata_bytes(mob));
    w.varuint(0);
    w.varuint(0);
    w.varuint(0);
    w.finish()
}

fn add_painting_packet(mob: &Mob) -> Vec<u8> {
    let direction = match mob.attached_face {
        3 => 0, // south
        4 => 1, // west
        2 => 2, // north
        5 => 3, // east
        _ => 0,
    };
    let title = if mob.motive.is_empty() {
        "Kebab"
    } else {
        mob.motive.as_str()
    };
    let mut w = Writer::new();
    w.packet(PK_ADD_PAINTING);
    w.varint(mob.runtime_id);
    w.varuint(mob.runtime_id as u64);
    w.vec3(mob.position[0] as f32, mob.position[1] as f32,
           mob.position[2] as f32);
    w.varint(direction);
    w.string(title);
    w.finish()
}

// -- item NBT (enchants / custom name / banner patterns / damage) --
//
// packets::write_stack_extra always emits empty extra data, so
// enchanted/renamed/patterned items rendered plain. The inline
// builders below emit real ItemStackExtraData per gophertunnel
// Writer.Item: extra = [lei16 -1, u8 version 1, LE NBT compound,
// u32 can-place count, u32 can-destroy count, shield tick?],
// sent as a varuint-length byte string after the wrapper fields.

fn nbt_name(out: &mut Vec<u8>, name: &str) {
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(name.as_bytes());
}

/// LE NBT compound for a stack's side data, or None when plain.
fn stack_nbt_bytes(
    enchants: &[(String, i32)],
    custom_name: Option<&str>,
    patterns: &[(String, u32)],
    damage: i64,
) -> Option<Vec<u8>> {
    if enchants.is_empty() && custom_name.is_none()
        && patterns.is_empty() && damage <= 0
    {
        return None;
    }
    let mut out = vec![0x0A, 0x00, 0x00]; // compound, root name ""
    if !enchants.is_empty() {
        out.push(0x09); // list
        nbt_name(&mut out, "ench");
        out.push(0x0A); // of compounds
        out.extend_from_slice(&(enchants.len() as i32).to_le_bytes());
        for (name, level) in enchants {
            if let Some(id) =
                inventory::gameplay::enchant_id(name)
            {
                out.push(0x02); // short
                nbt_name(&mut out, "id");
                out.extend_from_slice(&(id as i16).to_le_bytes());
                out.push(0x02);
                nbt_name(&mut out, "lvl");
                out.extend_from_slice(
                    &(*level as i16).to_le_bytes());
                out.push(0x00);
            }
        }
    }
    if let Some(name) = custom_name {
        out.push(0x0A);
        nbt_name(&mut out, "display");
        out.push(0x08); // string
        nbt_name(&mut out, "Name");
        nbt_name(&mut out, name);
        out.push(0x00);
    }
    if !patterns.is_empty() {
        out.push(0x09);
        nbt_name(&mut out, "Patterns");
        out.push(0x0A);
        out.extend_from_slice(&(patterns.len() as i32).to_le_bytes());
        for (pattern, color) in patterns {
            out.push(0x08);
            nbt_name(&mut out, "Pattern");
            nbt_name(&mut out, pattern);
            out.push(0x03); // int
            nbt_name(&mut out, "Color");
            out.extend_from_slice(&(*color as i32).to_le_bytes());
            out.push(0x00);
        }
    }
    if damage > 0 {
        out.push(0x03);
        nbt_name(&mut out, "Damage");
        out.extend_from_slice(&(damage as i32).to_le_bytes());
    }
    out.push(0x00);
    Some(out)
}

/// ItemStackWrapper bytes with real NBT extra data.
fn item_wrapper_nbt_bytes(
    stack: Option<&ItemStack>,
    enchants: &[(String, i32)],
    custom_name: Option<&str>,
    patterns: &[(String, u32)],
    damage: i64,
) -> Vec<u8> {
    let mut w = Writer::new();
    let Some(s) = stack.filter(|s| s.count > 0) else {
        w.varint(0);
        return w.finish();
    };
    w.varint(s.numeric_id() as i64);
    w.le16(s.count.min(0xFFFF) as u16);
    w.varuint(s.meta as u64);
    w.bool(s.stack_id != 0);
    if s.stack_id != 0 {
        w.varint(s.stack_id);
    }
    w.varint(block_runtime_id_for_item(&s.name) as i64);
    let mut extra = Vec::new();
    match stack_nbt_bytes(enchants, custom_name, patterns, damage) {
        Some(nbt) => {
            extra.extend_from_slice(&(-1i16).to_le_bytes());
            extra.push(1); // NBT version
            extra.extend_from_slice(&nbt);
        }
        None => extra.extend_from_slice(&0i16.to_le_bytes()),
    }
    extra.extend_from_slice(&0u32.to_le_bytes()); // can place on
    extra.extend_from_slice(&0u32.to_le_bytes()); // can destroy
    if s.name == "minecraft:shield" {
        extra.extend_from_slice(&0i64.to_le_bytes());
    }
    w.varuint(extra.len() as u64);
    w.bytes(&extra);
    w.finish()
}

/// InventorySlot packet carrying NBT side data (preview slots and
/// station outputs, so enchants/rename/pattern actually render).
fn inventory_slot_nbt_packet(
    window_id: u64,
    slot: u64,
    container_id: u8,
    stack: Option<&ItemStack>,
    side: &ContainerSideData,
) -> Vec<u8> {
    let mut w = Writer::new();
    w.packet(PK_INVENTORY_SLOT);
    w.varuint(window_id);
    w.varuint(slot);
    w.bytes(&full_container_name(container_id));
    w.bytes(&item_wrapper_bytes(None)); // storage item
    w.bytes(&item_wrapper_nbt_bytes(
        stack, &side.enchants, side.name.as_deref(),
        &side.patterns, side.damage));
    w.finish()
}

/// Result of an anvil/grindstone/loom/cartography operation.
#[derive(Clone, Debug)]
struct StationOutput {
    stack: ItemStack,
    side: ContainerSideData,
    /// Items consumed from input slots 0, 1, 2.
    consumed: [i32; 3],
    /// XP levels charged (anvil/cartography rename).
    xp_cost: i32,
    /// XP points granted as orbs (grindstone disenchant).
    xp_gain: i32,
}

/// Repair material for a gear item (vanilla anvil unit repair).
fn repair_material(item: &str) -> Option<&'static str> {
    let short = item.rsplit(':').next().unwrap_or(item);
    let mat = short.split('_').next().unwrap_or("");
    Some(match mat {
        "wooden" => "minecraft:oak_planks",
        "stone" => "minecraft:cobblestone",
        "iron" | "chainmail" => "minecraft:iron_ingot",
        "golden" => "minecraft:gold_ingot",
        "diamond" => "minecraft:diamond",
        "netherite" => "minecraft:netherite_ingot",
        "leather" => "minecraft:leather",
        "turtle" => "minecraft:scute",
        _ => return None,
    })
}

fn is_banner(name: &str) -> bool {
    name == "minecraft:banner" || name.ends_with("_banner")
}

/// Dye item -> Bedrock dye colour id (banner pattern Color).
fn dye_color(name: &str, meta: u32) -> Option<u32> {
    let short = name.rsplit(':').next().unwrap_or(name);
    let color = match short {
        "white_dye" | "bone_meal" => 0,
        "orange_dye" => 1,
        "magenta_dye" => 2,
        "light_blue_dye" => 3,
        "yellow_dye" | "dandelion_yellow" => 4,
        "lime_dye" => 5,
        "pink_dye" => 6,
        "gray_dye" => 7,
        "light_gray_dye" | "silver_dye" => 8,
        "cyan_dye" => 9,
        "purple_dye" => 10,
        "blue_dye" | "lapis_lazuli" => 11,
        "brown_dye" | "cocoa_beans" => 12,
        "green_dye" | "cactus_green" => 13,
        "red_dye" | "rose_red" => 14,
        "black_dye" | "ink_sac" => 15,
        "dye" => meta, // legacy meta dye
        _ => return None,
    };
    Some(color)
}

/// Special loom pattern items (vanilla: not consumed).
fn loom_pattern_item(name: &str) -> Option<&'static str> {
    Some(match name.rsplit(':').next().unwrap_or(name) {
        "creeper_charge_banner_pattern" => "creeper",
        "skull_charge_banner_pattern" => "skull",
        "flower_charge_banner_pattern" => "flower",
        "mojang_banner_pattern" => "mojang",
        "globe_banner_pattern" => "globe",
        "piglin_banner_pattern" => "piglin",
        "flow_banner_pattern" => "flow",
        "guster_banner_pattern" => "guster",
        _ => return None,
    })
}

const LOOM_PATTERNS: &[&str] = &[
    "border", "bricks", "circle", "creeper", "cross",
    "curly_border", "diagonal_left", "diagonal_right",
    "diagonal_up_left", "diagonal_up_right", "flower", "gradient",
    "gradient_up", "half_horizontal", "half_horizontal_bottom",
    "half_vertical", "half_vertical_right", "mojang", "rhombus",
    "skull", "small_stripes", "square_bottom_left",
    "square_bottom_right", "square_top_left", "square_top_right",
    "straight_cross", "stripe_bottom", "stripe_center",
    "stripe_downleft", "stripe_downright", "stripe_left",
    "stripe_middle", "stripe_right", "stripe_top",
    "triangle_bottom", "triangle_top", "triangles_bottom",
    "triangles_top", "globe", "piglin", "flow", "guster",
];

/// Anvil result (Paper/PocketMine semantics, simplified prior-work
/// penalty: velors items carry no repair-cost NBT, so the vanilla
/// doubling penalty is not tracked — base costs only).
/// `rename` is the filter-string name when taking the result;
/// previews pass the current name (cost shows once renamed).
fn anvil_output(
    base: &ItemStack,
    base_side: &ContainerSideData,
    material: Option<&ItemStack>,
    material_side: &ContainerSideData,
    rename: Option<&str>,
) -> Option<StationOutput> {
    let mut side = base_side.clone();
    let mut consumed = [1, 0, 0];
    let mut cost = 0i32;
    let max_dur = inventory::max_durability(&base.name);
    let mut did_work = false;
    if let Some(mat) = material {
        if mat.name == "minecraft:enchanted_book" {
            if material_side.enchants.is_empty() {
                return None;
            }
            let (combined, combine_cost) =
                inventory::gameplay::combine_enchants(
                    &side.enchants, &material_side.enchants);
            if combined == side.enchants {
                return None;
            }
            side.enchants = combined;
            cost += (combine_cost / 2).max(1); // books: half price
            consumed[1] = 1;
            did_work = true;
        } else if mat.name == base.name && max_dur > 0 {
            // Combine two damaged items: durability sums + 12%.
            let remaining = (max_dur - side.damage)
                + (max_dur - material_side.damage)
                + max_dur * 12 / 100;
            side.damage = (max_dur - remaining).max(0);
            let (combined, combine_cost) =
                inventory::gameplay::combine_enchants(
                    &side.enchants, &material_side.enchants);
            side.enchants = combined;
            cost += 2 + combine_cost;
            consumed[1] = 1;
            did_work = true;
        } else if repair_material(&base.name) == Some(mat.name.as_str())
            && max_dur > 0 && side.damage > 0
        {
            // Unit repair: each material restores 25% durability.
            let per = (max_dur / 4).max(1);
            let needed =
                ((side.damage + per - 1) / per).min(mat.count as i64);
            if needed <= 0 {
                return None;
            }
            side.damage = (side.damage - per * needed).max(0);
            cost += needed as i32;
            consumed[1] = needed as i32;
            did_work = true;
        } else {
            return None;
        }
    }
    if let Some(name) = rename {
        let name = name.trim();
        if !name.is_empty() && side.name.as_deref() != Some(name) {
            side.name = Some(name.chars().take(50).collect());
            cost += 1;
            did_work = true;
        }
    }
    if !did_work {
        return None;
    }
    Some(StationOutput {
        stack: ItemStack::new(base.name.clone(), 1, base.meta),
        side,
        consumed,
        xp_cost: cost.max(1),
        xp_gain: 0,
    })
}

/// Grindstone result: strip non-curse enchants for XP; two items
/// also merge durability (+5% bonus, vanilla).
fn grindstone_output(
    first: &ItemStack,
    first_side: &ContainerSideData,
    second: Option<&ItemStack>,
    second_side: &ContainerSideData,
) -> Option<StationOutput> {
    let curses: Vec<(String, i32)> = first_side.enchants.iter()
        .filter(|(n, _)| n.starts_with("curse_"))
        .cloned().collect();
    let mut xp = 0i32;
    for (name, level) in first_side.enchants.iter()
        .chain(second_side.enchants.iter())
    {
        if !name.starts_with("curse_") {
            // Paper disenchant XP approximation: 5 per level.
            xp += level * 5;
        }
    }
    let max_dur = inventory::max_durability(&first.name);
    let mut side = ContainerSideData {
        enchants: curses,
        name: first_side.name.clone(),
        damage: first_side.damage,
        patterns: first_side.patterns.clone(),
    };
    let mut consumed = [1, 0, 0];
    if let Some(second) = second {
        if second.name != first.name {
            return None;
        }
        consumed[1] = 1;
        if max_dur > 0 {
            let remaining = (max_dur - first_side.damage)
                + (max_dur - second_side.damage)
                + max_dur * 5 / 100;
            side.damage = (max_dur - remaining).max(0);
        }
    } else if first_side.enchants.iter()
        .all(|(n, _)| n.starts_with("curse_"))
        && side.damage == 0
    {
        return None; // nothing to grind
    }
    Some(StationOutput {
        stack: ItemStack::new(first.name.clone(), 1, first.meta),
        side,
        consumed,
        xp_cost: 0,
        xp_gain: xp,
    })
}

/// Loom result: banner + dye + pattern (max 6 patterns, vanilla).
fn loom_output(
    banner: &ItemStack,
    banner_side: &ContainerSideData,
    dye: &ItemStack,
    pattern_item: Option<&ItemStack>,
    selected_pattern: &str,
) -> Option<StationOutput> {
    if !is_banner(&banner.name)
        || banner_side.patterns.len() >= 6
    {
        return None;
    }
    let color = dye_color(&dye.name, dye.meta)?;
    let pattern = match pattern_item {
        Some(item) => loom_pattern_item(&item.name)?.to_string(),
        None => {
            // Creeper/skull/flower/mojang/globe/piglin/flow/guster
            // need their banner-pattern item in the third slot.
            if matches!(
                selected_pattern,
                "creeper" | "skull" | "flower" | "mojang"
                    | "globe" | "piglin" | "flow" | "guster")
            {
                return None;
            }
            if LOOM_PATTERNS.contains(&selected_pattern) {
                selected_pattern.to_string()
            } else {
                "border".to_string()
            }
        }
    };
    let mut side = banner_side.clone();
    side.patterns.push((pattern, color));
    Some(StationOutput {
        stack: ItemStack::new(banner.name.clone(), 1, banner.meta),
        side,
        consumed: [1, 1, 0],
        xp_cost: 0,
        xp_gain: 0,
    })
}

/// Cartography result: paper zooms out, glass pane locks, empty
/// map clones, compass makes a locator map; rename costs 1 level.
/// Map data/scale/lock NBT is not modelled by velors items yet —
/// the item transform + costs are vanilla, the map contents are
/// the honest remaining limit.
fn cartography_output(
    input: &ItemStack,
    input_side: &ContainerSideData,
    additional: Option<&ItemStack>,
    rename: Option<&str>,
) -> Option<StationOutput> {
    let is_map = matches!(
        input.name.as_str(),
        "minecraft:filled_map" | "minecraft:map");
    if !is_map {
        return None;
    }
    let mut side = input_side.clone();
    let mut consumed = [1, 0, 0];
    let mut cost = 0i32;
    let mut count = 1;
    // Bedrock cartography operations cost 1 level.
    match additional.map(|a| a.name.as_str()) {
        Some("minecraft:paper") => { consumed[1] = 1; cost = 1; }
        Some("minecraft:glass_pane") => { consumed[1] = 1; cost = 1; }
        Some("minecraft:empty_map") => {
            consumed[1] = 1;
            cost = 1;
            count = 2; // clone
        }
        Some("minecraft:compass") => { consumed[1] = 1; cost = 1; }
        Some(_) => return None,
        None => {}
    }
    if let Some(name) = rename {
        let name = name.trim();
        if !name.is_empty() && side.name.as_deref() != Some(name) {
            side.name = Some(name.chars().take(50).collect());
            cost += 1;
        }
    }
    if consumed[1] == 0 && cost == 0 {
        return None;
    }
    Some(StationOutput {
        stack: ItemStack::new(
            "minecraft:filled_map", count, input.meta),
        side,
        consumed,
        xp_cost: cost,
        xp_gain: 0,
    })
}

/// Enchantability by material (vanilla table, abbreviated).
fn enchantability(item: &str) -> i32 {
    let short = item.rsplit(':').next().unwrap_or(item);
    if short == "book" {
        return 1;
    }
    let mat = short.split('_').next().unwrap_or("");
    match mat {
        "wooden" | "leather" => 15,
        "stone" => 5,
        "iron" | "chainmail" => 14,
        "golden" => 22,
        "diamond" => 10,
        "netherite" => 15,
        _ => 10,
    }
}

/// Deterministic xorshift for enchant option generation.
fn enchant_rng(seed: i64, salt: u64) -> impl FnMut(u64) -> u64 {
    let mut state = (seed as u64)
        ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        | 1;
    move |bound| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        if bound == 0 { 0 } else { state % bound }
    }
}

const GALACTIC_WORDS: &[&str] = &[
    "elder", "scrolls", "klaatu", "berata", "niktu", "xyzzy",
    "bless", "curse", "light", "darkness", "fire", "air", "earth",
    "water", "hot", "dry", "cold", "wet", "ignite", "snuff",
    "embiggen", "twist", "shorten", "stretch", "fiddle", "destroy",
    "imbue", "galvanize", "enchant", "free", "limited", "range",
    "of", "towards", "inside", "sphere", "cube", "self", "other",
    "ball", "mental", "physical", "grow", "shrink", "demon",
    "elemental", "spirit", "animal", "creature", "beast",
    "humanoid", "undead", "fresh", "stale",
];

/// Generate the three enchanting options for an item (Paper
/// formula): base level from bookshelf power, slot costs
/// base/3, 2base/3+1, max(base, 2*power); modified level from
/// enchantability picks enchant + level, extra enchants possible
/// at high modified level. Treasure enchants (mending, frost
/// walker, soul speed, swift sneak, curses) never appear.
fn generate_enchant_options(
    item: &str,
    bookshelves: i32,
    seed: i64,
) -> Vec<EnchantOptionState> {
    let power = bookshelves.clamp(0, 15);
    let mut salt = 0u64;
    for b in item.bytes() {
        salt = salt.wrapping_mul(31).wrapping_add(b as u64);
    }
    let mut rand = enchant_rng(seed, salt);
    let base = 1 + rand(8) as i32 + power / 2
        + rand((power + 1) as u64) as i32;
    let costs = [
        (base / 3).max(1),
        base * 2 / 3 + 1,
        base.max(power * 2),
    ];
    // Applicable, non-treasure enchants with rarity weights.
    let candidates: Vec<(&str, i32, u64)> =
        inventory::gameplay::ENCHANTMENTS.iter()
            .filter(|(name, _, id)| {
                id.is_some()
                    && !matches!(
                        *name,
                        "mending" | "frost_walker" | "soul_speed"
                            | "swift_sneak" | "curse_of_binding"
                            | "curse_of_vanishing")
                    && inventory::gameplay::enchant_applicable(
                        name, item)
            })
            .map(|(name, max, _)| {
                let weight = match *name {
                    "protection" | "sharpness" | "efficiency"
                    | "power" | "unbreaking" => 10,
                    "fire_protection" | "feather_falling"
                    | "blast_protection" | "projectile_protection"
                    | "smite" | "bane_of_arthropods" | "knockback"
                    | "looting" | "fortune" | "respiration"
                    | "depth_strider" | "luck_of_the_sea"
                    | "lure" | "impaling" | "quick_charge" => 5,
                    _ => 2,
                };
                (*name, *max, weight)
            })
            .collect();
    if candidates.is_empty() {
        return Vec::new();
    }
    let ench = enchantability(item);
    let mut options = Vec::new();
    for (slot, cost) in costs.iter().enumerate() {
        // Modified level (vanilla): cost + rand(ench/2+1)*2 + 1,
        // then +-15% swing. Drives enchant level choice.
        let mut modified = *cost
            + (rand((ench / 2 + 1) as u64) as i32
                + rand((ench / 2 + 1) as u64) as i32)
            + 1;
        let swing = (modified as f64
            * (rand(30) as f64 - 15.0) / 100.0) as i32;
        modified = (modified + swing).max(1);
        let pick = |rand: &mut dyn FnMut(u64) -> u64,
                    pool: &[(&str, i32, u64)]|
         -> Option<(String, i32)> {
            let total: u64 = pool.iter().map(|c| c.2).sum();
            if total == 0 {
                return None;
            }
            let mut roll = rand(total);
            for (name, max, weight) in pool {
                if roll < *weight {
                    // Level: modified level mapped onto 1..=max,
                    // top level reachable around modified 30+.
                    let level = if *max == 1 {
                        1
                    } else {
                        (1 + modified * (*max - 1) / 30)
                            .clamp(1, *max)
                    };
                    return Some((name.to_string(), level));
                }
                roll -= weight;
            }
            None
        };
        let mut enchants = Vec::new();
        if let Some(first) = pick(&mut rand, &candidates) {
            enchants.push(first);
        }
        // Extra enchants: vanilla halves modified level and
        // rolls again while it stays high.
        let mut extra_level = modified;
        while rand(50) < extra_level as u64 && enchants.len() < 3 {
            let pool: Vec<(&str, i32, u64)> = candidates.iter()
                .filter(|(name, _, _)| {
                    !enchants.iter().any(|(n, _)| {
                        n == name
                            || inventory::gameplay::enchants_conflict(
                                n, name)
                    })
                })
                .copied().collect();
            match pick(&mut rand, &pool) {
                Some(e) => enchants.push(e),
                None => break,
            }
            extra_level /= 2;
        }
        if enchants.is_empty() {
            continue;
        }
        options.push(EnchantOptionState {
            cost: *cost,
            enchants,
            // Far above crafting recipe network ids (1..N).
            recipe_network_id: 0x7F00_0000 + slot as u32,
        });
    }
    options
}

/// PlayerEnchantOptions (766): slice of options; each is
/// varuint cost, ItemEnchantments (lei32 slot, 3 slices of
/// (u8 type, u8 level)), string galactic name, varuint recipe
/// network id. Empty slice clears the table UI (vanilla sends
/// this on open / when the input is removed).
fn player_enchant_options_packet(
    options: &[EnchantOptionState],
    seed: i64,
) -> Vec<u8> {
    let mut w = Writer::new();
    w.packet(PK_PLAYER_ENCHANT_OPTIONS);
    w.varuint(options.len() as u64);
    for (slot, option) in options.iter().enumerate() {
        w.varuint(option.cost.max(0) as u64);
        w.lei32(slot as i32);
        // Three activation slices (gophertunnel enchant.go):
        // armour enchants, weapon/tool enchants, the rest.
        let slice_of = |name: &str| -> usize {
            match name {
                "protection" | "fire_protection"
                | "feather_falling" | "blast_protection"
                | "projectile_protection" | "thorns"
                | "respiration" | "depth_strider"
                | "aqua_affinity" | "frost_walker"
                | "soul_speed" => 0,
                "sharpness" | "smite" | "bane_of_arthropods"
                | "fire_aspect" | "looting" | "silk_touch"
                | "unbreaking" | "fortune" | "flame"
                | "luck_of_the_sea" | "impaling" => 1,
                _ => 2,
            }
        };
        for slice in 0..3 {
            let entries: Vec<&(String, i32)> = option.enchants
                .iter()
                .filter(|(n, _)| slice_of(n) == slice)
                .collect();
            w.varuint(entries.len() as u64);
            for (name, level) in entries {
                let id = inventory::gameplay::enchant_id(name)
                    .unwrap_or(0);
                w.u8(id as u8);
                w.u8(*level as u8);
            }
        }
        let mut rand = enchant_rng(seed, slot as u64 + 7);
        let words = 2 + rand(3) as usize;
        let mut name = String::new();
        for _ in 0..words {
            name.push_str(
                GALACTIC_WORDS[rand(GALACTIC_WORDS.len() as u64)
                    as usize]);
            name.push(' ');
        }
        w.string(&name);
        w.varuint(option.recipe_network_id as u64);
    }
    w.finish()
}

impl Game {
    /// ContainerSetData progress-bar packets for an open furnace /
    /// brewing stand (empty for other kinds).
    fn container_data_packets(&self, open: &OpenContainer)
        -> Vec<Vec<u8>>
    {
        let Some(entity) = self.containers.get(&open.pos) else {
            return Vec::new();
        };
        let window = open.window_id;
        if open.kind.is_furnace() {
            vec![
                container_set_data_packet(
                    window, 0, entity.cook_progress as i32),
                container_set_data_packet(
                    window, 1, entity.burn_ticks_left as i32),
                container_set_data_packet(
                    window, 2, entity.burn_ticks_total as i32),
                container_set_data_packet(
                    window, 3, entity.xp_stored as i32),
                container_set_data_packet(window, 4, 0),
            ]
        } else if open.kind == ContainerKind::BrewingStand {
            let fuel = self.brew_fuel.get(&open.pos).copied()
                .unwrap_or_else(|| {
                    // Powder present but counter not started yet:
                    // a fresh powder is worth 20 brews (vanilla).
                    let has_powder = entity.slots.get(4)
                        .and_then(|s| s.as_ref())
                        .map(|s| s.name.ends_with("blaze_powder"))
                        .unwrap_or(false);
                    if has_powder { 20 } else { 0 }
                });
            vec![
                container_set_data_packet(
                    window, 0, entity.brew_ticks_left as i32),
                container_set_data_packet(window, 1, fuel),
                container_set_data_packet(window, 2, 20),
            ]
        } else {
            Vec::new()
        }
    }

    /// Side data currently stored for a container view slot.
    fn side_data(
        &self,
        open: &OpenContainer,
        idx: usize,
    ) -> ContainerSideData {
        self.container_side
            .get(&(open.player_name.clone(), open.pos, idx))
            .cloned()
            .unwrap_or_default()
    }

    /// Capture enchants/name/damage/patterns of a stack moving
    /// INTO a container slot (from the player's side tables).
    fn capture_side(
        &mut self,
        addr: SocketAddr,
        open: &OpenContainer,
        idx: usize,
        stack: Option<&ItemStack>,
    ) {
        let key = (open.player_name.clone(), open.pos, idx);
        let Some(stack) = stack.filter(|s| s.count > 0) else {
            self.container_side.remove(&key);
            return;
        };
        let (enchants, damage) = self.players.get(&addr)
            .map(|p| (p.inv.enchantments_of(stack),
                      p.inv.damage_of(stack)))
            .unwrap_or_default();
        let side = ContainerSideData {
            enchants,
            name: self.item_names.get(&stack.stack_id).cloned(),
            damage,
            patterns: self.banner_patterns
                .get(&stack.stack_id).cloned().unwrap_or_default(),
        };
        if side.enchants.is_empty() && side.name.is_none()
            && side.damage == 0 && side.patterns.is_empty()
        {
            self.container_side.remove(&key);
        } else {
            self.container_side.insert(key, side);
        }
    }

    /// Inject a container slot's side data into the player's side
    /// tables under the stack id being handed out, so it survives
    /// the move into the player inventory (set_slot copies the
    /// enchantment/damage tables across re-ids).
    fn inject_side(
        &mut self,
        addr: SocketAddr,
        open: &OpenContainer,
        idx: usize,
        stack: &ItemStack,
    ) {
        let side = self.side_data(open, idx);
        if side.enchants.is_empty() && side.name.is_none()
            && side.damage == 0 && side.patterns.is_empty()
        {
            return;
        }
        if let Some(player) = self.players.get_mut(&addr) {
            if !side.enchants.is_empty() {
                player.inv.enchantments
                    .insert(stack.stack_id, side.enchants.clone());
            }
            if side.damage != 0 {
                player.inv.damage
                    .insert(stack.stack_id, side.damage);
            }
        }
        if let Some(name) = &side.name {
            self.item_names.insert(stack.stack_id, name.clone());
        }
        if !side.patterns.is_empty() {
            self.banner_patterns
                .insert(stack.stack_id, side.patterns.clone());
        }
    }

    /// Register output side data under a stack id about to be
    /// delivered to the player (enchant/anvil/loom results).
    fn register_output_side(
        &mut self,
        addr: SocketAddr,
        stack: &ItemStack,
        side: &ContainerSideData,
    ) {
        if let Some(player) = self.players.get_mut(&addr) {
            if !side.enchants.is_empty() {
                player.inv.enchantments
                    .insert(stack.stack_id, side.enchants.clone());
            }
            if side.damage != 0 {
                player.inv.damage
                    .insert(stack.stack_id, side.damage);
            }
        }
        if let Some(name) = &side.name {
            self.item_names.insert(stack.stack_id, name.clone());
        }
        if !side.patterns.is_empty() {
            self.banner_patterns
                .insert(stack.stack_id, side.patterns.clone());
        }
    }

    /// Station result for the open anvil/grindstone/loom/
    /// cartography table. `rename`/`pattern` override the stored
    /// selection when taking the result.
    fn station_output(
        &mut self,
        addr: SocketAddr,
        open: &OpenContainer,
        rename: Option<&str>,
        pattern: Option<&str>,
    ) -> Option<StationOutput> {
        let first = self.container_get(open, 0)?;
        let first_side = self.side_data(open, 0);
        let second = self.container_get(open, 1);
        let second_side = self.side_data(open, 1);
        match open.kind {
            ContainerKind::Anvil => anvil_output(
                &first, &first_side, second.as_ref(),
                &second_side, rename),
            ContainerKind::Grindstone => grindstone_output(
                &first, &first_side, second.as_ref(), &second_side),
            ContainerKind::Loom => {
                let dye = second?;
                let pattern_item = self.container_get(open, 2);
                let selected = pattern.map(|p| p.to_string())
                    .or_else(|| self.loom_pattern.get(&addr).cloned())
                    .unwrap_or_else(|| "border".to_string());
                loom_output(
                    &first, &first_side, &dye,
                    pattern_item.as_ref(), &selected)
            }
            ContainerKind::CartographyTable => cartography_output(
                &first, &first_side, second.as_ref(), rename),
            _ => None,
        }
    }

    /// Preview container id for station result slots.
    fn station_preview_id(kind: ContainerKind) -> Option<u8> {
        Some(match kind {
            ContainerKind::Anvil => 2,
            ContainerKind::Grindstone => 52,
            ContainerKind::Loom => 44,
            ContainerKind::CartographyTable => 57,
            _ => return None,
        })
    }

    /// Bookshelves powering an enchanting table (vanilla: ring at
    /// Chebyshev distance 2, same level and one above, with an
    /// air gap at distance 1; capped at 15).
    fn bookshelf_power(&self, pos: containers::BlockPos) -> i32 {
        let mut count = 0;
        for dy in 0..=1i32 {
            for dx in -2..=2i32 {
                for dz in -2..=2i32 {
                    if dx.abs() != 2 && dz.abs() != 2 {
                        continue;
                    }
                    let name = self.world.block_name(
                        pos.x + dx, pos.y + dy, pos.z + dz,
                        pos.dimension);
                    if name != "minecraft:bookshelf" {
                        continue;
                    }
                    // Air gap between table and shelf.
                    let gap = self.world.block_name(
                        pos.x + dx / 2, pos.y + dy, pos.z + dz / 2,
                        pos.dimension);
                    if gap == "minecraft:air"
                        || gap == "minecraft:cave_air"
                    {
                        count += 1;
                    }
                }
            }
        }
        count.min(15)
    }

    /// (Re)generate + send enchanting options for the open table.
    /// Called from sync_container, so every input/lapis change
    /// refreshes the UI; the seed only rerolls after a successful
    /// enchant (vanilla), keeping options stable while browsing.
    fn sync_enchant_options(&mut self, addr: SocketAddr) {
        let Some(open) = self.open_containers.get(&addr).cloned()
        else {
            return;
        };
        if open.kind != ContainerKind::EnchantingTable {
            return;
        }
        let input = self.container_get(&open, 0);
        let seed = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            if player.enchant_seed == 0 {
                player.enchant_seed =
                    (self.total_ticks as i64) ^ 0x5EED_1234;
            }
            player.enchant_seed
        };
        let options = match &input {
            Some(stack)
                if self.side_data(&open, 0).enchants.is_empty() =>
            {
                generate_enchant_options(
                    &stack.name,
                    self.bookshelf_power(open.pos),
                    seed)
            }
            _ => Vec::new(),
        };
        let packet =
            player_enchant_options_packet(&options, seed);
        self.enchant_options.insert(addr, options);
        if let Some(player) = self.players.get(&addr) {
            player.send_packet(packet);
        }
    }

    /// Player XP level (from total XP, packets formula).
    fn xp_level(&self, addr: SocketAddr) -> i64 {
        self.players.get(&addr)
            .map(|p| xp_level_and_progress(p.state.xp_total).0)
            .unwrap_or(0)
    }

    /// Deduct XP levels, preserving progress fraction (vanilla
    /// enchanting/anvil behaviour). Creative pays nothing.
    fn deduct_xp_levels(&mut self, addr: SocketAddr, levels: i32) {
        if levels <= 0 {
            return;
        }
        let Some(player) = self.players.get_mut(&addr) else {
            return;
        };
        if player.state.gamemode == 1 {
            return;
        }
        let (level, progress) =
            xp_level_and_progress(player.state.xp_total);
        let new_level = (level - levels as i64).max(0);
        let span = xp_total_for_level(new_level + 1)
            - xp_total_for_level(new_level);
        player.state.xp_total = xp_total_for_level(new_level)
            + (progress * span as f32) as i64;
        player.sync_state();
        let pkt = update_attributes_packet(&player.state);
        player.send_packet(pkt);
    }

    /// Consume station inputs per `consumed`, clearing side data
    /// for slots that empty out.
    fn consume_station_inputs(
        &mut self,
        open: &OpenContainer,
        consumed: [i32; 3],
    ) {
        for (idx, count) in consumed.iter().enumerate() {
            if *count <= 0 {
                continue;
            }
            if let Some(mut stack) = self.container_get(open, idx) {
                stack.count -= count;
                let remaining = (stack.count > 0).then_some(stack);
                if remaining.is_none() {
                    self.container_side.remove(&(
                        open.player_name.clone(), open.pos, idx));
                }
                self.container_set(open, idx, remaining);
            }
        }
    }

    /// Vanilla anvil wear: 12% chance to degrade one stage per
    /// use (anvil -> chipped -> damaged -> break with contents).
    fn degrade_anvil(&mut self, open: &OpenContainer) {
        if !self.rng.chance(0.12) {
            return;
        }
        let pos = (open.pos.x, open.pos.y, open.pos.z);
        let dim = open.pos.dimension;
        let name = self.world.block_name(pos.0, pos.1, pos.2, dim);
        let next = match name.as_str() {
            "minecraft:anvil" => Some("minecraft:chipped_anvil"),
            "minecraft:chipped_anvil" => {
                Some("minecraft:damaged_anvil")
            }
            "minecraft:damaged_anvil" => None,
            _ => return,
        };
        match next {
            Some(next) => {
                // Preserve facing states from the current block.
                let runtime = self.world
                    .block_runtime(pos.0, pos.1, pos.2, dim);
                let states: Vec<(String, StateValue)> = registry()
                    .by_hash.get(&runtime)
                    .and_then(|(n, i)| registry().block(n).map(|d| {
                        d.state_keys.iter().cloned()
                            .zip(d.states[*i].iter().cloned())
                            .collect::<Vec<_>>()
                    }))
                    .unwrap_or_default();
                let new_runtime =
                    registry().runtime_id(next, &states);
                self.set_block_broadcast(pos, dim, next, new_runtime);
            }
            None => {
                // Anvil breaks: contents drop, window closes.
                self.drop_container_contents(pos, dim);
                self.set_block_broadcast(
                    pos, dim, "minecraft:air", air_hash());
            }
        }
    }
}

// -- raw ItemStackRequest parsing (station actions) ----------------
//
// packets::StackAction collapses craft_recipe /
// craft_recipe_optional / grindstone / loom into Noop and drops
// the recipe id / pattern / cost — and its grindstone field order
// (recipe, cost, byte) does not match gophertunnel 766 (recipe,
// number-of-crafts byte, cost varint), which would desync the
// whole packet. These actions are therefore parsed raw here
// (protocol/item_stack.go) and handled before the normal path.

#[derive(Clone, Debug)]
enum RawStackAction {
    Move { count: u8, src: SlotInfo, dst: SlotInfo },
    Swap { src: SlotInfo, dst: SlotInfo },
    Drop { count: u8, src: SlotInfo },
    Destroy { count: u8, src: SlotInfo },
    /// 12 craft_recipe (enchanting option selection)
    CraftRecipe { recipe_id: u64 },
    /// 15 craft_recipe_optional (anvil / cartography)
    CraftOptional { recipe_id: u64, filter_index: i32 },
    /// 16 grindstone
    Grindstone { recipe_id: u64, cost: i64 },
    /// 17 loom
    Loom { pattern: String },
    Other { raw_type: u8 },
}

#[derive(Clone, Debug)]
struct RawStackRequest {
    request_id: i64,
    actions: Vec<RawStackAction>,
    filter_strings: Vec<String>,
}

impl RawStackRequest {
    fn special(&self) -> Option<&RawStackAction> {
        self.actions.iter().find(|a| matches!(
            a,
            RawStackAction::CraftRecipe { .. }
                | RawStackAction::CraftOptional { .. }
                | RawStackAction::Grindstone { .. }
                | RawStackAction::Loom { .. }))
    }
    /// Destination the client expects the result in: last move
    /// into a player-side slot (cursor / inventory / hotbar).
    fn result_dst(&self) -> SlotInfo {
        let mut dst = SlotInfo {
            container_id: CONTAINER_CURSOR,
            slot: 0,
            stack_id: 0,
            dynamic_id: None,
        };
        for action in &self.actions {
            if let RawStackAction::Move { dst: d, .. } = action {
                if matches!(d.container_id, 59 | 12 | 28 | 29) {
                    dst = *d;
                }
            }
        }
        dst
    }
}

fn raw_slot_info(r: &mut Reader) -> Option<SlotInfo> {
    let container_id = r.u8()?;
    let has_dynamic = r.bool()?;
    let dynamic_id = if has_dynamic {
        let b = r.bytes(4)?;
        Some([b[0], b[1], b[2], b[3]])
    } else {
        None
    };
    let slot = r.u8()?;
    let stack_id = r.varint()?;
    Some(SlotInfo { container_id, slot, stack_id, dynamic_id })
}

fn raw_skip_ingredient(r: &mut Reader) -> Option<()> {
    match r.u8()? {
        1 => {
            let nid = r.lei16()?;
            if nid != 0 {
                r.bytes(2)?;
            }
        }
        2 => {
            r.string()?;
            r.u8()?;
        }
        3 | 5 => {
            r.string()?;
        }
        4 => {
            r.string()?;
            r.bytes(2)?;
        }
        _ => {}
    }
    r.varint()?;
    Some(())
}

fn raw_stack_action(r: &mut Reader) -> Option<RawStackAction> {
    let raw_type = r.u8()?;
    Some(match raw_type {
        0 | 1 | 7 | 8 => {
            let count = r.u8()?;
            let src = raw_slot_info(r)?;
            let dst = raw_slot_info(r)?;
            RawStackAction::Move { count, src, dst }
        }
        2 => {
            let src = raw_slot_info(r)?;
            let dst = raw_slot_info(r)?;
            RawStackAction::Swap { src, dst }
        }
        3 => {
            let count = r.u8()?;
            let src = raw_slot_info(r)?;
            r.bool()?;
            RawStackAction::Drop { count, src }
        }
        4 | 5 => {
            let count = r.u8()?;
            let src = raw_slot_info(r)?;
            RawStackAction::Destroy { count, src }
        }
        6 => {
            r.u8()?;
            RawStackAction::Other { raw_type }
        }
        9 | 18 => RawStackAction::Other { raw_type },
        10 => {
            r.varint()?;
            r.varint()?;
            RawStackAction::Other { raw_type }
        }
        11 => {
            r.varint()?;
            r.varint()?;
            r.varint()?;
            RawStackAction::Other { raw_type }
        }
        12 => {
            let recipe_id = r.varuint()?;
            r.u8()?; // number of crafts
            RawStackAction::CraftRecipe { recipe_id }
        }
        13 => {
            r.varuint()?;
            r.bytes(2)?;
            let ingredients = r.u8()?;
            for _ in 0..ingredients {
                raw_skip_ingredient(r)?;
            }
            RawStackAction::Other { raw_type }
        }
        14 => {
            r.varuint()?;
            r.u8()?;
            RawStackAction::Other { raw_type }
        }
        15 => {
            let recipe_id = r.varuint()?;
            let filter_index = r.lei32()?;
            RawStackAction::CraftOptional {
                recipe_id, filter_index }
        }
        16 => {
            // gophertunnel CraftGrindstoneRecipeStackRequestAction:
            // recipe varuint, crafts byte, cost varint.
            let recipe_id = r.varuint()?;
            r.u8()?;
            let cost = r.varint()?;
            RawStackAction::Grindstone { recipe_id, cost }
        }
        17 => {
            let pattern = r.string()?;
            r.u8()?;
            RawStackAction::Loom { pattern }
        }
        19 => {
            // Deprecated results: plain stacks + iterations.
            let results = r.varuint()?;
            for _ in 0..results {
                let nid = r.varint()?;
                if nid != 0 {
                    r.le16()?;
                    r.varuint()?;
                    r.varint()?;
                    let extra_len = r.varuint()? as usize;
                    r.bytes(extra_len)?;
                }
            }
            r.u8()?;
            RawStackAction::Other { raw_type }
        }
        _ => return None,
    })
}

fn raw_stack_request(r: &mut Reader) -> Option<RawStackRequest> {
    let request_id = r.varint()?;
    let action_count = r.varuint()?;
    if action_count > 128 {
        return None;
    }
    let mut actions = Vec::new();
    for _ in 0..action_count {
        actions.push(raw_stack_action(r)?);
    }
    let filter_count = r.varuint()?;
    if filter_count > 64 {
        return None;
    }
    let mut filter_strings = Vec::new();
    for _ in 0..filter_count {
        filter_strings.push(r.string()?);
    }
    r.lei32()?; // filter cause
    Some(RawStackRequest {
        request_id, actions, filter_strings })
}

/// Parse a standalone ItemStackRequest packet payload raw.
fn parse_raw_stack_requests(payload: &[u8])
    -> Option<Vec<RawStackRequest>>
{
    let mut r = Reader::new(payload);
    let count = r.varuint()?;
    let mut out = Vec::new();
    for _ in 0..count {
        out.push(raw_stack_request(&mut r)?);
    }
    Some(out)
}

/// Rebuild a raw request from the packets.rs parse (auth-input
/// embedded requests). Station actions arrive as Noop; recipe id
/// and loom pattern are unrecoverable there (0 / empty), filter
/// strings (anvil rename) survive.
fn raw_from_parsed(request: &StackRequest) -> RawStackRequest {
    let actions = request.actions.iter().map(|a| match a {
        StackAction::Move { count, src, dst, .. } =>
            RawStackAction::Move {
                count: *count, src: *src, dst: *dst },
        StackAction::Swap { src, dst } =>
            RawStackAction::Swap { src: *src, dst: *dst },
        StackAction::Drop { count, src, .. } =>
            RawStackAction::Drop { count: *count, src: *src },
        StackAction::Destroy { count, src, .. } =>
            RawStackAction::Destroy { count: *count, src: *src },
        StackAction::Noop { raw_type: 12 } =>
            RawStackAction::CraftRecipe { recipe_id: 0 },
        StackAction::Noop { raw_type: 15 } =>
            RawStackAction::CraftOptional {
                recipe_id: 0, filter_index: 0 },
        StackAction::Noop { raw_type: 16 } =>
            RawStackAction::Grindstone { recipe_id: 0, cost: 0 },
        StackAction::Noop { raw_type: 17 } =>
            RawStackAction::Loom { pattern: String::new() },
        other => RawStackAction::Other {
            raw_type: other.raw_type() },
    }).collect();
    RawStackRequest {
        request_id: request.request_id,
        actions,
        filter_strings: request.filter_strings.clone(),
    }
}

impl Game {
    /// ItemStackResponse entry bytes confirming `touched` slots
    /// with their final count/stack-id (same shape as
    /// apply_container_stack_request's response).
    fn stack_response_entry(
        &mut self,
        addr: SocketAddr,
        open: Option<&OpenContainer>,
        request_id: i64,
        result: u8,
        touched: &[SlotInfo],
    ) -> Vec<u8> {
        let mut containers_out:
            Vec<(u8, Option<[u8; 4]>, Vec<(u8, u8, i64)>)> = Vec::new();
        for info in touched {
            if inventory::is_created_container(info.container_id) {
                continue;
            }
            let stack = self.unified_get(addr, open, *info);
            let entry = match containers_out.iter_mut()
                .find(|(c, d, _)| {
                    *c == info.container_id
                        && *d == info.dynamic_id
                }) {
                Some(e) => e,
                None => {
                    containers_out.push(
                        (info.container_id, info.dynamic_id,
                         Vec::new()));
                    containers_out.last_mut().unwrap()
                }
            };
            if entry.2.iter().any(|(s, _, _)| *s == info.slot) {
                continue;
            }
            entry.2.push((
                info.slot,
                stack.as_ref().map(|s| s.count as u8).unwrap_or(0),
                stack.as_ref().map(|s| s.stack_id).unwrap_or(0),
            ));
        }
        let mut w = Writer::new();
        w.u8(result);
        w.varint(request_id);
        w.varuint(containers_out.len() as u64);
        for (container_id, dynamic_id, slots) in &containers_out {
            w.u8(*container_id);
            match dynamic_id {
                Some(bytes) => { w.u8(1); w.bytes(bytes); }
                None => { w.u8(0); }
            }
            w.varuint(slots.len() as u64);
            for (slot, count, stack_id) in slots {
                w.u8(*slot);
                w.u8(*slot);
                w.u8(*count);
                w.varint(*stack_id);
                w.string("");
                w.string("");
                w.varint(0);
            }
        }
        w.finish()
    }

    fn send_stack_response(&self, addr: SocketAddr, entries: Vec<Vec<u8>>) {
        if let Some(player) = self.players.get(&addr) {
            let mut w = Writer::new();
            w.packet(PK_ITEM_STACK_RESPONSE);
            w.varuint(entries.len() as u64);
            for entry in &entries {
                w.bytes(entry);
            }
            player.send_packet(w.finish());
        }
    }

    /// Deliver a station/enchant output to `dst`, merging with a
    /// matching stack when possible. Returns the delivered stack
    /// (post re-id) for the NBT slot packet, or drops it at the
    /// player's feet when the destination cannot take it.
    fn deliver_output(
        &mut self,
        addr: SocketAddr,
        open: Option<&OpenContainer>,
        dst: SlotInfo,
        output: &StationOutput,
    ) -> Option<ItemStack> {
        let existing = self.unified_get(addr, open, dst);
        let can_merge = existing.as_ref().map(|e| {
            e.same_item(&output.stack)
                && e.count + output.stack.count
                    <= max_stack_size(&e.name)
                && output.side.enchants.is_empty()
        }).unwrap_or(false);
        if existing.is_some() && !can_merge {
            // Destination occupied by something else: drop output
            // rather than deleting either stack (vanilla would
            // have rejected the request; the client predicted the
            // cursor, so this is a desync safety net).
            self.register_output_side(addr, &output.stack,
                                      &output.side);
            self.drop_item(addr, output.stack.clone(), false);
            return None;
        }
        let delivered = match existing {
            Some(mut e) => {
                e.count += output.stack.count;
                e
            }
            None => output.stack.clone(),
        };
        self.register_output_side(addr, &delivered, &output.side);
        if self.unified_set(addr, open, dst, Some(delivered)) {
            self.unified_get(addr, open, dst)
        } else {
            self.drop_item(addr, output.stack.clone(), false);
            None
        }
    }

    /// Handle one stack request carrying a station action
    /// (enchant / anvil / grindstone / loom / cartography).
    /// Returns true when handled (response already sent).
    fn handle_station_request(
        &mut self,
        addr: SocketAddr,
        request: &RawStackRequest,
    ) -> bool {
        let Some(special) = request.special().cloned() else {
            return false;
        };
        let Some(open) = self.open_containers.get(&addr).cloned()
        else {
            return false;
        };
        let gamemode = self.players.get(&addr)
            .map(|p| p.state.gamemode).unwrap_or(0);
        let dst = request.result_dst();
        // Touched slots for the response: every move/swap/drop/
        // destroy slot the client mentioned, plus station inputs,
        // preview and destination.
        let mut touched: Vec<SlotInfo> = Vec::new();
        let touch = |touched: &mut Vec<SlotInfo>, info: SlotInfo| {
            if !touched.iter().any(|t| {
                t.container_id == info.container_id
                    && t.slot == info.slot
            }) {
                touched.push(info);
            }
        };
        for action in &request.actions {
            match action {
                RawStackAction::Move { src, dst, .. }
                | RawStackAction::Swap { src, dst } => {
                    touch(&mut touched, *src);
                    touch(&mut touched, *dst);
                }
                RawStackAction::Drop { src, .. }
                | RawStackAction::Destroy { src, .. } => {
                    touch(&mut touched, *src);
                }
                _ => {}
            }
        }
        touch(&mut touched, dst);
        let input_ids: &[u8] = match open.kind {
            ContainerKind::EnchantingTable => &[22, 23],
            ContainerKind::Anvil => &[0, 1, 2],
            ContainerKind::Grindstone => &[50, 51, 52],
            ContainerKind::Loom => &[41, 42, 43, 44],
            ContainerKind::CartographyTable => &[55, 56, 57],
            _ => &[],
        };
        for id in input_ids {
            touch(&mut touched, SlotInfo {
                container_id: *id, slot: 0, stack_id: 0,
                dynamic_id: None,
            });
        }

        let fail = |game: &mut Game| {
            let entry = game.stack_response_entry(
                addr, Some(&open), request.request_id, 1, &touched);
            game.send_stack_response(addr, vec![entry]);
            game.sync_container(addr);
            game.sync_inventory(addr);
            true
        };

        match (&special, open.kind) {
            (RawStackAction::CraftRecipe { recipe_id },
             ContainerKind::EnchantingTable) => {
                let options = self.enchant_options
                    .get(&addr).cloned().unwrap_or_default();
                let Some((slot, option)) = options.iter().enumerate()
                    .find(|(_, o)| {
                        o.recipe_network_id as u64 == *recipe_id
                    })
                    .map(|(i, o)| (i, o.clone()))
                else {
                    return fail(self);
                };
                let Some(input) = self.container_get(&open, 0)
                else {
                    return fail(self);
                };
                let lapis = self.container_get(&open, 1);
                let lapis_needed = slot as i32 + 1;
                let lapis_ok = gamemode == 1 || lapis.as_ref()
                    .map(|l| l.name == "minecraft:lapis_lazuli"
                        && l.count >= lapis_needed)
                    .unwrap_or(false);
                if !lapis_ok
                    || (gamemode != 1
                        && self.xp_level(addr) < option.cost as i64)
                {
                    return fail(self);
                }
                let output_name = if input.name == "minecraft:book" {
                    "minecraft:enchanted_book".to_string()
                } else {
                    input.name.clone()
                };
                let output = StationOutput {
                    stack: ItemStack::new(output_name, 1, input.meta),
                    side: ContainerSideData {
                        enchants: option.enchants.clone(),
                        name: self.side_data(&open, 0).name,
                        damage: self.side_data(&open, 0).damage,
                        patterns: Vec::new(),
                    },
                    consumed: [1, lapis_needed, 0],
                    xp_cost: option.cost,
                    xp_gain: 0,
                };
                self.consume_station_inputs(&open, output.consumed);
                self.deduct_xp_levels(addr, option.cost);
                // Vanilla rerolls the seed after enchanting.
                if let Some(player) = self.players.get_mut(&addr) {
                    player.enchant_seed = player.enchant_seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                }
                let delivered = self.deliver_output(
                    addr, Some(&open), dst, &output);
                let entry = self.stack_response_entry(
                    addr, Some(&open), request.request_id, 0,
                    &touched);
                self.send_stack_response(addr, vec![entry]);
                self.sync_container(addr);
                if let Some(stack) = delivered {
                    self.send_output_nbt_slot(addr, dst, &stack,
                                              &output.side);
                }
                true
            }
            (RawStackAction::CraftOptional { filter_index, .. },
             ContainerKind::Anvil
             | ContainerKind::CartographyTable) => {
                let rename = request.filter_strings
                    .get(*filter_index as usize)
                    .map(|s| s.as_str());
                let Some(output) = self.station_output(
                    addr, &open, rename, None)
                else {
                    return fail(self);
                };
                // Vanilla: >= 40 levels is "Too Expensive" in
                // survival; creative bypasses cost entirely.
                if gamemode != 1
                    && (output.xp_cost >= 40
                        || self.xp_level(addr)
                            < output.xp_cost as i64)
                {
                    return fail(self);
                }
                self.consume_station_inputs(&open, output.consumed);
                self.deduct_xp_levels(addr, output.xp_cost);
                let delivered = self.deliver_output(
                    addr, Some(&open), dst, &output);
                let entry = self.stack_response_entry(
                    addr, Some(&open), request.request_id, 0,
                    &touched);
                self.send_stack_response(addr, vec![entry]);
                if open.kind == ContainerKind::Anvil {
                    self.degrade_anvil(&open);
                }
                self.sync_container(addr);
                if let Some(stack) = delivered {
                    self.send_output_nbt_slot(addr, dst, &stack,
                                              &output.side);
                }
                true
            }
            (RawStackAction::Grindstone { .. },
             ContainerKind::Grindstone) => {
                let Some(output) =
                    self.station_output(addr, &open, None, None)
                else {
                    return fail(self);
                };
                self.consume_station_inputs(&open, output.consumed);
                let delivered = self.deliver_output(
                    addr, Some(&open), dst, &output);
                let entry = self.stack_response_entry(
                    addr, Some(&open), request.request_id, 0,
                    &touched);
                self.send_stack_response(addr, vec![entry]);
                if output.xp_gain > 0 {
                    let (pos, dim) = self.players.get(&addr)
                        .map(|p| (p.state.position, p.dimension))
                        .unwrap_or(((0.0, 64.0, 0.0), 0));
                    self.spawn_xp_orbs(
                        [pos.0 as f64, pos.1 as f64 + 0.5,
                         pos.2 as f64],
                        output.xp_gain, dim);
                }
                self.sync_container(addr);
                if let Some(stack) = delivered {
                    self.send_output_nbt_slot(addr, dst, &stack,
                                              &output.side);
                }
                true
            }
            (RawStackAction::Loom { pattern },
             ContainerKind::Loom) => {
                // Empty pattern = auth-input path where packets.rs
                // dropped it; fall back to the stored selection.
                let pattern = if pattern.is_empty() {
                    self.loom_pattern.get(&addr).cloned()
                        .unwrap_or_default()
                } else {
                    self.loom_pattern
                        .insert(addr, pattern.clone());
                    pattern.clone()
                };
                let Some(output) = self.station_output(
                    addr, &open, None, Some(&pattern))
                else {
                    return fail(self);
                };
                self.consume_station_inputs(&open, output.consumed);
                let delivered = self.deliver_output(
                    addr, Some(&open), dst, &output);
                let entry = self.stack_response_entry(
                    addr, Some(&open), request.request_id, 0,
                    &touched);
                self.send_stack_response(addr, vec![entry]);
                self.sync_container(addr);
                if let Some(stack) = delivered {
                    self.send_output_nbt_slot(addr, dst, &stack,
                                              &output.side);
                }
                true
            }
            _ => false,
        }
    }

    /// Re-send a delivered output slot with NBT so the client
    /// renders enchants / rename / banner pattern immediately
    /// (the plain sync packets carry empty extra data).
    fn send_output_nbt_slot(
        &mut self,
        addr: SocketAddr,
        dst: SlotInfo,
        stack: &ItemStack,
        side: &ContainerSideData,
    ) {
        if side.enchants.is_empty() && side.name.is_none()
            && side.patterns.is_empty() && side.damage == 0
        {
            return;
        }
        let (window, slot) = match dst.container_id {
            CONTAINER_CURSOR => (WINDOW_ID_UI, 0),
            12 | 28 | 29 => (0, dst.slot as u64),
            _ => return,
        };
        let packet = inventory_slot_nbt_packet(
            window, slot, 0, Some(stack), side);
        if let Some(player) = self.players.get(&addr) {
            player.send_packet(packet);
        }
    }
}

impl Game {
    /// Drop a block container's contents (explosion, setblock
    /// destroy, anvil breaking, support removal): viewers are
    /// closed, contents spill as item entities, stored furnace XP
    /// pops out as orbs. Shulker/ender contents stay stored
    /// (containers::break_block). Returns true if a container
    /// entity existed at the position.
    fn drop_container_contents(
        &mut self,
        pos: BlockPos,
        dim: i32,
    ) -> bool {
        let cpos = containers::BlockPos::new(dim, pos.0, pos.1, pos.2);
        if self.containers.get(&cpos).is_none() {
            return false;
        }
        let viewers: Vec<SocketAddr> = self.open_containers.iter()
            .filter(|(_, o)| o.pos == cpos)
            .map(|(a, _)| *a)
            .collect();
        for viewer in viewers {
            self.close_current_window(viewer);
        }
        let Some((entity, drops)) =
            self.containers.break_block(&cpos)
        else {
            return false;
        };
        self.brew_fuel.remove(&cpos);
        self.container_side.retain(|(_, p, _), _| *p != cpos);
        for stack in drops {
            if resolve_item_name(&stack.name).is_none() {
                continue;
            }
            let velocity = [
                self.rng.uniform(-0.05, 0.05),
                0.15,
                self.rng.uniform(-0.05, 0.05),
            ];
            self.spawn_item_entity(
                ItemStack::new(stack.name, stack.count, stack.meta),
                [pos.0 as f64 + 0.5, pos.1 as f64 + 0.5,
                 pos.2 as f64 + 0.5],
                velocity, 10, dim);
        }
        if entity.xp_stored >= 1.0 {
            self.spawn_xp_orbs(
                [pos.0 as f64 + 0.5, pos.1 as f64 + 0.5,
                 pos.2 as f64 + 0.5],
                entity.xp_stored as i32, dim);
        }
        true
    }

    /// A block at `pos` is being replaced by `new_name`: if it
    /// held a container of a different kind, spill its contents
    /// first. Same-kind swaps (furnace <-> lit furnace, anvil
    /// degradation) keep contents. Also pops paintings/frames
    /// whose support block this was.
    fn on_block_replaced(
        &mut self,
        pos: BlockPos,
        dim: i32,
        new_name: &str,
    ) {
        let old_name =
            self.world.block_name(pos.0, pos.1, pos.2, dim);
        if old_name == new_name {
            return;
        }
        let old_kind = ContainerKind::from_block(&old_name);
        let new_kind = ContainerKind::from_block(new_name);
        if old_kind.is_some() && old_kind != new_kind {
            self.drop_container_contents(pos, dim);
        }
        if !entities::is_solid_block_name(new_name) {
            self.pop_attached_at(pos, dim);
        }
    }

    /// Paintings/frames attached to the block at `pos` pop off
    /// and drop as items (vanilla support removal).
    fn pop_attached_at(&mut self, pos: BlockPos, dim: i32) {
        let idx = dim_idx(dim);
        let mut popped: Vec<(i64, String, [f64; 3],
                             Option<(String, u32, i32)>)> = Vec::new();
        for mob in &self.dims[idx].mobs {
            if mob.dead || !entities::is_attached_object(&mob.short)
                || mob.attached_face < 0
            {
                continue;
            }
            let support = attached_support(mob);
            if support == pos {
                popped.push((
                    mob.runtime_id, mob.short.clone(), mob.position,
                    mob.displayed_item.clone()));
            }
        }
        for (id, short, position, displayed) in popped {
            self.remove_mob(dim, id);
            let item = match short.as_str() {
                "painting" => "minecraft:painting",
                "glow_item_frame" => "minecraft:glow_item_frame",
                _ => "minecraft:item_frame",
            };
            self.spawn_item_entity(
                ItemStack::new(item, 1, 0), position,
                [0.0, 0.1, 0.0], 10, dim);
            if let Some((name, meta, _)) = displayed {
                self.spawn_item_entity(
                    ItemStack::new(name, 1, meta), position,
                    [0.0, 0.1, 0.0], 10, dim);
            }
        }
    }

    /// Periodic support check for attached objects (covers block
    /// changes that bypass on_block_replaced: commands, plugins,
    /// worldgen edits).
    fn tick_attached_support(&mut self) {
        for dim in 0..3 {
            let idx = dim_idx(dim);
            let supports: Vec<BlockPos> = self.dims[idx].mobs
                .iter()
                .filter(|m| {
                    !m.dead
                        && entities::is_attached_object(&m.short)
                        && m.attached_face >= 0
                })
                .map(|m| attached_support(m))
                .collect();
            for support in supports {
                let name = self.world.block_name(
                    support.0, support.1, support.2, dim);
                if !entities::is_solid_block_name(&name) {
                    self.pop_attached_at(support, dim);
                }
            }
        }
    }
}

/// Painting motives by size (width x height in blocks), vanilla.
const PAINTING_MOTIVES: &[(&str, i32, i32)] = &[
    ("Kebab", 1, 1), ("Aztec", 1, 1), ("Alban", 1, 1),
    ("Aztec2", 1, 1), ("Bomb", 1, 1), ("Plant", 1, 1),
    ("Wasteland", 1, 1),
    ("Wanderer", 1, 2), ("Graham", 1, 2),
    ("Pool", 2, 1), ("Courbet", 2, 1), ("Sunset", 2, 1),
    ("Sea", 2, 1), ("Creeber", 2, 1),
    ("Match", 2, 2), ("Bust", 2, 2), ("Stage", 2, 2),
    ("Void", 2, 2), ("SkullAndRoses", 2, 2), ("Wither", 2, 2),
    ("Fighters", 4, 2),
    ("Skeleton", 4, 3), ("DonkeyKong", 4, 3),
    ("Pointer", 4, 4), ("Pigscene", 4, 4), ("BurningSkull", 4, 4),
];

impl Game {
    /// Largest painting motive fitting the wall at `pos` facing
    /// `face` (support solid + front cells free), random among
    /// that size. Clicked cell is the bottom-left anchor row.
    fn pick_painting_motive(
        &mut self,
        pos: BlockPos,
        face: i32,
        dim: i32,
    ) -> String {
        // Horizontal axis along the wall.
        let horiz = if matches!(face, 2 | 3) { (1, 0) } else { (0, 1) };
        let off = FACE_OFFSETS[face as usize];
        let fits = |w: i32, h: i32| -> bool {
            for i in 0..w {
                for j in 0..h {
                    let cell = (
                        pos.0 + horiz.0 * i,
                        pos.1 + j,
                        pos.2 + horiz.1 * i,
                    );
                    let support = self.world.block_name(
                        cell.0, cell.1, cell.2, dim);
                    if !entities::is_solid_block_name(&support) {
                        return false;
                    }
                    let front = self.world.block_name(
                        cell.0 + off.0, cell.1 + off.1,
                        cell.2 + off.2, dim);
                    if entities::is_solid_block_name(&front) {
                        return false;
                    }
                }
            }
            true
        };
        let mut best_area = 0;
        let mut candidates: Vec<&str> = Vec::new();
        for (name, w, h) in PAINTING_MOTIVES {
            if fits(*w, *h) {
                let area = w * h;
                if area > best_area {
                    best_area = area;
                    candidates = vec![name];
                } else if area == best_area {
                    candidates.push(name);
                }
            }
        }
        if candidates.is_empty() {
            return "Kebab".to_string();
        }
        let pick = (self.rng.next_u64() as usize) % candidates.len();
        candidates[pick].to_string()
    }
}

/// Support block cell of an attached painting/frame: the cell
/// behind its face.
fn attached_support(mob: &Mob) -> BlockPos {
    let off = FACE_OFFSETS[mob.attached_face as usize];
    (
        (mob.position[0] - off.0 as f64 * 0.5).floor() as i32,
        (mob.position[1] - off.1 as f64 * 0.5).floor() as i32,
        (mob.position[2] - off.2 as f64 * 0.5).floor() as i32,
    )
}

impl Game {
    /// On-fire metadata (SetActorData, flags key 0 bit 0) built
    /// inline: packets::entity_metadata_bytes has no fire flag.
    /// Sent to the player and broadcast to the dimension on
    /// ignite/extinguish transitions.
    fn broadcast_fire_state(&mut self, addr: SocketAddr) {
        let (packet, dim) = {
            let Some(player) = self.players.get(&addr) else {
                return;
            };
            let mut flags: i64 =
                (1 << 14) | (1 << 35) | (1i64 << 48) | (1i64 << 49);
            if player.fire_ticks > 0 {
                flags |= 1 << 0; // ON_FIRE
            }
            if player.state.sneaking {
                flags |= 1 << 1;
            }
            if player.state.sprinting {
                flags |= 1 << 3;
            }
            if matches!(player.state.gamemode, 1 | 3) {
                flags |= 1 << 21;
            }
            if player.state.gamemode == 3 {
                flags |= 1 << 5;
            }
            let mut meta = Writer::new();
            meta.varuint(1);
            meta.varuint(0); // FLAGS key
            meta.varuint(7); // long type
            meta.varint(flags);
            let mut w = Writer::new();
            w.packet(PK_SET_ACTOR_DATA);
            w.varuint(player.runtime_id() as u64);
            w.bytes(&meta.finish());
            w.varuint(0);
            w.varuint(0);
            w.varuint(0);
            (w.finish(), player.dimension)
        };
        self.broadcast(packet, None, Some(dim));
    }

    /// Ignite a player (Fire Aspect, lava, fire block, flame
    /// projectile): never shortens an existing burn.
    fn ignite_player(&mut self, addr: SocketAddr, ticks: i64) {
        let ignited = self.players.get_mut(&addr)
            .map(|p| p.ignite(ticks))
            .unwrap_or(false);
        if ignited {
            self.broadcast_fire_state(addr);
        }
    }

    /// Per-tick player fire state: burn damage 1 per 20 ticks,
    /// extinguish in water / rain (sky-exposed) / fire
    /// resistance, ignite standing in lava or fire blocks.
    fn tick_player_fire(&mut self, addr: SocketAddr) {
        let (pos, dim, gamemode, dead, spawned, fire_resistant) = {
            let Some(player) = self.players.get(&addr) else {
                return;
            };
            (
                player.state.position,
                player.dimension,
                player.state.gamemode,
                player.dead,
                player.spawned,
                player.effects.contains_key("fire_resistance"),
            )
        };
        if !spawned || dead {
            return;
        }
        let feet = (
            pos.0.floor() as i32,
            pos.1.floor() as i32,
            pos.2.floor() as i32,
        );
        let block_at = |dy: i32| {
            self.world.block_name(feet.0, feet.1 + dy, feet.2, dim)
        };
        let in_water = [block_at(0), block_at(1)].iter().any(|n| {
            matches!(
                n.as_str(),
                "minecraft:water" | "minecraft:flowing_water"
                    | "minecraft:bubble_column")
        });
        let in_lava = [block_at(0), block_at(1)].iter().any(|n| {
            matches!(
                n.as_str(),
                "minecraft:lava" | "minecraft:flowing_lava")
        });
        let in_fire = [block_at(0), block_at(1)].iter().any(|n| {
            matches!(
                n.as_str(),
                "minecraft:fire" | "minecraft:soul_fire")
        });
        // Rain extinguishes when sky-exposed (overworld only;
        // biome dryness is not tracked, honest simplification).
        let in_rain = dim == 0
            && matches!(self.weather.as_str(), "rain" | "thunder")
            && self.world.surface_height(feet.0, feet.2, dim)
                <= feet.1;
        if in_water || in_rain || fire_resistant
            || matches!(gamemode, 1 | 3)
        {
            let was = self.players.get_mut(&addr)
                .map(|p| p.extinguish())
                .unwrap_or(false);
            if was {
                self.broadcast_fire_state(addr);
            }
            if !in_lava {
                return;
            }
        }
        if in_lava {
            // Lava damage itself is applied by the environment
            // damage path; here it (re)ignites for 15s vanilla.
            self.ignite_player(addr, 300);
        } else if in_fire {
            self.ignite_player(addr, 160);
        }
        let mut burn_damage = false;
        let mut extinguished = false;
        if let Some(player) = self.players.get_mut(&addr) {
            if player.fire_ticks > 0 {
                player.fire_ticks -= 1;
                if player.fire_ticks % 20 == 0 {
                    burn_damage = true;
                }
                if player.fire_ticks <= 0 {
                    extinguished = true;
                }
            }
        }
        if burn_damage {
            self.damage_player(addr, 1.0, "on_fire");
        }
        if extinguished {
            self.broadcast_fire_state(addr);
        }
    }
}

/// Shortest signed angle from `from` to `to` in degrees.
fn angle_delta(from: f64, to: f64) -> f64 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

impl Game {
    /// Mount a player on a boat/minecart (SetActorLink to the
    /// whole dimension; driver = link type 1, boat passenger = 2).
    fn mount_vehicle(
        &mut self,
        addr: SocketAddr,
        vehicle_id: i64,
    ) -> bool {
        let (dim, rider_id, already) = {
            let Some(player) = self.players.get(&addr) else {
                return false;
            };
            (player.dimension, player.runtime_id(), player.riding)
        };
        if already.is_some() {
            return false;
        }
        let idx = dim_idx(dim);
        let Some(mob) = self.dims[idx].mobs.iter()
            .find(|m| m.runtime_id == vehicle_id && !m.dead)
        else {
            return false;
        };
        if !entities::is_vehicle(&mob.short) {
            return false;
        }
        let seats = if mob.short.contains("boat") { 2 } else { 1 };
        let riders = self.players.values()
            .filter(|p| p.riding == Some(vehicle_id))
            .count();
        if riders >= seats {
            return false;
        }
        let link_type = if riders == 0 { 1 } else { 2 };
        if let Some(mob) = self.dims[idx].mobs.iter_mut()
            .find(|m| m.runtime_id == vehicle_id)
        {
            if link_type == 1 {
                mob.rider_id = Some(rider_id);
            }
        }
        if let Some(player) = self.players.get_mut(&addr) {
            player.riding = Some(vehicle_id);
            player.fall_distance = 0.0;
            player.state.velocity = (0.0, 0.0, 0.0);
        }
        let packet = set_actor_link_packet_d(
            vehicle_id, rider_id, link_type, false);
        self.broadcast(packet, None, Some(dim));
        true
    }

    /// Dismount (sneak / leave-vehicle interact / death /
    /// teleport): link removed, player placed beside the vehicle
    /// with a small hop, vanilla-style.
    fn dismount_vehicle(&mut self, addr: SocketAddr, hop: bool) {
        let (vehicle_id, rider_id, dim) = {
            let Some(player) = self.players.get(&addr) else {
                return;
            };
            let Some(vehicle_id) = player.riding else {
                return;
            };
            (vehicle_id, player.runtime_id(), player.dimension)
        };
        let idx = dim_idx(dim);
        let vehicle_pos = self.dims[idx].mobs.iter()
            .find(|m| m.runtime_id == vehicle_id)
            .map(|m| m.position);
        if let Some(mob) = self.dims[idx].mobs.iter_mut()
            .find(|m| m.runtime_id == vehicle_id)
        {
            if mob.rider_id == Some(rider_id) {
                mob.rider_id = None;
            }
        }
        if let Some(player) = self.players.get_mut(&addr) {
            player.riding = None;
            player.vehicle_input = (0.0, 0.0);
            if hop {
                if let Some(vp) = vehicle_pos {
                    // Step out to the side of the vehicle.
                    let yaw = player.state.yaw as f64;
                    let side = (
                        (yaw.to_radians()).cos(),
                        (yaw.to_radians()).sin(),
                    );
                    player.state.position = (
                        vp[0] as f32 + side.0 as f32 * 1.2,
                        vp[1] as f32 + 0.6,
                        vp[2] as f32 + side.1 as f32 * 1.2,
                    );
                }
                player.state.velocity = (0.0, 0.25, 0.0);
                player.force_move_sync = true;
                player.sync_state();
                let pkt = move_player_packet(
                    &player.state, 1, player.last_auth_tick);
                player.send_packet(pkt);
            }
        }
        let packet = set_actor_link_packet_d(
            vehicle_id, rider_id, 0, false);
        self.broadcast(packet, None, Some(dim));
        self.broadcast_movement(addr, true);
    }

    /// Rail state at a cell: (rail_direction, powered).
    fn rail_state(
        &self,
        x: i32,
        y: i32,
        z: i32,
        dim: i32,
    ) -> Option<(i64, bool)> {
        let (name, runtime) = self.world.block(x, y, z, dim);
        if !name.contains("rail") {
            return None;
        }
        let mut direction = 0i64;
        let mut powered = false;
        if let Some((n, i)) = registry().by_hash.get(&runtime) {
            if let Some(def) = registry().block(n) {
                for (key, value) in def.state_keys.iter()
                    .zip(def.states[*i].iter())
                {
                    match (key.as_str(), value) {
                        ("rail_direction", StateValue::Int(v)) => {
                            direction = *v;
                        }
                        ("rail_data_bit", StateValue::Int(v)) => {
                            powered = *v != 0;
                        }
                        _ => {}
                    }
                }
            }
        }
        Some((direction, powered))
    }

    /// Boat + minecart physics and rider seat sync, once per tick.
    ///
    /// Boat (Paper/PocketMine constants, simplified): buoyancy to
    /// the water surface, water drag, rider forward thrust and
    /// A/D turning, land friction. Minecart: rail-axis constrained
    /// movement from rail_direction, powered-rail boost, slope
    /// acceleration, rider push, off-rail gravity/friction.
    fn tick_vehicles(&mut self) {
        for dim in 0..3 {
            let idx = dim_idx(dim);
            let vehicle_ids: Vec<i64> = self.dims[idx].mobs.iter()
                .filter(|m| !m.dead && entities::is_vehicle(&m.short))
                .map(|m| m.runtime_id)
                .collect();
            for vehicle_id in vehicle_ids {
                self.tick_one_vehicle(dim, vehicle_id);
            }
        }
    }

    fn tick_one_vehicle(&mut self, dim: i32, vehicle_id: i64) {
        let idx = dim_idx(dim);
        let Some(mob) = self.dims[idx].mobs.iter()
            .find(|m| m.runtime_id == vehicle_id)
            .cloned()
        else {
            return;
        };
        // Riders in mount order (driver first).
        let mut riders: Vec<SocketAddr> = self.players.iter()
            .filter(|(_, p)| {
                p.riding == Some(vehicle_id) && p.dimension == dim
            })
            .map(|(a, _)| *a)
            .collect();
        riders.sort_by_key(|a| {
            let rid = self.players.get(a)
                .map(|p| p.runtime_id()).unwrap_or(0);
            if Some(rid) == mob.rider_id { 0 } else { 1 }
        });
        let driver = riders.first().copied();
        let (input_fwd, input_strafe, driver_yaw) = driver
            .and_then(|a| self.players.get(&a))
            .map(|p| (p.vehicle_input.0 as f64,
                      p.vehicle_input.1 as f64,
                      p.state.yaw as f64))
            .unwrap_or((0.0, 0.0, mob.yaw));
        let world = self.world.clone();
        let mut pos = mob.position;
        let mut vel = mob.velocity;
        let mut yaw = mob.yaw;
        let is_boat = mob.short.contains("boat");
        let (width, height) =
            entities::generic_entity_size(&mob.short);

        if is_boat {
            // Water surface in the boat's column.
            let (bx, bz) =
                (pos[0].floor() as i32, pos[2].floor() as i32);
            let mut surface: Option<f64> = None;
            for y in (pos[1].floor() as i32 - 3
                ..=pos[1].floor() as i32 + 2).rev()
            {
                let name = world.block_name(bx, y, bz, dim);
                if matches!(
                    name.as_str(),
                    "minecraft:water" | "minecraft:flowing_water")
                {
                    surface = Some(y as f64 + 0.875);
                    break;
                }
            }
            let in_water = surface
                .map(|s| pos[1] < s + 0.1)
                .unwrap_or(false);
            if driver.is_some() {
                // Turn toward the driver's look while rowing,
                // A/D adds direct turning (Bedrock steering).
                yaw += angle_delta(yaw, driver_yaw)
                    * if input_fwd.abs() > 0.05 { 0.08 } else { 0.0 };
                yaw += input_strafe * 2.5;
                let fwd = (
                    -yaw.to_radians().sin(),
                    yaw.to_radians().cos(),
                );
                let thrust = if in_water { 0.035 } else { 0.008 };
                vel[0] += fwd.0 * input_fwd * thrust;
                vel[2] += fwd.1 * input_fwd * thrust;
            }
            // Drag: water is slippery, land is not.
            let drag = if in_water { 0.92 } else { 0.72 };
            vel[0] *= drag;
            vel[2] *= drag;
            // Cap near vanilla boat top speed (~8 m/s).
            let speed = (vel[0] * vel[0] + vel[2] * vel[2]).sqrt();
            if speed > 0.4 {
                vel[0] *= 0.4 / speed;
                vel[2] *= 0.4 / speed;
            }
            if let Some(surface) = surface.filter(|_| in_water) {
                // Buoyancy: settle with the hull in the water.
                let target = surface - 0.35;
                vel[1] += (target - pos[1]) * 0.12;
                vel[1] *= 0.7;
            } else {
                vel[1] = ((vel[1] - entities::GRAVITY)
                    * (1.0 - entities::DRAG))
                    .max(entities::TERMINAL_VELOCITY);
            }
        } else {
            // Minecart.
            let cell = (
                pos[0].floor() as i32,
                pos[1].floor() as i32,
                pos[2].floor() as i32,
            );
            let rail = self.rail_state(cell.0, cell.1, cell.2, dim)
                .map(|r| (cell.1, r))
                .or_else(|| self.rail_state(
                    cell.0, cell.1 - 1, cell.2, dim)
                    .map(|r| (cell.1 - 1, r)));
            if let Some((rail_y, (direction, powered))) = rail {
                // Axis from rail_direction: 0/4/5 = north-south,
                // 1/2/3 = east-west, 6-9 curves (pick by velocity).
                let axis_x = match direction {
                    1 | 2 | 3 => true,
                    0 | 4 | 5 => false,
                    _ => vel[0].abs() >= vel[2].abs(),
                };
                let mut speed =
                    if axis_x { vel[0] } else { vel[2] };
                // Rider push along the rail.
                if driver.is_some() && input_fwd.abs() > 0.05 {
                    let look = (
                        -driver_yaw.to_radians().sin(),
                        driver_yaw.to_radians().cos(),
                    );
                    let along = if axis_x { look.0 } else { look.1 };
                    speed += input_fwd * along.signum() * 0.012;
                }
                // Powered rail boost / brake (vanilla).
                let rail_name = world.block_name(
                    cell.0, rail_y, cell.2, dim);
                if rail_name.contains("powered_rail") {
                    if powered {
                        if speed.abs() < 0.02 && driver.is_some() {
                            let look = (
                                -driver_yaw.to_radians().sin(),
                                driver_yaw.to_radians().cos(),
                            );
                            let along = if axis_x {
                                look.0
                            } else {
                                look.1
                            };
                            speed = along.signum() * 0.05;
                        }
                        speed += speed.signum() * 0.06;
                    } else {
                        speed *= 0.5; // unpowered: brake
                    }
                }
                // Slope acceleration on ascending rails.
                match direction {
                    2 => speed += 0.008, // ascending east
                    3 => speed -= 0.008, // ascending west
                    5 => speed += 0.008, // ascending south
                    4 => speed -= 0.008, // ascending north
                    _ => {}
                }
                speed *= if riders.is_empty() { 0.96 } else { 0.995 };
                speed = speed.clamp(-0.4, 0.4); // 8 m/s vanilla
                if axis_x {
                    vel[0] = speed;
                    vel[2] *= 0.5;
                    // Centre on the rail.
                    pos[2] += (cell.2 as f64 + 0.5 - pos[2]) * 0.3;
                    yaw = if speed >= 0.0 { 270.0 } else { 90.0 };
                } else {
                    vel[2] = speed;
                    vel[0] *= 0.5;
                    pos[0] += (cell.0 as f64 + 0.5 - pos[0]) * 0.3;
                    yaw = if speed >= 0.0 { 0.0 } else { 180.0 };
                }
                // Sit on the rail (step-up handles slopes).
                let target_y = rail_y as f64 + 0.0625;
                if pos[1] < target_y {
                    pos[1] = target_y;
                }
                vel[1] = vel[1].max(-0.1);
                if pos[1] <= target_y + 0.01 {
                    vel[1] = 0.0;
                }
            } else {
                vel[1] = ((vel[1] - entities::GRAVITY)
                    * (1.0 - entities::DRAG))
                    .max(entities::TERMINAL_VELOCITY);
                vel[0] *= 0.85;
                vel[2] *= 0.85;
                if driver.is_some() && input_fwd.abs() > 0.05 {
                    let fwd = (
                        -driver_yaw.to_radians().sin(),
                        driver_yaw.to_radians().cos(),
                    );
                    vel[0] += fwd.0 * input_fwd * 0.01;
                    vel[2] += fwd.1 * input_fwd * 0.01;
                }
            }
        }

        let mv = entities::move_with_collision(
            &*world, dim, pos, vel, height, width,
            true, 1.0, false);
        pos = mv.position;
        if mv.hit_x {
            vel[0] = 0.0;
        }
        if mv.hit_z {
            vel[2] = 0.0;
        }
        if mv.hit_down && vel[1] < 0.0 {
            vel[1] = 0.0;
        }
        let on_ground = mv.hit_down;
        let moved = entities::dist(pos, mob.position) > 0.0005
            || angle_delta(mob.yaw, yaw).abs() > 0.05;
        if let Some(m) = self.dims[idx].mobs.iter_mut()
            .find(|m| m.runtime_id == vehicle_id)
        {
            m.position = pos;
            m.velocity = vel;
            m.yaw = yaw.rem_euclid(360.0);
            m.head_yaw = m.yaw;
            m.on_ground = on_ground;
            m.age += 1;
        }
        if moved {
            let packet = move_actor_absolute_raw(
                vehicle_id,
                (pos[0] as f32,
                 pos[1] as f32
                     + entity_wire_y_offset(&mob.kind),
                 pos[2] as f32),
                on_ground,
                0.0,
                yaw as f32,
                yaw as f32,
            );
            self.broadcast_to_seers(vehicle_id, packet);
        }
        // Seat sync: rider feet at the seat offset, rotated by
        // vehicle yaw (driver front, boat passenger behind).
        for (seat, rider_addr) in riders.iter().enumerate() {
            let back = if is_boat {
                if seat == 0 { -0.2 } else { 0.55 }
            } else {
                0.0
            };
            let fwd = (
                -yaw.to_radians().sin(),
                yaw.to_radians().cos(),
            );
            let seat_pos = (
                (pos[0] - fwd.0 * back) as f32,
                pos[1] as f32 + 0.35,
                (pos[2] - fwd.1 * back) as f32,
            );
            if let Some(player) = self.players.get_mut(rider_addr) {
                player.state.position = seat_pos;
                player.state.velocity =
                    (vel[0] as f32, vel[1] as f32, vel[2] as f32);
                player.state.on_ground = on_ground;
                player.fall_distance = 0.0;
            }
            self.broadcast_movement(*rider_addr, false);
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
        // Container contents drop with the block (shulker/ender keep
        // theirs, per containers::break_block); viewers are closed.
        // Contents drop even in creative / doTileDrops=false, as in
        // vanilla; furnace stored XP pops out as orbs.
        let cpos = containers::BlockPos::new(dim, pos.0, pos.1, pos.2);
        let viewers: Vec<SocketAddr> = self.open_containers.iter()
            .filter(|(_, o)| o.pos == cpos)
            .map(|(a, _)| *a)
            .collect();
        for viewer in viewers {
            self.close_current_window(viewer);
        }
        let container_drops = self.containers.break_block(&cpos)
            .map(|(entity, drops)| (entity.xp_stored, drops));
        self.set_block_broadcast(pos, dim, "minecraft:air", air_hash());
        if let Some((xp_stored, drops)) = container_drops {
            for stack in drops {
                if resolve_item_name(&stack.name).is_none() {
                    continue;
                }
                let velocity = [
                    self.rng.uniform(-0.05, 0.05),
                    0.15,
                    self.rng.uniform(-0.05, 0.05),
                ];
                self.spawn_item_entity(
                    ItemStack::new(stack.name, stack.count, stack.meta),
                    [pos.0 as f64 + 0.5, pos.1 as f64 + 0.5,
                     pos.2 as f64 + 0.5],
                    velocity, 10, dim);
            }
            if xp_stored >= 1.0 {
                self.spawn_xp_orbs(
                    [pos.0 as f64 + 0.5, pos.1 as f64 + 0.5,
                     pos.2 as f64 + 0.5],
                    xp_stored as i32, dim);
            }
        }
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

    // -- 0.6.1 item interaction wiring (items.rs tables -> world) ----

    fn block_states_at(&self, pos: BlockPos, dim: i32)
        -> Vec<(String, StateValue)>
    {
        let runtime = self.world.block_runtime(pos.0, pos.1, pos.2, dim);
        registry().by_hash.get(&runtime)
            .and_then(|(n, i)| registry().block(n).map(|d| {
                d.state_keys.iter().cloned()
                    .zip(d.states[*i].iter().cloned()).collect()
            }))
            .unwrap_or_default()
    }

    fn state_int_at(&self, pos: BlockPos, dim: i32, key: &str) -> i64 {
        self.block_states_at(pos, dim).iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| match v {
                StateValue::Int(i) => *i,
                StateValue::Str(_) => 0,
            })
            .unwrap_or(0)
    }

    fn set_block_state_int(&mut self, pos: BlockPos, dim: i32,
                           key: &str, value: i64) -> bool {
        let name = self.world.block_name(pos.0, pos.1, pos.2, dim);
        let mut states = self.block_states_at(pos, dim);
        if !states.iter().any(|(k, _)| k == key) {
            return false;
        }
        set_state(&mut states, key, StateValue::Int(value));
        let runtime = registry().runtime_id(&name, &states);
        self.set_block_broadcast(pos, dim, &name, runtime);
        true
    }

    fn set_block_named(&mut self, pos: BlockPos, dim: i32, name: &str) {
        let states = self.block_states_at(pos, dim);
        let runtime = registry().runtime_id(name, &states);
        self.set_block_broadcast(pos, dim, name, runtime);
    }

    fn send_text(&self, addr: SocketAddr, msg: &str) {
        if let Some(player) = self.players.get(&addr) {
            player.send_packet(text_packet(msg, None));
        }
    }

    fn replace_held(&mut self, addr: SocketAddr, name: &str, meta: u32) {
        let slot = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            if player.state.gamemode == 1 {
                return;
            }
            let slot = player.inv.selected_slot % 9;
            player.inv.inventory[slot] =
                Some(ItemStack::new(name, 1, meta));
            slot
        };
        self.sync_slot(addr, slot);
    }

    fn give_or_drop(&mut self, addr: SocketAddr, stack: ItemStack) {
        let (leftover, pos, dim) = {
            let Some(player) = self.players.get_mut(&addr) else {
                return;
            };
            (player.inv.add_to_inventory(&stack),
             player.state.position, player.dimension)
        };
        if leftover > 0 {
            self.spawn_item_entity(
                ItemStack::new(stack.name.clone(), leftover, stack.meta),
                [pos.0 as f64, pos.1 as f64 + 0.5, pos.2 as f64],
                [0.0, 0.1, 0.0], 10, dim);
        }
        self.sync_inventory(addr);
    }

    fn drop_at_block(&mut self, pos: BlockPos, dim: i32,
                     name: &str, count: i32) {
        if count > 0 {
            self.spawn_item_entity(
                ItemStack::new(name, count, 0),
                [pos.0 as f64 + 0.5, pos.1 as f64 + 0.5,
                 pos.2 as f64 + 0.5],
                [0.0, 0.1, 0.0], 10, dim);
        }
    }

    /// Prime TNT: remove block, explode after the vanilla fuse.
    fn prime_tnt(&mut self, pos: BlockPos, dim: i32) {
        self.set_block_named(pos, dim, "minecraft:air");
        self.pending_explosions.push((
            self.total_ticks
                + inventory::items::TNT_FUSE_TICKS as u64,
            [pos.0 as f64 + 0.5, pos.1 as f64 + 0.5,
             pos.2 as f64 + 0.5], dim));
    }

    /// Redstone basics: lever/button power propagates through
    /// adjacent redstone wire (items::propagate_wire, decay 1/wire)
    /// and triggers dispenser/dropper/TNT touching a powered cell.
    /// No repeater/comparator/piston execution yet (honest limit).
    fn redstone_trigger(&mut self, source: BlockPos, dim: i32) {
        use std::collections::HashSet;
        let mut wires: HashSet<(i32, i32, i32)> = HashSet::new();
        for dx in -16..=16 {
            for dy in -4..=4 {
                for dz in -16..=16 {
                    let p = (source.0 + dx, source.1 + dy,
                             source.2 + dz);
                    if self.world.block_name(p.0, p.1, p.2, dim)
                        == "minecraft:redstone_wire"
                    {
                        wires.insert(p);
                    }
                }
            }
        }
        let powered = inventory::items::propagate_wire(
            &[(source, 15)], &wires);
        let mut cells: Vec<BlockPos> = vec![source];
        cells.extend(powered.keys().copied());
        let mut targets: Vec<BlockPos> = Vec::new();
        for c in cells {
            for d in [(1,0,0),(-1,0,0),(0,1,0),(0,-1,0),
                      (0,0,1),(0,0,-1)] {
                let p = (c.0 + d.0, c.1 + d.1, c.2 + d.2);
                let name = self.world.block_name(p.0, p.1, p.2, dim);
                let short = name.rsplit(':').next().unwrap_or(&name);
                if matches!(short, "dispenser" | "dropper" | "tnt")
                    && !targets.contains(&p)
                {
                    targets.push(p);
                }
            }
        }
        for p in targets {
            let name = self.world.block_name(p.0, p.1, p.2, dim);
            let short = name.rsplit(':').next().unwrap_or(&name)
                .to_string();
            match short.as_str() {
                "tnt" => self.prime_tnt(p, dim),
                "dispenser" | "dropper" => {
                    self.dispense_from(p, dim, &short)
                }
                _ => {}
            }
        }
    }

    /// One dispenser/dropper shot (containers::dispense_one +
    /// items::dispenser_action). Facing: +Z front approximation
    /// (block facing state not decoded yet).
    fn dispense_from(&mut self, pos: BlockPos, dim: i32, short: &str) {
        use inventory::items::DispenserAction;
        let kind = if short == "dropper" {
            ContainerKind::Dropper
        } else {
            ContainerKind::Dispenser
        };
        let cpos = containers::BlockPos::new(dim, pos.0, pos.1, pos.2);
        let seed = self.total_ticks.wrapping_mul(2654435761)
            ^ (pos.0 as u64) << 16 ^ (pos.2 as u64);
        let shot = {
            let e = self.containers.get_or_create(kind, cpos);
            e.dispense_one(seed)
        };
        let Some((stack, action)) = shot else { return };
        let front = [pos.0 as f64 + 0.5, pos.1 as f64 + 0.5,
                     pos.2 as f64 + 1.5];
        match action {
            DispenserAction::ShootArrow
            | DispenserAction::ShootFirework
            | DispenserAction::ThrowPotion
            | DispenserAction::ThrowEggSnowball
            | DispenserAction::ThrowXpBottle
            | DispenserAction::ThrowWindCharge => {
                let kind_name = match action {
                    DispenserAction::ShootArrow => "minecraft:arrow",
                    DispenserAction::ShootFirework =>
                        "minecraft:firework_rocket",
                    DispenserAction::ThrowEggSnowball => {
                        if stack.name.contains("egg") {
                            "minecraft:egg"
                        } else { "minecraft:snowball" }
                    }
                    DispenserAction::ThrowXpBottle =>
                        "minecraft:xp_bottle",
                    DispenserAction::ThrowWindCharge =>
                        "minecraft:wind_charge",
                    _ => stack.name.as_str(),
                }.to_string();
                let id = self.next_runtime_id();
                let mut proj = Projectile::new(
                    id, &kind_name, front, [0.0, 0.1, 1.5],
                    None, 9.0, dim);
                proj.dimension = dim;
                if action == DispenserAction::ThrowPotion {
                    let form = if stack.name.contains("lingering") {
                        inventory::items::PotionForm::Lingering
                    } else {
                        inventory::items::PotionForm::Splash
                    };
                    proj.effect = inventory::items::
                        potion_kind_from_aux(stack.meta)
                        .and_then(inventory::items::potion_def)
                        .and_then(|d| d.effect.map(|e| (
                            e.to_string(), d.amplifier,
                            inventory::items::potion_duration_ticks(
                                &d, form))));
                }
                let packet = add_actor_packet(&proj.actor_state());
                self.dims[dim_idx(dim)].projectiles.push(proj);
                self.broadcast(packet, None, Some(dim));
            }
            DispenserAction::Ignite => {
                let p = (pos.0, pos.1, pos.2 + 1);
                if self.world.block_name(p.0, p.1, p.2, dim)
                    == "minecraft:air"
                {
                    self.set_block_named(p, dim, "minecraft:fire");
                }
            }
            DispenserAction::SpawnMob => {
                if stack.name == "minecraft:tnt" {
                    self.pending_explosions.push((
                        self.total_ticks
                            + inventory::items::TNT_FUSE_TICKS as u64,
                        front, dim));
                } else if let Some(mob) =
                    inventory::gameplay::spawn_egg_entity(&stack.name)
                {
                    self.spawn_mob(&mob, front, dim,
                        false, false, None, None);
                }
            }
            DispenserAction::PlaceFluid => {
                if let Some((Some(block), mob)) =
                    inventory::items::bucket_empty(&stack.name)
                {
                    let p = (pos.0, pos.1, pos.2 + 1);
                    self.set_block_named(p, dim, block);
                    if let Some(mob) = mob {
                        self.spawn_mob(mob, front, dim,
                            false, false, None, None);
                    }
                }
                // Empty bucket returns to the dispenser.
                let e = self.containers.get_or_create(kind, cpos);
                for slot in e.slots.iter_mut() {
                    if slot.is_none() {
                        *slot = Some(containers::Stack::new(
                            "minecraft:bucket", 1));
                        break;
                    }
                }
            }
            _ => {
                self.spawn_item_entity(
                    ItemStack::new(stack.name.clone(), stack.count,
                        stack.meta),
                    front, [0.0, 0.1, 0.2], 10, dim);
            }
        }
    }

    /// Hand interaction with the clicked block itself (doors, beds,
    /// lever/button/repeater/comparator, cake, composter, cauldron,
    /// beehive, jukebox, berries/cocoa, respawn anchor, TNT).
    fn try_hand_block(&mut self, addr: SocketAddr, pos: BlockPos,
                      dim: i32, clicked: &str,
                      held: Option<&str>, mode: i32) -> bool {
        use inventory::items::{self, BlockInteract};
        let short = clicked.rsplit(':').next().unwrap_or(clicked);
        match items::block_interact(clicked) {
            BlockInteract::ToggleOpen => {
                if !items::hand_toggleable(clicked) {
                    self.resync_blocks(addr, pos);
                    return true;
                }
                let now = self.state_int_at(pos, dim, "open_bit");
                self.set_block_state_int(pos, dim, "open_bit", 1 - now);
                if short.ends_with("_door") {
                    for dy in [1, -1] {
                        let p = (pos.0, pos.1 + dy, pos.2);
                        if self.world.block_name(p.0, p.1, p.2, dim)
                            == clicked
                        {
                            self.set_block_state_int(
                                p, dim, "open_bit", 1 - now);
                        }
                    }
                }
                true
            }
            BlockInteract::Bed => {
                let is_night = self.time_of_day >= 12542
                    || self.weather == "thunder";
                let monsters = self.dims[dim_idx(dim)].mobs.iter()
                    .any(|m| !m.dead
                        && entities::dist(m.position,
                            [pos.0 as f64, pos.1 as f64, pos.2 as f64])
                            < 8.0
                        && matches!(m.short.as_str(),
                            "zombie" | "skeleton" | "spider"
                            | "creeper" | "husk" | "stray" | "drowned"
                            | "witch" | "pillager" | "zombie_villager"));
                match items::bed_use(dim, is_night, false, monsters) {
                    items::BedUse::Explode => {
                        if self.gamerule_bool(
                            "respawnblocksexplode", true)
                        {
                            self.set_block_named(
                                pos, dim, "minecraft:air");
                            self.explode(
                                [pos.0 as f64 + 0.5, pos.1 as f64 + 0.5,
                                 pos.2 as f64 + 0.5],
                                5.0, dim, true, None);
                        } else {
                            self.send_text(addr,
                                "You can only sleep at night");
                        }
                    }
                    items::BedUse::MonstersNearby => {
                        self.send_text(addr,
                            "You may not rest now; there are monsters nearby");
                    }
                    items::BedUse::Sleep
                    | items::BedUse::SetRespawnOnly => {
                        if let Some(player) = self.players.get_mut(&addr) {
                            player.spawnpoint = Some((
                                pos.0 as f32 + 0.5,
                                pos.1 as f32 + 1.0,
                                pos.2 as f32 + 0.5));
                            player.spawnpoint_dimension = dim;
                        }
                        if is_night {
                            self.time_of_day = 0;
                            self.broadcast(
                                set_time_packet(0), None, None);
                            self.send_text(addr,
                                "Respawn point set. Good morning!");
                        } else {
                            self.send_text(addr,
                                "Respawn point set. You can only sleep at night");
                        }
                    }
                    _ => {}
                }
                true
            }
            BlockInteract::Redstone => {
                if short == "lever" {
                    let now = self.state_int_at(pos, dim, "open_bit");
                    self.set_block_state_int(
                        pos, dim, "open_bit", 1 - now);
                    if now == 0 {
                        self.redstone_trigger(pos, dim);
                    }
                    true
                } else if short.ends_with("_button") {
                    if self.state_int_at(
                        pos, dim, "button_pressed_bit") == 0
                    {
                        self.set_block_state_int(
                            pos, dim, "button_pressed_bit", 1);
                        let pulse =
                            items::button_pulse_ticks(clicked) as u64;
                        self.pending_block_resets.push((
                            self.total_ticks + pulse, pos, dim,
                            "button_pressed_bit".to_string()));
                        self.redstone_trigger(pos, dim);
                    }
                    true
                } else if short.contains("repeater") {
                    let cur = self.state_int_at(
                        pos, dim, "repeater_delay");
                    self.set_block_state_int(pos, dim,
                        "repeater_delay", (cur + 1) % 4);
                    true
                } else if short.contains("comparator") {
                    let cur = self.state_int_at(
                        pos, dim, "output_subtract_bit");
                    self.set_block_state_int(pos, dim,
                        "output_subtract_bit", 1 - cur);
                    true
                } else if short == "tnt" {
                    if held == Some("minecraft:flint_and_steel")
                        || held == Some("minecraft:fire_charge")
                    {
                        self.prime_tnt(pos, dim);
                        if held == Some("minecraft:fire_charge") {
                            self.consume_one_held(addr);
                        } else {
                            self.damage_held(addr, 1);
                        }
                    }
                    true
                } else {
                    false
                }
            }
            BlockInteract::HandUse => {
                self.try_hand_use_block(
                    addr, pos, dim, clicked, held, mode)
            }
            _ => false,
        }
    }

    fn try_hand_use_block(&mut self, addr: SocketAddr, pos: BlockPos,
                          dim: i32, clicked: &str,
                          held: Option<&str>, mode: i32) -> bool {
        use inventory::items;
        let short = clicked.rsplit(':').next().unwrap_or(clicked);
        match short {
            "cake" => {
                let hunger = self.players.get(&addr)
                    .map(|p| p.state.hunger).unwrap_or(20.0);
                if mode == 0 && hunger >= 20.0 {
                    return true;
                }
                let bites = self.state_int_at(pos, dim, "bite_counter");
                if bites >= 6 {
                    self.set_block_named(pos, dim, "minecraft:air");
                } else {
                    self.set_block_state_int(
                        pos, dim, "bite_counter", bites + 1);
                }
                if let Some(player) = self.players.get_mut(&addr) {
                    player.state.hunger =
                        (player.state.hunger + 2.0).min(20.0);
                    player.state.saturation =
                        (player.state.saturation + 0.4)
                            .min(player.state.hunger);
                    player.sync_state();
                    let packets = vec![
                        set_health_packet(player.state.health.ceil()),
                        update_attributes_packet(&player.state),
                    ];
                    player.send_batch(packets);
                }
                true
            }
            "composter" => {
                let level = self.state_int_at(
                    pos, dim, "composter_fill_level");
                if level >= 8 {
                    self.set_block_state_int(
                        pos, dim, "composter_fill_level", 0);
                    self.drop_at_block(
                        pos, dim, "minecraft:bone_meal", 1);
                    return true;
                }
                let Some(held_name) = held else { return true };
                let Some(chance) = items::compost_chance(held_name)
                else { return true };
                self.consume_one_held(addr);
                if level == 0 || self.rng.chance(chance) {
                    self.set_block_state_int(pos, dim,
                        "composter_fill_level", (level + 1).min(8));
                }
                true
            }
            "cauldron" => self.try_cauldron(addr, pos, dim, held),
            "beehive" | "bee_nest" => {
                let honey = self.state_int_at(pos, dim, "honey_level");
                if honey >= 5 {
                    match held {
                        Some("minecraft:glass_bottle") => {
                            self.replace_held(
                                addr, "minecraft:honey_bottle", 0);
                            self.set_block_state_int(
                                pos, dim, "honey_level", 0);
                        }
                        Some("minecraft:shears") => {
                            self.drop_at_block(
                                pos, dim, "minecraft:honeycomb", 3);
                            self.damage_held(addr, 1);
                            self.set_block_state_int(
                                pos, dim, "honey_level", 0);
                        }
                        _ => {}
                    }
                }
                true
            }
            "jukebox" => {
                let cpos = containers::BlockPos::new(
                    dim, pos.0, pos.1, pos.2);
                let existing = self.containers
                    .get_or_create(ContainerKind::Jukebox, cpos)
                    .slots[0].clone();
                match (existing, held) {
                    (None, Some(h)) if h.contains("music_disc") => {
                        self.containers.get_mut(&cpos).unwrap()
                            .slots[0] = Some(
                                containers::Stack::new(h, 1));
                        self.consume_one_held(addr);
                    }
                    (Some(disc), _) => {
                        self.containers.get_mut(&cpos).unwrap()
                            .slots[0] = None;
                        self.drop_at_block(pos, dim, &disc.name, 1);
                    }
                    _ => {}
                }
                true
            }
            "sweet_berry_bush" => {
                let growth = self.state_int_at(pos, dim, "growth");
                if growth >= 2 {
                    let n = if growth >= 3 {
                        self.rng.randint(2, 3)
                    } else { 1 };
                    self.drop_at_block(
                        pos, dim, "minecraft:sweet_berries", n);
                    self.set_block_state_int(pos, dim, "growth", 1);
                }
                true
            }
            "cocoa" => {
                let age = self.state_int_at(pos, dim, "age");
                if age >= 2 {
                    self.drop_at_block(
                        pos, dim, "minecraft:cocoa_beans", 3);
                    self.set_block_state_int(pos, dim, "age", 0);
                }
                true
            }
            "respawn_anchor" => {
                let charge = self.state_int_at(
                    pos, dim, "respawn_anchor_charge");
                if held == Some("minecraft:glowstone") && charge < 4 {
                    self.consume_one_held(addr);
                    self.set_block_state_int(pos, dim,
                        "respawn_anchor_charge", charge + 1);
                } else if dim == 1 && charge > 0 {
                    if let Some(player) = self.players.get_mut(&addr) {
                        player.spawnpoint = Some((
                            pos.0 as f32 + 0.5, pos.1 as f32 + 1.0,
                            pos.2 as f32 + 0.5));
                        player.spawnpoint_dimension = dim;
                    }
                    self.send_text(addr, "Respawn point set");
                } else if dim != 1
                    && self.gamerule_bool("respawnblocksexplode", true)
                {
                    self.set_block_named(pos, dim, "minecraft:air");
                    self.explode(
                        [pos.0 as f64 + 0.5, pos.1 as f64 + 0.5,
                         pos.2 as f64 + 0.5], 5.0, dim, true, None);
                }
                true
            }
            "end_portal_frame" => {
                if held == Some("minecraft:ender_eye")
                    && self.state_int_at(
                        pos, dim, "end_portal_eye_bit") == 0
                {
                    self.set_block_state_int(
                        pos, dim, "end_portal_eye_bit", 1);
                    self.consume_one_held(addr);
                }
                true
            }
            "campfire" | "soul_campfire" => {
                let Some(held_name) = held else { return true };
                if crafting::cook_result(
                    RecipeKind::Campfire, held_name).is_none()
                {
                    return true;
                }
                let cpos = containers::BlockPos::new(
                    dim, pos.0, pos.1, pos.2);
                let mut placed = false;
                {
                    let e = self.containers.get_or_create(
                        ContainerKind::Campfire, cpos);
                    if let Some(slot) = e.slots.iter_mut()
                        .find(|s| s.is_none())
                    {
                        *slot = Some(containers::Stack::new(
                            held_name, 1));
                        placed = true;
                    }
                }
                if placed {
                    self.consume_one_held(addr);
                }
                true
            }
            "decorated_pot" => {
                let Some(held_name) = held else { return true };
                let cpos = containers::BlockPos::new(
                    dim, pos.0, pos.1, pos.2);
                let mut consumed = false;
                {
                    let e = self.containers.get_or_create(
                        ContainerKind::DecoratedPot, cpos);
                    match &mut e.slots[0] {
                        None => {
                            e.slots[0] = Some(
                                containers::Stack::new(held_name, 1));
                            consumed = true;
                        }
                        Some(s) if s.name == held_name
                            && s.count < 64 =>
                        {
                            s.count += 1;
                            consumed = true;
                        }
                        _ => {}
                    }
                }
                if consumed {
                    self.consume_one_held(addr);
                }
                true
            }
            _ => false,
        }
    }

    fn try_cauldron(&mut self, addr: SocketAddr, pos: BlockPos,
                    dim: i32, held: Option<&str>) -> bool {
        let level = self.state_int_at(pos, dim, "fill_level");
        let liquid = self.state_int_at(pos, dim, "cauldron_liquid");
        match held {
            Some("minecraft:water_bucket") if level < 6 => {
                self.set_block_state_int(pos, dim, "cauldron_liquid", 0);
                self.set_block_state_int(pos, dim, "fill_level", 6);
                self.replace_held(addr, "minecraft:bucket", 0);
            }
            Some("minecraft:lava_bucket") if level == 0 => {
                self.set_block_state_int(pos, dim, "cauldron_liquid", 1);
                self.set_block_state_int(pos, dim, "fill_level", 6);
                self.replace_held(addr, "minecraft:bucket", 0);
            }
            Some("minecraft:bucket") if level >= 6 => {
                let filled = match liquid {
                    1 => "minecraft:lava_bucket",
                    2 => "minecraft:powder_snow_bucket",
                    _ => "minecraft:water_bucket",
                };
                self.set_block_state_int(pos, dim, "fill_level", 0);
                self.replace_held(addr, filled, 0);
            }
            Some("minecraft:glass_bottle")
                if level > 0 && liquid == 0 =>
            {
                self.set_block_state_int(
                    pos, dim, "fill_level", level - 1);
                self.replace_held(addr, "minecraft:potion", 0);
            }
            Some("minecraft:potion") if level < 6 => {
                let meta = self.players.get(&addr)
                    .and_then(|p| p.inv.held_item().map(|s| s.meta))
                    .unwrap_or(1);
                if meta == 0 {
                    self.set_block_state_int(
                        pos, dim, "cauldron_liquid", 0);
                    self.set_block_state_int(
                        pos, dim, "fill_level", (level + 1).min(6));
                    self.replace_held(
                        addr, "minecraft:glass_bottle", 0);
                }
            }
            _ => {}
        }
        true
    }

    /// Held-item-on-block actions (hoe/shovel/axe/shears/bone meal/
    /// bucket/bottle/brush/fire charge). True when handled.
    fn try_item_on_block(&mut self, addr: SocketAddr, pos: BlockPos,
                         face: i64, dim: i32, clicked: &str,
                         held: &str, mode: i32) -> bool {
        use inventory::items::{self, ItemOnBlock};
        let above_air = is_replaceable(&self.world.block_name(
            pos.0, pos.1 + 1, pos.2, dim));
        match items::item_on_block(held, clicked) {
            ItemOnBlock::Till if above_air => {
                self.set_block_named(pos, dim, "minecraft:farmland");
                self.damage_held(addr, 1);
                true
            }
            ItemOnBlock::Path if above_air => {
                self.set_block_named(pos, dim, "minecraft:dirt_path");
                self.damage_held(addr, 1);
                true
            }
            ItemOnBlock::StripLog => {
                if let Some(v) = items::stripped_variant(clicked) {
                    if registry().blocks.contains_key(&v) {
                        self.set_block_named(pos, dim, &v);
                        self.damage_held(addr, 1);
                        return true;
                    }
                }
                false
            }
            ItemOnBlock::Scrape => {
                if let Some(v) = items::scraped_variant(clicked) {
                    if registry().blocks.contains_key(&v) {
                        self.set_block_named(pos, dim, &v);
                        self.damage_held(addr, 1);
                        return true;
                    }
                }
                false
            }
            ItemOnBlock::ShearsUse => {
                let short = clicked.rsplit(':').next().unwrap_or("");
                if short == "pumpkin" {
                    self.set_block_named(
                        pos, dim, "minecraft:carved_pumpkin");
                    self.drop_at_block(
                        pos, dim, "minecraft:pumpkin_seeds", 4);
                    self.damage_held(addr, 1);
                    true
                } else {
                    false
                }
            }
            ItemOnBlock::BoneMeal => {
                if !items::bone_meal_works(clicked) {
                    return false;
                }
                let short = clicked.rsplit(':').next().unwrap_or("");
                if short == "grass_block" {
                    let mut placed = 0;
                    for _ in 0..24 {
                        let dx = self.rng.randint(-3, 3);
                        let dz = self.rng.randint(-3, 3);
                        let cell = (pos.0 + dx, pos.1 + 1, pos.2 + dz);
                        let below = self.world.block_name(
                            cell.0, cell.1 - 1, cell.2, dim);
                        if below == "minecraft:grass_block"
                            && is_replaceable(&self.world.block_name(
                                cell.0, cell.1, cell.2, dim))
                        {
                            let plant = if self.rng.chance(0.1) {
                                "minecraft:dandelion"
                            } else if self.rng.chance(0.1) {
                                "minecraft:poppy"
                            } else {
                                "minecraft:short_grass"
                            };
                            let rt = registry().runtime_id(plant, &[]);
                            self.set_block_broadcast(
                                cell, dim, plant, rt);
                            placed += 1;
                        }
                    }
                    if placed > 0 {
                        self.consume_one_held(addr);
                    }
                    return true;
                }
                for key in ["growth", "age"] {
                    let states = self.block_states_at(pos, dim);
                    if states.iter().any(|(k, _)| k == key) {
                        let cur = self.state_int_at(pos, dim, key);
                        let max = if short == "sweet_berry_bush"
                            || short == "cocoa" { 2 } else { 7 };
                        if cur < max {
                            let next = (cur
                                + self.rng.randint(2, 5) as i64).min(max);
                            self.set_block_state_int(
                                pos, dim, key, next);
                            self.consume_one_held(addr);
                        }
                        return true;
                    }
                }
                false
            }
            ItemOnBlock::BucketFill => {
                if let Some(filled) = items::bucket_fill(clicked) {
                    self.set_block_named(pos, dim, "minecraft:air");
                    self.replace_held(addr, filled, 0);
                    true
                } else {
                    false
                }
            }
            ItemOnBlock::BucketEmpty => {
                let short = held.rsplit(':').next().unwrap_or("");
                if matches!(short, "water_bucket" | "lava_bucket"
                            | "powder_snow_bucket")
                {
                    return false;
                }
                if let Some((block, mob)) = items::bucket_empty(held) {
                    let target = if is_replaceable(clicked) {
                        pos
                    } else {
                        let off = FACE_OFFSETS[face as usize];
                        (pos.0 + off.0, pos.1 + off.1, pos.2 + off.2)
                    };
                    if let Some(b) = block {
                        let rt = registry().runtime_id(b, &[]);
                        self.set_block_broadcast(target, dim, b, rt);
                    }
                    if let Some(m) = mob {
                        self.spawn_mob(m,
                            [target.0 as f64 + 0.5, target.1 as f64,
                             target.2 as f64 + 0.5],
                            dim, false, false, None, Some(true));
                    }
                    self.replace_held(addr, "minecraft:bucket", 0);
                    true
                } else {
                    false
                }
            }
            ItemOnBlock::BottleFill => {
                if let Some(filled) = items::bottle_fill(clicked) {
                    if clicked.ends_with("cauldron") {
                        return self.try_cauldron(
                            addr, pos, dim, Some(held));
                    }
                    if clicked.contains("beehive")
                        || clicked.contains("bee_nest")
                    {
                        return self.try_hand_use_block(
                            addr, pos, dim, clicked, Some(held), mode);
                    }
                    self.replace_held(addr, filled, 0);
                    true
                } else {
                    false
                }
            }
            ItemOnBlock::FireCharge => {
                let off = FACE_OFFSETS[face as usize];
                let target = (pos.0 + off.0, pos.1 + off.1,
                              pos.2 + off.2);
                if self.try_ignite_portal(addr, target) {
                    self.consume_one_held(addr);
                    return true;
                }
                if is_replaceable(&self.world.block_name(
                    target.0, target.1, target.2, dim))
                {
                    let rt = registry().runtime_id(
                        "minecraft:fire", &[]);
                    self.set_block_broadcast(
                        target, dim, "minecraft:fire", rt);
                    self.consume_one_held(addr);
                    true
                } else {
                    false
                }
            }
            ItemOnBlock::BrushUse => {
                let short = clicked.rsplit(':').next().unwrap_or("");
                let base = match short {
                    "suspicious_sand" => Some("minecraft:sand"),
                    "suspicious_gravel" => Some("minecraft:gravel"),
                    _ => None,
                };
                if let Some(base) = base {
                    self.set_block_named(pos, dim, base);
                    let loot = self.rng.choice(&[
                        "minecraft:emerald", "minecraft:gold_nugget",
                        "minecraft:iron_nugget", "minecraft:flint",
                        "minecraft:stick", "minecraft:wheat",
                        "minecraft:coal", "minecraft:clay_ball",
                    ]).to_string();
                    self.drop_at_block(pos, dim, &loot, 1);
                    self.damage_held(addr, 1);
                    true
                } else {
                    false
                }
            }
            ItemOnBlock::EnderEye => {
                clicked.ends_with("end_portal_frame")
            }
            _ => false,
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
        if !sneaking {
            // Block containers open for real (ContainerOpen with the
            // block position + InventoryContent). Campfire and
            // chiseled bookshelf have slots but no window in vanilla
            // (items are placed by hand), so they fall through.
            if let Some(kind) = ContainerKind::from_block(&clicked_name) {
                if kind.slot_count() > 0
                    && !matches!(kind, ContainerKind::Campfire
                                 | ContainerKind::ChiseledBookshelf
                                 | ContainerKind::Jukebox
                                 | ContainerKind::DecoratedPot)
                {
                    return self.open_container(addr, pos, dim, kind);
                }
            }
            // 0.6.1: doors/beds/lever/button/cake/composter/
            // cauldron/beehive/jukebox/... actually interact now.
            if self.try_hand_block(addr, pos, dim, &clicked_name,
                                   held_name.as_deref(), mode)
            {
                return true;
            }
            if INTERACTIVE_BLOCKS.contains(&clicked_name.as_str())
                || clicked_name.ends_with("_shulker_box")
            {
                // Interactive but not a container we open
                // (fletching table...): roll back prediction.
                // Return true so the caller does not fall through
                // to air-use (eating while clicking a bed).
                self.resync_blocks(addr, pos);
                return true;
            }
        }
        let Some(held_name) = held_name else {
            return false;
        };
        // 0.6.1: hoe/shovel/axe/shears/bone-meal/bucket/bottle/
        // brush/fire-charge on the clicked block.
        if self.try_item_on_block(addr, pos, face, dim,
                                  &clicked_name, &held_name, mode)
        {
            return true;
        }
        // Spawn eggs: spawn the mob in the cell next to the clicked
        // face (or in the clicked cell if it is replaceable, e.g.
        // water), consuming one egg outside creative.
        if let Some(entity) =
            inventory::gameplay::spawn_egg_entity(&held_name)
        {
            let target = if is_replaceable(&clicked_name) {
                pos
            } else {
                let off = FACE_OFFSETS[face as usize];
                (pos.0 + off.0, pos.1 + off.1, pos.2 + off.2)
            };
            let id = self.spawn_mob(
                &entity,
                [target.0 as f64 + 0.5, target.1 as f64,
                 target.2 as f64 + 0.5],
                dim, false, false, None, Some(true));
            if id != 0 {
                self.consume_one_held(addr);
                return true;
            }
            self.resync_blocks(addr, pos);
            return false;
        }
        // Entity-placing items (armor stand, boats, minecarts,
        // paintings/frames, end crystal): these are not blocks, so
        // item_to_block_name returns None and placement used to
        // silently resync. Spawn via the mob/entity path with
        // vanilla attachment: paintings/frames stick to the
        // clicked face (no gravity, pop off if support goes),
        // minecarts snap onto rails, boats float via tick_vehicles.
        if let Some(entity) =
            inventory::gameplay::entity_place_item(&held_name)
        {
            let short = held_name.rsplit(':').next().unwrap_or("");
            let kind: &str = match entity.as_str() {
                // Keep the exact minecart variant; boats collapse to
                // the generic boat entity (wood variant not modelled).
                "minecart" | "chest_minecart" | "hopper_minecart"
                | "tnt_minecart" | "command_block_minecart" => short,
                "item_frame" => "item_frame",
                "glow_item_frame" => "glow_item_frame",
                other => other,
            };
            let attached = entity == "painting"
                || entity.ends_with("item_frame");
            // Paintings need a wall; frames any solid face.
            if attached {
                let support_ok = entities::is_solid_block_name(
                    &clicked_name)
                    && (entity != "painting" || (2..=5).contains(&face));
                if !support_ok {
                    self.resync_blocks(addr, pos);
                    return false;
                }
            }
            let player_yaw = self.players.get(&addr)
                .map(|p| p.state.yaw).unwrap_or(0.0);
            let (position, yaw) = if entity == "armor_stand" {
                let (p, snapped) =
                    inventory::gameplay::armor_stand_placement(
                        [pos.0, pos.1, pos.2], face, player_yaw);
                (p, snapped)
            } else if attached {
                let off = FACE_OFFSETS[face as usize];
                let yaw = match face {
                    2 => 180.0, // north
                    3 => 0.0,   // south
                    4 => 90.0,  // west
                    5 => 270.0, // east
                    _ => player_yaw as f64,
                };
                ([pos.0 as f64 + 0.5 + off.0 as f64 * 0.56,
                  pos.1 as f64 + 0.5 + off.1 as f64 * 0.56,
                  pos.2 as f64 + 0.5 + off.2 as f64 * 0.56],
                 yaw as f32)
            } else {
                let target = if is_replaceable(&clicked_name) {
                    pos
                } else {
                    let off = FACE_OFFSETS[face as usize];
                    (pos.0 + off.0, pos.1 + off.1, pos.2 + off.2)
                };
                // Minecart snaps onto the rail it was placed on.
                let rail_y = if kind.contains("minecart") {
                    [target, pos].iter()
                        .find(|c| self.world.block_name(
                            c.0, c.1, c.2, dim).contains("rail"))
                        .map(|c| (c.0, c.1, c.2))
                } else {
                    None
                };
                match rail_y {
                    Some(c) => (
                        [c.0 as f64 + 0.5, c.1 as f64 + 0.0625,
                         c.2 as f64 + 0.5],
                        player_yaw),
                    None => (
                        [target.0 as f64 + 0.5, target.1 as f64,
                         target.2 as f64 + 0.5],
                        player_yaw),
                }
            };
            let cell = (position[0].floor() as i32,
                        position[1].floor() as i32,
                        position[2].floor() as i32);
            if entities::is_solid_block_name(
                &self.world.block_name(cell.0, cell.1, cell.2, dim))
                && !attached
            {
                self.resync_blocks(addr, pos);
                return false;
            }
            let motive = if entity == "painting" {
                self.pick_painting_motive(pos, face as i32, dim)
            } else {
                String::new()
            };
            let id = self.spawn_mob(
                kind, position, dim, false, false, None, Some(true));
            if id != 0 {
                if let Some(mob) = self.dims[dim_idx(dim)].mobs
                    .iter_mut().find(|m| m.runtime_id == id)
                {
                    mob.yaw = yaw as f64;
                    mob.head_yaw = yaw as f64;
                    if entity == "boat" || entity == "chest_boat" {
                        // Wood variant for the drop item.
                        mob.motive = held_name.clone();
                    }
                    if attached {
                        mob.attached_face = face as i32;
                        mob.no_gravity = true;
                        mob.velocity = [0.0; 3];
                        mob.motive = motive;
                        if face == 1 {
                            mob.pitch = -90.0; // floor frame
                        } else if face == 0 {
                            mob.pitch = 90.0; // ceiling frame
                        }
                    }
                }
                self.sync_mob_visibility(dim);
                self.consume_one_held(addr);
                return true;
            }
            self.resync_blocks(addr, pos);
            return false;
        }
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
        // Placing a container block creates its block entity right
        // away (chests pair into double chests; a hopper's output
        // faces the block it was placed against).
        if let Some(kind) = ContainerKind::from_block(&block_name) {
            let cpos = containers::BlockPos::new(
                dim, target.0, target.1, target.2);
            let e = self.containers.get_or_create(kind, cpos);
            if kind == ContainerKind::Hopper {
                e.facing = FACE_OFFSETS[opposite_face(face) as usize];
            }
            if matches!(kind, ContainerKind::Chest
                        | ContainerKind::TrappedChest) {
                self.containers.try_pair_chest(cpos);
            }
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
        // Food/drink via the canonical items::food_def table
        // (effects, container returns, eat time, always-edible).
        if let Some(def) = inventory::items::food_def(&name) {
            if mode == 0 && hunger >= 20.0 && !def.always_edible {
                return false;
            }
            let player = self.players.get_mut(&addr).unwrap();
            if player.eating.is_none() {
                player.eating = Some((name,
                    self.total_ticks + def.eat_ticks as u64));
                let pkt = actor_event_packet(player.runtime_id(), 57, 0);
                let dim = player.dimension;
                self.broadcast(pkt, None, Some(dim));
            }
            return true;
        }
        // Drinkable potion: meta = Bedrock potion_type aux.
        if name == "minecraft:potion" {
            let meta = self.players.get(&addr)
                .and_then(|p| p.inv.held_item().map(|s| s.meta))
                .unwrap_or(0);
            let player = self.players.get_mut(&addr).unwrap();
            if player.eating.is_none() {
                player.eating = Some((format!("potion#{}", meta),
                    self.total_ticks + 32));
                let pkt = actor_event_packet(player.runtime_id(), 57, 0);
                let dim = player.dimension;
                self.broadcast(pkt, None, Some(dim));
            }
            return true;
        }
        // Splash / lingering potion throw (effect scaled by form).
        if name == "minecraft:splash_potion"
            || name == "minecraft:lingering_potion"
        {
            let meta = self.players.get(&addr)
                .and_then(|p| p.inv.held_item().map(|s| s.meta))
                .unwrap_or(0);
            let form = if name.contains("lingering") {
                inventory::items::PotionForm::Lingering
            } else {
                inventory::items::PotionForm::Splash
            };
            let effect = inventory::items::potion_kind_from_aux(meta)
                .and_then(inventory::items::potion_def)
                .and_then(|d| d.effect.map(|e| (e.to_string(),
                    d.amplifier,
                    inventory::items::potion_duration_ticks(&d, form))));
            self.consume_one_held(addr);
            let id = self.throw_projectile(addr, &name, 0.7, 0.0);
            let dim = self.players.get(&addr)
                .map(|p| p.dimension).unwrap_or(0);
            if let Some(proj) = self.dims[dim_idx(dim)].projectiles
                .iter_mut().find(|p| p.runtime_id == id)
            {
                proj.effect = effect;
            }
            return true;
        }
        match name.as_str() {
            "minecraft:bow" | "minecraft:crossbow" => {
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
            "minecraft:trident" => {
                // Riptide needs water/rain (items::riptide_allowed);
                // otherwise throw (loyalty approximated by drop).
                let ench = self.players.get(&addr)
                    .map(|p| p.inv.held_enchantments())
                    .unwrap_or_default();
                let riptide = inventory::gameplay::enchant_level(
                    &ench, "riptide");
                if riptide > 0 {
                    let in_water = {
                        let p = self.players.get(&addr).unwrap();
                        let pos = p.state.position;
                        self.world.block_name(
                            pos.0.floor() as i32,
                            pos.1.floor() as i32,
                            pos.2.floor() as i32,
                            p.dimension).contains("water")
                            || self.weather != "clear"
                    };
                    if !inventory::items::riptide_allowed(
                        riptide, in_water)
                    {
                        return false;
                    }
                    // Launch along look (riptide dash).
                    let player = self.players.get_mut(&addr).unwrap();
                    let look = player.look_vector();
                    let boost = 1.2 + 0.6 * riptide as f64;
                    player.state.velocity = (
                        (look.0 * boost) as f32,
                        (look.1 * boost) as f32,
                        (look.2 * boost) as f32);
                    let pkt = set_actor_motion_packet(
                        player.runtime_id(), player.state.velocity);
                    player.send_packet(pkt);
                    self.damage_held(addr, 1);
                    return true;
                }
                if mode != 1 {
                    self.consume_one_held(addr);
                }
                self.throw_projectile(
                    addr, "minecraft:thrown_trident", 2.5,
                    inventory::items::TRIDENT_THROW_DAMAGE);
                true
            }
            "minecraft:wind_charge" => {
                self.consume_one_held(addr);
                self.throw_projectile(
                    addr, "minecraft:wind_charge", 1.5, 0.0);
                true
            }
            "minecraft:shield" => {
                let disabled = self.players.get(&addr)
                    .map(|p| self.total_ticks < p.shield_disabled_until)
                    .unwrap_or(false);
                if disabled {
                    return false;
                }
                self.players.get_mut(&addr).unwrap().blocking = true;
                true
            }
            "minecraft:goat_horn" => {
                self.send_text(addr, "🎺 *goat horn*");
                true
            }
            "minecraft:ominous_bottle" => {
                self.consume_one_held(addr);
                self.apply_effect_player(
                    addr, "bad_omen", 0, 100 * 60 * 20);
                true
            }
            "minecraft:empty_map" => {
                self.replace_held(addr, "minecraft:filled_map", 0);
                true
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
            "minecraft:firework_rocket" => {
                // Elytra boost while gliding; otherwise launch.
                let gliding = self.players.get(&addr)
                    .map(|p| p.gliding).unwrap_or(false);
                self.consume_one_held(addr);
                if gliding {
                    let player = self.players.get_mut(&addr).unwrap();
                    let look = player.look_vector();
                    let v = player.state.velocity;
                    let boosted = inventory::items::firework_boost(
                        (v.0 as f64, v.1 as f64, v.2 as f64), look, 1);
                    player.state.velocity = (boosted.0 as f32,
                        boosted.1 as f32, boosted.2 as f32);
                    let pkt = set_actor_motion_packet(
                        player.runtime_id(), player.state.velocity);
                    player.send_packet(pkt);
                } else {
                    self.throw_projectile(
                        addr, "minecraft:firework_rocket", 1.0, 0.0);
                }
                true
            }
            "minecraft:bundle" => {
                // Basic bundle: air-use inserts the first fitting
                // inventory stack (bundle_fits weight), or empties
                // one stored stack back when nothing fits / full.
                // Contents are per-player (no stack NBT yet).
                let weight: i32 = self.players.get(&addr)
                    .map(|p| p.bundle_contents.iter().map(|s|
                        inventory::items::bundle_weight_per_piece(
                            max_stack_size(&s.name)) * s.count).sum())
                    .unwrap_or(0);
                let candidate = self.players.get(&addr).and_then(|p| {
                    let held = p.inv.selected_slot % 9;
                    p.inv.inventory.iter().enumerate()
                        .find(|(i, s)| *i != held && s.as_ref()
                            .map(|s| s.name != "minecraft:bundle")
                            .unwrap_or(false))
                        .and_then(|(i, s)| s.clone().map(|s| (i, s)))
                });
                let inserted = match candidate {
                    Some((idx, stack)) => {
                        let fits = inventory::items::bundle_fits(
                            weight, &stack.name,
                            max_stack_size(&stack.name), stack.count);
                        if fits > 0 {
                            let player =
                                self.players.get_mut(&addr).unwrap();
                            if fits >= stack.count {
                                player.inv.inventory[idx] = None;
                            } else if let Some(s) =
                                &mut player.inv.inventory[idx]
                            {
                                s.count -= fits;
                            }
                            player.bundle_contents.push(
                                ItemStack::new(stack.name.clone(),
                                    fits, stack.meta));
                            true
                        } else { false }
                    }
                    None => false,
                };
                if !inserted {
                    let out = self.players.get_mut(&addr)
                        .and_then(|p| p.bundle_contents.pop());
                    if let Some(stack) = out {
                        self.give_or_drop(addr, stack);
                    } else {
                        self.send_text(addr, "Bundle is empty");
                    }
                }
                self.sync_inventory(addr);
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
            _ => {
                // Right-click equip: armor, elytra (chest), carved
                // pumpkin / mob heads (helmet), shield/totem
                // (offhand) via inventory::equip_slot.
                if let Some(slot) = inventory::equip_slot(&name) {
                    let player = self.players.get_mut(&addr).unwrap();
                    let held_slot = player.inv.selected_slot % 9;
                    let held_stack = player.inv.inventory[held_slot].take();
                    let old = if slot == 4 {
                        if player.inv.offhand.is_empty() {
                            player.inv.offhand.push(None);
                        }
                        player.inv.offhand[0].take()
                    } else {
                        player.inv.armor[slot].take()
                    };
                    if slot == 4 {
                        player.inv.offhand[0] = held_stack;
                    } else {
                        player.inv.armor[slot] = held_stack;
                    }
                    player.inv.inventory[held_slot] = old;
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
        if let Some(player) = self.players.get_mut(&addr) {
            player.blocking = false;
        }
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
            let held = self.players.get(&addr)
                .and_then(|p| p.held_name()).unwrap_or_default();
            let ench = self.players.get(&addr)
                .map(|p| p.inv.held_enchantments())
                .unwrap_or_default();
            let is_crossbow = held == "minecraft:crossbow";
            if is_crossbow {
                let qc = inventory::gameplay::enchant_level(
                    &ench, "quick_charge");
                if (drawn as i64)
                    < inventory::items::crossbow_charge_ticks(qc)
                {
                    return; // not fully charged yet
                }
            } else if drawn < 3 {
                return;
            }
            let mut power = (drawn as f64 / 20.0).min(1.0);
            power = (power * power + power * 2.0) / 3.0;
            if is_crossbow {
                power = 1.0;
            }
            if power < 0.1 {
                return;
            }
            let infinity = inventory::gameplay::enchant_level(
                &ench, "infinity") > 0 && !is_crossbow;
            let mode = self.players.get(&addr).unwrap().state.gamemode;
            if mode != 1 && !infinity {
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
            let power_ench = inventory::gameplay::enchant_level(
                &ench, "power");
            let dmg = if is_crossbow {
                9.0
            } else {
                inventory::items::arrow_damage(
                    power, power_ench, power >= 1.0)
            };
            let speed = if is_crossbow { 3.15 } else { 3.0 * power };
            let id = self.throw_projectile(
                addr, "minecraft:arrow", speed, dmg);
            // Flame: arrow ignites (effect slot carries fire ticks
            // via a marker the hit path does not read yet; burn is
            // applied through projectile damage cause in entities
            // for splash only) — record on the projectile.
            if inventory::gameplay::enchant_level(&ench, "flame") > 0 {
                let dim = self.players.get(&addr)
                    .map(|p| p.dimension).unwrap_or(0);
                if let Some(proj) = self.dims[dim_idx(dim)]
                    .projectiles.iter_mut()
                    .find(|p| p.runtime_id == id)
                {
                    proj.effect = Some((
                        "fire".to_string(), 0, 100));
                }
            }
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
        // Potion drink (encoded "potion#<aux>" by use_item_air).
        if let Some(aux) = name.strip_prefix("potion#")
            .and_then(|a| a.parse::<u32>().ok())
        {
            let held = self.players.get(&addr)
                .and_then(|p| p.held_name());
            if held.as_deref() != Some("minecraft:potion") {
                return;
            }
            self.consume_one_held(addr);
            self.give_or_drop(addr,
                ItemStack::new("minecraft:glass_bottle", 1, 0));
            if let Some(def) = inventory::items::potion_kind_from_aux(aux)
                .and_then(inventory::items::potion_def)
            {
                self.apply_potion_effect(addr, &def,
                    inventory::items::PotionForm::Drink, 1.0);
                if let Some((eff, amp, ticks)) =
                    inventory::items::potion_secondary_effect(def.kind)
                {
                    self.apply_effect_player(addr, eff, amp, ticks);
                }
            }
            return;
        }
        let held = self.players.get(&addr).and_then(|p| p.held_name());
        if held.as_deref() != Some(name.as_str()) {
            return;
        }
        let Some(def) = inventory::items::food_def(&name) else {
            return;
        };
        {
            let player = self.players.get_mut(&addr).unwrap();
            let (h, sat) = inventory::items::apply_food(
                player.state.hunger, player.state.saturation, &def);
            player.state.hunger = h;
            player.state.saturation = sat;
            if def.clears_all_effects {
                player.effects.clear();
            }
            if def.clears_poison {
                player.effects.remove("poison");
            }
            player.sync_state();
        }
        // Food side-effects (golden apple absorption/regen,
        // rotten-flesh hunger, pufferfish poison, ...).
        for fx in def.effects {
            if fx.chance >= 1.0 || self.rng.chance(fx.chance) {
                self.apply_effect_player(addr, fx.effect,
                    fx.amplifier, fx.duration_ticks);
            }
        }
        if def.teleports {
            let pos = self.players.get(&addr).unwrap().state.position;
            let target = (
                pos.0 + self.rng.uniform(-8.0, 8.0) as f32,
                pos.1,
                pos.2 + self.rng.uniform(-8.0, 8.0) as f32,
            );
            self.teleport(addr, target, None, None);
        }
        self.consume_one_held(addr);
        if let Some(ret) = def.returns {
            self.give_or_drop(addr, ItemStack::new(ret, 1, 0));
        }
        let player = self.players.get_mut(&addr).unwrap();
        player.sync_state();
        let packets = vec![
            set_health_packet(player.state.health.ceil()),
            update_attributes_packet(&player.state),
        ];
        player.send_batch(packets);
    }

    /// Apply one potion def to a player (instant heal/harm scaled
    /// by splash falloff factor; timed effects via MobEffect).
    fn apply_potion_effect(&mut self, addr: SocketAddr,
                           def: &inventory::items::PotionDef,
                           form: inventory::items::PotionForm,
                           factor: f64) {
        let Some(effect) = def.effect else { return };
        match effect {
            "instant_health" => {
                let heal = (4.0 * (def.amplifier as f64 + 1.0)
                    * factor) as f32;
                if let Some(player) = self.players.get_mut(&addr) {
                    player.state.health =
                        (player.state.health + heal).min(20.0);
                    player.sync_state();
                    let packets = vec![
                        set_health_packet(player.state.health.ceil()),
                        update_attributes_packet(&player.state),
                    ];
                    player.send_batch(packets);
                }
            }
            "instant_damage" => {
                let dmg = 6.0 * (def.amplifier as f64 + 1.0) * factor;
                self.damage_player(addr, dmg, "magic");
            }
            _ => {
                let ticks = (inventory::items::potion_duration_ticks(
                    def, form) as f64 * factor) as i64;
                if ticks > 0 {
                    self.apply_effect_player(
                        addr, effect, def.amplifier, ticks);
                }
            }
        }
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
            // Shield blocking: frontal melee/projectile damage is
            // negated while raised (axe disable handled in PvP).
            if player.blocking
                && matches!(cause, "player" | "mob" | "melee"
                            | "arrow" | "trident")
            {
                return 0.0;
            }
            let resistance = player
                .effects
                .get("resistance")
                .map(|(a, _)| a + 1)
                .unwrap_or(0);
            // Vanilla armor + toughness + enchantment EPF via
            // inventory/gameplay. Fall/starve/wither/drown/freeze/
            // worldborder/ender-pearl bypass armor points (feather
            // falling EPF still applies to fall).
            let dealt = match cause {
                "fall" => inventory::gameplay::damage_after_armor(
                    amount, 0, 0.0,
                    player.inv.protection_epf_total("fall"),
                    resistance),
                // Fire/lava bypass armor points; Fire Protection
                // EPF still applies (vanilla).
                "fire" | "lava" | "on_fire" | "in_fire" => {
                    inventory::gameplay::damage_after_armor(
                        amount, 0, 0.0,
                        player.inv.protection_epf_total("fire"),
                        resistance)
                }
                "starve" | "wither" | "drown" | "drowning"
                | "freeze" | "freezing" | "worldborder"
                | "ender_pearl" | "void" | "magic" => {
                    inventory::gameplay::damage_after_armor(
                        amount, 0, 0.0, 0, resistance)
                }
                _ => player.inv.damage_after_armor(
                    amount, cause, resistance),
            };
            if dealt <= 0.0 {
                return 0.0;
            }
            // Absorption hearts eat damage before health (void
            // bypasses, vanilla). Golden apple / totem / effect
            // grant the pool in apply_effect_player.
            let dealt = if cause == "void" {
                dealt
            } else {
                let (pool, to_health) = inventory::items::
                    damage_through_absorption(player.absorption, dealt);
                player.absorption = pool;
                to_health
            };
            if dealt <= 0.0 {
                player.sync_state();
                let pkt = update_attributes_packet(&player.state);
                player.send_packet(pkt);
                return amount;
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
        // Lava/fire-block damage ignites (burn state + visuals).
        if !dead {
            match cause {
                "lava" => self.ignite_player(addr, 300),
                "fire" | "in_fire" => self.ignite_player(addr, 160),
                _ => {}
            }
        }
        self.fire_plugin_after("entity.damage", json!({
            "entity": self.plugin_player_json(addr),
            "is_player": true, "amount": dealt, "cause": cause,
            "dead": dead,
        }));
        // Totem of undying rescue (main hand or offhand).
        let dead = if dead && cause != "void" {
            let has_totem = self.players.get(&addr).map(|player| {
                let held = player.inv.selected_slot % 9;
                player.inv.inventory[held].as_ref()
                    .map(|s| s.name.as_str())
                    == Some("minecraft:totem_of_undying")
                    || player.inv.offhand.first()
                        .and_then(|s| s.as_ref())
                        .map(|s| s.name.as_str())
                        == Some("minecraft:totem_of_undying")
            }).unwrap_or(false);
            if !has_totem {
                true // still dead; fall through to kill below
            } else {
            let totem_slot = {
                let player = self.players.get_mut(&addr).unwrap();
                let held = player.inv.selected_slot % 9;
                if player.inv.inventory[held].as_ref()
                    .map(|s| s.name.as_str())
                    == Some("minecraft:totem_of_undying")
                {
                    player.inv.inventory[held] = None;
                    Some(held)
                } else {
                    player.inv.offhand[0] = None;
                    None
                }
            };
            if let Some(slot) = totem_slot {
                self.sync_slot(addr, slot);
            }
            if let Some(player) = self.players.get_mut(&addr) {
                player.state.health = 1.0;
                player.fire_ticks = 0;
                player.sync_state();
                let packets = vec![
                    set_health_packet(1.0),
                    update_attributes_packet(&player.state),
                    actor_event_packet(player.runtime_id(), 65, 0),
                ];
                player.send_batch(packets);
            }
            for fx in inventory::items::totem_effects() {
                self.apply_effect_player(addr, fx.effect,
                    fx.amplifier, fx.duration_ticks);
            }
            false
            }
        } else {
            dead
        };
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
        self.dismount_vehicle(addr, false);
        if let Some(player) = self.players.get_mut(&addr) {
            player.fire_ticks = 0;
        }
        self.close_current_window(addr);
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
        self.dismount_vehicle(addr, false);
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
            // Own skin again after PLAYER_SPAWN, same as join: the
            // dimension change recreates the local player, and
            // without a fresh PlayerList entry it falls back to the
            // default skin until the pause menu reloads it.
            packets.push(player_list_packet(&player.state));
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

// ---------------------------------------------------------------------------
// World tick (Python tick_world + run loop session upkeep)
// ---------------------------------------------------------------------------

impl Game {
    /// Staggered heavy join packets (black-screen fix, testE):
    /// one packet every ~3s after PLAYER_SPAWN.
    fn tick_join_packets(&mut self) {
        let now = Instant::now();
        let due: Vec<SocketAddr> = self.players.values()
            .filter(|p| p.join_step.is_some()
                && p.join_next_at.map(|t| t <= now).unwrap_or(false))
            .map(|p| p.addr).collect();
        for addr in due {
            let step = self.players.get(&addr)
                .and_then(|p| p.join_step).unwrap_or(4);
            let names: Vec<String> = self.players.values()
                .map(|p| p.username().to_string()).collect();
            let pkt = match step {
                0 => available_commands_packet(
                    &commands::available_commands_def_with(
                        &names, self.plugins.command_defs())),
                1 => creative_content_packet(),
                2 => {
                    let Some(player) = self.players.get_mut(&addr)
                    else { continue };
                    player.sync_state();
                    player_list_packet(&player.state)
                }
                _ => crafting_data_packet(),
            };
            if let Some(player) = self.players.get_mut(&addr) {
                player.send_packet(pkt);
                if step >= 3 {
                    player.join_step = None;
                    player.join_next_at = None;
                } else {
                    player.join_step = Some(step + 1);
                    player.join_next_at =
                        Some(now + Duration::from_secs(3));
                }
            }
        }
    }

    fn tick_sessions(&mut self) {
        self.tick_join_packets();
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
            self.tick_glide(*addr);
            self.tick_vitals(*addr);
            self.tick_effects(*addr);
            self.tick_player_fire(*addr);
            self.tick_worldborder(*addr);
            self.tick_portals(*addr);
        }
        self.flush_all_chunk_queues(self.config().chunk_send_budget);
        self.tick_entities();
        self.tick_vehicles();
        if self.total_ticks % 20 == 0 {
            self.tick_attached_support();
        }
        self.tick_containers();
        if !self.pending_explosions.is_empty() {
            let now = self.total_ticks;
            let (due, pending): (Vec<_>, Vec<_>) = self
                .pending_explosions.drain(..)
                .partition(|(t, _, _)| *t <= now);
            self.pending_explosions = pending;
            for (_, pos, dim) in due {
                if self.gamerule_bool("tntexplodes", true) {
                    self.explode(pos,
                        inventory::items::TNT_POWER, dim, true, None);
                }
            }
        }
        if !self.pending_block_resets.is_empty() {
            let now = self.total_ticks;
            let (due, pending): (Vec<_>, Vec<_>) = self
                .pending_block_resets.drain(..)
                .partition(|(t, _, _, _)| *t <= now);
            self.pending_block_resets = pending;
            for (_, pos, dim, key) in due {
                self.set_block_state_int(pos, dim, &key, 0);
            }
        }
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

    /// Elytra glide step (items::elytra_glide_step); stops on
    /// ground / elytra removed. Client also predicts gliding.
    fn tick_glide(&mut self, addr: SocketAddr) {
        let Some(player) = self.players.get_mut(&addr) else {
            return;
        };
        if !player.gliding {
            return;
        }
        let elytra = player.inv.armor.get(1)
            .and_then(|s| s.as_ref())
            .map(|s| s.name.as_str()) == Some("minecraft:elytra");
        if !elytra || player.state.on_ground || player.dead {
            player.gliding = false;
            return;
        }
        let look = player.look_vector();
        let v = player.state.velocity;
        let nv = inventory::items::elytra_glide_step(
            (v.0 as f64, v.1 as f64, v.2 as f64), look);
        player.state.velocity =
            (nv.0 as f32, nv.1 as f32, nv.2 as f32);
        player.fall_distance = 0.0;
        let pkt = set_actor_motion_packet(
            player.runtime_id(), player.state.velocity);
        player.send_packet(pkt);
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
                    if name == "absorption" {
                        player.absorption = 0.0;
                    }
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
        self.tick_lingering_clouds();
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
        self.tick_raids(&ctx, &views);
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

    /// Raid wiring (HORIZON_MOB_AI.md hooks 1-2): Bad Omen near a
    /// villager starts a raid at the villager; each tick advances
    /// the Horizon wave machine and realises its actions as
    /// packets (boss bar, horn, Hero of the Village, loss text).
    /// Lingering clouds: shrink over 30s, re-apply effect every
    /// 5 ticks to players inside radius (instant effects damage).
    fn tick_lingering_clouds(&mut self) {
        for dim in 0..3 {
            let mut applies: Vec<([f64; 3], f64, String, i32, i64)> =
                Vec::new();
            {
                let clouds = &mut self.dims[dim_idx(dim)].clouds;
                clouds.retain_mut(|(cloud, pos, name, amp, ticks)| {
                    if cloud.tick() {
                        applies.push((*pos, cloud.radius,
                            name.clone(), *amp, *ticks));
                    }
                    cloud.ticks_left > 0
                });
            }
            for (pos, radius, name, amp, ticks) in applies {
                let targets: Vec<SocketAddr> = self.players.values()
                    .filter(|p| p.dimension == dim && p.spawned
                        && !p.dead
                        && entities::dist(
                            [p.state.position.0 as f64,
                             p.state.position.1 as f64,
                             p.state.position.2 as f64], pos)
                            <= radius + 0.5)
                    .map(|p| p.addr).collect();
                for addr in targets {
                    if name == "instant_damage" {
                        self.damage_player(addr, 3.0, "magic");
                    } else if name == "instant_health" {
                        if let Some(p) = self.players.get_mut(&addr) {
                            p.state.health = (p.state.health + 2.0)
                                .min(20.0);
                            p.sync_state();
                            let pkt = update_attributes_packet(&p.state);
                            p.send_packet(pkt);
                        }
                    } else {
                        // Refresh with remaining-ish duration; do
                        // not shorten a longer existing effect.
                        let cur = self.players.get(&addr)
                            .and_then(|p| p.effects.get(&name)
                                .map(|(_, t)| *t)).unwrap_or(0);
                        if ticks > cur {
                            self.apply_effect_player(
                                addr, &name, amp, ticks);
                        }
                    }
                }
            }
        }
    }

    fn tick_raids(&mut self, ctx: &TickContext, views: &[PlayerView]) {
        // Trigger: checked once a second, overworld only, not in
        // peaceful (vanilla: raid omen does nothing there).
        if self.total_ticks % 20 == 0 && self.difficulty > 0
            && self.dims[dim_idx(0)].raid.is_none()
        {
            let mut trigger: Option<(SocketAddr, i32, [i32; 3])> = None;
            for (addr, player) in self.players.iter() {
                if !player.spawned || player.dimension != 0 {
                    continue;
                }
                let Some((amp, _)) = player.effects.get("bad_omen")
                else { continue };
                let pos = player.state.position;
                if let Some(v) = self.dims[dim_idx(0)].mobs.iter()
                    .find(|m| m.short == "villager" && !m.dead
                        && entities::dist(m.position,
                            [pos.0 as f64, pos.1 as f64, pos.2 as f64])
                            <= 32.0)
                {
                    trigger = Some((*addr, *amp, [
                        v.position[0].floor() as i32,
                        v.position[1].floor() as i32,
                        v.position[2].floor() as i32,
                    ]));
                    break;
                }
            }
            if let Some((addr, amp, center)) = trigger {
                let mut raid = entities::Raid::new(
                    center, 0, self.difficulty, ctx.tick as i64);
                raid.absorb_omen(amp);
                let idx = dim_idx(0);
                self.dims[idx].raid = Some(raid);
                self.dims[idx].raid_boss_shown = false;
                // Consume the omen (vanilla).
                if let Some(player) = self.players.get_mut(&addr) {
                    player.effects.remove("bad_omen");
                    player.sync_state();
                    let mut packets = Vec::new();
                    if let Some(pkt) = mob_effect_packet(
                        &player.state, 3, "bad_omen", 0, false, 0)
                    {
                        packets.push(pkt);
                    }
                    packets.push(update_attributes_packet(&player.state));
                    player.send_batch(packets);
                }
                self.broadcast(
                    text_packet("§cA raid is approaching the village!", None),
                    None, Some(0));
            }
        }
        for dim in 0..3 {
            let idx = dim_idx(dim);
            let Some(mut raid) = self.dims[idx].raid.take()
            else { continue };
            let mut next = self.next_runtime;
            let (spawned, actions) = {
                let mut alloc = || {
                    let id = next;
                    next += 1;
                    id
                };
                entities::tick_raid(
                    &mut raid, &self.dims[idx].mobs, views,
                    &*self.world, ctx, &mut self.rng, &mut alloc)
            };
            self.next_runtime = next;
            self.dims[idx].mobs.extend(spawned);
            let over = raid.is_over();
            let omen = raid.omen_level;
            for action in actions {
                match action {
                    entities::RaidAction::BossBar { progress } => {
                        let event = if self.dims[idx].raid_boss_shown {
                            1
                        } else {
                            self.dims[idx].raid_boss_shown = true;
                            0
                        };
                        for player in self.players.values() {
                            if player.spawned && player.dimension == dim {
                                player.send_packet(boss_event_packet(
                                    -7_000_000 - dim as i64, event,
                                    "Raid", progress as f32, 4, 0,
                                    player.runtime_id()));
                            }
                        }
                    }
                    entities::RaidAction::Horn => {
                        self.broadcast(play_sound_packet(
                            "raid.horn",
                            (raid.center[0] as f32,
                             raid.center[1] as f32,
                             raid.center[2] as f32),
                            4.0, 1.0), None, Some(dim));
                    }
                    entities::RaidAction::Victory { heroes } => {
                        for hero in heroes {
                            if let Some(addr) =
                                self.addr_by_runtime(hero)
                            {
                                // Hero of the Village, 40 min
                                // (vanilla), level = omen - 1.
                                self.apply_effect_player(
                                    addr, "hero_of_the_village",
                                    (omen - 1).clamp(0, 4),
                                    40 * 60 * 20);
                            }
                        }
                        self.broadcast(
                            text_packet("§aVictory! The village is safe.", None),
                            None, Some(dim));
                    }
                    entities::RaidAction::Loss => {
                        self.broadcast(
                            text_packet("§cThe raid has taken the village.", None),
                            None, Some(dim));
                    }
                    entities::RaidAction::SpawnWave { .. } => {}
                }
            }
            if over {
                if self.dims[idx].raid_boss_shown {
                    for player in self.players.values() {
                        if player.spawned && player.dimension == dim {
                            player.send_packet(boss_event_packet(
                                -7_000_000 - dim as i64, 2, "Raid",
                                0.0, 4, 0, player.runtime_id()));
                        }
                    }
                }
                self.dims[idx].raid_boss_shown = false;
                // raid dropped (is_over)
            } else {
                self.dims[idx].raid = Some(raid);
            }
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
            EntityEvent::LingeringCloud {
                position, dimension, name, amplifier, ticks,
            } => {
                self.dims[dim_idx(dimension)].clouds.push((
                    inventory::items::LingeringCloud::new(),
                    position, name, amplifier, ticks));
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
                // Explosions / zombie doors / fire spread removing
                // a container spill its contents (vanilla), and
                // attached paintings/frames pop off.
                self.on_block_replaced((x, y, z), dimension, &name);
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
        if name == "absorption" {
            player.absorption = inventory::items::grant_absorption(
                player.absorption, amplifier);
        }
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
        let mob = entities::spawn_mob_difficulty(
            id, kind, position, dim, natural, baby, size, persistent,
            self.difficulty);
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
        // AddActor plus spawn-equipment packets (bow/armor/...),
        // sent together when a mob becomes visible.
        let mobs: Vec<(i64, [f64; 3], String, Vec<Vec<u8>>)> =
            self.dims[dim_idx(dim)]
            .mobs
            .iter()
            .filter(|m| !m.dead)
            .map(|m| {
                // Paintings spawn via AddPainting, not AddActor.
                let mut packets = if m.short == "painting" {
                    vec![add_painting_packet(m)]
                } else {
                    vec![add_actor_packet(&m.actor_state())]
                };
                packets.extend(m.equipment_packets());
                (m.runtime_id, m.position, m.short.clone(), packets)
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
            for (id, mpos, short, packets) in &mobs {
                let seen = player.seen_mobs.contains(id);
                if short == "ender_dragon" || short == "ender_crystal" {
                    if !seen {
                        player.seen_mobs.insert(*id);
                        for packet in packets {
                            player.send_packet(packet.clone());
                        }
                    }
                    continue;
                }
                let dist = entities::dist(ppos, *mpos);
                match entities::visibility_transition_at(
                    dist, seen, vis_distance) {
                    Some(true) => {
                        player.seen_mobs.insert(*id);
                        for packet in packets {
                            player.send_packet(packet.clone());
                        }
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
        // PvP: target is another player (pvp toggle + gamerule,
        // reach/dimension/gamemode validation, vanilla melee:
        // weapon + sharpness etc. + strength/weakness + crit,
        // knockback incl. Knockback enchant + sprint bonus,
        // Fire Aspect ignites the target).
        if let Some(target) = self.addr_by_runtime(mob_id) {
            if target != addr {
                let cfg = self.config();
                let pvp_enabled =
                    cfg.pvp && self.gamerule_bool("pvp", true);
                let (attacker, target_view) = match (
                    self.players.get(&addr),
                    self.players.get(&target),
                ) {
                    (Some(a), Some(t)) => (
                        (a.state.position, a.dimension,
                         a.state.gamemode, a.dead,
                         a.state.velocity, a.state.on_ground,
                         a.state.sprinting,
                         a.inv.held_enchantments()),
                        (t.state.position, t.dimension,
                         t.state.gamemode, t.dead),
                    ),
                    _ => return,
                };
                let (apos, adim, amode, adead, avel, aground,
                     asprint, enchants) = attacker;
                let (tpos, tdim, tmode, tdead) = target_view;
                let apos3 = [apos.0 as f64, apos.1 as f64, apos.2 as f64];
                let tpos3 = [tpos.0 as f64, tpos.1 as f64, tpos.2 as f64];
                if inventory::gameplay::can_attack_player(
                    apos3, adim, amode, adead,
                    tpos3, tdim, tmode, tdead, pvp_enabled)
                {
                    let critical = !aground && avel.1 < 0.0;
                    let result = inventory::gameplay::melee_attack(
                        view.held_item.as_deref(),
                        &enchants,
                        critical,
                        asprint,
                        view.strength,
                        view.weakness,
                        "player",
                    );
                    self.swing_arm(addr);
                    // Axe vs raised shield: disable 100 ticks.
                    let axe = view.held_item.as_deref()
                        .map(|h| h.ends_with("_axe"))
                        .unwrap_or(false);
                    if axe {
                        if let Some(t) = self.players.get_mut(&target) {
                            if t.blocking {
                                t.blocking = false;
                                t.shield_disabled_until =
                                    self.total_ticks
                                    + inventory::items::shield_disable_ticks(
                                        view.held_item.as_deref()
                                            .unwrap_or("")) as u64;
                            }
                        }
                    }
                    let dealt = self.damage_player(
                        target, result.damage, "player");
                    if dealt > 0.0 {
                        self.knockback_player(
                            target, apos3, result.knockback);
                        if result.fire_ticks > 0 {
                            self.ignite_player(
                                target, result.fire_ticks);
                        }
                        if amode == 0 {
                            self.damage_held(addr, 1);
                        }
                    }
                }
                return;
            }
        }
        // Vehicles / paintings / frames: vanilla pop-off rules
        // instead of mob combat (frame drops its item first,
        // second hit drops the frame; creative breaks instantly;
        // boat/minecart drop as items, riders dismount).
        let special = self.dims[dim_idx(dim)].mobs.iter()
            .find(|m| m.runtime_id == mob_id && !m.dead)
            .filter(|m| entities::is_vehicle(&m.short)
                || entities::is_attached_object(&m.short))
            .map(|m| (m.short.clone(), m.position,
                      m.displayed_item.clone()));
        if let Some((short, position, displayed)) = special {
            self.swing_arm(addr);
            let creative = view.gamemode == 1;
            if entities::is_attached_object(&short)
                && displayed.is_some() && !creative
            {
                if let Some(mob) = self.dims[dim_idx(dim)]
                    .mobs.iter_mut()
                    .find(|m| m.runtime_id == mob_id)
                {
                    mob.displayed_item = None;
                }
                let (name, meta, _) = displayed.unwrap();
                self.spawn_item_entity(
                    ItemStack::new(name, 1, meta), position,
                    [0.0, 0.1, 0.0], 10, dim);
                let packets = self.dims[dim_idx(dim)].mobs.iter()
                    .find(|m| m.runtime_id == mob_id)
                    .map(|m| m.equipment_packets())
                    .unwrap_or_default();
                for packet in packets {
                    self.broadcast_to_seers(mob_id, packet);
                }
                return;
            }
            // Dismount riders before the vehicle disappears.
            let riders: Vec<SocketAddr> = self.players.iter()
                .filter(|(_, p)| p.riding == Some(mob_id))
                .map(|(a, _)| *a)
                .collect();
            for rider in riders {
                self.dismount_vehicle(rider, false);
            }
            let boat_item = self.dims[dim_idx(dim)].mobs.iter()
                .find(|m| m.runtime_id == mob_id)
                .map(|m| m.motive.clone())
                .filter(|m| m.contains("boat")
                    || m.contains("raft"));
            self.remove_mob(dim, mob_id);
            if !creative {
                // Minecart variants keep their item name; boat
                // wood variant was collapsed at placement.
                let item = match short.as_str() {
                    "painting" => "minecraft:painting".to_string(),
                    "glow_item_frame" =>
                        "minecraft:glow_item_frame".to_string(),
                    "item_frame" => "minecraft:item_frame".to_string(),
                    "chest_boat" | "chest_raft" => boat_item.clone()
                        .unwrap_or_else(||
                            "minecraft:chest_boat".to_string()),
                    "boat" | "raft" => boat_item.clone()
                        .unwrap_or_else(||
                            "minecraft:boat".to_string()),
                    other => format!("minecraft:{}", other),
                };
                self.spawn_item_entity(
                    ItemStack::new(item, 1, 0), position,
                    [0.0, 0.1, 0.0], 10, dim);
                if let Some((name, meta, _)) = displayed {
                    self.spawn_item_entity(
                        ItemStack::new(name, 1, meta), position,
                        [0.0, 0.1, 0.0], 10, dim);
                }
            }
            return;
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
        // Boat/minecart: mount (SetActorLink + seat sync).
        let special = self.dims[dim_idx(dim)].mobs.iter()
            .find(|m| m.runtime_id == mob_id && !m.dead)
            .filter(|m| entities::is_vehicle(&m.short)
                || matches!(m.short.as_str(),
                    "item_frame" | "glow_item_frame"))
            .map(|m| (m.short.clone(), m.displayed_item.clone()));
        if let Some((short, displayed)) = special {
            if entities::is_vehicle(&short) {
                self.mount_vehicle(addr, mob_id);
                return;
            }
            // Item frame: place held item, or rotate displayed.
            match displayed {
                None => {
                    let held = self.players.get(&addr)
                        .and_then(|p| p.inv.held_item().cloned());
                    if let Some(stack) = held {
                        if let Some(mob) = self.dims[dim_idx(dim)]
                            .mobs.iter_mut()
                            .find(|m| m.runtime_id == mob_id)
                        {
                            mob.displayed_item = Some((
                                stack.name.clone(),
                                stack.meta as u32, 0));
                        }
                        if view.gamemode != 1 {
                            let name = stack.name.clone();
                            self.consume_held_for_place(addr, &name);
                        }
                    }
                }
                Some((name, meta, rotation)) => {
                    if let Some(mob) = self.dims[dim_idx(dim)]
                        .mobs.iter_mut()
                        .find(|m| m.runtime_id == mob_id)
                    {
                        mob.displayed_item = Some((
                            name, meta, (rotation + 1) % 8));
                    }
                }
            }
            let packets = self.dims[dim_idx(dim)].mobs.iter()
                .find(|m| m.runtime_id == mob_id)
                .map(|m| {
                    let mut p = m.equipment_packets();
                    p.push(mob_data_packet(m));
                    p
                })
                .unwrap_or_default();
            for packet in packets {
                self.broadcast_to_seers(mob_id, packet);
            }
            return;
        }
        // Item-on-entity dispatch (items::item_on_entity): milk,
        // dye, name tag (renamed in anvil), saddle, lead, horse/
        // wolf armor, shear, bucket-catch, tame, carrot stick.
        // Saddle/lead/tamed/armor state rides mob tags (no rider
        // physics yet — honest limit).
        {
            use inventory::items::ItemOnEntity;
            let held = view.held_item.clone();
            let mob_short = self.dims[dim_idx(dim)].mobs.iter()
                .find(|m| m.runtime_id == mob_id && !m.dead)
                .map(|m| m.short.clone());
            if let (Some(held), Some(short)) = (held, mob_short) {
                let action = inventory::items::item_on_entity(
                    &held, &short);
                let creative = view.gamemode == 1;
                let mut consume = false;
                let mut handled = true;
                match action {
                    ItemOnEntity::Milk => {
                        self.replace_held(
                            addr, "minecraft:milk_bucket", 0);
                    }
                    ItemOnEntity::Dye => {
                        if let Some(color) = inventory::items::
                            dye_color_index(&held)
                        {
                            if let Some(mob) = self.dims[dim_idx(dim)]
                                .mobs.iter_mut()
                                .find(|m| m.runtime_id == mob_id)
                            {
                                mob.color = color;
                                if short == "sheep" {
                                    mob.sheared = false;
                                }
                            }
                            consume = true;
                        }
                    }
                    ItemOnEntity::NameTag => {
                        let name = self.players.get(&addr)
                            .and_then(|p| p.inv.held_item()
                                .map(|s| s.stack_id))
                            .and_then(|id|
                                self.item_names.get(&id).cloned());
                        match name {
                            Some(name) => {
                                if let Some(mob) =
                                    self.dims[dim_idx(dim)].mobs
                                        .iter_mut()
                                        .find(|m| m.runtime_id == mob_id)
                                {
                                    mob.custom_name = Some(name);
                                    mob.persistent = true;
                                }
                                consume = true;
                            }
                            None => self.send_text(addr,
                                "Rename the name tag in an anvil first"),
                        }
                    }
                    ItemOnEntity::Saddle
                    | ItemOnEntity::Lead
                    | ItemOnEntity::HorseArmor
                    | ItemOnEntity::WolfArmor => {
                        let tag = match action {
                            ItemOnEntity::Saddle => "velors:saddled",
                            ItemOnEntity::Lead => "velors:leashed",
                            _ => "velors:armored",
                        };
                        let mut already = false;
                        if let Some(mob) = self.dims[dim_idx(dim)]
                            .mobs.iter_mut()
                            .find(|m| m.runtime_id == mob_id)
                        {
                            already = !mob.tags.insert(tag.to_string());
                            if action == ItemOnEntity::Lead && already {
                                mob.tags.remove(tag);
                                already = false; // unleash, no consume
                                handled = true;
                            }
                        }
                        consume = !already
                            && action != ItemOnEntity::Lead
                            || (action == ItemOnEntity::Lead
                                && !already);
                        if already { handled = false; }
                    }
                    ItemOnEntity::Shear => {
                        // Sheep shear lives in entities::interact_mob;
                        // mooshroom/snow golem/bogged basics here.
                        if short == "sheep" {
                            handled = false;
                        } else {
                            let drop = match short.as_str() {
                                "mooshroom" => "minecraft:red_mushroom",
                                "snow_golem" => "minecraft:carved_pumpkin",
                                _ => "minecraft:mushroom",
                            };
                            let pos = self.dims[dim_idx(dim)].mobs
                                .iter()
                                .find(|m| m.runtime_id == mob_id)
                                .map(|m| m.position);
                            if let Some(pos) = pos {
                                self.spawn_item_entity(
                                    ItemStack::new(drop, 1, 0),
                                    pos, [0.0, 0.1, 0.0], 10, dim);
                            }
                            self.damage_held(addr, 1);
                        }
                    }
                    ItemOnEntity::BucketCatch => {
                        if let Some(filled) = inventory::items::
                            bucket_fill(&short)
                        {
                            self.replace_held(addr, filled, 0);
                            self.dims[dim_idx(dim)].mobs.retain(
                                |m| m.runtime_id != mob_id);
                            self.broadcast(
                                remove_actor_packet(mob_id),
                                None, Some(dim));
                        }
                    }
                    ItemOnEntity::Tame => {
                        let mut tamed = false;
                        if let Some(mob) = self.dims[dim_idx(dim)]
                            .mobs.iter_mut()
                            .find(|m| m.runtime_id == mob_id)
                        {
                            tamed = mob.tags.insert(
                                "velors:tamed".to_string());
                        }
                        consume = true;
                        if tamed {
                            self.send_text(addr, "Tamed!");
                        }
                    }
                    ItemOnEntity::CarrotStick
                    | ItemOnEntity::Feed
                    | ItemOnEntity::Breed
                    | ItemOnEntity::None => {
                        handled = false;
                    }
                }
                if consume && !creative {
                    self.consume_one_held(addr);
                }
                if handled {
                    let pkt = self.dims[dim_idx(dim)].mobs.iter()
                        .find(|m| m.runtime_id == mob_id)
                        .map(|m| mob_data_packet(m));
                    if let Some(pkt) = pkt {
                        self.broadcast_to_seers(mob_id, pkt);
                    }
                    return;
                }
            }
        }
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
        // /setblock destroy semantics: container contents spill.
        self.game.on_block_replaced(pos, dimension, name);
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
        self.game.on_block_replaced(pos, dimension, name);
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
            Effect::EnchantHeld { target, enchantment, level } => {
                // Real enchantment storage (inventory side table);
                // applicability/conflicts enforced like vanilla
                // /enchant. Tooltip NBT is not encoded yet, so the
                // glint/tooltip may not show client-side.
                if let Some(addr) = self.addr_by_runtime(target as i64) {
                    let result = self.players.get_mut(&addr)
                        .map(|p| p.inv.enchant_held(
                            &enchantment, level, false));
                    match result {
                        Some(Ok(())) => self.sync_inventory(addr),
                        Some(Err(e)) => log_line(format!(
                            "[enchant] {} {} {} failed: {}",
                            addr, enchantment, level, e)),
                        None => {}
                    }
                }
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

#[cfg(test)]
mod worker_d_tests {
    use super::*;

    fn stack(name: &str, count: i32) -> ItemStack {
        ItemStack::new(name, count, 0)
    }

    #[test]
    fn container_set_data_bytes() {
        // Window 7, key 0 (smelt progress), value 100:
        // packet id varuint 0x33, u8 window, varint key, varint value
        // (zigzag: 100 -> 200 = 0xC8 0x01).
        let pkt = container_set_data_packet(7, 0, 100);
        assert_eq!(pkt, vec![0x33, 7, 0, 0xC8, 0x01]);
        let pkt = container_set_data_packet(3, 2, 20);
        assert_eq!(pkt, vec![0x33, 3, 4, 40]);
    }

    #[test]
    fn crafting_grid_slot_mapping() {
        // 3x3 table: UI slots 32-40 and direct 0-8 both map to
        // grid cells; output preview 14 is read-only.
        for slot in 0..9u8 {
            assert_eq!(
                Game::container_slot_index(
                    ContainerKind::CraftingTable, 13, slot),
                Some(Some(slot as usize)));
            assert_eq!(
                Game::container_slot_index(
                    ContainerKind::CraftingTable, 13, slot + 32),
                Some(Some(slot as usize)));
        }
        assert_eq!(
            Game::container_slot_index(
                ContainerKind::CraftingTable, 14, 0),
            Some(None));
        // No table open: crafting_input is player-side (2x2 grid
        // slots 28-31 handled by inventory::resolve_slot).
        assert_eq!(
            Game::container_slot_index(
                ContainerKind::Chest, 13, 28),
            None);
        // Station previews are read-only slots.
        assert_eq!(
            Game::container_slot_index(ContainerKind::Anvil, 2, 0),
            Some(None));
        assert_eq!(
            Game::container_slot_index(
                ContainerKind::Grindstone, 52, 0),
            Some(None));
        assert_eq!(
            Game::container_slot_index(ContainerKind::Loom, 44, 0),
            Some(None));
        assert_eq!(
            Game::container_slot_index(
                ContainerKind::CartographyTable, 57, 0),
            Some(None));
    }

    #[test]
    fn anvil_rename_and_book_combine() {
        let side = ContainerSideData::default();
        let sword = stack("minecraft:diamond_sword", 1);
        let out = anvil_output(&sword, &side, None, &side,
                               Some("Excalibur")).unwrap();
        assert_eq!(out.xp_cost, 1);
        assert_eq!(out.side.name.as_deref(), Some("Excalibur"));
        // Enchanted book onto sword carries enchants.
        let book = stack("minecraft:enchanted_book", 1);
        let book_side = ContainerSideData {
            enchants: vec![("sharpness".into(), 5)],
            ..Default::default()
        };
        let out = anvil_output(&sword, &side, Some(&book),
                               &book_side, None).unwrap();
        assert_eq!(out.side.enchants,
                   vec![("sharpness".to_string(), 5)]);
        assert!(out.xp_cost > 0 && out.xp_cost < 40);
        // Nothing to do -> no output.
        assert!(anvil_output(&sword, &side, None, &side, None)
            .is_none());
    }

    #[test]
    fn grindstone_strips_non_curse() {
        let sword = stack("minecraft:diamond_sword", 1);
        let side = ContainerSideData {
            enchants: vec![
                ("sharpness".into(), 5),
                ("curse_of_vanishing".into(), 1),
            ],
            ..Default::default()
        };
        let empty = ContainerSideData::default();
        let out = grindstone_output(&sword, &side, None, &empty)
            .unwrap();
        assert_eq!(out.side.enchants,
                   vec![("curse_of_vanishing".to_string(), 1)]);
        assert!(out.xp_gain > 0);
        // Unenchanted single item: no output.
        assert!(grindstone_output(&sword, &empty, None, &empty)
            .is_none());
    }

    #[test]
    fn loom_and_cartography() {
        let banner = stack("minecraft:banner", 1);
        let side = ContainerSideData::default();
        let dye = stack("minecraft:red_dye", 3);
        let out = loom_output(&banner, &side, &dye, None, "border")
            .unwrap();
        assert_eq!(out.side.patterns.len(), 1);
        assert_eq!(out.consumed, [1, 1, 0]);
        // Pattern needing an item without it: no output.
        assert!(loom_output(&banner, &side, &dye, None, "creeper")
            .is_none());
        let map = stack("minecraft:filled_map", 1);
        let paper = stack("minecraft:paper", 1);
        let out = cartography_output(&map, &side, Some(&paper),
                                     None).unwrap();
        assert_eq!(out.stack.name, "minecraft:filled_map");
        assert_eq!(out.xp_cost, 1);
    }

    #[test]
    fn enchant_options_shape() {
        let sword = stack("minecraft:diamond_sword", 1);
        let options =
            generate_enchant_options(&sword.name, 15, 12345);
        assert_eq!(options.len(), 3);
        assert!(options[0].cost >= 1);
        assert!(options[2].cost >= options[0].cost);
        assert!(options.iter().all(|o| !o.enchants.is_empty()));
        assert_ne!(options[0].recipe_network_id,
                   options[1].recipe_network_id);
        // Packet starts with id 0x92 varuint (0x92 0x01) + count 3.
        let pkt = player_enchant_options_packet(&options, 12345);
        assert_eq!(&pkt[..3], &[0x92, 0x01, 3]);
        // Empty options packet (input removed).
        let pkt = player_enchant_options_packet(&[], 0);
        assert_eq!(pkt, vec![0x92, 0x01, 0]);
    }

    #[test]
    fn raw_grindstone_request_parse() {
        // One request: grindstone action (recipe 7, crafts 1,
        // cost 0) + move preview->cursor. Built with Writer to
        // mirror gophertunnel field order.
        let mut w = Writer::new();
        w.varuint(1); // request count
        w.varint(-3); // request id
        w.varuint(2); // action count
        w.u8(16); // grindstone
        w.varuint(7);
        w.u8(1);
        w.varint(0);
        w.u8(0); // take
        w.u8(1); // count
        // src preview 52 slot 0
        w.u8(52); w.u8(0); w.u8(0); w.varint(0);
        // dst cursor 59 slot 0
        w.u8(59); w.u8(0); w.u8(0); w.varint(0);
        w.varuint(0); // filter strings
        w.lei32(0);
        let parsed = parse_raw_stack_requests(&w.finish()).unwrap();
        assert_eq!(parsed.len(), 1);
        assert!(matches!(
            parsed[0].special(),
            Some(RawStackAction::Grindstone { recipe_id: 7, .. })));
        assert_eq!(parsed[0].result_dst().container_id, 59);
    }

    #[test]
    fn set_actor_link_bytes() {
        // vehicle 10, rider 20, type 1, not immediate.
        let pkt = set_actor_link_packet_d(10, 20, 1, false);
        assert_eq!(pkt[0], 0x29);
        // riderInitiated=true, angular velocity f32 0.
        assert_eq!(&pkt[1..], &[20, 40, 1, 0, 1, 0, 0, 0, 0]);
    }

    #[test]
    fn fire_aspect_ignites_mob_and_preview_clears() {
        // Fire Aspect II sword vs zombie: mob burns 160 ticks.
        let mut mob = entities::Mob::new(
            42, "zombie", [0.0, 64.0, 1.0], 0);
        let mut view = PlayerView::new(7, [0.0, 64.0, 0.0]);
        view.held_item = Some("minecraft:diamond_sword".into());
        view.held_enchants = vec![
            ("fire_aspect".into(), 2), ("sharpness".into(), 5)];
        let ctx = TickContext::default();
        let (hit, _events) = entities::player_attack_mob(
            &mut mob, &view, &ctx, None);
        assert!(hit);
        assert_eq!(mob.fire_ticks, 160);
        assert!(mob.health < 20.0 - 9.0, "sharpness applied: {}",
                mob.health);
        // Empty preview slot packet still encodes (clears stale).
        let pkt = inventory_slot_packet(5, 0, None, 14);
        assert!(!pkt.is_empty());
        let pkt2 = inventory_slot_packet(
            WINDOW_ID_UI, 0, None, 14);
        assert!(!pkt2.is_empty());
    }
}
