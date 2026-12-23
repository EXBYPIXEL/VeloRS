//! Climbing: Horizon `LivingEntity.onClimbable` harmonized to Bedrock.
//!
//! Live production surface is the name boundary at the bottom:
//! `bedrock_on_climbable` (player physics + movement statistics in
//! `src/player.rs`) and `bedrock_is_climbable_block` (player seam,
//! `movement_emission`, `registry_fall_ray`). The registry/trait side
//! above it (`ClimbingRegistry`, `ClimbingWorld`, `on_climbable`) has
//! no production caller in this tree yet -- only this file's tests --
//! so it is not wired/live; it stays `pub` as the Horizon-shaped API
//! the name boundary mirrors, not as a claim of use. Neither
//! boundary models Horizon's powder-snow arm (climbable only for
//! an entity that can walk on powder snow, e.g. leather boots):
//! no signature here carries that equipment fact, so this file
//! never answers it and a caller needing it must supply it.
use crate::{
    compression::invalid,
    registry::{BlockRegistry, BlockStateId},
};
use horizon_core::position::BlockPos;
use std::{collections::BTreeSet, fmt, io};
/// Packed per-`BlockStateId` climbing facts (1 byte/state so the whole table fits in L1 cache):
/// - bit 0: `#minecraft:climbable`
/// - bit 1: `#minecraft:can_glide_through`
/// - bits 2..=4: open trapdoor facing (`0 = none`, `1..=4 = north/south/west/east`)
/// - bits 5..=7: ladder facing (`0 = none`, `1..=4 = north/south/west/east`)
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClimbingState(u8);

impl ClimbingState {
    pub const EMPTY: Self = Self(0);

    const CLIMBABLE: u8 = 1 << 0;
    const GLIDE_THROUGH: u8 = 1 << 1;
    const TRAPDOOR_SHIFT: u8 = 2;
    const LADDER_SHIFT: u8 = 5;
    const FACING_MASK: u8 = 0x07;

    #[inline]
    fn new(
        climbable: bool,
        glide_through: bool,
        open_trapdoor: Option<u8>,
        ladder: Option<u8>,
    ) -> Self {
        let mut bits = 0u8;
        if climbable {
            bits |= Self::CLIMBABLE;
        }
        if glide_through {
            bits |= Self::GLIDE_THROUGH;
        }
        // Release builds too: an out-of-range facing must pack as
        // `none`, never overflow into the neighbouring field's bits
        // (a debug_assert alone let facing 7 corrupt the ladder bits).
        if let Some(facing) = open_trapdoor.filter(|f| *f < 4) {
            bits |= (facing + 1) << Self::TRAPDOOR_SHIFT;
        }
        if let Some(facing) = ladder.filter(|f| *f < 4) {
            bits |= (facing + 1) << Self::LADDER_SHIFT;
        }
        Self(bits)
    }

    #[inline]
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[inline]
    pub fn is_climbable(self) -> bool {
        self.0 & Self::CLIMBABLE != 0
    }

    #[inline]
    pub fn is_glide_through(self) -> bool {
        self.0 & Self::GLIDE_THROUGH != 0
    }

    #[inline]
    pub fn open_trapdoor_facing(self) -> Option<u8> {
        let encoded = (self.0 >> Self::TRAPDOOR_SHIFT) & Self::FACING_MASK;
        encoded.checked_sub(1)
    }

    #[inline]
    pub fn ladder_facing(self) -> Option<u8> {
        let encoded = (self.0 >> Self::LADDER_SHIFT) & Self::FACING_MASK;
        encoded.checked_sub(1)
    }
}

