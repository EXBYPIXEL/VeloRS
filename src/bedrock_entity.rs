//! Client for the Bedrock entity sidecar (`tools/bedrock-entity-sidecar/`,
//! a separate Go binary importing github.com/bedrock-bedrock/entity).
//! Selected by `mobai=bedrock` (default); `mobai=java` never spawns
//! it and runs the in-process Velors-copy mob AI only.
//!
//! Ownership (EXBY 2026-12-23): under `mobai=bedrock` Bedrock is
//! the only mob-AI owner. The sidecar's goal selectors decide
//! targeting, movement (waypoint + speed from Bedrock's own
//! pathfinder over the block grid sent here), combat (melee /
//! ranged / swell / beam / sonic intents) and look; velors only
//! applies those intents through its physics integration and
//! event machinery. The local (java/Velors-copy) goals,
//! pathing and combat initiation do not run at all for a
//! bedrock-owned mob (see `entities::AiOwner`), and a
//! missing/crashed sidecar stops mob AI for that tick: never a
//! silent fallback to java decisions.
//!
//! Protocol v2 (one JSON object per line each way; full spec in
//! `tools/bedrock-entity-sidecar/README.md`): the tick request
//! carries the full mob/player snapshot plus, every few ticks,
//! a palette-encoded block grid around the mobs (the sidecar
//! caches it between sends). The reply carries one decision
//! per mob: target, move waypoint + speed (blocks/second),
//! look point and combat/state intents.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Full per-mob state the Bedrock goals read. `speed` is the
/// mob definition's blocks/second; `category`/`behavior` are
/// velors' classification (`entities::Category::as_str` /
/// `Behavior::as_str`) so the sidecar can pick the vanilla
/// goal set for the species without a second mob table.
#[derive(Clone, Debug)]
pub struct MobSnapshot {
    pub id: i64,
    pub kind: String,
    pub dimension: i32,
    pub pos: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    pub head_yaw: f64,
    pub health: f64,
    pub max_health: f64,
    pub category: &'static str,
    pub behavior: &'static str,
    pub width: f64,
    pub height: f64,
    pub speed: f64,
    pub follow_range: f64,
    pub flies: bool,
    pub on_ground: bool,
    pub in_water: bool,
    pub under_water: bool,
    pub in_lava: bool,
    pub on_fire: bool,
    pub baby: bool,
    pub sitting: bool,
    pub angry: bool,
    pub in_love: bool,
    /// Owner player runtime id (tamed), 0 = wild.
    pub owner: i64,
    /// Current target runtime id (player or mob), 0 = none.
    pub target: i64,
    /// Last attacker runtime id, 0 = none.
    pub hurt_by: i64,
    pub held_item: Option<String>,
    /// Creeper swell direction (-1/0/1) and fuse ticks.
    pub swell_dir: i32,
    pub fuse: i64,
    pub ignited: bool,
    pub home: Option<[f64; 3]>,
    // Extended state for the full Bedrock goal sets
    // (protocol v2 optional fields; absent = zero value
    // in the sidecar).
    pub armor: [Option<String>; 4],
    pub held_block: Option<String>,
    pub can_pick_up: bool,
    pub saddled: bool,
    pub rider: i64,
    pub leashed_by: i64,
    pub sheared: bool,
    pub size: i32,
    pub charged: bool,
    pub nectar: bool,
    pub air: i32,
    pub trading_with: i64,
    pub profession: String,
    pub bed: Option<[i32; 3]>,
    pub bell: Option<[i32; 3]>,
    pub workstation: Option<[i32; 3]>,
    pub sleeping: bool,
    pub food: i32,
    pub seeds: i32,
    pub anger: i32,
    pub crystals: i32,
    pub offhand: Option<String>,
    pub inventory: Vec<(String, i32)>,
    pub admire_until: u64,
    pub named: bool,
    pub pushed_by: i64,
}

#[derive(Clone, Debug)]
pub struct PlayerSnapshot {
    pub id: i64,
    pub dimension: i32,
    pub pos: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    /// Bedrock gamemode (0 survival, 1 creative, ...).
    /// Creative players are in the snapshot for look/wander
    /// goals but must not be targeted.
    pub gamemode: i32,
    pub health: f64,
    pub held_item: Option<String>,
    /// Filled armour slots / 4.
    pub armour_coverage: f64,
    pub armor: [Option<String>; 4],
    pub sprinting: bool,
}

/// One ground item entity in the snapshot (pickup goals).
#[derive(Clone, Debug)]
pub struct ItemSnapshot {
    pub id: i64,
    pub name: String,
    pub count: i32,
    pub dimension: i32,
    pub pos: [f64; 3],
    pub pickup_delay: i32,
}

/// World-level facts for one tick request.
#[derive(Clone, Copy, Debug)]
pub struct TickParams {
    pub day: bool,
    pub time_of_day: i32,
    pub difficulty: i32,
    pub mob_griefing: bool,
    pub rain_level: f64,
}

/// Palette flag bits (per palette entry, computed by the
/// caller from velors' block registry): the sidecar turns
/// these into Bedrock `behavior.Block` / `path.BlockInfo`.
pub mod block_flags {
    pub const SOLID: u32 = 1;
    pub const WATER: u32 = 2;
    pub const LAVA: u32 = 4;
    pub const DOOR: u32 = 8;
    pub const FENCE: u32 = 16;
    pub const SLAB: u32 = 32;
    pub const STAIRS: u32 = 64;
    pub const TRAPDOOR: u32 = 128;
    pub const LEAVES: u32 = 256;
    pub const HURTS: u32 = 512;
    pub const CLIMBABLE: u32 = 1024;
    pub const OPEN: u32 = 2048;
    pub const GATE: u32 = 4096;
}

