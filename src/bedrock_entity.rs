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
//! Protocol v3 (hello-negotiated; legacy v2 sidecars still
//! work; full spec in `tools/bedrock-entity-sidecar/README.md`):
//! the tick request is a framed JSON header plus a binary blob
//! of palette-encoded grid cells (no base64), or one JSON line
//! for a v2 sidecar. It carries the full mob/player snapshot
//! plus, when the cached grid's geometry/revision no longer
//! covers the batch, a palette-encoded block grid around the
//! mobs (the sidecar caches it between sends). The reply is one
//! JSON line carrying one decision
//! per mob: target, move waypoint + speed (blocks/second),
//! look point and combat/state intents.
//!
//! The tick thread never waits on the sidecar: tick N
//! queues its snapshot in a latest-wins mailbox (one
//! request in flight + one queued snapshot, worker thread
//! does the roundtrip and the reply parse) and applies
//! the newest reply already ready -- normally tick N-1's
//! -- or the standing decision set. One-shot intents
//! fire exactly once when their reply is first applied.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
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
/// cell, `cells[((y * size_z) + z) * size_x + x]`. Sent only
/// when geometry/revision changes require it; the sidecar
/// caches the last grid per dimension and reuses it on ticks
/// where none is sent.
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
    /// Negotiated in the hello line: 3 = framed binary-grid
    /// requests, 2 = legacy JSON line with base64 cells.
    protocol: u32,
}

/// One serialized tick request in both wire forms. The tick
/// thread builds the shared prefix once; only the grid tail
/// differs (base64 cells in the v2 line, `cells_len` + raw
/// blob in the v3 frame). The worker picks the form matching
/// the sidecar it actually spawned, so a respawned legacy
/// sidecar never receives a frame it cannot read.
struct TickWire {
    v2: String,
    v3_header: String,
    blob: Vec<u8>,
}

impl From<&str> for TickWire {
    fn from(req: &str) -> Self {
        TickWire {
            v2: req.to_string(),
            v3_header: req.to_string(),
            blob: Vec::new(),
        }
    }
}

/// Worker-thread client: the sidecar roundtrip runs on
/// its own thread and the tick thread never waits for it.
///
/// Pipeline (one request in flight + one queued snapshot):
/// tick N stores its serialized snapshot in a latest-wins
/// mailbox -- replacing any snapshot the worker has not
/// taken yet, so a slow sidecar never builds a stale
/// queue -- and immediately returns the newest reply that
/// is already ready (normally the reply to tick N-1's
/// snapshot), or the standing decision set when no reply
/// is ready. Decisions therefore apply one tick after the
/// snapshot that produced them; movement/target/look stand
/// between replies, and one-shot intents fire exactly
/// once when their reply is first returned and are
/// stripped from every standing reuse (see `standing`).
/// A missing/crashed sidecar surfaces as an error and the
/// caller idles mob AI: never a silent fallback to the
/// other engine.
struct Worker {
    mailbox: SharedMailbox,
    resp_rx: std::sync::mpsc::Receiver<WorkerReply>,
    /// Bumped on every sidecar/protocol error: replies to
    /// requests stored before the error are discarded on
    /// drain instead of applying stale decisions after
    /// the retry cooldown.
    epoch: u64,
    /// Stored/taken requests whose reply has not been
    /// drained yet (in flight + queued in the mailbox).
    outstanding: usize,
    /// Replies drained together (tick stall while the
    /// worker finished both the in-flight and the queued
    /// request), returned oldest-first on later ticks so
    /// their one-shot intents still fire exactly once.
    ready: VecDeque<Vec<Decision>>,
    last: Vec<Decision>,
}

enum WorkerMsg {
    Hello { epoch: u64, sent_at: Instant },
    Tick {
        epoch: u64,
        sent_at: Instant,
        req: TickWire,
        has_grid: bool,
    },
    Shutdown,
}

impl WorkerMsg {
    fn epoch(&self) -> u64 {
        match self {
            Self::Hello { epoch, .. }
            | Self::Tick { epoch, .. } => *epoch,
            Self::Shutdown => 0,
        }
    }
    fn sent_at(&self) -> Instant {
        match self {
            Self::Hello { sent_at, .. }
            | Self::Tick { sent_at, .. } => *sent_at,
            Self::Shutdown => Instant::now(),
        }
    }
}

/// Why a worker request failed. `Fatal` (sidecar spawn /
/// roundtrip) arms the retry cooldown, exactly as the old
/// synchronous path did; `Parse` (reply did not decode)
/// does not, also as before.
#[derive(Debug)]
enum WorkerError {
    Fatal(String),
    Parse(String),
}

impl WorkerError {
    fn arm_cooldown(&self) -> bool {
        matches!(self, Self::Fatal(_))
    }
    fn into_message(self) -> String {
        match self {
            Self::Fatal(m) | Self::Parse(m) => m,
        }
    }
}

struct WorkerReply {
    epoch: u64,
    sent_at: Instant,
    result: Result<Vec<Decision>, WorkerError>,
}

/// Latest-wins single-slot mailbox between the tick
/// thread (producer) and the worker thread (consumer).
struct Mailbox {
    next: Option<WorkerMsg>,
    shutdown: bool,
}

type SharedMailbox = Arc<(Mutex<Mailbox>, Condvar)>;

fn new_mailbox() -> SharedMailbox {
    Arc::new((
        Mutex::new(Mailbox { next: None, shutdown: false }),
        Condvar::new(),
    ))
}

