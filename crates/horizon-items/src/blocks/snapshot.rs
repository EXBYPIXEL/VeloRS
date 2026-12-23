//! A disposable snapshot of the decoded [`BlockFacts`] in the game folder's
//! cache (`horizon_world::level::data::snapshots`, beside the behaviour and
//! registry snapshots), so a later start skips parsing `gameplay-facts.json`
//! and `block-behaviours.json`.
//!
//! The key holds this snapshot's format version ([`VERSION`]), the block
//! sources' digest and the registry — no build hash (see
//! `horizon_world::level::data::snapshots`), so loader or layout changes must
//! bump `VERSION`. The fluid columns are not kept:
//! they depend on the mod fluids registered at the time, and are read again
//! from each state on restore. Any miss, mismatch or error falls back to the
//! source loader.
use super::{BlockFacts, Fluid, RenderShape, SignTextDefaults, Sounds, StateFacts};
use horizon_world::{
    level::{data::snapshots, removal::BreakExperience},
    registry::{BlockRegistry, BlockStateId},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io,
    path::Path,
    sync::Arc,
};

const MAGIC: &[u8; 8] = b"HZFACTS\0";
const VERSION: u32 = 2;
const FILE_NAME: &str = "block-facts-v2.bin";
const LABEL: &str = "horizon block facts 2";

#[derive(Serialize, Deserialize)]
struct Snapshot {
    /// Every name, item and sound id, and every class name.
    strings: Vec<String>,
    /// Class chains, as indices into `strings`.
    chains: Vec<Vec<u32>>,
    /// Outline and edge boxes.
    shapes: Vec<Vec<[f64; 6]>>,
    states: Vec<State>,
    air: u32,
    woods: Vec<(u32, u32)>,
    sign_texts: Vec<(u32, u8, bool)>,
    /// (block, kind 0 uniform / 1 constant / 2 spawner, a, b).
    experience: Vec<(u32, u8, i32, i32)>,
}

#[derive(Serialize, Deserialize)]
struct State {
    name: u32,
    emission: u8,
    dampening: u8,
    /// [`StateFacts`]' booleans, one bit each in [`BOOLS`] order.
    bools: u16,
    hardness: f32,
    render_shape: u8,
    friction: f32,
    explosion_resistance: f32,
    item: u32,
    pick_item: u32,
    volume: f32,
    pitch: f32,
    /// break, step, place, hit, fall.
    sounds: [u32; 5],
    sturdy_full: u8,
    classes: u32,
    outline: u32,
    outline_edges: u32,
    map_color: u8,
}

/// The booleans a state keeps, in bit order (fluid ones excluded).
const BOOLS: usize = 14;
fn bools(state: &StateFacts) -> [bool; BOOLS] {
    [
        state.dynamic_light,
        state.skylight_down,
        state.shape_occlusion,
        state.can_occlude,
        state.solid_render,
        state.requires_tool,
        state.replaceable,
        state.random_ticks,
        state.block_entity,
        state.destroy_overlay,
        state.full_collision,
        state.random_offset,
        state.outline_offset,
        state.legacy_solid,
    ]
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn finite(values: impl IntoIterator<Item = f32>) -> bool {
    values.into_iter().all(f32::is_finite)
}

#[derive(Default)]
struct Capture<'a> {
    strings: Vec<String>,
    string_ids: HashMap<&'a str, u32>,
    chains: Vec<Vec<u32>>,
    chain_ids: HashMap<*const [Arc<str>], u32>,
    shapes: Vec<Vec<[f64; 6]>>,
    shape_ids: HashMap<*const [[f64; 6]], u32>,
}
impl<'a> Capture<'a> {
    fn string(&mut self, text: &'a str) -> u32 {
        *self.string_ids.entry(text).or_insert_with(|| {
            self.strings.push(text.to_owned());
            (self.strings.len() - 1) as u32
        })
    }
    fn chain(&mut self, chain: &'a Arc<[Arc<str>]>) -> u32 {
        if let Some(&id) = self.chain_ids.get(&Arc::as_ptr(chain)) {
            return id;
        }
        let ids = chain.iter().map(|class| self.string(class)).collect();
        self.chains.push(ids);
        let id = (self.chains.len() - 1) as u32;
        self.chain_ids.insert(Arc::as_ptr(chain), id);
        id
    }
    fn shape(&mut self, shape: &Arc<[[f64; 6]]>) -> u32 {
        *self.shape_ids.entry(Arc::as_ptr(shape)).or_insert_with(|| {
            self.shapes.push(shape.to_vec());
            (self.shapes.len() - 1) as u32
        })
    }
}

