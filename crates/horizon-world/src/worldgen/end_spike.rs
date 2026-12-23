//! `minecraft:end_spike`: the obsidian pillars around the main End island.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    feature::FeatureWorld,
    feature_graph::FeatureExecutionError,
    integer, optional,
    placement::{PlacementContext, PlacementQueryError},
    required,
    tree::{TreeResult, kind, write},
    tree_blocks::{self as tb, TreeBlocks},
};
use crate::registry::BlockStateId;
use horizon_core::random::{LegacyRandom, RandomSource, create_seeded};
use std::sync::Arc;

fn query<E>(error: PlacementQueryError) -> FeatureExecutionError<E> {
    FeatureExecutionError::Query(error)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndSpike {
    pub center_x: i32,
    pub center_z: i32,
    pub radius: i32,
    pub height: i32,
    pub guarded: bool,
}
/// EndSpikeFeature.getSpikesForLevel (SpikeCacheLoader), from the world seed.
pub fn spikes_for_seed(seed: i64) -> Vec<EndSpike> {
    // RandomSource.create(seed) is Xoroshiro; only the shuffle below is
    // java.util.Random (Collections.shuffle with new Random(key)).
    let key = create_seeded(seed).next_long() & 65535;
    let mut random = LegacyRandom::new(key);
    let mut sizes: Vec<i32> = (0..10).collect();
    tb::shuffle(&mut sizes, &mut random).expect("positive shuffle bounds");
    (0..10)
        .map(|i| {
            let angle =
                2.0 * (-std::f64::consts::PI + (std::f64::consts::PI / 10.0) * f64::from(i));
            let size = sizes[i as usize];
            EndSpike {
                center_x: (42.0 * horizon_core::jmath::cos(angle)).floor() as i32,
                center_z: (42.0 * horizon_core::jmath::sin(angle)).floor() as i32,
                radius: 2 + size / 3,
                height: 76 + size * 3,
                guarded: size == 1 || size == 2,
            }
        })
        .collect()
}

/// Bedrock plain-data stamp cell: `((x, y, z), block_name)`, the
/// shape the Bedrock End builders consume. This module is the
/// single owner of the spike geometry below; the registry-bound
/// [`EndSpikeFeature::place_spike`] writes the same disc / cage /
/// cap through state ids (iron bars additionally carry their
/// connection states there, which plain Bedrock names cannot).
pub type BedrockEndSpikeCell = ((i32, i32, i32), &'static str);

/// The end crystal a spike carries, as plain data for the
/// Bedrock caller to spawn (position, occupied cell, guarded).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BedrockEndCrystal {
    pub position: [f64; 3],
    pub cell: (i32, i32, i32),
    pub guarded: bool,
}

/// Cap on a configured spike list. Vanilla lists ten spikes; 64
/// bounds caller work for a fabricated/datapack list.
pub const BEDROCK_MAX_CONFIGURED_SPIKES: usize = 64;

// Caller-contract domain for the Bedrock stamp: real spikes have
// radius 2..=5, height 76..=103, centres on the radius-42 ring.
// The box is the Bedrock End main-island stamp bounds, so an
// accepted stamp is never partly dropped by the dimension
// filter; `MAX_HEIGHT` keeps the air carve (`height + 10`)
// inside it. `EndSpike` fields are pub, so fabricated spikes
// outside the domain stamp nothing instead of looping hugely.
const BEDROCK_MAX_RADIUS: i32 = 16;
const BEDROCK_MAX_HEIGHT: i32 = 117;
const BEDROCK_DIM_MIN_X: i32 = -130;
const BEDROCK_DIM_MAX_X: i32 = 140;
const BEDROCK_DIM_MIN_Z: i32 = -130;
const BEDROCK_DIM_MAX_Z: i32 = 130;

fn bedrock_stamp_half_width(radius: i32, guarded: bool) -> i32 {
    radius.max(if guarded { 2 } else { 0 })
}

/// Whether a spike lies inside the stamp domain above. Both
/// write paths share this gate: the plain Bedrock stamp and
/// the registry-bound `place_spike`, whose decoded config
/// accepts any `i32` — without it, a fabricated radius /
/// height / centre overflows `cz - r`, `height + 10` and
/// `r * r` there (panic in debug, wrapped bounds and a
/// near-endless loop in release) while the stamp refused it.
fn spike_in_stamp_domain(spike: &EndSpike) -> bool {
    let w = i64::from(bedrock_stamp_half_width(spike.radius, spike.guarded));
    (0..=BEDROCK_MAX_RADIUS).contains(&spike.radius)
        && (0..=BEDROCK_MAX_HEIGHT).contains(&spike.height)
        && i64::from(spike.center_x) - w >= i64::from(BEDROCK_DIM_MIN_X)
        && i64::from(spike.center_x) + w < i64::from(BEDROCK_DIM_MAX_X)
        && i64::from(spike.center_z) - w >= i64::from(BEDROCK_DIM_MIN_Z)
        && i64::from(spike.center_z) + w < i64::from(BEDROCK_DIM_MAX_Z)
}

/// Crystal descriptor for one spike, clamped into the stamp
/// domain so a fabricated spike cannot hand the caller a
/// position near `i32::MAX`; `floor(position) == cell` holds.
pub fn bedrock_crystal(spike: &EndSpike) -> BedrockEndCrystal {
    let w = bedrock_stamp_half_width(
        spike.radius.clamp(0, BEDROCK_MAX_RADIUS),
        spike.guarded,
    );
    let cx = spike
        .center_x
        .clamp(BEDROCK_DIM_MIN_X + w, BEDROCK_DIM_MAX_X - 1 - w);
    let cz = spike
        .center_z
        .clamp(BEDROCK_DIM_MIN_Z + w, BEDROCK_DIM_MAX_Z - 1 - w);
    let y = spike.height.clamp(0, BEDROCK_MAX_HEIGHT) + 1;
    BedrockEndCrystal {
        position: [f64::from(cx) + 0.5, f64::from(y), f64::from(cz) + 0.5],
        cell: (cx, y, cz),
        guarded: spike.guarded,
    }
}

/// Spike selection mirroring `EndSpikeFeature::place`: a
/// non-empty configured list is used as-is (truncated to
/// [`BEDROCK_MAX_CONFIGURED_SPIKES`]); empty falls back to the
/// seed-shuffled layout.
pub fn bedrock_spikes_for_configured(configured: &[EndSpike], seed: i64) -> Vec<EndSpike> {
    if configured.is_empty() {
        spikes_for_seed(seed)
    } else {
        configured[..configured.len().min(BEDROCK_MAX_CONFIGURED_SPIKES)].to_vec()
    }
}

/// Fx-style hasher for stamp cells: the default SipHash is
/// needlessly slow for tens of thousands of trusted integer
/// triples on the generation path, and the keys here are
/// server-generated coordinates, not attacker-chosen strings.
#[derive(Default)]
struct CellHasher(u64);
impl CellHasher {
    fn mix(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}
impl std::hash::Hasher for CellHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.mix(u64::from(byte));
        }
    }
    fn write_i32(&mut self, value: i32) {
        self.mix(u64::from(value as u32));
    }
}
type CellSet = std::collections::HashSet<
    (i32, i32, i32),
    std::hash::BuildHasherDefault<CellHasher>,