fn horizontal_facing(value: Option<&str>) -> Option<u8> {
    match value {
        Some("north") => Some(0),
        Some("south") => Some(1),
        Some("west") => Some(2),
        Some("east") => Some(3),
        _ => None,
    }
}
pub struct ClimbingRegistry<'r> {
    registry: &'r BlockRegistry,
    states: Vec<ClimbingState>,
}
impl<'r> ClimbingRegistry<'r> {
    /// `trapdoors` holds `TrapDoorBlock` block names (or tag entries standing in for them); any
    /// entry without a valid `facing` and `open` property is skipped rather than treated as an
    /// error. Rebuild this immutable snapshot when `#minecraft:climbable` or
    /// `#minecraft:can_glide_through` reloads.
    pub fn new(
        registry: &'r BlockRegistry,
        trapdoors: &BTreeSet<String>,
        climbable: &BTreeSet<String>,
        glide_through: &BTreeSet<String>,
    ) -> io::Result<Self> {
        for names in [trapdoors, climbable, glide_through] {
            if names.iter().any(|n| registry.default_state(n).is_none()) {
                return Err(invalid("unknown climbing block member"));
            }
        }
        let mut states = Vec::with_capacity(registry.len());
        for i in 0..registry.len() {
            let s = registry.state(BlockStateId(i as u32)).unwrap();
            let facing = horizontal_facing(s.properties.get("facing").map(String::as_str));
            // Vanilla tests `instanceof TrapDoorBlock`; the tag only stands in for it. A mod can
            // list blocks that are not trapdoors (no `open` or `facing`): those never climb.
            let open_trapdoor = if trapdoors.contains(&s.name) {
                match (facing, s.properties.get("open").map(String::as_str)) {
                    (Some(f), Some("true")) => Some(f),
                    _ => None,
                }
            } else {
                None
            };
            let ladder = if s.name == "minecraft:ladder" {
                Some(facing.ok_or_else(|| invalid("invalid climbing facing"))?)
            } else {
                None
            };
            states.push(ClimbingState::new(
                climbable.contains(&s.name),
                glide_through.contains(&s.name),
                open_trapdoor,
                ladder,
            ));
        }
        Ok(Self { registry, states })
    }
    pub fn registry(&self) -> &'r BlockRegistry {
        self.registry
    }
    #[inline]
    pub fn get(&self, id: BlockStateId) -> Option<ClimbingState> {
        self.states.get(id.0 as usize).copied()
    }
    #[inline]
    fn state(&self, id: BlockStateId) -> io::Result<ClimbingState> {
        self.get(id)
            .ok_or_else(|| invalid("climbing state outside registry"))
    }
    #[inline]
    pub fn is_climbable_tag(&self, id: BlockStateId) -> io::Result<bool> {
        Ok(self.state(id)?.is_climbable())
    }
}
pub trait ClimbingWorld {
    type Error;
    fn is_spectator(&mut self) -> Result<bool, Self::Error>;
    fn block_position(&mut self) -> Result<BlockPos, Self::Error>;
    fn in_block_state(&mut self) -> Result<BlockStateId, Self::Error>;
    fn is_fall_flying(&mut self) -> Result<bool, Self::Error>;
    fn block_state(&mut self, position: BlockPos) -> Result<BlockStateId, Self::Error>;
    fn set_last_climbable_position(&mut self, position: BlockPos);
    /// `IBlockExtension.isLadder` for the block `state` at `position` the entity stands in, once
    /// the `#minecraft:climbable` tag answered `tagged`: the answer to use. The default keeps it.
    fn adjust_ladder(&mut self, _position: BlockPos, _state: BlockStateId, tagged: bool) -> bool {
        tagged
    }
    /// `IBlockExtension.makesOpenTrapdoorAboveClimbable` for the block `state` at `position`
    /// under the open trapdoor `trapdoor` the entity stands in, once vanilla answered `ladder` (a
    /// ladder facing the trapdoor's way): the answer to use. The default keeps it.
    fn adjust_trapdoor_ladder(
        &mut self,
        _position: BlockPos,
        _state: BlockStateId,
        _trapdoor: BlockStateId,
        ladder: bool,
    ) -> bool {
        ladder
    }
}
#[derive(Debug)]
pub enum ClimbingError<E> {
    Data(io::Error),
    World(E),
}
impl<E: fmt::Display> fmt::Display for ClimbingError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Data(e) => e.fmt(f),
            Self::World(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for ClimbingError<E> {}
/// Failed/negative queries retain the existing last-climbable position. Only a
/// positive result overwrites it, using the position captured before state reads.
pub fn on_climbable<W: ClimbingWorld>(
    world: &mut W,
    registry: &ClimbingRegistry<'_>,
) -> Result<bool, ClimbingError<W::Error>> {
    use ClimbingError::{Data, World};
    if world.is_spectator().map_err(World)? {
        return Ok(false);
    }
    let position = world.block_position().map_err(World)?;
    let in_state = world.in_block_state().map_err(World)?;
    let state = registry.state(in_state).map_err(Data)?;
    if world.is_fall_flying().map_err(World)? && state.is_glide_through() {
        return Ok(false);
    }
    let climbable = if world.adjust_ladder(position, in_state, state.is_climbable()) {
        true
    } else if let Some(facing) = state.open_trapdoor_facing() {
        let below = BlockPos::new(position.x, position.y.wrapping_sub(1), position.z);
        let below_state = world.block_state(below).map_err(World)?;
        let ladder = registry.state(below_state).map_err(Data)?.ladder_facing() == Some(facing);
        world.adjust_trapdoor_ladder(below, below_state, in_state, ladder)
    } else {
        false
    };
    if climbable {
        world.set_last_climbable_position(position);
    }
    Ok(climbable)
}
/// Bedrock name boundary for the production caller, which carries
/// block names with embedded `[prop=value]` state instead of
/// registry ids. Same order as `on_climbable` above (Horizon
/// `LivingEntity.onClimbable`): spectator never climbs, then the
/// `#minecraft:climbable` tag, then an open trapdoor over a ladder
/// facing the same way. The glide-through arm has no Bedrock name
/// owner here: the caller already gates flight, and a glide-through
/// cell that is neither tagged nor a trapdoor answers false either
/// way, so no name set is guessed for it.
// Short name of a vanilla cell, or `None` for a foreign
// namespace: `#minecraft:climbable` and the trapdoor rule are
// vanilla identities, so an addon `foo:ladder` /
// `foo:oak_trapdoor` sharing the short name must not climb
// (the same gate `registry_fall_ray::bedrock_bare` applies;
// without it here, player physics/collision and movement
// emission leaked the addon block through this owner).
// Bare and `minecraft:` spellings (any ASCII case) keep
// answering, as the production callers carry both.
fn bedrock_short(name: &str) -> Option<&str> {
    let base = name.split('[').next().unwrap_or(name).trim();
    match base.split_once(':') {
        Some((namespace, short)) if namespace.trim().eq_ignore_ascii_case("minecraft") => {
            Some(short)
        }
        Some(_) => None,
        None => Some(base),
    }
}

/// The well-formed state suffix of a Bedrock name: `Some(None)`
/// for no suffix, `Some(Some(inner))` for one whole `[...]`,
/// `None` for a malformed suffix (fail closed, below).
fn bedrock_state_suffix(name: &str) -> Option<Option<&str>> {
    let Some((_, rest)) = name.trim_end().split_once('[') else {
        return Some(None);
    };
    bedrock_state_inner(rest).map(Some)
}

fn bedrock_state_inner(rest: &str) -> Option<&str> {
    // The state suffix must be one whole `[...]` at the end of
    // the name (the `interaction_shapes` malformed-state rule):
    // reading up to the first `]` let an unterminated
    // `oak_trapdoor[direction=2,open_bit=1`, trailing garbage
    // after the bracket, or a second bracket group climb on
    // state that is not a well-formed spelling of the block,
    // while the player collision seam read the same names as
    // closed. A pair written after `]` (`,direction=2`) is
    // trailing garbage by the same rule, never block state.
    let rest = rest.strip_suffix(']')?;
    if rest.contains('[') || rest.contains(']') {
        return None;
    }
    // Same key tolerance as the player collision seam
    // (`prop_key_eq`): surrounding space, a `minecraft:`
    // namespace prefix and ASCII case do not change the
    // state key. Any other namespace is a different key:
    // stripping it here made `custom:direction=2` climb
    // while collision/translator ignored that state.
    fn normalized(k: &str) -> &str {
        let k = k.trim();
        match k.get(..10) {
            Some(prefix) if prefix.eq_ignore_ascii_case("minecraft:") => k[10..].trim(),
            _ => k,
        }
    }
    // A segment that is not `key=value` (an empty segment from
    // a doubled/trailing comma, a bare key, an empty key or
    // value) is malformed state, not a pair to skip (the
    // `interaction_shapes` rule): skipping it let
    // `direction=2,,open_bit=1` climb, and an empty canonical
    // value (`direction=,facing=north`) fell back to the
    // mirror as if the canonical state were merely missing.
    // The whole suffix fails closed; an empty suffix is
    // simply no state.
    // A pair is one `key=value` token in both spellings (the
    // `interaction_shapes` rule): whitespace inside a token or a
    // second `=` in the value is malformed syntax, not an unknown
    // state -- skipping the shape check let
    // `ladder[foo=bar=baz]` / `ladder[foo=bar baz]` climb on state
    // that owner rejects. Namespaced keys/values, signed and
    // decimal numbers stay legal tokens.
    // Bytes, not `chars()`: every legal token byte is ASCII, so
    // a non-ASCII character fails either way (all its UTF-8
    // bytes are >= 0x80) and the per-tick validation skips the
    // UTF-8 decode.
    let token = |t: &str| {
        !t.is_empty()
            && t.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'+' | b'.' | b':'))
    };
    if !rest.trim().is_empty() {
        for pair in rest.split(',') {
            match pair.split_once('=') {
                Some((k, v)) if token(normalized(k)) && token(v.trim()) => {}
                _ => return None,
            }
        }
    }
    let pairs = || rest.split(',').filter_map(|pair| pair.split_once('='));
    // A key repeated with a different value is a
    // self-contradictory state with no canonical winner
    // (the `interaction_shapes` rule): taking the first
    // spelling made `direction=2,direction=0` climb over a
    // north ladder while the reversed pair did not, and
    // answering `None` for that key alone would let a
    // stale `facing=`/`open=` mirror resurrect it, so the
    // whole suffix fails closed. A repeat with the same
    // value is redundant, not contradictory -- including
    // the two spellings of one value this file itself
    // reads (`direction=2`/`direction=north`,
    // `facing_direction=2`/`facing_direction=north`,
    // `open_bit=1`/`open_bit=true`): comparing spellings
    // alone failed those closed while the same direction
    // written twice in one spelling climbed.
    fn same_value(key: &str, seen: &str, value: &str) -> bool {
        if seen.eq_ignore_ascii_case(value) {
            return true;
        }
        // Facing code of one spelling of `key`, in the same
        // mapping `bedrock_facing_spelling` reads below.
        let code = |v: &str| -> Option<u8> {
            let word = ["north", "south", "west", "east"]
                .iter()
                .position(|w| v.eq_ignore_ascii_case(w))
                .map(|i| i as u8);
            match key {
                k if k.eq_ignore_ascii_case("direction") => match v {
                    "2" => Some(0),
                    "0" => Some(1),
                    "1" => Some(2),
                    "3" => Some(3),
                    _ => word,
                },
                k if k.eq_ignore_ascii_case("facing_direction") => match v {
                    "2" => Some(0),
                    "3" => Some(1),
                    "4" => Some(2),
                    "5" => Some(3),
                    _ => word,
                },
                _ => None,
            }
        };
        if let (Some(a), Some(b)) = (code(seen), code(value)) {
            return a == b;
        }
        let boolean = |v: &str| match v {
            v if v.eq_ignore_ascii_case("1") || v.eq_ignore_ascii_case("true") => Some(true),
            v if v.eq_ignore_ascii_case("0") || v.eq_ignore_ascii_case("false") => Some(false),
            _ => None,
        };
        (key.eq_ignore_ascii_case("open") || key.eq_ignore_ascii_case("open_bit"))
            && boolean(seen).is_some()
            && boolean(seen) == boolean(value)
    }
    // Collect the pairs once (normalized key + trimmed
    // value) instead of re-splitting `rest` and
    // re-normalizing every seen key for each comparison:
    // the rescan made validation cubic in the pair count
    // on the per-tick path. Sixteen pairs cover every
    // real suffix; a wider one falls back to the rescan,
    // answering identically. A single pair cannot repeat.
    if !rest.contains(',') {
        return Some(rest);
    }
    const SEEN_CAP: usize = 16;
    let mut seen = [("", ""); SEEN_CAP];
    let mut count = 0usize;
    let mut overflow = false;
    for (k, v) in pairs() {
        if count == SEEN_CAP {
            overflow = true;
            break;
        }
        seen[count] = (normalized(k), v.trim());
        count += 1;
    }
    if overflow {
        for (i, (k, v)) in pairs().enumerate() {
            for (seen_k, seen_v) in pairs().take(i) {
                if normalized(seen_k).eq_ignore_ascii_case(normalized(k))
                    && !same_value(normalized(k), seen_v.trim(), v.trim())
                {
                    return None;
                }
            }
        }
    } else {
        for i in 0..count {
            for j in 0..i {
                if seen[j].0.eq_ignore_ascii_case(seen[i].0)
                    && !same_value(seen[i].0, seen[j].1, seen[i].1)
                {
                    return None;
                }
            }
        }
    }
    Some(rest)
}