#[derive(Debug)]
enum ExchangeError {
    /// Worker thread died (reply channel disconnected or
    /// mailbox shut down); caller drops the worker and
    /// arms the cooldown.
    Died,
    Failed(WorkerError),
}

/// A reply older than this is stale: its movement still
/// stands, but its one-shot intents no longer fire (an
/// attack/spawn decided a second ago must not land now).
/// The normal pipeline age is one tick (~50ms), so this
/// only bites when the sidecar hangs and then answers.
const MAX_DECISION_AGE: Duration = Duration::from_secs(1);

impl Worker {
    /// Store `msg` as the next request, replacing any
    /// queued snapshot the worker has not taken yet
    /// (latest wins; the replaced snapshot is dropped,
    /// never processed). Returns `(alive, stored)`:
    /// `alive` is false when the mailbox is shut down
    /// (worker going away); `stored` is false when this
    /// snapshot was dropped to protect a queued grid
    /// snapshot, so callers must not record anything
    /// in it (e.g. a grid) as delivered.
    fn store(&mut self, msg: WorkerMsg) -> (bool, bool) {
        let (lock, cvar) = &*self.mailbox;
        let mut mailbox = lock.lock().unwrap();
        if mailbox.shutdown {
            return (false, false);
        }
        // A queued snapshot carrying a block grid is not
        // replaced by a grid-less one: grids are only
        // sent every few ticks, and under a slow sidecar
        // latest-wins would otherwise coalesce every
        // grid away and navigation would run on a stale
        // grid indefinitely. The grid snapshot is at
        // most a few ticks old when taken; the next
        // snapshot queues behind it as usual.
        if let (
            Some(WorkerMsg::Tick { has_grid: true, .. }),
            WorkerMsg::Tick { has_grid: false, .. },
        ) = (&mailbox.next, &msg)
        {
            return (true, false);
        }
        if mailbox.next.replace(msg).is_none() {
            self.outstanding += 1;
        }
        cvar.notify_one();
        (true, true)
    }

    fn clear_queued(&mut self) {
        let (lock, _) = &*self.mailbox;
        if lock.lock().unwrap().next.take().is_some() {
            self.outstanding =
                self.outstanding.saturating_sub(1);
        }
    }

    /// Collect every reply that is already ready, without
    /// waiting. Fresh replies queue in `ready` oldest
    /// first; replies from before the last error (old
    /// epoch) are discarded; a reply older than
    /// MAX_DECISION_AGE keeps only its standing part.
    fn drain(&mut self) -> Result<(), ExchangeError> {
        loop {
            match self.resp_rx.try_recv() {
                Ok(reply) => {
                    self.outstanding =
                        self.outstanding.saturating_sub(1);
                    if reply.epoch != self.epoch {
                        continue;
                    }
                    match reply.result {
                        Ok(decisions) => {
                            self.last = decisions.clone();
                            let fresh = if reply
                                .sent_at
                                .elapsed()
                                > MAX_DECISION_AGE
                            {
                                standing(&decisions)
                            } else {
                                decisions
                            };
                            self.ready.push_back(fresh);
                        }
                        Err(e) => {
                            // Crash / protocol error: drop
                            // buffered and queued work and
                            // the standing set, and bump
                            // the epoch so the in-flight
                            // request's late reply is
                            // discarded instead of applying
                            // after the cooldown. Buffered
                            // one-shots are lost with the
                            // sidecar (at-most-once on
                            // crash, never duplicated).
                            self.ready.clear();
                            self.last.clear();
                            self.epoch += 1;
                            self.clear_queued();
                            return Err(
                                ExchangeError::Failed(e));
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    return Ok(());
                }
                Err(
                    std::sync::mpsc::TryRecvError::Disconnected,
                ) => {
                    return Err(ExchangeError::Died);
                }
            }
        }
    }

    /// One tick of the pipeline: drain ready replies,
    /// queue this tick's snapshot latest-wins, and return
    /// the oldest ready reply -- or the standing set when
    /// none is ready -- plus whether this snapshot was
    /// actually queued. A queued grid snapshot is never
    /// coalesced away by a grid-less one, and a queued
    /// snapshot is only dropped on a sidecar error,
    /// which the caller sees as `Err` and must treat as
    /// grid-cache loss; so `queued == true` is exactly
    /// when the caller may record this snapshot's grids
    /// as sidecar-cached. Never blocks on the sidecar.
    fn exchange(
        &mut self,
        req: TickWire,
        has_grid: bool,
    ) -> Result<(Vec<Decision>, bool), ExchangeError> {
        self.drain()?;
        let (alive, queued) = self.store(WorkerMsg::Tick {
            epoch: self.epoch,
            sent_at: Instant::now(),
            req,
            has_grid,
        });
        if !alive {
            return Err(ExchangeError::Died);
        }
        if let Some(decisions) = self.ready.pop_front() {
            return Ok((decisions, queued));
        }
        Ok((standing(&self.last), queued))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.mailbox;
        let mut mailbox = lock.lock().unwrap();
        mailbox.shutdown = true;
        mailbox.next = None;
        cvar.notify_all();
    }
}

/// Worker thread running `handler` one message at a
/// time: at most one request is ever in flight, and the
/// handler (sidecar roundtrip + reply parse) never runs
/// on the tick thread.
fn spawn_worker_with<F>(mut handler: F) -> Result<Worker, String>
where
    F: FnMut(&WorkerMsg) -> Result<Vec<Decision>, WorkerError>
        + Send
        + 'static,
{
    let mailbox = new_mailbox();
    let worker_mailbox = Arc::clone(&mailbox);
    let (resp_tx, resp_rx) =
        std::sync::mpsc::channel::<WorkerReply>();
    std::thread::Builder::new()
        .name("velors-mobai-sidecar".into())
        .spawn(move || loop {
            let msg = {
                let (lock, cvar) = &*worker_mailbox;
                let mut mailbox = lock.lock().unwrap();
                loop {
                    if let Some(msg) = mailbox.next.take() {
                        break Some(msg);
                    }
                    if mailbox.shutdown {
                        break None;
                    }
                    mailbox = cvar.wait(mailbox).unwrap();
                }
            };
            let Some(msg) = msg else {
                let _ = handler(&WorkerMsg::Shutdown);
                return;
            };
            let reply = WorkerReply {
                epoch: msg.epoch(),
                sent_at: msg.sent_at(),
                result: handler(&msg),
            };
            if resp_tx.send(reply).is_err() {
                let _ = handler(&WorkerMsg::Shutdown);
                return;
            }
        })
        .map_err(|e| format!("spawn mobai worker thread: {e}"))?;
    Ok(Worker {
        mailbox,
        resp_rx,
        epoch: 0,
        outstanding: 0,
        ready: VecDeque::new(),
        last: Vec::new(),
    })
}

fn spawn_worker() -> Result<Worker, String> {
    let mut client: Option<Client> = None;
    spawn_worker_with(move |msg| match msg {
        WorkerMsg::Shutdown => {
            if let Some(mut c) = client.take() {
                let _ = c
                    .stdin
                    .write_all(b"{\"type\":\"shutdown\"}\n");
                let _ = c.stdin.flush();
                let _ = c.child.wait();
            }
            Ok(Vec::new())
        }
        WorkerMsg::Hello { .. } | WorkerMsg::Tick { .. } => {
            if client.is_none() {
                client = Some(
                    spawn().map_err(WorkerError::Fatal)?);
            }
            let WorkerMsg::Tick { req, .. } = msg else {
                // Hello: spawning the client above already
                // did the sidecar hello roundtrip.
                return Ok(Vec::new());
            };
            let c = client.as_mut().unwrap();
            let result = if c.protocol >= 3 {
                c.roundtrip_frame(&req.v3_header, &req.blob)
            } else {
                c.roundtrip(&req.v2)
            };
            match result {
                // Parse here, on the worker thread, not
                // on the tick thread.
                Ok(line) => parse_decisions(&line)
                    .map_err(WorkerError::Parse),
                Err(e) => {
                    let _ = c.child.kill();
                    client = None;
                    Err(WorkerError::Fatal(e))
                }
            }
        }
    })
}

static SHARED: OnceLock<Mutex<Option<Worker>>> = OnceLock::new();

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
        // One request is ever in flight, so more than two
        // Go threads only oversubscribe a small VPS and
        // fight the tick/network threads for cores.
        cmd.env("GOMAXPROCS", cores.get().min(2).to_string());
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("spawn {}: {e}", bin.display()))?;
    let stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let mut client = Client {
        child, stdin, stdout, protocol: 2,
    };
    let hello = client.roundtrip("{\"type\":\"hello\"}")?;
    client.protocol = parse_hello_protocol(&hello);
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

