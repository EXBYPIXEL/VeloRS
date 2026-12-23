//! `Level.tickBlockEntities` helpers: the ticker name a sample is attributed to and the
//! block-ticking test of a level.
//!
//! Bedrock status: the pure surface below is consumed by the
//! production container tick (`src/containers.rs::
//! ContainerStore::tick_all_composter`, driven every server tick by
//! `src/server.rs::tick_containers`): [`ticker_name_bedrock_id`]
//! decides which block entities tick and as what (furnace family /
//! brewing stand / hopper dispatch in `tick_all_composter`, campfire
//! dispatch in `tick_containers` itself; ids with no ticker never
//! tick, and attributed tickers beyond those dispatched kinds —
//! chest, beacon, … — currently reach no dispatch arm and have no
//! production effect yet), and [`block_ticking_at_pure`] gates
//! each one on its chunk not being pending (server: chunk not in the loaded chunk cache),
//! so a furnace/brewing stand/hopper/campfire in an unloaded chunk
//! pauses instead of ticking. Both `pub` fns are retained: each has
//! cross-crate production callers in `src/containers.rs` and
//! `src/server.rs`, so neither is demotable. Note those callers
//! pass a literal `true` level verdict — no ticket-level
//! block-ticking verdict is wired into this gate yet; only the
//! pending-chunk half has production effect today. The horizon-client shim helper
//! `ticker_name` still has zero production callers, so it stays
//! honestly demoted private `#[cfg(test)]` below — kept only so
//! the tests pin shim/pure agreement, never compiled into a game
//! build. (The shim `block_ticking_at` had zero callers even in
//! tests and was deleted; [`block_ticking_at_pure`] is the sole
//! ticking decision.)
//!
//! Bedrock-id pure surface (the seam such a caller uses, no
//! horizon-client types): [`block_ticking_at_pure`] takes the caller's
//! own level-ticking verdict plus a pending-chunk predicate over plain
//! chunk coordinates, and [`ticker_name_bedrock_id`] attributes a ticker
//! from a Bedrock block-entity `id` (`"Chest"`, `"Hopper"`, … — the
//! strings `src/containers.rs::ContainerKind::block_entity_id` emits)
//! or a Bedrock block id (`"minecraft:chest"`, `"lit_furnace"`, …).
//! That also closes the old shim gap in this file: the shim
//! `horizon_client::containers::BlockEntity` has no `Hopper` variant, so
//! `ticker_name` can never attribute a hopper, while the Bedrock-id
//! surface can. (Horizon's copied shim attributed `Chest` to
//! `"hopper"`; harmonized here to `"chest"` so the shim agrees with
//! the Bedrock-id surface and a chest is never dispatched as a
//! hopper.) The private test-only shim below agrees with the pure
//! surface; it is not a second decision owner.
#[cfg(test)]
use horizon_client::containers::BlockEntity;

/// The block-ticking decision over plain data: a position ticks iff the
/// caller's level verdict says its chunk block-ticks and that chunk is
/// not pending (still loading / not yet tickable). `chunk_pending`
/// receives chunk coordinates (`x >> 4`, `z >> 4`, arithmetic shift, so
/// negative positions floor into their chunk).
#[must_use]
pub fn block_ticking_at_pure(
    level_block_ticking: bool,
    chunk_pending: impl Fn(i32, i32) -> bool,
    x: i32,
    z: i32,
) -> bool {
    level_block_ticking && !chunk_pending(x >> 4, z >> 4)
}