/// Look `keys` up in one pass over an already-validated state
/// suffix (`rest` from `bedrock_state_suffix`, `None` for no
/// suffix), first occurrence per key as a per-key lookup
/// answered. Callers reading several keys of one name validate
/// the suffix once and reuse `rest`; looking each key up
/// separately then re-split and re-normalized every pair for
/// every spelling tried -- up to six scans of the trapdoor
/// suffix (open bit, mirror, four facing spellings) and four
/// of the ladder's on the per-tick trapdoor-over-ladder path.
fn bedrock_props_in<'a, const N: usize>(
    rest: Option<&'a str>,
    keys: [&str; N],
) -> [Option<&'a str>; N] {
    let mut values = [None; N];
    let Some(rest) = rest else {
        return values;
    };
    // Same key tolerance as `bedrock_state_inner` validated with.
    fn normalized(k: &str) -> &str {
        let k = k.trim();
        match k.get(..10) {
            Some(prefix) if prefix.eq_ignore_ascii_case("minecraft:") => k[10..].trim(),
            _ => k,
        }
    }
    let mut remaining = N;
    for pair in rest.split(',') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let k = normalized(k);
        for (slot, key) in values.iter_mut().zip(keys) {
            if slot.is_none() && k.eq_ignore_ascii_case(key) {
                *slot = Some(v.trim());
                remaining -= 1;
                break;
            }
        }
        if remaining == 0 {
            break;
        }
    }
    values
}

/// Case-insensitive twin of `horizontal_facing` for Bedrock
/// names, without lowercasing (allocating) the value first:
/// this runs per player tick on the feet/head cells.
fn horizontal_facing_ci(value: &str) -> Option<u8> {
    // Length dispatch first, as in `bedrock_is_climbable_block`
    // below: at most two comparisons instead of up to four, and
    // a value of any other length answers with none. The
    // comparison itself is unchanged.
    match value.len() {
        5 if value.eq_ignore_ascii_case("north") => Some(0),
        5 if value.eq_ignore_ascii_case("south") => Some(1),
        4 if value.eq_ignore_ascii_case("west") => Some(2),
        4 if value.eq_ignore_ascii_case("east") => Some(3),
        _ => None,
    }
}

fn bedrock_value_is(value: Option<&str>, expected: &str) -> bool {
    value.is_some_and(|v| v.eq_ignore_ascii_case(expected))
}

/// `#minecraft:climbable` in both spellings this tree carries:
/// Bedrock `cave_vines_body/head_with_berries` and Java/Horizon
/// `cave_vines_plant` / `twisting_vines_plant` /
/// `weeping_vines_plant`. Glow lichen is not in the tag.
pub fn bedrock_is_climbable_block(name: &str) -> bool {
    match bedrock_short(name).map(str::trim) {
        Some(short) => bedrock_is_climbable_short(short, name),
        None => false,
    }
}

/// Tag arm on an already-parsed (trimmed) short name, so
/// `bedrock_on_climbable` parses the cell name once for both
/// arms instead of once per arm on the per-tick path.
fn bedrock_is_climbable_short(short: &str, name: &str) -> bool {
    // Dispatch on length first: this runs per player tick on
    // the feet/head cells, and the common non-member cell
    // (stone, air, a trapdoor) otherwise paid up to eleven
    // `eq_ignore_ascii_case` calls against the whole tag.
    // Every member length is unique except the two 28-byte
    // cave-vine spellings, so at most two comparisons remain,
    // and a length with no member answers with none. The
    // comparison itself is unchanged, so case tolerance and
    // the member set are exactly as before.
    let member = match short.len() {
        4 => short.eq_ignore_ascii_case("vine"),
        6 => short.eq_ignore_ascii_case("ladder"),
        10 => short.eq_ignore_ascii_case("cave_vines"),
        11 => short.eq_ignore_ascii_case("scaffolding"),
        13 => short.eq_ignore_ascii_case("weeping_vines"),
        14 => short.eq_ignore_ascii_case("twisting_vines"),
        16 => short.eq_ignore_ascii_case("cave_vines_plant"),
        19 => short.eq_ignore_ascii_case("weeping_vines_plant"),
        20 => short.eq_ignore_ascii_case("twisting_vines_plant"),
        28 => {
            short.eq_ignore_ascii_case("cave_vines_body_with_berries")
                || short.eq_ignore_ascii_case("cave_vines_head_with_berries")
        }
        _ => false,
    };
    // The tag arm reads no state, but a malformed suffix is
    // still not a well-formed spelling of the block (the same
    // fail-closed rule the trapdoor arm applies): without
    // this, `ladder[direction=2`, `vine[foo=bar]junk` or
    // `scaffolding[foo]` climbed on state every other reader
    // of the name rejects. Only a member pays the suffix
    // validation: this runs per player tick, and the common
    // non-member cell (stone, air, a trapdoor falling through
    // to the trapdoor arm) answers false either way.
    member && bedrock_state_suffix(name).is_some()
}

/// Facing code (`0..=3` = north/south/west/east, as packed above)
/// from one spelling: Java `facing=`/`cardinal_direction=`,
/// Bedrock ladder `facing_direction=` (2=N, 3=S, 4=W, 5=E) or
/// Bedrock trapdoor `direction=` (0=S, 1=W, 2=N, 3=E; the
/// block_tick table). `None` when absent or unusable, so the
/// caller can fall through to the next spelling.
fn bedrock_facing_value(key: &str, value: Option<&str>) -> Option<u8> {
    match key {
        "facing_direction" => match value? {
            "2" => Some(0),
            "3" => Some(1),
            "4" => Some(2),
            "5" => Some(3),
            v => horizontal_facing_ci(v),
        },
        "direction" => match value {
            Some("0") => Some(1),
            Some("1") => Some(2),
            Some("2") => Some(0),
            Some("3") => Some(3),
            // The word form the translator also carries for this
            // int state (`direction_of`), as `facing_direction=`
            // above already accepts: without it a trapdoor whose
            // only facing spelling is `direction=north` never
            // climbed, while the ladder below it could spell the
            // same facing as a word.
            Some(v) => horizontal_facing_ci(v),
            None => None,
        },
        _ => value.and_then(horizontal_facing_ci),
    }
}