impl Snapshot {
    fn capture(facts: &BlockFacts) -> Self {
        let mut c = Capture::default();
        let states = facts
            .states
            .iter()
            .map(|s| State {
                name: c.string(&s.name),
                emission: s.emission,
                dampening: s.dampening,
                bools: bools(s)
                    .iter()
                    .enumerate()
                    .fold(0, |bits, (i, &on)| bits | (u16::from(on) << i)),
                hardness: s.hardness,
                render_shape: match s.render_shape {
                    RenderShape::Model => 0,
                    RenderShape::Invisible => 1,
                    RenderShape::Animated => 2,
                },
                friction: s.friction,
                explosion_resistance: s.explosion_resistance,
                item: c.string(&s.item),
                pick_item: c.string(&s.pick_item),
                volume: s.sounds.volume,
                pitch: s.sounds.pitch,
                sounds: [
                    c.string(&s.sounds.break_sound),
                    c.string(&s.sounds.step),
                    c.string(&s.sounds.place),
                    c.string(&s.sounds.hit),
                    c.string(&s.sounds.fall),
                ],
                sturdy_full: s.sturdy_full,
                classes: c.chain(&s.classes),
                outline: c.shape(&s.outline),
                outline_edges: c.shape(&s.outline_edges),
                map_color: s.map_color,
            })
            .collect();
        let mut woods: Vec<_> = facts
            .woods
            .iter()
            .map(|(block, wood)| (c.string(block), c.string(wood)))
            .collect();
        woods.sort_unstable();
        let mut sign_texts: Vec<_> = facts
            .sign_texts
            .iter()
            .map(|(block, text)| (c.string(block), text.color, text.glowing))
            .collect();
        sign_texts.sort_unstable();
        let mut experience: Vec<_> = facts
            .experience
            .iter()
            .map(|(block, kind)| {
                let (k, a, b) = match *kind {
                    BreakExperience::Uniform(min, max) => (0, min, max),
                    BreakExperience::Constant(value) => (1, value, 0),
                    BreakExperience::Spawner => (2, 0, 0),
                };
                (c.string(block), k, a, b)
            })
            .collect();
        experience.sort_unstable();
        Snapshot {
            strings: c.strings,
            chains: c.chains,
            shapes: c.shapes,
            states,
            air: facts.air.0,
            woods,
            sign_texts,
            experience,
        }
    }