/// A real block grid around the snapshot mobs (not a summary
/// view): palette of (name, flags) plus one palette index per
/// cell, `cells[((y * size_z) + z) * size_x + x]`. Sent every
/// few ticks; the sidecar caches the last grid per dimension
/// and reuses it on ticks where none is sent.
#[derive(Clone, Debug)]
pub struct BlockGrid {
    pub dimension: i32,
    pub origin: [i32; 3],
    pub size: [usize; 3],
    pub palette: Vec<(String, u32)>,
    pub cells: Vec<u16>,
}

/// One combat intent from a Bedrock goal. `damage: None` means
/// the mob definition's difficulty damage (the data table,
/// not a local decision); `cause` is the velors damage cause.
#[derive(Clone, Debug, PartialEq)]
pub struct AttackIntent {
    pub target: i64,
    pub damage: Option<f64>,
    pub knockback: f64,
    pub cause: String,
}

/// One ranged intent: Bedrock chose when/who/how hard; velors
/// spawns the projectile (`def` is the Bedrock projectile
/// definition when the goal named one, else empty and the
/// species table in entities picks the kind).
#[derive(Clone, Debug, PartialEq)]
pub struct ShootIntent {
    pub target: i64,
    pub power: f64,
    pub def: String,
    pub from: Option<[f64; 3]>,
    pub dir: Option<[f64; 3]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpawnIntent {
    pub kind: String,
    pub pos: [f64; 3],
    pub baby: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DropIntent {
    pub name: String,
    pub count: i32,
    pub pos: [f64; 3],
    pub vel: [f64; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct DoorIntent {
    pub pos: [i32; 3],
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EffectIntent {
    pub name: String,
    pub amplifier: i32,
    pub ticks: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlockIntent {
    pub dimension: i32,
    pub pos: [i32; 3],
    /// Block name for a placement; empty for a break.
    pub name: String,
}

/// Bedrock's decision for one mob this tick. Everything the
/// local AI used to decide arrives here; velors applies it
/// verbatim (physics integration + events only).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decision {
    pub id: i64,
    /// Target runtime id, 0 = no target.
    pub target: i64,
    /// Next movement waypoint (Bedrock pathfinder node), with
    /// `speed` in blocks/second. `None` = stand still.
    pub move_to: Option<[f64; 3]>,
    pub speed: f64,
    pub look: Option<[f64; 3]>,
    pub attack: Option<AttackIntent>,
    pub shoot: Option<ShootIntent>,
    /// Creeper swell direction (-1 shrink, 0 none, 1 grow).
    pub swell_dir: i32,
    pub jump: bool,
    /// Direct velocity set (blocks/tick) from a goal
    /// (leap/slime/squid/swim controls).
    pub velocity: Option<[f64; 3]>,
    pub teleport: Option<[f64; 3]>,
    pub panicking: bool,
    pub sitting: Option<bool>,
    /// Breed partner runtime id chosen by the breed goal.
    pub breed_partner: i64,
    pub set_blocks: Vec<BlockIntent>,
    pub break_blocks: Vec<BlockIntent>,
    // Extended intents from the full goal sets. All are
    // Bedrock decisions; velors applies them verbatim.
    pub spawns: Vec<SpawnIntent>,
    pub drops: Vec<DropIntent>,
    pub remove_self: bool,
    pub doors: Vec<DoorIntent>,
    pub held_set: bool,
    pub held: Option<String>,
    /// (slot 0..3 head..feet, piece name or empty=clear)
    pub armor_set: Vec<(i32, String)>,
    pub effect: Option<EffectIntent>,
    pub heal: f64,
    pub actor_events: Vec<i32>,
    pub sleeping: Option<bool>,
    /// (kind bed|bell|workstation, pos)
    pub poi_claim: Option<(String, [i32; 3])>,
    pub anger_delta: i32,
    pub work_stamp: bool,
    pub home_set: Option<[f64; 3]>,
    pub ride: i64,
    pub take_items: Vec<i64>,
    pub inventory: Vec<(String, i32)>,
    pub inv_set: bool,
    /// (target runtime id, event name) send_event choices
    /// and velors: realization sentinels.
    pub events: Vec<(i64, String)>,
}

struct Client {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
}

/// Worker-thread client: the sidecar roundtrip runs on
/// its own thread so the tick thread can time out after
/// TICK_DECISION_TIMEOUT and reuse the previous tick's
/// decisions instead of blocking on a slow sidecar.
struct Worker {
    req_tx: std::sync::mpsc::Sender<String>,
    resp_rx: std::sync::mpsc::Receiver<Result<String, String>>,
    /// A request is in flight whose reply has not been
    /// collected yet (its decisions become `last` when it
    /// lands, one tick late at worst).
    pending: bool,
    last: Vec<Decision>,
}

static SHARED: OnceLock<Mutex<Option<Worker>>> = OnceLock::new();

/// Max time the tick thread waits for sidecar decisions
/// per tick. Past this, last tick's decisions stand.
const TICK_DECISION_TIMEOUT: Duration = Duration::from_millis(25);

fn spawn_worker() -> Result<Worker, String> {
    let (req_tx, req_rx) =
        std::sync::mpsc::channel::<String>();
    let (resp_tx, resp_rx) =
        std::sync::mpsc::channel::<Result<String, String>>();
    std::thread::Builder::new()
        .name("velors-mobai-sidecar".into())
        .spawn(move || {
            let mut client: Option<Client> = None;
            while let Ok(req) = req_rx.recv() {
                if req == "__shutdown__" {
                    if let Some(mut c) = client.take() {
                        let _ = c.stdin.write_all(
                            b"{\"type\":\"shutdown\"}\n");
                        let _ = c.stdin.flush();
                        let _ = c.child.wait();
                    }
                    return;
                }
                if client.is_none() {
                    match spawn() {
                        Ok(c) => client = Some(c),
                        Err(e) => {
                            if resp_tx.send(Err(e)).is_err() {
                                return;
                            }
                            continue;
                        }
                    }
                }
                if req == "__hello__" {
                    if resp_tx
                        .send(Ok(
                            "{\"decisions\":[]}".to_string()))
                        .is_err()
                    {
                        return;
                    }
                    continue;
                }
                let c = client.as_mut().unwrap();
                let res = c.roundtrip(&req);
                if res.is_err() {
                    let _ = c.child.kill();
                    client = None;
                }
                if resp_tx.send(res).is_err() {
                    return;
                }
            }
        })
        .map_err(|e| format!("spawn mobai worker thread: {e}"))?;
    Ok(Worker { req_tx, resp_rx, pending: false, last: Vec::new() })
}
static COOLDOWN: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();

/// Sidecar binary search order after the
/// `BEDROCK_ENTITY_SIDECAR_BIN` / `BEDROCK_NATIVE_LIBRARY_DIR`
/// overrides, mirroring `bedrock_sidecar::sidecar_candidates`:
/// beside the velors executable (installed layout, with the
/// platform exe suffix so `bedrock-entity-sidecar.exe` is
/// found on Windows), then the repo layout under the
/// executable dir and the working directory (dev runs).
pub fn entity_sidecar_candidates(
    exe_dir: Option<&Path>,
    cwd: &Path,
) -> Vec<PathBuf> {
    let exe_name = format!(
        "bedrock-entity-sidecar{}",
        std::env::consts::EXE_SUFFIX
    );
    let mut out = Vec::new();
    if let Some(dir) = exe_dir {
        out.push(dir.join(".velors/bin").join(format!(
            "velors-engine-mob{}",
            std::env::consts::EXE_SUFFIX
        )));
        out.push(dir.join(&exe_name));
        out.push(
            dir.join("tools/bedrock-entity-sidecar").join(&exe_name),
        );
    }
    out.push(cwd.join(&exe_name));
    out.push(
        cwd.join("tools/bedrock-entity-sidecar").join(&exe_name),
    );
    out.dedup();
    out
}

/// [`discover`] with inputs injected, so the Windows/exe-dir
/// route is regression-testable without mutating process
/// env. An env override that is set but missing is a loud
/// error naming the path, never a silent fallthrough to
/// the candidate search (the operator named that binary).
fn discover_from(
    env_bin: Option<&str>,
    env_native_library_dir: Option<&str>,
    exe_dir: Option<&Path>,
    cwd: &Path,
    is_file: impl Fn(&Path) -> bool,
) -> Result<PathBuf, String> {
    if let Some(bin) = env_bin {
        let path = PathBuf::from(bin);
        if is_file(&path) {
            return Ok(path);
        }
        return Err(format!(
            "BEDROCK_ENTITY_SIDECAR_BIN={bin} does not exist"
        ));
    }
    if let Some(dir) = env_native_library_dir {
        let path =
            PathBuf::from(dir).join("libvelors_mob.so");
        if is_file(&path) {
            return Ok(path);
        }
    }
    for candidate in entity_sidecar_candidates(exe_dir, cwd) {
        if is_file(&candidate) {
            return Ok(candidate);
        }
    }
    Err(
        "bedrock mob engine not found beside the executable"
            .to_string(),
    )
}

fn discover() -> Result<PathBuf, String> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let cwd = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."));
    discover_from(
        std::env::var("BEDROCK_ENTITY_SIDECAR_BIN").ok().as_deref(),
        std::env::var("BEDROCK_NATIVE_LIBRARY_DIR").ok().as_deref(),
        exe_dir.as_deref(),
        &cwd,
        |p| p.is_file(),
    )
}

fn spawn() -> Result<Client, String> {
    let bin = discover()?;
    let mut cmd = Command::new(&bin);
    if cfg!(target_os = "android") {
        // Phone: cap the sidecar so it cannot starve the
        // client + tick thread sharing the SoC.
        cmd.env("GOMAXPROCS", "1");
    } else if let Ok(cores) = std::thread::available_parallelism() {
        // Desktop: the sidecar may use every core.
        cmd.env("GOMAXPROCS", cores.get().to_string());
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("spawn {}: {e}", bin.display()))?;
    let stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let mut client = Client { child, stdin, stdout };
    let hello = client.roundtrip("{\"type\":\"hello\"}")?;
    // Sidecar renamed bedrock-entity -> helix-entity;
    // accept both hello identities (deployed sidecars in
    // the field carry either name).
    if !hello.contains("bedrock-entity")
        && !hello.contains("helix-entity")
    {
        return Err(format!("bad hello from entity sidecar: {hello}"));
    }
    Ok(client)
}

impl Client {
    fn roundtrip(&mut self, line: &str) -> Result<String, String> {
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|()| self.stdin.write_all(b"\n"))
            .and_then(|()| self.stdin.flush())
            .map_err(|e| format!("entity sidecar write: {e}"))?;
        let mut out = String::new();
        let n = self
            .stdout
            .read_line(&mut out)
            .map_err(|e| format!("entity sidecar read: {e}"))?;
        if n == 0 {
            return Err("entity sidecar closed stdout".into());
        }
        Ok(out)
    }
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn opt_item_json(item: &Option<String>) -> String {
    match item {
        Some(name) => format!("\"{}\"", esc(name)),
        None => "null".to_string(),
    }
}

fn opt_pos_json(pos: &Option<[f64; 3]>) -> String {
    match pos {
        Some(p) => format!("[{:.2},{:.2},{:.2}]", p[0], p[1], p[2]),
        None => "null".to_string(),
    }
}

const B64: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0),
                 *chunk.get(2).unwrap_or(&0)];
        out.push(B64[(b[0] >> 2) as usize] as char);
        out.push(B64[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            B64[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
        } else { '=' });
        out.push(if chunk.len() > 2 {
            B64[(b[2] & 63) as usize] as char
        } else { '=' });
    }
    out
}

fn armor_json(armor: &[Option<String>; 4]) -> String {
    let parts: Vec<String> = armor.iter()
        .map(|a| opt_item_json(a)).collect();
    format!("[{}]", parts.join(","))
}

fn opt_ipos_json(pos: &Option<[i32; 3]>) -> String {
    match pos {
        Some(p) => format!("[{},{},{}]", p[0], p[1], p[2]),
        None => "null".to_string(),
    }
}

fn stacks_json(stacks: &[(String, i32)]) -> String {
    let parts: Vec<String> = stacks.iter().map(|(n, c)| {
        format!("{{\"name\":\"{}\",\"count\":{}}}", esc(n), c)
    }).collect();
    format!("[{}]", parts.join(","))
}

fn grid_json(g: &BlockGrid) -> String {
    let mut palette = String::new();
    for (i, (name, flags)) in g.palette.iter().enumerate() {
        if i > 0 { palette.push(','); }
        palette.push_str(&format!("[\"{}\",{}]", esc(name), flags));
    }
    // One byte per cell while the palette fits, else u16 LE.
    let (cell_bytes, raw): (usize, Vec<u8>) = if g.palette.len() <= 256 {
        (1, g.cells.iter().map(|c| *c as u8).collect())
    } else {
        (2, g.cells.iter().flat_map(|c| c.to_le_bytes()).collect())
    };
    format!(
        "{{\"dim\":{},\"origin\":[{},{},{}],\"size\":[{},{},{}],\
         \"palette\":[{}],\"cell_bytes\":{},\"cells\":\"{}\"}}",
        g.dimension, g.origin[0], g.origin[1], g.origin[2],
        g.size[0], g.size[1], g.size[2], palette, cell_bytes,
        base64(&raw))
}

/// One tick of Bedrock decisions for `mobs` (protocol v2).
/// `grids` may be empty on ticks where the caller reuses the
/// sidecar's cached grid. Errors arm a 60s cooldown so a
/// missing sidecar is not respawned every tick; the caller
/// logs the first error and stops mob AI for the tick (no
/// silent java fallback under `mobai=bedrock`).
pub fn tick_decisions(
    tick: u64,
    params: &TickParams,
    mobs: &[MobSnapshot],
    players: &[PlayerSnapshot],
    grids: &[BlockGrid],
    items: &[ItemSnapshot],
    raid_dims: &[i32],
) -> Result<Vec<Decision>, String> {
    if mobs.is_empty() {
        return Ok(Vec::new());
    }
    {
        let cd = COOLDOWN.get_or_init(|| Mutex::new(None));
        if let Some(until) = *cd.lock().unwrap() {
            if Instant::now() < until {
                return Err("bedrock entity sidecar in retry cooldown".into());
            }
        }
    }
    let mut req = format!(
        "{{\"type\":\"tick\",\"v\":2,\"tick\":{tick},\"day\":{},\
         \"time\":{},\"difficulty\":{},\"peaceful\":{},\
         \"mob_griefing\":{},\"rain\":{:.2},\"mobs\":[",
        params.day, params.time_of_day, params.difficulty,
        params.difficulty == 0, params.mob_griefing,
        params.rain_level);
    for (i, m) in mobs.iter().enumerate() {
        if i > 0 { req.push(','); }
        req.push_str(&format!(
            "{{\"id\":{},\"kind\":\"{}\",\"dim\":{},\
             \"x\":{:.2},\"y\":{:.2},\"z\":{:.2},\
             \"vx\":{:.3},\"vy\":{:.3},\"vz\":{:.3},\
             \"yaw\":{:.1},\"pitch\":{:.1},\"head_yaw\":{:.1},\
             \"health\":{:.1},\"max_health\":{:.1},\
             \"category\":\"{}\",\"behavior\":\"{}\",\
             \"width\":{:.2},\"height\":{:.2},\"speed\":{:.2},\
             \"follow\":{:.1},\"flies\":{},\"on_ground\":{},\
             \"in_water\":{},\"under_water\":{},\"in_lava\":{},\
             \"on_fire\":{},\"baby\":{},\"sitting\":{},\"angry\":{},\
             \"in_love\":{},\"owner\":{},\"target\":{},\
             \"hurt_by\":{},\"held\":{},\"swell\":{},\"fuse\":{},\
             \"ignited\":{},\"home\":{},\"armor\":{},\
             \"held_block\":{},\"can_pick_up\":{},\"saddled\":{},\
             \"rider\":{},\"leashed_by\":{},\"sheared\":{},\
             \"size\":{},\"charged\":{},\"nectar\":{},\"air\":{},\
             \"trading_with\":{},\"profession\":\"{}\",\"bed\":{},\
             \"bell\":{},\"workstation\":{},\"sleeping\":{},\
             \"food\":{},\"seeds\":{},\"anger\":{},\"crystals\":{},\
             \"offhand\":{},\"inventory\":{},\"admire_until\":{},\
             \"named\":{},\"pushed_by\":{}}}",
            m.id, esc(&m.kind), m.dimension,
            m.pos[0], m.pos[1], m.pos[2],
            m.velocity[0], m.velocity[1], m.velocity[2],
            m.yaw, m.pitch, m.head_yaw, m.health, m.max_health,
            m.category, m.behavior, m.width, m.height, m.speed,
            m.follow_range, m.flies, m.on_ground, m.in_water,
            m.under_water, m.in_lava, m.on_fire, m.baby,
            m.sitting, m.angry, m.in_love, m.owner, m.target,
            m.hurt_by, opt_item_json(&m.held_item), m.swell_dir,
            m.fuse, m.ignited, opt_pos_json(&m.home),
            armor_json(&m.armor), opt_item_json(&m.held_block),
            m.can_pick_up, m.saddled, m.rider, m.leashed_by,
            m.sheared, m.size, m.charged, m.nectar, m.air,
            m.trading_with, esc(&m.profession),
            opt_ipos_json(&m.bed), opt_ipos_json(&m.bell),
            opt_ipos_json(&m.workstation), m.sleeping,
            m.food, m.seeds, m.anger, m.crystals,
            opt_item_json(&m.offhand), stacks_json(&m.inventory),
            m.admire_until, m.named, m.pushed_by));
    }
    req.push_str("],\"players\":[");
    for (i, p) in players.iter().enumerate() {
        if i > 0 { req.push(','); }
        req.push_str(&format!(
            "{{\"id\":{},\"dim\":{},\"x\":{:.2},\"y\":{:.2},\"z\":{:.2},\
             \"vx\":{:.3},\"vy\":{:.3},\"vz\":{:.3},\"yaw\":{:.1},\
             \"pitch\":{:.1},\"gamemode\":{},\"health\":{:.1},\
             \"held\":{},\"armour_cov\":{:.2},\"armor\":{},             \"sprinting\":{}}}",
            p.id, p.dimension, p.pos[0], p.pos[1], p.pos[2],
            p.velocity[0], p.velocity[1], p.velocity[2],
            p.yaw, p.pitch, p.gamemode, p.health,
            opt_item_json(&p.held_item), p.armour_coverage,
            armor_json(&p.armor), p.sprinting));
    }
    req.push_str("],\"items\":[");
    for (i, it) in items.iter().enumerate() {
        if i > 0 { req.push(','); }
        req.push_str(&format!(
            "{{\"id\":{},\"name\":\"{}\",\"count\":{},\"dim\":{},\
             \"x\":{:.2},\"y\":{:.2},\"z\":{:.2},\
             \"pickup_delay\":{}}}",
            it.id, esc(&it.name), it.count, it.dimension,
            it.pos[0], it.pos[1], it.pos[2], it.pickup_delay));
    }
    req.push_str("],\"raid_dims\":[");
    for (i, d) in raid_dims.iter().enumerate() {
        if i > 0 { req.push(','); }
        req.push_str(&d.to_string());
    }
    req.push_str("],\"grids\":[");
    for (i, g) in grids.iter().enumerate() {
        if i > 0 { req.push(','); }
        req.push_str(&grid_json(g));
    }
    req.push_str("]}");

    let slot = SHARED.get_or_init(|| Mutex::new(None));
    let mut guard = slot.lock().unwrap();
    if guard.is_none() {
        match spawn_worker() {
            Ok(w) => *guard = Some(w),
            Err(e) => {
                arm_cooldown();
                return Err(e);
            }
        }
    }
    let worker = guard.as_mut().unwrap();
    // Collect a late reply from an earlier tick first: it
    // becomes the standing decision set. Waiting is
    // bounded by the same timeout -- a hung sidecar costs
    // the tick at most TICK_DECISION_TIMEOUT, never a
    // full roundtrip stall.
    if worker.pending {
        match worker.resp_rx.recv_timeout(TICK_DECISION_TIMEOUT) {
            Ok(Ok(line)) => {
                worker.pending = false;
                match parse_decisions(&line) {
                    Ok(d) => worker.last = d,
                    Err(e) => return Err(e),
                }
            }
            Ok(Err(e)) => {
                worker.pending = false;
                arm_cooldown();
                return Err(e);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                return Ok(standing(&worker.last));
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                *guard = None;
                arm_cooldown();
                return Err(
                    "bedrock entity sidecar worker died".into());
            }
        }
    }
    if worker.req_tx.send(req).is_err() {
        *guard = None;
        arm_cooldown();
        return Err("bedrock entity sidecar worker died".into());
    }
    worker.pending = true;
    match worker.resp_rx.recv_timeout(TICK_DECISION_TIMEOUT) {
        Ok(Ok(line)) => {
            worker.pending = false;
            let decisions = parse_decisions(&line)?;
            worker.last = decisions.clone();
            Ok(decisions)
        }
        Ok(Err(e)) => {
            worker.pending = false;
            arm_cooldown();
            Err(e)
        }
        // Timeout = previous decisions stand; the late
        // reply is collected at the next tick.
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            Ok(standing(&worker.last))
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            *guard = None;
            arm_cooldown();
            Err("bedrock entity sidecar worker died".into())
        }
    }
}