>;

fn bedrock_crystals_for_spikes(spikes: &[EndSpike]) -> Vec<BedrockEndCrystal> {
    // Out-of-domain spikes stamp nothing (and `place_spike`
    // spawns nothing for them), so they must not hand the
    // caller an orphan crystal clamped to the stamp-box edge
    // with no pillar under it. In-domain spikes are never
    // moved by `bedrock_crystal`'s clamp.
    // One crystal per cell, last spike winning, so duplicate
    // configured cells cannot double-spawn.
    let mut seen = CellSet::with_capacity_and_hasher(spikes.len(), Default::default());
    let mut kept: Vec<BedrockEndCrystal> = spikes
        .iter()
        .rev()
        .filter(|&spike| spike_in_stamp_domain(spike))
        .map(bedrock_crystal)
        .filter(|c| seen.insert(c.cell))
        .collect();
    kept.reverse();
    kept
}

/// All ten pillar crystals for a world seed, in ring order.
pub fn bedrock_crystals_for_seed(seed: i64) -> Vec<BedrockEndCrystal> {
    bedrock_crystals_for_spikes(&spikes_for_seed(seed))
}

/// Crystals for the configured-or-seed selection.
pub fn bedrock_crystals_for_configured(
    configured: &[EndSpike],
    seed: i64,
) -> Vec<BedrockEndCrystal> {
    bedrock_crystals_for_spikes(&bedrock_spikes_for_configured(configured, seed))
}

/// `EndSpikeFeature::place` chunk gate: a spike is placed by the
/// chunk containing its centre.
pub fn bedrock_in_origin_chunk(spike: &EndSpike, origin_x: i32, origin_z: i32) -> bool {
    origin_x >> 4 == spike.center_x >> 4 && origin_z >> 4 == spike.center_z >> 4
}

/// Block cells for one spike in `place_spike` write order:
/// obsidian disc with the surrounding square carved to air above
/// y=65, then the guarded iron-bar cage, bedrock cap and fire.
/// Air cells the cage/cap/fire overwrite later in the same stamp
/// are omitted, so no position repeats (the live caller
/// broadcasts each changed cell; emitting them would flash air
/// over an intact cage on regeneration). Out-of-domain spikes
/// stamp nothing; `min_y` is clamped to the Bedrock End floor
/// and bounds the whole stamp — cage, cap and fire included,
/// not just the disc/air loop — so no cell below it is emitted.
pub fn bedrock_cells(spike: &EndSpike, min_y: i32) -> Vec<BedrockEndSpikeCell> {
    let mut cells = Vec::new();
    bedrock_cells_into(spike, min_y, &mut cells);
    cells
}

/// Exact number of cells [`bedrock_cells_into`] emits for a
/// spike, mirroring its emission row by row: below the cap a
/// layer is the obsidian disc run, widened to the full square
/// by the air corners above y=65; above the cap each air layer
/// is the full square minus the cage / cap / fire cells the
/// later writes own; then the cage layers at or above the
/// floor, the bedrock cap and the fire. The old reserve
/// guessed `side^2 * y_span + 75`, which over-allocates every
/// layer at or below y=65 (corners are not emitted there) —
/// for the seed layout the stamp Vec ended with ~37% spare
/// capacity after several realloc-and-copy growth steps.
/// Counting exactly (at most 33 rows) lets each stamp, and a
/// whole disjoint multi-spike stamp, allocate once at its
/// final size.
fn bedrock_cell_count(spike: &EndSpike, min_y: i32) -> usize {
    if !spike_in_stamp_domain(spike) {
        return 0;
    }
    let floor = min_y.max(0);
    let (r, h) = (spike.radius, spike.height);
    if floor > h + 10 {
        return 0;
    }
    let side = (2 * r + 1) as usize;
    // Layers below the cap: `below_air` of them also emit the
    // air corners (y > 65), the rest only the disc run.
    let below = (h - floor).max(0) as usize;
    let below_air = (h - floor.max(66)).max(0) as usize;
    let below_disc_only = below - below_air;
    let mut total = 0usize;
    for dz in -r..=r {
        let disc_half = disc_half_width(r, dz);
        total += below_disc_only * (2 * disc_half + 1) as usize + below_air * side;
        for dy in 0..=10 {
            let y = h + dy;
            if y < floor || y <= 65 {
                continue;
            }
            let mut row = side;
            // Cap/fire cell: never also a cage cell (dy 0/1 at
            // dx = dz = 0 fails every cage side/top test), so
            // the two omissions never double-count.
            if (dy == 0 || dy == 1) && dz == 0 {
                row -= 1;
            }
            if spike.guarded && dy <= 3 && dz.abs() <= 2 {
                row -= (-r..=r)
                    .filter(|dx| dx.abs() <= 2 && (dx.abs() == 2 || dz.abs() == 2 || dy == 3))
                    .count();
            }
            total += row;
        }
    }
    if spike.guarded {
        for dy in (floor - h).clamp(0, 4)..=3 {
            total += if dy == 3 { 25 } else { 16 };
        }
    }
    total + usize::from(h >= floor) + usize::from(h + 1 >= floor)
}

