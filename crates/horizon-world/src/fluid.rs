//! Fluid states carried by the pinned vanilla block-state registry.
//! Flow updates, spreading and entity interaction are separate simulation work.
//!
//! Bedrock harmonization: the Horizon (Java) form is one `water`/`lava`
//! block whose `level` byte is 0 for a source, 1..=7 flowing and 8..=15
//! falling. Bedrock splits the same byte across names instead —
//! `water`/`lava` are sources (`liquid_depth=0`, also the absent-property
//! default) and `flowing_water`/`flowing_lava` carry `liquid_depth`
//! 1..=7, +8 when falling, and the waterlogged flag is spelled
//! `waterlogged_bit`. [`FluidState::from_block`] reads both forms,
//! [`FluidKind::from_name`] accepts the bare vanilla tag spelling and
//! vanilla's empty-namespace shorthand (`:water` is `minecraft:water`,
//! as [`FluidState::from_json`] already reads it), and
//! [`FluidBlockBindings`] writes whichever form the registry holds,
//! so a Bedrock-shaped state reaching the live `FluidStateTable` /
//! block-render / placement callers is the same fluid, not empty.
//!
//! Live output: `FluidStateTable` (worldgen fluid predicates / rule
//! tests / structure pillars, client motion), `FluidBlockBindings`
//! (level data + cache liquid-block binding), `FluidState::from_block`
//! (block render, fluid occupancy), and the mod-fluid read side
//! (`mod_fluid_named` / `mod_fluid_of_bucket` / `mod_fluid_of_block` /
//! `mod_fluids`). Height queries at `y == i32::MAX` have no cell
//! above, so they read the state's own height instead of wrapping
//! to `i32::MIN`. Registering a mod fluid has no production caller yet
//! (tests only), so no mod fluid exists in a shipped run until a
//! registration caller lands; the mod lookups below therefore read a
//! published count first and skip the table lock entirely while it
//! is zero —
//! `from_block` runs for every non-fluid block, not just liquids.
//! `entity_fluid::bedrock_fluid_state` is a
//! separate Bedrock-cell mapping with different absent-depth/clamp
//! semantics; it is not unified with `from_block` here.
use crate::{
    chunk::BlockState,
    compression::invalid,
    registry::{BlockRegistry, BlockStateId},
};
use std::{
    io,
    sync::{
        RwLock,
        atomic::{AtomicUsize, Ordering},
    },
};

/// What a mod's world fluid does when it flows, as `FlowingFluid`'s overridable getters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModFluidRules {
    /// `Fluid.getTickDelay`.
    pub tick_delay: i32,
    /// `FlowingFluid.getDropOff`: the amount lost per block.
    pub drop_off: i32,
    /// `FlowingFluid.getSlopeFindDistance`.
    pub slope_find_distance: i32,
    /// `FlowingFluid.canConvertToSource`.
    pub converts_to_source: bool,
}

/// A world fluid a mod registered: its two registry names, the block that holds it in the
/// world and the bucket that carries it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModFluidType {
    /// `<namespace>:<path>`, which is also its block's id.
    pub id: String,
    /// `<namespace>:flowing_<path>`.
    pub flowing_id: String,
    /// The filled bucket, when the fluid has one.
    pub bucket: Option<String>,
    pub rules: ModFluidRules,
}

/// A registered [`ModFluidType`]: small and copied around as vanilla's kinds are. Saved and
/// cached by name, because its number is only good for this process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModFluid(u16);

/// Leaked so that names stay `&'static str`, as vanilla's are; there is one entry per fluid id.
static MOD_FLUIDS: RwLock<Vec<&'static ModFluidType>> = RwLock::new(Vec::new());

/// `MOD_FLUIDS`' length, published under its write lock on every
/// successful registration. A lookup that reads zero linearizes
/// before the first registration and needs no lock at all; one that
/// reads a count then takes the read lock either blocks until that
/// registration releases the write lock or sees an older table, both
/// of which the locked lookup already allowed. The count only ever
/// grows to the table's length, so it also bounds tick ids alone.
static MOD_FLUID_COUNT: AtomicUsize = AtomicUsize::new(0);

fn mod_fluid_count() -> usize {
    MOD_FLUID_COUNT.load(Ordering::Acquire)
}

fn mod_fluid_table() -> std::sync::RwLockReadGuard<'static, Vec<&'static ModFluidType>> {
    MOD_FLUIDS.read().unwrap_or_else(|e| e.into_inner())
}

/// Registers a mod's fluid before any block table is built from the registry. Registering an id
/// again replaces what it does and keeps its number.
pub fn register_mod_fluid(fluid: ModFluidType) -> Result<ModFluid, ModFluidRegistrationError> {
    let mut table = MOD_FLUIDS.write().unwrap_or_else(|e| e.into_inner());
    let registered = register_in(&mut table, fluid);
    if registered.is_ok() {
        MOD_FLUID_COUNT.store(table.len(), Ordering::Release);
    }
    registered
}

/// A fluid registration was refused without changing the registry.
#[derive(Debug, PartialEq, Eq)]
pub enum ModFluidRegistrationError {
    /// Source or flowing names collide.
    NameCollision,
    /// All process-lifetime fluid identifiers are occupied.
    Capacity,
}
impl std::fmt::Display for ModFluidRegistrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "world fluid registration refused: {self:?}")
    }
}
impl std::error::Error for ModFluidRegistrationError {}

fn register_in(
    table: &mut Vec<&'static ModFluidType>,
    fluid: ModFluidType,
) -> Result<ModFluid, ModFluidRegistrationError> {
    let at = table.iter().position(|known| known.id == fluid.id);
    // Vanilla names (prefixed or bare) resolve vanilla-first in
    // `FluidKind::from_name` / `FluidState::from_block`, so a mod fluid
    // registered under one could never be reached by name or block;
    // an empty name or a bucket another fluid already claims is
    // likewise unreachable. A name without a namespace is rewritten
    // to `minecraft:<path>` by `FluidState::from_json`, so a state
    // saved by `to_json` could never decode back to it. A name that
    // is not a valid namespaced identifier at all (empty path, a
    // second `:`, uppercase or other non-identifier bytes) can never
    // name a registry block or item either: `FluidBlockBindings`
    // would bind it to nothing and `block` would write air for the
    // fluid. The bucket must additionally sit outside `minecraft:`:
    // the bucket callers route bare and `minecraft:` item names to
    // the vanilla bucket table first, so such a bucket (even a
    // non-vanilla `minecraft:oil_bucket`) could never be reached.
    // Refuse all of them up front.
    let namespaced =
        |name: &str| horizon_core::identifier::Identifier::parse_namespaced(name).is_some();
    let vanilla = |name: &str| {
        name.is_empty()
            || FluidKind::ALL.iter().any(|kind| kind.name() == name)
            || matches!(
                name,
                "empty" | "water" | "flowing_water" | "lava" | "flowing_lava"
            )
    };
    if fluid.id == fluid.flowing_id
        || !namespaced(&fluid.id)
        || !namespaced(&fluid.flowing_id)
        || vanilla(&fluid.id)
        || vanilla(&fluid.flowing_id)
        || fluid
            .bucket
            .as_deref()
            .is_some_and(|bucket| !namespaced(bucket) || bucket.starts_with("minecraft:"))
        || table.iter().enumerate().any(|(i, known)| {
            Some(i) != at
                && (known.id == fluid.flowing_id
                    || known.flowing_id == fluid.id
                    || known.flowing_id == fluid.flowing_id
                    || (fluid.bucket.is_some() && known.bucket == fluid.bucket))
        })
    {
        return Err(ModFluidRegistrationError::NameCollision);
    }
    if at.is_none() && table.len() > usize::from(u16::MAX) {
        return Err(ModFluidRegistrationError::Capacity);
    }
    let leaked: &'static ModFluidType = Box::leak(Box::new(fluid));
    match at {
        Some(at) => {
            table[at] = leaked;
            Ok(ModFluid(at as u16))
        }
        None => {
            table.push(leaked);
            Ok(ModFluid((table.len() - 1) as u16))
        }
    }
}

