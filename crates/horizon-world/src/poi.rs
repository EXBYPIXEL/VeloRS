//! Vanilla point-of-interest classification for saved block states, and the
//! states mods add to a vanilla type (`extend_poi_types`).
use crate::chunk::BlockState;
use std::{
    cell::Cell,
    marker::PhantomData,
    rc::Rc,
    collections::BTreeMap,
    sync::{
        Mutex, MutexGuard, PoisonError, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

/// A vanilla point-of-interest identity, independent of villager professions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PoiType {
    Armorer,
    Butcher,
    Cartographer,
    Cleric,
    Farmer,
    Fisherman,
    Fletcher,
    Leatherworker,
    Librarian,
    Mason,
    Shepherd,
    Toolsmith,
    Weaponsmith,
    Meeting,
    Home,
    Beehive,
    BeeNest,
    NetherPortal,
    Lodestone,
    TestInstance,
    LightningRod,
}

impl PoiType {
    /// Every vanilla type, in registration order (the order `Ord`
    /// and `job_index` follow).
    pub const ALL: [Self; 21] = [
        Self::Armorer,
        Self::Butcher,
        Self::Cartographer,
        Self::Cleric,
        Self::Farmer,
        Self::Fisherman,
        Self::Fletcher,
        Self::Leatherworker,
        Self::Librarian,
        Self::Mason,
        Self::Shepherd,
        Self::Toolsmith,
        Self::Weaponsmith,
        Self::Meeting,
        Self::Home,
        Self::Beehive,
        Self::BeeNest,
        Self::NetherPortal,
        Self::Lodestone,
        Self::TestInstance,
        Self::LightningRod,
    ];

    /// The type with this saved registry identifier, if vanilla has one.
    pub fn from_id(id: &str) -> Option<Self> {
        // Match the identifier directly instead of scanning `ALL`
        // and calling `id()` on every type: the string match
        // dispatches on length first, so an unknown id (a refusal
        // in `replace`) costs a handful of comparisons, not 21.
        Some(match id {
            "minecraft:armorer" => Self::Armorer,
            "minecraft:butcher" => Self::Butcher,
            "minecraft:cartographer" => Self::Cartographer,
            "minecraft:cleric" => Self::Cleric,
            "minecraft:farmer" => Self::Farmer,
            "minecraft:fisherman" => Self::Fisherman,
            "minecraft:fletcher" => Self::Fletcher,
            "minecraft:leatherworker" => Self::Leatherworker,
            "minecraft:librarian" => Self::Librarian,
            "minecraft:mason" => Self::Mason,
            "minecraft:shepherd" => Self::Shepherd,
            "minecraft:toolsmith" => Self::Toolsmith,
            "minecraft:weaponsmith" => Self::Weaponsmith,
            "minecraft:meeting" => Self::Meeting,
            "minecraft:home" => Self::Home,
            "minecraft:beehive" => Self::Beehive,
            "minecraft:bee_nest" => Self::BeeNest,
            "minecraft:nether_portal" => Self::NetherPortal,
            "minecraft:lodestone" => Self::Lodestone,
            "minecraft:test_instance" => Self::TestInstance,
            "minecraft:lightning_rod" => Self::LightningRod,
            _ => return None,
        })
    }

    /// Saved registry identifier.
    pub fn id(self) -> &'static str {
        match self {
            Self::Armorer => "minecraft:armorer",
            Self::Butcher => "minecraft:butcher",
            Self::Cartographer => "minecraft:cartographer",
            Self::Cleric => "minecraft:cleric",
            Self::Farmer => "minecraft:farmer",
            Self::Fisherman => "minecraft:fisherman",
            Self::Fletcher => "minecraft:fletcher",
            Self::Leatherworker => "minecraft:leatherworker",
            Self::Librarian => "minecraft:librarian",
            Self::Mason => "minecraft:mason",
            Self::Shepherd => "minecraft:shepherd",
            Self::Toolsmith => "minecraft:toolsmith",
            Self::Weaponsmith => "minecraft:weaponsmith",
            Self::Meeting => "minecraft:meeting",
            Self::Home => "minecraft:home",
            Self::Beehive => "minecraft:beehive",
            Self::BeeNest => "minecraft:bee_nest",
            Self::NetherPortal => "minecraft:nether_portal",
            Self::Lodestone => "minecraft:lodestone",
            Self::TestInstance => "minecraft:test_instance",
            Self::LightningRod => "minecraft:lightning_rod",
        }
    }
    /// The compact ordinal of a vanilla village job site, if this is one.
    pub fn job_index(self) -> Option<usize> {
        self.is_job().then_some(self as usize)
    }

    /// Whether this is one of the vanilla village job sites.
    pub fn is_job(self) -> bool {
        matches!(
            self,
            Self::Armorer
                | Self::Butcher
                | Self::Cartographer
                | Self::Cleric
                | Self::Farmer
                | Self::Fisherman
                | Self::Fletcher
                | Self::Leatherworker
                | Self::Librarian
                | Self::Mason
                | Self::Shepherd
                | Self::Toolsmith
                | Self::Weaponsmith
        )
    }
    /// `PoiType.maxTickets`.
    pub fn max_tickets(self) -> usize {
        match self {
            Self::Meeting => 32,
            Self::Beehive
            | Self::BeeNest
            | Self::NetherPortal
            | Self::Lodestone
            | Self::TestInstance
            | Self::LightningRod => 0,
            _ => 1,
        }
    }
    /// `PoiType.validRange` for the village POIs.
    pub fn valid_range(self) -> i32 {
        if self == Self::Meeting { 6 } else { 1 }
    }
}

/// `PoiTypes.register`: saved POI type of a block state, vanilla's first, then
/// the one a mod gave it ([`extend`]).
pub fn saved_poi(state: &BlockState) -> Option<PoiType> {
    vanilla_poi(state).or_else(|| extension(state))
}

/// The POI type vanilla registers a block state under.
/// Vanilla classification without the process-wide mod additions.
pub fn vanilla_poi(state: &BlockState) -> Option<PoiType> {
    use PoiType::*;
    // Bare names are the `minecraft:` name (the snapshot module's
    // Bedrock harmonization); a foreign namespace is not vanilla.
    // One split decides all three spellings, instead of a prefix
    // probe plus a second scan for `:` on every bare name.
    let name = match state.name.split_once(':') {
        Some(("minecraft", name)) => name,
        Some(_) => return None,
        None => &state.name,
    };
    Some(match name {
        "blast_furnace" => Armorer,
        "smoker" => Butcher,
        "cartography_table" => Cartographer,
        "brewing_stand" => Cleric,
        "composter" => Farmer,
        "barrel" => Fisherman,
        "fletching_table" => Fletcher,
        "cauldron" | "lava_cauldron" | "water_cauldron" | "powder_snow_cauldron" => Leatherworker,
        "lectern" => Librarian,
        "stonecutter" => Mason,
        "loom" => Shepherd,
        "smithing_table" => Toolsmith,
        "grindstone" => Weaponsmith,
        "bell" => Meeting,
        "beehive" => Beehive,
        "bee_nest" => BeeNest,
        "nether_portal" => NetherPortal,
        "lodestone" => Lodestone,
        "test_instance_block" => TestInstance,
        // `PoiTypes.HOME`: the `BEDS` tag is exactly the sixteen dyed
        // beds, head half only. A suffix match would also mint a home
        // for `flower_bed` (a flower), `straw_bed`, and any invented
        // `*_bed` a template or a stray `part=head` reaches here with.
        "white_bed" | "orange_bed" | "magenta_bed" | "light_blue_bed" | "yellow_bed"
        | "lime_bed" | "pink_bed" | "gray_bed" | "light_gray_bed" | "cyan_bed"
        | "purple_bed" | "blue_bed" | "brown_bed" | "green_bed" | "red_bed"
        | "black_bed" => {
            if state.properties.get("part").map(String::as_str) != Some("head") {
                return None;
            }
            Home
        }
        // `PoiTypes.LIGHTNING_ROD`: the plain rod and its seven
        // oxidised/waxed variants, not every `*lightning_rod` name.
        "lightning_rod" | "exposed_lightning_rod" | "weathered_lightning_rod"
        | "oxidized_lightning_rod" | "waxed_lightning_rod"
        | "waxed_exposed_lightning_rod" | "waxed_weathered_lightning_rod"
        | "waxed_oxidized_lightning_rod" => LightningRod,
        _ => return None,
    })
}