/// Standing decisions reused on a sidecar timeout must
/// not re-fire one-shot intents: the same attack/shoot/
/// spawn/drop decision was re-applied every tick until
/// the late reply landed. Movement/target/look stand.
fn standing(decisions: &[Decision]) -> Vec<Decision> {
    decisions.iter().map(|d| {
        let mut d = d.clone();
        d.attack = None;
        d.shoot = None;
        d.teleport = None;
        d.breed_partner = 0;
        d.set_blocks.clear();
        d.break_blocks.clear();
        d.spawns.clear();
        d.drops.clear();
        d.remove_self = false;
        d.doors.clear();
        d.effect = None;
        d.heal = 0.0;
        d.actor_events.clear();
        d.take_items.clear();
        d.events.clear();
        d
    }).collect()
}

fn arm_cooldown() {
    let cd = COOLDOWN.get_or_init(|| Mutex::new(None));
    *cd.lock().unwrap() = Some(Instant::now() + Duration::from_secs(60));
}

/// Spawn the sidecar once (startup warmup) and return its
/// hello line, so the server log proves mobai=bedrock is
/// live before the first mob tick. Reuses the shared
/// client; a failure arms the same retry cooldown.
pub fn ensure_started() -> Result<String, String> {
    let slot = SHARED.get_or_init(|| Mutex::new(None));
    let mut guard = slot.lock().unwrap();
    if guard.is_none() {
        match spawn_worker() {
            Ok(w) => *guard = Some(w),
            Err(e) => {
                arm_cooldown();
                return Err(e);
            }
        }
    }
    let worker = guard.as_mut().unwrap();
    if worker.pending {
        // A tick request is already in flight; the sidecar
        // is demonstrably started.
        return Ok("bedrock mob engine answering hello".to_string());
    }
    if worker.req_tx.send("__hello__".to_string()).is_err() {
        *guard = None;
        arm_cooldown();
        return Err("bedrock entity sidecar worker died".into());
    }
    worker.pending = true;
    // Startup warmup may wait for the sidecar spawn+hello.
    match worker.resp_rx.recv_timeout(Duration::from_secs(15)) {
        Ok(Ok(_)) => {
            worker.pending = false;
            Ok("bedrock mob engine answering hello".to_string())
        }
        Ok(Err(e)) => {
            worker.pending = false;
            arm_cooldown();
            Err(e)
        }
        Err(_) => {
            // Leave pending set: the late hello reply is
            // collected (and discarded as a decision parse
            // would fail, so clear last) -- instead mark a
            // cooldown and report not-ready; tick_decisions
            // collects the pending reply next tick.
            arm_cooldown();
            Err("bedrock entity sidecar hello timed out".into())
        }
    }
}