/// Every registered mod fluid, in registration order.
pub fn mod_fluids() -> Vec<(ModFluid, &'static ModFluidType)> {
    // Like the other mod lookups: while no fluid is registered
    // (the shipped run), the published count answers alone and
    // the table lock is never taken.
    if mod_fluid_count() == 0 {
        return Vec::new();
    }
    mod_fluid_table()
        .iter()
        .enumerate()
        .map(|(at, fluid)| (ModFluid(at as u16), *fluid))
        .collect()
}

/// Whether `query` names the registered `id`: exact, or — for a
/// fluid registered in the `minecraft` namespace, which registration
/// allows for any non-vanilla path — the bare / empty-namespace
/// spelling vanilla's `Identifier.parse` defaults to `minecraft`,
/// the same alias the vanilla kinds resolve in
/// [`FluidKind::from_name`] / [`FluidState::from_block`] and
/// `FluidState::from_json` already normalizes. A foreign namespace
/// is never guessed, and a second `:` matches no registered path.
fn registered_name_matches(id: &str, query: &str) -> bool {
    id == query
        || id.strip_prefix("minecraft:").is_some_and(|path| {
            query == path || query.strip_prefix(':') == Some(path)
        })
}

/// The mod fluid whose block or source fluid is `id`.
pub fn mod_fluid_named(id: &str) -> Option<ModFluid> {
    if mod_fluid_count() == 0 {
        return None;
    }
    mod_fluid_table()
        .iter()
        .position(|fluid| registered_name_matches(&fluid.id, id))
        .map(|at| ModFluid(at as u16))
}

/// The mod fluid whose source (`false`) or flowing (`true`) block is `id`.
fn mod_fluid_block_named(id: &str) -> Option<(ModFluid, bool)> {
    if mod_fluid_count() == 0 {
        return None;
    }
    mod_fluid_table().iter().enumerate().find_map(|(at, fluid)| {
        let fluid_id = ModFluid(at as u16);
        if registered_name_matches(&fluid.id, id) {
            Some((fluid_id, false))
        } else if registered_name_matches(&fluid.flowing_id, id) {
            Some((fluid_id, true))
        } else {
            None
        }
    })
}

/// The mod fluid a filled bucket holds.
pub fn mod_fluid_of_bucket(bucket: &str) -> Option<ModFluid> {
    if mod_fluid_count() == 0 {
        return None;
    }
    mod_fluid_table()
        .iter()
        .position(|fluid| fluid.bucket.as_deref() == Some(bucket))
        .map(|at| ModFluid(at as u16))
}

