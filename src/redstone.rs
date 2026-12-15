//! Redstone graph engine for velors 0.7.0 (Bedrock 1.21.50).
//! Replaces the 0.6.5 `redstone_trigger` box scan (lever-on/button
//! only, wire state never written, lever-off dead) with a real power
//! model: strong/weak power, wire decay + `redstone_signal` state,
//! torch inversion + burnout, repeater delay + locking, comparator
//! compare/subtract + container readings, piston push/pull with
//! slime/honey adhesion, observer pulses, pressure plates, lamp /
//! door / trapdoor / gate / powered-rail / hopper-lock outputs,
//! dispenser/dropper/crafter/note rising edges, daylight detector,
//! target/tripwire/detector-rail external sources.
//!
//! Pure logic over [`crate::block_tick::BlockWorld`], std-only.
//! Coordinator wiring: forward every `Effect::RedstoneNotify` (and
//! every direct block change) to [`RedstoneEngine::on_block_changed`],
//! call [`RedstoneEngine::tick`] each server tick, report plate
//! occupancy via [`RedstoneEngine::plate_update`], lever/button/
//! target/tripwire/detector changes via
//! [`RedstoneEngine::set_source`] (or just flip the block state and
//! notify — lever/button/plate/daylight state is read back), and
//! execute returned [`Effect`]s (Dispense / PrimeTnt / NotePlay).
//!
//! Attribution: graph shape (signal relaxation over a collected
//! network, scheduled device outputs, torch toggle history) adapted
//! from Horizon (horizon-rust/horizon, LGPL-3.0-or-later)
//! `crates/horizon-world/src/level/{redstone,signals,signal_access,
//! pistons,piston_push}.rs`. No code copied verbatim. Bedrock rules
//! throughout: **no quasi-connectivity** (Java-only), Bedrock state
//! names (`redstone_signal`, `rail_data_bit`, `toggle_bit`,
//! `output_subtract_bit`, `repeater_delay`, `powered_bit`), piston
//! head = `piston_arm_collision`. Pumpkin (GPL-3.0) behaviour
//! reference only.
//!
//! 072 lever round (2026-12-15, EXBY: lever moves/displaces when
//! toggled): placement never set `lever_direction`, so every lever
//! kept the registry default `down_east_west` (floor, east-west
//! axis) whatever face was clicked — the client predicted a wall/
//! ceiling lever, then the server UpdateBlock snapped it to the
//! floor orientation. [`lever_direction_for_placement`] /
//! [`lever_attached_offset`] / [`lever_toggled`] are the canonical
//! state logic; strong power now goes only to the attached block
//! (was: every adjacent solid). Server/packet hooks (placement
//! states + priority UpdateBlock on toggle): PARALLEL_NOTES
//! 072-tnt.
//!
//! Facing conventions (verify on EXBY's phone, flagged in report):
//! `facing_direction` int 0=down 1=up 2=north 3=south 4=west 5=east;
//! repeater/comparator `minecraft:cardinal_direction` = output side;
//! observer `minecraft:facing_direction` = observed side (output is
//! the back); torch side-facing = lean direction, attached block is
//! opposite; hopper `toggle_bit`=1 means powered/locked.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::block_tick::{
    add, is_rail, BlockView, BlockWorld, Effect, Pos, TickCtx,
    DIRS4, DIRS6,
};

pub fn dir_from_facing_int(v: i64) -> Pos {
    match v {
        0 => (0, -1, 0),
        1 => (0, 1, 0),
        2 => (0, 0, -1),
        3 => (0, 0, 1),
        4 => (-1, 0, 0),
        _ => (1, 0, 0),
    }
}
pub fn facing_int_from_dir(d: Pos) -> i64 {
    match d {
        (0, -1, 0) => 0,
        (0, 1, 0) => 1,
        (0, 0, -1) => 2,
        (0, 0, 1) => 3,
        (-1, 0, 0) => 4,
        _ => 5,
    }
}
pub fn dir_from_cardinal(s: Option<&str>) -> Pos {
    match s {
        Some("north") => (0, 0, -1),
        Some("south") => (0, 0, 1),
        Some("west") => (-1, 0, 0),
        Some("down") => (0, -1, 0),
        Some("up") => (0, 1, 0),
        _ => (1, 0, 0),
    }
}
pub fn opposite(d: Pos) -> Pos { (-d.0, -d.1, -d.2) }
fn left(d: Pos) -> Pos { (d.2, 0, -d.0) }
fn right(d: Pos) -> Pos { (-d.2, 0, d.0) }

pub fn is_wire(short: &str) -> bool { short == "redstone_wire" }
pub fn is_torch(short: &str) -> bool {
    matches!(short, "redstone_torch" | "unlit_redstone_torch")
}
pub fn is_repeater(short: &str) -> bool {
    matches!(short, "repeater" | "powered_repeater"
        | "unpowered_repeater")
}
pub fn is_comparator(short: &str) -> bool {
    matches!(short, "comparator" | "powered_comparator"
        | "unpowered_comparator")
}
pub fn is_piston(short: &str) -> bool {
    matches!(short, "piston" | "sticky_piston")
}
pub fn is_copper_bulb(short: &str) -> bool {
    short.ends_with("copper_bulb")
}
/// Blocks that emit power on their own (state/external driven).
pub fn is_source(short: &str) -> bool {
    matches!(short, "lever" | "redstone_block" | "daylight_detector"
        | "daylight_detector_inverted" | "target" | "tripwire_hook"
        | "sculk_sensor" | "calibrated_sculk_sensor" | "observer"
        | "detector_rail" | "lightning_rod" | "trapped_chest")
        || short.ends_with("_button")
        || short.ends_with("_pressure_plate")
        || is_torch(short) || is_repeater(short) || is_comparator(short)
}
/// Blocks that react to power.
pub fn is_device(short: &str) -> bool {
    matches!(short, "redstone_lamp" | "lit_redstone_lamp" | "hopper"
        | "dispenser" | "dropper" | "tnt" | "noteblock" | "crafter"
        | "bell" | "golden_rail" | "activator_rail")
        || is_piston(short) || is_copper_bulb(short)
        || short.ends_with("_door") || short.ends_with("_trapdoor")
        || short == "trapdoor" || short.ends_with("_fence_gate")
        || short == "fence_gate"
}
fn is_relevant(short: &str) -> bool {
    is_wire(short) || is_source(short) || is_device(short)
}

/// Output direction of a repeater/comparator (cardinal = output).
pub fn diode_output_dir(view: &BlockView) -> Pos {
    dir_from_cardinal(view.string("minecraft:cardinal_direction"))
}
/// Block a torch is attached to (its input cell).
pub fn torch_attached(pos: Pos, view: &BlockView) -> Pos {
    match view.string("torch_facing_direction") {
        Some("east") => add(pos, (-1, 0, 0)),
        Some("west") => add(pos, (1, 0, 0)),
        Some("north") => add(pos, (0, 0, 1)),
        Some("south") => add(pos, (0, 0, -1)),
        _ => add(pos, (0, -1, 0)), // top / unknown: standing
    }
}

/// Canonical Bedrock `lever_direction` for a placement click.
/// `face` is the clicked block face (0 down, 1 up, 2 north,
/// 3 south, 4 west, 5 east — the face the lever sits on, pointing
/// away from its support); `player_facing` is the placer's
/// horizontal facing face id (2..=5), which picks the handle axis
/// for floor/ceiling levers. Vanilla: wall lever direction = the
/// face it points out of; floor = down_<axis>, ceiling =
/// up_<axis>, axis east_west when the placer faces east/west.
pub fn lever_direction_for_placement(face: i64,
                                     player_facing: i64)
    -> &'static str
{
    let east_west = matches!(player_facing, 4 | 5);
    match face {
        0 => if east_west { "up_east_west" } else { "up_north_south" },
        1 => if east_west { "down_east_west" }
             else { "down_north_south" },
        2 => "north",
        3 => "south",
        4 => "west",
        _ => "east",
    }
}