fn bedrock_cells_into(spike: &EndSpike, min_y: i32, cells: &mut Vec<BedrockEndSpikeCell>) {
    if !spike_in_stamp_domain(spike) {
        return;
    }
    let min_y = min_y.max(0);
    let r = spike.radius;
    let (cx, cz, h) = (spike.center_x, spike.center_z, spike.height);
    // The highest stamp cell is the air carve at h + 10 (cage
    // tops at h + 3, fire at h + 1), so a floor above it
    // stamps nothing; returning here also skips the reserve.
    if min_y > h + 10 {
        return;
    }
    // Exact-size reserve: a no-op when the caller pre-sized
    // for a whole disjoint stamp (see
    // `bedrock_cells_for_spikes`), one exact allocation for a
    // lone stamp.
    cells.reserve_exact(bedrock_cell_count(spike, min_y));
    // The domain gate bounds r to 16, so the disc test is
    // exact in i32. The disc x-range of a z row is
    // y-invariant, so resolve it once per row and emit each
    // layer below the cap as runs (air corners around the
    // obsidian disc) instead of scanning the whole square
    // with a per-cell disc compare for every one of the
    // ~90 y layers; the stack column array also drops the
    // per-spike heap allocation the column list used to
    // make. Write order (z, then y, then x) is unchanged.
    let (xs_buf, side) = disc_columns(cx, r);
    let xs = &xs_buf[..side];
    for z in cz - r..=cz + r {
        let dz = z - cz;
        let cage_z = spike.guarded && dz.abs() <= 2;
        let disc_half = disc_half_width(r, dz);
        for y in min_y..=h + 10 {
            let disc_y = y < h;
            let air_y = y > 65;
            if disc_y {
                // The cage (dy 0..=3) and cap/fire (dy 0/1)
                // sit at y >= h, so below h no air cell is
                // omitted for them: the row is exactly the
                // air corners (only above y = 65) around the
                // obsidian disc run, in x order.
                if air_y {
                    for x in cx - r..cx - disc_half {
                        cells.push(((x, y, z), "minecraft:air"));
                    }
                }
                for x in cx - disc_half..=cx + disc_half {
                    cells.push(((x, y, z), "minecraft:obsidian"));
                }
                if air_y {
                    for x in cx + disc_half + 1..=cx + r {
                        cells.push(((x, y, z), "minecraft:air"));
                    }
                }
            } else if air_y {
                let dy = y - h;
                let cap_y = dy == 0 || dy == 1;
                let cage_y = cage_z && (0..=3).contains(&dy);
                for &(x, _) in xs {
                    let dx = x - cx;
                    let cap_or_fire = cap_y && dx == 0 && dz == 0;
                    let cage = cage_y
                        && dx.abs() <= 2
                        && (dx.abs() == 2 || dz.abs() == 2 || dy == 3);
                    if !cap_or_fire && !cage {
                        cells.push(((x, y, z), "minecraft:air"));
                    }
                }
            }
        }
    }
    if spike.guarded {
        // Cage layers below the floor are dropped like the
        // disc/air layers; `min_y - h` cannot overflow (the
        // domain gate bounds h, and the early return above
        // bounds min_y to h + 10), and clamping the start to
        // 4 makes the range empty when the whole cage is
        // below the floor.
        for dx in -2i32..=2 {
            for dz in -2i32..=2 {
                for dy in (min_y - h).clamp(0, 4)..=3 {
                    if dx.abs() == 2 || dz.abs() == 2 || dy == 3 {
                        cells.push(((cx + dx, h + dy, cz + dz), "minecraft:iron_bars"));
                    }
                }
            }
        }
    }
    if h >= min_y {
        cells.push(((cx, h, cz), "minecraft:bedrock"));
    }
    if h + 1 >= min_y {
        cells.push(((cx, h + 1, cz), "minecraft:fire"));
    }
}

/// Whether no two in-domain spikes can write the same cell:
/// their stamp squares (disc square widened to the guarded
/// cage, via [`bedrock_stamp_half_width`]) are pairwise
/// disjoint in x/z, so no position repeats whatever the y
/// ranges. Out-of-domain spikes stamp nothing and are
/// skipped. The ten seed spikes always qualify (centres on
/// the radius-42 ring, half-width at most 5), as do most
/// configured lists; only genuinely overlapping stamps need
/// the dedup below.
fn stamp_squares_disjoint(spikes: &[EndSpike]) -> bool {
    // Pairwise in place instead of collecting a squares Vec:
    // at most 64 configured spikes (10 for a seed), so
    // recomputing the cheap domain/half-width checks beats a
    // heap allocation on every stamp call. In-domain centres
    // and half-widths are bounded (see `spike_in_stamp_domain`),
    // so the edge arithmetic cannot overflow.
    spikes.iter().enumerate().all(|(i, a)| {
        if !spike_in_stamp_domain(a) {
            return true;
        }
        let wa = bedrock_stamp_half_width(a.radius, a.guarded);
        spikes[i + 1..].iter().all(|b| {
            if !spike_in_stamp_domain(b) {
                return true;
            }
            let wb = bedrock_stamp_half_width(b.radius, b.guarded);
            a.center_x + wa < b.center_x - wb
                || b.center_x + wb < a.center_x - wa
                || a.center_z + wa < b.center_z - wb
                || b.center_z + wb < a.center_z - wa
        })
    })
}

fn bedrock_cells_for_spikes(
    spikes: &[EndSpike],
    min_y: i32,
) -> Vec<BedrockEndSpikeCell> {
    // Disjoint stamps (the seed layout included) concatenate
    // directly in spike order: no per-spike stamp vectors and
    // no hash-set pass over tens of thousands of cells that
    // cannot repeat a position. The exact total count sizes
    // the Vec once, so filling it never reallocates/copies.
    if stamp_squares_disjoint(spikes) {
        let total: usize = spikes.iter().map(|s| bedrock_cell_count(s, min_y)).sum();
        let mut cells = Vec::with_capacity(total);
        for spike in spikes {
            bedrock_cells_into(spike, min_y, &mut cells);
        }
        return cells;
    }
    // Last write per position kept, so overlapping configured
    // spikes cannot repeat a position; final state and
    // last-write order match sequential placement. Stamps are
    // generated one at a time, last spike first, and dropped
    // after filtering: collecting all of them first held up
    // to 64 full stamps at once (a fabricated list of
    // identical max-size spikes peaked at ~64x one stamp)
    // when only the kept cells plus one stamp are ever live.
    // The seen-set is pre-sized from the exact total (capped,
    // so a mostly-duplicate list cannot force a huge table).
    let total: usize = spikes.iter().map(|s| bedrock_cell_count(s, min_y)).sum();
    let mut seen =
        CellSet::with_capacity_and_hasher(total.min(1 << 16), Default::default());
    let mut kept: Vec<BedrockEndSpikeCell> = Vec::with_capacity(total.min(1 << 16));
    for spike in spikes.iter().rev() {
        let stamp = bedrock_cells(spike, min_y);
        for cell in stamp.iter().rev() {
            if seen.insert(cell.0) {
                kept.push(*cell);
            }
        }
    }
    kept.reverse();
    kept
}

/// Block cells for all ten spikes of a world seed, in ring order.
pub fn bedrock_cells_for_seed(seed: i64, min_y: i32) -> Vec<BedrockEndSpikeCell> {
    bedrock_cells_for_spikes(&spikes_for_seed(seed), min_y)
}

/// Block cells for the configured-or-seed selection.
pub fn bedrock_cells_for_configured(
    configured: &[EndSpike],
    seed: i64,
    min_y: i32,
) -> Vec<BedrockEndSpikeCell> {
    bedrock_cells_for_spikes(&bedrock_spikes_for_configured(configured, seed), min_y)
}