/// Saved POI type and maximum tickets. Crate-internal: no production
/// save/locate consumer exists yet (the live save path keys POIs by
/// [`PoiType`] itself), so this stays demoted until one lands rather
/// than advertising a dead public surface.
pub(crate) fn poi_type(state: &BlockState) -> Option<(&'static str, i32)> {
    saved_poi(state).map(|poi| (poi.id(), poi.max_tickets() as i32))
}

/// Bedrock harmonization of [`saved_poi`]: classify a Bedrock (or Java
/// template) block name. The alias mapping (lit furnace forms, `portal`,
/// `stonecutter_block`, aux-colour `bed` at its head half) and the
/// classification itself are owned by the prepared-snapshot module
/// ([`PoiSnapshot::classify_bedrock_block`]), the same owner the live
/// Bedrock adapter uses, so generated-structure POIs and live villager
/// POIs cannot diverge — including mod extensions of a vanilla type,
/// which the old direct `vanilla_poi` call here missed. A foreign
/// namespace is not a vanilla block, but it is not unclassifiable
/// either: the live adapter's entry
/// ([`PoiSnapshot::classify_bedrock_state`]) consults the exact-state
/// mod extension for a foreign state, so this entry must too, or a
/// mod block a mod added to a vanilla type classifies live yet
/// vanishes from the generated-structure scan — the divergence the
/// single owner exists to prevent. (The snapshot's name entry
/// short-circuits foreign names before extensions; the fallback
/// below is that consultation, on the same constructed state: the
/// name as given, plus `part` when the caller checked a bed half.)
pub fn bedrock_poi_for_state(block: &str, bed_part: Option<&str>) -> Option<PoiType> {
    if let Some(poi) = PoiSnapshot::classify_bedrock_block(block, bed_part)
        .and_then(|identity| identity.vanilla())
    {
        return Some(poi);
    }
    // The flag first: with no mod additions (the common case)
    // `extension` would answer `None` on it alone, so do not build
    // the constructed state — name and property allocations — only
    // to have it refused unread. One split then decides foreign:
    // a `contains` probe plus a `minecraft:` prefix probe rescans
    // the namespace this split already isolated.
    if HAS_EXTENSIONS.load(Ordering::Acquire)
        && matches!(block.split_once(':'), Some((namespace, _)) if namespace != "minecraft")
    {
        let mut state = BlockState {
            name: block.into(),
            properties: Default::default(),
        };
        if let Some(part) = bed_part {
            state
                .properties
                .insert("part".to_string(), part.to_string());
        }
        return extension(&state);
    }
    None
}

/// [`bedrock_poi_for_state`] with the caller's bed-head check as a flag.
/// Crate-internal: every production caller passes the bed part itself
/// (generated-structure scan) or goes through the snapshot owner
/// (live adapter), so the flag wrapper has no live caller to serve.
pub(crate) fn bedrock_poi(block: &str, bed_head: bool) -> Option<PoiType> {
    bedrock_poi_for_state(block, bed_head.then_some("head"))
}

/// A block state a mod adds to a vanilla POI type (NeoForge's `ExtendPoiTypesEvent`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoiExtension {
    /// The complete block state.
    pub state: BlockState,
    /// The saved identifier of the type asked for (`minecraft:home`).
    pub poi: String,
}

/// The states mods added, replaced as a whole each time the hook is collected.
static EXTENSIONS: RwLock<BTreeMap<BlockState, PoiType>> = RwLock::new(BTreeMap::new());
static HAS_EXTENSIONS: AtomicBool = AtomicBool::new(false);
/// Held while the table is replaced, and by [`with_extensions`] for as long as its
/// table is in use, so one replacement never lands in the middle of another's reads.
static REPLACING: Mutex<()> = Mutex::new(());