pub fn shutdown_shared() {
    if let Some(slot) = SHARED.get() {
        if let Some(worker) = slot.lock().unwrap().take() {
            let _ = worker.req_tx.send("__shutdown__".to_string());
        }
    }
}

// --- minimal JSON reader for the decisions line ----------
// The shape is ours (tools/bedrock-entity-sidecar/main.go) but
// nested (attack/shoot intents), so the old split-on-"id"
// scan is not enough. This is a small recursive-descent
// reader, not a general JSON library.

#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter()
                .find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_f64(&self) -> Option<f64> {
        match self { Json::Num(n) => Some(*n), _ => None }
    }
    fn as_i64(&self) -> Option<i64> {
        self.as_f64().map(|n| n as i64)
    }
    fn as_bool(&self) -> Option<bool> {
        match self { Json::Bool(b) => Some(*b), _ => None }
    }
    fn as_str(&self) -> Option<&str> {
        match self { Json::Str(s) => Some(s), _ => None }
    }
    fn as_pos(&self) -> Option<[f64; 3]> {
        match self {
            Json::Arr(v) if v.len() == 3 => Some([
                v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?]),
            _ => None,
        }
    }
}

struct JsonReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> JsonReader<'a> {
    fn ws(&mut self) {
        while self.at < self.bytes.len()
            && self.bytes[self.at].is_ascii_whitespace()
        {
            self.at += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.bytes.get(self.at).copied()
    }
    fn value(&mut self) -> Result<Json, String> {
        match self.peek().ok_or("eof in json")? {
            b'{' => {
                self.at += 1;
                let mut pairs = Vec::new();
                if self.peek() == Some(b'}') {
                    self.at += 1;
                    return Ok(Json::Obj(pairs));
                }
                loop {
                    let key = match self.value()? {
                        Json::Str(s) => s,
                        _ => return Err("object key not string".into()),
                    };
                    if self.peek() != Some(b':') {
                        return Err("expected : in json".into());
                    }
                    self.at += 1;
                    let val = self.value()?;
                    pairs.push((key, val));
                    match self.peek() {
                        Some(b',') => { self.at += 1; }
                        Some(b'}') => {
                            self.at += 1;
                            return Ok(Json::Obj(pairs));
                        }
                        _ => return Err("expected , or }".into()),
                    }
                }
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                if self.peek() == Some(b']') {
                    self.at += 1;
                    return Ok(Json::Arr(items));
                }
                loop {
                    items.push(self.value()?);
                    match self.peek() {
                        Some(b',') => { self.at += 1; }
                        Some(b']') => {
                            self.at += 1;
                            return Ok(Json::Arr(items));
                        }
                        _ => return Err("expected , or ]".into()),
                    }
                }
            }
            b'"' => Ok(Json::Str(self.string()?)),
            b't' => self.lit("true", Json::Bool(true)),
            b'f' => self.lit("false", Json::Bool(false)),
            b'n' => self.lit("null", Json::Null),
            _ => self.number(),
        }
    }
    fn lit(&mut self, word: &str, val: Json) -> Result<Json, String> {
        if self.bytes[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            Ok(val)
        } else {
            Err(format!("bad literal, want {word}"))
        }
    }
    fn string(&mut self) -> Result<String, String> {
        // Opening quote is at self.at.
        self.at += 1;
        let mut out = String::new();
        loop {
            let b = *self.bytes.get(self.at)
                .ok_or("unterminated string")?;
            self.at += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = *self.bytes.get(self.at)
                        .ok_or("unterminated escape")?;
                    self.at += 1;
                    match e {
                        b'n' => out.push('\n'),
                        b't' => out.push('\t'),
                        b'r' => out.push('\r'),
                        b'u' => {
                            let hex = self.bytes
                                .get(self.at..self.at + 4)
                                .ok_or("bad \\u escape")?;
                            let hex = std::str::from_utf8(hex)
                                .map_err(|_| "bad \\u escape")?;
                            let code = u32::from_str_radix(hex, 16)
                                .map_err(|_| "bad \\u escape")?;
                            self.at += 4;
                            out.push(char::from_u32(code)
                                .unwrap_or('\u{fffd}'));
                        }
                        other => out.push(other as char),
                    }
                }
                _ => {
                    // Copy the full UTF-8 sequence.
                    let start = self.at - 1;
                    let len = if b < 0x80 { 1 }
                        else if b >> 5 == 0b110 { 2 }
                        else if b >> 4 == 0b1110 { 3 }
                        else { 4 };
                    let end = (start + len).min(self.bytes.len());
                    match std::str::from_utf8(
                        &self.bytes[start..end]) {
                        Ok(s) => {
                            out.push_str(s);
                            self.at = end;
                        }
                        Err(_) => out.push('\u{fffd}'),
                    }
                }
            }
        }
    }
    fn number(&mut self) -> Result<Json, String> {
        let start = self.at;
        while self.at < self.bytes.len()
            && matches!(self.bytes[self.at],
                        b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
        {
            self.at += 1;
        }
        std::str::from_utf8(&self.bytes[start..self.at])
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .map(Json::Num)
            .ok_or_else(|| "bad number in json".to_string())
    }
}