/// Ladder facing: `facing_direction=` is the canonical Bedrock
/// state, so it likewise beats a stale Java `facing=` mirror
/// riding along beside it; mirrors answer only when it is
/// missing or malformed.
fn bedrock_ladder_facing(name: &str) -> Option<u8> {
    // One suffix validation and one pass for all four spellings
    // tried; a malformed suffix answers no facing, as before.
    let rest = bedrock_state_suffix(name)?;
    let keys = ["facing_direction", "facing", "cardinal_direction", "direction"];
    keys.into_iter()
        .zip(bedrock_props_in(rest, keys))
        .find_map(|(key, value)| bedrock_facing_value(key, value))
}

fn bedrock_open_trapdoor_facing(short: &str, name: &str) -> Option<u8> {
    // `short` is the caller's already-parsed, trimmed short name.
    // No lowercased copy on the per-tick path; `get` keeps a
    // multibyte name from panicking on the suffix slice.
    let is_trapdoor = short.eq_ignore_ascii_case("trapdoor")
        || short
            .get(short.len().saturating_sub("_trapdoor".len())..)
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case("_trapdoor"));
    if !is_trapdoor {
        return None;
    }
    // One suffix validation and one pass for the open state and
    // the facing spellings below; a malformed suffix is not a
    // well-formed spelling of the block and answers no facing,
    // as before.
    let rest = bedrock_state_suffix(name)?;
    let [open_bit, open_mirror, direction, facing, cardinal, facing_direction] =
        bedrock_props_in(
            rest,
            [
                "open_bit",
                "open",
                "direction",
                "facing",
                "cardinal_direction",
                "facing_direction",
            ],
        );
    // `open_bit` is the canonical Bedrock state (redstone flips
    // only it); `open` is its Java mirror. When both ride along
    // and disagree, the mirror is stale: OR-ing them let a
    // trapdoor closed via `open_bit=0` still climb on a leftover
    // `open=true`. A valid `open_bit` decides alone; only a
    // missing/malformed one falls back to the mirror.
    let open = match open_bit {
        Some(v) if v.eq_ignore_ascii_case("1") || v.eq_ignore_ascii_case("true") => true,
        Some(v) if v.eq_ignore_ascii_case("0") || v.eq_ignore_ascii_case("false") => false,
        _ => bedrock_value_is(open_mirror, "true") || bedrock_value_is(open_mirror, "1"),
    };
    // Trapdoor facing: `direction=` is the canonical Bedrock
    // state and `facing=` its Java mirror, the same split as
    // `open_bit`/`open` above. When both ride along and disagree
    // the mirror is stale, so a valid `direction=` decides alone;
    // only a missing/malformed one falls back to the mirrors
    // (and a present-but-unusable spelling such as `facing=up`
    // beside a real `direction=` never masks it).
    open.then(|| {
        [
            ("direction", direction),
            ("facing", facing),
            ("cardinal_direction", cardinal),
            ("facing_direction", facing_direction),
        ]
        .into_iter()
        .find_map(|(key, value)| bedrock_facing_value(key, value))
    })
    .flatten()
}