thread_local! {
    /// How deep this thread is inside replacements (see [`ReplacingGuard`]).
    static REPLACING_DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// [`REPLACING`], re-entrant on one thread. A replacement started from
/// inside [`with_extensions`]'s `f` — a nested scoped table, or an
/// [`extend`] — must not wait on the lock its own thread already
/// holds: that wait can never end, and it wedges every later
/// replacement behind it. Nested replacements run under the outer
/// one's lock (their restores compose: each puts back the table it
/// found); other threads still wait for the outermost to finish.
// `PhantomData<Rc<()>>`: not `Send`/`Sync`, so the depth it
// decrements on drop is always the thread that incremented it.
// (`PhantomData<*const ()>` would not do: raw pointers are
// `Send`/`Sync`, so a guard moved to another thread would drop
// there, underflow that thread's depth, and leave this thread's
// depth stuck above zero — later replacements here would then
// skip `REPLACING` entirely.)
struct ReplacingGuard(Option<MutexGuard<'static, ()>>, PhantomData<Rc<()>>);

impl ReplacingGuard {
    fn acquire() -> Self {
        if REPLACING_DEPTH.with(Cell::get) > 0 {
            REPLACING_DEPTH.with(|depth| depth.set(depth.get() + 1));
            return Self(None, PhantomData);
        }
        let guard = REPLACING.lock().unwrap_or_else(PoisonError::into_inner);
        REPLACING_DEPTH.with(|depth| depth.set(1));
        Self(Some(guard), PhantomData)
    }
}

impl Drop for ReplacingGuard {
    fn drop(&mut self) {
        REPLACING_DEPTH.with(|depth| depth.set(depth.get() - 1));
        drop(self.0.take());
    }
}

/// Replace the mods' additions with `additions`, in their order. Returns the
/// refusals, one message each: a malformed block-state name or property, an unknown POI
/// type, and a state vanilla or an earlier addition already gives to a
/// different type (the message names the state and both types). Adding a
/// state to the type it already has is a no-op.
/// Called from inside [`with_extensions`]'s `f`, it replaces the scoped
/// table for the rest of the scope; the scope's restore still puts the
/// pre-scope table back when `f` returns.
pub fn extend(additions: Vec<PoiExtension>) -> Vec<String> {
    let _replacing = ReplacingGuard::acquire();
    replace(additions)
}

/// Run `f` with the table replaced by `additions` ([`extend`]'s refusals are its
/// argument), then put the previous table back, even when `f` panics. Other
/// threads' replacements wait until `f` returns; replacements `f`
/// itself starts nest inside this one instead of deadlocking on it.
// hidden: for tests, in this crate and the game's, that need a mod's additions in place
#[doc(hidden)]
pub fn with_extensions<R>(additions: Vec<PoiExtension>, f: impl FnOnce(Vec<String>) -> R) -> R {
    struct Restore(BTreeMap<BlockState, PoiType>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let mut table = EXTENSIONS.write().unwrap_or_else(PoisonError::into_inner);
            *table = std::mem::take(&mut self.0);
            HAS_EXTENSIONS.store(!table.is_empty(), Ordering::Release);
        }
    }
    let _replacing = ReplacingGuard::acquire();
    let _restore = Restore(
        EXTENSIONS
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone(),
    );
    f(replace(additions))
}

fn replace(additions: Vec<PoiExtension>) -> Vec<String> {
    let mut table = BTreeMap::new();
    let mut refusals = Vec::new();
    for mut addition in additions {
        addition.state = normalized(addition.state);
        if !valid_state_name(&addition.state.name)
            || !valid_state_properties(&addition.state)
        {
            refusals.push(format!(
                "invalid block state {} not added to {}",
                describe(&addition.state),
                addition.poi
            ));
            continue;
        }
        let Some(asked) = PoiType::from_id(&addition.poi) else {
            refusals.push(format!(
                "unknown POI type {} asked for {}",
                addition.poi,
                describe(&addition.state)
            ));
            continue;
        };
        // Bedrock alias spellings (`portal`, `lit_blast_furnace`,
        // `bed` at its head half, ...) are vanilla-owned under the
        // harmonization even though `vanilla_poi` — the Java saved
        // spelling — does not own them: without the harmonized
        // owner, an addition for `minecraft:portal` is accepted,
        // `saved_poi` answers the asked type, and the Bedrock
        // classification answers `nether_portal` — the divergence
        // the single classification owner exists to prevent. The
        // harmonized lookup also consults the previous batch's
        // extension table for the part-only state it constructs;
        // that answer is filtered out, so re-registering a state
        // to a new type in a fresh batch is not refused by the
        // batch it replaces. (An alias addition to its harmonized
        // type is a no-op below and is never inserted, so a
        // harmonized answer equal to the old extension is always
        // the old table speaking, never the alias owner.)
        // The generic Bedrock bed carries its half in
        // `head_piece_bit`, not `part` (the snapshot owner translates
        // it, an explicit `part` winning): checking `part` alone let
        // `bed[head_piece_bit=1]` — a home on the live path — be
        // minted as a mod addition to another type, so `saved_poi`
        // answered the asked type while the live classification
        // answered `home`. Derive the effective half the same way.
        // Vanilla's own owner wins over the harmonized one (the
        // `or` order this replaces), so the harmonized lookup —
        // the classification scan, plus the part-only state built
        // only to filter the previous batch out — runs only for a
        // state vanilla does not already own, and that state is
        // built only when the lookup answers: a vanilla-owned
        // addition (a refusal or a no-op) and an unowned mod state
        // pay for neither the scan nor the clone.
        let owner = vanilla_poi(&addition.state)
            .or_else(|| {
                // A foreign namespace can never gain an owner here:
                // the snapshot name entry short-circuits foreign
                // names, so `bedrock_poi_for_state` answers only
                // the previous batch's extension for the part-only
                // state it constructs — and the filter below
                // constructs that same state, repeats that lookup
                // against the unchanged table, and always removes
                // the answer. Skip the scan, both constructed
                // states, and both extension lookups. The colon in
                // the prefix makes this exact (`minecraftx:` is
                // foreign); bare names were normalized above.
                if !addition.state.name.starts_with("minecraft:") {
                    return None;
                }
                let part = addition
                    .state
                    .properties
                    .get("part")
                    .map(String::as_str)
                    .or_else(|| {
                        if addition.state.name != "minecraft:bed" {
                            return None;
                        }
                        match addition
                            .state
                            .properties
                            .get("head_piece_bit")
                            .map(String::as_str)
                        {
                            Some("1" | "true") => Some("head"),
                            Some("0" | "false") => Some("foot"),
                            _ => None,
                        }
                    });
                bedrock_poi_for_state(&addition.state.name, part).filter(|poi| {
                    let mut constructed = BlockState {
                        name: addition.state.name.clone(),
                        properties: Default::default(),
                    };
                    if let Some(part) = part {
                        constructed
                            .properties
                            .insert("part".to_string(), part.to_string());
                    }
                    extension(&constructed) != Some(*poi)
                })
            })
            .or_else(|| table.get(&addition.state).copied());
        match owner {
            Some(owner) if owner != asked => refusals.push(format!(
                "{} is already a {} point of interest, not added to {}",
                describe(&addition.state),
                owner.id(),
                asked.id()
            )),
            Some(_) => {}
            None => {
                table.insert(addition.state, asked);
            }
        }
    }
    let mut current = EXTENSIONS.write().unwrap_or_else(PoisonError::into_inner);
    *current = table;
    HAS_EXTENSIONS.store(!current.is_empty(), Ordering::Release);
    refusals
}

/// The POI type a mod gave a block state ([`extend`]), if any.
pub fn extension(state: &BlockState) -> Option<PoiType> {
    if !HAS_EXTENSIONS.load(Ordering::Acquire) {
        return None;
    }
    let table = EXTENSIONS
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if state.name.contains(':') {
        table.get(state).copied()
    } else {
        // Bare names register under `minecraft:` (see
        // [`normalized`]), but looking one up must not clone the
        // whole state — properties included — just to spell the
        // name out: this runs for every non-vanilla block a scan
        // meets while any mod addition exists. `BlockState` orders
        // by name, then properties, and empty properties order
        // first, so the states registered under the spelled-out
        // name are the contiguous run starting at that bound;
        // compare properties by reference along it.
        let start = BlockState {
            name: format!("minecraft:{}", state.name),
            properties: Default::default(),
        };
        table
            .range(start..)
            .take_while(|(key, _)| {
                key.name.strip_prefix("minecraft:") == Some(state.name.as_str())
            })
            .find(|(key, _)| key.properties == state.properties)
            .map(|(_, poi)| *poi)
    }
}

/// Whether a normalized state name is a well-formed namespaced id: the
/// identifier charset a saved registry id round-trips through (the same
/// one `PoiSnapshot::add` requires of a custom POI name). Without this,
/// a malformed spelling such as `Minecraft:bell` reads as a foreign
/// namespace, slips past vanilla's ownership of the bell, and mints a
/// POI for a state that can never be a real saved block state.
fn valid_state_name(name: &str) -> bool {
    let Some((namespace, path)) = name.split_once(':') else {
        return false;
    };
    !namespace.is_empty()
        && namespace
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
        && !path.is_empty()
        && path.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b"/._-".contains(&b)
        })
}

/// Whether a state's properties can be a real saved block state's:
/// property names are `[a-z0-9_]+` (the charset vanilla enforces when a
/// property is defined) and values are non-empty lowercase tokens.
/// Without this, a malformed spelling such as `red_bed[part=Head]`
/// slips past vanilla's ownership of the bed head (`vanilla_poi`
/// compares `part` exactly) and mints a POI for a state that can
/// never occur, exactly as a malformed name once did.
fn valid_state_properties(state: &BlockState) -> bool {
    state.properties.iter().all(|(name, value)| {
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            && !value.is_empty()
            && value.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b)
            })
    })
}

/// A state with a bare name spelled `minecraft:` (see [`vanilla_poi`]);
/// namespaced states pass through unchanged.
fn normalized(mut state: BlockState) -> BlockState {
    if !state.name.contains(':') {
        state.name = format!("minecraft:{}", state.name);
    }
    state
}