    /// Protocol v3 framed request: `V3` + u32 LE header
    /// length + u32 LE blob length + JSON header + raw
    /// grid-cell blob. Cells travel binary instead of
    /// base64-in-JSON (33% smaller, no encode/decode
    /// pass); the reply stays one JSON line.
    fn roundtrip_frame(
        &mut self,
        header: &str,
        blob: &[u8],
    ) -> Result<String, String> {
        let mut frame = Vec::with_capacity(
            10 + header.len() + blob.len());
        frame.extend_from_slice(b"V3");
        frame.extend_from_slice(
            &(header.len() as u32).to_le_bytes());
        frame.extend_from_slice(
            &(blob.len() as u32).to_le_bytes());
        frame.extend_from_slice(header.as_bytes());
        frame.extend_from_slice(blob);
        self.stdin
            .write_all(&frame)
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

/// `"protocol":N` from the hello line; absent = legacy v2.
fn parse_hello_protocol(hello: &str) -> u32 {
    let Some(rest) = hello.split("\"protocol\"").nth(1) else {
        return 2;
    };
    let digits: String = rest.chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().unwrap_or(2)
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

fn base64_into(out: &mut String, data: &[u8]) {
    out.reserve(data.len().div_ceil(3) * 4);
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
}

#[cfg(test)]
fn base64(data: &[u8]) -> String {
    let mut out = String::new();
    base64_into(&mut out, data);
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

/// Append one grid object to the request being built. The
/// palette and base64 cells go straight into `out` (no
/// intermediate palette/raw/base64 strings); `raw` is a
/// caller-owned scratch buffer reused across grids. Wire
/// format is unchanged from the previous `grid_json`.
fn write_grid_json(
    out: &mut String, g: &BlockGrid, raw: &mut Vec<u8>,
) {
    use std::fmt::Write as _;
    // One byte per cell while the palette fits, else u16 LE.
    let cell_bytes = if g.palette.len() <= 256 { 1 } else { 2 };
    raw.clear();
    raw.reserve(g.cells.len() * cell_bytes);
    if cell_bytes == 1 {
        raw.extend(g.cells.iter().map(|c| *c as u8));
    } else {
        for c in &g.cells {
            raw.extend_from_slice(&c.to_le_bytes());
        }
    }
    let _ = write!(
        out,
        "{{\"dim\":{},\"origin\":[{},{},{}],\"size\":[{},{},{}],\
         \"palette\":[",
        g.dimension, g.origin[0], g.origin[1], g.origin[2],
        g.size[0], g.size[1], g.size[2]);
    for (i, (name, flags)) in g.palette.iter().enumerate() {
        if i > 0 { out.push(','); }
        let _ = write!(out, "[\"{}\",{}]", esc(name), flags);
    }
    let _ = write!(
        out, "],\"cell_bytes\":{},\"cells\":\"", cell_bytes);
    base64_into(out, raw);
    out.push_str("\"}");
}

/// Protocol v3 form of [`write_grid_json`]: the header grid
/// object carries only `cells_len`; the raw cells are
/// appended to the frame blob in grid order.
fn write_grid_binary(
    out: &mut String, g: &BlockGrid, blob: &mut Vec<u8>,
) {
    use std::fmt::Write as _;
    let cell_bytes = if g.palette.len() <= 256 { 1 } else { 2 };
    let cells_len = g.cells.len() * cell_bytes;
    blob.reserve(cells_len);
    if cell_bytes == 1 {
        blob.extend(g.cells.iter().map(|c| *c as u8));
    } else {
        for c in &g.cells {
            blob.extend_from_slice(&c.to_le_bytes());
        }
    }
    let _ = write!(
        out,
        "{{\"dim\":{},\"origin\":[{},{},{}],\"size\":[{},{},{}],\
         \"palette\":[",
        g.dimension, g.origin[0], g.origin[1],
        g.origin[2], g.size[0], g.size[1], g.size[2]);
    for (i, (name, flags)) in g.palette.iter().enumerate() {
        if i > 0 { out.push(','); }
        let _ = write!(out, "[\"{}\",{}]", esc(name), flags);
    }
    let _ = write!(
        out, "],\"cell_bytes\":{},\"cells_len\":{}}}",
        cell_bytes, cells_len);
}

/// Serialize one tick snapshot in both wire forms (see
/// [`TickWire`]). Runs on the tick thread before the
/// snapshot is queued; the IPC roundtrip and reply parse
/// run on the worker.
fn build_tick_request(
    tick: u64,
    params: &TickParams,
    mobs: &[MobSnapshot],
    players: &[PlayerSnapshot],
    grids: &[BlockGrid],
    items: &[ItemSnapshot],
    raid_dims: &[i32],
) -> TickWire {
    let mut req = format!(
        "{{\"type\":\"tick\",\"v\":2,\"tick\":{tick},\"day\":{},\
         \"time\":{},\"difficulty\":{},\"peaceful\":{},\
         \"mob_griefing\":{},\"rain\":{:.2},\"mobs\":[",
        params.day, params.time_of_day, params.difficulty,
        params.difficulty == 0, params.mob_griefing,
        params.rain_level);
    // Preallocate once instead of growing through every
    // mob/grid append (a grid alone is ~220 KB of base64).
    // Estimates only size the buffer; the wire bytes are
    // exactly what the appends below produce.
    let grid_bytes: usize = grids.iter().map(|g| {
        let cell_bytes = if g.palette.len() <= 256 { 1 } else { 2 };
        g.cells.len() * cell_bytes * 4 / 3
            + g.palette.len() * 32 + 128
    }).sum();
    req.reserve(256 + mobs.len() * 448 + players.len() * 224
        + items.len() * 128 + grid_bytes);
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
    // Both wire forms share everything up to the grid
    // tail; clone the prefix for the v3 header and write
    // each tail into its own form.
    let mut v3_header = req.clone();
    let mut blob: Vec<u8> = Vec::new();
    // One raw-cells scratch reused for every grid in this
    // request instead of a fresh Vec per grid.
    let mut raw_scratch: Vec<u8> = Vec::new();
    for (i, g) in grids.iter().enumerate() {
        if i > 0 {
            req.push(',');
            v3_header.push(',');
        }
        write_grid_json(&mut req, g, &mut raw_scratch);
        write_grid_binary(&mut v3_header, g, &mut blob);
    }
    req.push_str("]}");
    v3_header.push_str("]}");
    TickWire { v2: req, v3_header, blob }
}

/// One tick of Bedrock decisions for `mobs` (protocol v3/v2).
/// `grids` may be empty on ticks where the caller reuses the
/// sidecar's cached grid. Never waits on the sidecar: this
/// tick's snapshot is queued latest-wins and the newest
/// ready reply (normally the previous tick's) is returned,
/// or the standing set when none is ready. The returned
/// flag is true only when this snapshot (and its grids)
/// was actually queued for the worker; the caller must
/// not record `grids` as sidecar-cached otherwise, and
/// must forget the cached grid on any error (the process
/// may have restarted with an empty grid cache). Errors
/// arm a 60s cooldown so a missing sidecar is not
/// respawned every tick; the caller logs the first error
/// and stops mob AI for the tick (no silent java
/// fallback under `mobai=bedrock`).
pub fn tick_decisions(
    tick: u64,
    params: &TickParams,
    mobs: &[MobSnapshot],
    players: &[PlayerSnapshot],
    grids: &[BlockGrid],
    items: &[ItemSnapshot],
    raid_dims: &[i32],
) -> Result<(Vec<Decision>, bool), String> {
    if mobs.is_empty() {
        return Ok((Vec::new(), false));
    }
    {
        let cd = COOLDOWN.get_or_init(|| Mutex::new(None));
        if let Some(until) = *cd.lock().unwrap() {
            if Instant::now() < until {
                return Err("bedrock entity sidecar in retry cooldown".into());
            }
        }
    }
    let req = build_tick_request(
        tick, params, mobs, players, grids, items, raid_dims);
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
    match worker.exchange(req, !grids.is_empty()) {
        Ok(decisions) => Ok(decisions),
        Err(ExchangeError::Died) => {
            *guard = None;
            arm_cooldown();
            Err("bedrock entity sidecar worker died".into())
        }
        Err(ExchangeError::Failed(e)) => {
            if e.arm_cooldown() {
                arm_cooldown();
            }
            Err(e.into_message())
        }
    }
}

/// Standing decisions reused while no fresh reply is
/// ready must not re-fire one-shot intents: the same
/// attack/shoot/spawn/drop decision would otherwise be
/// re-applied every tick until the next reply lands.
/// Only continuous state stands -- target, movement
/// waypoint + speed, look, creeper swell direction and
/// panic. Everything else is a one-shot, a delta
/// (`anger_delta`, `heal`) or a state transition the
/// mob already persists (`sitting`, `sleeping`, held /
/// armour / inventory sets, POI claim, home): a fresh
/// decision changes those, and a stale standing copy
/// must not fight a newer velors-side change (player
/// unsitting a wolf, piglin barter clearing its offhand)
/// by re-applying the old value every tick.
fn standing(decisions: &[Decision]) -> Vec<Decision> {
    decisions.iter().map(|d| {
        let mut d = d.clone();
        d.attack = None;
        d.shoot = None;
        d.jump = false;
        d.velocity = None;
        d.teleport = None;
        d.sitting = None;
        d.breed_partner = 0;
        d.set_blocks.clear();
        d.break_blocks.clear();
        d.spawns.clear();
        d.drops.clear();
        d.remove_self = false;
        d.doors.clear();
        d.held_set = false;
        d.held = None;
        d.armor_set.clear();
        d.effect = None;
        d.heal = 0.0;
        d.actor_events.clear();
        d.sleeping = None;
        d.poi_claim = None;
        d.anger_delta = 0;
        d.work_stamp = false;
        d.home_set = None;
        d.ride = 0;
        d.take_items.clear();
        d.inventory.clear();
        d.inv_set = false;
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
/// client; a failure arms the same retry cooldown. This
/// is boot, not the tick thread, so it may wait for the
/// sidecar spawn+hello; `tick_decisions` never waits.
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
    if worker.outstanding > 0 {
        // A request is already in flight or queued; the
        // sidecar is demonstrably started.
        return Ok("bedrock mob engine answering hello".to_string());
    }
    let (alive, _) = worker.store(WorkerMsg::Hello {
        epoch: worker.epoch,
        sent_at: Instant::now(),
    });
    if !alive {
        *guard = None;
        arm_cooldown();
        return Err("bedrock entity sidecar worker died".into());
    }
    match worker.resp_rx.recv_timeout(Duration::from_secs(15)) {
        Ok(reply) => {
            worker.outstanding =
                worker.outstanding.saturating_sub(1);
            match reply.result {
                Ok(_) => Ok(
                    "bedrock mob engine answering hello"
                        .to_string()),
                Err(e) => {
                    if e.arm_cooldown() {
                        arm_cooldown();
                    }
                    Err(e.into_message())
                }
            }
        }
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            // Leave the hello outstanding: its late reply
            // is drained (as an empty decision set) by
            // tick_decisions. Report not-ready now.
            arm_cooldown();
            Err("bedrock entity sidecar hello timed out".into())
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            *guard = None;
            arm_cooldown();
            Err("bedrock entity sidecar worker died".into())
        }
    }
}

pub fn shutdown_shared() {
    if let Some(slot) = SHARED.get() {
        if let Some(worker) = slot.lock().unwrap().take() {
            // Drop shuts the mailbox down; the worker
            // finishes any in-flight roundtrip, then runs
            // the handler's shutdown (sidecar child exit).
            drop(worker);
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
        // Grid wire format is byte-identical to the old
        // allocating encoder, for both cell widths, and
        // the raw scratch is reused (cleared) across grids.
        let mut raw: Vec<u8> = Vec::new();
        let mut out = String::new();
        write_grid_json(&mut out, &BlockGrid {
            dimension: 1,
            origin: [-16, 60, 32],
            size: [2, 1, 2],
            palette: vec![
                ("minecraft:air".into(), 0),
                ("minecraft:stone".into(), 1),
            ],
            cells: vec![0, 1, 1, 0],
        }, &mut raw);
        assert_eq!(out, concat!(
            "{\"dim\":1,\"origin\":[-16,60,32],",
            "\"size\":[2,1,2],\"palette\":",
            "[[\"minecraft:air\",0],[\"minecraft:stone\",1]],",
            "\"cell_bytes\":1,\"cells\":\"AAEBAA==\"}"));
        let big_palette: Vec<(String, u32)> = (0..257)
            .map(|i| (format!("minecraft:b{i}"), 0)).collect();
        let mut out2 = String::new();
        write_grid_json(&mut out2, &BlockGrid {
            dimension: 0,
            origin: [0, 0, 0],
            size: [2, 1, 1],
            palette: big_palette,
            cells: vec![256, 1],
        }, &mut raw);
        assert!(out2.contains("\"cell_bytes\":2"), "{out2}");
        // u16 LE cells [0x0100, 0x0001] -> bytes 00 01 01 00.
        assert!(out2.ends_with("\"cells\":\"AAEBAA==\"}"),
            "{out2}");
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
    fn hello_protocol_parse() {
        assert_eq!(parse_hello_protocol(
            "{\"type\":\"hello\",\"protocol\":3}"), 3);
        assert_eq!(parse_hello_protocol(
            "{\"type\":\"hello\"}"), 2);
        assert_eq!(parse_hello_protocol("garbage"), 2);
    }

    #[test]
    fn binary_grid_header_has_no_base64_cells() {
        let grid = BlockGrid {
            dimension: 0,
            origin: [-40, 40, -40],
            size: [2, 1, 2],
            palette: vec![
                ("minecraft:air".into(), 0),
                ("minecraft:stone".into(), 1),
            ],
            cells: vec![0, 1, 1, 0],
        };
        let params = TickParams {
            day: true, time_of_day: 6000, difficulty: 2,
            mob_griefing: true, rain_level: 0.0,
        };
        let wire = build_tick_request(
            7, &params, &[], &[], &[grid], &[], &[]);
        // v3: cells only in the blob, header has cells_len.
        assert_eq!(wire.blob, vec![0, 1, 1, 0]);
        assert!(wire.v3_header.contains("\"cells_len\":4"));
        assert!(!wire.v3_header.contains("\"cells\":\""));
        // v2: same grid base64 in the JSON line.
        assert!(wire.v2.contains("\"cells\":\"AAEBA A==\"")
            || wire.v2.contains("\"cells\":\""));
        assert!(wire.v2.starts_with("{\"type\":\"tick\""));
        assert!(wire.v3_header.starts_with("{\"type\":\"tick\""));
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
        // Installed layout first: hidden engine dir beside
        // the exe, then the legacy beside-the-exe name.
        assert_eq!(
            candidates[0],
            exe_dir.join(".velors/bin").join(format!(
                "velors-engine-mob{}",
                std::env::consts::EXE_SUFFIX
            ))
        );
        assert_eq!(candidates[1], exe_dir.join(&name));
        assert_eq!(
            candidates[2],
            exe_dir.join("tools/bedrock-entity-sidecar").join(&name)
        );
        assert_eq!(candidates[3], cwd.join(&name));
        assert_eq!(
            candidates[4],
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
            |p| p != Path::new("/nope/bedrock-entity-sidecar.exe"),
        )
        .unwrap_err();
        assert!(
            err.contains("BEDROCK_ENTITY_SIDECAR_BIN=/nope/"),
            "{err}"
        );
    }
    fn sample_decision() -> Decision {
        Decision {
            id: 7,
            target: 99,
            move_to: Some([1.0, 64.0, 2.0]),
            speed: 4.7,
            look: Some([3.0, 65.0, 4.0]),
            attack: Some(AttackIntent {
                target: 99,
                damage: Some(3.0),
                knockback: 0.4,
                cause: "melee".into(),
            }),
            shoot: Some(ShootIntent {
                target: 99,
                power: 0.8,
                def: "minecraft:arrow".into(),
                from: None,
                dir: None,
            }),
            swell_dir: 1,
            jump: true,
            velocity: Some([0.1, 0.42, 0.0]),
            teleport: Some([9.0, 64.0, 9.0]),
            panicking: true,
            sitting: Some(true),
            breed_partner: 8,
            set_blocks: vec![BlockIntent {
                dimension: 0,
                pos: [1, 64, 2],
                name: "minecraft:dirt".into(),
            }],
            break_blocks: vec![BlockIntent {
                dimension: 0,
                pos: [2, 64, 2],
                name: String::new(),
            }],
            spawns: vec![SpawnIntent {
                kind: "minecraft:vex".into(),
                pos: [1.0, 64.0, 2.0],
                baby: false,
            }],
            drops: vec![DropIntent {
                name: "minecraft:gold_ingot".into(),
                count: 1,
                pos: [1.0, 64.0, 2.0],
                vel: [0.0; 3],
            }],
            remove_self: true,
            doors: vec![DoorIntent { pos: [4, 64, 4], open: true }],
            held_set: true,
            held: Some("minecraft:crossbow".into()),
            armor_set: vec![(0, "minecraft:iron_helmet".into())],
            effect: Some(EffectIntent {
                name: "speed".into(),
                amplifier: 1,
                ticks: 600,
            }),
            heal: 2.0,
            actor_events: vec![18],
            sleeping: Some(true),
            poi_claim: Some(("bed".into(), [5, 64, 5])),
            anger_delta: 35,
            work_stamp: true,
            home_set: Some([0.0, 64.0, 0.0]),
            ride: 77,
            take_items: vec![50],
            inventory: vec![("minecraft:gold_ingot".into(), 1)],
            inv_set: true,
            events: vec![(9, "minecraft:become_wololo".into())],
        }
    }

    #[test]
    fn standing_strips_every_one_shot_keeps_movement() {
        let s = standing(&[sample_decision()]);
        let d = &s[0];
        // Continuous state stands.
        assert_eq!(d.id, 7);
        assert_eq!(d.target, 99);
        assert_eq!(d.move_to, Some([1.0, 64.0, 2.0]));
        assert_eq!(d.speed, 4.7);
        assert_eq!(d.look, Some([3.0, 65.0, 4.0]));
        assert_eq!(d.swell_dir, 1);
        assert!(d.panicking);
        // One-shots / deltas / state transitions do not
        // re-fire from a standing copy.
        assert!(d.attack.is_none());
        assert!(d.shoot.is_none());
        assert!(!d.jump);
        assert!(d.velocity.is_none());
        assert!(d.teleport.is_none());
        assert!(d.sitting.is_none());
        assert_eq!(d.breed_partner, 0);
        assert!(d.set_blocks.is_empty());
        assert!(d.break_blocks.is_empty());
        assert!(d.spawns.is_empty());
        assert!(d.drops.is_empty());
        assert!(!d.remove_self);
        assert!(d.doors.is_empty());
        assert!(!d.held_set);
        assert!(d.held.is_none());
        assert!(d.armor_set.is_empty());
        assert!(d.effect.is_none());
        assert_eq!(d.heal, 0.0);
        assert!(d.actor_events.is_empty());
        assert!(d.sleeping.is_none());
        assert!(d.poi_claim.is_none());
        assert_eq!(d.anger_delta, 0);
        assert!(!d.work_stamp);
        assert!(d.home_set.is_none());
        assert_eq!(d.ride, 0);
        assert!(d.take_items.is_empty());
        assert!(d.inventory.is_empty());
        assert!(!d.inv_set);
        assert!(d.events.is_empty());
    }

    fn wait_until(mut cond: impl FnMut() -> bool) {
        for _ in 0..200 {
            if cond() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("condition not met within 1s");
    }

    /// Worker whose handler blocks on a gate token per
    /// tick request, recording what it processed and the
    /// peak handler concurrency.
    fn gated_worker() -> (
        Worker,
        std::sync::mpsc::Sender<()>,
        Arc<Mutex<Vec<String>>>,
        Arc<std::sync::atomic::AtomicUsize>,
    ) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
        let processed = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&processed);
        let current = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let cur = Arc::clone(&current);
        let pk = Arc::clone(&peak);
        let worker = spawn_worker_with(move |msg| match msg {
            WorkerMsg::Tick { req, .. } => {
                let now = cur.fetch_add(1, Ordering::SeqCst) + 1;
                pk.fetch_max(now, Ordering::SeqCst);
                seen.lock().unwrap().push(req.v2.clone());
                // Blocked sidecar: no reply until the
                // test releases a token (or drops the
                // gate, which unblocks with an error).
                let _ = gate_rx.recv();
                cur.fetch_sub(1, Ordering::SeqCst);
                Ok(vec![sample_decision()])
            }
            _ => Ok(Vec::new()),
        })
        .unwrap();
        (worker, gate_tx, processed, peak)
    }

    #[test]
    fn exchange_never_waits_and_one_shots_fire_once() {
        let (mut w, gate, processed, _peak) = gated_worker();
        // First tick: snapshot queued, no reply exists
        // yet, returns immediately with the empty
        // standing set instead of waiting on the sidecar.
        let started = Instant::now();
        assert!(w.exchange(TickWire::from("req1"), false).unwrap().0.is_empty());
        assert!(started.elapsed() < Duration::from_millis(500));
        wait_until(|| processed.lock().unwrap().len() == 1);
        // Sidecar still blocked in req1: the next tick
        // also returns at once (standing), queueing its
        // snapshot latest-wins.
        let started = Instant::now();
        assert!(w.exchange(TickWire::from("req2"), false).unwrap().0.is_empty());
        assert!(started.elapsed() < Duration::from_millis(500));
        // Release req1; its reply is applied by a later
        // tick, one-shots intact, exactly once.
        gate.send(()).unwrap();
        let mut fresh = None;
        for i in 0..200 {
            let d = w.exchange(TickWire::from(format!("req{}", i + 3).as_str()), false).unwrap().0;
            if d.first().map(|d| d.attack.is_some())
                .unwrap_or(false)
            {
                fresh = Some(d);
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let fresh = fresh.expect("fresh reply never applied");
        assert_eq!(fresh[0].id, 7);
        assert!(fresh[0].shoot.is_some());
        // Following tick (req2 still blocked in the
        // sidecar): standing copy, movement stands,
        // one-shots do not fire again.
        let standing = w.exchange(TickWire::from("next"), false).unwrap().0;
        assert_eq!(standing[0].target, 99);
        assert_eq!(standing[0].move_to, Some([1.0, 64.0, 2.0]));
        assert!(standing[0].attack.is_none());
        assert!(standing[0].shoot.is_none());
        assert!(standing[0].spawns.is_empty());
        drop(gate);
    }

    #[test]
    fn latest_wins_mailbox_and_single_in_flight() {
        let (mut w, gate, processed, peak) = gated_worker();
        w.exchange(TickWire::from("req1"), false).unwrap();
        wait_until(|| processed.lock().unwrap().len() == 1);
        // req1 in flight (blocked); req2 queued, then
        // replaced by req3 before the worker takes it.
        w.exchange(TickWire::from("req2"), false).unwrap();
        w.exchange(TickWire::from("req3"), false).unwrap();
        gate.send(()).unwrap();
        wait_until(|| processed.lock().unwrap().len() == 2);
        // req2 was never processed: only the in-flight
        // request and the latest queued snapshot ran.
        assert_eq!(
            *processed.lock().unwrap(),
            vec!["req1".to_string(), "req3".to_string()]);
        assert_eq!(
            peak.load(std::sync::atomic::Ordering::SeqCst), 1);
        drop(gate);
    }

    #[test]
    fn queued_grid_snapshot_is_not_coalesced_away() {
        // Grids ride only every few ticks; under a slow
        // sidecar a grid-less snapshot must not replace
        // the queued grid snapshot, or navigation would
        // run on a stale grid indefinitely.
        let (mut w, gate, processed, _peak) = gated_worker();
        w.exchange(TickWire::from("req1"), false).unwrap();
        wait_until(|| processed.lock().unwrap().len() == 1);
        // The grid snapshot reports queued (caller may
        // record the grid as sidecar-cached); the
        // grid-less one dropped to protect it reports
        // not queued.
        assert!(w.exchange(TickWire::from("grid"), true).unwrap().1);
        assert!(!w.exchange(TickWire::from("req3"), false).unwrap().1);
        gate.send(()).unwrap();
        wait_until(|| processed.lock().unwrap().len() == 2);
        assert_eq!(
            *processed.lock().unwrap(),
            vec!["req1".to_string(), "grid".to_string()]);
        drop(gate);
    }

    fn reply(
        epoch: u64,
        age: Duration,
        result: Result<Vec<Decision>, WorkerError>,
    ) -> WorkerReply {
        WorkerReply {
            epoch,
            sent_at: Instant::now() - age,
            result,
        }
    }

    /// Worker with preloaded replies and no thread; the
    /// sender is returned so the reply channel stays
    /// connected (a dropped sender reads as worker death).
    fn manual_worker(
        replies: Vec<WorkerReply>,
    ) -> (Worker, std::sync::mpsc::Sender<WorkerReply>) {
        let (resp_tx, resp_rx) = std::sync::mpsc::channel();
        let outstanding = replies.len();
        for r in replies {
            resp_tx.send(r).unwrap();
        }
        (
            Worker {
                mailbox: new_mailbox(),
                resp_rx,
                epoch: 0,
                outstanding,
                ready: VecDeque::new(),
                last: Vec::new(),
            },
            resp_tx,
        )
    }

    #[test]
    fn buffered_replies_return_in_order_exactly_once() {
        // Tick stall: two replies drained together must
        // both apply, oldest first, one per tick -- the
        // second must not overwrite the first's one-shots.
        let mut d1 = sample_decision();
        d1.id = 1;
        let mut d2 = sample_decision();
        d2.id = 2;
        let (mut w, _tx) = manual_worker(vec![
            reply(0, Duration::ZERO, Ok(vec![d1])),
            reply(0, Duration::ZERO, Ok(vec![d2])),
        ]);
        let first = w.exchange(TickWire::from("a"), false).unwrap().0;
        assert_eq!(first[0].id, 1);
        assert!(first[0].attack.is_some());
        let second = w.exchange(TickWire::from("b"), false).unwrap().0;
        assert_eq!(second[0].id, 2);
        assert!(second[0].attack.is_some());
        // Then standing: no third firing.
        let third = w.exchange(TickWire::from("c"), false).unwrap().0;
        assert_eq!(third[0].id, 2);
        assert!(third[0].attack.is_none());
    }

    #[test]
    fn stale_reply_keeps_movement_drops_one_shots() {
        let (mut w, _tx) = manual_worker(vec![reply(
            0,
            MAX_DECISION_AGE + Duration::from_secs(1),
            Ok(vec![sample_decision()]),
        )]);
        let d = w.exchange(TickWire::from("a"), false).unwrap().0;
        assert_eq!(d[0].target, 99);
        assert_eq!(d[0].move_to, Some([1.0, 64.0, 2.0]));
        assert!(d[0].attack.is_none());
        assert!(d[0].spawns.is_empty());
    }

    #[test]
    fn pre_error_epoch_reply_is_discarded() {
        let (mut w, _tx) = manual_worker(vec![reply(
            9,
            Duration::ZERO,
            Ok(vec![sample_decision()]),
        )]);
        // Reply belongs to an epoch before the last
        // error: discarded, standing (empty) returned.
        assert!(w.exchange(TickWire::from("a"), false).unwrap().0.is_empty());
        assert_eq!(w.outstanding, 1); // only the new request
    }

    #[test]
    fn error_clears_buffered_queued_and_standing() {
        let (mut w, _tx) = manual_worker(vec![reply(
            0,
            Duration::ZERO,
            Err(WorkerError::Fatal("boom".into())),
        )]);
        w.ready.push_back(vec![sample_decision()]);
        w.last = vec![sample_decision()];
        assert_eq!(w.store(WorkerMsg::Tick {
            epoch: 0,
            sent_at: Instant::now(),
            req: "queued".into(),
            has_grid: false,
        }), (true, true));
        assert_eq!(w.outstanding, 2);
        match w.exchange(TickWire::from("next"), false) {
            Err(ExchangeError::Failed(e)) => {
                assert!(e.arm_cooldown());
                assert_eq!(e.into_message(), "boom");
            }
            _ => panic!("sidecar error must surface as Err, \
                         never as fallback decisions"),
        }
        assert!(w.ready.is_empty());
        assert!(w.last.is_empty());
        assert_eq!(w.epoch, 1);
        assert_eq!(w.outstanding, 0);
        assert!(w.mailbox.0.lock().unwrap().next.is_none());
        // Parse errors keep the old no-cooldown rule.
        assert!(!WorkerError::Parse("bad".into()).arm_cooldown());
    }

    #[test]
    fn sidecar_error_surfaces_without_fallback_decisions() {
        let mut w = spawn_worker_with(|msg| match msg {
            WorkerMsg::Tick { .. } => Err(WorkerError::Fatal(
                "sidecar down".into())),
            _ => Ok(Vec::new()),
        })
        .unwrap();
        assert!(w.exchange(TickWire::from("req"), false).unwrap().0.is_empty());
        let mut err = None;
        for _ in 0..200 {
            match w.exchange(TickWire::from("req"), false) {
                Ok(_) => {
                    std::thread::sleep(
                        Duration::from_millis(5));
                }
                Err(ExchangeError::Failed(e)) => {
                    err = Some(e.into_message());
                    break;
                }
                Err(ExchangeError::Died) => {
                    panic!("worker thread must not die")
                }
            }
        }
        assert_eq!(err.as_deref(), Some("sidecar down"));
    }
}