/// The ticker a Bedrock block-entity / block id is attributed to while
/// it ticks, or `None` when the id names no ticking block entity this
/// surface knows (never a guessed `"block_entity"` — an unknown or
/// non-ticking id must not be attributed a ticker it does not run).
///
/// Accepts both Bedrock spellings a `src/` caller actually holds: the
/// block-entity `id` from chunk BE NBT / BlockActorData (`"Chest"` —
/// trapped chest shares it there, `"TrappedChest"` in the tree's
/// own parsers — `"BlastFurnace"`, `"BrewingStand"`,
/// `"Hopper"`, …) and the block id, namespaced or
/// not (`"minecraft:chest"`, `"trapped_chest"`, `"lit_furnace"`,
/// `"daylight_detector_inverted"`, coloured `"red_shulker_box"`, …),
/// optionally carrying the well-formed block-state suffix the
/// tree's registry names carry (`"minecraft:furnace[facing_direction=2]"`,
/// the shape `storage.rs::edge_sound` likewise strips): the suffix
/// never changes which ticker a block runs (mode/lit/inverted are
/// separate block ids, gated below), so a state-carrying name must
/// not silently lose its ticker. State keys may carry the
/// `minecraft:` prefix the tree's state tables also emit
/// (`minecraft:furnace[minecraft:facing_direction=2]`); a foreign
/// namespace on a key is a different state, never guessed. The
/// embedded-state spelling the tree also carries puts one space
/// after each comma (`[hanging=0, dripstone_thickness=base]`, the
/// form `block_landing`/`living_fall` trim for); that one space
/// is part of the spelling, any other whitespace is not. A
/// malformed suffix (`chest[]`,
/// `chest[facing]`, a duplicated/contradictory state key (in
/// either prefix spelling), a
/// digit- or underscore-led state name, a value that is neither a
/// number nor a word (`facing_direction=2a`), more states than
/// any vanilla block carries, a suffix longer than any registry
/// name carries, trailing junk after
/// `]`) or one hung on a PascalCase BE id (`Chest[facing_direction=2]` — BE ids carry no
/// states) is not a spelling either surface produces and stays
/// `None`.
/// Names agree with the test-only shim `ticker_name` for every kind
/// both surfaces know. Block-entity ids with no ticker in vanilla
/// (`"Dispenser"`, `"Dropper"`, `"Lectern"`, `"Sign"`, `"Bed"`,
/// `"Banner"`, `"ChiseledBookshelf"` — all emitted
/// by `block_entity_id`) return `None`, never a guessed ticker.
/// Same for `"Barrel"` (lid is viewer-count/block-event driven,
/// unlike the chest lid ticker), `"StructureBlock"` (its block
/// entity never ticks) and `"EndPortal"` (Bedrock render-only
/// block entity; Java has none) — all three were wrongly
/// attributed tickers here before.
#[must_use]
pub fn ticker_name_bedrock_id(id: &str) -> Option<&'static str> {
    // Fast path for every exact BE id: the production
    // dispatch feeds BE ids in every tick (see the module
    // doc), and they carry no namespace and no state suffix,
    // so an exact match here returns the verdict without the
    // general path's two `split_once` scans and its block-id
    // match table. These tables are the sole owner of the
    // PascalCase spellings — the general table below holds
    // only lowercase block ids — so no spelling is decided
    // twice and the two cannot drift. Anything else
    // uppercase-led — a suffix, a namespace, a near-miss or
    // unknown spelling — cannot match an exact literal and
    // returns `None` below without the general path: that
    // path could only attribute it via a lowercase arm (or
    // a lowercase shulker colour) under an exactly
    // `minecraft` namespace, and an uppercase first byte
    // sits in either the name half or the namespace half,
    // so neither can match — the same `None` the old
    // fall-through decided, without its two `split_once`
    // scans and full match table per unknown/corrupt BE id
    // per tick. The dispatched ids (plus `Chest`, fed
    // every tick, attributed here, then reaching no dispatch
    // arm yet — see the module doc) keep their own first
    // match, so no added arm lengthens their comparisons;
    // a non-uppercase first byte (every block id, and any
    // empty/whitespace/bracket-led corrupt id) skips both
    // tables entirely — every exact literal is
    // uppercase-led, so none of them could match anyway.
    // The remaining ticking BE ids
    // and the known non-ticking BE ids (barrel, dispenser,
    // sign, … — fed every tick only to be
    // ignored) follow, instead of paying the full general
    // path per block entity per tick for the same verdict.
    let uppercase_led = id
        .as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_uppercase());
    if uppercase_led {
        match id {
            "Chest" => return Some("chest"),
            "Furnace" => return Some("furnace"),
            "BlastFurnace" => return Some("blast_furnace"),
            "Smoker" => return Some("smoker"),
            "BrewingStand" => return Some("brewing_stand"),
            "Hopper" => return Some("hopper"),
            "Campfire" => return Some("campfire"),
            _ => {}
        }
        match id {
            "TrappedChest" => return Some("trapped_chest"),
            "EnderChest" => return Some("ender_chest"),
            "ShulkerBox" => return Some("shulker_box"),
            "EnchantTable" | "EnchantingTable" => {
                return Some("enchanting_table")
            }
            "Beacon" => return Some("beacon"),
            "Bell" => return Some("bell"),
            "Skull" => return Some("skull"),
            "Music" | "Jukebox" => return Some("jukebox"),
            "PistonArm" => return Some("piston_arm"),
            "MovingBlock" => return Some("moving_block"),
            "Crafter" => return Some("crafter"),
            "DecoratedPot" => return Some("decorated_pot"),
            "DaylightDetector" => return Some("daylight_detector"),
            "MobSpawner" => return Some("mob_spawner"),
            "TrialSpawner" => return Some("trial_spawner"),
            "Vault" => return Some("vault"),
            "Beehive" => return Some("beehive"),
            "CreakingHeart" => return Some("creaking_heart"),
            "DriedGhast" => return Some("dried_ghast"),
            "SculkSensor" | "CalibratedSculkSensor" => {
                return Some("sculk_sensor")
            }
            "SculkShrieker" => return Some("sculk_shrieker"),
            "SculkCatalyst" => return Some("sculk_catalyst"),
            "Conduit" => return Some("conduit"),
            "EndGateway" => return Some("end_gateway"),
            "CommandBlock" => return Some("command_block"),
            "BrushableBlock" => return Some("brushable_block"),
            "PotentSulfur" => return Some("potent_sulfur"),
            "NetherReactor" => return Some("nether_reactor"),
            "Sign" | "Dispenser" | "Dropper" | "Lectern" | "Bed"
            | "Banner" | "ChiseledBookshelf" | "Barrel"
            | "StructureBlock" | "EndPortal" | "Cauldron"
            | "FlowerPot" | "HangingSign" | "Comparator"
            | "Lodestone" | "ItemFrame" | "JigsawBlock"
            | "SculkBlock" | "Shelf" | "CopperGolemStatue" => {
                return None
            }
            _ => {}
        }
        // Uppercase-led miss: see the fast-path comment
        // above — the general path's lowercase arms, shulker
        // colours, and `minecraft` namespace can none of
        // them match, so this is its `None` verdict early.
        return None;
    }
    // Bound the bare-id scan: the longest bare spelling the
    // table below can attribute is 38 bytes
    // (`minecraft:waxed_weathered_copper_chest`; the longest
    // unnamespaced arm is that name's 28 bytes and the longest
    // coloured shulker box is 22), so a longer id can only
    // resolve if a state suffix starts within its first 39
    // bytes. Without one it is `None` either way — return
    // before `split_once('[')` walks an unbounded corrupt id
    // per tick (the suffix side is bounded below by its own
    // byte-length and 64-state caps; the bare side was not).
    // Byte slice, not `str` slice: a multibyte corrupt id
    // must not panic
    // on a char boundary. Ids of 38 bytes or fewer — every
    // bare block id — pay only the length compare.
    if id.len() > 38 && !id.as_bytes()[..39].contains(&b'[') {
        return None;
    }
    // Split off a block-state suffix (see the doc above), but
    // validate it only after the bare half resolves to a ticker
    // below: a foreign, lookalike, or non-ticking id returns
    // `None` either way, so it must not pay for word/value/
    // duplicate validation of a suffix it can never use (this
    // runs per block entity per tick). A ticking id still pays
    // the full validation, so a malformed suffix on one stays
    // `None` exactly as before.
    // Block ids may carry the `minecraft:` namespace; BE ids never
    // do. Any other namespace, a second ':', an empty name half, or
    // a namespaced PascalCase BE id (`minecraft:Chest`,
    // `minecraft:CommandBlock` — block ids are lowercase) is not a
    // real id either spelling produces — never guess a ticker for
    // it (a foreign/modded `foo:chest` is not vanilla).
    let (id, states) = match id.split_once('[') {
        Some((bare, rest)) => (bare, Some(rest)),
        None => (id, None),
    };
    // No separate scan of the name half for a second ':',
    // an uppercase byte, or emptiness: every arm of the
    // match below (and every colour the shulker guard
    // accepts) is a non-empty lowercase literal containing
    // no ':', so such a name matches no arm and returns
    // `None` there — the same verdict the old guard scan
    // gave, without walking the whole name of every valid
    // namespaced id first only to walk it again in the
    // match. The suffix was split off above, so a
    // `minecraft:`-prefixed state key is untouched by this.
    let n = match id.split_once(':') {
        Some(("minecraft", name)) => name,
        Some(_) => return None,
        None => id,
    };
    let ticker = match n {
        "chest" => "chest",
        // The tree's own BE-id parsers accept `"TrappedChest"`
        // (`src/containers.rs`, `src/server.rs`) beside the shared
        // chunk-NBT `"Chest"`; both spellings run the trapped-chest
        // lid/signal ticker, never `None` (which would silently
        // never tick a trapped chest fed under that id).
        "trapped_chest" => "trapped_chest",
        // Copper chest family (the exact ids `storage.rs` treats
        // as chest-sounding live blocks, waxed forms included):
        // same lid-animation ticker as a plain chest. Explicit
        // list, not a `_chest` suffix, so lookalikes
        // (`fake_copper_chest`) stay unattributed.
        "copper_chest" | "exposed_copper_chest"
        | "weathered_copper_chest" | "oxidized_copper_chest"
        | "waxed_copper_chest" | "waxed_exposed_copper_chest"
        | "waxed_weathered_copper_chest"
        | "waxed_oxidized_copper_chest" => "chest",
        "ender_chest" => "ender_chest",
        "shulker_box" => "shulker_box",
        "furnace" | "lit_furnace" => "furnace",
        "blast_furnace" | "lit_blast_furnace" => "blast_furnace",
        "smoker" | "lit_smoker" => "smoker",
        "brewing_stand" => "brewing_stand",
        "hopper" => "hopper",
        // Bedrock chunk-NBT id is `"EnchantTable"` (the tree's
        // container store emits the long `"EnchantingTable"`);
        // both spellings run the book-animation ticker.
        "enchanting_table" => "enchanting_table",
        "beacon" => "beacon",
        // Bell block entity ticks its ring animation in vanilla;
        // Bedrock BE id `"Bell"`, block id `minecraft:bell`.
        "bell" => "bell",
        // Skull block entity ticks in vanilla (Horizon
        // SkullBlockEntity ticker: the dragon-head mouth
        // animation advances server-side while powered);
        // Bedrock BE id `"Skull"`, unified block id
        // `minecraft:skull` (the tree's own spelling,
        // `src/containers.rs`), plus the Java-shaped
        // head/skull block ids and their wall forms. It was
        // missing here, so a caller feeding `"Skull"` got
        // `None` and the head silently never ticked. Explicit
        // list, never a `_skull` suffix: `wither_skull` is the
        // wither projectile entity, not a block entity, and
        // must stay unattributed.
        "skull" | "skeleton_skull"
        | "wither_skeleton_skull" | "zombie_head" | "creeper_head"
        | "dragon_head" | "player_head" | "piglin_head"
        | "skeleton_wall_skull" | "wither_skeleton_wall_skull"
        | "zombie_wall_head" | "creeper_wall_head"
        | "dragon_wall_head" | "player_wall_head"
        | "piglin_wall_head" => "skull",
        // Bedrock chunk-NBT id is `"Music"` (the tree's container
        // store emits `"Jukebox"`); both run the disc ticker.
        "jukebox" => "jukebox",
        // Piston motion tickers: Bedrock `"PistonArm"` drives the
        // arm/moving-block progress and `"MovingBlock"` the carried
        // block (Horizon's moving-piston ticker, harmonized). In
        // Bedrock the `PistonArm` block entity sits on the piston
        // base blocks themselves (`piston` / `sticky_piston` are
        // its savegame hosts), not on the arm-collision technical
        // blocks, which hold no block entity: attributing the
        // collision blocks a ticker (and the bases none, as here
        // before) ticked the head position and silently never
        // ticked a piston fed under its block id.
        "piston" | "sticky_piston" => "piston_arm",
        // Java/Horizon's block id for the same moving-piston block
        // entity is `moving_piston` (the tree's own collision /
        // support tables accept it beside Bedrock `moving_block`);
        // it was missing here, so a caller feeding that spelling
        // got `None` and the carried block silently never ticked.
        "moving_block" | "movingblock" | "moving_piston" => "moving_block",
        "crafter" => "crafter",
        // Decorated pot ticks its wobble animation in vanilla
        // (Horizon DecoratedPotBlockEntity ticker; the tree's own
        // pot code carries the WobbleStyle block event it decays).
        // It was missing here, so the production caller feeding
        // `block_entity_id`'s `"DecoratedPot"` got `None` and the
        // pot silently never ticked.
        "decorated_pot" => "decorated_pot",
        "campfire" | "soul_campfire" => "campfire",
        "daylight_detector" | "daylight_detector_inverted" => {
            "daylight_detector"
        }
        "spawner" | "mob_spawner" => "mob_spawner",
        "trial_spawner" => "trial_spawner",
        "vault" => "vault",
        "beehive" | "bee_nest" => "beehive",
        "creaking_heart" => "creaking_heart",
        // Dried ghast ticks its rehydration timer in vanilla
        // (the countdown between hydration stages runs per
        // tick once started); the block id is in the tree's
        // newest registry (`dried_ghast` beside `copper_chest`
        // / `shelf`) but was missing here, so a caller feeding
        // either spelling got `None` and the ghast silently
        // never ticked. (No `src/` caller emits it yet —
        // parity only, no dispatch change, like
        // `potent_sulfur` below. The shelf / copper-golem-statue
        // block entities of the same drops run no ticker and
        // stay `None`.)
        "dried_ghast" => "dried_ghast",
        "sculk_sensor"
        | "calibrated_sculk_sensor" => "sculk_sensor",
        "sculk_shrieker" => "sculk_shrieker",
        "sculk_catalyst" => "sculk_catalyst",
        "conduit" => "conduit",
        "end_gateway" => "end_gateway",
        // Only the repeating (AUTO) command block runs a block-entity
        // ticker (Horizon `CommandBlock.getTicker`: AUTO only; the
        // tree's `horizon-client-lib/src/command_block.rs` likewise
        // gives chain `tick_action => None` and impulse a redstone
        // edge, never a per-tick ticker). Attributing the impulse /
        // chain block ids a ticker would tick them every tick. The
        // bare BE id `"CommandBlock"` carries no mode (it lives in
        // the BE NBT), so it stays attributed and a caller feeding
        // that spelling must gate dispatch on the stored mode.
        "repeating_command_block" => "command_block",
        // `brushable_block` is the Horizon/Java block-entity
        // type id (`horizon-client-core` TYPES, structure NBT
        // `id`); it was missing, so a caller feeding that
        // spelling got `None` and the brushable block silently
        // never ticked its dusting progress.
        "brushable_block" | "suspicious_sand"
        | "suspicious_gravel" => "brushable_block",
        // Horizon's copied shim ticker (`ticker_name` below)
        // attributes `PotentSulfur` to `"potent_sulfur"`; the
        // Bedrock-id surface must agree or a caller feeding that
        // id would silently never tick it. (No `src/` caller
        // emits it yet — parity only, no dispatch change.)
        "potent_sulfur" => "potent_sulfur",
        // Bedrock-only nether reactor core: its block entity
        // ticks the reaction `Progress` (900 ticks) while
        // initialized. It was missing here, so a caller feeding
        // the chunk-NBT id `"NetherReactor"` or the registry
        // block id `minecraft:netherreactor` got `None` and the
        // reactor silently never ticked. (The display-name
        // spelling `nether_reactor_core` is not a real id.)
        "netherreactor" => "nether_reactor",
        // Only real dye colours (incl. Bedrock `silver` and
        // Bedrock's undyed box, `undyed_shulker_box` — the
        // default-colour block id Bedrock emits where Java has
        // plain `shulker_box`): a bare `_shulker_box` suffix
        // also matched corrupt/custom lookalikes
        // (`plaid_shulker_box`), attributing a ticker no
        // vanilla block entity runs. This guard arm sits last,
        // after every exact arm: no exact arm names a coloured
        // shulker box, so the meaning is unchanged, but exact
        // block ids no longer pay this arm's suffix scan and
        // colour matching before reaching their own arm (the
        // per-tick BE ids never reach this table at all).
        _ if n.strip_suffix("_shulker_box").is_some_and(|colour| {
            matches!(
                colour,
                "white" | "orange" | "magenta" | "light_blue" | "yellow"
                    | "lime" | "pink" | "gray" | "light_gray" | "silver"
                    | "cyan" | "purple" | "blue" | "brown" | "green"
                    | "red" | "black" | "undyed"
            )
        }) =>
        {
            "shulker_box"
        }
        _ => return None,
    };
    if let Some(rest) = states {
        // Only a lowercase block-id shape may carry a suffix:
        // a PascalCase BE id with one is malformed and already
        // returned `None` above, since this table holds only
        // lowercase arms and the coloured-shulker guard.
        let states = rest.strip_suffix(']')?;
        // Bound the suffix scan by byte length, not only by
        // state count: the 64-state cap below does not stop
        // one state with a megabyte-long key or value (or 64
        // of them, each duplicate-checked against the rest)
        // from being walked byte by byte per tick on a
        // ticking id. 1024 bytes is far beyond the longest
        // suffix this surface accepts in its tests (the
        // synthetic 64-state maximum, ~373 bytes) and any
        // registry name; the length check is O(1), so a
        // longer corrupt suffix is `None` without a scan.
        if states.len() > 1024 {
            return None;
        }
        // Real state names start with a letter; values are a
        // number or a word (`facing_direction=2`,
        // `waterlogged=false`). A digit/underscore-led name or
        // a mixed value (`2a`) is no registry spelling.
        let word_ok = |t: &str| {
            t.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
                && t.bytes().all(|b| {
                    b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || b == b'_'
                })
        };
        let value_ok = |t: &str| {
            word_ok(t)
                || (!t.is_empty()
                    && t.bytes().all(|b| b.is_ascii_digit()))
        };
        // A registry name is a state map: a repeated key
        // (worst case contradictory, `facing_direction=2,
        // facing_direction=3`) is malformed, never guessed.
        // The tree's state tables also emit keys with the
        // `minecraft:` prefix; canonicalise before the word
        // check and the duplicate check, so
        // `facing_direction=2` beside
        // `minecraft:facing_direction=3` is the same
        // duplicated/contradictory key, never two states.
        // A foreign prefix keeps its colon and fails
        // `word_ok` below.
        let canon: fn(&str) -> &str =
            |k| k.strip_prefix("minecraft:").unwrap_or(k);
        // The embedded-state spelling puts one space after
        // each comma (see the doc above): strip exactly that
        // one space from every pair after the first, so
        // `facing_direction=2, facing_direction=3` is still
        // one duplicated/contradictory key. A second space,
        // or one after `[`, stays in the key and fails
        // `word_ok` below.
        let unspace: fn(usize, &str) -> &str = |i, pair| {
            if i > 0 {
                pair.strip_prefix(' ').unwrap_or(pair)
            } else {
                pair
            }
        };
        // Single pass over the suffix, seen keys in a fixed
        // stack array: no allocation on the per-tick path
        // and linear in the suffix length. (Rescanning the
        // earlier pairs for every pair, as before, re-split
        // and re-scanned the whole prefix each time —
        // quadratic in a long corrupt suffix.) No vanilla
        // block carries anywhere near 64 states, so a
        // longer suffix is no registry spelling and stays
        // `None` instead of being walked pair by pair.
        let mut seen: [&str; 64] = [""; 64];
        let mut seen_len = 0usize;
        for (i, pair) in states.split(',').enumerate() {
            let Some((k, v)) = unspace(i, pair).split_once('=')
            else {
                return None;
            };
            let k = canon(k);
            if !word_ok(k)
                || !value_ok(v)
                || seen[..seen_len].contains(&k)
                || seen_len == seen.len()
            {
                return None;
            }
            seen[seen_len] = k;
            seen_len += 1;
        }
    }
    Some(ticker)
}