/// One cell of Horizon `onClimbable` on Bedrock names: the block
/// the entity stands in plus the block below it (only read for
/// the open-trapdoor arm). Callers sampling feet and head cells
/// run this per cell, below = the cell under that cell.
pub fn bedrock_on_climbable(in_block: &str, below: &str, spectator: bool) -> bool {
    if spectator {
        return false;
    }
    // One short-name parse for both arms: a foreign namespace
    // answers neither, exactly as each arm answered alone.
    let Some(short) = bedrock_short(in_block).map(str::trim) else {
        return false;
    };
    if bedrock_is_climbable_short(short, in_block) {
        return true;
    }
    match bedrock_open_trapdoor_facing(short, in_block) {
        Some(facing) => {
            bedrock_short(below)
                .is_some_and(|short| short.trim().eq_ignore_ascii_case("ladder"))
                && bedrock_ladder_facing(below) == Some(facing)
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;

    const AIR: BlockStateId = BlockStateId(0);
    const LADDER_NORTH: BlockStateId = BlockStateId(1);
    const OPEN_TRAPDOOR_NORTH: BlockStateId = BlockStateId(2);
    const CLOSED_TRAPDOOR_NORTH: BlockStateId = BlockStateId(3);
    const BRIDGE_NO_OPEN: BlockStateId = BlockStateId(4);
    const PIER_NO_PROPERTIES: BlockStateId = BlockStateId(5);
    const OPEN_NO_FACING: BlockStateId = BlockStateId(6);

    /// A trapdoor with `facing` and `open`, and three blocks a mod put in the trapdoor tag that
    /// are not trapdoors: no `open` (Macaw's rail bridge), no properties (its pier), and no
    /// `facing`.
    fn registry() -> BlockRegistry {
        let json = br#"{"defaults": {"minecraft:air": 0, "minecraft:ladder": 1,
            "minecraft:oak_trapdoor": 3, "mod:bridge": 4, "mod:pier": 5, "mod:odd": 6},
            "states": [
              ["minecraft:air", true, false, "x", "minecraft:air"],
              ["minecraft:ladder", false, false, "x", {"id": "minecraft:ladder", "properties": {"facing": "north"}}],
              ["minecraft:oak_trapdoor", false, false, "x", {"id": "minecraft:oak_trapdoor", "properties": {"facing": "north", "open": "true"}}],
              ["minecraft:oak_trapdoor", false, false, "x", {"id": "minecraft:oak_trapdoor", "properties": {"facing": "north", "open": "false"}}],
              ["mod:bridge", false, false, "x", {"id": "mod:bridge", "properties": {"facing": "north", "powered": "false"}}],
              ["mod:pier", false, false, "x", "mod:pier"],
              ["mod:odd", false, false, "x", {"id": "mod:odd", "properties": {"open": "true"}}]
            ]}"#;
        BlockRegistry::from_facts_json_with_flags(&json[..])
            .unwrap()
            .0
    }

    fn names(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|n| (*n).to_owned()).collect()
    }

    /// The entity stands in `inside`, with `below` under its block.
    struct World {
        inside: BlockStateId,
        below: BlockStateId,
        last: Option<BlockPos>,
        /// A part's `is_ladder` answer for one state, with the tag's answer it was asked after.
        ladder: Option<(BlockStateId, bool)>,
        asked: Vec<(BlockStateId, bool)>,
        /// A part's answer for the block under an open trapdoor, and what it was asked: that
        /// block's position and state, the trapdoor and vanilla's answer.
        below_answer: Option<bool>,
        below_asked: Vec<(BlockPos, BlockStateId, BlockStateId, bool)>,
    }
    impl ClimbingWorld for World {
        type Error = Infallible;
        fn is_spectator(&mut self) -> Result<bool, Infallible> {
            Ok(false)
        }
        fn block_position(&mut self) -> Result<BlockPos, Infallible> {
            Ok(BlockPos::new(1, 2, 3))
        }
        fn in_block_state(&mut self) -> Result<BlockStateId, Infallible> {
            Ok(self.inside)
        }
        fn is_fall_flying(&mut self) -> Result<bool, Infallible> {
            Ok(false)
        }
        fn block_state(&mut self, _: BlockPos) -> Result<BlockStateId, Infallible> {
            Ok(self.below)
        }
        fn set_last_climbable_position(&mut self, position: BlockPos) {
            self.last = Some(position);
        }
        fn adjust_ladder(&mut self, _: BlockPos, state: BlockStateId, tagged: bool) -> bool {
            self.asked.push((state, tagged));
            match self.ladder {
                Some((answered, ladder)) if answered == state => ladder,
                _ => tagged,
            }
        }
        fn adjust_trapdoor_ladder(
            &mut self,
            position: BlockPos,
            state: BlockStateId,
            trapdoor: BlockStateId,
            ladder: bool,
        ) -> bool {
            self.below_asked.push((position, state, trapdoor, ladder));
            self.below_answer.unwrap_or(ladder)
        }
    }

    fn climbs(registry: &ClimbingRegistry<'_>, inside: BlockStateId, below: BlockStateId) -> bool {
        climbs_with(registry, inside, below, None)
    }

    fn climbs_with(
        registry: &ClimbingRegistry<'_>,
        inside: BlockStateId,
        below: BlockStateId,
        ladder: Option<(BlockStateId, bool)>,
    ) -> bool {
        let mut world = World {
            inside,
            below,
            last: None,
            ladder,
            asked: Vec::new(),
            below_answer: None,
            below_asked: Vec::new(),
        };
        let result = on_climbable(&mut world, registry).unwrap();
        assert_eq!(result, world.last.is_some());
        result
    }

    #[test]
    fn tagged_blocks_without_trapdoor_properties_do_not_fail_the_binding() {
        let registry = registry();
        let tagged = names(&[
            "minecraft:oak_trapdoor",
            "mod:bridge",
            "mod:pier",
            "mod:odd",
        ]);
        let empty = BTreeSet::new();
        let climbing = ClimbingRegistry::new(&registry, &tagged, &empty, &empty)
            .expect("a tag member that is not a trapdoor must not stop the start");

        // The real trapdoor still climbs, and only open over a ladder facing the same way.
        assert!(climbs(&climbing, OPEN_TRAPDOOR_NORTH, LADDER_NORTH));
        assert!(!climbs(&climbing, CLOSED_TRAPDOOR_NORTH, LADDER_NORTH));
        assert!(!climbs(&climbing, OPEN_TRAPDOOR_NORTH, AIR));
        // Vanilla's `instanceof TrapDoorBlock` is false for these, so they never climb.
        for id in [BRIDGE_NO_OPEN, PIER_NO_PROPERTIES, OPEN_NO_FACING] {
            assert!(!climbs(&climbing, id, LADDER_NORTH));
        }
    }

    #[test]
    fn a_missing_open_property_and_a_missing_facing_each_count_as_not_a_trapdoor() {
        let registry = registry();
        let empty = BTreeSet::new();
        // Alone, so each case is tested without the other: `mod:bridge` has `facing` but no
        // `open`; `mod:odd` has `open` but no `facing`; `mod:pier` has neither.
        for name in ["mod:bridge", "mod:odd", "mod:pier"] {
            let tagged = names(&[name]);
            assert!(ClimbingRegistry::new(&registry, &tagged, &empty, &empty).is_ok());
        }
    }

    #[test]
    fn a_blocks_ladder_answer_replaces_the_tag() {
        let registry = registry();
        // Only the mod's pier is tagged `climbable` here; the ladder and the air are not.
        let climbable = names(&["mod:pier"]);
        let empty = BTreeSet::new();
        let climbing = ClimbingRegistry::new(&registry, &empty, &climbable, &empty).unwrap();

        // Default: the tag decides, as before (the block asked is the one the entity stands in).
        assert!(climbs(&climbing, PIER_NO_PROPERTIES, AIR));
        assert!(!climbs(&climbing, LADDER_NORTH, AIR));
        assert!(!climbs(&climbing, AIR, AIR));
        let mut world = World {
            inside: PIER_NO_PROPERTIES,
            below: AIR,
            last: None,
            ladder: None,
            asked: Vec::new(),
            below_answer: None,
            below_asked: Vec::new(),
        };
        on_climbable(&mut world, &climbing).unwrap();
        assert_eq!(world.asked, [(PIER_NO_PROPERTIES, true)]);

        // Allow: an untagged block climbs, and the block is remembered.
        assert!(climbs_with(&climbing, AIR, AIR, Some((AIR, true))));
        assert!(climbs_with(
            &climbing,
            LADDER_NORTH,
            AIR,
            Some((LADDER_NORTH, true))
        ));
        // Deny: a tagged block does not climb, and nothing is remembered.
        assert!(!climbs_with(
            &climbing,
            PIER_NO_PROPERTIES,
            AIR,
            Some((PIER_NO_PROPERTIES, false))
        ));
        // An answer for another state changes nothing.
        assert!(climbs_with(
            &climbing,
            PIER_NO_PROPERTIES,
            AIR,
            Some((AIR, false))
        ));
        assert!(!climbs_with(
            &climbing,
            AIR,
            AIR,
            Some((LADDER_NORTH, true))
        ));
    }

    #[test]
    fn a_denied_ladder_answer_leaves_the_trapdoor_over_a_ladder() {
        let registry = registry();
        let trapdoors = names(&["minecraft:oak_trapdoor"]);
        let climbable = names(&["minecraft:oak_trapdoor"]);
        let empty = BTreeSet::new();
        let climbing = ClimbingRegistry::new(&registry, &trapdoors, &climbable, &empty).unwrap();
        // Vanilla's `else if` falls to the trapdoor rule when the block is not a ladder: an open
        // trapdoor over a matching ladder still climbs when its own answer is no.
        assert!(climbs_with(
            &climbing,
            OPEN_TRAPDOOR_NORTH,
            LADDER_NORTH,
            Some((OPEN_TRAPDOOR_NORTH, false))
        ));
        assert!(!climbs_with(
            &climbing,
            OPEN_TRAPDOOR_NORTH,
            AIR,
            Some((OPEN_TRAPDOOR_NORTH, false))
        ));
    }

    #[test]
    fn a_part_on_the_block_below_decides_the_trapdoor_ladder() {
        let registry = registry();
        let trapdoors = names(&["minecraft:oak_trapdoor"]);
        let empty = BTreeSet::new();
        let climbing = ClimbingRegistry::new(&registry, &trapdoors, &empty, &empty).unwrap();
        let world = |inside, below, answer| World {
            inside,
            below,
            last: None,
            ladder: None,
            asked: Vec::new(),
            below_answer: answer,
            below_asked: Vec::new(),
        };
        let under = BlockPos::new(1, 1, 3);
        // Air under an open trapdoor: vanilla says no, the part's yes climbs. The block below
        // is asked at its own position, with the trapdoor above it.
        let mut yes = world(OPEN_TRAPDOOR_NORTH, AIR, Some(true));
        assert!(on_climbable(&mut yes, &climbing).unwrap());
        assert_eq!(yes.below_asked, [(under, AIR, OPEN_TRAPDOOR_NORTH, false)]);
        assert_eq!(yes.last, Some(BlockPos::new(1, 2, 3)));
        // A ladder facing the trapdoor's way: vanilla says yes, the part's no does not climb.
        let mut no = world(OPEN_TRAPDOOR_NORTH, LADDER_NORTH, Some(false));
        assert!(!on_climbable(&mut no, &climbing).unwrap());
        assert_eq!(
            no.below_asked,
            [(under, LADDER_NORTH, OPEN_TRAPDOOR_NORTH, true)]
        );
        assert_eq!(no.last, None);
        // No answer keeps vanilla's.
        let mut kept = world(OPEN_TRAPDOOR_NORTH, LADDER_NORTH, None);
        assert!(on_climbable(&mut kept, &climbing).unwrap());
        // A closed trapdoor asks the block below nothing.
        let mut closed = world(CLOSED_TRAPDOOR_NORTH, AIR, Some(true));
        assert!(!on_climbable(&mut closed, &climbing).unwrap());
        assert!(closed.below_asked.is_empty());
    }

    #[test]
    fn packed_climbing_state_round_trips_all_flags_and_facings() {
        assert_eq!(std::mem::size_of::<ClimbingState>(), 1);
        assert!(ClimbingState::EMPTY.is_empty());
        assert!(!ClimbingState::EMPTY.is_climbable());
        assert!(!ClimbingState::EMPTY.is_glide_through());
        assert_eq!(ClimbingState::EMPTY.open_trapdoor_facing(), None);
        assert_eq!(ClimbingState::EMPTY.ladder_facing(), None);

        for climbable in [false, true] {
            for glide in [false, true] {
                for trapdoor in [None, Some(0), Some(1), Some(2), Some(3)] {
                    for ladder in [None, Some(0), Some(1), Some(2), Some(3)] {
                        let s = ClimbingState::new(climbable, glide, trapdoor, ladder);
                        assert_eq!(s.is_climbable(), climbable);
                        assert_eq!(s.is_glide_through(), glide);
                        assert_eq!(s.open_trapdoor_facing(), trapdoor);
                        assert_eq!(s.ladder_facing(), ladder);
                        assert_eq!(
                            s.is_empty(),
                            !climbable && !glide && trapdoor.is_none() && ladder.is_none()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn out_of_range_facings_pack_as_none_without_corrupting_neighbours() {
        let s = ClimbingState::new(true, true, Some(7), Some(4));
        assert!(s.is_climbable());
        assert!(s.is_glide_through());
        assert_eq!(s.open_trapdoor_facing(), None);
        assert_eq!(s.ladder_facing(), None);
    }

    #[test]
    fn bedrock_names_climb_by_tag_in_both_spellings() {
        for name in [
            "minecraft:ladder",
            "minecraft:vine",
            "minecraft:scaffolding",
            "minecraft:cave_vines_plant",
            "minecraft:cave_vines_body_with_berries",
            "minecraft:cave_vines_head_with_berries",
            "minecraft:twisting_vines_plant[age=5]",
            "minecraft:weeping_vines",
        ] {
            assert!(bedrock_is_climbable_block(name), "{name}");
            assert!(bedrock_on_climbable(name, "minecraft:air", false));
            assert!(!bedrock_on_climbable(name, "minecraft:air", true));
        }
        for name in ["minecraft:glow_lichen", "minecraft:stone", ""] {
            assert!(!bedrock_is_climbable_block(name), "{name}");
            assert!(!bedrock_on_climbable(name, "minecraft:ladder", false));
        }
        // A foreign namespace sharing a vanilla short name is
        // not the vanilla block: no tag climb, while the bare
        // spelling the callers also carry still climbs.
        for name in ["addon:ladder", "addon:vine[facing=north]", ":ladder"] {
            assert!(!bedrock_is_climbable_block(name), "{name}");
            assert!(!bedrock_on_climbable(name, "minecraft:air", false), "{name}");
        }
        assert!(bedrock_is_climbable_block("ladder"));
        assert!(bedrock_on_climbable("vine", "air", false));
        // The shared short-name parse in `bedrock_on_climbable`
        // answers both arms exactly as parsing per arm did,
        // whitespace/case tolerance and foreign gate included.
        assert!(bedrock_on_climbable(" minecraft : ladder ", "air", false));
        assert!(bedrock_on_climbable(
            " Minecraft : Oak_Trapdoor[direction=2,open_bit=1] ",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(!bedrock_on_climbable(
            " addon : oak_trapdoor[direction=2,open_bit=1]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(!bedrock_on_climbable("minecraft:stone", "minecraft:ladder", false));
    }

    #[test]
    fn bedrock_open_trapdoor_climbs_only_over_matching_ladder() {
        // Java spelling.
        let java = "minecraft:oak_trapdoor[facing=north,open=true]";
        assert!(bedrock_on_climbable(
            java,
            "minecraft:ladder[facing=north]",
            false
        ));
        assert!(!bedrock_on_climbable(
            java,
            "minecraft:ladder[facing=south]",
            false
        ));
        assert!(!bedrock_on_climbable(java, "minecraft:air", false));
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[facing=north,open=false]",
            "minecraft:ladder[facing=north]",
            false
        ));
        // Bedrock spelling: trapdoor direction 2 = north, ladder
        // facing_direction 2 = north, 3 = south.
        let bedrock = "minecraft:trapdoor[direction=2,open_bit=1,upside_down_bit=0]";
        assert!(bedrock_on_climbable(
            bedrock,
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(!bedrock_on_climbable(
            bedrock,
            "minecraft:ladder[facing_direction=3]",
            false
        ));
        assert!(!bedrock_on_climbable(
            "minecraft:trapdoor[direction=2,open_bit=0]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        // Mixed spellings agree on the same facing code, and a
        // spectator in an open trapdoor still never climbs.
        assert!(bedrock_on_climbable(
            bedrock,
            "minecraft:ladder[facing=north]",
            false
        ));
        assert!(!bedrock_on_climbable(
            bedrock,
            "minecraft:ladder[facing_direction=2]",
            true
        ));
        // Case/namespace tolerance matches the player seam, and
        // an unusable `facing=up` does not mask `direction=`.
        assert!(bedrock_is_climbable_block("Minecraft:Ladder"));
        assert!(bedrock_on_climbable(
            "minecraft:Oak_Trapdoor[Minecraft:Direction=2,OPEN_BIT=TRUE]",
            "minecraft:LADDER[Facing_Direction=2]",
            false
        ));
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[facing=up,direction=2,open_bit=1]",
            "minecraft:ladder[facing_direction=north]",
            false
        ));
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,open_bit=yes]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        // Only the `minecraft:` key prefix is tolerated, as
        // in the player collision seam: a foreign namespace
        // is a different state key, never guessed state, so
        // neither its direction nor its open bit climbs.
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[custom:direction=2,open_bit=1]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,custom:open_bit=1]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(!bedrock_on_climbable(
            bedrock,
            "minecraft:ladder[custom:facing_direction=2]",
            false
        ));
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[minecraft:direction=2,minecraft:open_bit=1]",
            "minecraft:ladder[minecraft:facing_direction=2]",
            false
        ));
        // Canonical Bedrock `open_bit` beats a stale Java `open`
        // mirror in both directions; a malformed `open_bit`
        // still falls back to the mirror.
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,open_bit=0,open=true]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,open_bit=1,open=false]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,open_bit=yes,open=true]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        // Canonical Bedrock facing beats a stale Java `facing=`
        // mirror in both directions, as `open_bit` beats `open`:
        // trapdoor `direction=2` (north) over a north ladder
        // climbs despite `facing=south`, and `direction=0`
        // (south) does not climb on a leftover `facing=north`.
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,facing=south,open_bit=1]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=0,facing=north,open_bit=1]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        // Same for the ladder below: `facing_direction=2`
        // (north) decides over its `facing=south` mirror.
        assert!(bedrock_on_climbable(
            bedrock,
            "minecraft:ladder[facing_direction=2,facing=south]",
            false
        ));
        assert!(!bedrock_on_climbable(
            bedrock,
            "minecraft:ladder[facing_direction=3,facing=north]",
            false
        ));
        // A malformed canonical spelling still falls back to
        // the mirror instead of answering no facing at all.
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=9,facing=north,open_bit=1]",
            "minecraft:ladder[facing_direction=up,facing=north]",
            false
        ));
        // Foreign-namespace trapdoor / ladder-below share only
        // the short name: neither arm of the rule fires.
        assert!(!bedrock_on_climbable(
            "addon:oak_trapdoor[direction=2,open_bit=1]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(!bedrock_on_climbable(
            bedrock,
            "addon:ladder[facing_direction=2]",
            false
        ));
        // Bare spellings keep climbing.
        assert!(bedrock_on_climbable(
            "oak_trapdoor[direction=2,open_bit=1]",
            "ladder[facing_direction=2]",
            false
        ));
        // `direction=` also carries its word form, as
        // `facing_direction=` does: it is the trapdoor's only
        // facing spelling here, and as the canonical state it
        // still beats a stale `facing=` mirror.
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=north,open_bit=1]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=south,facing=north,open_bit=1]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        // State ends at the closing bracket: a `direction`,
        // `open_bit` or ladder `facing_direction` written
        // after `]` is not block state and must not climb
        // (the `foo=bar` pair keeps the in-bracket values
        // clean, so only the outside pair could supply it).
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[open_bit=1,foo=bar],direction=2",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,foo=bar],open_bit=1",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(!bedrock_on_climbable(
            bedrock,
            "minecraft:ladder[foo=bar],facing_direction=2",
            false
        ));
    }

    #[test]
    fn a_malformed_state_suffix_never_climbs_the_tag_arm() {
        // The tag arm needs no state, but the suffix must still
        // be a well-formed spelling: unterminated, trailing
        // garbage, a second bracket group, a segment that is
        // not `key=value`, or a contradictory repeat. Each of
        // these climbed when the tag arm ignored the suffix.
        for name in [
            "minecraft:ladder[facing_direction=2",
            "minecraft:vine[foo=bar]junk",
            "minecraft:scaffolding[foo=bar][baz=qux]",
            "minecraft:ladder[facing_direction=2,,]",
            "minecraft:ladder[foo]",
            "minecraft:ladder[facing_direction=2,facing_direction=3]",
        ] {
            assert!(!bedrock_is_climbable_block(name), "{name}");
            assert!(!bedrock_on_climbable(name, "minecraft:air", false), "{name}");
        }
        // Controls: no suffix, an empty suffix and a well-formed
        // unknown pair still climb, as before.
        for name in [
            "minecraft:ladder",
            "minecraft:ladder[]",
            "minecraft:ladder[facing_direction=2,foo=bar]",
        ] {
            assert!(bedrock_is_climbable_block(name), "{name}");
            assert!(bedrock_on_climbable(name, "minecraft:air", false), "{name}");
        }
    }

    #[test]
    fn a_malformed_state_suffix_never_climbs_the_trapdoor_arm() {
        // Unterminated, trailing garbage, a doubled bracket or a
        // second bracket group: not a well-formed state spelling,
        // so neither the trapdoor's own direction/open nor the
        // ladder below supplies a facing. Each of these climbed
        // when the reader stopped at the first `]` (or at the
        // end of the string when there was none).
        for trapdoor in [
            "minecraft:oak_trapdoor[direction=2,open_bit=1",
            "minecraft:oak_trapdoor[direction=2,open_bit=1]junk",
            "minecraft:oak_trapdoor[direction=2,open_bit=1]]",
            "minecraft:oak_trapdoor[direction=2,open_bit=1][foo=bar]",
        ] {
            assert!(
                !bedrock_on_climbable(
                    trapdoor,
                    "minecraft:ladder[facing_direction=2]",
                    false
                ),
                "{trapdoor}"
            );
        }
        for ladder in [
            "minecraft:ladder[facing_direction=2",
            "minecraft:ladder[facing_direction=2]junk",
            "minecraft:ladder[facing_direction=2][foo=bar]",
        ] {
            assert!(
                !bedrock_on_climbable(
                    "minecraft:oak_trapdoor[direction=2,open_bit=1]",
                    ladder,
                    false
                ),
                "{ladder}"
            );
        }
        // Controls: the well-formed suffix still climbs, and
        // trailing whitespace alone is not garbage.
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,open_bit=1] ",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
    }

    #[test]
    fn a_contradictory_repeated_state_key_never_climbs_the_trapdoor_arm() {
        // The same key twice with different values has no
        // canonical winner: neither pair order climbs, for
        // the trapdoor's direction, its open bit, or the
        // ladder below -- and a stale mirror beside the
        // contradiction does not resurrect it.
        for trapdoor in [
            "minecraft:oak_trapdoor[direction=2,direction=0,open_bit=1]",
            "minecraft:oak_trapdoor[direction=0,direction=2,open_bit=1]",
            "minecraft:oak_trapdoor[direction=2,minecraft:DIRECTION=0,facing=north,open_bit=1]",
            "minecraft:oak_trapdoor[direction=2,open_bit=1,open_bit=0]",
            "minecraft:oak_trapdoor[direction=2,open_bit=0,open_bit=1,open=true]",
        ] {
            assert!(
                !bedrock_on_climbable(
                    trapdoor,
                    "minecraft:ladder[facing_direction=2]",
                    false
                ),
                "{trapdoor}"
            );
        }
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,open_bit=1]",
            "minecraft:ladder[facing_direction=2,facing_direction=3]",
            false
        ));
        // A repeat with the same value (any key spelling) is
        // redundant, not contradictory, and still climbs.
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,minecraft:DIRECTION=2,open_bit=1,open_bit=1]",
            "minecraft:ladder[facing_direction=2,facing_direction=2]",
            false
        ));
    }

    #[test]
    fn a_state_segment_that_is_not_key_value_never_climbs_the_trapdoor_arm() {
        // A segment that is not `key=value` is malformed state
        // (the `interaction_shapes` rule), not a pair to skip:
        // an empty segment, a bare key, an empty key/value, or
        // an empty canonical value beside a mirror that would
        // otherwise resurrect it. Each of these climbed when
        // the reader dropped the malformed segment.
        for trapdoor in [
            "minecraft:oak_trapdoor[direction=2,,open_bit=1]",
            "minecraft:oak_trapdoor[direction=2,open_bit=1,]",
            "minecraft:oak_trapdoor[,direction=2,open_bit=1]",
            "minecraft:oak_trapdoor[direction=2,open_bit=1,foo]",
            "minecraft:oak_trapdoor[=x,direction=2,open_bit=1]",
            "minecraft:oak_trapdoor[minecraft:=x,direction=2,open_bit=1]",
            "minecraft:oak_trapdoor[direction=2,open_bit=1,foo=]",
            "minecraft:oak_trapdoor[direction=,facing=north,open_bit=1]",
            "minecraft:oak_trapdoor[direction=2,open_bit=,open=true]",
        ] {
            assert!(
                !bedrock_on_climbable(
                    trapdoor,
                    "minecraft:ladder[facing_direction=2]",
                    false
                ),
                "{trapdoor}"
            );
        }
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,open_bit=1]",
            "minecraft:ladder[facing_direction=2,]",
            false
        ));
        // Controls: a well-formed unknown pair and an empty
        // suffix behave as before (the unknown pair is ignored,
        // the empty suffix is simply no state).
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,open_bit=1,foo=bar]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
    }

    #[test]
    fn a_repeated_key_in_the_other_spelling_of_one_value_still_climbs() {
        // `direction=2` and `direction=north` are one value in
        // the two spellings this file reads, as are
        // `facing_direction=2`/`=north` and `open_bit=1`/`=true`:
        // redundant, not contradictory. Comparing spellings
        // alone failed the whole suffix closed.
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,direction=north,open_bit=1,open_bit=true]",
            "minecraft:ladder[facing_direction=2,facing_direction=north]",
            false
        ));
        // South in both spellings (trapdoor `direction=0`)
        // climbs over a south ladder, so the pair resolved
        // rather than merely failing closed.
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=0,direction=south,open=true,open=1]",
            "minecraft:ladder[facing_direction=3,facing_direction=south]",
            false
        ));
        // A redundant closed spelling stays closed.
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,open_bit=0,open_bit=false]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        // The other spelling of a *different* value is still
        // a contradiction, in either pair order.
        for trapdoor in [
            "minecraft:oak_trapdoor[direction=2,direction=south,open_bit=1]",
            "minecraft:oak_trapdoor[direction=north,direction=0,open_bit=1]",
            "minecraft:oak_trapdoor[direction=2,open_bit=1,open_bit=false]",
        ] {
            assert!(
                !bedrock_on_climbable(
                    trapdoor,
                    "minecraft:ladder[facing_direction=2]",
                    false
                ),
                "{trapdoor}"
            );
        }
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,open_bit=1]",
            "minecraft:ladder[facing_direction=2,facing_direction=south]",
            false
        ));
    }

    #[test]
    fn a_state_pair_that_is_not_one_token_never_climbs() {
        // Whitespace inside a token or a second `=` in the
        // value is malformed syntax (the `interaction_shapes`
        // rule), not an unknown state to skip: each of these
        // climbed when only emptiness was checked.
        for name in [
            "minecraft:ladder[foo=bar=baz]",
            "minecraft:ladder[foo=bar baz]",
            "minecraft:ladder[foo bar=baz]",
        ] {
            assert!(!bedrock_is_climbable_block(name), "{name}");
            assert!(!bedrock_on_climbable(name, "minecraft:air", false), "{name}");
        }
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,open_bit=1,foo=a=b]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        // Controls: namespaced, signed and decimal values are
        // legal tokens and still climb.
        for name in [
            "minecraft:ladder[foo=minecraft:bar]",
            "minecraft:ladder[foo=-1.5]",
        ] {
            assert!(bedrock_is_climbable_block(name), "{name}");
        }
    }

    #[test]
    fn one_suffix_parse_still_answers_every_fallback_spelling() {
        // The suffix is validated once per name and every key
        // read from that parse: the fallback-heavy spellings
        // (no canonical `direction`/`open_bit`/`facing_direction`,
        // mirrors only, `open=1` alone) must answer exactly as
        // the per-key revalidation did.
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[facing=north,open=1]",
            "minecraft:ladder[facing=north]",
            false
        ));
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[cardinal_direction=west,open=true]",
            "minecraft:ladder[direction=1]",
            false
        ));
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[facing=north,open=0]",
            "minecraft:ladder[facing=north]",
            false
        ));
        // A malformed suffix still fails closed on both arms,
        // and a non-member with one still answers false (the
        // member check now runs first, the answer is the same).
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[facing=north,open=1",
            "minecraft:ladder[facing=north]",
            false
        ));
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[facing=north,open=true]",
            "minecraft:ladder[facing=north",
            false
        ));
        assert!(!bedrock_is_climbable_block("minecraft:stone[foo]"));
        assert!(!bedrock_is_climbable_block("minecraft:ladder[foo]"));
        assert!(bedrock_is_climbable_block(
            "minecraft:ladder[facing_direction=2]"
        ));
    }

    #[test]
    fn a_many_pair_suffix_still_fails_closed_on_a_contradiction() {
        // The duplicate check collects up to sixteen pairs
        // and falls back to rescanning past that: at the
        // cap and wider than it, a well-formed suffix still
        // climbs and a contradictory repeat at the very end
        // still fails closed, exactly as the rescan did.
        let filler = |n: usize| {
            (0..n)
                .map(|i| format!(",f{i}=a"))
                .collect::<String>()
        };
        // Sixteen pairs exactly: the collected path.
        let at_cap = format!(
            "minecraft:oak_trapdoor[direction=2,open_bit=1{},g=a]",
            filler(13)
        );
        assert!(bedrock_on_climbable(
            &at_cap,
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        let at_cap_bad = format!(
            "minecraft:oak_trapdoor[direction=2,open_bit=1{},direction=0]",
            filler(13)
        );
        assert!(!bedrock_on_climbable(
            &at_cap_bad,
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        // Wider than the collection: the rescan fallback,
        // on both the trapdoor and the tag arm. A redundant
        // repeat in the other spelling still climbs.
        let wide = format!(
            "minecraft:oak_trapdoor[direction=2,open_bit=1{}]",
            filler(16)
        );
        assert!(bedrock_on_climbable(
            &wide,
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        let wide_bad = format!(
            "minecraft:oak_trapdoor[direction=2,open_bit=1{},direction=0]",
            filler(16)
        );
        assert!(!bedrock_on_climbable(
            &wide_bad,
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        let ladder = format!(
            "minecraft:ladder[facing_direction=2{},facing_direction=north]",
            filler(16)
        );
        assert!(bedrock_is_climbable_block(&ladder));
        let ladder_bad = format!(
            "minecraft:ladder[facing_direction=2{},facing_direction=3]",
            filler(16)
        );
        assert!(!bedrock_is_climbable_block(&ladder_bad));
    }

    #[test]
    fn length_dispatch_answers_every_climbable_member_and_no_near_miss() {
        // The tag lookup dispatches on the short name's length
        // before comparing: every member must still answer
        // (bare, namespaced and upper-case spellings), a
        // same-length near miss in every length bucket must
        // not climb on length alone, and a member with a
        // malformed suffix still fails closed after dispatch.
        for member in [
            "ladder",
            "vine",
            "scaffolding",
            "cave_vines",
            "cave_vines_plant",
            "cave_vines_body_with_berries",
            "cave_vines_head_with_berries",
            "twisting_vines",
            "twisting_vines_plant",
            "weeping_vines",
            "weeping_vines_plant",
        ] {
            assert!(bedrock_is_climbable_block(member), "{member}");
            assert!(
                bedrock_is_climbable_block(&format!("minecraft:{member}")),
                "{member}"
            );
            assert!(
                bedrock_is_climbable_block(&format!("Minecraft:{}", member.to_uppercase())),
                "{member}"
            );
        }
        for near_miss in [
            "minecraft:vane",
            "minecraft:laddar",
            "minecraft:cave_vinez",
            "minecraft:scaffoldinx",
            "minecraft:weeping_vinez",
            "minecraft:twisting_vinez",
            "minecraft:cave_vines_planz",
            "minecraft:weeping_vines_planz",
            "minecraft:twisting_vines_planz",
            "minecraft:cave_vines_body_with_berriez",
            "minecraft:cave_vines_head_with_berriez",
            // Lengths with no member at all.
            "minecraft:stone",
            "minecraft:oak_trapdoor",
        ] {
            assert!(!bedrock_is_climbable_block(near_miss), "{near_miss}");
            assert!(
                !bedrock_on_climbable(near_miss, "minecraft:air", false),
                "{near_miss}"
            );
        }
        assert!(!bedrock_is_climbable_block("minecraft:cave_vines[foo]"));
        assert!(bedrock_is_climbable_block("minecraft:cave_vines[age=5]"));
    }

    #[test]
    fn byte_tokens_and_length_dispatched_facings_answer_as_before() {
        // The token check reads bytes now: a non-ASCII key or
        // value is still malformed state (its UTF-8 bytes are
        // not token bytes), on both arms, while every ASCII
        // token punctuation still climbs.
        for name in [
            "minecraft:ladder[foo=caf\u{e9}]",
            "minecraft:ladder[caf\u{e9}=bar]",
            "minecraft:ladder[foo=\u{df}]",
        ] {
            assert!(!bedrock_is_climbable_block(name), "{name}");
            assert!(!bedrock_on_climbable(name, "minecraft:air", false), "{name}");
        }
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[direction=2,open_bit=1,foo=caf\u{e9}]",
            "minecraft:ladder[facing_direction=2]",
            false
        ));
        assert!(bedrock_is_climbable_block(
            "minecraft:ladder[foo=a-b_c+d.e:f]"
        ));
        // The facing lookup dispatches on length first: each
        // word still answers its code in any ASCII case, and a
        // same-length near miss or a word of another length
        // still answers none.
        for (word, code) in [
            ("north", 0),
            ("SOUTH", 1),
            ("West", 2),
            ("eAsT", 3),
        ] {
            assert_eq!(horizontal_facing_ci(word), Some(code), "{word}");
        }
        for word in ["nortx", "soutx", "wesx", "easx", "nor", "northx", "up", ""] {
            assert_eq!(horizontal_facing_ci(word), None, "{word}");
        }
        // End to end: a word facing in each length bucket
        // still climbs over the matching ladder, and a
        // near-miss word supplies no facing.
        assert!(bedrock_on_climbable(
            "minecraft:oak_trapdoor[facing=west,open=true]",
            "minecraft:ladder[facing=west]",
            false
        ));
        assert!(!bedrock_on_climbable(
            "minecraft:oak_trapdoor[facing=nortx,open=true]",
            "minecraft:ladder[facing=north]",
            false
        ));
    }
}