/// A state for a message: `minecraft:bell[attachment=floor,facing=north]`.
fn describe(state: &BlockState) -> String {
    if state.properties.is_empty() {
        return state.name.clone();
    }
    // One allocation sized exactly for the message: collecting a
    // `String` per property, joining them, and formatting the
    // result allocated `properties + 2` times and copied the
    // property text three times over, on every refusal.
    let capacity = state.name.len()
        + 2
        + state
            .properties
            .iter()
            .map(|(name, value)| name.len() + 1 + value.len())
            .sum::<usize>()
        + state.properties.len()
        - 1;
    let mut described = String::with_capacity(capacity);
    described.push_str(&state.name);
    described.push('[');
    for (index, (name, value)) in state.properties.iter().enumerate() {
        if index > 0 {
            described.push(',');
        }
        described.push_str(name);
        described.push('=');
        described.push_str(value);
    }
    described.push(']');
    described
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_extensions_do_not_take_the_table_lock() {
        with_extensions(Vec::new(), |_| {
            let guard = EXTENSIONS.write().unwrap_or_else(PoisonError::into_inner);
            let (send, receive) = std::sync::mpsc::channel();
            let worker = std::thread::spawn(move || {
                send.send(extension(&state("minecraft:hay_block", &[])))
                    .unwrap()
            });
            let answer = receive.recv_timeout(std::time::Duration::from_secs(2));
            drop(guard);
            worker.join().unwrap();
            assert_eq!(answer.unwrap(), None);
        });
    }

    fn state(name: &str, properties: &[(&str, &str)]) -> BlockState {
        BlockState {
            name: name.into(),
            properties: properties
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        }
    }

    #[test]
    fn a_mod_adds_a_blocks_states_to_a_vanilla_type() {
        let hay = state("minecraft:hay_block", &[("axis", "y")]);
        with_extensions(Vec::new(), |_| assert_eq!(saved_poi(&hay), None));
        let additions = ["x", "y", "z"]
            .into_iter()
            .map(|axis| PoiExtension {
                state: state("minecraft:hay_block", &[("axis", axis)]),
                poi: "minecraft:home".into(),
            })
            .collect();
        with_extensions(additions, |refusals| {
            assert_eq!(refusals, Vec::<String>::new());
            assert_eq!(saved_poi(&hay), Some(PoiType::Home));
            assert_eq!(poi_type(&hay), Some(("minecraft:home", 1)));
            assert_eq!(extension(&hay), Some(PoiType::Home));
            // Vanilla's own states are unchanged, and a state the mod did not name stays none.
            assert_eq!(
                poi_type(&state("minecraft:bell", &[])),
                Some(("minecraft:meeting", 32))
            );
            assert_eq!(saved_poi(&state("minecraft:stone", &[])), None);
            // Collecting again replaces the table.
            assert_eq!(replace(Vec::new()), Vec::<String>::new());
            assert_eq!(saved_poi(&hay), None);
        });
    }

    #[test]
    fn the_table_is_put_back_after_a_scoped_replacement() {
        let hay = state("minecraft:hay_block", &[("axis", "y")]);
        let home = vec![PoiExtension {
            state: hay.clone(),
            poi: "minecraft:home".into(),
        }];
        let armorer = vec![PoiExtension {
            state: hay.clone(),
            poi: "minecraft:armorer".into(),
        }];
        with_extensions(home, |_| {
            assert_eq!(saved_poi(&hay), Some(PoiType::Home));
            replace(armorer);
            assert_eq!(saved_poi(&hay), Some(PoiType::Armorer));
        });
        with_extensions(Vec::new(), |_| assert_eq!(saved_poi(&hay), None));
    }

    #[test]
    fn replacing_guard_cannot_leave_its_thread() {
        // Compile-time: each `assert_not_*` only compiles when the
        // trait is absent (a `Send`/`Sync` guard makes the impl
        // choice ambiguous). The guard's drop decrements the
        // thread-local depth, so it must never drop on another
        // thread than the one that acquired it.
        trait AmbiguousIfSend<A> {
            fn check() {}
        }
        impl<T: ?Sized> AmbiguousIfSend<()> for T {}
        impl<T: ?Sized + Send> AmbiguousIfSend<u8> for T {}
        trait AmbiguousIfSync<A> {
            fn check() {}
        }
        impl<T: ?Sized> AmbiguousIfSync<()> for T {}
        impl<T: ?Sized + Sync> AmbiguousIfSync<u8> for T {}
        fn assert_not_send<T: ?Sized>() {
            <T as AmbiguousIfSend<_>>::check()
        }
        fn assert_not_sync<T: ?Sized>() {
            <T as AmbiguousIfSync<_>>::check()
        }
        assert_not_send::<ReplacingGuard>();
        assert_not_sync::<ReplacingGuard>();
    }

    #[test]
    fn replacements_nest_instead_of_deadlocking_on_their_own_lock() {
        // A scoped table whose `f` starts another replacement used to
        // wait forever on `REPLACING`, which its own thread held.
        let hay = state("minecraft:hay_block", &[("axis", "y")]);
        let addition = |poi: &str| {
            vec![PoiExtension {
                state: hay.clone(),
                poi: poi.into(),
            }]
        };
        with_extensions(Vec::new(), |_| {
            with_extensions(addition("minecraft:home"), |_| {
                assert_eq!(saved_poi(&hay), Some(PoiType::Home));
                // A nested scope replaces, then restores the outer table.
                with_extensions(addition("minecraft:armorer"), |refusals| {
                    assert_eq!(refusals, Vec::<String>::new());
                    assert_eq!(saved_poi(&hay), Some(PoiType::Armorer));
                });
                assert_eq!(saved_poi(&hay), Some(PoiType::Home));
                // `extend` inside the scope replaces the scoped table.
                assert_eq!(extend(addition("minecraft:meeting")), Vec::<String>::new());
                assert_eq!(saved_poi(&hay), Some(PoiType::Meeting));
                // A panicking nested scope restores the table it found.
                let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    with_extensions(addition("minecraft:home"), |_| panic!("scoped"));
                }));
                assert!(panicked.is_err());
                assert_eq!(saved_poi(&hay), Some(PoiType::Meeting));
            });
            // The outer scope's restore discards the `extend` inside it.
            assert_eq!(saved_poi(&hay), None);
        });
    }

    #[test]
    fn refusals_name_both_types_and_leave_vanilla_as_it_was() {
        let bell = state("minecraft:bell", &[("attachment", "floor")]);
        let lectern = state("minecraft:lectern", &[("has_book", "false")]);
        let additions = vec![
            PoiExtension {
                state: bell.clone(),
                poi: "minecraft:home".into(),
            },
            PoiExtension {
                state: state("minecraft:stone", &[]),
                poi: "minecraft:nowhere".into(),
            },
            // The type it already has: a no-op, not a refusal.
            PoiExtension {
                state: lectern.clone(),
                poi: "minecraft:librarian".into(),
            },
            // An earlier addition owns the state.
            PoiExtension {
                state: state("minecraft:hay_block", &[("axis", "y")]),
                poi: "minecraft:home".into(),
            },
            PoiExtension {
                state: state("minecraft:hay_block", &[("axis", "y")]),
                poi: "minecraft:meeting".into(),
            },
            PoiExtension {
                state: state("minecraft:hay_block", &[("axis", "y")]),
                poi: "minecraft:home".into(),
            },
            // The rest of the additions still apply.
            PoiExtension {
                state: state("minecraft:hay_block", &[("axis", "x")]),
                poi: "minecraft:armorer".into(),
            },
        ];
        with_extensions(additions, |refusals| {
            assert_eq!(refusals.len(), 3, "{refusals:?}");
            assert!(
                refusals[0].contains("minecraft:bell[attachment=floor]")
                    && refusals[0].contains("minecraft:meeting")
                    && refusals[0].contains("minecraft:home"),
                "{}",
                refusals[0]
            );
            assert!(
                refusals[1].contains("minecraft:nowhere")
                    && refusals[1].contains("minecraft:stone"),
                "{}",
                refusals[1]
            );
            assert!(
                refusals[2].contains("minecraft:hay_block[axis=y]")
                    && refusals[2].contains("minecraft:home")
                    && refusals[2].contains("minecraft:meeting"),
                "{}",
                refusals[2]
            );
            assert_eq!(saved_poi(&bell), Some(PoiType::Meeting));
            assert_eq!(saved_poi(&lectern), Some(PoiType::Librarian));
            assert_eq!(extension(&lectern), None);
            assert_eq!(
                saved_poi(&state("minecraft:hay_block", &[("axis", "y")])),
                Some(PoiType::Home)
            );
            assert_eq!(
                saved_poi(&state("minecraft:hay_block", &[("axis", "x")])),
                Some(PoiType::Armorer)
            );
            assert_eq!(saved_poi(&state("minecraft:stone", &[])), None);
        });
    }

    #[test]
    fn bare_names_are_minecraft_and_foreign_names_are_not_vanilla() {
        assert_eq!(vanilla_poi(&state("bell", &[])), Some(PoiType::Meeting));
        assert_eq!(
            vanilla_poi(&state("red_bed", &[("part", "head")])),
            Some(PoiType::Home)
        );
        assert_eq!(vanilla_poi(&state("custom:bell", &[])), None);
        // A mod addition spelled bare registers under the saved
        // namespaced state, and is found by either spelling.
        let additions = vec![PoiExtension {
            state: state("hay_block", &[("axis", "y")]),
            poi: "minecraft:home".into(),
        }];
        with_extensions(additions, |refusals| {
            assert_eq!(refusals, Vec::<String>::new());
            assert_eq!(
                saved_poi(&state("minecraft:hay_block", &[("axis", "y")])),
                Some(PoiType::Home)
            );
            assert_eq!(
                extension(&state("hay_block", &[("axis", "y")])),
                Some(PoiType::Home)
            );
        });
        // Bare "bell" cannot be claimed for another type: vanilla
        // already owns it as the meeting point.
        let additions = vec![PoiExtension {
            state: state("bell", &[]),
            poi: "minecraft:home".into(),
        }];
        with_extensions(additions, |refusals| {
            assert_eq!(refusals.len(), 1, "{refusals:?}");
            assert!(refusals[0].contains("minecraft:bell"), "{}", refusals[0]);
            assert!(refusals[0].contains("minecraft:meeting"), "{}", refusals[0]);
        });
    }

    #[test]
    fn bare_name_extension_lookup_is_property_exact_among_same_name_states() {
        // The bare-name lookup scans the run of states registered
        // under the spelled-out `minecraft:` name instead of
        // cloning the queried state: it must still match properties
        // exactly — the empty-properties state ordering first must
        // not shadow the others, and a subset/superset of a
        // registered state's properties is a different state.
        let additions = vec![
            PoiExtension {
                state: state("minecraft:hay_block", &[]),
                poi: "minecraft:meeting".into(),
            },
            PoiExtension {
                state: state("minecraft:hay_block", &[("axis", "x")]),
                poi: "minecraft:home".into(),
            },
            PoiExtension {
                state: state("minecraft:hay_block", &[("axis", "y")]),
                poi: "minecraft:armorer".into(),
            },
            // The next name in order bounds the run.
            PoiExtension {
                state: state("minecraft:hay_bale", &[("axis", "y")]),
                poi: "minecraft:farmer".into(),
            },
        ];
        with_extensions(additions, |refusals| {
            assert_eq!(refusals, Vec::<String>::new());
            assert_eq!(extension(&state("hay_block", &[])), Some(PoiType::Meeting));
            assert_eq!(
                extension(&state("hay_block", &[("axis", "x")])),
                Some(PoiType::Home)
            );
            assert_eq!(
                extension(&state("hay_block", &[("axis", "y")])),
                Some(PoiType::Armorer)
            );
            assert_eq!(extension(&state("hay_block", &[("axis", "z")])), None);
            assert_eq!(
                extension(&state("hay_block", &[("axis", "y"), ("extra", "1")])),
                None
            );
            assert_eq!(
                extension(&state("hay_bale", &[("axis", "y")])),
                Some(PoiType::Farmer)
            );
            assert_eq!(extension(&state("hay", &[])), None);
            // The namespaced spelling answers the same.
            assert_eq!(
                extension(&state("minecraft:hay_block", &[("axis", "y")])),
                Some(PoiType::Armorer)
            );
        });
    }

    #[test]
    fn malformed_state_names_are_refused_not_minted() {
        // A malformed spelling reads as a foreign namespace, so it used
        // to slip past vanilla's ownership (`Minecraft:bell` is not the
        // meeting bell to `vanilla_poi`) and mint a POI for a state that
        // can never round-trip through registry-id parsing.
        let malformed = [
            "Minecraft:bell",
            "minecraft:Bell",
            "minecraft:",
            ":bell",
            "minecraft:hay block",
            "",
            "a:b:c",
        ];
        let mut additions: Vec<PoiExtension> = malformed
            .into_iter()
            .map(|name| PoiExtension {
                state: state(name, &[]),
                poi: "minecraft:home".into(),
            })
            .collect();
        // A well-formed foreign namespace is a real mod block and still
        // applies; the refusals do not stop the rest of the batch.
        additions.push(PoiExtension {
            state: state("custom:hay_block", &[]),
            poi: "minecraft:home".into(),
        });
        with_extensions(additions, |refusals| {
            assert_eq!(refusals.len(), malformed.len(), "{refusals:?}");
            for refusal in &refusals {
                assert!(refusal.contains("invalid block state"), "{refusal}");
            }
            assert!(
                refusals[0].contains("Minecraft:bell")
                    && refusals[0].contains("minecraft:home"),
                "{}",
                refusals[0]
            );
            for name in malformed {
                assert_eq!(saved_poi(&state(name, &[])), None, "{name}");
                assert_eq!(extension(&state(name, &[])), None, "{name}");
            }
            assert_eq!(
                saved_poi(&state("custom:hay_block", &[])),
                Some(PoiType::Home)
            );
            assert_eq!(
                saved_poi(&state("minecraft:bell", &[])),
                Some(PoiType::Meeting)
            );
        });
    }

    #[test]
    fn malformed_state_properties_are_refused_not_minted() {
        // `part=Head` is not the bed head to `vanilla_poi`, so it used
        // to slip past vanilla's ownership of `red_bed` and mint a POI
        // for a state that can never occur; likewise `axis=Y`, an
        // empty value, and delimiter-bearing spellings.
        let malformed = [
            state("minecraft:red_bed", &[("part", "Head")]),
            state("minecraft:hay_block", &[("axis", "Y")]),
            state("minecraft:hay_block", &[("axis", "")]),
            state("minecraft:hay_block", &[("Axis", "y")]),
            state("minecraft:hay_block", &[("", "y")]),
            state("minecraft:hay_block", &[("axis", "y,z")]),
        ];
        let mut additions: Vec<PoiExtension> = malformed
            .iter()
            .cloned()
            .map(|state| PoiExtension {
                state,
                poi: "minecraft:armorer".into(),
            })
            .collect();
        // A well-formed state in the same batch still applies.
        additions.push(PoiExtension {
            state: state("minecraft:hay_block", &[("axis", "y")]),
            poi: "minecraft:armorer".into(),
        });
        with_extensions(additions, |refusals| {
            assert_eq!(refusals.len(), malformed.len(), "{refusals:?}");
            for refusal in &refusals {
                assert!(refusal.contains("invalid block state"), "{refusal}");
            }
            for state in &malformed {
                assert_eq!(saved_poi(state), None, "{}", describe(state));
                assert_eq!(extension(state), None, "{}", describe(state));
            }
            assert_eq!(
                saved_poi(&state("minecraft:hay_block", &[("axis", "y")])),
                Some(PoiType::Armorer)
            );
            // The real bed head stays vanilla's home.
            assert_eq!(
                saved_poi(&state("minecraft:red_bed", &[("part", "head")])),
                Some(PoiType::Home)
            );
        });
    }

    #[test]
    fn bedrock_alias_spellings_are_vanilla_owned_not_minted() {
        // `portal`, `lit_blast_furnace`, `stonecutter_block`, and a
        // bed head are Bedrock spellings of vanilla POI blocks:
        // `vanilla_poi` (the Java saved spelling) does not own them,
        // so they used to be accepted as mod additions — `saved_poi`
        // then answered the asked type while the Bedrock
        // classification answered the vanilla type.
        let additions = vec![
            PoiExtension {
                state: state("minecraft:portal", &[]),
                poi: "minecraft:home".into(),
            },
            PoiExtension {
                state: state("lit_blast_furnace", &[]),
                poi: "minecraft:home".into(),
            },
            PoiExtension {
                state: state("minecraft:stonecutter_block", &[]),
                poi: "minecraft:home".into(),
            },
            PoiExtension {
                state: state("minecraft:bed", &[("part", "head")]),
                poi: "minecraft:meeting".into(),
            },
            // The harmonized type itself: a no-op, not a refusal.
            PoiExtension {
                state: state("minecraft:portal", &[]),
                poi: "minecraft:nether_portal".into(),
            },
            // A bed foot is not vanilla-owned; a mod may still add it.
            PoiExtension {
                state: state("minecraft:bed", &[("part", "foot")]),
                poi: "minecraft:meeting".into(),
            },
        ];
        with_extensions(additions, |refusals| {
            assert_eq!(refusals.len(), 4, "{refusals:?}");
            assert!(
                refusals[0].contains("minecraft:portal")
                    && refusals[0].contains("minecraft:nether_portal"),
                "{}",
                refusals[0]
            );
            assert!(
                refusals[1].contains("minecraft:lit_blast_furnace")
                    && refusals[1].contains("minecraft:armorer"),
                "{}",
                refusals[1]
            );
            assert!(
                refusals[2].contains("minecraft:stonecutter_block")
                    && refusals[2].contains("minecraft:mason"),
                "{}",
                refusals[2]
            );
            assert!(
                refusals[3].contains("minecraft:bed[part=head]")
                    && refusals[3].contains("minecraft:home"),
                "{}",
                refusals[3]
            );
            // Nothing was minted for the alias spellings, and the
            // bed-foot addition applies on both paths.
            assert_eq!(saved_poi(&state("minecraft:portal", &[])), None);
            assert_eq!(extension(&state("minecraft:portal", &[])), None);
            assert_eq!(
                bedrock_poi_for_state("minecraft:portal", None),
                Some(PoiType::NetherPortal)
            );
            assert_eq!(
                bedrock_poi_for_state("minecraft:bed", Some("head")),
                Some(PoiType::Home)
            );
            assert_eq!(
                saved_poi(&state("minecraft:bed", &[("part", "foot")])),
                Some(PoiType::Meeting)
            );
            assert_eq!(
                bedrock_poi_for_state("minecraft:bed", Some("foot")),
                Some(PoiType::Meeting)
            );
        });
        // Re-registering a state to a new type in a fresh batch is
        // not refused by the previous batch's table.
        let hay = state("minecraft:hay_block", &[]);
        let addition = |poi: &str| {
            vec![PoiExtension {
                state: hay.clone(),
                poi: poi.into(),
            }]
        };
        with_extensions(addition("minecraft:home"), |refusals| {
            assert_eq!(refusals, Vec::<String>::new());
            with_extensions(addition("minecraft:armorer"), |refusals| {
                assert_eq!(refusals, Vec::<String>::new());
                assert_eq!(saved_poi(&hay), Some(PoiType::Armorer));
            });
        });
    }

    #[test]
    fn bedrock_bed_head_bit_spelling_is_vanilla_owned_not_minted() {
        // The generic Bedrock bed carries its half in
        // `head_piece_bit`: the live classification reads
        // `bed[head_piece_bit=1]` as a home, but the harmonized
        // ownership check in `replace` looked only at `part`, so the
        // head-bit spelling was minted as a mod addition and
        // `saved_poi` answered the asked type where the live path
        // answers `home`. An explicit `part` still wins over the
        // bit, and the foot bit remains addable.
        let additions = vec![
            PoiExtension {
                state: state(
                    "minecraft:bed",
                    &[("color", "14"), ("head_piece_bit", "1")],
                ),
                poi: "minecraft:meeting".into(),
            },
            PoiExtension {
                state: state("bed", &[("head_piece_bit", "true")]),
                poi: "minecraft:armorer".into(),
            },
            // Explicit `part=head` wins over a foot bit.
            PoiExtension {
                state: state(
                    "minecraft:bed",
                    &[("head_piece_bit", "0"), ("part", "head")],
                ),
                poi: "minecraft:meeting".into(),
            },
            // The harmonized type itself: a no-op, not a refusal.
            PoiExtension {
                state: state("minecraft:bed", &[("head_piece_bit", "1")]),
                poi: "minecraft:home".into(),
            },
            // A bed foot is not vanilla-owned; a mod may still add it.
            PoiExtension {
                state: state("minecraft:bed", &[("head_piece_bit", "0")]),
                poi: "minecraft:meeting".into(),
            },
            // Explicit `part=foot` wins over a head bit.
            PoiExtension {
                state: state(
                    "minecraft:bed",
                    &[("head_piece_bit", "1"), ("part", "foot")],
                ),
                poi: "minecraft:armorer".into(),
            },
        ];
        with_extensions(additions, |refusals| {
            assert_eq!(refusals.len(), 3, "{refusals:?}");
            assert!(
                refusals[0].contains("minecraft:bed[color=14,head_piece_bit=1]")
                    && refusals[0].contains("minecraft:home"),
                "{}",
                refusals[0]
            );
            assert!(
                refusals[1].contains("minecraft:bed[head_piece_bit=true]")
                    && refusals[1].contains("minecraft:home"),
                "{}",
                refusals[1]
            );
            assert!(
                refusals[2].contains("minecraft:bed[head_piece_bit=0,part=head]")
                    && refusals[2].contains("minecraft:home"),
                "{}",
                refusals[2]
            );
            // Nothing was minted for the head-bit spelling; the live
            // path reads it as the home it is.
            let head = state("minecraft:bed", &[("head_piece_bit", "1")]);
            assert_eq!(extension(&head), None);
            assert_eq!(
                PoiSnapshot::classify_bedrock_state(&head),
                Some(PoiIdentity::Vanilla(PoiType::Home))
            );
            // The foot additions apply on both paths.
            let foot = state("minecraft:bed", &[("head_piece_bit", "0")]);
            assert_eq!(saved_poi(&foot), Some(PoiType::Meeting));
            assert_eq!(
                PoiSnapshot::classify_bedrock_state(&foot),
                Some(PoiIdentity::Vanilla(PoiType::Meeting))
            );
            let part_foot = state(
                "minecraft:bed",
                &[("head_piece_bit", "1"), ("part", "foot")],
            );
            assert_eq!(saved_poi(&part_foot), Some(PoiType::Armorer));
            assert_eq!(
                PoiSnapshot::classify_bedrock_state(&part_foot),
                Some(PoiIdentity::Vanilla(PoiType::Armorer))
            );
        });
    }

    #[test]
    fn harmonized_owner_lookup_keeps_vanilla_and_previous_batch_semantics() {
        // The harmonized owner is consulted only when vanilla does
        // not own the state, and the part-only state filtering the
        // previous batch out is built only when it answers: a
        // vanilla-owned addition is still refused by its vanilla
        // type, and a state whose part-only spelling the previous
        // batch owned is still re-registerable to a new type.
        let additions = vec![PoiExtension {
            state: state("minecraft:red_bed", &[("part", "head")]),
            poi: "minecraft:meeting".into(),
        }];
        with_extensions(additions, |refusals| {
            assert_eq!(refusals.len(), 1, "{refusals:?}");
            assert!(refusals[0].contains("minecraft:home"), "{}", refusals[0]);
            assert_eq!(
                saved_poi(&state("minecraft:red_bed", &[("part", "head")])),
                Some(PoiType::Home)
            );
        });
        let part_only = state("custom:hay_block", &[("part", "head")]);
        let superset = state("custom:hay_block", &[("axis", "y"), ("part", "head")]);
        with_extensions(
            vec![PoiExtension {
                state: part_only.clone(),
                poi: "minecraft:home".into(),
            }],
            |refusals| {
                assert_eq!(refusals, Vec::<String>::new());
                with_extensions(
                    vec![PoiExtension {
                        state: superset.clone(),
                        poi: "minecraft:meeting".into(),
                    }],
                    |refusals| {
                        assert_eq!(refusals, Vec::<String>::new());
                        assert_eq!(saved_poi(&superset), Some(PoiType::Meeting));
                    },
                );
                assert_eq!(saved_poi(&part_only), Some(PoiType::Home));
            },
        );
    }

    #[test]
    fn tickets_range_and_job_index_cover_every_type() {
        // (type, max_tickets, valid_range, job_index) in registration
        // order: jobs and home hold one ticket at range 1, the meeting
        // point 32 at range 6, non-village types are unclaimable.
        let expected = [
            (PoiType::Armorer, 1, 1, Some(0)),
            (PoiType::Butcher, 1, 1, Some(1)),
            (PoiType::Cartographer, 1, 1, Some(2)),
            (PoiType::Cleric, 1, 1, Some(3)),
            (PoiType::Farmer, 1, 1, Some(4)),
            (PoiType::Fisherman, 1, 1, Some(5)),
            (PoiType::Fletcher, 1, 1, Some(6)),
            (PoiType::Leatherworker, 1, 1, Some(7)),
            (PoiType::Librarian, 1, 1, Some(8)),
            (PoiType::Mason, 1, 1, Some(9)),
            (PoiType::Shepherd, 1, 1, Some(10)),
            (PoiType::Toolsmith, 1, 1, Some(11)),
            (PoiType::Weaponsmith, 1, 1, Some(12)),
            (PoiType::Meeting, 32, 6, None),
            (PoiType::Home, 1, 1, None),
            (PoiType::Beehive, 0, 1, None),
            (PoiType::BeeNest, 0, 1, None),
            (PoiType::NetherPortal, 0, 1, None),
            (PoiType::Lodestone, 0, 1, None),
            (PoiType::TestInstance, 0, 1, None),
            (PoiType::LightningRod, 0, 1, None),
        ];
        assert_eq!(PoiType::ALL.len(), expected.len());
        for (poi, (want, tickets, range, job)) in
            PoiType::ALL.into_iter().zip(expected)
        {
            assert_eq!(poi, want);
            assert_eq!(poi.max_tickets(), tickets, "{}", poi.id());
            assert_eq!(poi.valid_range(), range, "{}", poi.id());
            assert_eq!(poi.job_index(), job, "{}", poi.id());
            assert_eq!(poi.is_job(), job.is_some(), "{}", poi.id());
        }
        // Registration order is the Ord order, and ids are unique.
        let mut sorted = PoiType::ALL;
        sorted.sort();
        assert_eq!(sorted, PoiType::ALL);
        let ids: std::collections::HashSet<_> =
            PoiType::ALL.into_iter().map(PoiType::id).collect();
        assert_eq!(ids.len(), PoiType::ALL.len());
        let hashed: std::collections::HashSet<_> =
            PoiType::ALL.into_iter().collect();
        assert_eq!(hashed.len(), PoiType::ALL.len());
    }

    #[test]
    fn every_vanilla_type_is_found_by_its_id() {
        for poi in PoiType::ALL {
            assert_eq!(PoiType::from_id(poi.id()), Some(poi));
        }
        assert_eq!(PoiType::from_id("minecraft:nowhere"), None);
        assert_eq!(PoiType::from_id("home"), None);
        // Near misses stay unknown: the direct string match must
        // not accept a prefix, suffix, case, or separator variant
        // of a real id.
        for near in [
            "",
            "minecraft:hom",
            "minecraft:home2",
            "minecraft:home ",
            " minecraft:home",
            "Minecraft:home",
            "minecraft:bee-nest",
            "minecraft:bee_nest2",
            "custom:home",
        ] {
            assert_eq!(PoiType::from_id(near), None, "{near}");
        }
    }

    #[test]
    fn saved_poi_types_include_all_cauldron_states() {
        for name in [
            "cauldron",
            "water_cauldron",
            "lava_cauldron",
            "powder_snow_cauldron",
        ] {
            let state = BlockState {
                name: format!("minecraft:{name}"),
                properties: Default::default(),
            };
            assert_eq!(poi_type(&state), Some(("minecraft:leatherworker", 1)));
        }
    }

    #[test]
    fn bedrock_spellings_classify_through_the_horizon_table() {
        assert_eq!(bedrock_poi("minecraft:lit_blast_furnace", false), Some(PoiType::Armorer));
        assert_eq!(bedrock_poi("lit_smoker", false), Some(PoiType::Butcher));
        assert_eq!(bedrock_poi("minecraft:portal", false), Some(PoiType::NetherPortal));
        assert_eq!(bedrock_poi("minecraft:stonecutter_block", false), Some(PoiType::Mason));
        assert_eq!(bedrock_poi("minecraft:bell", false), Some(PoiType::Meeting));
        // The aux-colour bed is a home only at its head half.
        assert_eq!(bedrock_poi("minecraft:bed", true), Some(PoiType::Home));
        assert_eq!(bedrock_poi("minecraft:bed", false), None);
        assert_eq!(bedrock_poi_for_state("red_bed", Some("foot")), None);
        assert_eq!(bedrock_poi_for_state("red_bed", Some("head")), Some(PoiType::Home));
        // A foreign namespace is not a vanilla block, however it is spelled.
        assert_eq!(bedrock_poi("custom:bell", false), None);
        assert_eq!(bedrock_poi("custom:bed", true), None);
        assert_eq!(bedrock_poi("minecraft:stone", false), None);
    }

    #[test]
    fn foreign_namespace_extensions_answer_the_bedrock_name_lookup() {
        // A foreign namespace is not vanilla, but a mod state a mod
        // added to a vanilla type is a POI: the live adapter's entry
        // (`classify_bedrock_state`) answers it from the exact-state
        // extension, so the name lookup the generated-structure scan
        // uses must answer the same, not short-circuit to `None`.
        let additions = vec![PoiExtension {
            state: state("custom:hay_block", &[]),
            poi: "minecraft:home".into(),
        }];
        with_extensions(additions, |refusals| {
            assert_eq!(refusals, Vec::<String>::new());
            assert_eq!(
                PoiSnapshot::classify_bedrock_state(&state("custom:hay_block", &[])),
                Some(PoiIdentity::Vanilla(PoiType::Home))
            );
            assert_eq!(
                bedrock_poi_for_state("custom:hay_block", None),
                Some(PoiType::Home)
            );
            assert_eq!(bedrock_poi("custom:hay_block", false), Some(PoiType::Home));
            // An unregistered foreign name is still not a vanilla block.
            assert_eq!(bedrock_poi_for_state("custom:bell", None), None);
            assert_eq!(bedrock_poi("custom:bed", true), None);
        });
        // The extension was scoped: without it the name is unclassifiable.
        with_extensions(Vec::new(), |_| {
            assert_eq!(bedrock_poi_for_state("custom:hay_block", None), None);
        });
    }

    #[test]
    fn vanilla_namespace_spelling_is_exact() {
        // The single-split namespace decision: bare and `minecraft:`
        // spellings classify, every other colon spelling does not —
        // including a second colon hiding behind the vanilla prefix.
        assert_eq!(vanilla_poi(&state("bell", &[])), Some(PoiType::Meeting));
        assert_eq!(
            vanilla_poi(&state("minecraft:bell", &[])),
            Some(PoiType::Meeting)
        );
        for foreign in [
            "custom:bell",
            "minecraft:bell:extra",
            "minecraft::bell",
            ":bell",
            "bell:",
            ":",
            "minecraft:",
            "minecraft",
        ] {
            assert_eq!(vanilla_poi(&state(foreign, &[])), None, "{foreign}");
        }
    }

    #[test]
    fn foreign_extension_lookup_is_part_exact_and_scoped() {
        // The no-extensions fast path in `bedrock_poi_for_state`
        // must not swallow a real addition, and the constructed
        // state it consults carries exactly the caller's bed part:
        // a head-only addition answers the head lookup alone.
        with_extensions(Vec::new(), |_| {
            assert_eq!(bedrock_poi_for_state("custom:hay_block", Some("head")), None);
            assert_eq!(bedrock_poi_for_state("custom:hay_block", None), None);
        });
        let additions = vec![PoiExtension {
            state: state("custom:hay_block", &[("part", "head")]),
            poi: "minecraft:home".into(),
        }];
        with_extensions(additions, |refusals| {
            assert_eq!(refusals, Vec::<String>::new());
            assert_eq!(
                bedrock_poi_for_state("custom:hay_block", Some("head")),
                Some(PoiType::Home)
            );
            assert_eq!(bedrock_poi_for_state("custom:hay_block", Some("foot")), None);
            assert_eq!(bedrock_poi_for_state("custom:hay_block", None), None);
        });
    }

    #[test]
    fn foreign_namespace_decision_is_exact_not_a_prefix() {
        // The foreign check in `bedrock_poi_for_state` is one
        // split on the first colon: a namespace that merely starts
        // with the vanilla letters is foreign and its extension
        // answers, while a second colon behind the vanilla
        // namespace, an empty namespace, and a bare name are not
        // foreign spellings to consult an extension for.
        let additions = vec![PoiExtension {
            state: state("minecraftx:hay_block", &[]),
            poi: "minecraft:home".into(),
        }];
        with_extensions(additions, |refusals| {
            assert_eq!(refusals, Vec::<String>::new());
            assert_eq!(
                bedrock_poi_for_state("minecraftx:hay_block", None),
                Some(PoiType::Home)
            );
            assert_eq!(bedrock_poi_for_state("minecraft:hay_block:extra", None), None);
            assert_eq!(bedrock_poi_for_state(":hay_block", None), None);
            assert_eq!(bedrock_poi_for_state("hay_block", None), None);
        });
    }

    #[test]
    fn foreign_additions_skip_the_harmonized_owner_without_changing_it() {
        // `replace` no longer runs the harmonized owner lookup for
        // a foreign namespace (it could only answer the previous
        // batch's extension, which the filter always removed):
        // a foreign spelling of a vanilla POI block is still not
        // vanilla-owned, a namespace merely starting with the
        // vanilla letters is still foreign, and re-registering a
        // foreign state to a new type in a fresh batch is still
        // not refused by the batch it replaces.
        let additions = vec![
            PoiExtension {
                state: state("custom:bell", &[]),
                poi: "minecraft:home".into(),
            },
            PoiExtension {
                state: state("custom:portal", &[("part", "head")]),
                poi: "minecraft:meeting".into(),
            },
            PoiExtension {
                state: state("minecraftx:bell", &[]),
                poi: "minecraft:armorer".into(),
            },
        ];
        with_extensions(additions, |refusals| {
            assert_eq!(refusals, Vec::<String>::new());
            assert_eq!(saved_poi(&state("custom:bell", &[])), Some(PoiType::Home));
            assert_eq!(
                bedrock_poi_for_state("custom:bell", None),
                Some(PoiType::Home)
            );
            assert_eq!(
                saved_poi(&state("custom:portal", &[("part", "head")])),
                Some(PoiType::Meeting)
            );
            assert_eq!(
                saved_poi(&state("minecraftx:bell", &[])),
                Some(PoiType::Armorer)
            );
            // The vanilla spellings keep their vanilla owners.
            assert_eq!(
                saved_poi(&state("minecraft:bell", &[])),
                Some(PoiType::Meeting)
            );
            assert_eq!(
                bedrock_poi_for_state("minecraft:portal", None),
                Some(PoiType::NetherPortal)
            );
            // Fresh batch, new types: the previous foreign table
            // does not refuse the re-registration.
            let additions = vec![
                PoiExtension {
                    state: state("custom:bell", &[]),
                    poi: "minecraft:meeting".into(),
                },
                PoiExtension {
                    state: state("custom:portal", &[("part", "head")]),
                    poi: "minecraft:home".into(),
                },
            ];
            with_extensions(additions, |refusals| {
                assert_eq!(refusals, Vec::<String>::new());
                assert_eq!(
                    saved_poi(&state("custom:bell", &[])),
                    Some(PoiType::Meeting)
                );
                assert_eq!(
                    saved_poi(&state("custom:portal", &[("part", "head")])),
                    Some(PoiType::Home)
                );
            });
        });
    }

    #[test]
    fn home_and_lightning_rod_membership_is_exact_not_suffix() {
        // Every dyed bed is a home at its head half and nothing at
        // its foot; names that merely end in `_bed` are not homes
        // even when a caller hands over `part=head` (the adapter
        // stamps it on any block behind its bed-head flag).
        for colour in [
            "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink",
            "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red",
            "black",
        ] {
            let bed = format!("{colour}_bed");
            assert_eq!(
                bedrock_poi_for_state(&bed, Some("head")),
                Some(PoiType::Home),
                "{bed}"
            );
            assert_eq!(bedrock_poi_for_state(&bed, Some("foot")), None, "{bed}");
            assert_eq!(bedrock_poi_for_state(&bed, None), None, "{bed}");
        }
        for not_a_bed in ["flower_bed", "straw_bed", "silver_bed", "invented_bed"] {
            assert_eq!(
                bedrock_poi_for_state(not_a_bed, Some("head")),
                None,
                "{not_a_bed}"
            );
            assert_eq!(
                vanilla_poi(&state(
                    &format!("minecraft:{not_a_bed}"),
                    &[("part", "head")]
                )),
                None,
                "{not_a_bed}"
            );
        }
        // The plain rod and its oxidised/waxed variants classify;
        // lookalike names do not.
        for rod in [
            "lightning_rod",
            "exposed_lightning_rod",
            "weathered_lightning_rod",
            "oxidized_lightning_rod",
            "waxed_lightning_rod",
            "waxed_exposed_lightning_rod",
            "waxed_weathered_lightning_rod",
            "waxed_oxidized_lightning_rod",
        ] {
            assert_eq!(bedrock_poi(rod, false), Some(PoiType::LightningRod), "{rod}");
        }
        for fake in ["fake_lightning_rod", "notlightning_rod", "copper_lightning_rod"] {
            assert_eq!(bedrock_poi(fake, false), None, "{fake}");
        }
    }

    #[test]
    fn describe_is_exact_for_empty_single_and_many_properties() {
        // The single-allocation build must spell the message
        // exactly as the collect/join/format build did: no
        // brackets without properties, `name=value` pairs in
        // property order, comma-joined with no spaces — the
        // refusal tests above only check substrings, so lock the
        // whole string here, including through a real refusal.
        assert_eq!(describe(&state("minecraft:stone", &[])), "minecraft:stone");
        assert_eq!(
            describe(&state("minecraft:bell", &[("attachment", "floor")])),
            "minecraft:bell[attachment=floor]"
        );
        assert_eq!(
            describe(&state(
                "custom:hay_block",
                &[("shape", "inner_left"), ("axis", "y"), ("part", "head")]
            )),
            "custom:hay_block[axis=y,part=head,shape=inner_left]"
        );
        let additions = vec![PoiExtension {
            state: state(
                "minecraft:bed",
                &[("head_piece_bit", "1"), ("color", "14")],
            ),
            poi: "minecraft:meeting".into(),
        }];
        with_extensions(additions, |refusals| {
            assert_eq!(
                refusals,
                vec![
                    "minecraft:bed[color=14,head_piece_bit=1] is already a \
                     minecraft:home point of interest, not added to minecraft:meeting"
                        .to_string()
                ]
            );
        });
    }
}

#[path = "poi_snapshot.rs"]
mod snapshot;
pub use snapshot::{PoiIdentity, PoiSnapshot};