/// Decode the configured spike list. Vanilla's spike codec
/// (`EndSpike.CODEC`) declares `centerX` / `centerZ` /
/// `radius` / `height` with `fieldOf` — required — and only
/// `guarded` as `optionalFieldOf(..., false)`. Defaulting a
/// missing required field to 0 instead fabricated a spike
/// (e.g. `{}` became a radius-0, height-0 spike at the
/// origin, stamping bedrock/fire and spawning a crystal
/// there) where vanilla rejects the whole feature config.
///
/// The list is truncated to [`BEDROCK_MAX_CONFIGURED_SPIKES`]
/// before decoding, matching `bedrock_spikes_for_configured`:
/// without it this path kept (and `place` rescanned on every
/// chunk placement) an unbounded datapack list while the
/// Bedrock stamp silently used only the first 64, so the two
/// paths placed different spikes for the same config.
fn decode_spikes(raw: &[Object]) -> Result<Vec<EndSpike>, DecodeError> {
    raw.iter()
        .take(BEDROCK_MAX_CONFIGURED_SPIKES)
        .map(|o| {
            Ok(EndSpike {
                center_x: integer(required(o, "centerX")?)?,
                center_z: integer(required(o, "centerZ")?)?,
                radius: integer(required(o, "radius")?)?,
                height: integer(required(o, "height")?)?,
                guarded: optional(o, "guarded")
                    .map(|v| serde_json::from_str::<bool>(v.get()))
                    .transpose()?
                    .unwrap_or(false),
            })
        })
        .collect()
}

/// Widest `|dx|` with `dx*dx + dz*dz <= radius*radius + 1`,
/// clamped to the square (radius 0 would otherwise widen to
/// 1). Callers pass a stamp-domain radius and `|dz| <= radius`,
/// so `dz*dz <= radius*radius < radius*radius + 1` and the
/// shrink stops at worst at 0. The disc x-range of a z row is
/// y-invariant, so resolving it once per row lets every write
/// path emit runs instead of a per-cell disc compare.
fn disc_half_width(radius: i32, dz: i32) -> i32 {
    debug_assert!((0..=BEDROCK_MAX_RADIUS).contains(&radius) && dz.abs() <= radius);
    let disc = radius * radius + 1;
    let dz2 = dz * dz;
    let mut half = radius;
    while half * half + dz2 > disc {
        half -= 1;
    }
    half
}

/// Write runs `(x_start, x_end, is_obsidian)` for one
/// `place_spike` layer, west to east: below the cap the
/// obsidian disc run, flanked by air corners only above
/// y=65 (at or below it the corners are not written at all,
/// so they are not scanned either); at or above the cap the
/// whole row is air above y=65 — including under the
/// cage/cap/fire cells the later writes overwrite, as
/// vanilla does — and nothing at or below it. A corner run
/// is empty (`x_start > x_end`) when the disc fills the row.
fn spike_layer_runs(
    center_x: i32,
    radius: i32,
    height: i32,
    disc_half: i32,
    y: i32,
) -> ([(i32, i32, bool); 3], usize) {
    if y < height {
        if y > 65 {
            (
                [
                    (center_x - radius, center_x - disc_half - 1, false),
                    (center_x - disc_half, center_x + disc_half, true),
                    (center_x + disc_half + 1, center_x + radius, false),
                ],
                3,
            )
        } else {
            (
                [
                    (center_x - disc_half, center_x + disc_half, true),
                    (0, -1, false),
                    (0, -1, false),
                ],
                1,
            )
        }
    } else if y > 65 {
        (
            [
                (center_x - radius, center_x + radius, false),
                (0, -1, false),
                (0, -1, false),
            ],
            1,
        )
    } else {
        ([(0, -1, false); 3], 0)
    }
}

/// Disc columns `(x, dx*dx)` for the Bedrock stamp's
/// above-cap rows, west to east, in a stack array: the
/// stamp-domain gate bounds the
/// radius to 16, so at most 33 columns. Returns the array
/// and the live column count (`2 * radius + 1`).
fn disc_columns(center_x: i32, radius: i32) -> ([(i32, i32); 33], usize) {
    let side = (2 * radius + 1) as usize;
    let mut xs = [(0, 0); 33];
    for (i, slot) in xs[..side].iter_mut().enumerate() {
        let dx = i as i32 - radius;
        *slot = (center_x + dx, dx * dx);
    }
    (xs, side)
}

/// Cache slot for one iron-bars connection pattern in
/// `place_spike`: the 73 cage cells reuse a handful of the
/// 16 patterns, so each pattern's state is resolved through
/// `TreeBlocks::with` (four property lookups) only once.
fn bars_key(north: bool, south: bool, west: bool, east: bool) -> usize {
    usize::from(north) | usize::from(south) << 1 | usize::from(west) << 2 | usize::from(east) << 3
}