impl ModFluid {
    /// Its place in [`mod_fluids`], for a table built from that list.
    pub const fn index(self) -> usize {
        self.0 as usize
    }
    /// What was registered for this fluid.
    pub fn get(self) -> &'static ModFluidType {
        mod_fluid_table()[usize::from(self.0)]
    }
}
impl serde::Serialize for ModFluid {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.get().id)
    }
}
impl<'de> serde::Deserialize<'de> for ModFluid {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let id = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        mod_fluid_named(&id)
            .ok_or_else(|| serde::de::Error::custom(format!("unregistered mod fluid {id}")))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FluidKind {
    Empty,
    FlowingWater,
    Water,
    FlowingLava,
    Lava,
    /// A mod's fluid, as a source.
    Mod(ModFluid),
    /// A mod's fluid, flowing.
    ModFlowing(ModFluid),
}
impl FluidKind {
    /// Vanilla's registry, in its order. A mod's fluids come after it (`mod_fluids`).
    pub const ALL: [Self; 5] = [
        Self::Empty,
        Self::FlowingWater,
        Self::Water,
        Self::FlowingLava,
        Self::Lava,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Empty => "minecraft:empty",
            Self::FlowingWater => "minecraft:flowing_water",
            Self::Water => "minecraft:water",
            Self::FlowingLava => "minecraft:flowing_lava",
            Self::Lava => "minecraft:lava",
            Self::Mod(fluid) => &fluid.get().id,
            Self::ModFlowing(fluid) => &fluid.get().flowing_id,
        }
    }
    pub fn from_name(name: &str) -> Option<Self> {
        // Bedrock tag snapshots spell vanilla fluids bare (`water`,
        // `flowing_lava`) beside Horizon's namespaced ids, the same
        // spelling `FluidState::from_block` accepts, and vanilla's
        // `Identifier.parse` defaults an empty namespace to
        // `minecraft` (`:water`), as `FluidState::from_json` already
        // does here; a foreign namespace is never guessed vanilla,
        // a second `:` leaves a path no vanilla name matches, and a
        // mod fluid registered in the `minecraft` namespace resolves
        // by the same bare/shorthand alias (`registered_name_matches`),
        // while any other mod fluid's name always carries its
        // namespace (registration refuses bare).
        let bare = match name.split_once(':') {
            Some(("", bare)) => Some(bare),
            Some(_) => None,
            None => Some(name),
        };
        Self::ALL
            .into_iter()
            .find(|kind| {
                kind.name() == name
                    || bare.is_some_and(|bare| {
                        kind.name().strip_prefix("minecraft:") == Some(bare)
                    })
            })
            .or_else(|| {
                // Same scan, in the same order, as the block lookup:
                // source name first, then flowing, per fluid.
                mod_fluid_block_named(name).map(|(fluid, flowing)| {
                    if flowing {
                        Self::ModFlowing(fluid)
                    } else {
                        Self::Mod(fluid)
                    }
                })
            })
    }
    /// Its place in vanilla's fluid registry, the order of [`Self::ALL`]; a mod's fluid has none.
    pub const fn vanilla_index(self) -> Option<u8> {
        Some(match self {
            Self::Empty => 0,
            Self::FlowingWater => 1,
            Self::Water => 2,
            Self::FlowingLava => 3,
            Self::Lava => 4,
            Self::Mod(_) | Self::ModFlowing(_) => return None,
        })
    }
    /// The number a scheduled tick carries: vanilla's registry id, then the mods' fluids. Only
    /// good within a process; a save holds [`Self::name`].
    pub const fn tick_id(self) -> u32 {
        match self {
            Self::Mod(fluid) => 5 + 2 * fluid.0 as u32,
            Self::ModFlowing(fluid) => 6 + 2 * fluid.0 as u32,
            Self::Empty => 0,
            Self::FlowingWater => 1,
            Self::Water => 2,
            Self::FlowingLava => 3,
            Self::Lava => 4,
        }
    }
    /// The kind whose [`Self::tick_id`] is `id`.
    pub fn from_tick_id(id: u32) -> Option<Self> {
        if let Some(&kind) = Self::ALL.get(id as usize) {
            return Some(kind);
        }
        let at = (id - 5) / 2;
        let fluid = ModFluid(u16::try_from(at).ok()?);
        (usize::from(fluid.0) < mod_fluid_count()).then_some(if id % 2 == 1 {
            Self::Mod(fluid)
        } else {
            Self::ModFlowing(fluid)
        })
    }
    /// The mod fluid this is a form of.
    pub const fn mod_fluid(self) -> Option<ModFluid> {
        match self {
            Self::Mod(fluid) | Self::ModFlowing(fluid) => Some(fluid),
            _ => None,
        }
    }
    pub const fn same_family(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Empty, Self::Empty)
                | (
                    Self::Water | Self::FlowingWater,
                    Self::Water | Self::FlowingWater
                )
                | (
                    Self::Lava | Self::FlowingLava,
                    Self::Lava | Self::FlowingLava
                )
        ) || match (self.mod_fluid(), other.mod_fluid()) {
            (Some(a), Some(b)) => a.0 == b.0,
            _ => false,
        }
    }
    /// Its bit in a vanilla fluid tag's mask; a mod's fluid is in none of them.
    pub const fn mask(self) -> u8 {
        match self.vanilla_index() {
            Some(index) => 1 << index,
            None => 0,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FluidState {
    kind: FluidKind,
    amount: u8,
    falling: bool,
}
impl FluidState {
    /// Native fluid states require an object; properties decode leniently.
    pub fn from_json(json: &str) -> io::Result<Self> {
        let value: serde_json::Value =
            serde_json::from_str(json).map_err(|e| invalid(e.to_string()))?;
        let name = value
            .get("id")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| invalid("missing fluid identifier"))?;
        let (namespace, path) = name.split_once(':').unwrap_or(("minecraft", name));
        let name = format!(
            "{}:{path}",
            if namespace.is_empty() {
                "minecraft"
            } else {
                namespace
            }
        );
        let kind =
            FluidKind::from_name(&name).ok_or_else(|| invalid("unknown fluid identifier"))?;
        if kind == FluidKind::Empty {
            return Ok(Self::EMPTY);
        }
        let flowing = matches!(
            kind,
            FluidKind::FlowingWater | FluidKind::FlowingLava | FluidKind::ModFlowing(_)
        );
        // Absent/undecodable properties keep the registered default
        // state the lenient codec starts from: source amount 8 or
        // flowing level 1, and not falling for either form (the same
        // default `fluid_definitions` pins). Defaulting to falling
        // read a property-less `{"id":"minecraft:water"}` as falling
        // source water, which `is_source && !falling` callers reject.
        let mut state = Self {
            kind,
            amount: if flowing { 1 } else { 8 },
            falling: false,
        };
        if let Some(properties) = value
            .get("properties")
            .and_then(serde_json::Value::as_object)
        {
            if let Some(value) = properties
                .get("falling")
                .and_then(serde_json::Value::as_str)
            {
                match value {
                    "true" => state.falling = true,
                    "false" => state.falling = false,
                    _ => {}
                }
            }
            if flowing
                && let Some(value) = properties
                    .get("level")
                    .and_then(serde_json::Value::as_str)
                    .and_then(crate::registry::java_integer)
                    .filter(|v| (1..=8).contains(v))
            {
                state.amount = value as u8;
            }
        }
        Ok(state)
    }
    pub fn to_json(self) -> io::Result<String> {
        let mut value = serde_json::json!({"id": self.kind.name()});
        if self.kind != FluidKind::Empty {
            let mut properties = serde_json::json!({"falling": self.falling.to_string()});
            if !self.is_source() {
                // `new`/serde do not validate `amount`; saturate into
                // the legal level range as `depth`/`own_height` do,
                // or an over-full state would save a level `from_json`
                // rejects and reload as the shallowest flowing state.
                properties["level"] = self.amount.clamp(1, 8).to_string().into();
            }
            value["properties"] = properties;
        }
        serde_json::to_string(&value).map_err(|e| invalid(e.to_string()))
    }
    /// A fluid state from its parts; the empty fluid ignores amount and falling.
    pub const fn new(kind: FluidKind, amount: u8, falling: bool) -> Self {
        if matches!(kind, FluidKind::Empty) {
            return Self::EMPTY;
        }
        Self {
            kind,
            amount,
            falling,
        }
    }
    pub const EMPTY: Self = Self {
        kind: FluidKind::Empty,
        amount: 0,
        falling: false,
    };
    pub const WATER: Self = Self {
        kind: FluidKind::Water,
        amount: 8,
        falling: false,
    };
    pub const fn kind(self) -> FluidKind {
        self.kind
    }
    pub const fn amount(self) -> u8 {
        self.amount
    }
    pub const fn falling(self) -> bool {
        self.falling
    }
    pub const fn is_source(self) -> bool {
        matches!(
            self.kind,
            FluidKind::Water | FluidKind::Lava | FluidKind::Mod(_)
        )
    }
    pub const fn is_full(self) -> bool {
        // Canonicalize like `depth`/`own_height`: a source or falling
        // state is the full cell those read whatever amount a
        // hand-built or serde form carries, and an unvalidated amount
        // above eight saturates to full; only the serde form can
        // carry a non-empty amount on the empty fluid, which is
        // never full.
        !matches!(self.kind, FluidKind::Empty)
            && (self.is_source() || self.falling || self.amount >= 8)
    }
    pub fn height_at<W: FluidHeightWorld>(
        self,
        world: &mut W,
        position: [i32; 3],
    ) -> Result<f32, W::Error> {
        if self.kind == FluidKind::Empty {
            return Ok(0.0);
        }
        // At the top of the coordinate range there is no cell above;
        // wrapping `y + 1` to `i32::MIN` would read that unrelated
        // cell and could report a full surface under same-family
        // fluid that is not above this one.
        let Some(above_y) = position[1].checked_add(1) else {
            return Ok(self.own_height());
        };
        let above = [position[0], above_y, position[2]];
        Ok(if self.kind.same_family(world.fluid(above)?.kind) {
            1.0
        } else {
            self.own_height()
        })
    }
    pub fn camera_height_at<W: FluidHeightWorld>(
        self,
        world: &mut W,
        position: [i32; 3],
    ) -> Result<f32, W::Error> {
        if self.is_source()
            && let Some(above_y) = position[1].checked_add(1)
            && world.sturdy_down([position[0], above_y, position[2]])?
        {
            return Ok(1.0);
        }
        self.height_at(world, position)
    }
    /// Height of this cell alone, canonicalized as `depth` already
    /// is: `new`/serde do not validate `amount`, but every
    /// registered state decodes to amount 8 for a source or falling
    /// fluid and 1..=8 flowing, and the empty fluid has no height
    /// whatever amount a serde form carries. Without this, direct
    /// `height_at` callers read a hand-built source as a shallow
    /// column and an over-full flowing state as taller than a block,
    /// while `fluid_flow`/`fluid_shape` (which re-canonicalize
    /// locally) read the same state as its canonical form.
    pub fn own_height(self) -> f32 {
        let amount = if self.kind == FluidKind::Empty {
            0
        } else if self.is_source() || self.falling {
            8
        } else {
            self.amount.clamp(1, 8)
        };
        // The canonical amount above is always 0..=8, and for every
        // value in that range multiplying by the reciprocal is
        // bit-identical to dividing by 9.0 (pinned exhaustively in
        // `own_height_canonicalizes_unvalidated_amounts`), so the
        // height queries that call this per cell skip the division.
        // Outside 0..=8 the two forms can differ by an ulp, which is
        // why this relies on the canonicalization, not on the raw
        // amount a hand-built or serde state carries.
        f32::from(amount) * (1.0 / 9.0)
    }
    /// The depth byte both editions share: 0 source, 1..=7 flowing
    /// (amount `8 - depth`), 8..=15 falling at full amount. Java calls
    /// it the block's `level`, Bedrock its `liquid_depth`. Reading a
    /// falling depth of 9..=15 folds it to the same full-amount falling
    /// state as 8, so writing it back yields the canonical depth 8 —
    /// the legacy falling variants carry no extra fluid state. A
    /// falling source (the copper-grate / JSON form, `is_source &&
    /// falling`) is likewise depth 8, never 0: writing it as a plain
    /// source would drop the falling flag `own_height`/`to_json`
    /// preserve. Amounts are clamped to the flowing range so a
    /// hand-built state can never index past a level table.
    const fn depth(self) -> u8 {
        if self.is_source() {
            if self.falling { 8 } else { 0 }
        } else {
            8 - match self.amount {
                0 => 1,
                9.. => 8,
                amount => amount,
            } + if self.falling { 8 } else { 0 }
        }
    }
    /// The fluid of one family at depth byte `depth` (see [`Self::depth`]).
    const fn from_depth(source: FluidKind, flowing: FluidKind, depth: u8) -> Self {
        Self {
            kind: if depth == 0 { source } else { flowing },
            amount: if depth == 0 || depth >= 8 {
                8
            } else {
                8 - depth
            },
            falling: depth >= 8,
        }
    }
    pub fn from_block(state: &BlockState) -> io::Result<Self> {
        // (source kind, flowing kind, name already says flowing). The
        // flowing names are Bedrock's; Horizon's registry has only the
        // source names, with the depth in `level`.
        // Bedrock registries also carry bare vanilla names (`water`,
        // `flowing_lava`) and vanilla's empty-namespace shorthand
        // (`:water`, `:kelp`, `:copper_grate`); a foreign namespace
        // is never guessed vanilla, and a second `:` (`::water`,
        // `:mod:water`) leaves a path no vanilla name matches.
        let bare = match state.name.strip_prefix("minecraft:") {
            Some(bare) => bare,
            None if !state.name.contains(':') => state.name.as_str(),
            None => state.name.strip_prefix(':').unwrap_or(""),
        };
        let family = match bare {
            "water" => Some((FluidKind::Water, FluidKind::FlowingWater, false)),
            "flowing_water" => Some((FluidKind::Water, FluidKind::FlowingWater, true)),
            "lava" => Some((FluidKind::Lava, FluidKind::FlowingLava, false)),
            "flowing_lava" => Some((FluidKind::Lava, FluidKind::FlowingLava, true)),
            _ => mod_fluid_block_named(&state.name).map(|(fluid, flowing_name)| {
                (FluidKind::Mod(fluid), FluidKind::ModFlowing(fluid), flowing_name)
            }),
        };
        if let Some((source, flowing, flowing_name)) = family {
            let depth = match state
                .properties
                .get("level")
                .or_else(|| state.properties.get("liquid_depth"))
            {
                Some(value) => value
                    .parse::<u8>()
                    .ok()
                    .filter(|v| *v <= 15)
                    .ok_or_else(|| invalid("invalid liquid block level"))?,
                // Absent depth: a Bedrock source name is depth 0, a
                // flowing name its shallowest flowing depth.
                None if flowing_name => 1,
                None => 0,
            };
            return Ok(Self::from_depth(source, flowing, depth));
        }
        if matches!(
            bare,
            "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass" | "bubble_column"
        ) {
            return Ok(Self::WATER);
        }
        // Bedrock spells the flag `waterlogged_bit` (`1`/`0`, also
        // `true`/`false`); an explicit Java `waterlogged` wins over
        // it, and an undecodable value of either is a data error,
        // never silently dry.
        let wet = match state.properties.get("waterlogged").map(String::as_str) {
            Some("true") => true,
            Some("false") => false,
            Some(_) => return Err(invalid("invalid waterlogged block property")),
            None => match state.properties.get("waterlogged_bit").map(|v| v.trim()) {
                None | Some("0") => false,
                Some("1") => true,
                Some(value) if value.eq_ignore_ascii_case("true") => true,
                Some(value) if value.eq_ignore_ascii_case("false") => false,
                Some(_) => {
                    return Err(invalid("invalid waterlogged_bit block property"));
                }
            },
        };
        // A waterlogged flag on air is a contradictory input, never
        // invented water — the same reading
        // `entity_fluid::bedrock_fluid_state` gives it. The named
        // fluid, a mod fluid registered under an air name, and the
        // always-water blocks already won above, so only a stray
        // flag on a vanilla air cell reaches here; an undecodable
        // flag above is still a data error, not silently dry. A
        // foreign namespace's `air` is a custom block (`bare` is
        // empty for it) and keeps its waterlogged reading.
        if !wet || matches!(bare, "air" | "cave_air" | "void_air") {
            return Ok(Self::EMPTY);
        }
        // The pinned copper-grate blocks use falling source water.
        let falling = matches!(
            bare,
            "copper_grate"
                | "exposed_copper_grate"
                | "weathered_copper_grate"
                | "oxidized_copper_grate"
                | "waxed_copper_grate"
                | "waxed_exposed_copper_grate"
                | "waxed_weathered_copper_grate"
                | "waxed_oxidized_copper_grate"
        );
        Ok(Self {
            falling,
            ..Self::WATER
        })
    }
}
/// `state`'s fluid when its block is a mod fluid's, whose rows copy a vanilla liquid's.
pub fn mod_fluid_of_block(state: &BlockState) -> io::Result<Option<FluidState>> {
    match mod_fluid_block_named(&state.name) {
        Some(_) => FluidState::from_block(state).map(Some),
        None => Ok(None),
    }
}
/// Queries required by fluid surface height and camera immersion. The caller
/// owns block shape/support behavior and world-query failures.
pub trait FluidHeightWorld {
    type Error;
    fn fluid(&mut self, position: [i32; 3]) -> Result<FluidState, Self::Error>;
    fn sturdy_down(&mut self, position: [i32; 3]) -> Result<bool, Self::Error>;
}
#[derive(Debug)]
pub struct FluidStateTable(Vec<FluidState>);
impl FluidStateTable {
    pub fn new(registry: &BlockRegistry) -> io::Result<Self> {
        (0..registry.len())
            .map(|i| FluidState::from_block(registry.state(BlockStateId(i as u32)).unwrap()))
            .collect::<io::Result<Vec<_>>>()
            .map(Self)
    }
    pub fn get(&self, state: BlockStateId) -> Option<FluidState> {
        self.0.get(state.0 as usize).copied()
    }
}

/// Bound identities for converting fluid states into their legacy liquid blocks.
pub struct FluidBlockBindings {
    air: BlockStateId,
    water: [BlockStateId; 16],
    lava: [BlockStateId; 16],
    /// Each mod fluid's block by level, by registration order; none when this registry lacks it.
    mods: Vec<Option<[BlockStateId; 16]>>,
}
impl FluidBlockBindings {
    pub fn new(registry: &BlockRegistry) -> io::Result<Self> {
        // One family's block per depth byte. Horizon's registry holds
        // every depth on the source name (`level`); a Bedrock registry
        // holds depth 0 on the source name and the rest on the flowing
        // name (`liquid_depth`). The Java form is tried first, so a
        // registry that has it binds exactly as before.
        let levels = |name: &str, flowing: Option<&str>| -> io::Result<[BlockStateId; 16]> {
            let default = registry
                .default_state(name)
                .ok_or_else(|| invalid("missing liquid block"))?;
            let mut state = registry.state(default).unwrap().clone();
            let mut result = [default; 16];
            let java = result.iter_mut().enumerate().all(|(level, id)| {
                state.properties.insert("level".into(), level.to_string());
                match registry.id(&state) {
                    Some(found) => {
                        *id = found;
                        true
                    }
                    None => false,
                }
            });
            if java {
                return Ok(result);
            }
            let flowing = flowing.ok_or_else(|| invalid("missing liquid block level"))?;
            let flowing_default = registry
                .default_state(flowing)
                .ok_or_else(|| invalid("missing liquid block"))?;
            for (depth, id) in result.iter_mut().enumerate() {
                let mut state = registry
                    .state(if depth == 0 { default } else { flowing_default })
                    .unwrap()
                    .clone();
                state.properties.remove("level");
                state
                    .properties
                    .insert("liquid_depth".into(), depth.to_string());
                *id = registry
                    .id(&state)
                    .or(if depth == 0 { Some(default) } else { None })
                    .ok_or_else(|| invalid("missing liquid block level"))?;
            }
            Ok(result)
        };
        Ok(Self {
            air: registry
                .default_state("minecraft:air")
                .ok_or_else(|| invalid("missing air block"))?,
            water: levels("minecraft:water", Some("minecraft:flowing_water"))?,
            lava: levels("minecraft:lava", Some("minecraft:flowing_lava"))?,
            mods: mod_fluids()
                .into_iter()
                .map(|(_, fluid)| levels(&fluid.id, Some(&fluid.flowing_id)).ok())
                .collect(),
        })
    }
    pub fn block(&self, state: FluidState) -> BlockStateId {
        if state.kind == FluidKind::Empty {
            return self.air;
        }
        let level = state.depth() as usize;
        if let Some(fluid) = state.kind.mod_fluid() {
            return self
                .mods
                .get(usize::from(fluid.0))
                .copied()
                .flatten()
                .map_or(self.air, |levels| levels[level]);
        }
        if state.kind.same_family(FluidKind::Water) {
            self.water[level]
        } else {
            self.lava[level]
        }
    }
}

/// A fluid state as its parts: kind, amount and falling.
impl From<&FluidState> for (FluidKind, u8, bool) {
    fn from(state: &FluidState) -> Self {
        (state.kind, state.amount, state.falling)
    }
}

/// A fluid state from its parts (`FluidState::new`).
impl From<(FluidKind, u8, bool)> for FluidState {
    fn from((kind, amount, falling): (FluidKind, u8, bool)) -> Self {
        Self::new(kind, amount, falling)
    }
}

#[cfg(test)]
mod mod_fluid_tests {
    use super::*;

    fn oil(id: &str, flowing_id: &str) -> ModFluid {
        register_mod_fluid(ModFluidType {
            id: id.into(),
            flowing_id: flowing_id.into(),
            bucket: Some(format!("{id}_bucket")),
            rules: ModFluidRules {
                tick_delay: 20,
                drop_off: 2,
                slope_find_distance: 2,
                converts_to_source: false,
            },
        })
        .unwrap()
    }
    #[test]
    fn fluid_registration_refuses_collisions_and_capacity_atomically() {
        let a = oil("refusal:oil", "refusal:flowing_oil").get();
        let before = mod_fluids();
        let mut collision = a.clone();
        collision.id = a.flowing_id.clone();
        collision.flowing_id = "refusal:flowing_flowing_oil".into();
        assert_eq!(
            register_mod_fluid(collision),
            Err(ModFluidRegistrationError::NameCollision)
        );
        for (id, _) in before {
            for kind in [FluidKind::Mod(id), FluidKind::ModFlowing(id)] {
                assert_eq!(FluidKind::from_name(kind.name()), Some(kind));
            }
        }
        // Vanilla/empty names and a bucket another fluid claims are
        // refused: each would register a fluid no lookup can reach.
        for (id, flowing_id, bucket) in [
            ("minecraft:water", "refusal:flowing_vanilla", None),
            ("water", "refusal:flowing_bare", None),
            // No namespace: `to_json` would save the bare name and
            // `from_json` would read it back as `minecraft:<path>`.
            ("bare_oil", "refusal:flowing_bare_oil", None),
            ("refusal:ok2", "flowing_bare_oil", None),
            (":leading", "refusal:flowing_leading", None),
            ("refusal:ok", "minecraft:flowing_lava", None),
            ("", "refusal:flowing_empty", None),
            (
                "refusal:bucket_thief",
                "refusal:flowing_bucket_thief",
                a.bucket.clone(),
            ),
            // Not valid namespaced identifiers: no registry block can
            // carry them, so the fluid would bind to air.
            ("refusal:", "refusal:flowing_empty_path", None),
            ("refusal:oil:extra", "refusal:flowing_second_colon", None),
            ("Refusal:oil", "refusal:flowing_uppercase", None),
            ("refusal:ok3", "refusal:flowing oil", None),
            // Buckets the vanilla-first bucket routing can never
            // reach: bare, a vanilla bucket, and any other
            // `minecraft:` item name alike; an invalid identifier
            // bucket names no item at all.
            (
                "refusal:bare_bucket",
                "refusal:flowing_bare_bucket",
                Some("oil_bucket".into()),
            ),
            (
                "refusal:vanilla_bucket",
                "refusal:flowing_vanilla_bucket",
                Some("minecraft:water_bucket".into()),
            ),
            (
                "refusal:minecraft_bucket",
                "refusal:flowing_minecraft_bucket",
                Some("minecraft:oil_bucket".into()),
            ),
            (
                "refusal:invalid_bucket",
                "refusal:flowing_invalid_bucket",
                Some("refusal:oil bucket".into()),
            ),
        ] {
            let mut refused = a.clone();
            refused.id = id.into();
            refused.flowing_id = flowing_id.into();
            refused.bucket = bucket;
            assert_eq!(
                register_mod_fluid(refused),
                Err(ModFluidRegistrationError::NameCollision),
                "{id} / {flowing_id}"
            );
        }
        // The last representable id is valid, and replacement works at capacity.
        let mut almost_full = vec![a; usize::from(u16::MAX)];
        let mut last = a.clone();
        last.id = "refusal:last".into();
        last.flowing_id = "refusal:flowing_last".into();
        last.bucket = None; // the cloned entries already claim a's bucket
        assert_eq!(
            register_in(&mut almost_full, last.clone()),
            Ok(ModFluid(u16::MAX))
        );
        assert_eq!(register_in(&mut almost_full, last), Ok(ModFluid(u16::MAX)));
        // A full process-lifetime table, even if only one fluid is live now.
        let mut table = vec![a; 65536];
        let snapshot = table.clone();
        let mut next = a.clone();
        next.id = "refusal:new".into();
        next.flowing_id = "refusal:flowing_new".into();
        next.bucket = None;
        assert_eq!(
            register_in(&mut table, next),
            Err(ModFluidRegistrationError::Capacity)
        );
        assert_eq!(table, snapshot);
        table.truncate(1);
        assert_eq!(register_in(&mut table, a.clone()), Ok(ModFluid(0)));
    }

    #[test]
    fn fluid_shape_cache_keeps_each_registry_entry_separate() {
        use horizon_core::position::BlockPos;
        struct Above(FluidState);
        impl FluidHeightWorld for Above {
            type Error = std::convert::Infallible;
            fn fluid(&mut self, _: [i32; 3]) -> Result<FluidState, Self::Error> {
                Ok(self.0)
            }
            fn sturdy_down(&mut self, _: [i32; 3]) -> Result<bool, Self::Error> {
                Ok(false)
            }
        }
        let a = FluidState::new(FluidKind::Mod(oil("shape:a", "shape:flowing_a")), 8, false);
        let b = FluidState::new(FluidKind::Mod(oil("shape:b", "shape:flowing_b")), 8, false);
        let water = FluidState::new(FluidKind::Water, 8, false);
        for order in [[a, water, b], [water, b, a], [b, a, water]] {
            let mut cache = crate::fluid_shape::FluidShapeCache::default();
            for state in order {
                let above = if state == a { a } else { FluidState::EMPTY };
                let expected = if state == a {
                    1.0
                } else {
                    f64::from(8.0_f32 / 9.0)
                };
                let shape = cache
                    .shape(&mut Above(above), state, BlockPos::new(0, 0, 0))
                    .unwrap();
                assert_eq!(
                    shape.bounds().unwrap().max(horizon_core::geometry::Axis::Y),
                    expected
                );
            }
        }
    }

    fn block(name: &str, level: u8) -> BlockState {
        BlockState {
            name: name.into(),
            properties: [("level".to_string(), level.to_string())].into(),
        }
    }

    #[test]
    fn a_mod_fluids_block_states_read_as_vanilla_liquids_do() {
        let fluid = oil("test:oil", "test:flowing_oil");
        let source = FluidState::from_block(&block("test:oil", 0)).unwrap();
        assert_eq!(source.kind(), FluidKind::Mod(fluid));
        assert!(source.is_source());
        let flowing = FluidState::from_block(&block("test:oil", 3)).unwrap();
        assert_eq!(flowing.kind(), FluidKind::ModFlowing(fluid));
        assert_eq!((flowing.amount(), flowing.falling()), (5, false));
        let falling = FluidState::from_block(&block("test:oil", 8)).unwrap();
        assert_eq!((falling.amount(), falling.falling()), (8, true));
        assert_eq!(
            FluidState::from_block(&block("test:other", 0)).unwrap(),
            FluidState::EMPTY
        );
        // The flowing block name is the same fluid, not empty, and a
        // depthless flowing block is its shallowest flowing state.
        let flowing_block = FluidState::from_block(&block("test:flowing_oil", 3)).unwrap();
        assert_eq!(flowing_block, flowing);
        assert_eq!(
            mod_fluid_of_block(&block("test:flowing_oil", 3)).unwrap(),
            Some(flowing)
        );
        let depthless = BlockState {
            name: "test:flowing_oil".into(),
            properties: Default::default(),
        };
        assert_eq!(
            FluidState::from_block(&depthless).unwrap().amount(),
            7
        );
    }

    #[test]
    fn bedrock_flowing_blocks_read_as_the_same_fluid_as_java_levels() {
        let bedrock = |name: &str, depth: Option<u8>| BlockState {
            name: name.into(),
            properties: depth
                .map(|depth| [("liquid_depth".to_string(), depth.to_string())].into())
                .unwrap_or_default(),
        };
        // Every depth byte: Bedrock name split and Java `level` agree.
        for depth in 0..=15u8 {
            let java = FluidState::from_block(&block("minecraft:water", depth)).unwrap();
            let name = if depth == 0 {
                "minecraft:water"
            } else {
                "minecraft:flowing_water"
            };
            assert_eq!(
                FluidState::from_block(&bedrock(name, Some(depth))).unwrap(),
                java,
                "water depth {depth}"
            );
            // Falling depths 9..=15 are legacy variants of the same
            // full-amount falling state as 8; they canonicalize to 8
            // on the way back to a block, they do not round-trip.
            assert_eq!(
                java.depth(),
                if depth <= 8 { depth } else { 8 },
                "water depth {depth}"
            );
            if depth >= 8 {
                assert_eq!(
                    (java.amount(), java.falling()),
                    (8, true),
                    "water depth {depth}"
                );
            }
            let java = FluidState::from_block(&block("minecraft:lava", depth)).unwrap();
            let name = if depth == 0 {
                "minecraft:lava"
            } else {
                "minecraft:flowing_lava"
            };
            assert_eq!(
                FluidState::from_block(&bedrock(name, Some(depth))).unwrap(),
                java,
                "lava depth {depth}"
            );
        }
        // Absent depth: source name is a source, flowing name shallowest.
        assert_eq!(
            FluidState::from_block(&bedrock("minecraft:water", None)).unwrap(),
            FluidState::WATER
        );
        let flowing = FluidState::from_block(&bedrock("minecraft:flowing_lava", None)).unwrap();
        assert_eq!(
            (flowing.kind(), flowing.amount(), flowing.falling()),
            (FluidKind::FlowingLava, 7, false)
        );
        // Bare Bedrock names read the same; a foreign namespace does not.
        assert_eq!(
            FluidState::from_block(&bedrock("lava", Some(0))).unwrap(),
            FluidState::new(FluidKind::Lava, 8, false)
        );
        assert_eq!(
            FluidState::from_block(&bedrock("flowing_water", Some(3))).unwrap(),
            FluidState::new(FluidKind::FlowingWater, 5, false)
        );
        assert_eq!(
            FluidState::from_block(&bedrock("kelp", None)).unwrap(),
            FluidState::WATER
        );
        assert_eq!(
            FluidState::from_block(&bedrock("mod:water", Some(0))).unwrap(),
            FluidState::EMPTY
        );
        // The empty-namespace shorthand is the same vanilla block
        // `from_json`/`from_name` read, not a dry cell: source,
        // flowing, always-water and falling-grate forms alike.
        assert_eq!(
            FluidState::from_block(&bedrock(":water", Some(0))).unwrap(),
            FluidState::WATER
        );
        assert_eq!(
            FluidState::from_block(&bedrock(":flowing_water", Some(3))).unwrap(),
            FluidState::new(FluidKind::FlowingWater, 5, false)
        );
        assert_eq!(
            FluidState::from_block(&bedrock(":kelp", None)).unwrap(),
            FluidState::WATER
        );
        let shorthand_grate = BlockState {
            name: ":copper_grate".into(),
            properties: [("waterlogged_bit".to_string(), "1".to_string())].into(),
        };
        let shorthand_fluid = FluidState::from_block(&shorthand_grate).unwrap();
        assert!(shorthand_fluid.is_source() && shorthand_fluid.falling());
        for name in ["::water", ":mod:water"] {
            assert_eq!(
                FluidState::from_block(&bedrock(name, Some(0))).unwrap(),
                FluidState::EMPTY,
                "{name}"
            );
        }
        // Bedrock's `waterlogged_bit` spelling reads as waterlogged,
        // both truthy forms; explicit `waterlogged` wins over it and
        // an undecodable bit is refused, never silently dry.
        let slab = |properties: &[(&str, &str)]| BlockState {
            name: "minecraft:oak_slab".into(),
            properties: properties
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        };
        for bit in ["1", "true", "TRUE"] {
            assert_eq!(
                FluidState::from_block(&slab(&[("waterlogged_bit", bit)])).unwrap(),
                FluidState::WATER,
                "waterlogged_bit={bit}"
            );
        }
        for bit in ["0", "false"] {
            assert_eq!(
                FluidState::from_block(&slab(&[("waterlogged_bit", bit)])).unwrap(),
                FluidState::EMPTY,
                "waterlogged_bit={bit}"
            );
        }
        assert_eq!(
            FluidState::from_block(&slab(&[
                ("waterlogged", "false"),
                ("waterlogged_bit", "1"),
            ]))
            .unwrap(),
            FluidState::EMPTY
        );
        assert!(
            FluidState::from_block(&slab(&[("waterlogged_bit", "banana")])).is_err()
        );
        let grate = BlockState {
            name: "minecraft:copper_grate".into(),
            properties: [("waterlogged_bit".to_string(), "1".to_string())].into(),
        };
        let grate_fluid = FluidState::from_block(&grate).unwrap();
        assert!(grate_fluid.is_source() && grate_fluid.falling());
        // A waterlogged flag on vanilla air invents no water, in
        // either spelling and under any vanilla name form — the
        // same reading `entity_fluid::bedrock_fluid_state` gives
        // `minecraft:air[waterlogged=true]`. An undecodable flag on
        // air is still a data error, and a foreign namespace's
        // `air` is a custom block that keeps its wet reading.
        for name in ["minecraft:air", "air", ":cave_air", "minecraft:void_air"] {
            for (key, value) in [("waterlogged", "true"), ("waterlogged_bit", "1")] {
                let air = BlockState {
                    name: name.into(),
                    properties: [(key.to_string(), value.to_string())].into(),
                };
                assert_eq!(
                    FluidState::from_block(&air).unwrap(),
                    FluidState::EMPTY,
                    "{name} {key}={value}"
                );
            }
        }
        let corrupt_air = BlockState {
            name: "minecraft:air".into(),
            properties: [("waterlogged_bit".to_string(), "banana".to_string())].into(),
        };
        assert!(FluidState::from_block(&corrupt_air).is_err());
        let foreign_air = BlockState {
            name: "mod:air".into(),
            properties: [("waterlogged".to_string(), "true".to_string())].into(),
        };
        assert_eq!(FluidState::from_block(&foreign_air).unwrap(), FluidState::WATER);
        // A depth past the falling range is still refused, either form.
        assert!(FluidState::from_block(&bedrock("minecraft:flowing_water", Some(16))).is_err());
        assert!(FluidState::from_block(&block("minecraft:water", 16)).is_err());
        // Hand-built amounts outside 1..=8 clamp instead of panicking
        // a level-table index in `FluidBlockBindings::block`.
        assert_eq!(
            FluidState::new(FluidKind::FlowingWater, 0, true).depth(),
            15
        );
        assert_eq!(
            FluidState::new(FluidKind::FlowingWater, u8::MAX, false).depth(),
            0
        );
    }

    #[test]
    fn a_mod_fluid_is_its_own_family_and_in_no_vanilla_tag() {
        let a = oil("test:a", "test:flowing_a");
        let b = oil("test:b", "test:flowing_b");
        assert!(FluidKind::Mod(a).same_family(FluidKind::ModFlowing(a)));
        assert!(!FluidKind::Mod(a).same_family(FluidKind::Mod(b)));
        assert!(!FluidKind::Mod(a).same_family(FluidKind::Water));
        assert!(!FluidKind::Water.same_family(FluidKind::ModFlowing(a)));
        assert_eq!(FluidKind::Mod(a).mask(), 0);
    }

    #[test]
    fn names_and_tick_ids_round_trip_and_vanilla_keeps_its_registry_ids() {
        for (id, kind) in FluidKind::ALL.into_iter().enumerate() {
            assert_eq!(kind.tick_id(), id as u32);
            assert_eq!(kind.vanilla_index(), Some(id as u8));
            assert_eq!(kind.mask(), 1 << id);
            assert_eq!(FluidKind::from_tick_id(id as u32), Some(kind));
        }
        let fluid = oil("test:round", "test:flowing_round");
        for kind in [FluidKind::Mod(fluid), FluidKind::ModFlowing(fluid)] {
            assert_eq!(FluidKind::from_name(kind.name()), Some(kind));
            assert_eq!(FluidKind::from_tick_id(kind.tick_id()), Some(kind));
            assert_eq!(kind.vanilla_index(), None);
        }
        assert_eq!(FluidKind::from_tick_id(u32::MAX), None);
        assert_eq!(FluidKind::from_name("test:unregistered"), None);
        // Bare Bedrock tag spellings resolve to the same vanilla kinds
        // `from_block` reads; a foreign namespace is never guessed.
        for kind in FluidKind::ALL {
            let bare = kind.name().strip_prefix("minecraft:").unwrap();
            assert_eq!(FluidKind::from_name(bare), Some(kind), "{bare}");
        }
        assert_eq!(FluidKind::from_name("mod:water"), None);
        // Empty namespace defaults to `minecraft`, the shorthand
        // `from_json` already accepted while `from_name` refused it;
        // a second `:` is never guessed vanilla.
        assert_eq!(FluidKind::from_name(":water"), Some(FluidKind::Water));
        assert_eq!(
            FluidKind::from_name(":flowing_lava"),
            Some(FluidKind::FlowingLava)
        );
        assert_eq!(
            FluidState::from_json(r#"{"id":":water"}"#).unwrap().kind(),
            FluidKind::Water
        );
        assert_eq!(FluidKind::from_name("::water"), None);
        assert_eq!(FluidKind::from_name(":mod:water"), None);
        assert_eq!(FluidKind::from_name("unregistered"), None);
    }

    #[test]
    fn a_minecraft_namespace_mod_fluid_resolves_by_its_bare_spelling() {
        // Registration allows a non-vanilla `minecraft:` path, and
        // `Identifier.parse` defaults a bare / empty-namespace name
        // to `minecraft` — `from_json` already normalizes it — so
        // the name/block lookups must not read that fluid as absent
        // (or its block as dry) under the spelling the vanilla
        // kinds resolve by.
        let fluid = register_mod_fluid(ModFluidType {
            id: "minecraft:bare_alias_oil".into(),
            flowing_id: "minecraft:flowing_bare_alias_oil".into(),
            bucket: None,
            rules: ModFluidRules {
                tick_delay: 20,
                drop_off: 2,
                slope_find_distance: 2,
                converts_to_source: false,
            },
        })
        .unwrap();
        for name in ["bare_alias_oil", ":bare_alias_oil", "minecraft:bare_alias_oil"] {
            assert_eq!(FluidKind::from_name(name), Some(FluidKind::Mod(fluid)), "{name}");
            assert_eq!(mod_fluid_named(name), Some(fluid), "{name}");
            let source = FluidState::from_block(&block(name, 0)).unwrap();
            assert_eq!(source.kind(), FluidKind::Mod(fluid), "{name}");
            assert!(source.is_source(), "{name}");
        }
        for name in [
            "flowing_bare_alias_oil",
            ":flowing_bare_alias_oil",
            "minecraft:flowing_bare_alias_oil",
        ] {
            assert_eq!(
                FluidKind::from_name(name),
                Some(FluidKind::ModFlowing(fluid)),
                "{name}"
            );
            let flowing = FluidState::from_block(&block(name, 3)).unwrap();
            assert_eq!(
                (flowing.kind(), flowing.amount(), flowing.falling()),
                (FluidKind::ModFlowing(fluid), 5, false),
                "{name}"
            );
        }
        // A foreign namespace or a second `:` is never guessed, and
        // the alias is the `minecraft` default only: another
        // namespace's fluid does not resolve bare.
        for name in ["other:bare_alias_oil", "::bare_alias_oil", ":other:bare_alias_oil"] {
            assert_eq!(FluidKind::from_name(name), None, "{name}");
            assert_eq!(mod_fluid_named(name), None, "{name}");
        }
        oil("barealias:oil2", "barealias:flowing_oil2");
        assert_eq!(FluidKind::from_name("oil2"), None);
        assert_eq!(FluidKind::from_name(":oil2"), None);
        assert_eq!(mod_fluid_named("oil2"), None);
    }

    #[test]
    fn registering_an_id_again_keeps_its_number_and_a_saved_state_decodes_by_name() {
        let first = oil("test:again", "test:flowing_again");
        assert_eq!(oil("test:again", "test:flowing_again"), first);
        let state = FluidState::new(FluidKind::ModFlowing(first), 3, false);
        let json = state.to_json().unwrap();
        assert!(json.contains("test:flowing_again"));
        assert_eq!(FluidState::from_json(&json).unwrap(), state);
        let bytes = postcard::to_allocvec(&FluidKind::Mod(first)).unwrap();
        assert_eq!(
            postcard::from_bytes::<FluidKind>(&bytes).unwrap(),
            FluidKind::Mod(first)
        );
    }

    #[test]
    fn own_height_canonicalizes_unvalidated_amounts() {
        // Canonical amounts keep their exact height.
        for amount in 1..=8u8 {
            assert_eq!(
                FluidState::new(FluidKind::FlowingWater, amount, false).own_height(),
                f32::from(amount) / 9.0,
                "flowing amount {amount}"
            );
        }
        assert_eq!(FluidState::WATER.own_height(), 8.0 / 9.0);
        assert_eq!(FluidState::EMPTY.own_height(), 0.0);
        // A source or falling state is the full cell whatever amount
        // a hand-built state carries, as every depth byte decodes it.
        assert_eq!(
            FluidState::new(FluidKind::Water, 0, false).own_height(),
            8.0 / 9.0
        );
        assert_eq!(
            FluidState::new(FluidKind::FlowingLava, 4, true).own_height(),
            8.0 / 9.0
        );
        // Flowing amounts saturate into 1..=8 instead of reading dry
        // at zero or taller than one block above eight.
        assert_eq!(
            FluidState::new(FluidKind::FlowingWater, 0, false).own_height(),
            1.0 / 9.0
        );
        assert_eq!(
            FluidState::new(FluidKind::FlowingWater, u8::MAX, false).own_height(),
            8.0 / 9.0
        );
        // Only the serde form can carry a corrupt empty state (`new`
        // strips it); it still has no height. Pin the fixture fields
        // so it cannot silently degrade to plain `EMPTY`.
        let corrupt_empty: FluidState =
            serde_json::from_str(r#"{"kind":"Empty","amount":255,"falling":true}"#).unwrap();
        assert_eq!(corrupt_empty.amount(), u8::MAX);
        assert!(corrupt_empty.falling());
        assert_eq!(corrupt_empty.own_height(), 0.0);
        // The same saturation in `is_full` and the saved level: an
        // over-full flowing state is full and reloads full, not as
        // the shallowest state; the corrupt empty is never full.
        let over_full = FluidState::new(FluidKind::FlowingWater, u8::MAX, false);
        assert!(over_full.is_full());
        assert!(!corrupt_empty.is_full());
        // The same canonicalization from below: a source or falling
        // state is the full cell `own_height` reads even when a
        // hand-built amount understates it, so `is_source && is_full`
        // callers (bubble-column occupy) agree with the height; a
        // shallow flowing state is still not full.
        assert!(FluidState::new(FluidKind::Water, 0, false).is_full());
        assert!(FluidState::new(FluidKind::FlowingLava, 4, true).is_full());
        assert!(!FluidState::new(FluidKind::FlowingWater, 7, false).is_full());
        assert_eq!(
            FluidState::from_json(&over_full.to_json().unwrap()).unwrap(),
            FluidState::new(FluidKind::FlowingWater, 8, false)
        );
        assert_eq!(
            FluidState::from_json(
                &FluidState::new(FluidKind::FlowingWater, 0, false)
                    .to_json()
                    .unwrap()
            )
            .unwrap()
            .amount(),
            1
        );
        // Exhaustively: every kind (vanilla and a mod fluid's two
        // forms), every raw amount and both falling flags read the
        // canonical amount over 9.0, bit for bit. This is what lets
        // `own_height` multiply by the reciprocal instead of
        // dividing: the two agree on the canonical 0..=8 range the
        // canonicalization guarantees, and this fails if either the
        // canonicalization or that agreement ever breaks. (`new`
        // strips the empty fluid's amount/falling, so its corrupt
        // serde form is pinned separately above.)
        let probe = oil("heightprobe:oil", "heightprobe:flowing_oil");
        let kinds = FluidKind::ALL
            .into_iter()
            .chain([FluidKind::Mod(probe), FluidKind::ModFlowing(probe)]);
        for kind in kinds {
            for amount in 0..=u8::MAX {
                for falling in [false, true] {
                    let canonical = match kind {
                        FluidKind::Empty => 0,
                        FluidKind::Water | FluidKind::Lava | FluidKind::Mod(_) => 8,
                        FluidKind::FlowingWater
                        | FluidKind::FlowingLava
                        | FluidKind::ModFlowing(_) => {
                            if falling {
                                8
                            } else {
                                amount.clamp(1, 8)
                            }
                        }
                    };
                    assert_eq!(
                        FluidState::new(kind, amount, falling)
                            .own_height()
                            .to_bits(),
                        (f32::from(canonical) / 9.0).to_bits(),
                        "{kind:?} amount {amount} falling {falling}"
                    );
                }
            }
        }
    }

    #[test]
    fn height_at_coordinate_top_reads_no_wrapped_cell() {
        // Any world query here is the wrapped `i32::MIN` cell: a
        // same-family fluid or sturdy face there must not make the
        // surface (or camera immersion) full height at `i32::MAX`.
        struct NoAbove;
        impl FluidHeightWorld for NoAbove {
            type Error = std::convert::Infallible;
            fn fluid(&mut self, _: [i32; 3]) -> Result<FluidState, Self::Error> {
                panic!("wrapped cell queried")
            }
            fn sturdy_down(&mut self, _: [i32; 3]) -> Result<bool, Self::Error> {
                panic!("wrapped cell queried")
            }
        }
        let top = [0, i32::MAX, 0];
        assert_eq!(
            FluidState::WATER.height_at(&mut NoAbove, top).unwrap(),
            8.0 / 9.0
        );
        assert_eq!(
            FluidState::WATER.camera_height_at(&mut NoAbove, top).unwrap(),
            8.0 / 9.0
        );
        assert_eq!(
            FluidState::new(FluidKind::FlowingLava, 3, false)
                .height_at(&mut NoAbove, top)
                .unwrap(),
            3.0 / 9.0
        );
    }

    #[test]
    fn from_json_absent_properties_read_the_registered_default_not_falling() {
        // The lenient codec starts from the registered default and
        // applies the properties present: no properties (or none for
        // `falling`, or an undecodable one) is the not-falling
        // default, never falling source/flowing fluid.
        assert_eq!(
            FluidState::from_json(r#"{"id":"minecraft:water"}"#).unwrap(),
            FluidState::WATER
        );
        assert_eq!(
            FluidState::from_json(r#"{"id":"minecraft:lava"}"#).unwrap(),
            FluidState::new(FluidKind::Lava, 8, false)
        );
        for (id, kind) in [
            ("minecraft:flowing_water", FluidKind::FlowingWater),
            ("minecraft:flowing_lava", FluidKind::FlowingLava),
        ] {
            assert_eq!(
                FluidState::from_json(&format!(r#"{{"id":"{id}"}}"#)).unwrap(),
                FluidState::new(kind, 1, false),
                "{id}"
            );
        }
        // A level without `falling` keeps the default; only an
        // explicit `"true"` falls.
        assert_eq!(
            FluidState::from_json(
                r#"{"id":"minecraft:flowing_water","properties":{"level":"5"}}"#
            )
            .unwrap(),
            FluidState::new(FluidKind::FlowingWater, 5, false)
        );
        assert_eq!(
            FluidState::from_json(
                r#"{"id":"minecraft:water","properties":{"falling":"banana"}}"#
            )
            .unwrap(),
            FluidState::WATER
        );
        assert!(
            FluidState::from_json(
                r#"{"id":"minecraft:water","properties":{"falling":"true"}}"#
            )
            .unwrap()
            .falling()
        );
    }

    #[test]
    fn a_falling_source_writes_depth_eight_not_plain_source() {
        // The falling-source form `from_block` (copper grate) and
        // `from_json` produce must keep its falling flag through the
        // depth byte `FluidBlockBindings::block` indexes: depth 0
        // would write back a plain source. A source's amount is
        // canonicalized to full, as `own_height` already reads it,
        // so even an understated hand-built amount writes 8.
        for kind in [FluidKind::Water, FluidKind::Lava] {
            assert_eq!(FluidState::new(kind, 8, false).depth(), 0, "{kind:?}");
            assert_eq!(FluidState::new(kind, 8, true).depth(), 8, "{kind:?}");
            assert_eq!(FluidState::new(kind, 0, true).depth(), 8, "{kind:?}");
        }
        let grate = BlockState {
            name: "minecraft:copper_grate".into(),
            properties: [("waterlogged_bit".to_string(), "1".to_string())].into(),
        };
        let grate_fluid = FluidState::from_block(&grate).unwrap();
        assert!(grate_fluid.is_source() && grate_fluid.falling());
        assert_eq!(grate_fluid.depth(), 8);
        let json_fluid = FluidState::from_json(
            r#"{"id":"minecraft:water","properties":{"falling":"true"}}"#,
        )
        .unwrap();
        assert_eq!(json_fluid.depth(), 8);
        // Reading depth 8 back keeps the full amount and the falling
        // flag (as the flowing kind, per `from_depth`).
        let reread = FluidState::from_depth(
            FluidKind::Water,
            FluidKind::FlowingWater,
            grate_fluid.depth(),
        );
        assert_eq!((reread.amount(), reread.falling()), (8, true));
    }

    #[test]
    fn registration_publishes_the_count_the_lock_free_lookups_read() {
        // The zero-count fast path is only sound if a successful
        // registration publishes a count past its own index before
        // returning; the count never shrinks, so this holds however
        // many fluids other tests register alongside. Every lookup
        // that reads the count first must then still resolve the
        // fluid, and an unregistered name must still miss.
        let fluid = oil("countprobe:oil", "countprobe:flowing_oil");
        assert!(mod_fluid_count() > fluid.index());
        assert_eq!(mod_fluid_named("countprobe:oil"), Some(fluid));
        assert_eq!(
            mod_fluid_block_named("countprobe:flowing_oil"),
            Some((fluid, true))
        );
        assert_eq!(
            mod_fluid_of_bucket("countprobe:oil_bucket"),
            Some(fluid)
        );
        assert_eq!(
            FluidKind::from_name("countprobe:flowing_oil"),
            Some(FluidKind::ModFlowing(fluid))
        );
        assert_eq!(
            FluidKind::from_tick_id(FluidKind::ModFlowing(fluid).tick_id()),
            Some(FluidKind::ModFlowing(fluid))
        );
        // The listing takes the same count-first path, so once a
        // fluid is registered it must not take the empty fast
        // path: this fluid is listed at its own index, by name.
        let listed = mod_fluids();
        assert_eq!(listed[fluid.index()].0, fluid);
        assert_eq!(listed[fluid.index()].1.id, "countprobe:oil");
        assert_eq!(listed[fluid.index()].1.flowing_id, "countprobe:flowing_oil");
        assert_eq!(mod_fluid_named("countprobe:absent"), None);
        assert_eq!(mod_fluid_block_named("countprobe:absent"), None);
        assert_eq!(mod_fluid_of_bucket("countprobe:absent_bucket"), None);
        assert_eq!(FluidKind::from_name("countprobe:absent"), None);
    }
}