/// Offset from the lever cell to the block it is attached to
/// (its support + the only block it strongly powers).
pub fn lever_attached_offset(direction: Option<&str>) -> Pos {
    match direction {
        Some("north") => (0, 0, 1),
        Some("south") => (0, 0, -1),
        Some("west") => (1, 0, 0),
        Some("east") => (-1, 0, 0),
        Some("up_east_west") | Some("up_north_south") => (0, 1, 0),
        // down_* and unknown/default: floor lever.
        _ => (0, -1, 0),
    }
}
pub fn lever_attached(pos: Pos, view: &BlockView) -> Pos {
    add(pos, lever_attached_offset(view.string("lever_direction")))
}
/// Toggle a lever: flip ONLY `open_bit`, preserve
/// `lever_direction` (and every other state) exactly — rebuilding
/// the view from defaults is what displaced the lever.
pub fn lever_toggled(view: &BlockView) -> BlockView {
    let mut out = view.clone();
    let on = out.boolean("open_bit", false);
    out.set_int("open_bit", (!on) as i64);
    out
}
/// Offset from a button cell to its attached block
/// (`facing_direction` = face the button points out of).
pub fn button_attached_offset(view: &BlockView) -> Pos {
    opposite(dir_from_facing_int(view.int("facing_direction", 1)))
}
/// Daylight detector signal (smooth triangle, noon peak).
pub fn daylight_signal(time_of_day: i64, inverted: bool) -> i32 {
    let t = time_of_day.rem_euclid(24000) as f64;
    let day = (1.0 - ((t - 6000.0).abs() / 6000.0)).clamp(0.0, 1.0);
    let s = (day * 15.0).round() as i32;
    if inverted { 15 - s } else { s }
}
/// Note-block instrument by block below (Bedrock set).
pub fn note_instrument(below_short: &str) -> &'static str {
    match below_short {
        "sand" | "red_sand" | "gravel" | "concrete_powder" => "snare",
        s if s.ends_with("_concrete_powder") => "snare",
        "glass" | "sea_lantern" | "beacon" => "hat",
        s if s.ends_with("_stained_glass") => "hat",
        "stone" | "cobblestone" | "obsidian" | "netherrack"
        | "bedrock" | "sandstone" | "quartz_block" => "bass_drum",
        s if s.ends_with("_stone") || s.contains("deepslate")
            || s.contains("blackstone") || s.ends_with("_bricks") => {
            "bass_drum"
        }
        "gold_block" => "bell",
        "clay" => "flute",
        "packed_ice" => "chime",
        "bone_block" => "xylophone",
        "iron_block" => "iron_xylophone",
        "soul_sand" => "cow_bell",
        "pumpkin" | "carved_pumpkin" => "didgeridoo",
        "emerald_block" => "bit",
        "hay_block" => "banjo",
        "glowstone" => "pling",
        s if s.ends_with("_log") || s.ends_with("_wood")
            || s.ends_with("_planks") || s.ends_with("_stem")
            || s.ends_with("_hyphae") => "bass",
        "air" | "cave_air" => "harp",
        _ => "harp",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingKind {
    TorchToggle,
    DiodeOutput,
    ObserverOff,
    SourceOff,
}
#[derive(Clone, Copy, Debug)]
struct Pending {
    due: u64,
    dim: i32,
    pos: Pos,
    kind: PendingKind,
    value: i32,
}

pub struct RedstoneEngine {
    /// Last computed wire power per cell.
    wire_power: HashMap<(i32, Pos), i32>,
    /// Last computed input power per device/conductor cell.
    input_power: HashMap<(i32, Pos), i32>,
    /// External source signals (button pulse, target, tripwire,
    /// detector rail, sculk, plate override).
    source_signal: HashMap<(i32, Pos), i32>,
    torch_on: HashMap<(i32, Pos), bool>,
    torch_history: HashMap<(i32, Pos), VecDeque<u64>>,
    torch_burnout_until: HashMap<(i32, Pos), u64>,
    /// Current repeater/comparator output strength.
    diode_out: HashMap<(i32, Pos), i32>,
    piston_extended: HashMap<(i32, Pos), bool>,
    observer_pulse_until: HashMap<(i32, Pos), u64>,
    observer_known: HashSet<(i32, Pos)>,
    plate_signal: HashMap<(i32, Pos), i32>,
    plate_until: HashMap<(i32, Pos), u64>,
    note_pitch: HashMap<(i32, Pos), i32>,
    daylight_cells: HashSet<(i32, Pos)>,
    pending: Vec<Pending>,
    last_daylight_check: u64,
}

impl Default for RedstoneEngine {
    fn default() -> Self { Self::new() }
}

impl RedstoneEngine {
    pub fn new() -> Self {
        RedstoneEngine {
            wire_power: HashMap::new(),
            input_power: HashMap::new(),
            source_signal: HashMap::new(),
            torch_on: HashMap::new(),
            torch_history: HashMap::new(),
            torch_burnout_until: HashMap::new(),
            diode_out: HashMap::new(),
            piston_extended: HashMap::new(),
            observer_pulse_until: HashMap::new(),
            observer_known: HashSet::new(),
            plate_signal: HashMap::new(),
            plate_until: HashMap::new(),
            note_pitch: HashMap::new(),
            daylight_cells: HashSet::new(),
            pending: Vec::new(),
            last_daylight_check: 0,
        }
    }

    pub fn wire_power(&self, dim: i32, pos: Pos) -> i32 {
        self.wire_power.get(&(dim, pos)).copied().unwrap_or(0)
    }
    pub fn input_power(&self, dim: i32, pos: Pos) -> i32 {
        self.input_power.get(&(dim, pos)).copied().unwrap_or(0)
    }
    pub fn is_piston_extended(&self, dim: i32, pos: Pos) -> bool {
        self.piston_extended.get(&(dim, pos)).copied().unwrap_or(false)
    }

    /// External source change: button press (with pulse length),
    /// target hit, tripwire, detector rail, sculk sensor, lever
    /// override. `pulse_ticks > 0` auto-resets to 0.
    pub fn set_source(&mut self, world: &mut dyn BlockWorld, dim: i32,
                      pos: Pos, signal: i32, pulse_ticks: u64, now: u64,
                      effects: &mut Vec<Effect>) {
        self.source_signal.insert((dim, pos), signal.clamp(0, 15));
        if pulse_ticks > 0 && signal > 0 {
            self.pending.push(Pending {
                due: now + pulse_ticks, dim, pos,
                kind: PendingKind::SourceOff, value: 0,
            });
        }
        self.recompute(world, dim, pos, now, effects);
    }

    /// Pressure-plate occupancy report from the entity tick.
    /// `entities` = all entities on the plate, `living` = mobs/
    /// players only (stone plates ignore items/arrows; wooden
    /// plates count everything; weighted scale by count).
    pub fn plate_update(&mut self, world: &mut dyn BlockWorld,
                        dim: i32, pos: Pos, entities: i32, living: i32,
                        now: u64, effects: &mut Vec<Effect>) {
        let view = world.block(dim, pos);
        let s = view.short();
        let signal = if s.contains("weighted") {
            let max = if s.contains("light") { 15 } else { 150 };
            if entities <= 0 { 0 } else {
                ((entities as f64 / max as f64) * 15.0)
                    .ceil().clamp(1.0, 15.0) as i32
            }
        } else if s == "stone_pressure_plate"
            || s == "polished_blackstone_pressure_plate" {
            if living > 0 { 15 } else { 0 }
        } else if entities > 0 { 15 } else { 0 };
        let prev = self.plate_signal.get(&(dim, pos)).copied().unwrap_or(0);
        if signal > 0 {
            self.plate_signal.insert((dim, pos), signal);
            self.plate_until.insert((dim, pos), now + 20);
            if signal != prev {
                self.write_signal_state(world, dim, pos, &view, signal);
                self.recompute(world, dim, pos, now, effects);
            }
        } else if prev > 0
            && now >= self.plate_until.get(&(dim, pos)).copied().unwrap_or(0) {
            self.plate_signal.insert((dim, pos), 0);
            self.write_signal_state(world, dim, pos, &view, 0);
            self.recompute(world, dim, pos, now, effects);
        }
    }

    fn write_signal_state(&self, world: &mut dyn BlockWorld, dim: i32,
                          pos: Pos, view: &BlockView, signal: i32) {
        if view.int("redstone_signal", -1) != signal as i64 {
            world.set_block(dim, pos,
                &view.clone().with_int("redstone_signal", signal as i64));
        }
    }

    /// Note-block right-click: cycle pitch, play. Returns effect.
    pub fn note_click(&mut self, world: &dyn BlockWorld, dim: i32,
                      pos: Pos) -> Effect {
        let pitch = (self.note_pitch.get(&(dim, pos)).copied()
            .unwrap_or(0) + 1) % 25;
        self.note_pitch.insert((dim, pos), pitch);
        let below = world.block(dim, add(pos, (0, -1, 0)));
        Effect::NotePlay {
            dim, pos, pitch,
            instrument: note_instrument(below.short()),
        }
    }
    pub fn note_pitch(&self, dim: i32, pos: Pos) -> i32 {
        self.note_pitch.get(&(dim, pos)).copied().unwrap_or(0)
    }

    /// A block changed at `pos` (place/break/state). Observer check
    /// + network recompute around it.
    pub fn on_block_changed(&mut self, world: &mut dyn BlockWorld,
                            dim: i32, pos: Pos, now: u64,
                            effects: &mut Vec<Effect>) {
        // An observer that newly appears at `pos` (placed, or moved
        // here by a piston) pulses once, vanilla-style. The known
        // set stops its own powered_bit writes / later notifies
        // from retriggering it; removing it forgets the cell.
        // Integrator: do not call this for chunk-load bulk state.
        let placed = world.block(dim, pos);
        if placed.short() == "observer" {
            if self.observer_known.insert((dim, pos))
                && now >= self.observer_pulse_until
                    .get(&(dim, pos)).copied().unwrap_or(0) {
                self.observer_pulse_until.insert((dim, pos), now + 2);
                if !placed.boolean("powered_bit", false) {
                    world.set_block(dim, pos,
                        &placed.clone().with_int("powered_bit", 1));
                }
                self.pending.push(Pending {
                    due: now + 2, dim, pos,
                    kind: PendingKind::ObserverOff, value: 0,
                });
            }
        } else {
            self.observer_known.remove(&(dim, pos));
        }
        // Observers watching this cell pulse for 2 ticks.
        for d in DIRS6 {
            let op = add(pos, d);
            let ov = world.block(dim, op);
            if ov.short() == "observer" {
                let facing = dir_from_cardinal(
                    ov.string("minecraft:facing_direction"));
                if add(op, facing) == pos
                    && now >= self.observer_pulse_until
                        .get(&(dim, op)).copied().unwrap_or(0) {
                    self.observer_pulse_until
                        .insert((dim, op), now + 2);
                    if !ov.boolean("powered_bit", false) {
                        world.set_block(dim, op,
                            &ov.clone().with_int("powered_bit", 1));
                    }
                    self.pending.push(Pending {
                        due: now + 2, dim, pos: op,
                        kind: PendingKind::ObserverOff, value: 0,
                    });
                    self.recompute(world, dim, op, now, effects);
                }
            }
        }
        self.recompute(world, dim, pos, now, effects);
    }

    /// Per-tick: fire due device outputs, plate expiry, daylight.
    pub fn tick(&mut self, world: &mut dyn BlockWorld, now: u64,
                ctx: &TickCtx, effects: &mut Vec<Effect>) {
        let mut due: Vec<Pending> = Vec::new();
        self.pending.retain(|p| {
            if p.due <= now { due.push(*p); false } else { true }
        });
        for p in due {
            match p.kind {
                PendingKind::TorchToggle => {
                    let want = p.value != 0;
                    let burned = now < self.torch_burnout_until
                        .get(&(p.dim, p.pos)).copied().unwrap_or(0);
                    if !burned {
                        self.torch_on.insert((p.dim, p.pos), want);
                        let view = world.block(p.dim, p.pos);
                        if is_torch(view.short()) {
                            let name = if want {
                                "minecraft:redstone_torch"
                            } else {
                                "minecraft:unlit_redstone_torch"
                            };
                            if view.name != name {
                                world.set_block(p.dim, p.pos,
                                    &view.clone().renamed(name));
                            }
                        }
                        // Burnout: >8 toggles in 60 ticks.
                        let hist = self.torch_history
                            .entry((p.dim, p.pos)).or_default();
                        hist.push_back(now);
                        while hist.front()
                            .map(|t| now - *t > 60).unwrap_or(false) {
                            hist.pop_front();
                        }
                        if hist.len() > 8 {
                            self.torch_burnout_until
                                .insert((p.dim, p.pos), now + 160);
                            self.torch_on.insert((p.dim, p.pos), false);
                            let view = world.block(p.dim, p.pos);
                            if is_torch(view.short())
                                && view.short() != "unlit_redstone_torch" {
                                world.set_block(p.dim, p.pos, &view
                                    .clone().renamed(
                                        "minecraft:unlit_redstone_torch"));
                            }
                            effects.push(Effect::Sound {
                                dim: p.dim, pos: p.pos,
                                name: "random.fizz",
                            });
                        }
                    }
                    self.recompute(world, p.dim, p.pos, now, effects);
                }
                PendingKind::DiodeOutput => {
                    self.diode_out.insert((p.dim, p.pos), p.value);
                    let view = world.block(p.dim, p.pos);
                    // Powered/unpowered block swap for visuals.
                    let want = if is_repeater(view.short()) {
                        if p.value > 0 { "minecraft:powered_repeater" }
                        else { "minecraft:unpowered_repeater" }
                    } else if is_comparator(view.short()) {
                        if p.value > 0 { "minecraft:powered_comparator" }
                        else { "minecraft:unpowered_comparator" }
                    } else { "" };
                    if !want.is_empty() && view.name != want {
                        world.set_block(p.dim, p.pos,
                            &view.clone().renamed(want));
                    }
                    self.recompute(world, p.dim, p.pos, now, effects);
                }
                PendingKind::ObserverOff => {
                    let view = world.block(p.dim, p.pos);
                    if view.short() == "observer"
                        && view.boolean("powered_bit", false) {
                        world.set_block(p.dim, p.pos,
                            &view.clone().with_int("powered_bit", 0));
                    }
                    self.recompute(world, p.dim, p.pos, now, effects);
                }
                PendingKind::SourceOff => {
                    self.source_signal.insert((p.dim, p.pos), 0);
                    let view = world.block(p.dim, p.pos);
                    if view.short().ends_with("_button")
                        && view.boolean("button_pressed_bit", false) {
                        world.set_block(p.dim, p.pos, &view.clone()
                            .with_int("button_pressed_bit", 0));
                    }
                    self.recompute(world, p.dim, p.pos, now, effects);
                }
            }
        }
        // Plate hold expiry.
        let expired: Vec<(i32, Pos)> = self.plate_until.iter()
            .filter(|(k, until)| now >= **until
                && self.plate_signal.get(k).copied().unwrap_or(0) > 0)
            .map(|(k, _)| *k).collect();
        for (dim, pos) in expired {
            // Coordinator re-reports occupancy each tick while
            // occupied (refreshing plate_until); expiry = empty.
            self.plate_signal.insert((dim, pos), 0);
            let view = world.block(dim, pos);
            self.write_signal_state(world, dim, pos, &view, 0);
            self.recompute(world, dim, pos, now, effects);
        }
        // Daylight detectors refresh every 20 ticks.
        if now - self.last_daylight_check >= 20
            && !self.daylight_cells.is_empty() {
            self.last_daylight_check = now;
            let cells: Vec<(i32, Pos)> =
                self.daylight_cells.iter().copied().collect();
            for (dim, pos) in cells {
                let view = world.block(dim, pos);
                let inverted = view.short()
                    == "daylight_detector_inverted";
                if !matches!(view.short(), "daylight_detector"
                    | "daylight_detector_inverted") {
                    self.daylight_cells.remove(&(dim, pos));
                    continue;
                }
                let signal = daylight_signal(ctx.time_of_day, inverted);
                if view.int("redstone_signal", -1) != signal as i64 {
                    self.write_signal_state(world, dim, pos, &view,
                                            signal);
                    self.recompute(world, dim, pos, now, effects);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Network recompute: collect, relax wire/strong power, apply devices
// ---------------------------------------------------------------------------

impl RedstoneEngine {
    /// Recompute the redstone network around `seed`. Public for the
    /// coordinator (e.g. after bulk edits); normally driven by
    /// `on_block_changed` / `tick` / `set_source`.
    pub fn recompute(&mut self, world: &mut dyn BlockWorld, dim: i32,
                     seed: Pos, now: u64, effects: &mut Vec<Effect>) {
        self.recompute_depth(world, dim, seed, now, effects, 0);
    }

    fn recompute_depth(&mut self, world: &mut dyn BlockWorld, dim: i32,
                       seed: Pos, now: u64, effects: &mut Vec<Effect>,
                       depth: u32) {
        if depth > 4 { return; }
        // --- collect network ---
        let mut nodes: HashSet<Pos> = HashSet::new();
        let mut views: HashMap<Pos, BlockView> = HashMap::new();
        let mut queue: VecDeque<Pos> = VecDeque::new();
        let push = |p: Pos, nodes: &mut HashSet<Pos>,
                        queue: &mut VecDeque<Pos>| {
            if nodes.insert(p) { queue.push_back(p); }
        };
        push(seed, &mut nodes, &mut queue);
        for d in DIRS6 { push(add(seed, d), &mut nodes, &mut queue); }
        while let Some(p) = queue.pop_front() {
            if nodes.len() > 8192 { break; }
            let view = world.block(dim, p);
            let short = view.short().to_string();
            views.insert(p, view);
            let relevant = is_relevant(&short);
            let solid = world.is_solid(dim, p) && !relevant;
            if !relevant && !solid { continue; }
            // Relevant nodes expand to relevant + solid conductors;
            // solid conductors expand only back to relevant nodes
            // (otherwise the BFS floods all terrain).
            let mut neigh: Vec<Pos> = DIRS6.iter()
                .map(|d| add(p, *d)).collect();
            if is_wire(&short) {
                for d in DIRS4 {
                    neigh.push(add(p, (d.0, 1, d.2)));
                    neigh.push(add(p, (d.0, -1, d.2)));
                }
            }
            for n in neigh {
                if (n.0 - seed.0).abs() > 96
                    || (n.1 - seed.1).abs() > 32
                    || (n.2 - seed.2).abs() > 96 {
                    continue;
                }
                if nodes.contains(&n) { continue; }
                let nv = world.block(dim, n);
                let ns = nv.short();
                if is_relevant(ns)
                    || (relevant && world.is_solid(dim, n)) {
                    push(n, &mut nodes, &mut queue);
                }
            }
        }
        for p in &nodes {
            views.entry(*p).or_insert_with(|| world.block(dim, *p));
            if matches!(views[p].short(), "daylight_detector"
                | "daylight_detector_inverted") {
                self.daylight_cells.insert((dim, *p));
            }
        }

        // --- relax wire power + strong power ---
        let mut wire: HashMap<Pos, i32> = HashMap::new();
        let mut strong: HashMap<Pos, i32> = HashMap::new();
        for _ in 0..128 {
            let mut changed = false;
            for p in &nodes {
                let view = &views[p];
                let short = view.short();
                if is_wire(short) {
                    let mut best = 0;
                    for n in self.neighbors_of(*p, true) {
                        if let Some(nv) = views.get(&n) {
                            best = best.max(self.power_into(
                                world, dim, *p, true, n, nv,
                                &wire, &strong, now));
                        }
                    }
                    let best = best.clamp(0, 15);
                    let prev = wire.get(p).copied().unwrap_or(0);
                    if !wire.contains_key(p) || prev != best {
                        wire.insert(*p, best);
                        if prev != best { changed = true; }
                    }
                } else if world.is_solid(dim, *p)
                    && !is_relevant(short) {
                    let mut best = 0;
                    for d in DIRS6 {
                        let n = add(*p, d);
                        if let Some(nv) = views.get(&n) {
                            best = best.max(self.strong_into(
                                dim, *p, n, nv, now));
                        }
                    }
                    let prev = strong.get(p).copied().unwrap_or(0);
                    if !strong.contains_key(p) || prev != best {
                        strong.insert(*p, best);
                        if prev != best { changed = true; }
                    }
                }
            }
            if !changed { break; }
        }

        // --- apply wire state ---
        for (p, power) in &wire {
            self.wire_power.insert((dim, *p), *power);
            let view = world.block(dim, *p);
            if is_wire(view.short()) {
                self.write_signal_state(world, dim, *p, &view, *power);
            }
        }

        // Powered/activator rails: a rail receiving power directly
        // powers same-type rails up to 8 cells away along the line
        // (including one-block slopes), vanilla propagation.
        let mut rail_powered: HashSet<Pos> = HashSet::new();
        {
            let mut queue: VecDeque<(Pos, i32)> = VecDeque::new();
            for p in &nodes {
                let short = views[p].short();
                if matches!(short, "golden_rail" | "activator_rail")
                    && self.cell_input(world, dim, *p, &views,
                                       &wire, &strong, now) > 0 {
                    rail_powered.insert(*p);
                    queue.push_back((*p, 0));
                }
            }
            while let Some((p, dist)) = queue.pop_front() {
                if dist >= 8 { continue; }
                let short = views[&p].short().to_string();
                for d in DIRS4 {
                    for dy in [-1, 0, 1] {
                        let n = add(p, (d.0, dy, d.2));
                        if rail_powered.contains(&n) { continue; }
                        if views.get(&n)
                            .map(|v| v.short() == short)
                            .unwrap_or(false) {
                            rail_powered.insert(n);
                            queue.push_back((n, dist + 1));
                        }
                    }
                }
            }
        }

        // --- devices, diodes, torches ---
        let mut piston_actions: Vec<(Pos, bool)> = Vec::new();
        for p in &nodes {
            let view = views[p].clone();
            let short = view.short().to_string();
            if is_wire(&short) { continue; }
            let input = self.cell_input(world, dim, *p, &views,
                                        &wire, &strong, now);
            let prev = self.input_power.get(&(dim, *p)).copied()
                .unwrap_or(0);
            if is_device(&short) || is_torch(&short)
                || is_repeater(&short) || is_comparator(&short) {
                self.input_power.insert((dim, *p), input);
            }
            let rising = prev == 0 && input > 0;
            match short.as_str() {
                "redstone_lamp" if input > 0 => {
                    world.set_block(dim, *p, &view.clone()
                        .renamed("minecraft:lit_redstone_lamp"));
                }
                "lit_redstone_lamp" if input == 0 => {
                    world.set_block(dim, *p, &view.clone()
                        .renamed("minecraft:redstone_lamp"));
                }
                "hopper" => {
                    let locked = input > 0;
                    if view.boolean("toggle_bit", false) != locked {
                        world.set_block(dim, *p, &view.clone()
                            .with_int("toggle_bit", locked as i64));
                    }
                }
                "golden_rail" | "activator_rail" => {
                    let powered = rail_powered.contains(p);
                    if view.boolean("rail_data_bit", false) != powered {
                        world.set_block(dim, *p, &view.clone()
                            .with_int("rail_data_bit", powered as i64));
                    }
                }
                _ if is_copper_bulb(&short) => {
                    // Toggle `lit` on the rising power edge only;
                    // `powered_bit` tracks current input so a
                    // recompute/reload while powered does not
                    // re-toggle. Comparator reads lit as 15.
                    let powered = input > 0;
                    let was_powered =
                        view.boolean("powered_bit", false);
                    let mut lit = view.boolean("lit", false);
                    if powered && !was_powered {
                        lit = !lit;
                    }
                    if was_powered != powered
                        || view.boolean("lit", false) != lit {
                        world.set_block(dim, *p, &view.clone()
                            .with_int("powered_bit", powered as i64)
                            .with_int("lit", lit as i64));
                    }
                }
                "dispenser" | "dropper" | "crafter" => {
                    if view.boolean("triggered_bit", false)
                        != (input > 0) {
                        world.set_block(dim, *p, &view.clone()
                            .with_int("triggered_bit",
                                      (input > 0) as i64));
                    }
                    if rising {
                        effects.push(Effect::Dispense { dim, pos: *p });
                    }
                }
                "tnt" if rising => {
                    effects.push(Effect::PrimeTnt { dim, pos: *p });
                }
                "noteblock" if rising => {
                    let below = world.block(dim, add(*p, (0, -1, 0)));
                    effects.push(Effect::NotePlay {
                        dim, pos: *p,
                        pitch: self.note_pitch(dim, *p),
                        instrument: note_instrument(below.short()),
                    });
                }
                "bell" if rising => {
                    effects.push(Effect::Sound {
                        dim, pos: *p, name: "block.bell.hit",
                    });
                }
                _ if is_piston(&short) => {
                    let extended = self.is_piston_extended(dim, *p);
                    if (input > 0) != extended {
                        piston_actions.push((*p, input > 0));
                    }
                }
                _ if short.ends_with("_door")
                    || short.ends_with("_trapdoor")
                    || short == "trapdoor"
                    || short.ends_with("_fence_gate")
                    || short == "fence_gate" => {
                    // Vanilla: redstone drives doors/trapdoors/gates
                    // only on a power EDGE. Forcing open=input>0 on
                    // every notify undid hand toggles (EXBY phone:
                    // trapdoor opens, never closes / vice versa).
                    // Iron variants cannot be hand-toggled, so they
                    // stay level-driven.
                    let edge = (prev > 0) != (input > 0);
                    let open = input > 0;
                    if (edge || short.starts_with("iron_"))
                        && view.boolean("open_bit", false) != open {
                        world.set_block(dim, *p, &view.clone()
                            .with_int("open_bit", open as i64));
                        if short.ends_with("_door") {
                            // Sync the other half.
                            let other = if view
                                .boolean("upper_block_bit", false) {
                                add(*p, (0, -1, 0))
                            } else {
                                add(*p, (0, 1, 0))
                            };
                            let ov = world.block(dim, other);
                            if ov.short() == short {
                                world.set_block(dim, other, &ov
                                    .with_int("open_bit", open as i64));
                            }
                        }
                    }
                }
                _ if is_torch(&short) => {
                    let attached = torch_attached(*p, &view);
                    let attached_power = self.cell_input(
                        world, dim, attached, &views, &wire, &strong,
                        now);
                    let want_on = attached_power == 0;
                    let on = self.torch_on.get(&(dim, *p)).copied()
                        .unwrap_or(short == "redstone_torch");
                    self.torch_on.entry((dim, *p)).or_insert(on);
                    if want_on != on && !self.pending.iter().any(|pd| {
                        pd.kind == PendingKind::TorchToggle
                            && pd.dim == dim && pd.pos == *p
                    }) {
                        self.pending.push(Pending {
                            due: now + 2, dim, pos: *p,
                            kind: PendingKind::TorchToggle,
                            value: want_on as i32,
                        });
                    }
                }
                _ if is_repeater(&short) || is_comparator(&short) => {
                    self.diode_update(world, dim, *p, &view, &views,
                                      &wire, &strong, now);
                }
                _ => {}
            }
        }

        // Pistons last (they mutate the world), then re-evaluate.
        for (p, extend) in piston_actions {
            let view = world.block(dim, p);
            if is_piston(view.short())
                && self.piston_set(world, dim, p, &view, extend,
                                   effects) {
                self.recompute_depth(world, dim, p, now, effects,
                                     depth + 1);
            }
        }
    }

    fn neighbors_of(&self, p: Pos, wire_diagonals: bool) -> Vec<Pos> {
        let mut out: Vec<Pos> = DIRS6.iter().map(|d| add(p, *d)).collect();
        if wire_diagonals {
            for d in DIRS4 {
                out.push(add(p, (d.0, 1, d.2)));
                out.push(add(p, (d.0, -1, d.2)));
            }
        }
        out
    }

    /// Signal a source block emits (before direction rules).
    fn source_out(&self, dim: i32, pos: Pos, view: &BlockView,
                  now: u64) -> Option<i32> {
        if let Some(s) = self.source_signal.get(&(dim, pos)) {
            if *s > 0 || matches!(view.short(), "target"
                | "tripwire_hook" | "detector_rail" | "sculk_sensor"
                | "calibrated_sculk_sensor" | "lightning_rod"
                | "trapped_chest") {
                return Some(*s);
            }
        }
        Some(match view.short() {
            "lever" => if view.boolean("open_bit", false) { 15 } else { 0 },
            s if s.ends_with("_button") => {
                if view.boolean("button_pressed_bit", false) { 15 }
                else { 0 }
            }
            s if s.ends_with("_pressure_plate") => self.plate_signal
                .get(&(dim, pos)).copied()
                .unwrap_or_else(|| view.int("redstone_signal", 0) as i32),
            "redstone_block" => 15,
            "trapped_chest" => self.source_signal
                .get(&(dim, pos)).copied().unwrap_or(0),
            "daylight_detector" | "daylight_detector_inverted" => {
                view.int("redstone_signal", 0) as i32
            }
            "observer" => {
                if now < self.observer_pulse_until
                    .get(&(dim, pos)).copied().unwrap_or(0) { 15 }
                else { 0 }
            }
            s if is_torch(s) => {
                let on = self.torch_on.get(&(dim, pos)).copied()
                    .unwrap_or(s == "redstone_torch");
                if on { 15 } else { 0 }
            }
            s if is_repeater(s) || is_comparator(s) => self.diode_out
                .get(&(dim, pos)).copied().unwrap_or(0),
            _ => return None,
        })
    }

    /// Power flowing from neighbour `from` into cell `target`.
    #[allow(clippy::too_many_arguments)]
    fn power_into(&self, world: &dyn BlockWorld, dim: i32,
                  target: Pos, target_is_wire: bool, from: Pos,
                  from_view: &BlockView, wire: &HashMap<Pos, i32>,
                  strong: &HashMap<Pos, i32>, now: u64) -> i32 {
        let fs = from_view.short();
        if is_wire(fs) {
            let p = wire.get(&from).copied().unwrap_or(0);
            if target_is_wire {
                // Slope rules: wire climbs one block if the cell
                // above the lower wire is not solid.
                if from.1 != target.1 {
                    let lower = if from.1 < target.1 { from } else { target };
                    if world.is_solid(dim, add(lower, (0, 1, 0)))
                        && add(lower, (0, 1, 0)) != target
                        && add(lower, (0, 1, 0)) != from {
                        // Cut-off slope: still allow if the solid
                        // is not between them horizontally... keep
                        // simple: blocked.
                        let above_lower = add(lower, (0, 1, 0));
                        if world.block(dim, above_lower).short()
                            != "redstone_wire" {
                            return 0;
                        }
                    }
                }
                return (p - 1).max(0);
            }
            return p;
        }
        if is_repeater(fs) || is_comparator(fs) {
            let out_dir = diode_output_dir(from_view);
            if add(from, out_dir) == target {
                return self.diode_out.get(&(dim, from)).copied()
                    .unwrap_or(0);
            }
            return 0;
        }
        if is_torch(fs) {
            if torch_attached(from, from_view) == target {
                return 0;
            }
            return self.source_out(dim, from, from_view, now)
                .unwrap_or(0);
        }
        if fs == "observer" {
            let facing = dir_from_cardinal(
                from_view.string("minecraft:facing_direction"));
            if add(from, opposite(facing)) == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        if let Some(s) = self.source_out(dim, from, from_view, now) {
            // Only adjacent (not diagonal) sources feed a cell.
            let manhattan = (from.0 - target.0).abs()
                + (from.1 - target.1).abs()
                + (from.2 - target.2).abs();
            if manhattan == 1 { return s; }
            return 0;
        }
        // Solid conductor: strongly powered blocks re-emit to
        // adjacent cells only (no diagonal leak).
        let manhattan = (from.0 - target.0).abs()
            + (from.1 - target.1).abs()
            + (from.2 - target.2).abs();
        if manhattan == 1 {
            strong.get(&from).copied().unwrap_or(0)
        } else {
            0
        }
    }

    /// Strong power into a solid cell from a neighbour.
    fn strong_into(&self, dim: i32, target: Pos, from: Pos,
                   from_view: &BlockView, now: u64) -> i32 {
        let fs = from_view.short();
        if is_repeater(fs) || is_comparator(fs) {
            if add(from, diode_output_dir(from_view)) == target {
                return self.diode_out.get(&(dim, from)).copied()
                    .unwrap_or(0);
            }
            return 0;
        }
        if is_torch(fs) {
            // Torch strongly powers the block above it.
            if add(from, (0, 1, 0)) == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        if fs == "observer" {
            let facing = dir_from_cardinal(
                from_view.string("minecraft:facing_direction"));
            if add(from, opposite(facing)) == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        // Lever/button/plate strongly power ONLY their attached
        // block (vanilla direct signal); every adjacent cell still
        // gets weak power via power_into. The old all-adjacent
        // strong power let a lever drive redstone through walls
        // on all six sides.
        if fs == "lever" {
            if lever_attached(from, from_view) == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        if fs.ends_with("_button") {
            if add(from, button_attached_offset(from_view)) == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        if fs.ends_with("_pressure_plate") {
            if add(from, (0, -1, 0)) == target {
                return self.source_out(dim, from, from_view, now)
                    .unwrap_or(0);
            }
            return 0;
        }
        0
    }

    /// Total input power at a cell (device/diode/torch-attachment).
    fn cell_input(&self, world: &dyn BlockWorld, dim: i32, pos: Pos,
                  views: &HashMap<Pos, BlockView>,
                  wire: &HashMap<Pos, i32>,
                  strong: &HashMap<Pos, i32>, now: u64) -> i32 {
        let mut best = strong.get(&pos).copied().unwrap_or(0);
        for d in DIRS6 {
            let n = add(pos, d);
            let nv = match views.get(&n) {
                Some(v) => v.clone(),
                None => world.block(dim, n),
            };
            best = best.max(self.power_into(world, dim, pos, false,
                                            n, &nv, wire, strong, now));
        }
        best.clamp(0, 15)
    }

    /// Power reading at a specific cell for diode inputs: wire
    /// power, source output facing it, strong conductor, or a
    /// comparator-readable block state.
    fn reading_at(&self, world: &dyn BlockWorld, dim: i32, pos: Pos,
                  views: &HashMap<Pos, BlockView>,
                  wire: &HashMap<Pos, i32>,
                  strong: &HashMap<Pos, i32>, now: u64) -> i32 {
        let view = match views.get(&pos) {
            Some(v) => v.clone(),
            None => world.block(dim, pos),
        };
        if is_wire(view.short()) {
            return wire.get(&pos).copied().unwrap_or(0);
        }
        if let Some(c) = world.comparator_input(dim, pos) {
            return c.clamp(0, 15);
        }
        match view.short() {
            s if is_copper_bulb(s) => {
                return if view.boolean("lit", false) { 15 } else { 0 };
            }
            "cake" => {
                return ((7 - view.int("bite_counter", 0) as i32) * 2)
                    .clamp(0, 15);
            }
            "cauldron" => {
                // Bedrock 6-level scale -> comparator 0..3 (lava 3).
                // Wave-2 fix: was fill_level*3 (full read 15).
                return crate::block_tick::cauldron_comparator(
                    view.int("fill_level", 0) as i32,
                    view.int("cauldron_liquid", 0) == 1,
                );
            }
            "composter" => {
                return view.int("composter_fill_level", 0) as i32;
            }
            "beehive" | "bee_nest" => {
                return view.int("honey_level", 0) as i32;
            }
            "end_portal_frame" => {
                return if view.boolean("end_portal_eye_bit", false) {
                    15
                } else { 0 };
            }
            "respawn_anchor" => {
                // Vanilla: charges 0..4 -> signal 0,3,7,11,15.
                let c = view.int("respawn_anchor_charge", 0) as i32;
                return (4 * c.clamp(0, 4) - 1).max(0);
            }
            _ => {}
        }
        // A source block directly behind/beside the diode
        // (lever, redstone block, button...) reads as its own
        // output; cell_input alone misses it (comparator
        // subtract test: main was 0 with lever behind).
        if let Some(out) = self.source_out(dim, pos, &view, now) {
            if is_repeater(view.short()) || is_comparator(view.short()) {
                // Only if it faces the diode: handled by caller
                // geometry; diode_out is the facing output.
                return out.clamp(0, 15);
            }
            if out > 0 {
                return out.clamp(0, 15);
            }
        }
        self.cell_input(world, dim, pos, views, wire, strong, now)
    }

    fn diode_update(&mut self, world: &dyn BlockWorld, dim: i32,
                    pos: Pos, view: &BlockView,
                    views: &HashMap<Pos, BlockView>,
                    wire: &HashMap<Pos, i32>,
                    strong: &HashMap<Pos, i32>, now: u64) {
        let out_dir = diode_output_dir(view);
        let back = add(pos, opposite(out_dir));
        let mut main = self.reading_at(world, dim, back, views, wire,
                                   strong, now);
        if is_comparator(view.short()) {
            // Vanilla: a comparator reads a container / readable
            // block state through one solid block behind it.
            let readable = |v: &BlockView, pos: Pos| {
                is_wire(v.short())
                    || world.comparator_input(dim, pos).is_some()
                    || is_copper_bulb(v.short())
                    || matches!(v.short(), "cake" | "cauldron"
                        | "composter" | "beehive" | "bee_nest"
                        | "end_portal_frame" | "respawn_anchor")
            };
            let back_view = views.get(&back).cloned()
                .unwrap_or_else(|| world.block(dim, back));
            if !readable(&back_view, back)
                && world.is_solid(dim, back) {
                let behind = add(back, opposite(out_dir));
                let behind_view = views.get(&behind).cloned()
                    .unwrap_or_else(|| world.block(dim, behind));
                if readable(&behind_view, behind) {
                    main = self.reading_at(world, dim, behind,
                                           views, wire, strong, now);
                }
            }
        }
        let (desired, delay) = if is_repeater(view.short()) {
            // Locking: powered repeater/comparator from either side.
            let locked = [left(out_dir), right(out_dir)].iter()
                .any(|d| {
                    let n = add(pos, *d);
                    match views.get(&n) {
                        Some(nv) if is_repeater(nv.short())
                            || is_comparator(nv.short()) => {
                            diode_output_dir(nv) == opposite(*d)
                                && self.diode_out.get(&(dim, n))
                                    .copied().unwrap_or(0) > 0
                        }
                        _ => false,
                    }
                });
            if locked { return; }
            // Bedrock repeater_delay state 0..=3 = 1..4 redstone
            // ticks = 2..8 game ticks.
            let setting = view.int("repeater_delay", 0).clamp(0, 3);
            (if main > 0 { 15 } else { 0 },
             2 * (setting as u64 + 1))
        } else {
            let side = [left(out_dir), right(out_dir)].iter()
                .map(|d| self.reading_at(world, dim, add(pos, *d),
                                         views, wire, strong, now))
                .max().unwrap_or(0);
            let subtract = view.boolean("output_subtract_bit", false);
            let out = if subtract {
                (main - side).clamp(0, 15)
            } else if side > main {
                0
            } else {
                main.clamp(0, 15)
            };
            (out, 2)
        };
        let current = self.diode_out.get(&(dim, pos)).copied()
            .unwrap_or(0);
        if desired != current && !self.pending.iter().any(|pd| {
            pd.kind == PendingKind::DiodeOutput && pd.dim == dim
                && pd.pos == pos && pd.value == desired
        }) {
            self.pending.push(Pending {
                due: now + delay, dim, pos,
                kind: PendingKind::DiodeOutput, value: desired,
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Pistons (Horizon level/pistons.rs + piston_push.rs shape, Bedrock set)
// ---------------------------------------------------------------------------

/// Blocks a piston cannot move (Bedrock immovable set; mirrors
/// `inventory::items::piston_immovable`).
pub fn piston_immovable(short: &str) -> bool {
    matches!(short, "bedrock" | "obsidian" | "crying_obsidian"
        | "reinforced_deepslate" | "end_portal_frame" | "end_portal"
        | "nether_portal" | "command_block" | "chain_command_block"
        | "repeating_command_block" | "structure_block" | "barrier"
        | "light_block" | "jigsaw" | "spawner" | "mob_spawner"
        | "enchanting_table" | "ender_chest" | "respawn_anchor"
        | "lodestone" | "crafter" | "piston_arm_collision"
        | "sticky_piston_arm_collision" | "moving_block")
        || short.ends_with("shulker_box")
}
/// Blocks destroyed (dropped) instead of pushed.
pub fn piston_breakable(short: &str) -> bool {
    matches!(short, "torch" | "soul_torch" | "redstone_torch"
        | "unlit_redstone_torch" | "lever" | "tripwire" | "cobweb"
        | "flower_pot" | "sugar_cane" | "bamboo" | "cactus"
        | "melon" | "pumpkin" | "carved_pumpkin" | "redstone_wire"
        | "snow_layer" | "fire" | "soul_fire")
        || short.ends_with("_button")
        || short.ends_with("_pressure_plate")
        || short.ends_with("_sapling") || short.ends_with("_flower")
        || short.ends_with("_carpet") || is_rail(short)
}
pub fn is_sticky_block(short: &str) -> bool {
    matches!(short, "slime" | "slime_block" | "honey_block")
}
pub fn piston_pullable(short: &str) -> bool {
    !piston_immovable(short) && !piston_breakable(short)
        && !short.contains("glazed_terracotta")
        && !matches!(short, "air" | "cave_air" | "void_air")
}

impl RedstoneEngine {
    /// Extend/retract one piston. Returns true if the world changed.
    /// Moved blocks emit `Effect::Custom { pos: from, payload:
    /// facing_int }` so the coordinator can move container /
    /// block-entity data along (Bedrock pistons push chests etc.).
    pub fn piston_set(&mut self, world: &mut dyn BlockWorld, dim: i32,
                      pos: Pos, view: &BlockView, extend: bool,
                      effects: &mut Vec<Effect>) -> bool {
        let dir = dir_from_facing_int(view.int("facing_direction", 5));
        let sticky = view.short() == "sticky_piston";
        let head_pos = add(pos, dir);
        if extend {
            let Some((moved, destroyed)) =
                self.collect_push(world, dim, pos, head_pos, dir)
            else {
                return false; // blocked / immovable / >12
            };
            for p in &destroyed {
                let dv = world.block(dim, *p);
                world.set_block(dim, *p, &BlockView::air());
                for (item, count) in crate::block_tick::pop_drops(&dv) {
                    effects.push(Effect::Drop {
                        dim, pos: *p, item, count,
                    });
                }
            }
            self.apply_moves(world, dim, &moved, dir, effects);
            let head = if sticky {
                "minecraft:sticky_piston_arm_collision"
            } else {
                "minecraft:piston_arm_collision"
            };
            world.set_block(dim, head_pos, &BlockView::new(head)
                .with_int("facing_direction",
                          facing_int_from_dir(dir)));
            self.piston_extended.insert((dim, pos), true);
            effects.push(Effect::Sound {
                dim, pos, name: "tile.piston.out",
            });
            true
        } else {
            let head = world.block(dim, head_pos);
            if matches!(head.short(), "piston_arm_collision"
                | "sticky_piston_arm_collision") {
                world.set_block(dim, head_pos, &BlockView::air());
            }
            self.piston_extended.insert((dim, pos), false);
            effects.push(Effect::Sound {
                dim, pos, name: "tile.piston.in",
            });
            if sticky {
                let target = add(pos, (dir.0 * 2, dir.1 * 2, dir.2 * 2));
                let tv = world.block(dim, target);
                if piston_pullable(tv.short()) {
                    if let Some((moved, _)) = self.collect_push(
                        world, dim, pos, target, opposite(dir)) {
                        // Pull only if the branch actually includes
                        // the target and fits.
                        if moved.contains(&target) {
                            self.apply_moves(world, dim, &moved,
                                             opposite(dir), effects);
                        }
                    }
                }
            }
            true
        }
    }

    /// Collect blocks that must move when pushing from `start`
    /// along `dir` (piston at `piston_pos` excluded). None = cannot
    /// move (immovable or >12). Breakable cells in the path are
    /// returned as destroyed.
    fn collect_push(&self, world: &dyn BlockWorld, dim: i32,
                    piston_pos: Pos, start: Pos, dir: Pos)
        -> Option<(Vec<Pos>, Vec<Pos>)> {
        let mut moved: Vec<Pos> = Vec::new();
        let mut moved_set: HashSet<Pos> = HashSet::new();
        let mut destroyed: Vec<Pos> = Vec::new();
        let mut work: VecDeque<Pos> = VecDeque::new();
        work.push_back(start);
        while let Some(p) = work.pop_front() {
            if p == piston_pos || moved_set.contains(&p) { continue; }
            let view = world.block(dim, p);
            let short = view.short();
            if view.is_air() || crate::block_tick::is_replaceable(short)
                || crate::block_tick::fluid_info(&view).is_some() {
                continue;
            }
            if piston_breakable(short) {
                if !destroyed.contains(&p) { destroyed.push(p); }
                continue;
            }
            if piston_immovable(short)
                || (is_piston(short)
                    && self.is_piston_extended(dim, p)) {
                return None;
            }
            moved.push(p);
            moved_set.insert(p);
            if moved.len() > 12 { return None; }
            // Destination cell must clear (chain push).
            work.push_back(add(p, dir));
            // Slime/honey adhesion: side neighbours come along
            // (not glazed terracotta, not the piston itself).
            if is_sticky_block(short) {
                for d in DIRS6 {
                    // No downward adhesion: a slime/honey block
                    // resting on the ground slides over it instead
                    // of trying to drag the terrain (vanilla door /
                    // flying-machine behaviour).
                    if d == dir || d == opposite(dir)
                        || d == (0, -1, 0) { continue; }
                    let n = add(p, d);
                    let nv = world.block(dim, n);
                    if nv.is_air() || n == piston_pos
                        || nv.short().contains("glazed_terracotta")
                        || piston_breakable(nv.short())
                        || (short.contains("slime")
                            && nv.short() == "honey_block")
                        || (short == "honey_block"
                            && nv.short().contains("slime")) {
                        continue;
                    }
                    work.push_back(n);
                }
            }
            // A normal block touching slime/honey that is already
            // moving also sticks (handled when the sticky block is
            // processed; also check reverse adjacency).
            for d in DIRS6 {
                if d == dir || d == opposite(dir) { continue; }
                let n = add(p, d);
                if moved_set.contains(&n)
                    && is_sticky_block(world.block(dim, n).short())
                    && !short.contains("glazed_terracotta") {
                    // already moving via adhesion from the other side
                }
            }
        }
        Some((moved, destroyed))
    }

    fn apply_moves(&self, world: &mut dyn BlockWorld, dim: i32,
                   moved: &[Pos], dir: Pos, effects: &mut Vec<Effect>) {
        // Snapshot, clear, place (order-safe for chains/branches).
        let snapshot: Vec<(Pos, BlockView)> = moved.iter()
            .map(|p| (*p, world.block(dim, *p))).collect();
        for (p, _) in &snapshot {
            world.set_block(dim, *p, &BlockView::air());
        }
        for (p, view) in &snapshot {
            let dest = add(*p, dir);
            world.set_block(dim, dest, view);
            effects.push(Effect::Custom {
                dim, pos: *p,
                payload: facing_int_from_dir(dir) as i32,
            });
            effects.push(Effect::RedstoneNotify { dim, pos: dest });
        }
    }
}

/// Comparator reading helper for coordinator container state:
/// fullness 0..=1 -> signal (vanilla: floor(fullness*14)+1 if any).
pub fn container_signal(fullness: f64, any_items: bool) -> i32 {
    if !any_items { return 0; }
    (1 + (fullness.clamp(0.0, 1.0) * 14.0).floor() as i32).clamp(1, 15)
}

/// Sculk sensor signal by vibration frequency (1..=15 table is the
/// frequency itself in vanilla) + calibrated filter match.
pub fn sculk_signal(frequency: i32, calibrated_filter: Option<i32>)
    -> i32 {
    match calibrated_filter {
        Some(f) if f != frequency => 0,
        _ => frequency.clamp(0, 15),
    }
}

/// Detector rail: any minecart gives 15; a container minecart
/// gives comparator-style fullness signal instead.
pub fn detector_rail_signal(has_minecart: bool,
                            container_fullness: Option<f64>) -> i32 {
    if !has_minecart {
        0
    } else if let Some(fullness) = container_fullness {
        container_signal(fullness, fullness > 0.0)
    } else {
        15
    }
}
/// Sculk activation with vanilla active window (sensor 30 ticks,
/// calibrated 10); returns (signal, active_until) or None when
/// filtered out / still active.
pub fn sculk_activation(frequency: i32,
                        calibrated_filter: Option<i32>,
                        calibrated: bool, now: u64,
                        active_until: u64) -> Option<(i32, u64)> {
    if now < active_until {
        return None;
    }
    let signal = sculk_signal(frequency, calibrated_filter);
    if signal <= 0 {
        None
    } else {
        Some((signal, now + if calibrated { 10 } else { 30 }))
    }
}
/// Target block signal from hit offset from centre (0 = dead
/// centre -> 15, 0.5 = edge -> 1; a miss is handled by caller).
pub fn target_signal(centre_offset: f64) -> i32 {
    let offset = centre_offset.clamp(0.0, 0.5);
    (15 - (offset * 28.0).floor() as i32).clamp(1, 15)
}
/// Lightning rod pulse signal while struck.
pub fn lightning_rod_signal(struck: bool) -> i32 {
    if struck { 15 } else { 0 }
}

/// Tripwire line signal: hooks powered when string disturbed/cut.
pub fn tripwire_signal(disturbed: bool, cut_with_shears: bool) -> i32 {
    if disturbed && !cut_with_shears { 15 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_tick::BlockTickEngine;

    #[derive(Default)]
    struct TestWorld {
        blocks: HashMap<(i32, Pos), BlockView>,
    }
    impl TestWorld {
        fn put(&mut self, pos: Pos, name: &str) {
            self.blocks.insert((0, pos), BlockView::new(name));
        }
        fn putv(&mut self, pos: Pos, view: BlockView) {
            self.blocks.insert((0, pos), view);
        }
        fn name(&self, pos: Pos) -> String { self.block(0, pos).name }
        fn floor(&mut self, y: i32) {
            for x in -4..=20 {
                for z in -4..=4 {
                    self.put((x, y, z), "minecraft:stone");
                }
            }
        }
    }
    impl BlockWorld for TestWorld {
        fn block(&self, dim: i32, pos: Pos) -> BlockView {
            self.blocks.get(&(dim, pos)).cloned()
                .unwrap_or_else(BlockView::air)
        }
        fn set_block(&mut self, dim: i32, pos: Pos, view: &BlockView) {
            if view.is_air() {
                self.blocks.remove(&(dim, pos));
            } else {
                self.blocks.insert((dim, pos), view.clone());
            }
        }
    }

    fn lever(on: bool) -> BlockView {
        BlockView::new("minecraft:lever")
            .with_int("open_bit", on as i64)
            .with_str("lever_direction", "up_east_west")
    }

    #[test]
    fn lever_wire_lamp_on_and_off() {
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        for x in 1..=5 { w.put((x, 64, 0), "minecraft:redstone_wire"); }
        w.put((6, 64, 0), "minecraft:redstone_lamp");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 15);
        assert_eq!(rs.wire_power(0, (5, 64, 0)), 11);
        assert_eq!(w.block(0, (5, 64, 0))
            .int("redstone_signal", 0), 11);
        assert_eq!(w.name((6, 64, 0)), "minecraft:lit_redstone_lamp");
        // Lever off: everything dies (the 0.6.5 dead path).
        w.putv((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert_eq!(rs.wire_power(0, (1, 64, 0)), 0);
        assert_eq!(w.name((6, 64, 0)), "minecraft:redstone_lamp");
        // Breaking wire mid-line cuts the far side.
        w.putv((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 20, &mut fx);
        assert_eq!(w.name((6, 64, 0)), "minecraft:lit_redstone_lamp");
        w.set_block(0, (3, 64, 0), &BlockView::air());
        rs.on_block_changed(&mut w, 0, (3, 64, 0), 30, &mut fx);
        assert_eq!(w.name((6, 64, 0)), "minecraft:redstone_lamp");
    }

    #[test]
    fn torch_inverts_with_delay() {
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        // Torch on stone, wire out the side to a lamp.
        w.put((0, 64, 0), "minecraft:stone");
        w.putv((0, 65, 0), BlockView::new("minecraft:redstone_torch")
            .with_str("torch_facing_direction", "top"));
        w.put((1, 65, 0), "minecraft:redstone_wire");
        w.put((2, 65, 0), "minecraft:redstone_lamp");
        // Lever powering the stone under the torch (adjacent).
        w.putv((-1, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 65, 0), 0, &mut fx);
        assert_eq!(w.name((2, 65, 0)), "minecraft:lit_redstone_lamp");
        w.putv((-1, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (-1, 64, 0), 10, &mut fx);
        // Still on until the 2-tick delay fires.
        assert_eq!(w.name((2, 65, 0)), "minecraft:lit_redstone_lamp");
        rs.tick(&mut w, 12, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((0, 65, 0)),
                   "minecraft:unlit_redstone_torch");
        assert_eq!(w.name((2, 65, 0)), "minecraft:redstone_lamp");
    }

    #[test]
    fn repeater_delay_and_comparator_modes() {
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        w.put((1, 64, 0), "minecraft:redstone_wire");
        // Repeater facing east, delay setting 1 (4 game ticks).
        w.putv((2, 64, 0),
            BlockView::new("minecraft:unpowered_repeater")
                .with_str("minecraft:cardinal_direction", "east")
                .with_int("repeater_delay", 1));
        for x in 3..=8 { w.put((x, 64, 0), "minecraft:redstone_wire"); }
        w.put((9, 64, 0), "minecraft:redstone_lamp");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert_eq!(w.name((9, 64, 0)), "minecraft:redstone_lamp");
        rs.tick(&mut w, 4, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((9, 64, 0)), "minecraft:lit_redstone_lamp");
        assert_eq!(rs.wire_power(0, (3, 64, 0)), 15);
        assert_eq!(w.name((2, 64, 0)), "minecraft:powered_repeater");

        // Comparator subtract: main 15 (lever), side wire power.
        let mut w2 = TestWorld::default();
        w2.floor(63);
        let mut rs2 = RedstoneEngine::new();
        w2.putv((0, 64, 0), lever(true));
        w2.putv((1, 64, 0),
            BlockView::new("minecraft:unpowered_comparator")
                .with_str("minecraft:cardinal_direction", "east")
                .with_int("output_subtract_bit", 1));
        w2.put((2, 64, 0), "minecraft:redstone_wire");
        w2.put((3, 64, 0), "minecraft:redstone_lamp");
        // Side input: redstone block north of comparator via wire.
        w2.put((1, 64, -2), "minecraft:redstone_block");
        w2.put((1, 64, -1), "minecraft:redstone_wire");
        rs2.on_block_changed(&mut w2, 0, (0, 64, 0), 0, &mut fx);
        rs2.tick(&mut w2, 2, &TickCtx::default(), &mut fx);
        // main 15 - side 15 = 0.
        assert_eq!(rs2.wire_power(0, (2, 64, 0)), 0);
        assert_eq!(w2.name((3, 64, 0)), "minecraft:redstone_lamp");
        // Remove side: output 15.
        w2.set_block(0, (1, 64, -2), &BlockView::air());
        rs2.on_block_changed(&mut w2, 0, (1, 64, -2), 10, &mut fx);
        rs2.tick(&mut w2, 12, &TickCtx::default(), &mut fx);
        assert_eq!(rs2.wire_power(0, (2, 64, 0)), 15);
        assert_eq!(w2.name((3, 64, 0)), "minecraft:lit_redstone_lamp");
    }

    #[test]
    fn piston_push_pull_and_limits() {
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        // Sticky piston facing east, lever behind (west), stone+slime.
        w.putv((0, 64, 0), lever(false));
        w.putv((1, 64, 0), BlockView::new("minecraft:sticky_piston")
            .with_int("facing_direction", 5));
        w.put((2, 64, 0), "minecraft:stone");
        w.put((3, 64, 0), "minecraft:slime_block");
        w.put((3, 65, 0), "minecraft:dirt"); // stuck to slime top
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 0, &mut fx);
        w.putv((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert!(rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(w.name((2, 64, 0)),
                   "minecraft:sticky_piston_arm_collision");
        assert_eq!(w.name((3, 64, 0)), "minecraft:stone");
        assert_eq!(w.name((4, 64, 0)), "minecraft:slime_block");
        assert_eq!(w.name((4, 65, 0)), "minecraft:dirt");
        // Retract pulls the stone back (slime branch follows).
        w.putv((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 20, &mut fx);
        assert!(!rs.is_piston_extended(0, (1, 64, 0)));
        assert_eq!(w.name((2, 64, 0)), "minecraft:stone");
        // 13-block push fails, 12 succeeds.
        let mut w2 = TestWorld::default();
        w2.floor(63);
        let mut rs2 = RedstoneEngine::new();
        w2.putv((0, 64, 0), BlockView::new("minecraft:piston")
            .with_int("facing_direction", 5));
        for x in 1..=13 { w2.put((x, 64, 0), "minecraft:stone"); }
        let view = w2.block(0, (0, 64, 0));
        assert!(!rs2.piston_set(&mut w2, 0, (0, 64, 0), &view,
                                true, &mut fx));
        w2.set_block(0, (13, 64, 0), &BlockView::air());
        assert!(rs2.piston_set(&mut w2, 0, (0, 64, 0), &view,
                               true, &mut fx));
        assert_eq!(w2.name((13, 64, 0)), "minecraft:stone");
        // Obsidian blocks the push.
        let mut w3 = TestWorld::default();
        let mut rs3 = RedstoneEngine::new();
        w3.putv((0, 64, 0), BlockView::new("minecraft:piston")
            .with_int("facing_direction", 5));
        w3.put((1, 64, 0), "minecraft:obsidian");
        let view3 = w3.block(0, (0, 64, 0));
        assert!(!rs3.piston_set(&mut w3, 0, (0, 64, 0), &view3,
                                true, &mut fx));
    }

    #[test]
    fn observer_pulse_and_plate_and_dispenser_edge() {
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        // Observer facing west (watching x=0), output east to lamp.
        w.putv((1, 64, 0), BlockView::new("minecraft:observer")
            .with_str("minecraft:facing_direction", "west")
            .with_int("powered_bit", 0));
        w.put((2, 64, 0), "minecraft:redstone_wire");
        w.put((3, 64, 0), "minecraft:redstone_lamp");
        w.put((0, 64, 0), "minecraft:dirt");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 100, &mut fx);
        assert_eq!(w.name((3, 64, 0)), "minecraft:lit_redstone_lamp");
        rs.tick(&mut w, 102, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((3, 64, 0)), "minecraft:redstone_lamp");

        // Stone plate ignores items, counts living; dispenser edge
        // fires once per press.
        let mut w2 = TestWorld::default();
        w2.floor(63);
        let mut rs2 = RedstoneEngine::new();
        let mut fx2 = Vec::new();
        w2.putv((0, 64, 0),
            BlockView::new("minecraft:stone_pressure_plate")
                .with_int("redstone_signal", 0));
        w2.put((1, 64, 0), "minecraft:redstone_wire");
        w2.putv((2, 64, 0), BlockView::new("minecraft:dispenser")
            .with_int("facing_direction", 5)
            .with_int("triggered_bit", 0));
        rs2.plate_update(&mut w2, 0, (0, 64, 0), 1, 0, 0, &mut fx2);
        assert_eq!(rs2.wire_power(0, (1, 64, 0)), 0);
        rs2.plate_update(&mut w2, 0, (0, 64, 0), 1, 1, 10, &mut fx2);
        assert_eq!(rs2.wire_power(0, (1, 64, 0)), 15);
        let dispenses = fx2.iter()
            .filter(|f| matches!(f, Effect::Dispense { .. })).count();
        assert_eq!(dispenses, 1);
        // Hold: no re-fire. Release after hold, press again: refire.
        rs2.plate_update(&mut w2, 0, (0, 64, 0), 1, 1, 15, &mut fx2);
        rs2.tick(&mut w2, 40, &TickCtx::default(), &mut fx2);
        assert_eq!(rs2.wire_power(0, (1, 64, 0)), 0);
        rs2.plate_update(&mut w2, 0, (0, 64, 0), 1, 1, 50, &mut fx2);
        let dispenses = fx2.iter()
            .filter(|f| matches!(f, Effect::Dispense { .. })).count();
        assert_eq!(dispenses, 2);
        let _ = BlockTickEngine::new(0);
    }

    #[test]
    fn daylight_and_note_and_door_rail_hopper() {
        assert_eq!(daylight_signal(6000, false), 15);
        assert_eq!(daylight_signal(18000, false), 0);
        assert_eq!(daylight_signal(18000, true), 15);
        assert_eq!(note_instrument("oak_log"), "bass");
        assert_eq!(note_instrument("sand"), "snare");
        assert_eq!(note_instrument("gold_block"), "bell");
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        w.put((1, 64, 0), "minecraft:redstone_wire");
        w.putv((2, 64, 0), BlockView::new("minecraft:iron_door")
            .with_int("open_bit", 0)
            .with_int("upper_block_bit", 0));
        w.putv((2, 65, 0), BlockView::new("minecraft:iron_door")
            .with_int("open_bit", 0)
            .with_int("upper_block_bit", 1));
        w.putv((1, 64, 1), BlockView::new("minecraft:golden_rail")
            .with_int("rail_data_bit", 0)
            .with_int("rail_direction", 1));
        w.putv((1, 64, -1), BlockView::new("minecraft:hopper")
            .with_int("facing_direction", 0)
            .with_int("toggle_bit", 0));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(w.block(0, (2, 64, 0)).boolean("open_bit", false));
        assert!(w.block(0, (2, 65, 0)).boolean("open_bit", false));
        assert!(w.block(0, (1, 64, 1)).boolean("rail_data_bit", false));
        assert!(w.block(0, (1, 64, -1)).boolean("toggle_bit", false));
    }


    #[test]
    fn systems_072_redstone() {
        // Copper bulb toggles lit on rising edges only.
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(false));
        w.putv((1, 64, 0), BlockView::new("minecraft:copper_bulb")
            .with_int("lit", 0).with_int("powered_bit", 0));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(!w.block(0, (1, 64, 0)).boolean("lit", false));
        w.putv((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 10, &mut fx);
        assert!(w.block(0, (1, 64, 0)).boolean("lit", false));
        assert!(w.block(0, (1, 64, 0)).boolean("powered_bit", false));
        // Recompute while still powered: no re-toggle.
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 11, &mut fx);
        assert!(w.block(0, (1, 64, 0)).boolean("lit", false));
        w.putv((0, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 20, &mut fx);
        assert!(w.block(0, (1, 64, 0)).boolean("lit", false));
        w.putv((0, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 30, &mut fx);
        assert!(!w.block(0, (1, 64, 0)).boolean("lit", false));

        // Powered rail propagation: 8 rails from the powered one.
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        w.putv((0, 64, 0), lever(true));
        for x in 1..=12 {
            w.putv((x, 64, 0), BlockView::new("minecraft:golden_rail")
                .with_int("rail_data_bit", 0)
                .with_int("rail_direction", 1));
        }
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(w.block(0, (9, 64, 0)).boolean("rail_data_bit", false));
        assert!(!w.block(0, (10, 64, 0)).boolean("rail_data_bit", false));

        // TNT primes once per rising edge, not per recompute.
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), lever(true));
        w.put((1, 64, 0), "minecraft:tnt");
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        rs.recompute(&mut w, 0, (1, 64, 0), 2, &mut fx);
        assert_eq!(fx.iter()
            .filter(|f| matches!(f, Effect::PrimeTnt { .. })).count(), 1);

        // Observer pulses when it appears (placement/move).
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((1, 64, 0), BlockView::new("minecraft:observer")
            .with_str("minecraft:facing_direction", "west")
            .with_int("powered_bit", 0));
        w.put((2, 64, 0), "minecraft:redstone_wire");
        w.put((3, 64, 0), "minecraft:redstone_lamp");
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 100, &mut fx);
        assert_eq!(w.name((3, 64, 0)), "minecraft:lit_redstone_lamp");
        rs.tick(&mut w, 102, &TickCtx::default(), &mut fx);
        assert_eq!(w.name((3, 64, 0)), "minecraft:redstone_lamp");

        // Helpers.
        assert_eq!(detector_rail_signal(false, None), 0);
        assert_eq!(detector_rail_signal(true, None), 15);
        assert_eq!(detector_rail_signal(true, Some(0.5)), 8);
        assert_eq!(sculk_activation(7, Some(7), false, 100, 0),
            Some((7, 130)));
        assert_eq!(sculk_activation(7, Some(3), false, 100, 0), None);
        assert_eq!(target_signal(0.0), 15);
        assert_eq!(lightning_rod_signal(true), 15);
    }

    #[test]
    fn hand_toggled_trapdoor_survives_unpowered_notify() {
        // EXBY phone bug: trapdoor opened by hand, next click
        // could not close it because the engine forced
        // open=input>0 on every notify.
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.putv((0, 64, 0), BlockView::new("minecraft:oak_trapdoor")
            .with_int("open_bit", 1));
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 0, &mut fx);
        assert!(w.block(0, (0, 64, 0)).boolean("open_bit", false),
            "hand-opened trapdoor must stay open unpowered");
        // Hand-close, notify again: stays closed.
        let v = w.block(0, (0, 64, 0)).clone().with_int("open_bit", 0);
        w.putv((0, 64, 0), v);
        rs.on_block_changed(&mut w, 0, (0, 64, 0), 1, &mut fx);
        assert!(!w.block(0, (0, 64, 0)).boolean("open_bit", false));
        // Lever edge still drives it both ways.
        w.putv((1, 64, 0), lever(true));
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 2, &mut fx);
        assert!(w.block(0, (0, 64, 0)).boolean("open_bit", false));
        w.putv((1, 64, 0), lever(false));
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 3, &mut fx);
        assert!(!w.block(0, (0, 64, 0)).boolean("open_bit", false));
    }

    #[test]
    fn lever_072_placement_direction_and_toggle_preserves_it() {
        // Wall faces point out of the support; floor/ceiling axis
        // follows the placer's facing. (Regression: placement left
        // the default down_east_west for every lever, displacing
        // wall/ceiling levers on the client.)
        assert_eq!(lever_direction_for_placement(2, 3), "north");
        assert_eq!(lever_direction_for_placement(3, 2), "south");
        assert_eq!(lever_direction_for_placement(4, 5), "west");
        assert_eq!(lever_direction_for_placement(5, 4), "east");
        assert_eq!(lever_direction_for_placement(1, 5),
                   "down_east_west");
        assert_eq!(lever_direction_for_placement(1, 2),
                   "down_north_south");
        assert_eq!(lever_direction_for_placement(0, 4),
                   "up_east_west");
        assert_eq!(lever_direction_for_placement(0, 3),
                   "up_north_south");
        // Attached block per direction.
        assert_eq!(lever_attached_offset(Some("north")), (0, 0, 1));
        assert_eq!(lever_attached_offset(Some("east")), (-1, 0, 0));
        assert_eq!(lever_attached_offset(Some("down_east_west")),
                   (0, -1, 0));
        assert_eq!(lever_attached_offset(Some("up_north_south")),
                   (0, 1, 0));
        // Toggle flips only open_bit, direction untouched.
        let v = BlockView::new("minecraft:lever")
            .with_int("open_bit", 0)
            .with_str("lever_direction", "north");
        let on = lever_toggled(&v);
        assert!(on.boolean("open_bit", false));
        assert_eq!(on.string("lever_direction"), Some("north"));
        let off = lever_toggled(&on);
        assert!(!off.boolean("open_bit", true));
        assert_eq!(off.string("lever_direction"), Some("north"));
    }

    #[test]
    fn lever_072_strong_power_only_attached_block() {
        // Wall lever (direction east, attached stone to its west)
        // strongly powers that stone, so wire on the far side of
        // the stone lights; a stone on another side is only weak
        // powered and does not re-emit through itself.
        let mut w = TestWorld::default();
        w.floor(63);
        let mut rs = RedstoneEngine::new();
        let mut fx = Vec::new();
        w.put((0, 64, 0), "minecraft:stone"); // attached
        w.putv((1, 64, 0), BlockView::new("minecraft:lever")
            .with_int("open_bit", 1)
            .with_str("lever_direction", "east"));
        w.put((-1, 64, 0), "minecraft:redstone_wire");
        w.put((-2, 64, 0), "minecraft:redstone_lamp");
        // Non-attached side: stone north of lever, wire beyond it.
        w.put((1, 64, -1), "minecraft:stone");
        w.put((1, 64, -2), "minecraft:redstone_wire");
        w.put((1, 64, -3), "minecraft:redstone_lamp");
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 0, &mut fx);
        assert_eq!(w.name((-2, 64, 0)), "minecraft:lit_redstone_lamp",
                   "through attached stone");
        assert_eq!(w.name((1, 64, -3)), "minecraft:redstone_lamp",
                   "no strong power through non-attached stone");
        // Toggle off via lever_toggled: network dies, direction kept.
        let cur = w.block(0, (1, 64, 0));
        w.putv((1, 64, 0), lever_toggled(&cur));
        rs.on_block_changed(&mut w, 0, (1, 64, 0), 10, &mut fx);
        assert_eq!(w.name((-2, 64, 0)), "minecraft:redstone_lamp");
        assert_eq!(w.block(0, (1, 64, 0))
            .string("lever_direction"), Some("east"));
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: sculk vibration frequencies + shrieker warning state
// machine (wiki W29), copper-bulb comparator, Bedrock observer
// semantics note (W82). Pure logic; server wiring in PARALLEL_NOTES
// "072-wave2-A".
// ---------------------------------------------------------------------------

/// Vibration frequency 1..=15 by event name (vanilla sculk table;
/// comparator behind a sensor outputs this, calibrated sensor
/// filters on it). Sneaking suppresses step/swim/eat/shoot events
/// at the source — the integrator must not emit those vibrations.
pub fn vibration_frequency(event: &str) -> Option<i32> {
    Some(match event {
        "step" => 1,
        "projectile_shoot" | "flap" | "swim" => 2,
        "item_interact_finish" | "projectile_land" | "hit_ground"
        | "splash" => 3,
        "elytra_glide" | "unequip" => 4,
        "equip" => 5,
        "entity_interact" | "shear" => 6,
        "entity_damage" => 7,
        "drink" => 8,
        "container_close" => 9,
        "container_open" => 10,
        "block_activate" => 11,
        "block_deactivate" => 12,
        "block_place" => 13,
        "block_destroy" | "fluid_place" => 14,
        "entity_die" | "fluid_pickup" => 15,
        _ => return None,
    })
}

/// Sensor detection radius (calibrated reaches twice as far).
pub fn sculk_sensor_radius(calibrated: bool) -> f64 {
    if calibrated { 16.0 } else { 8.0 }
}

/// Wool occlusion: a vibration is blocked when any sampled block
/// on the line sensor<->source is wool/carpet. Integrator samples
/// the line and passes block names.
pub fn vibration_occluded<'a>(
    line_blocks: impl Iterator<Item = &'a str>,
) -> bool {
    line_blocks.into_iter().any(|b| {
        let s = b.rsplit(':').next().unwrap_or(b);
        s.ends_with("_wool") || s == "wool" || s.ends_with("_carpet")
    })
}

/// Per-player sculk-shrieker warning state (W29). Only naturally
/// generated shriekers (`can_summon`) raise the level, inflict
/// Darkness and summon wardens; player-placed/catalyst shriekers
/// only shriek. Level 4 summons (and stays 4 — repeat summons),
/// one counted activation per 10 s per player, decay 1 level per
/// 10 min without an activation, shriek lasts 90 ticks, Darkness
/// 12 s to survival/adventure players within 40 blocks after the
/// shriek, warden spawn box 11x13x11 with no other warden in 24.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShriekerWarning {
    pub level: i32,
    pub last_activation_tick: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShriekOutcome {
    /// Shriek animation/sound always plays (90 ticks).
    pub shriek_ticks: u64,
    /// This activation counted toward the warning level.
    pub counted: bool,
    pub warning_level: i32,
    /// Apply Darkness (240 ticks) to nearby survival players.
    pub darkness: bool,
    /// Attempt warden spawn after the shriek (or immediately if
    /// the shrieker is broken mid-shriek).
    pub summon_warden: bool,
}

pub const SHRIEK_TICKS: u64 = 90;
pub const SHRIEKER_COOLDOWN_TICKS: u64 = 200;
pub const SHRIEKER_DECAY_TICKS: u64 = 12_000;
pub const SHRIEKER_DARKNESS_TICKS: i64 = 240;
pub const SHRIEKER_DARKNESS_RANGE: f64 = 40.0;
pub const WARDEN_EXCLUSION_RANGE: f64 = 24.0;

impl ShriekerWarning {
    pub fn new() -> Self {
        Self::default()
    }

    /// Decay check: -1 level per full 10 min since last counted
    /// activation. Call on tick / before activation.
    pub fn decay(&mut self, now: u64) {
        if let Some(last) = self.last_activation_tick {
            if self.level > 0 && now.saturating_sub(last)
                >= SHRIEKER_DECAY_TICKS
            {
                let steps = ((now - last) / SHRIEKER_DECAY_TICKS)
                    as i32;
                self.level = (self.level - steps).max(0);
                if self.level == 0 {
                    self.last_activation_tick = None;
                } else {
                    self.last_activation_tick = Some(
                        last + steps as u64 * SHRIEKER_DECAY_TICKS,
                    );
                }
            }
        }
    }

    /// One shrieker activation blamed on this player.
    /// `can_summon` = naturally generated shrieker; `peaceful`
    /// behaves like a placed shrieker (shriek only).
    pub fn activate(
        &mut self,
        can_summon: bool,
        peaceful: bool,
        now: u64,
    ) -> ShriekOutcome {
        self.decay(now);
        if !can_summon || peaceful {
            return ShriekOutcome {
                shriek_ticks: SHRIEK_TICKS,
                counted: false,
                warning_level: self.level,
                darkness: false,
                summon_warden: false,
            };
        }
        let cooled = self
            .last_activation_tick
            .map(|last| now.saturating_sub(last)
                >= SHRIEKER_COOLDOWN_TICKS)
            .unwrap_or(true);
        if !cooled {
            return ShriekOutcome {
                shriek_ticks: SHRIEK_TICKS,
                counted: false,
                warning_level: self.level,
                darkness: false,
                summon_warden: false,
            };
        }
        self.level = (self.level + 1).min(4);
        self.last_activation_tick = Some(now);
        ShriekOutcome {
            shriek_ticks: SHRIEK_TICKS,
            counted: true,
            warning_level: self.level,
            darkness: true,
            summon_warden: self.level >= 4,
        }
    }

    /// Multiplayer blame sharing: players within 16 blocks of a
    /// shriek are raised to one above the highest level among
    /// them (capped 4). Integrator collects the group, calls this
    /// per player with the group max before activation.
    pub fn share_blame(&mut self, group_max_level: i32, now: u64) {
        let target = (group_max_level + 1).clamp(0, 4);
        if target > self.level {
            self.level = target;
        }
        self.last_activation_tick = Some(now);
    }
}

/// Copper bulb comparator reading: lit = 15, unlit = 0 (the toggle
/// itself is rising-edge in the recompute above).
pub fn copper_bulb_signal(lit: bool) -> i32 {
    if lit { 15 } else { 0 }
}

/// Bedrock observer semantics (W82): pulses 2 ticks on a block
/// UPDATE in front of it, not on every state change like Java —
/// e.g. crop/stem growth that only changes state without an update
/// is missed. Integrator: feed `on_block_changed` for real updates
/// only; do not synthesise observer pulses from random-tick growth.
pub const OBSERVER_PULSE_TICKS_BEDROCK: u64 = 2;

#[cfg(test)]
mod tests_072_wave2_sculk {
    use super::*;

    #[test]
    fn frequencies_and_occlusion() {
        assert_eq!(vibration_frequency("step"), Some(1));
        assert_eq!(vibration_frequency("container_open"), Some(10));
        assert_eq!(vibration_frequency("entity_die"), Some(15));
        assert_eq!(vibration_frequency("nonsense"), None);
        assert_eq!(sculk_sensor_radius(false), 8.0);
        assert_eq!(sculk_sensor_radius(true), 16.0);
        assert!(vibration_occluded(
            ["minecraft:stone", "minecraft:white_wool"].into_iter()
        ));
        assert!(!vibration_occluded(
            ["minecraft:stone", "minecraft:air"].into_iter()
        ));
        assert_eq!(copper_bulb_signal(true), 15);
        assert_eq!(copper_bulb_signal(false), 0);
    }

    #[test]
    fn warning_ladder_cooldown_decay() {
        let mut w = ShriekerWarning::new();
        // Placed shrieker: shrieks, never counts.
        let o = w.activate(false, false, 0);
        assert!(!o.counted && !o.summon_warden && !o.darkness);
        // Four counted activations, 10 s apart: 4th summons.
        for i in 0..4u64 {
            let o = w.activate(true, false, i * 200);
            assert!(o.counted && o.darkness);
            assert_eq!(o.warning_level, i as i32 + 1);
            assert_eq!(o.summon_warden, i == 3);
        }
        // Inside cooldown: not counted.
        let o = w.activate(true, false, 650);
        assert!(!o.counted);
        // Level stays 4: next counted activation summons again.
        let o = w.activate(true, false, 800);
        assert!(o.counted && o.summon_warden);
        assert_eq!(o.warning_level, 4);
        // Decay: 10 min without activation drops one level.
        w.decay(800 + 12_000);
        assert_eq!(w.level, 3);
        w.decay(800 + 48_000);
        assert_eq!(w.level, 0);
        // Peaceful: inert.
        let o = w.activate(true, true, 100_000);
        assert!(!o.counted && !o.darkness);
        // Blame sharing raises to group max + 1, capped.
        let mut p = ShriekerWarning::new();
        p.share_blame(2, 500);
        assert_eq!(p.level, 3);
        p.share_blame(4, 600);
        assert_eq!(p.level, 4);
    }
}