#[derive(Clone, Debug)]
pub struct EndSpikeFeature {
    spikes: Vec<EndSpike>,
    crystal_invulnerable: bool,
    beam_target: Option<[i32; 3]>,
    obsidian: BlockStateId,
    air: BlockStateId,
    iron_bars: BlockStateId,
    bedrock: BlockStateId,
    fire: BlockStateId,
    blocks: Arc<TreeBlocks>,
}
impl EndSpikeFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        if kind(&object)? != "minecraft:end_spike" {
            return Err(DecodeError::Field("end spike type"));
        }
        let raw: Vec<Object> = serde_json::from_str(required(&object, "spikes")?.get())?;
        let spikes = decode_spikes(&raw)?;
        let beam_target = optional(&object, "crystal_beam_target")
            .map(|raw| -> Result<[i32; 3], DecodeError> {
                let v: Vec<Box<serde_json::value::RawValue>> = serde_json::from_str(raw.get())?;
                if v.len() != 3 {
                    return Err(DecodeError::Field("beam target"));
                }
                Ok([integer(&v[0])?, integer(&v[1])?, integer(&v[2])?])
            })
            .transpose()?;
        let registry = bindings.registry();
        let default = |name: &str| {
            registry
                .default_state(name)
                .ok_or_else(|| DecodeError::Registry(format!("missing spike block {name}")))
        };
        Ok(Self {
            spikes,
            crystal_invulnerable: optional(&object, "crystal_invulnerable")
                .map(|v| serde_json::from_str::<bool>(v.get()))
                .transpose()?
                .unwrap_or(false),
            beam_target,
            obsidian: default("minecraft:obsidian")?,
            air: default("minecraft:air")?,
            iron_bars: default("minecraft:iron_bars")?,
            bedrock: default("minecraft:bedrock")?,
            fire: default("minecraft:fire")?,
            blocks: bindings.tree_blocks()?,
        })
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        // Borrow the configured list instead of cloning it on
        // every chunk placement; only the seed fallback owns.
        let seed_spikes;
        let spikes: &[EndSpike] = if self.spikes.is_empty() {
            seed_spikes = spikes_for_seed(world.world_seed().map_err(query)?);
            &seed_spikes
        } else {
            &self.spikes
        };
        for &spike in spikes {
            if origin[0] >> 4 == spike.center_x >> 4 && origin[2] >> 4 == spike.center_z >> 4 {
                self.place_spike(world, random, spike)?;
            }
        }
        Ok(true)
    }
    fn bars<E>(
        &self,
        north: bool,
        south: bool,
        west: bool,
        east: bool,
    ) -> TreeResult<BlockStateId, E> {
        let mut state = self.iron_bars;
        for (name, value) in [
            ("north", north),
            ("south", south),
            ("west", west),
            ("east", east),
        ] {
            state = self
                .blocks
                .with(state, name, if value { "true" } else { "false" })
                .ok_or(FeatureExecutionError::InvalidState)?;
        }
        Ok(state)
    }
    fn place_spike<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        spike: EndSpike,
    ) -> TreeResult<(), W::Error> {
        // Same domain gate as the Bedrock stamp: decoded
        // spikes are untrusted `i32`s (see
        // `spike_in_stamp_domain`).
        if !spike_in_stamp_domain(&spike) {
            return Ok(());
        }
        let r = spike.radius;
        // betweenClosed starts at y=0, never below the build floor.
        let min_y = world.min_y().map_err(query)?.max(0);
        let (cx, cz) = (spike.center_x, spike.center_z);
        // Run-based layers, as in `bedrock_cells_into`: the
        // domain gate bounds r to 16, so the integer disc
        // test behind `disc_half_width` is exact and identical
        // to the f64 form, and resolving it once per z row
        // drops the per-cell disc compare for every cell of
        // every y layer — plus the scan of the square corners
        // at or below y=65, which are never written. Write
        // order (z, then y, then x), the first-error point and
        // the air carve are unchanged — unlike the Bedrock
        // stamp, air is still written under the cage/cap/fire
        // cells the writes below overwrite, as vanilla does.
        for z in cz - r..=cz + r {
            let disc_half = disc_half_width(r, z - cz);
            for y in min_y..=spike.height + 10 {
                let (runs, count) = spike_layer_runs(cx, r, spike.height, disc_half, y);
                for &(x_start, x_end, obsidian) in &runs[..count] {
                    let state = if obsidian { self.obsidian } else { self.air };
                    for x in x_start..=x_end {
                        write(world, [x, y, z], state, 3)?;
                    }
                }
            }
        }
        if spike.guarded {
            // Lazily filled on first use of each pattern, so a
            // state-resolution error still surfaces at exactly
            // the cage cell that first needs that pattern.
            let mut bars_cache: [Option<BlockStateId>; 16] = [None; 16];
            for dx in -2i32..=2 {
                for dz in -2i32..=2 {
                    for dy in 0..=3 {
                        let x_side = dx.abs() == 2;
                        let z_side = dz.abs() == 2;
                        let top = dy == 3;
                        if x_side || z_side || top {
                            let x_edge = dx == -2 || dx == 2 || top;
                            let z_edge = dz == -2 || dz == 2 || top;
                            let (north, south, west, east) = (
                                x_edge && dz != -2,
                                x_edge && dz != 2,
                                z_edge && dx != -2,
                                z_edge && dx != 2,
                            );
                            let slot = &mut bars_cache[bars_key(north, south, west, east)];
                            let state = match *slot {
                                Some(state) => state,
                                None => {
                                    let state = self.bars(north, south, west, east)?;
                                    *slot = Some(state);
                                    state
                                }
                            };
                            write(world, [cx + dx, spike.height + dy, cz + dz], state, 3)?;
                        }
                    }
                }
            }
        }
        let yaw = random.next_float() * 360.0;
        world
            .spawn_end_crystal(
                [
                    f64::from(cx) + 0.5,
                    f64::from(spike.height + 1),
                    f64::from(cz) + 0.5,
                ],
                yaw,
                self.beam_target,
                self.crystal_invulnerable,
            )
            .map_err(query)?;
        let crystal = [cx, spike.height + 1, cz];
        write(world, tb::offset(crystal, 0, -1, 0), self.bedrock, 3)?;
        // FireBlock.getState above sturdy bedrock is the plain fire default.
        write(world, crystal, self.fire, 3)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spike_layout_is_a_permutation_of_sizes() {
        let spikes = spikes_for_seed(0);
        assert_eq!(spikes.len(), 10);
        let mut heights: Vec<i32> = spikes.iter().map(|s| s.height).collect();
        heights.sort_unstable();
        assert_eq!(heights, (0..10).map(|s| 76 + s * 3).collect::<Vec<_>>());
        assert_eq!(spikes.iter().filter(|s| s.guarded).count(), 2);
        assert_eq!((spikes[0].center_x, spikes[0].center_z), (42, 0));
        // Seed 0: Xoroshiro key 20862, legacy shuffle sizes
        // [7, 5, 2, 6, 0, 9, 1, 3, 8, 4] in placement order.
        assert_eq!(
            spikes.iter().map(|s| s.height).collect::<Vec<_>>(),
            vec![97, 91, 82, 94, 76, 103, 79, 85, 100, 88]
        );
        assert_eq!(spikes_for_seed(0), spikes_for_seed(0));
    }

    #[test]
    fn bedrock_stamp_is_unique_and_capped() {
        let spike = EndSpike {
            center_x: 42,
            center_z: 0,
            radius: 3,
            height: 80,
            guarded: true,
        };
        let cells = bedrock_cells(&spike, -64);
        assert_eq!(cells.len(), 3667);
        let mut positions: Vec<_> = cells.iter().map(|(pos, _)| *pos).collect();
        positions.sort_unstable();
        positions.dedup();
        assert_eq!(positions.len(), cells.len());
        assert!(cells.iter().all(|((_, y, _), _)| *y >= 0));
        assert_eq!(
            cells[cells.len() - 2],
            ((42, 80, 0), "minecraft:bedrock")
        );
        assert_eq!(cells[cells.len() - 1], ((42, 81, 0), "minecraft:fire"));
        // Cage: 3 side layers of 16 + top layer of 25.
        assert_eq!(
            cells
                .iter()
                .filter(|(_, name)| *name == "minecraft:iron_bars")
                .count(),
            73
        );
        let crystal = bedrock_crystal(&spike);
        assert_eq!(crystal.cell, (42, 81, 0));
        assert_eq!(crystal.position, [42.5, 81.0, 0.5]);
        assert!(crystal.guarded);
        assert!(bedrock_in_origin_chunk(&spike, 47, 15));
        assert!(!bedrock_in_origin_chunk(&spike, 48, 0));
    }

    #[test]
    fn bedrock_overlap_last_write_wins() {
        let low = EndSpike {
            center_x: 42,
            center_z: 0,
            radius: 2,
            height: 76,
            guarded: false,
        };
        let high = EndSpike {
            height: 79,
            guarded: true,
            ..low
        };
        // Every low cell is overwritten by the taller spike
        // (its bedrock cap at y=76 becomes obsidian), so the
        // merged stamp is exactly the high stamp, no repeats.
        let cells = bedrock_cells_for_configured(&[low, high], 0, 0);
        assert_eq!(cells, bedrock_cells(&high, 0));
        assert!(cells.contains(&((42, 76, 0), "minecraft:obsidian")));
        // Duplicate crystal cells keep the last spike, in
        // last-write order.
        let crystals = bedrock_crystals_for_configured(&[low, high, low], 0);
        assert_eq!(crystals.len(), 2);
        assert_eq!(crystals[0].cell, (42, 80, 0));
        assert!(crystals[0].guarded);
        assert_eq!(crystals[1].cell, (42, 77, 0));
    }

    #[test]
    fn bedrock_disjoint_stamps_concatenate_without_dedup() {
        // Every seed layout takes the disjoint fast path, and
        // its stamp is exactly the per-spike stamps in ring
        // order (no position can repeat between them).
        for seed in [0, 1, -1, i64::MIN, i64::MAX] {
            let spikes = spikes_for_seed(seed);
            assert!(stamp_squares_disjoint(&spikes), "seed {seed}");
            let expected: Vec<BedrockEndSpikeCell> = spikes
                .iter()
                .flat_map(|spike| bedrock_cells(spike, 0))
                .collect();
            assert_eq!(bedrock_cells_for_seed(seed, 0), expected, "seed {seed}");
        }
        // Trap for the fast path: radius-1 disc squares at
        // x=39..=41 and 43..=45 are disjoint, but the guarded
        // cages reach x=42 from both sides. The cage width
        // must widen the square, or the shared cage column
        // would be emitted twice.
        let caged = |center_x| EndSpike {
            center_x,
            center_z: 0,
            radius: 1,
            height: 80,
            guarded: true,
        };
        let pair = [caged(40), caged(44)];
        assert!(!stamp_squares_disjoint(&pair));
        let cells = bedrock_cells_for_configured(&pair, 0, 0);
        let mut positions: Vec<_> = cells.iter().map(|(pos, _)| *pos).collect();
        positions.sort_unstable();
        positions.dedup();
        assert_eq!(positions.len(), cells.len());
        assert_eq!(
            cells
                .iter()
                .filter(|cell| **cell == ((42, 83, 0), "minecraft:iron_bars"))
                .count(),
            1
        );
    }

    #[test]
    fn bedrock_stamp_refuses_fabricated_spikes() {
        let base = EndSpike {
            center_x: 42,
            center_z: 0,
            radius: 3,
            height: 80,
            guarded: false,
        };
        for bad in [
            EndSpike { radius: -1, ..base },
            EndSpike { radius: 17, ..base },
            EndSpike { height: 118, ..base },
            EndSpike {
                center_x: i32::MAX,
                ..base
            },
        ] {
            assert!(bedrock_cells(&bad, 0).is_empty());
            let crystal = bedrock_crystal(&bad);
            assert_eq!(
                (
                    crystal.position[0].floor() as i32,
                    crystal.position[1].floor() as i32,
                    crystal.position[2].floor() as i32
                ),
                crystal.cell
            );
        }
        assert_eq!(bedrock_crystals_for_seed(0).len(), 10);
        assert!(!bedrock_cells_for_seed(0, 0).is_empty());
        let many = vec![base; 100];
        assert_eq!(
            bedrock_spikes_for_configured(&many, 0).len(),
            BEDROCK_MAX_CONFIGURED_SPIKES
        );
    }

    #[test]
    fn bedrock_crystals_skip_out_of_domain_spikes() {
        // Regression: the stamp and `place_spike` place
        // nothing for an out-of-domain spike, but the crystal
        // list still returned its clamped descriptor, so the
        // Bedrock caller spawned an orphan crystal (at the
        // stamp-box edge for an extreme centre) with no
        // pillar under it.
        let good = EndSpike {
            center_x: 42,
            center_z: 0,
            radius: 3,
            height: 80,
            guarded: false,
        };
        for bad in [
            EndSpike { radius: 17, ..good },
            EndSpike { height: 118, ..good },
            EndSpike {
                center_x: i32::MAX,
                ..good
            },
            EndSpike {
                center_z: i32::MIN,
                ..good
            },
        ] {
            assert!(bedrock_cells(&bad, 0).is_empty(), "{bad:?}");
            assert!(
                bedrock_crystals_for_configured(&[bad], 0).is_empty(),
                "{bad:?}"
            );
        }
        // A trailing out-of-domain spike clamping onto a good
        // spike's crystal cell must not suppress (or replace)
        // the good crystal in the last-write dedup.
        let bad_same_cell = EndSpike {
            radius: 17,
            guarded: true,
            ..good
        };
        assert_eq!(bedrock_crystal(&bad_same_cell).cell, (42, 81, 0));
        let crystals = bedrock_crystals_for_configured(&[good, bad_same_cell], 0);
        assert_eq!(crystals.len(), 1);
        assert_eq!(crystals[0].cell, (42, 81, 0));
        assert!(!crystals[0].guarded);
        // In-domain selection is unchanged.
        assert_eq!(bedrock_crystals_for_configured(&[good], 0).len(), 1);
        assert_eq!(bedrock_crystals_for_seed(0).len(), 10);
    }

    #[test]
    fn place_domain_gate_rejects_overflow_spikes() {
        // Every vanilla seed spike must pass the gate shared
        // by `place_spike` and the Bedrock stamp.
        for seed in [0, 1, -1, i64::MIN, i64::MAX] {
            assert!(
                spikes_for_seed(seed).iter().all(spike_in_stamp_domain),
                "seed {seed}"
            );
        }
        let base = EndSpike {
            center_x: 42,
            center_z: 0,
            radius: 3,
            height: 80,
            guarded: false,
        };
        // Decoded extremes that overflowed `cz - r`,
        // `height + 10` or `r * r` in `place_spike`.
        for bad in [
            EndSpike {
                radius: i32::MAX,
                ..base
            },
            EndSpike {
                radius: i32::MIN,
                ..base
            },
            EndSpike {
                height: i32::MAX,
                ..base
            },
            EndSpike { height: -1, ..base },
            EndSpike {
                center_x: i32::MIN,
                ..base
            },
            EndSpike {
                center_z: i32::MAX,
                ..base
            },
        ] {
            assert!(!spike_in_stamp_domain(&bad), "{bad:?}");
            assert!(bedrock_cells(&bad, 0).is_empty(), "{bad:?}");
        }
        // Domain edges: the guarded cage widens a radius-0
        // spike to half-width 2, so 137 fits the stamp box
        // (137 + 2 < 140) and 138 does not.
        let caged = EndSpike {
            center_x: 137,
            radius: 0,
            height: BEDROCK_MAX_HEIGHT,
            guarded: true,
            ..base
        };
        assert!(spike_in_stamp_domain(&caged));
        assert!(!spike_in_stamp_domain(&EndSpike {
            center_x: 138,
            ..caged
        }));
    }

    #[test]
    fn decode_spikes_requires_vanilla_fields() {
        let parse = |json: &str| {
            let raw: Vec<Object> = serde_json::from_str(json).unwrap();
            decode_spikes(&raw)
        };
        // Full entry, and `guarded` omitted (the one optional
        // field) defaulting to false.
        assert_eq!(
            parse(r#"[{"centerX":42,"centerZ":0,"radius":3,"height":80,"guarded":true}]"#)
                .unwrap(),
            vec![EndSpike {
                center_x: 42,
                center_z: 0,
                radius: 3,
                height: 80,
                guarded: true,
            }]
        );
        assert_eq!(
            parse(r#"[{"centerX":-42,"centerZ":1,"radius":2,"height":76}]"#)
                .unwrap()[0]
                .guarded,
            false
        );
        assert_eq!(parse("[]").unwrap(), Vec::new());
        // Regression: a missing required field used to default
        // to 0, so `{}` fabricated a height-0 spike at the
        // origin instead of failing the config decode.
        for bad in [
            r#"[{}]"#,
            r#"[{"centerZ":0,"radius":3,"height":80}]"#,
            r#"[{"centerX":42,"radius":3,"height":80}]"#,
            r#"[{"centerX":42,"centerZ":0,"height":80}]"#,
            r#"[{"centerX":42,"centerZ":0,"radius":3}]"#,
            r#"[{"centerX":null,"centerZ":0,"radius":3,"height":80}]"#,
            r#"[{"centerX":42,"centerZ":0,"radius":3,"height":80,"guarded":1}]"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        // Regression: decode kept an unbounded configured list
        // (rescanned by `place` per chunk) while the Bedrock
        // stamp truncated to 64, so the paths diverged. The
        // cap now applies before decoding: entries past it —
        // even malformed ones — are dropped, as in
        // `bedrock_spikes_for_configured`.
        let entry = r#"{"centerX":42,"centerZ":0,"radius":3,"height":80}"#;
        let mut many = vec![entry; BEDROCK_MAX_CONFIGURED_SPIKES];
        many.push("{}");
        many.extend(vec![entry; 35]);
        let decoded = parse(&format!("[{}]", many.join(","))).unwrap();
        assert_eq!(decoded.len(), BEDROCK_MAX_CONFIGURED_SPIKES);
        assert!(decoded.iter().all(|s| s.center_x == 42 && s.height == 80));
    }

    #[test]
    fn bars_key_is_unique_per_pattern() {
        // A colliding key would stamp one cage cell with
        // another pattern's iron-bars connection state.
        let mut keys: Vec<usize> = (0..16)
            .map(|bits| {
                bars_key(
                    bits & 1 != 0,
                    bits & 2 != 0,
                    bits & 4 != 0,
                    bits & 8 != 0,
                )
            })
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, (0..16).collect::<Vec<_>>());
    }

    #[test]
    fn disc_columns_cover_the_square_west_to_east() {
        let (xs, side) = disc_columns(42, 2);
        assert_eq!(side, 5);
        assert_eq!(
            &xs[..side],
            &[(40, 4), (41, 1), (42, 0), (43, 1), (44, 4)]
        );
        // Domain edges: radius 0 is the centre column alone,
        // radius 16 fills the whole stack array.
        let (xs, side) = disc_columns(-7, 0);
        assert_eq!(&xs[..side], &[(-7, 0)]);
        let (xs, side) = disc_columns(0, BEDROCK_MAX_RADIUS);
        assert_eq!(side, 33);
        assert_eq!(xs[0], (-16, 256));
        assert_eq!(xs[16], (0, 0));
        assert_eq!(xs[32], (16, 256));
    }

    #[test]
    fn bedrock_run_stamp_matches_naive_per_cell_stamp() {
        // Regression for the run-based stamp: emitting each
        // layer below the cap as air-corner / obsidian-disc
        // runs (with the per-row disc half-width resolved
        // once) must reproduce the naive per-cell stamp
        // exactly — same cells, same order — including the
        // edges the runs could get wrong: radius 0 (disc
        // half-width would widen past the square), heights
        // at/below the y = 65 air-carve floor, a guarded
        // cage wider than the disc square, and a min_y
        // inside or above the spike.
        fn naive(spike: &EndSpike, min_y: i32) -> Vec<BedrockEndSpikeCell> {
            if !spike_in_stamp_domain(spike) {
                return Vec::new();
            }
            let (cx, cz, r, h) = (spike.center_x, spike.center_z, spike.radius, spike.height);
            let mut cells = Vec::new();
            for z in cz - r..=cz + r {
                for y in min_y.max(0)..=h + 10 {
                    for x in cx - r..=cx + r {
                        let (dx, dz, dy) = (x - cx, z - cz, y - h);
                        if y < h && dx * dx + dz * dz <= r * r + 1 {
                            cells.push(((x, y, z), "minecraft:obsidian"));
                        } else if y > 65 {
                            let cap_or_fire = (dy == 0 || dy == 1) && dx == 0 && dz == 0;
                            let cage = spike.guarded
                                && (0..=3).contains(&dy)
                                && dx.abs() <= 2
                                && dz.abs() <= 2
                                && (dx.abs() == 2 || dz.abs() == 2 || dy == 3);
                            if !cap_or_fire && !cage {
                                cells.push(((x, y, z), "minecraft:air"));
                            }
                        }
                    }
                }
            }
            // The floor bounds cage/cap/fire too, not just
            // the disc/air loop above.
            let floor = min_y.max(0);
            if spike.guarded {
                for dx in -2i32..=2 {
                    for dz in -2i32..=2 {
                        for dy in 0..=3 {
                            if h + dy >= floor
                                && (dx.abs() == 2 || dz.abs() == 2 || dy == 3)
                            {
                                cells.push(((cx + dx, h + dy, cz + dz), "minecraft:iron_bars"));
                            }
                        }
                    }
                }
            }
            if h >= floor {
                cells.push(((cx, h, cz), "minecraft:bedrock"));
            }
            if h + 1 >= floor {
                cells.push(((cx, h + 1, cz), "minecraft:fire"));
            }
            cells
        }
        for radius in [0, 1, 2, 3, 4, 5, BEDROCK_MAX_RADIUS] {
            for height in [0, 65, 66, 76, 103] {
                for guarded in [false, true] {
                    for min_y in [-64, 66, 77, 80, 84, 90, 104, 114] {
                        let spike = EndSpike {
                            center_x: 42,
                            center_z: -7,
                            radius,
                            height,
                            guarded,
                        };
                        assert_eq!(
                            bedrock_cells(&spike, min_y),
                            naive(&spike, min_y),
                            "{spike:?} min_y {min_y}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn bedrock_stamp_floor_bounds_cage_cap_and_fire() {
        // Regression: the disc/air loop honoured `min_y` but
        // the cage, bedrock cap and fire were pushed
        // unconditionally, so a floor above the spike top
        // still emitted cells below it (a per-section caller
        // would write them into the wrong section).
        let spike = EndSpike {
            center_x: 42,
            center_z: 0,
            radius: 3,
            height: 80,
            guarded: true,
        };
        // Floor at the fire layer: cap dropped, fire and the
        // cage layers dy 1..=3 kept, nothing below 81.
        let cells = bedrock_cells(&spike, 81);
        assert!(cells.iter().all(|((_, y, _), _)| *y >= 81));
        assert!(!cells.contains(&((42, 80, 0), "minecraft:bedrock")));
        assert!(cells.contains(&((42, 81, 0), "minecraft:fire")));
        assert_eq!(
            cells
                .iter()
                .filter(|(_, name)| *name == "minecraft:iron_bars")
                .count(),
            16 + 16 + 25
        );
        // Floor inside the cage: only dy 2 (ring) and dy 3
        // (top) survive; cap and fire are below it.
        let cells = bedrock_cells(&spike, 82);
        assert!(cells.iter().all(|((_, y, _), _)| *y >= 82));
        assert_eq!(
            cells
                .iter()
                .filter(|(_, name)| *name == "minecraft:iron_bars")
                .count(),
            16 + 25
        );
        // Floor above the air carve (h + 10): empty stamp,
        // even at the extreme.
        assert!(bedrock_cells(&spike, 91).is_empty());
        assert!(bedrock_cells(&spike, i32::MAX).is_empty());
        // The normal floor is unchanged: full cage and cap.
        let cells = bedrock_cells(&spike, 0);
        assert_eq!(
            cells
                .iter()
                .filter(|(_, name)| *name == "minecraft:iron_bars")
                .count(),
            73
        );
        assert_eq!(cells[cells.len() - 2], ((42, 80, 0), "minecraft:bedrock"));
        assert_eq!(cells[cells.len() - 1], ((42, 81, 0), "minecraft:fire"));
    }

    #[test]
    fn bedrock_cell_count_is_exact_and_stamp_allocates_once() {
        // Regression: the reserve guessed side^2 * y_span + 75,
        // over-allocating every layer at or below y=65 and
        // growing the multi-spike Vec through realloc-and-copy
        // steps (seed 0 ended at capacity 70584 for 51309
        // cells). The exact count must match the emitted stamp
        // across the domain edges — radius 0, cage wider than
        // the disc square, heights at/below the air-carve
        // floor, floors inside/above the spike — and the seed
        // stamp must land in one exact allocation.
        for radius in [0, 1, 2, 3, 5, BEDROCK_MAX_RADIUS] {
            for height in [0, 55, 65, 66, 76, 103, BEDROCK_MAX_HEIGHT] {
                for guarded in [false, true] {
                    for min_y in [-64, 0, 66, 77, 90, 104, 114, 128] {
                        let spike = EndSpike {
                            center_x: 42,
                            center_z: -7,
                            radius,
                            height,
                            guarded,
                        };
                        assert_eq!(
                            bedrock_cell_count(&spike, min_y),
                            bedrock_cells(&spike, min_y).len(),
                            "{spike:?} min_y {min_y}"
                        );
                    }
                }
            }
        }
        let out_of_domain = EndSpike {
            center_x: i32::MAX,
            center_z: 0,
            radius: 3,
            height: 80,
            guarded: true,
        };
        assert_eq!(bedrock_cell_count(&out_of_domain, 0), 0);
        for seed in [0, 1, -1] {
            let cells = bedrock_cells_for_seed(seed, 0);
            assert_eq!(cells.capacity(), cells.len(), "seed {seed}");
        }
        let single = bedrock_cells(
            &EndSpike {
                center_x: 42,
                center_z: 0,
                radius: 3,
                height: 80,
                guarded: true,
            },
            0,
        );
        assert_eq!(single.capacity(), single.len());
    }

    #[test]
    fn bedrock_overlap_dedup_streams_identical_spikes() {
        // Regression companion to the streaming dedup: stamps
        // are now generated last-first one at a time instead of
        // collected up front, which must not change last-write
        // order or output — 64 identical configured spikes
        // (the configured cap) still collapse to one stamp.
        let spike = EndSpike {
            center_x: 42,
            center_z: 0,
            radius: 3,
            height: 80,
            guarded: true,
        };
        let many = vec![spike; BEDROCK_MAX_CONFIGURED_SPIKES];
        assert_eq!(
            bedrock_cells_for_configured(&many, 0, 0),
            bedrock_cells(&spike, 0)
        );
        // Offset overlaps in both orders keep the later
        // spike's write at the shared cap cell.
        let taller = EndSpike {
            height: 83,
            ..spike
        };
        let forward = bedrock_cells_for_configured(&[spike, taller], 0, 0);
        assert!(forward.contains(&((42, 80, 0), "minecraft:obsidian")));
        let backward = bedrock_cells_for_configured(&[taller, spike], 0, 0);
        assert!(backward.contains(&((42, 80, 0), "minecraft:bedrock")));
        for cells in [&forward, &backward] {
            let mut positions: Vec<_> = cells.iter().map(|(pos, _)| *pos).collect();
            positions.sort_unstable();
            positions.dedup();
            assert_eq!(positions.len(), cells.len());
        }
    }

    #[test]
    fn spike_layer_runs_match_naive_per_cell_writes() {
        // Regression for the run-based `place_spike`: it was
        // the last write path still scanning the whole square
        // with a per-cell disc compare for every y layer
        // (including the corners at or below y=65, which are
        // never written). Expanding the runs must reproduce
        // the naive per-cell writes exactly — same cells,
        // same order, obsidian vs air — including radius 0
        // (disc half-width would widen past the square),
        // heights at/below the y=65 air-carve floor, and the
        // air still written above the cap under the
        // cage/cap/fire cells.
        for radius in [0, 1, 2, 3, 4, 5, BEDROCK_MAX_RADIUS] {
            for dz in -radius..=radius {
                let disc_half = disc_half_width(radius, dz);
                // The half-width is exactly the disc boundary.
                for dx in -radius..=radius {
                    assert_eq!(
                        dx.abs() <= disc_half,
                        dx * dx + dz * dz <= radius * radius + 1,
                        "r {radius} dx {dx} dz {dz}"
                    );
                }
                for height in [0, 55, 65, 66, 76, 103, BEDROCK_MAX_HEIGHT] {
                    for y in 0..=height + 10 {
                        let (runs, count) = spike_layer_runs(42, radius, height, disc_half, y);
                        let expanded: Vec<(i32, bool)> = runs[..count]
                            .iter()
                            .flat_map(|&(start, end, obsidian)| {
                                (start..=end).map(move |x| (x, obsidian))
                            })
                            .collect();
                        let naive: Vec<(i32, bool)> = (42 - radius..=42 + radius)
                            .filter_map(|x| {
                                let dx = x - 42;
                                if y < height && dx * dx + dz * dz <= radius * radius + 1 {
                                    Some((x, true))
                                } else if y > 65 {
                                    Some((x, false))
                                } else {
                                    None
                                }
                            })
                            .collect();
                        assert_eq!(
                            expanded, naive,
                            "r {radius} dz {dz} h {height} y {y}"
                        );
                    }
                }
            }
        }
    }
}