    fn restore(self, registry: &BlockRegistry) -> io::Result<BlockFacts> {
        if self.states.len() != registry.len() {
            return Err(invalid("block facts snapshot does not match the registry"));
        }
        let strings: Vec<Arc<str>> = self.strings.iter().map(|s| Arc::from(s.as_str())).collect();
        let string = |id: u32| {
            strings
                .get(id as usize)
                .cloned()
                .ok_or_else(|| invalid("bad string in block facts snapshot"))
        };
        let chains = self
            .chains
            .iter()
            .map(|chain| chain.iter().map(|&id| string(id)).collect())
            .collect::<io::Result<Vec<Arc<[Arc<str>]>>>>()?;
        if self
            .shapes
            .iter()
            .flatten()
            .flatten()
            .any(|value| !value.is_finite())
        {
            return Err(invalid("non-finite shape in block facts snapshot"));
        }
        let shapes: Vec<Arc<[[f64; 6]]>> = self.shapes.into_iter().map(Arc::from).collect();
        let shape = |id: u32| {
            shapes
                .get(id as usize)
                .cloned()
                .ok_or_else(|| invalid("bad shape in block facts snapshot"))
        };
        let mut states = Vec::with_capacity(self.states.len());
        for (index, s) in self.states.into_iter().enumerate() {
            let state = registry
                .state(BlockStateId(index as u32))
                .ok_or_else(|| invalid("missing registry state"))?;
            let name = string(s.name)?;
            if *name != *state.name {
                return Err(invalid("block facts snapshot does not match the registry"));
            }
            if s.bools >> BOOLS != 0
                || s.sturdy_full > 63
                || !finite([
                    s.hardness,
                    s.friction,
                    s.explosion_resistance,
                    s.volume,
                    s.pitch,
                ])
            {
                return Err(invalid("bad state values in block facts snapshot"));
            }
            let bit = |i: usize| s.bools & (1 << i) != 0;
            let (fluid, fluid_level, fluid_falling): (Fluid, u8, bool) = super::fluid_of(state);
            let [break_sound, step, place, hit, fall] = s.sounds;
            states.push(StateFacts {
                name,
                emission: s.emission,
                dynamic_light: bit(0),
                dampening: s.dampening,
                skylight_down: bit(1),
                shape_occlusion: bit(2),
                can_occlude: bit(3),
                solid_render: bit(4),
                hardness: s.hardness,
                requires_tool: bit(5),
                replaceable: bit(6),
                random_ticks: bit(7),
                block_entity: bit(8),
                render_shape: match s.render_shape {
                    0 => RenderShape::Model,
                    1 => RenderShape::Invisible,
                    2 => RenderShape::Animated,
                    _ => return Err(invalid("bad render shape in block facts snapshot")),
                },
                destroy_overlay: bit(9),
                full_collision: bit(10),
                friction: s.friction,
                explosion_resistance: s.explosion_resistance,
                item: string(s.item)?,
                pick_item: string(s.pick_item)?,
                sounds: Sounds {
                    volume: s.volume,
                    pitch: s.pitch,
                    break_sound: string(break_sound)?,
                    step: string(step)?,
                    place: string(place)?,
                    hit: string(hit)?,
                    fall: string(fall)?,
                },
                fluid,
                fluid_level,
                fluid_falling,
                waterlogged: super::is_waterlogged(state),
                random_offset: bit(11),
                outline_offset: bit(12),
                legacy_solid: bit(13),
                sturdy_full: s.sturdy_full,
                classes: chains
                    .get(s.classes as usize)
                    .cloned()
                    .ok_or_else(|| invalid("bad class chain in block facts snapshot"))?,
                outline: shape(s.outline)?,
                outline_edges: shape(s.outline_edges)?,
                map_color: s.map_color,
            });
        }
        // The stored air must be the registry's air: an out-of-range or
        // mismatched id would otherwise panic in `BlockFacts::get`.
        let air = registry
            .default_state("minecraft:air")
            .ok_or_else(|| invalid("missing air in block facts snapshot"))?;
        if air.0 != self.air {
            return Err(invalid(
                "block facts snapshot air does not match the registry",
            ));
        }
        // Fresh `Arc`s, as the source loader makes them. Duplicate keys are
        // corruption, not a last-wins update: capture starts from maps.
        let fresh = |id: u32| string(id).map(|text| Arc::<str>::from(&*text));
        let mut woods = HashMap::with_capacity(self.woods.len());
        for (block, wood) in self.woods {
            if woods.insert(fresh(block)?, fresh(wood)?).is_some() {
                return Err(invalid("duplicate wood in block facts snapshot"));
            }
        }
        let mut sign_texts = HashMap::with_capacity(self.sign_texts.len());
        for (block, color, glowing) in self.sign_texts {
            if sign_texts
                .insert(fresh(block)?, SignTextDefaults { color, glowing })
                .is_some()
            {
                return Err(invalid("duplicate sign text in block facts snapshot"));
            }
        }
        let mut experience = HashMap::with_capacity(self.experience.len());
        for (block, kind, a, b) in self.experience {
            let kind = match kind {
                0 if b
                    .checked_sub(a)
                    .is_some_and(|span| (0..i32::MAX).contains(&span)) =>
                {
                    BreakExperience::Uniform(a, b)
                }
                1 if b == 0 => BreakExperience::Constant(a),
                2 if a == 0 && b == 0 => BreakExperience::Spawner,
                _ => return Err(invalid("bad experience in block facts snapshot")),
            };
            if experience.insert(fresh(block)?, kind).is_some() {
                return Err(invalid("duplicate experience in block facts snapshot"));
            }
        }
        Ok(BlockFacts {
            states,
            air: BlockStateId(self.air),
            woods,
            sign_texts,
            experience,
        })
    }
}

fn fingerprint(registry: &BlockRegistry, root: &Path) -> io::Result<[u8; 32]> {
    snapshots::fingerprint(LABEL, VERSION, registry, root)
}

pub(super) fn load_in(dir: &Path, root: &Path, registry: &BlockRegistry) -> Option<BlockFacts> {
    let expanded = snapshots::read(dir, FILE_NAME, MAGIC, VERSION, || {
        fingerprint(registry, root)
    })?;
    let snapshot: Snapshot = postcard::from_bytes(&expanded).ok()?;
    snapshot.restore(registry).ok()
}

#[cfg(test)]
fn store_in(
    dir: &Path,
    root: &Path,
    registry: &BlockRegistry,
    facts: &BlockFacts,
    stamps_before: &snapshots::SourceStamps,
) -> io::Result<()> {
    let snapshot = capture(registry, facts)?;
    write_checked(dir, root, registry, &snapshot, stamps_before)
}