/// The block entity type a sample is attributed to while its ticker runs.
/// Zero production callers in the tree and no `Hopper` variant on the
/// shim enum; private test-only parity pin (compile-enforced: no
/// caller outside this module's tests can name it) — Bedrock callers
/// use [`ticker_name_bedrock_id`] instead.
#[cfg(test)]
fn ticker_name(entity: &BlockEntity) -> &'static str {
    // No second ticker table: delegate to the sole decision owner
    // via each variant's Bedrock block-entity id, so shim/pure
    // agreement holds by construction and cannot drift. Only the
    // shim-only `Mod` kind and unknown variants (no Bedrock id)
    // keep their shim names.
    let bedrock_id = match entity {
        BlockEntity::Chest(_) => "Chest",
        BlockEntity::Crafter(_) => "Crafter",
        BlockEntity::Jukebox(_) => "Jukebox",
        BlockEntity::Beacon(_) => "Beacon",
        BlockEntity::CreakingHeart(_) => "CreakingHeart",
        BlockEntity::Spawner(_) => "MobSpawner",
        BlockEntity::TrialSpawner(_) => "TrialSpawner",
        BlockEntity::Vault(_) => "Vault",
        BlockEntity::Beehive(_) => "Beehive",
        BlockEntity::Furnace(_) => "Furnace",
        BlockEntity::Brewing(_) => "BrewingStand",
        BlockEntity::DaylightDetector => "DaylightDetector",
        BlockEntity::Campfire(_) => "Campfire",
        BlockEntity::PotentSulfur(_) => "PotentSulfur",
        BlockEntity::Mod(_) => return "mod_block_entity",
        _ => return "block_entity",
    };
    ticker_name_bedrock_id(bedrock_id).unwrap_or("block_entity")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pure_ticking_needs_level_and_not_pending_chunk() {
        let pending = |cx: i32, cz: i32| (cx, cz) == (-1, 2);
        assert!(block_ticking_at_pure(true, pending, 0, 0));
        assert!(!block_ticking_at_pure(false, pending, 0, 0));
        // Negative x floors into chunk -1 (arithmetic shift), z=32 is chunk 2.
        assert!(!block_ticking_at_pure(true, pending, -1, 32));
        assert!(block_ticking_at_pure(true, pending, -17, 32));
        // Chunk boundaries on both axes: 15/-16 are chunk 0/-1,
        // 16/-17 are chunk 1/-2 (floor, never truncation toward 0,
        // which would tick a block whose chunk is still pending).
        let pending00 = |cx: i32, cz: i32| (cx, cz) == (0, 0);
        assert!(!block_ticking_at_pure(true, pending00, 15, 15));
        assert!(block_ticking_at_pure(true, pending00, 16, 15));
        assert!(block_ticking_at_pure(true, pending00, -1, 15));
        let pending_m1 = |cx: i32, cz: i32| (cx, cz) == (-1, -1);
        assert!(!block_ticking_at_pure(true, pending_m1, -16, -16));
        assert!(block_ticking_at_pure(true, pending_m1, -17, -16));
        // A false level verdict short-circuits: the pending
        // predicate (a chunk-cache lookup in production) must not
        // be consulted for a chunk that cannot tick anyway.
        assert!(!block_ticking_at_pure(
            false,
            |_, _| panic!("pending consulted despite false level verdict"),
            0,
            0
        ));
    }

    #[test]
    fn bedrock_ids_attribute_tickers_in_both_spellings() {
        // Block-entity ids as src/containers.rs emits them, incl. the
        // hopper the shim enum cannot name.
        assert_eq!(ticker_name_bedrock_id("Chest"), Some("chest"));
        assert_eq!(ticker_name_bedrock_id("Hopper"), Some("hopper"));
        assert_eq!(ticker_name_bedrock_id("BlastFurnace"), Some("blast_furnace"));
        assert_eq!(ticker_name_bedrock_id("BrewingStand"), Some("brewing_stand"));
        // Block ids, namespaced, lit and coloured forms.
        assert_eq!(ticker_name_bedrock_id("minecraft:chest"), Some("chest"));
        assert_eq!(ticker_name_bedrock_id("trapped_chest"), Some("trapped_chest"));
        // BE-id spelling the tree's parsers accept, and the copper
        // chest family `storage.rs` lists (waxed included); a
        // lookalike suffix is never guessed a ticker.
        assert_eq!(
            ticker_name_bedrock_id("TrappedChest"),
            Some("trapped_chest")
        );
        for id in [
            "minecraft:copper_chest",
            "exposed_copper_chest",
            "weathered_copper_chest",
            "oxidized_copper_chest",
            "waxed_copper_chest",
            "waxed_exposed_copper_chest",
            "waxed_weathered_copper_chest",
            "waxed_oxidized_copper_chest",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), Some("chest"), "{id}");
        }
        assert_eq!(ticker_name_bedrock_id("fake_copper_chest"), None);
        assert_eq!(ticker_name_bedrock_id("lit_furnace"), Some("furnace"));
        assert_eq!(ticker_name_bedrock_id("red_shulker_box"), Some("shulker_box"));
        assert_eq!(
            ticker_name_bedrock_id("silver_shulker_box"),
            Some("shulker_box")
        );
        // Bedrock's default-colour box id (Java: plain
        // `shulker_box`) runs the same lid ticker.
        assert_eq!(
            ticker_name_bedrock_id("minecraft:undyed_shulker_box"),
            Some("shulker_box")
        );
        // Corrupt/custom lookalikes and malformed namespaces are
        // never guessed a ticker.
        assert_eq!(ticker_name_bedrock_id("plaid_shulker_box"), None);
        assert_eq!(ticker_name_bedrock_id("_shulker_box"), None);
        assert_eq!(ticker_name_bedrock_id("a:b:chest"), None);
        assert_eq!(ticker_name_bedrock_id("foo:chest"), None);
        assert_eq!(ticker_name_bedrock_id(":chest"), None);
        assert_eq!(ticker_name_bedrock_id("minecraft:"), None);
        // Namespaced PascalCase is neither spelling (BE ids carry
        // no namespace, block ids are lowercase): never guessed,
        // incl. `minecraft:CommandBlock` bypassing the mode gate.
        for id in [
            "minecraft:Chest",
            "minecraft:Hopper",
            "minecraft:CommandBlock",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
        assert_eq!(ticker_name_bedrock_id("Campfire"), Some("campfire"));
        assert_eq!(
            ticker_name_bedrock_id("minecraft:daylight_detector_inverted"),
            Some("daylight_detector")
        );
        assert_eq!(ticker_name_bedrock_id("mob_spawner"), Some("mob_spawner"));
        // Calibrated sculk sensor shares the sculk-sensor ticker;
        // PascalCase BE-id spellings attribute like their block ids.
        assert_eq!(
            ticker_name_bedrock_id("minecraft:calibrated_sculk_sensor"),
            Some("sculk_sensor")
        );
        // Bedrock chunk-NBT id for the calibrated sensor is its own
        // `"CalibratedSculkSensor"`, distinct from `"SculkSensor"`;
        // it was missing, so a caller feeding that id got `None`
        // and the sensor silently never ticked.
        assert_eq!(
            ticker_name_bedrock_id("CalibratedSculkSensor"),
            Some("sculk_sensor")
        );
        for (id, ticker) in [
            ("DaylightDetector", "daylight_detector"),
            ("TrialSpawner", "trial_spawner"),
            ("Vault", "vault"),
            ("Beehive", "beehive"),
            ("CreakingHeart", "creaking_heart"),
            ("SculkSensor", "sculk_sensor"),
            ("SculkShrieker", "sculk_shrieker"),
            ("SculkCatalyst", "sculk_catalyst"),
            ("Conduit", "conduit"),
        ] {
            assert_eq!(ticker_name_bedrock_id(id), Some(ticker), "{id}");
        }
        // Bedrock BE ids the tree itself emits/matches (EndGateway in
        // src/, MobSpawner/CommandBlock/BrushableBlock in the horizon
        // class tables) attribute the same ticker as their block-id
        // spelling.
        assert_eq!(ticker_name_bedrock_id("MobSpawner"), Some("mob_spawner"));
        assert_eq!(ticker_name_bedrock_id("EndGateway"), Some("end_gateway"));
        assert_eq!(ticker_name_bedrock_id("CommandBlock"), Some("command_block"));
        // Only repeating (AUTO) command blocks run a BE ticker;
        // impulse fires on a redstone edge and chain from its
        // predecessor, so their block ids must stay unattributed
        // (regression: all three spellings were attributed).
        assert_eq!(
            ticker_name_bedrock_id("minecraft:repeating_command_block"),
            Some("command_block")
        );
        for id in [
            "command_block",
            "minecraft:command_block",
            "chain_command_block",
            "minecraft:chain_command_block",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
        assert_eq!(
            ticker_name_bedrock_id("BrushableBlock"),
            Some("brushable_block")
        );
        // Unknown / non-ticking ids are never guessed a ticker. Every
        // remaining id `src/containers.rs::block_entity_id` emits has
        // no vanilla ticker, so it must stay `None`.
        assert_eq!(ticker_name_bedrock_id("minecraft:stone"), None);
        for id in [
            "Sign",
            "Dispenser",
            "Dropper",
            "Lectern",
            "Bed",
            "Banner",
            "ChiseledBookshelf",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
        assert_eq!(ticker_name_bedrock_id(""), None);
        // Decorated pot ticks its wobble animation; the exact BE
        // id `block_entity_id` emits and the block id both attribute
        // it (regression: it used to return `None`).
        assert_eq!(
            ticker_name_bedrock_id("DecoratedPot"),
            Some("decorated_pot")
        );
        assert_eq!(
            ticker_name_bedrock_id("minecraft:decorated_pot"),
            Some("decorated_pot")
        );
        // Bell ticks (ring animation); jigsaw and plain sculk have
        // block entities / class-table entries but no vanilla
        // ticker, so they must stay `None`.
        assert_eq!(ticker_name_bedrock_id("Bell"), Some("bell"));
        assert_eq!(ticker_name_bedrock_id("minecraft:bell"), Some("bell"));
        // Skull ticks (dragon-head animation); Bedrock BE id,
        // unified Bedrock block id, and Java head/wall spellings
        // all attribute it (regression: it used to return
        // `None`). The wither projectile entity id and suffix
        // lookalikes are never guessed a ticker.
        for id in [
            "Skull",
            "minecraft:skull",
            "skeleton_skull",
            "wither_skeleton_skull",
            "dragon_head",
            "player_wall_head",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), Some("skull"), "{id}");
        }
        for id in [
            "wither_skull",
            "fake_skull",
            "minecraft:wither_skull_dangerous",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
        // Parity with the Horizon shim ticker below: it
        // attributes PotentSulfur, so this surface must too.
        assert_eq!(
            ticker_name_bedrock_id("PotentSulfur"),
            Some("potent_sulfur")
        );
        assert_eq!(
            ticker_name_bedrock_id("minecraft:potent_sulfur"),
            Some("potent_sulfur")
        );
        for id in ["JigsawBlock", "jigsaw", "SculkBlock", "sculk"] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
        // Regression: barrel (viewer-count lid, no ticker unlike
        // chest), structure block (BE never ticks) and end portal
        // (Bedrock render-only BE) were attributed tickers they do
        // not run — every barrel entered the production tick
        // positions each tick only to be ignored. Other real
        // Bedrock BE/block ids with no vanilla ticker stay `None`
        // in both spellings too.
        for id in [
            "Barrel",
            "minecraft:barrel",
            "StructureBlock",
            "minecraft:structure_block",
            "EndPortal",
            "minecraft:end_portal",
            "Cauldron",
            "FlowerPot",
            "minecraft:flower_pot",
            "HangingSign",
            "Comparator",
            "minecraft:unpowered_comparator",
            "minecraft:powered_comparator",
            "Lodestone",
            "minecraft:lodestone",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
    }

    #[test]
    fn every_ticker_arm_is_pinned_in_both_spellings() {
        // Arms the spelling test above does not reach: a typo in
        // any of these literals would silently never tick that
        // block entity (the caller treats `None` as "no ticker"),
        // so every arm is pinned in both the Bedrock BE-id and
        // block-id spelling a caller can hold.
        for (id, ticker) in [
            ("EnderChest", "ender_chest"),
            ("minecraft:ender_chest", "ender_chest"),
            ("ShulkerBox", "shulker_box"),
            ("minecraft:shulker_box", "shulker_box"),
            ("furnace", "furnace"),
            ("blast_furnace", "blast_furnace"),
            ("lit_blast_furnace", "blast_furnace"),
            ("Smoker", "smoker"),
            ("smoker", "smoker"),
            ("lit_smoker", "smoker"),
            ("brewing_stand", "brewing_stand"),
            ("hopper", "hopper"),
            // Bedrock chunk-NBT id, the tree store's long id, and
            // the block id all run the book-animation ticker.
            ("EnchantTable", "enchanting_table"),
            ("EnchantingTable", "enchanting_table"),
            ("minecraft:enchanting_table", "enchanting_table"),
            ("Beacon", "beacon"),
            ("minecraft:beacon", "beacon"),
            // Bedrock chunk-NBT id `"Music"`, the tree store's
            // `"Jukebox"`, and the block id run the disc ticker.
            ("Music", "jukebox"),
            ("Jukebox", "jukebox"),
            ("minecraft:jukebox", "jukebox"),
            ("PistonArm", "piston_arm"),
            // Bedrock `PistonArm` BE hosts are the piston bases
            // (regression: the arm-collision blocks were
            // attributed instead and the bases returned `None`).
            ("minecraft:piston", "piston_arm"),
            ("sticky_piston", "piston_arm"),
            ("MovingBlock", "moving_block"),
            ("minecraft:moving_block", "moving_block"),
            // Java/Horizon spelling of the same block entity
            // (regression: it used to return `None`).
            ("moving_piston", "moving_block"),
            ("minecraft:moving_piston", "moving_block"),
            ("Crafter", "crafter"),
            ("minecraft:crafter", "crafter"),
            ("soul_campfire", "campfire"),
            ("minecraft:spawner", "mob_spawner"),
            ("minecraft:trial_spawner", "trial_spawner"),
            ("minecraft:vault", "vault"),
            // Bee nest shares the beehive BE id and ticker.
            ("minecraft:beehive", "beehive"),
            ("minecraft:bee_nest", "beehive"),
            ("minecraft:creaking_heart", "creaking_heart"),
            // Dried ghast rehydration ticker, both spellings
            // (regression: both used to return `None`).
            ("DriedGhast", "dried_ghast"),
            ("minecraft:dried_ghast", "dried_ghast"),
            ("minecraft:sculk_sensor", "sculk_sensor"),
            ("minecraft:sculk_shrieker", "sculk_shrieker"),
            ("minecraft:sculk_catalyst", "sculk_catalyst"),
            ("minecraft:conduit", "conduit"),
            ("minecraft:end_gateway", "end_gateway"),
            ("minecraft:suspicious_sand", "brushable_block"),
            ("minecraft:suspicious_gravel", "brushable_block"),
            // Horizon/Java BE type id (regression: it used to
            // return `None`).
            ("minecraft:brushable_block", "brushable_block"),
            ("brushable_block", "brushable_block"),
            // Bedrock-only nether reactor core ticks its
            // reaction progress; chunk-NBT BE id and the
            // registry block id both attribute it
            // (regression: both used to return `None`).
            ("NetherReactor", "nether_reactor"),
            ("minecraft:netherreactor", "nether_reactor"),
        ] {
            assert_eq!(ticker_name_bedrock_id(id), Some(ticker), "{id}");
        }
        // Real Bedrock block entities with no vanilla ticker not
        // pinned above: item frame (BE id `"ItemFrame"`, frame /
        // glow-frame blocks) and chalkboard/board store their
        // contents only — attributing either a ticker would enter
        // it in the production tick positions every tick.
        for id in [
            "ItemFrame",
            // Arm-collision technical blocks hold no block
            // entity (the `PistonArm` BE is on the piston base):
            // never guessed the base's ticker, incl. the Java
            // piston-head spelling.
            "minecraft:piston_arm_collision",
            "sticky_piston_arm_collision",
            "piston_head",
            // Display-name spelling of the nether reactor core
            // is not a real BE/block id: never guessed.
            "nether_reactor_core",
            "minecraft:frame",
            "minecraft:glow_frame",
            "minecraft:chalkboard",
            "minecraft:board",
            // Same-drop block entities as the dried ghast with
            // no vanilla ticker: shelf (powered state is
            // redstone-driven) and copper golem statue (pose
            // is interaction-driven) must stay `None`, in the
            // wood/oxidation spellings the registry carries.
            "minecraft:oak_shelf",
            "minecraft:shelf",
            "minecraft:copper_golem_statue",
            "minecraft:waxed_oxidized_copper_golem_statue",
            // Malformed namespaces beyond the ones pinned above:
            // wrong-case namespace, a second ':' in the name half,
            // and surrounding whitespace are never guessed.
            "Minecraft:chest",
            "minecraft:chest:extra",
            " minecraft:chest",
            "minecraft:chest ",
            "Chest ",
            "CHEST",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
    }

    #[test]
    fn state_carrying_block_ids_keep_their_ticker() {
        // Registry names in this tree carry a block-state suffix
        // (`storage.rs::edge_sound` strips the same shape); the
        // suffix never changes the ticker, so these must not
        // silently return `None` (regression: every
        // state-carrying spelling did).
        for (id, ticker) in [
            ("minecraft:furnace[facing_direction=2]", "furnace"),
            ("hopper[facing_direction=0]", "hopper"),
            (
                "minecraft:campfire[extinguished=0]",
                "campfire",
            ),
            (
                "minecraft:repeating_command_block[conditional_bit=0,facing_direction=1]",
                "command_block",
            ),
            (
                "minecraft:red_shulker_box[facing_direction=1]",
                "shulker_box",
            ),
            // Word-valued states (the Java-shaped registry names
            // in this tree) keep the ticker like numeric ones.
            (
                "minecraft:campfire[extinguished=false]",
                "campfire",
            ),
            // `minecraft:`-prefixed state keys (the spelling the
            // tree's state tables also emit) keep the ticker
            // (regression: the colon failed validation and the
            // block silently never ticked).
            (
                "minecraft:furnace[minecraft:facing_direction=2]",
                "furnace",
            ),
            (
                "minecraft:campfire[minecraft:extinguished=0,lit=false]",
                "campfire",
            ),
            (
                "minecraft:chest[facing_direction=2,waterlogged=false,open_bit=0]",
                "chest",
            ),
            // One space after each comma (the embedded-state
            // spelling `block_landing`/`living_fall` trim for)
            // keeps the ticker, incl. a prefixed key after the
            // space (regression: the space failed validation
            // and the block silently never ticked).
            (
                "minecraft:chest[facing_direction=2, waterlogged=false]",
                "chest",
            ),
            (
                "minecraft:campfire[extinguished=0, minecraft:lit=false]",
                "campfire",
            ),
        ] {
            assert_eq!(ticker_name_bedrock_id(id), Some(ticker), "{id}");
        }
        // The suffix gains a lookalike / foreign / non-ticking id
        // nothing, and malformed suffixes (empty, valueless,
        // trailing junk, hung on a PascalCase BE id) stay `None`:
        // the mode gate on command blocks also survives states.
        for id in [
            "minecraft:command_block[conditional_bit=0]",
            "minecraft:chain_command_block[facing_direction=1]",
            "foo:chest[facing_direction=2]",
            "minecraft:barrel[facing_direction=2]",
            "minecraft:chest[]",
            "minecraft:chest[facing_direction]",
            "minecraft:chest[facing_direction=2]junk",
            "minecraft:chest[facing_direction=2",
            "Chest[facing_direction=2]",
            "[facing_direction=2]",
            // Duplicated (incl. contradictory) state keys and
            // digit/underscore-led names or mixed values are no
            // registry spelling (regression: all were accepted).
            "minecraft:chest[facing_direction=2,facing_direction=2]",
            "minecraft:chest[facing_direction=2,facing_direction=3]",
            "minecraft:chest[2facing_direction=2]",
            "minecraft:chest[_facing_direction=2]",
            "minecraft:chest[facing_direction=2a]",
            "minecraft:chest[facing_direction=_]",
            // A foreign-namespaced state key is a different
            // state, and the same key in both prefix spellings
            // is still one duplicated/contradictory key.
            "minecraft:chest[custom:facing_direction=2]",
            "minecraft:chest[minecraft:minecraft:facing_direction=2]",
            "minecraft:chest[facing_direction=2,minecraft:facing_direction=3]",
            "minecraft:chest[minecraft:facing_direction=2,facing_direction=2]",
            // Non-adjacent duplicates (incl. across the prefix
            // spellings) are the same malformed state map: the
            // allocation-free rescan must catch a key repeated
            // after other states, not only its neighbour.
            "minecraft:chest[facing_direction=2,waterlogged=false,facing_direction=3]",
            "minecraft:chest[minecraft:facing_direction=2,waterlogged=false,facing_direction=2]",
            // The one-space spelling gains a duplicated key
            // nothing, and any other whitespace (a second space,
            // one after `[` or before `]`, around `=`) is no
            // registry spelling and stays `None`.
            "minecraft:chest[facing_direction=2, facing_direction=3]",
            "minecraft:chest[facing_direction=2, minecraft:facing_direction=2]",
            "minecraft:chest[facing_direction=2,  waterlogged=false]",
            "minecraft:chest[ facing_direction=2]",
            "minecraft:chest[facing_direction=2 ]",
            "minecraft:chest[facing_direction =2]",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
        // A state-carrying dried ghast keeps its rehydration
        // ticker like every other arm above.
        assert_eq!(
            ticker_name_bedrock_id("minecraft:dried_ghast[hydration=2]"),
            Some("dried_ghast")
        );
        // State-count boundary: 64 distinct keys (far beyond
        // any vanilla block) still attribute, a duplicate in
        // the last slot is still caught by the single-pass
        // seen-keys check, and a 65th state is no registry
        // spelling — it stays `None` instead of making the
        // per-tick attribution walk an unbounded corrupt
        // suffix (regression: validation rescanned all
        // earlier pairs for every pair, quadratic in the
        // suffix, and accepted any count).
        let states = |n: usize| {
            (0..n)
                .map(|i| format!("k{i}=0"))
                .collect::<Vec<_>>()
                .join(",")
        };
        assert_eq!(
            ticker_name_bedrock_id(&format!(
                "minecraft:chest[{}]",
                states(64)
            )),
            Some("chest")
        );
        assert_eq!(
            ticker_name_bedrock_id(&format!(
                "minecraft:chest[{},k0=1]",
                states(63)
            )),
            None
        );
        assert_eq!(
            ticker_name_bedrock_id(&format!(
                "minecraft:chest[{}]",
                states(65)
            )),
            None
        );
    }

    #[test]
    fn suffix_validated_only_after_bare_id_resolves() {
        // Regression for resolving the bare id before validating
        // the state suffix (so a foreign / non-ticking id does
        // not pay for suffix validation it can never use): the
        // reorder must not change any outcome. A suffix — valid,
        // malformed, or unterminated — gains a foreign,
        // lookalike, non-ticking, or mode-gated id nothing, and
        // a PascalCase BE id still may not carry one.
        for id in [
            "foo:chest[facing_direction=2]",
            "foo:chest[facing_direction=2,facing_direction=3]",
            "foo:chest[facing_direction=2",
            "minecraft:barrel[facing_direction=2]",
            "minecraft:barrel[]",
            "plaid_shulker_box[facing_direction=1]",
            "minecraft:command_block[conditional_bit=0]",
            "minecraft:Chest[facing_direction=2]",
            "Chest[facing_direction=2]",
            "Chest[]",
            "Hopper[facing_direction=0]",
            "[facing_direction=2]",
            "minecraft:[facing_direction=2]",
            " chest[facing_direction=2]",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
        // A ticking bare id still pays the full validation: a
        // malformed suffix on one (incl. the coloured-shulker
        // guard arm) stays `None`, a well-formed one keeps the
        // ticker.
        for id in [
            "chest[]",
            "chest[facing_direction=2,facing_direction=3]",
            "red_shulker_box[]",
            "red_shulker_box[facing_direction=2a]",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
        assert_eq!(
            ticker_name_bedrock_id("minecraft:chest[facing_direction=2]"),
            Some("chest")
        );
        assert_eq!(
            ticker_name_bedrock_id("red_shulker_box[facing_direction=1]"),
            Some("shulker_box")
        );
    }

    #[test]
    fn coloured_shulker_guard_last_shadows_no_exact_arm() {
        // Regression for moving the coloured-shulker guard arm
        // after every exact arm (so the per-tick production ids
        // do not pay its suffix scan first): every real colour
        // still attributes the shulker ticker, incl. with a
        // state suffix, lookalikes still stay `None`, and the
        // exact arms the guard used to precede still attribute
        // theirs.
        for colour in [
            "white", "orange", "magenta", "light_blue", "yellow",
            "lime", "pink", "gray", "light_gray", "silver", "cyan",
            "purple", "blue", "brown", "green", "red", "black",
            "undyed",
        ] {
            assert_eq!(
                ticker_name_bedrock_id(&format!("{colour}_shulker_box")),
                Some("shulker_box"),
                "{colour}"
            );
        }
        assert_eq!(
            ticker_name_bedrock_id(
                "minecraft:purple_shulker_box[facing_direction=1]"
            ),
            Some("shulker_box")
        );
        for id in ["plaid_shulker_box", "_shulker_box", "shulker_boxx"] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
        for (id, ticker) in [
            ("Furnace", "furnace"),
            ("BlastFurnace", "blast_furnace"),
            ("Smoker", "smoker"),
            ("BrewingStand", "brewing_stand"),
            ("Hopper", "hopper"),
            ("Campfire", "campfire"),
            ("ShulkerBox", "shulker_box"),
            ("minecraft:shulker_box", "shulker_box"),
        ] {
            assert_eq!(ticker_name_bedrock_id(id), Some(ticker), "{id}");
        }
    }

    #[test]
    fn production_dispatch_ids_map_to_dispatch_strings() {
        // The exact BE ids the production callers feed in
        // (`ContainerKind::block_entity_id` via
        // `src/containers.rs::tick_all_composter` and the campfire
        // arm in `src/server.rs::tick_containers`) must attribute
        // the ticker strings those callers match on, or the entity
        // silently never ticks.
        for (id, ticker) in [
            ("Furnace", "furnace"),
            ("BlastFurnace", "blast_furnace"),
            ("Smoker", "smoker"),
            ("BrewingStand", "brewing_stand"),
            ("Hopper", "hopper"),
            ("Campfire", "campfire"),
        ] {
            assert_eq!(ticker_name_bedrock_id(id), Some(ticker), "{id}");
        }
    }

    #[test]
    fn production_fast_path_is_exact_only() {
        // Regression for the exact-match fast path at the top of
        // `ticker_name_bedrock_id`: it must attribute exactly
        // the six dispatched production BE ids plus `Chest`
        // (fed every tick, attributed, no dispatch arm yet —
        // regression: it paid the two `split_once` scans and
        // the full match table per chest per tick) and nothing
        // else. A suffix, namespace, whitespace, or near-miss
        // spelling of one must not be swallowed by it — those
        // keep the general path's verdict (`None` for the
        // malformed BE-id shapes, the ticker for real block-id
        // spellings).
        for (id, ticker) in [
            ("Chest", "chest"),
            ("Furnace", "furnace"),
            ("BlastFurnace", "blast_furnace"),
            ("Smoker", "smoker"),
            ("BrewingStand", "brewing_stand"),
            ("Hopper", "hopper"),
            ("Campfire", "campfire"),
        ] {
            assert_eq!(ticker_name_bedrock_id(id), Some(ticker), "{id}");
        }
        for id in [
            "Furnace[facing_direction=2]",
            "Hopper[]",
            "Campfire[extinguished=0]",
            "Chest[facing_direction=2]",
            "minecraft:Furnace",
            "minecraft:Hopper",
            "minecraft:Chest",
            " Furnace",
            "Furnace ",
            " Chest",
            "Chest ",
            "Furnaces",
            "Hoppers",
            "Chests",
            "BlastFurnaceX",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
        // The general path still serves the block-id spellings
        // of the same kinds, states included, and the trapped
        // chest is never swallowed by the plain-chest fast arm.
        for (id, ticker) in [
            ("minecraft:chest", "chest"),
            ("minecraft:chest[facing_direction=2]", "chest"),
            ("TrappedChest", "trapped_chest"),
            ("trapped_chest", "trapped_chest"),
            ("furnace", "furnace"),
            ("minecraft:furnace[facing_direction=2]", "furnace"),
            ("hopper[facing_direction=0]", "hopper"),
            ("minecraft:campfire[extinguished=0]", "campfire"),
            ("brewing_stand", "brewing_stand"),
        ] {
            assert_eq!(ticker_name_bedrock_id(id), Some(ticker), "{id}");
        }
    }

    #[test]
    fn exact_be_table_is_sole_pascalcase_owner_and_exact_only() {
        // Regression for moving every PascalCase spelling out
        // of the general block-id table into the exact BE-id
        // table at the top (so a non-dispatched BE id fed
        // every tick — trapped/ender chest, shulker box,
        // barrel, sign, … — no longer pays the two
        // `split_once` scans and the full general table):
        // every ticking BE spelling still attributes its
        // ticker and every known non-ticking BE spelling
        // still returns `None`, while a state suffix or a
        // namespace hung on any of them stays `None` (the
        // general table now holds only lowercase arms, so a
        // suffixed PascalCase bare half matches nothing —
        // the same verdict the old match-then-reject path
        // gave). The lowercase block-id spellings of the
        // same kinds still resolve through the general table.
        for (id, ticker) in [
            ("Chest", "chest"),
            ("Furnace", "furnace"),
            ("BlastFurnace", "blast_furnace"),
            ("Smoker", "smoker"),
            ("BrewingStand", "brewing_stand"),
            ("Hopper", "hopper"),
            ("Campfire", "campfire"),
            ("TrappedChest", "trapped_chest"),
            ("EnderChest", "ender_chest"),
            ("ShulkerBox", "shulker_box"),
            ("EnchantTable", "enchanting_table"),
            ("EnchantingTable", "enchanting_table"),
            ("Beacon", "beacon"),
            ("Bell", "bell"),
            ("Skull", "skull"),
            ("Music", "jukebox"),
            ("Jukebox", "jukebox"),
            ("PistonArm", "piston_arm"),
            ("MovingBlock", "moving_block"),
            ("Crafter", "crafter"),
            ("DecoratedPot", "decorated_pot"),
            ("DaylightDetector", "daylight_detector"),
            ("MobSpawner", "mob_spawner"),
            ("TrialSpawner", "trial_spawner"),
            ("Vault", "vault"),
            ("Beehive", "beehive"),
            ("CreakingHeart", "creaking_heart"),
            ("DriedGhast", "dried_ghast"),
            ("SculkSensor", "sculk_sensor"),
            ("CalibratedSculkSensor", "sculk_sensor"),
            ("SculkShrieker", "sculk_shrieker"),
            ("SculkCatalyst", "sculk_catalyst"),
            ("Conduit", "conduit"),
            ("EndGateway", "end_gateway"),
            ("CommandBlock", "command_block"),
            ("BrushableBlock", "brushable_block"),
            ("PotentSulfur", "potent_sulfur"),
            ("NetherReactor", "nether_reactor"),
        ] {
            assert_eq!(ticker_name_bedrock_id(id), Some(ticker), "{id}");
            assert_eq!(
                ticker_name_bedrock_id(&format!(
                    "{id}[facing_direction=2]"
                )),
                None,
                "{id} with suffix"
            );
            assert_eq!(
                ticker_name_bedrock_id(&format!("minecraft:{id}")),
                None,
                "minecraft:{id}"
            );
        }
        for id in [
            "Sign",
            "Dispenser",
            "Dropper",
            "Lectern",
            "Bed",
            "Banner",
            "ChiseledBookshelf",
            "Barrel",
            "StructureBlock",
            "EndPortal",
            "Cauldron",
            "FlowerPot",
            "HangingSign",
            "Comparator",
            "Lodestone",
            "ItemFrame",
            "JigsawBlock",
            "SculkBlock",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
            assert_eq!(
                ticker_name_bedrock_id(&format!(
                    "{id}[facing_direction=2]"
                )),
                None,
                "{id} with suffix"
            );
            assert_eq!(
                ticker_name_bedrock_id(&format!("minecraft:{id}")),
                None,
                "minecraft:{id}"
            );
        }
        for (id, ticker) in [
            ("minecraft:trapped_chest", "trapped_chest"),
            ("ender_chest", "ender_chest"),
            ("minecraft:shulker_box[facing_direction=1]", "shulker_box"),
            ("enchanting_table", "enchanting_table"),
            ("minecraft:beacon", "beacon"),
            ("bell", "bell"),
            ("minecraft:skull", "skull"),
            ("jukebox", "jukebox"),
            ("minecraft:piston", "piston_arm"),
            ("moving_block", "moving_block"),
            ("crafter", "crafter"),
            ("minecraft:decorated_pot", "decorated_pot"),
            ("daylight_detector", "daylight_detector"),
            ("spawner", "mob_spawner"),
            ("minecraft:trial_spawner", "trial_spawner"),
            ("vault", "vault"),
            ("bee_nest", "beehive"),
            ("creaking_heart", "creaking_heart"),
            ("minecraft:dried_ghast[hydration=2]", "dried_ghast"),
            ("calibrated_sculk_sensor", "sculk_sensor"),
            ("sculk_shrieker", "sculk_shrieker"),
            ("sculk_catalyst", "sculk_catalyst"),
            ("minecraft:conduit", "conduit"),
            ("end_gateway", "end_gateway"),
            ("repeating_command_block", "command_block"),
            ("suspicious_sand", "brushable_block"),
            ("potent_sulfur", "potent_sulfur"),
            ("minecraft:netherreactor", "nether_reactor"),
        ] {
            assert_eq!(ticker_name_bedrock_id(id), Some(ticker), "{id}");
        }
    }

    #[test]
    fn shelf_statue_exact_none_and_namespace_guard_single_scan() {
        // Regression for adding the shelf / copper-golem-statue
        // BE ids to the exact non-ticking table (they run no
        // ticker — see the dried-ghast arm — but used to fall
        // through both `split_once` scans and the full general
        // table for the same `None`) and for dropping the
        // namespace guard's name-half scan (the match table's
        // lowercase, colon-free arms reject a second ':',
        // uppercase, or empty name themselves): no verdict
        // may move.
        for id in [
            "Shelf",
            "CopperGolemStatue",
            "Shelf[facing_direction=2]",
            "CopperGolemStatue[facing_direction=2]",
            "minecraft:Shelf",
            "minecraft:CopperGolemStatue",
            "minecraft:shelf",
            "minecraft:copper_golem_statue",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
        // The same-drop ticking neighbour is not swallowed by
        // the new exact `None` arms.
        assert_eq!(
            ticker_name_bedrock_id("DriedGhast"),
            Some("dried_ghast")
        );
        // Scan-free namespace guard: a second ':' or an
        // uppercase byte anywhere in the name half (or both)
        // still rejects via the match table, a clean
        // lowercase name still resolves, and only the bare
        // half is matched — a `minecraft:`-prefixed state
        // key keeps its ticker while a foreign-prefixed key
        // stays `None`.
        for id in [
            "minecraft:chest:extra",
            "minecraft:Chest",
            "minecraft:chesT",
            "minecraft:CHEST",
            "minecraft:Chest:extra",
            "minecraft:",
            "minecraft::chest",
            // The coloured-shulker guard arm is no back door
            // for an uppercase or colon-carrying name half.
            "minecraft:RED_shulker_box",
            "minecraft:red_shulker_box:extra",
            "minecraft:chest[custom:facing_direction=2]",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
        for (id, ticker) in [
            ("minecraft:chest", "chest"),
            ("minecraft:chest[facing_direction=2]", "chest"),
            (
                "minecraft:furnace[minecraft:facing_direction=2]",
                "furnace",
            ),
        ] {
            assert_eq!(ticker_name_bedrock_id(id), Some(ticker), "{id}");
        }
    }

    #[test]
    fn overlong_bare_id_rejected_without_unbounded_scan() {
        // Regression for bounding the bare-id scan at the
        // longest attributable spelling (38 bytes,
        // `minecraft:waxed_weathered_copper_chest`): that
        // spelling still attributes, with and without a state
        // suffix (the suffix pushes it past 38 bytes, bracket
        // at byte 38), while anything whose bare half is
        // longer — no bracket at all, bracket past byte 38,
        // or a multibyte corrupt id (byte-slice check, no
        // char-boundary panic, incl. one whose bracket lands
        // exactly at byte 38 and falls through to the table)
        // — stays `None`.
        assert_eq!(
            ticker_name_bedrock_id(
                "minecraft:waxed_weathered_copper_chest"
            ),
            Some("chest")
        );
        assert_eq!(
            ticker_name_bedrock_id(
                "minecraft:waxed_weathered_copper_chest[facing_direction=2]"
            ),
            Some("chest")
        );
        assert_eq!(ticker_name_bedrock_id(&"x".repeat(39)), None);
        assert_eq!(
            ticker_name_bedrock_id(&"x".repeat(10_000)),
            None
        );
        assert_eq!(
            ticker_name_bedrock_id(&format!(
                "{}[facing_direction=2]",
                "x".repeat(39)
            )),
            None
        );
        assert_eq!(
            ticker_name_bedrock_id(&"é".repeat(100)),
            None
        );
        assert_eq!(
            ticker_name_bedrock_id(&format!(
                "{}[facing_direction=2]",
                "é".repeat(20)
            )),
            None
        );
        assert_eq!(
            ticker_name_bedrock_id(&format!(
                "{}[facing_direction=2]",
                "é".repeat(19)
            )),
            None
        );
        // A long well-formed suffix on a short bare id is
        // untouched by the bound (the 64-state cap still owns
        // the suffix side).
        assert_eq!(
            ticker_name_bedrock_id(
                "minecraft:repeating_command_block[conditional_bit=0,facing_direction=1]"
            ),
            Some("command_block")
        );
        // The suffix side is byte-bounded too (regression:
        // the 64-state cap alone let one state with a
        // megabyte-long key or value be scanned per tick).
        // A suffix of exactly 1024 bytes still attributes;
        // one byte more, a huge key, and a huge value all
        // stay `None` without being walked.
        assert_eq!(
            ticker_name_bedrock_id(&format!(
                "minecraft:chest[{}=0]",
                "k".repeat(1022)
            )),
            Some("chest")
        );
        assert_eq!(
            ticker_name_bedrock_id(&format!(
                "minecraft:chest[{}=0]",
                "k".repeat(1023)
            )),
            None
        );
        assert_eq!(
            ticker_name_bedrock_id(&format!(
                "minecraft:chest[{}=0]",
                "k".repeat(10_000)
            )),
            None
        );
        assert_eq!(
            ticker_name_bedrock_id(&format!(
                "minecraft:chest[k={}]",
                "v".repeat(10_000)
            )),
            None
        );
    }

    #[test]
    fn non_uppercase_ids_skip_exact_tables_without_verdict_change() {
        // Regression for gating both exact BE-id tables on an
        // uppercase first byte (every exact literal is
        // uppercase-led, so a lowercase block id used to pay
        // the first table's comparisons for nothing):
        // lowercase spellings still resolve through the
        // general table, uppercase spellings still hit the
        // exact tables, and empty / whitespace / digit /
        // bracket / multibyte-led corrupt ids — which now
        // skip both tables — still stay `None`.
        for (id, ticker) in [
            ("chest", "chest"),
            ("minecraft:chest", "chest"),
            ("furnace", "furnace"),
            ("red_shulker_box", "shulker_box"),
            ("Chest", "chest"),
            ("Furnace", "furnace"),
            ("TrappedChest", "trapped_chest"),
        ] {
            assert_eq!(ticker_name_bedrock_id(id), Some(ticker), "{id}");
        }
        for id in [
            "",
            " Chest",
            "1Chest",
            "[chest]",
            "éChest",
            "Sign",
            "Barrel",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
    }

    #[test]
    fn uppercase_miss_is_none_without_general_path() {
        // Regression for returning `None` right after the
        // exact BE-id tables on an uppercase-led miss (the
        // general path's lowercase arms, shulker colours,
        // and exactly-`minecraft` namespace can none of
        // them match an uppercase first byte, so an
        // unknown/corrupt BE id no longer pays its two
        // `split_once` scans and full match table per
        // tick): every uppercase-led shape that used to
        // fall through to that `None` still gets it —
        // unknown and near-miss spellings, a state suffix,
        // an uppercase or foreign namespace, a colon only
        // inside the suffix, and an uppercase shulker
        // colour — while the exact hits and their lowercase
        // block-id neighbours still attribute theirs.
        for id in [
            "UnknownBlockEntity",
            "ChestX",
            "CHEST",
            "Red_shulker_box",
            "Furnace[facing_direction=2]",
            "Chest[k=minecraft:x]",
            "Minecraft:chest",
            "Chest:chest",
            "M:chest",
            "Minecraft:red_shulker_box",
        ] {
            assert_eq!(ticker_name_bedrock_id(id), None, "{id}");
        }
        for (id, ticker) in [
            ("Chest", "chest"),
            ("TrappedChest", "trapped_chest"),
            ("chest", "chest"),
            ("minecraft:chest", "chest"),
            ("red_shulker_box", "shulker_box"),
        ] {
            assert_eq!(
                ticker_name_bedrock_id(id),
                Some(ticker),
                "{id}"
            );
        }
        // Lowercase-led, so it still takes the general
        // path — which rejects the PascalCase name half.
        assert_eq!(ticker_name_bedrock_id("minecraft:Chest"), None);
    }

    #[test]
    fn shim_ticker_name_agrees_with_bedrock_id_surface() {
        // The test-only shim and the pure surface name the same ticker
        // for kinds both know (unit variant: no payload to construct).
        assert_eq!(
            ticker_name(&BlockEntity::DaylightDetector),
            "daylight_detector"
        );
        assert_eq!(
            ticker_name_bedrock_id("daylight_detector"),
            Some(ticker_name(&BlockEntity::DaylightDetector))
        );
        // Every shim variant with a Bedrock id (payloads are `()`
        // in the shim, so all are constructible): the delegation
        // table in `ticker_name` is pinned variant by variant, so
        // a wrong id there cannot silently rename a ticker. (`Mod`
        // has no Bedrock id and keeps its shim name by design.)
        for (entity, ticker) in [
            (BlockEntity::Chest(()), "chest"),
            (BlockEntity::Crafter(()), "crafter"),
            (BlockEntity::Jukebox(()), "jukebox"),
            (BlockEntity::Beacon(()), "beacon"),
            (BlockEntity::CreakingHeart(()), "creaking_heart"),
            (BlockEntity::Spawner(()), "mob_spawner"),
            (BlockEntity::TrialSpawner(()), "trial_spawner"),
            (BlockEntity::Vault(()), "vault"),
            (BlockEntity::Beehive(()), "beehive"),
            (BlockEntity::Furnace(()), "furnace"),
            (BlockEntity::Brewing(()), "brewing_stand"),
            (BlockEntity::Campfire(()), "campfire"),
            (BlockEntity::PotentSulfur(()), "potent_sulfur"),
        ] {
            assert_eq!(ticker_name(&entity), ticker, "{entity:?}");
        }
    }
}