fn block_intents(v: Option<&Json>) -> Vec<BlockIntent> {
    let Some(Json::Arr(items)) = v else { return Vec::new() };
    items.iter().filter_map(|item| {
        let pos = item.get("pos")?.as_pos()?;
        Some(BlockIntent {
            dimension: item.get("dim")
                .and_then(|d| d.as_i64()).unwrap_or(0) as i32,
            pos: [pos[0] as i32, pos[1] as i32, pos[2] as i32],
            name: item.get("name")
                .and_then(|n| n.as_str())
                .unwrap_or_default().to_string(),
        })
    }).collect()
}

fn arr_of<T>(
    v: Option<&Json>,
    mut f: impl FnMut(&Json) -> Option<T>,
) -> Vec<T> {
    match v {
        Some(Json::Arr(items)) => {
            items.iter().filter_map(|i| f(i)).collect()
        }
        _ => Vec::new(),
    }
}

fn parse_decisions(line: &str) -> Result<Vec<Decision>, String> {
    let mut reader = JsonReader { bytes: line.as_bytes(), at: 0 };
    let root = reader.value()?;
    if let Some(err) = root.get("error").and_then(|e| e.as_str()) {
        return Err(format!("bedrock entity sidecar: {err}"));
    }
    let Some(Json::Arr(items)) = root.get("decisions") else {
        return Err("sidecar reply has no decisions array".into());
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let id = item.get("id").and_then(|v| v.as_i64())
            .ok_or("decision without id")?;
        let attack = item.get("attack").and_then(|a| {
            Some(AttackIntent {
                target: a.get("target")?.as_i64()?,
                damage: a.get("damage").and_then(|d| d.as_f64()),
                knockback: a.get("knockback")
                    .and_then(|k| k.as_f64()).unwrap_or(0.0),
                cause: a.get("cause")
                    .and_then(|c| c.as_str())
                    .unwrap_or("melee").to_string(),
            })
        });
        let shoot = item.get("shoot").and_then(|s| {
            Some(ShootIntent {
                target: s.get("target")
                    .and_then(|t| t.as_i64()).unwrap_or(0),
                power: s.get("power")
                    .and_then(|p| p.as_f64()).unwrap_or(1.0),
                def: s.get("def")
                    .and_then(|d| d.as_str())
                    .unwrap_or_default().to_string(),
                from: s.get("from").and_then(|f| f.as_pos()),
                dir: s.get("dir").and_then(|d| d.as_pos()),
            })
        });
        out.push(Decision {
            id,
            target: item.get("target")
                .and_then(|v| v.as_i64()).unwrap_or(0),
            move_to: item.get("move").and_then(|v| v.as_pos()),
            speed: item.get("speed")
                .and_then(|v| v.as_f64()).unwrap_or(0.0),
            look: item.get("look").and_then(|v| v.as_pos()),
            attack,
            shoot,
            swell_dir: item.get("swell")
                .and_then(|v| v.as_i64()).unwrap_or(0) as i32,
            jump: item.get("jump")
                .and_then(|v| v.as_bool()).unwrap_or(false),
            velocity: item.get("vel").and_then(|v| v.as_pos()),
            teleport: item.get("teleport")
                .and_then(|v| v.as_pos()),
            panicking: item.get("panic")
                .and_then(|v| v.as_bool()).unwrap_or(false),
            sitting: item.get("sitting")
                .and_then(|v| v.as_bool()),
            breed_partner: item.get("breed")
                .and_then(|v| v.as_i64()).unwrap_or(0),
            set_blocks: block_intents(item.get("set_blocks")),
            break_blocks: block_intents(item.get("break_blocks")),
            spawns: arr_of(item.get("spawns"), |v| {
                Some(SpawnIntent {
                    kind: v.get("kind")?.as_str()?.to_string(),
                    pos: v.get("pos").and_then(|p| p.as_pos())
                        .unwrap_or([0.0; 3]),
                    baby: v.get("baby")
                        .and_then(|b| b.as_bool()).unwrap_or(false),
                })
            }),
            drops: arr_of(item.get("drops"), |v| {
                Some(DropIntent {
                    name: v.get("name")?.as_str()?.to_string(),
                    count: v.get("count")
                        .and_then(|c| c.as_i64()).unwrap_or(1) as i32,
                    pos: v.get("pos").and_then(|p| p.as_pos())
                        .unwrap_or([0.0; 3]),
                    vel: v.get("vel").and_then(|p| p.as_pos())
                        .unwrap_or([0.0; 3]),
                })
            }),
            remove_self: item.get("remove_self")
                .and_then(|v| v.as_bool()).unwrap_or(false),
            doors: arr_of(item.get("doors"), |v| {
                let p = v.get("pos")?.as_pos()?;
                Some(DoorIntent {
                    pos: [p[0] as i32, p[1] as i32, p[2] as i32],
                    open: v.get("open")
                        .and_then(|o| o.as_bool()).unwrap_or(false),
                })
            }),
            held_set: item.get("held_set")
                .and_then(|v| v.as_bool()).unwrap_or(false),
            held: item.get("held")
                .and_then(|v| v.as_str()).map(|s| s.to_string()),
            armor_set: arr_of(item.get("armor_set"), |v| {
                Some((
                    v.get("slot")?.as_i64()? as i32,
                    v.get("name").and_then(|n| n.as_str())
                        .unwrap_or_default().to_string(),
                ))
            }),
            effect: item.get("effect").and_then(|e| {
                Some(EffectIntent {
                    name: e.get("name")?.as_str()?.to_string(),
                    amplifier: e.get("amplifier")
                        .and_then(|a| a.as_i64()).unwrap_or(0) as i32,
                    ticks: e.get("ticks")
                        .and_then(|t| t.as_i64()).unwrap_or(0) as i32,
                })
            }),
            heal: item.get("heal")
                .and_then(|v| v.as_f64()).unwrap_or(0.0),
            actor_events: arr_of(item.get("actor_events"),
                |v| v.as_i64().map(|n| n as i32)),
            sleeping: item.get("sleeping")
                .and_then(|v| v.as_bool()),
            poi_claim: item.get("poi_claim").and_then(|p| {
                let pos = p.get("pos")?.as_pos()?;
                Some((
                    p.get("kind")?.as_str()?.to_string(),
                    [pos[0] as i32, pos[1] as i32, pos[2] as i32],
                ))
            }),
            anger_delta: item.get("anger_delta")
                .and_then(|v| v.as_i64()).unwrap_or(0) as i32,
            work_stamp: item.get("work_stamp")
                .and_then(|v| v.as_bool()).unwrap_or(false),
            home_set: item.get("home_set").and_then(|v| v.as_pos()),
            ride: item.get("ride")
                .and_then(|v| v.as_i64()).unwrap_or(0),
            take_items: arr_of(item.get("take_items"),
                |v| v.as_i64()),
            inventory: arr_of(item.get("inventory"), |v| {
                Some((
                    v.get("name")?.as_str()?.to_string(),
                    v.get("count").and_then(|c| c.as_i64())
                        .unwrap_or(1) as i32,
                ))
            }),
            inv_set: item.get("inv_set")
                .and_then(|v| v.as_bool()).unwrap_or(false),
            events: arr_of(item.get("events"), |v| {
                Some((
                    v.get("target").and_then(|t| t.as_i64())
                        .unwrap_or(0),
                    v.get("event")?.as_str()?.to_string(),
                ))
            }),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_sidecar_decisions_v2() {
        let line = r#"{"type":"decisions","v":2,"decisions":[
          {"id":1,"target":99,"move":[7,64,7],"speed":4.7,
           "look":[9,65,7],"attack":{"target":99,"knockback":0.4},
           "panic":false},
          {"id":2,"target":0,"shoot":{"target":99,"power":0.8,
           "def":"minecraft:arrow"},"swell":1,"jump":true,
           "vel":[0,0.42,0],
           "set_blocks":[{"dim":0,"pos":[1,64,2],
                          "name":"minecraft:dirt"}]}]}"#;
        let d = parse_decisions(line).unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].target, 99);
        assert_eq!(d[0].move_to, Some([7.0, 64.0, 7.0]));
        assert_eq!(d[0].speed, 4.7);
        assert_eq!(d[0].attack.as_ref().unwrap().target, 99);
        assert_eq!(d[0].attack.as_ref().unwrap().damage, None);
        assert_eq!(d[1].shoot.as_ref().unwrap().power, 0.8);
        assert_eq!(d[1].swell_dir, 1);
        assert!(d[1].jump);
        assert_eq!(d[1].set_blocks[0].name, "minecraft:dirt");
        // Error replies and malformed lines are loud errors,
        // never an empty decision list read as "all idle".
        assert!(parse_decisions(r#"{"error":"boom"}"#).is_err());
        assert!(parse_decisions("not json").is_err());
        assert_eq!(base64(b"hello"), "aGVsbG8=");
        assert_eq!(base64(&[0xff, 0x00]), "/wA=");
        // Extended intents (full goal sets) parse too.
        let line = r#"{"type":"decisions","v":2,"decisions":[
          {"id":3,"target":0,
           "spawns":[{"kind":"minecraft:vex","pos":[1,64,2]}],
           "drops":[{"name":"minecraft:gold_ingot","count":2,
                     "pos":[1,64,2],"vel":[0,0.2,0]}],
           "doors":[{"pos":[4,64,4],"open":true}],
           "held_set":true,"held":"minecraft:crossbow",
           "effect":{"name":"speed","amplifier":1,"ticks":600},
           "heal":2,"actor_events":[18],"sleeping":true,
           "poi_claim":{"kind":"bed","pos":[5,64,5]},
           "anger_delta":35,"work_stamp":true,"ride":77,
           "take_items":[50],"inv_set":true,
           "inventory":[{"name":"offhand:minecraft:gold_ingot",
                         "count":1}],
           "events":[{"target":9,
                      "event":"minecraft:become_wololo"}],
           "remove_self":false}]}"#;
        let d = parse_decisions(line).unwrap();
        assert_eq!(d[0].spawns[0].kind, "minecraft:vex");
        assert_eq!(d[0].drops[0].count, 2);
        assert!(d[0].doors[0].open);
        assert_eq!(d[0].held.as_deref(),
                   Some("minecraft:crossbow"));
        assert_eq!(d[0].effect.as_ref().unwrap().ticks, 600);
        assert_eq!(d[0].poi_claim.as_ref().unwrap().0, "bed");
        assert_eq!(d[0].anger_delta, 35);
        assert_eq!(d[0].take_items, vec![50]);
        assert_eq!(d[0].events[0].1, "minecraft:become_wololo");
    }

    #[test]
    fn discover_uses_exe_suffix_and_exe_dir() {
        // Regression (Windows): the sidecar name was
        // hardcoded without `.exe` and searched only
        // relative to cwd, so an installed
        // `bedrock-entity-sidecar.exe` beside velors.exe was
        // never found and mobai=bedrock never went live.
        let exe_dir = Path::new("/install");
        let cwd = Path::new("/work");
        let name = format!(
            "bedrock-entity-sidecar{}",
            std::env::consts::EXE_SUFFIX
        );
        let candidates =
            entity_sidecar_candidates(Some(exe_dir), cwd);
        assert_eq!(candidates[0], exe_dir.join(&name));
        assert_eq!(
            candidates[1],
            exe_dir.join("tools/bedrock-entity-sidecar").join(&name)
        );
        assert_eq!(candidates[2], cwd.join(&name));
        assert_eq!(
            candidates[3],
            cwd.join("tools/bedrock-entity-sidecar").join(&name)
        );
        // Beside-the-exe wins over cwd.
        let found = discover_from(
            None,
            None,
            Some(exe_dir),
            cwd,
            |p| p == exe_dir.join(&name) || p == cwd.join(&name),
        )
        .unwrap();
        assert_eq!(found, exe_dir.join(&name));
        // Env override set but missing: loud error naming
        // the path, no silent candidate fallthrough.
        let err = discover_from(
            Some("/nope/bedrock-entity-sidecar.exe"),
            None,
            Some(exe_dir),
            cwd,
            |_| true,
        )
        .unwrap_err();
        assert!(
            err.contains("BEDROCK_ENTITY_SIDECAR_BIN=/nope/"),
            "{err}"
        );
    }
}