/// The background form of the store: the capture, the key (a hash of
/// the sources and `registry`) and the stamps recheck run here, on the
/// loader thread — the Bedrock facts loader's registry is not
/// `'static`, so it cannot move to the writer thread — and the
/// serialization, compression and write run on a thread of their own,
/// counted by `horizon_core::background_writes::spawn` so the
/// shutdown waits drain it. The write is atomic: a process that ends
/// first leaves the previous snapshot, or none. `stamps_before` was
/// taken before `facts` were loaded: if the sources changed since
/// (rechecked after the key is computed, so a change during the
/// hashing itself also skips the write), the key would describe other
/// bytes than the facts came from, so nothing is written and the next
/// start loads from the sources.
pub(super) fn store_in_background(
    dir: &Path,
    root: &Path,
    registry: &BlockRegistry,
    facts: &BlockFacts,
    stamps_before: &snapshots::SourceStamps,
) -> io::Result<()> {
    let snapshot = capture(registry, facts)?;
    let fingerprint = fingerprint(registry, root)?;
    if snapshots::source_stamps(root)? != *stamps_before {
        return Err(invalid("block sources changed during load"));
    }
    let dir = dir.to_owned();
    horizon_core::background_writes::spawn("block-facts-snapshot", move || {
        if let Err(error) = write(&dir, &fingerprint, &snapshot) {
            log::debug!("block facts snapshot not written: {error}");
        }
    })
    .map(|_handle| ())
}

/// Block until every background snapshot write started so far has finished
/// (successfully or not). Test-only: no production path calls this (the
/// shutdown paths drain through `wait_idle_or_report` directly), and
/// `horizon_core::background_writes::wait_until_idle` is module-private
/// for the same reason, so this drains through the bounded public form
/// and reopens the seal it sets, leaving later writes threaded.
#[cfg(test)]
pub(super) fn wait_for_writes() {
    // Single owner: `horizon_core::background_writes` counts this writer
    // (and the worldgen block-table writer) via `spawn` above, so waiting
    // here also covers that write; there is no local tracker any more.
    let left = horizon_core::background_writes::wait_idle_or_report(
        std::time::Duration::from_secs(60),
    );
    horizon_core::background_writes::reopen();
    assert_eq!(left, None, "background snapshot writes did not land");
}

/// Write `snapshot` under its key, unless the block sources changed since
/// `stamps_before` (taken before the facts were loaded). The stamps are
/// rechecked after the key is computed, so a change during the hashing
/// itself also skips the write; the window after the check cannot matter,
/// because the key is already fixed by then.
fn write_checked(
    dir: &Path,
    root: &Path,
    registry: &BlockRegistry,
    snapshot: &Snapshot,
    stamps_before: &snapshots::SourceStamps,
) -> io::Result<()> {
    let fingerprint = fingerprint(registry, root)?;
    if snapshots::source_stamps(root)? != *stamps_before {
        return Err(invalid("block sources changed during load"));
    }
    write(dir, &fingerprint, snapshot)
}

fn capture(registry: &BlockRegistry, facts: &BlockFacts) -> io::Result<Snapshot> {
    if facts.states.len() != registry.len()
        || registry.default_state("minecraft:air") != Some(facts.air)
    {
        return Err(invalid("block facts do not match the registry"));
    }
    // Never write a snapshot restore would reject (or, worse, one whose
    // state order silently belongs to another registry): identity is the
    // registry index, exactly as restore checks it.
    for (index, state) in facts.states.iter().enumerate() {
        let registered = registry
            .state(BlockStateId(index as u32))
            .ok_or_else(|| invalid("missing registry state"))?;
        if &*state.name != registered.name.as_str()
            || state.sturdy_full > 63
            || !finite([
                state.hardness,
                state.friction,
                state.explosion_resistance,
                state.sounds.volume,
                state.sounds.pitch,
            ])
            || state
                .outline
                .iter()
                .chain(state.outline_edges.iter())
                .flatten()
                .any(|value| !value.is_finite())
        {
            return Err(invalid("block facts do not match the registry"));
        }
    }
    Ok(Snapshot::capture(facts))
}

fn write(dir: &Path, fingerprint: &[u8; 32], snapshot: &Snapshot) -> io::Result<()> {
    let serialized = postcard::to_allocvec(snapshot).map_err(|e| invalid(&e.to_string()))?;
    snapshots::write(dir, FILE_NAME, MAGIC, VERSION, fingerprint, &serialized)
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod tests;
