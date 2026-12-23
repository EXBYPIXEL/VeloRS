//! Firework explosions (the `firework_explosion` component and its shapes) and
//! the dye colours fireworks use.
//!
//! Bedrock status: this module is the single owner of the shape /
//! explosion types and the Bedrock harmonisation (shape
//! `FireworkType` byte, Horizon dye id <-> Bedrock legacy dye id,
//! catalog dye RGB / `customColor`, and the Bedrock carrier
//! explosion form). Production callers: `src/crafting.rs`
//! firework crafting/carrier NBT (`BedrockFireworkExplosion`
//! constructors, the star via `star_composition`,
//! `color_bytes`/`fade_bytes` for the carrier byte arrays
//! and `carrier_dye_ids` for reading them back (its local
//! `<= 15` byte check is deleted),
//! (its truncating `as u8` casts and silent black
//! `customColor` fallback are deleted: an invalid carrier
//! now refuses the whole NBT instead of minting wrong
//! bytes),
//! craft and `with_fade_horizon_dye_ids` for fade,
//! `custom_color`, `star_meta` for the
//! crafted star's stack meta (the carrier's first legacy
//! colour, not a second derivation from the grid dyes),
//! `bedrock_star_meta`/`from_star_meta` for the
//! representative-row / plain-star meta,
//! `horizon_dye_id_for_item` via `dye_color_id` (the dye-item
//! alias match there is deleted), `valid_flight_duration`
//! via `rocket_nbt_flight` (its local range check is
//! deleted), and `flight_duration`
//! for the rocket recipe composition rule — the
//! former local `firework_flight_duration`/
//! `firework_star_plan` bodies there are deleted;
//! `star_plan` itself is internal to `star_composition`),
//! `src/items.rs` (`horizon_dye_id_for_name_or_item` via
//! `dye_color_index`, production-reached from
//! `src/server.rs` sign dyeing and item-on-entity dyeing —
//! its local 16-colour + dye-source match is deleted),
//! `item_data.rs`
//! (the `firework_explosion`/`fireworks` component codec),
//! and `banner_layer.rs` (dye table); the former inline copies
//! there (`FireworkExplosionData`, `BEDROCK_DYE_RGB`, local
//! `bedrock_dye_id`, shape matches) are deleted. Honest
//! duplicate remainder outside this file (not deleted here):
//! `banner_layer.rs` delegates its loom dye resolution to
//! `horizon_dye_id_for_item_meta` (the legacy generic `dye`
//! aux table is not restated there), dye-id inversion to
//! `bedrock_star_meta`, and colour-name lookup to
//! `horizon_dye_id` (its legacy dye-name match and `15 - x`
//! copies are deleted); only its `fold_silver` pre-fold at
//! all three of its `horizon_dye_id` delegation sites is
//! redundant beside this owner's silver fold (`fold_silver`
//! itself still serves banner-local identity/serialisation),
//! `crates/horizon-items/src/items.rs` keeps the
//! `BEDROCK_COLOR_AUX_NAMES` / `BEDROCK_BANNER_COLOR_AUX_NAMES`
//! tables duplicating the dye-name order (`src/items.rs` and
//! `src/registry.rs` read them, and their agreement with
//! `DYE_FIREWORK_COLORS` is pinned by a `src/items.rs` test), and
//! `crates/horizon-core/src/color.rs` restates the diffuse
//! dye RGBs this file's `BEDROCK_DYE_RGB` reverses (white
//! differs: catalog `0xF0F0F0` here, diffuse `0xF9FFFE`
//! there, so neither table can simply replace the other);
//! the single-owner claim above is scoped to the firework
//! carrier, compositions, and dye-item resolution this
//! module actually owns.
//! No values are fabricated: unknown shape names / dye ids refuse
//! (`None`) on the strict paths; only the legacy `from_name` keeps
//! Horizon's default. `src/items.rs` `creative_variant_name`
//! (test-only) names firework-star meta through the reversed
//! `BEDROCK_COLOR_AUX_NAMES` table (meta 0 black, catalog
//! form), deliberately not through a lookup here, so the
//! former `bedrock_star_color_name` surface -- no caller
//! left in `src/` or `crates/` -- is deleted rather than
//! kept dead; the former white-first `COLOR_AUX_NAMES`
//! arm for stars there is deleted (bed keeps that table).
//! The Horizon component form (`FireworkExplosion`, dye
//! RGBs) and the Bedrock carrier form
//! (`BedrockFireworkExplosion`, legacy dye ids) are both
//! live through the callers above; no production caller
//! converts between the forms (crafting goes dye-id ->
//! carrier directly, the component codec stays in
//! `item_data.rs`), so no conversion bridge is kept here
//! dead -- one is added back only with a real
//! component-explosion consumer wired through it.
//! The three special-recipe grid compositions are also
//! owned here (`star_composition` -> carrier,
//! `fade_composition` -> fade dye ids,
//! `rocket_composition` -> flight + star count, Horizon
//! `matches`/`assemble` classification over present-cell
//! short names) and are live through `src/crafting.rs`
//! `firework_special`, which passes its namespace-guarded
//! grid (short name, meta) cells in grid order -- meta
//! colours dye cells (the legacy generic `dye` aux
//! colours a star/fade here exactly as it colours a
//! banner at the loom owner) and validates the rest:
//! aux-0 ingredients refuse a nonzero meta and a star
//! cell a meta past the catalog colours, instead of a
//! non-vanilla variant crafting by name alone -- and
//! only keeps the
//! stack-side work (embedding each star's explosion,
//! preserving the fade input carrier, stamping meta/NBT);
//! its former local cell counting /
//! shape-trail-twinkle classification loop is deleted,
//! so this module is the single classification owner.
//!
//! Visibility audit (grep `src/` + `crates/`, non-test
//! callers): every remaining `pub` surface except
//! `FireworkExplosion` below has a production caller
//! outside this crate, so demoting it would break that
//! caller --
//! `FireworkShape` (`bedrock_type` in `src/crafting.rs`),
//! `DYE_FIREWORK_COLORS` (`src/items.rs`, also
//! `crates/horizon-command`), `flight_duration`,
//! `valid_flight_duration`, the three compositions, the
//! dye-id lookups, `bedrock_star_meta`, and
//! `BedrockFireworkExplosion` with its `shape`/`trail`/
//! `twinkle` fields and carrier methods (all
//! `src/crafting.rs` / `src/items.rs`).
//! The former compile-blockers are gone (`src/items.rs`
//! `firework_shape_from_aux` deleted, its
//! `creative_variant_name` test-gated and no longer
//! calling here), so the surfaces only this file/crate
//! use are demoted to match: `from_bedrock_type` is
//! file-private (its production caller is
//! `from_carrier_fields` below) and `name` is
//! `pub(crate)` (its production caller is this crate's
//! `item_data.rs` codec); `bedrock_star_color_name`,
//! left with no caller at all, is deleted. The
//! intra-crate helpers `from_name`/`horizon_dye_id` are
//! already `pub(crate)` and everything else file-local
//! is private. `FireworkExplosion` and its fields are the
//! exception kept `pub` honestly, not by a `src/`
//! production caller: production use is this crate's
//! `item_data.rs` component codec, whose `pub fireworks`
//! field names the type; outside the crate it is only
//! constructed by `crates/horizon-gameplay`'s API-value
//! conversion, held by its not-yet-production-wired
//! rocket body, and re-exported by
//! `crates/horizon-client-lib` particles, so demoting it
//! or its fields is compile-blocked until those crates
//! change with it.

/// FireworkExplosion.Shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum FireworkShape {
    #[default]
    SmallBall,
    LargeBall,
    Star,
    Creeper,
    Burst,
}
impl FireworkShape {
    /// Every shape in Bedrock `FireworkType` byte order
    /// (0 small_ball .. 4 burst, the Horizon enum order):
    /// the table `from_bedrock_type` reads (`bedrock_type`
    /// and `try_from_name` spell the same order/names as
    /// direct matches; the round-trip test pins the
    /// spellings together).
    const ALL: [Self; 5] = [
        Self::SmallBall,
        Self::LargeBall,
        Self::Star,
        Self::Creeper,
        Self::Burst,
    ];
    /// Strict name lookup: unknown names refuse instead of
    /// silently becoming `SmallBall`. Direct match, not a
    /// `find` scan of `ALL` calling `name()` per shape:
    /// this runs per `firework_explosion` component decode
    /// in `item_data.rs`, where an unknown name (or burst,
    /// the last shape) paid all five `name()` matches plus
    /// five string compares; the match dispatches on the
    /// name itself, as `horizon_dye_id` already does, and
    /// the round-trip test pins every arm against `name()`.
    fn try_from_name(name: &str) -> Option<Self> {
        Some(match name {
            "small_ball" => Self::SmallBall,
            "large_ball" => Self::LargeBall,
            "star" => Self::Star,
            "creeper" => Self::Creeper,
            "burst" => Self::Burst,
            _ => return None,
        })
    }
    pub(crate) fn from_name(name: &str) -> Self {
        Self::try_from_name(name).unwrap_or_default()
    }
    /// Star-craft shape item (short name, namespace already
    /// stripped by the caller) -> shape, vanilla
    /// `FireworkStarRecipe`: fire charge large ball, gold
    /// nugget star, any head/skull creeper (Horizon checks
    /// `AbstractSkullBlock`, not the creeper head alone, so
    /// skeleton/wither/zombie/player/dragon/piglin heads
    /// count too; Bedrock's legacy generic `skull` item is
    /// a head only at aux 0..=6 (those seven heads, in
    /// that order), so it counts by name here and
    /// `star_composition` bounds its aux),
    /// feather burst. Wall-head block forms are not
    /// inventory ingredients and refuse. Small ball is the
    /// absence of a shape item, so no item maps to it;
    /// every other item (gunpowder, diamond, glowstone
    /// dust, namespaced forms) refuses instead of
    /// crafting's current string round-trip through
    /// `from_name`, whose catch-all arm silently makes any
    /// unlisted item burst.
    fn from_shape_item(short_name: &str) -> Option<Self> {
        Some(match short_name {
            "fire_charge" => Self::LargeBall,
            "gold_nugget" => Self::Star,
            "skeleton_skull"
            | "wither_skeleton_skull"
            | "zombie_head"
            | "player_head"
            | "creeper_head"
            | "dragon_head"
            | "piglin_head"
            | "skull" => Self::Creeper,
            "feather" => Self::Burst,
            _ => return None,
        })
    }
    /// Bedrock `FireworkType` byte (creative-catalog / item-NBT
    /// carrier order: 0 small_ball, 1 large_ball, 2 star,
    /// 3 creeper, 4 burst) — same order as the Horizon enum.
    pub fn bedrock_type(self) -> u8 {
        // Direct match, not a `position` scan of `ALL`
        // plus two `expect` conversions: this runs per
        // star/rocket NBT write in crafting, and the
        // discriminant order is pinned against `ALL` by
        // the round-trip test below.
        match self {
            Self::SmallBall => 0,
            Self::LargeBall => 1,
            Self::Star => 2,
            Self::Creeper => 3,
            Self::Burst => 4,
        }
    }
    /// Inverse of `bedrock_type`; bytes past 4 refuse.
    /// File-private: the carrier constructor below is its
    /// only production caller.
    fn from_bedrock_type(value: u8) -> Option<Self> {
        Self::ALL.get(usize::from(value)).copied()
    }
    /// Codec name; `pub(crate)` for this crate's
    /// `item_data.rs` component codec, its only
    /// production caller.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::SmallBall => "small_ball",
            Self::LargeBall => "large_ball",
            Self::Star => "star",
            Self::Creeper => "creeper",
            Self::Burst => "burst",
        }
    }
}
/// `DyeColor` names and `getFireworkColor`, by dye id (white to black).
pub const DYE_FIREWORK_COLORS: [(&str, u32); 16] = [
    ("white", 0xF0F0F0),
    ("orange", 0xEB8844),
    ("magenta", 0xC354CD),
    ("light_blue", 0x6689D3),
    ("yellow", 0xDECF2A),
    ("lime", 0x41CD34),
    ("pink", 0xD88198),
    ("gray", 0x434343),
    ("light_gray", 0xABABAB),
    ("cyan", 0x287697),
    ("purple", 0x7B2FBE),
    ("blue", 0x253192),
    ("brown", 0x51301A),
    ("green", 0x3B511A),
    ("red", 0xB3312C),
    ("black", 0x1E1B1B),
];
/// `FireworkRocketRecipe` composition: exactly one shell
/// (paper) — a second shell refuses in Horizon, it does not
/// craft a stronger rocket — and 1..=3 fuel (gunpowder);
/// stars are unrestricted by the recipe (the grid bounds
/// them). The flight duration is the fuel count, which is
/// what the Bedrock rocket carrier's `Flight` byte and the
/// Horizon `fireworks` component both store.
pub fn flight_duration(paper: i32, gunpowder: i32) -> Option<u8> {
    if paper == 1 && (1..=3).contains(&gunpowder) {
        u8::try_from(gunpowder).ok()
    } else {
        None
    }
}

/// `FireworkStarRecipe` composition: exactly one fuel
/// (gunpowder) — a second fuel refuses in Horizon — at
/// least one dye, and at most one each of shape item,
/// trail (diamond) and twinkle (glowstone dust), i.e.
/// `modifiers` 0..=3. One fuel plus dyes and modifiers
/// must fit the 9 grid cells, so dyes + modifiers <= 8.
/// Returns (dye count, has modifier).
fn star_plan(
    gunpowder: i32,
    dyes: i32,
    modifiers: i32,
) -> Option<(i32, bool)> {
    if gunpowder == 1
        && (1..=8).contains(&dyes)
        && (0..=3).contains(&modifiers)
        && dyes + modifiers <= 8
    {
        Some((dyes, modifiers > 0))
    } else {
        None
    }
}

/// Cells in the largest crafting grid (3x3 table; the
/// 2x2 inventory grid is smaller). Every special-recipe
/// composition below is a classification of one grid, so
/// a longer slice is not a grid at all and refuses
/// before any counting or dye allocation: without the
/// bound, `star_composition`/`fade_composition` built a
/// dye `Vec` proportional to an arbitrary caller slice
/// and the `i32` cell counters in all three could
/// overflow on a huge slice instead of refusing.
const GRID_CELLS: usize = 9;

fn is_grid(items: &[(&str, u32)]) -> bool {
    items.len() <= GRID_CELLS
}

/// `FireworkStarRecipe` grid composition -> Bedrock carrier:
/// the whole special-recipe classification Horizon performs
/// in `matches` + `assemble`, over the present cells' short
/// names in grid order (namespace already validated by the
/// caller, as for `from_shape_item`). Exactly one fuel
/// (gunpowder), at least one dye, at most one shape item,
/// one trail (diamond) and one twinkle (glowstone dust),
/// and nothing else; the dye/modifier fit beside the fuel
/// is `star_plan`'s. Dye order is grid order, so the
/// carrier's first colour (and `star_meta`) is the first
/// dye cell's, exactly as the crafting caller derives it
/// today. Any other cell — a second fuel/shape/trail/
/// twinkle, paper, a star, a namespaced form — refuses the
/// whole composition instead of being ignored. Bedrock's
/// dye-source items (bone meal, lapis lazuli, cocoa beans,
/// ink sac -- named, or legacy generic `dye` aux
/// 15/4/3/0, see `dye_stack`) are not ordinary
/// dyes here: a single one sets
/// the base colour beside the fuel alone, and mixing it
/// with any other colour or effect ingredient refuses
/// (the proper `{colour}_dye` items mix freely).
pub fn star_composition(
    items: &[(&str, u32)],
) -> Option<BedrockFireworkExplosion> {
    if !is_grid(items) {
        return None;
    }
    let mut fuel = 0;
    // At most 8 dyes fit beside the fuel (`star_plan`),
    // so the dye ids live in a stack buffer: the former
    // `Vec` heap-allocated (and grew) on every star
    // craft only to be converted into the carrier's
    // byte list and dropped.
    let mut dyes = [0u32; 8];
    let mut dye_count = 0usize;
    let mut source_dyes = 0;
    let mut shape = FireworkShape::SmallBall;
    let mut shapes = 0;
    let mut trail = false;
    let mut twinkle = false;
    for &(item, meta) in items {
        // Horizon `matches` precedence: twinkle, trail,
        // fuel, dye, then shape. The item sets are disjoint,
        // so this only pins which refusal a duplicate hits.
        // Dye cells read their meta as colour (the legacy
        // generic `dye` aux); every other ingredient here
        // is an aux-0 item, so a nonzero meta on one is no
        // vanilla variant and refuses instead of crafting
        // by name alone -- the same rule named dyes already
        // follow in `horizon_dye_id_for_item_meta`. The
        // legacy generic `skull` is the exception: aux
        // 0..=6 selects one of the seven head types;
        // past 6 is no vanilla head and refuses, like a
        // star meta past 15 or a generic-dye aux past 19.
        match item {
            "glowstone_dust" if meta == 0 && !twinkle => {
                twinkle = true
            }
            "diamond" if meta == 0 && !trail => trail = true,
            // A second trail/twinkle, or a nonzero aux on
            // any of these aux-0 ingredients, refuses the
            // whole star (see above): refuse here instead
            // of falling through to the dye/shape matches
            // below, which can only refuse the same cell
            // after scanning both tables -- the same
            // immediate refusal a second fuel/shape gets.
            "glowstone_dust" | "diamond" => return None,
            "gunpowder" if meta == 0 => {
                fuel += 1;
                // A second fuel refuses the whole
                // star (`star_plan` takes exactly
                // one) and the count only grows, so
                // refuse now instead of classifying
                // the remaining cells first.
                if fuel > 1 {
                    return None;
                }
            }
            // Nonzero-aux fuel, as above.
            "gunpowder" => return None,
            _ => {
                if let Some((dye, is_source)) =
                    dye_stack(item, meta)
                {
                    if is_source {
                        source_dyes += 1;
                    }
                    // A ninth dye cell (a grid with no
                    // room for fuel) refuses here instead
                    // of overflowing the buffer: more
                    // than 8 dyes never fits `star_plan`.
                    if dye_count == dyes.len() {
                        return None;
                    }
                    dyes[dye_count] = dye;
                    dye_count += 1;
                } else if let Some(found) =
                    FireworkShape::from_shape_item(item)
                        .filter(|_| {
                            meta == 0
                                || (item == "skull" && meta <= 6)
                        })
                {
                    shapes += 1;
                    // As with fuel above: a second
                    // shape item refuses outright,
                    // whatever cells follow it.
                    if shapes > 1 {
                        return None;
                    }
                    shape = found;
                } else {
                    return None;
                }
            }
        }
    }
    let modifiers = shapes + i32::from(trail) + i32::from(twinkle);
    // A dye-source item colours the star only alone beside
    // the fuel: no second colour, shape, trail or twinkle.
    if source_dyes > 0 && (dye_count != 1 || modifiers != 0) {
        return None;
    }
    star_plan(fuel, i32::try_from(dye_count).ok()?, modifiers)?;
    BedrockFireworkExplosion::from_horizon_dye_ids(
        &dyes[..dye_count],
        &[],
        shape,
        trail,
        twinkle,
    )
}

/// `FireworkStarFadeRecipe` grid composition -> fade dye
/// ids (Horizon order, grid order): exactly one star and
/// 1..=8 dyes (star + dyes fit the 9 grid cells), nothing
/// else — a second star, fuel, a ninth dye, or any
/// non-dye cell refuses; Bedrock's dye-source items
/// (bone meal, lapis lazuli, cocoa beans, ink sac --
/// named, or legacy generic `dye` aux 15/4/3/0)
/// cannot add a fade at all, only the proper dyes can.
/// The caller applies the
/// ids through `with_fade_horizon_dye_ids`, which keeps
/// the input explosion's colours/shape/trail/twinkle.
/// The star cell's meta is its catalog colour (legacy
/// dye id, see `from_star_meta`): past 15 is no vanilla
/// star and refuses, instead of the caller preserving
/// that meta onto the faded output stack.
pub fn fade_composition(
    items: &[(&str, u32)],
) -> Option<Vec<u32>> {
    if !is_grid(items) {
        return None;
    }
    let mut stars = 0;
    // At most 8 dyes fit beside the star, so the dye ids
    // live in a stack buffer (as in `star_composition`)
    // and the returned `Vec` is allocated once, exact
    // size, only for a composition that already
    // validated: the former up-front `Vec` allocated on
    // every fade attempt, including grids this then
    // refused (a second star, a source dye, a non-dye
    // cell), and grew past its capacity on a ninth dye.
    let mut dyes = [0u32; 8];
    let mut dye_count = 0usize;
    for &(item, meta) in items {
        if item == "firework_star" && is_dye_id(meta) {
            stars += 1;
            if stars > 1 {
                return None;
            }
        } else if item == "firework_star" {
            // Star meta past the catalog colours (see
            // above): refuse here instead of falling
            // through to the dye match, which can only
            // refuse the same cell after scanning it.
            return None;
        } else if let Some((dye, is_source)) =
            dye_stack(item, meta)
        {
            if is_source || dye_count == dyes.len() {
                return None;
            }
            dyes[dye_count] = dye;
            dye_count += 1;
        } else {
            return None;
        }
    }
    (stars == 1 && dye_count >= 1)
        .then(|| dyes[..dye_count].to_vec())
}

/// `FireworkRocketRecipe` grid composition with stars ->
/// (flight duration, star count): exactly one shell
/// (paper), 1..=3 fuel (gunpowder, the flight duration
/// via `flight_duration`), at least one star, shell +
/// fuel + stars fitting the 9 grid cells, and nothing
/// else. A starless rocket is Horizon's recipe too, but
/// on Bedrock it is the plain table-row craft, so this
/// special-composition boundary requires a star exactly
/// as the crafting caller does today; the caller embeds
/// each star cell's explosion in grid order. Shell and
/// fuel are aux-0 items and a star's meta is its catalog
/// colour (see `fade_composition`), so a nonzero shell/
/// fuel meta or a star meta past 15 refuses instead of
/// crafting by name alone.
pub fn rocket_composition(
    items: &[(&str, u32)],
) -> Option<(u8, usize)> {
    if !is_grid(items) {
        return None;
    }
    let mut paper = 0;
    let mut gunpowder = 0;
    let mut stars = 0usize;
    for &(item, meta) in items {
        match item {
            "paper" if meta == 0 => {
                paper += 1;
                // A second shell refuses the rocket
                // (`flight_duration` takes exactly
                // one) and the count only grows, so
                // refuse now instead of classifying
                // the remaining cells first.
                if paper > 1 {
                    return None;
                }
            }
            "gunpowder" if meta == 0 => {
                gunpowder += 1;
                // Likewise a fourth fuel: flight
                // duration caps at 3.
                if gunpowder > 3 {
                    return None;
                }
            }
            "firework_star" if is_dye_id(meta) => stars += 1,
            _ => return None,
        }
    }
    let flight = flight_duration(paper, gunpowder)?;
    (stars >= 1).then_some((flight, stars))
}

/// The `firework_explosion` component.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FireworkExplosion {
    pub shape: FireworkShape,
    pub colors: Vec<u32>,
    pub fade: Vec<u32>,
    pub trail: bool,
    pub twinkle: bool,
}

/// Horizon dye id (index into `DYE_FIREWORK_COLORS`, white 0 ..
/// black 15) for a `DyeColor` name; unknown names refuse.
/// The legacy Bedrock colour name `silver` folds to light
/// gray here, the single owner of that fold (it was
/// restated in `horizon_dye_id_for_name_or_item` below,
/// deleted there, and in `banner_layer::fold_silver`,
/// whose pre-fold before calling this is now a redundant
/// duplicate remainder outside this file). Dye *items*
/// resolve through `horizon_dye_id_for_item`.
pub(crate) fn horizon_dye_id(name: &str) -> Option<u32> {
    // Direct match, not a `position` scan of
    // `DYE_FIREWORK_COLORS`: this runs per dye cell in
    // the star/fade compositions (where a shape item or
    // other non-dye cell first fails this lookup, i.e.
    // the scan's full 16 string compares) and per
    // banner/sign dye, and the arm order is pinned
    // against the table by the exhaustive test below,
    // as `bedrock_type` is pinned against `ALL`.
    Some(match name {
        "white" => 0,
        "orange" => 1,
        "magenta" => 2,
        "light_blue" => 3,
        "yellow" => 4,
        "lime" => 5,
        "pink" => 6,
        "gray" => 7,
        "light_gray" | "silver" => 8,
        "cyan" => 9,
        "purple" => 10,
        "blue" => 11,
        "brown" => 12,
        "green" => 13,
        "red" => 14,
        "black" => 15,
        _ => return None,
    })
}

/// Horizon dye id and dye-source flag for a dye *item*'s
/// short name, in one direct match: the 16 `{colour}_dye`
/// items, the four dye-source items that are not named
/// as dyes (bone meal, lapis lazuli, cocoa beans, ink
/// sac -- flag set), and the legacy Bedrock dye item
/// names the loom/banner owner accepts (`cactus_green`,
/// `rose_red`, `dandelion_yellow`; `silver_dye` is the
/// light-gray `{colour}_dye` arm). The former resolver
/// ran three matches per cell (source names, legacy
/// names, `strip_suffix("_dye")`) plus the colour-name
/// match in `horizon_dye_id`, and the compositions then
/// re-ran the source match in `is_dye_source_cell` to
/// learn the flag this match already knows. Arms that
/// share an id are not merged: `white_dye` and
/// `bone_meal` are both id 0 but only the source is
/// alone-only / no-fade, so merging them would lose
/// exactly the distinction the flag carries. Every arm
/// is pinned by the exhaustive dye-item tests below.
fn dye_item(short_name: &str) -> Option<(u32, bool)> {
    Some(match short_name {
        "white_dye" => (0, false),
        "orange_dye" => (1, false),
        "magenta_dye" => (2, false),
        "light_blue_dye" => (3, false),
        "yellow_dye" => (4, false),
        "lime_dye" => (5, false),
        "pink_dye" => (6, false),
        "gray_dye" => (7, false),
        "light_gray_dye" | "silver_dye" => (8, false),
        "cyan_dye" => (9, false),
        "purple_dye" => (10, false),
        "blue_dye" => (11, false),
        "brown_dye" => (12, false),
        "green_dye" => (13, false),
        "red_dye" => (14, false),
        "black_dye" => (15, false),
        "bone_meal" => (0, true),
        "lapis_lazuli" => (11, true),
        "cocoa_beans" => (12, true),
        "ink_sac" => (15, true),
        "cactus_green" => (13, false),
        "rose_red" => (14, false),
        "dandelion_yellow" => (4, false),
        _ => return None,
    })
}

/// Horizon dye id for a dye item's short name (namespace
/// already stripped/validated by the caller): `{colour}_dye`
/// by `DyeColor` name, plus the four dye-source items that
/// are not named as dyes — bone meal (white), lapis lazuli
/// (blue), cocoa beans (brown), ink sac (black) — and the
/// four legacy Bedrock dye item names the loom/banner owner
/// already colours with (`cactus_green`, `rose_red`,
/// `dandelion_yellow`, `silver_dye`), so a legacy stack
/// that dyes a banner also crafts a star/fade instead of
/// refusing only at the firework boundary. This is
/// the single owner of that alias match: `src/crafting.rs`
/// `dye_color_id` (firework star/fade dyes, banner dye)
/// delegates here after its namespace check, and its local
/// alias match is deleted. Anything else refuses, including
/// the legacy generic `dye` (its colour lives in the stack
/// meta, not the name), bare colour names (incl. legacy
/// `silver`), and namespaced forms.
pub fn horizon_dye_id_for_item(short_name: &str) -> Option<u32> {
    dye_item(short_name).map(|(id, _)| id)
}

/// Horizon dye id for a dye *stack* (short name + meta):
/// the legacy generic Bedrock `dye` item carries its
/// colour in the meta alone -- aux 0..=15 is the reversed
/// legacy order (black 0 .. white 15, the same reversal
/// `bedrock_star_meta` owns), and aux 16..=19 are the
/// extra black/brown/blue/white forms the loom owner
/// (`banner_layer::bedrock_dye_item_color`) already
/// accepts, so a generic-dye stack that dyes a banner
/// also crafts a star/fade instead of refusing only at
/// the firework boundary; aux past 19 refuses. Every
/// named form (`{colour}_dye`, dye sources, legacy
/// names) is an aux-0 item: a nonzero meta on one is no
/// vanilla variant and refuses instead of painting as
/// the named dye, matching the loom owner. This is the
/// resolver the special-recipe compositions below use,
/// since a crafting cell is a stack, not a bare name.
pub(crate) fn horizon_dye_id_for_item_meta(
    short_name: &str,
    meta: u32,
) -> Option<u32> {
    dye_stack(short_name, meta).map(|(id, _)| id)
}

/// `horizon_dye_id_for_item_meta` plus the dye-source
/// flag, resolved in the same pass: a dye-source cell in
/// either spelling -- the named item, or the legacy
/// generic `dye` aux that is that same item (0 ink sac,
/// 3 cocoa beans, 4 lapis lazuli, 15 bone meal; aux
/// 16..=19 are the proper black/brown/blue/white dyes
/// and mix freely -- `src/registry.rs` `DYE_AUX_EXTRA`)
/// -- so Bedrock's alone-only / no-fade rule for dye
/// sources does not depend on which spelling the stack
/// carries, and the star/fade compositions learn it
/// without a second lookup per dye cell.
fn dye_stack(short_name: &str, meta: u32) -> Option<(u32, bool)> {
    if short_name == "dye" {
        let id = match meta {
            0..=15 => bedrock_star_meta(meta)?,
            16 => 15, // black
            17 => 12, // brown
            18 => 11, // blue
            19 => 0,  // white
            _ => return None,
        };
        return Some((id, matches!(meta, 0 | 3 | 4 | 15)));
    }
    (meta == 0).then(|| dye_item(short_name)).flatten()
}

/// Horizon dye id at the sheep/collar/sign colour-index
/// boundary (`src/items.rs` `dye_color_index`, whose
/// production callers all pass a held/catalog item name):
/// exactly the dye-item spellings
/// `horizon_dye_id_for_item` resolves -- `{colour}_dye`,
/// the four dye-source items, and the legacy Bedrock dye
/// item names. A bare `DyeColor` name (`red`, legacy
/// `silver`) refuses: no Bedrock item bears a bare colour
/// name, and the loom/crafting dye boundaries already
/// refuse it, so resolving it here alone made a non-item
/// stack dye sheep/signs (and populate the catalog dye
/// field) while the same stack could not dye a banner or
/// craft a star/fade. Colour-name lookup stays
/// `horizon_dye_id` (banner base, ominous layers), which
/// is not an item boundary. Anything else refuses too,
/// including the legacy generic `dye` (its colour lives
/// in the stack meta this boundary does not carry) and
/// namespaced forms (the caller strips the namespace, as
/// for `horizon_dye_id_for_item`).
pub fn horizon_dye_id_for_name_or_item(
    short_name: &str,
) -> Option<u32> {
    horizon_dye_id_for_item(short_name)
}

/// A carried rocket `Flight` value -> flight duration.
/// This is not the recipe rule: `flight_duration` above
/// bounds crafting to 1..=3 fuel, but a carried stack
/// (command/NBT-given) may carry any value the Bedrock
/// signed `Flight` byte holds, -128..=127, 0 included
/// (lifetime is then just the launch rolls). Refusing
/// 0 or 4..=127 here did not stop the launch: both
/// production callers (`src/server.rs` hand launch and
/// dispenser) fall back to flight 1 on `None`, silently
/// downgrading such a rocket. A negative byte is the
/// shortest flight of all, so refusing it was worse: the
/// same fallback made it fly as a duration-1 rocket
/// (10 ticks plus the launch rolls) instead of bursting
/// at once. The `u8` flight boundary the launchers take
/// cannot carry the negative offset, so a negative byte
/// clamps to 0, the nearest representable flight
/// (lifetime is just the launch rolls, never the
/// duration-1 fallback). Values outside the signed byte
/// refuse: no carrier byte holds them.
pub fn valid_flight_duration(value: i32) -> Option<u8> {
    (i32::from(i8::MIN)..=i32::from(i8::MAX))
        .contains(&value)
        .then(|| {
            u8::try_from(value.max(0))
                .expect("clamped 0..=127 fits a u8")
        })
}

/// A dye id in either order (both run 0..=15): the one
/// bound `bedrock_dye_id`, carrier validity and the
/// carrier byte reader share (the dye tables above are
/// typed `[..; 16]`, so this cannot drift from them).
const DYE_COUNT: u32 = 16;

fn is_dye_id(id: u32) -> bool {
    id < DYE_COUNT
}

/// Every id a dye id, checked a chunk at a time: the
/// carrier lists this validates run to
/// `MAX_CARRIER_DYE_IDS` ids, so the former per-id OR
/// fold paid one serially dependent OR (and loop turn)
/// per id. A chunk of sixteen ids ORs in parallel (the
/// fold is below `DYE_COUNT` iff every id is, since any
/// id at or past 16 sets a bit at or above 16 in the
/// OR), halving the loop turns and early-refusal
/// branches of the former eight-wide chunk on a
/// cap-length list, and an invalid chunk refuses at
/// once instead of folding the rest of the list only to
/// refuse it at the end; the remainder keeps one
/// eight-wide sub-chunk and the plain fold, so lists
/// under sixteen ids take the same path as before.
fn dye_ids_valid(ids: &[u32]) -> bool {
    let mut chunks = ids.chunks_exact(16);
    for chunk in &mut chunks {
        if chunk[0]
            | chunk[1]
            | chunk[2]
            | chunk[3]
            | chunk[4]
            | chunk[5]
            | chunk[6]
            | chunk[7]
            | chunk[8]
            | chunk[9]
            | chunk[10]
            | chunk[11]
            | chunk[12]
            | chunk[13]
            | chunk[14]
            | chunk[15]
            >= DYE_COUNT
        {
            return false;
        }
    }
    let mut sub = chunks.remainder().chunks_exact(8);
    for chunk in &mut sub {
        if chunk[0]
            | chunk[1]
            | chunk[2]
            | chunk[3]
            | chunk[4]
            | chunk[5]
            | chunk[6]
            | chunk[7]
            >= DYE_COUNT
        {
            return false;
        }
    }
    sub.remainder()
        .iter()
        .fold(0u32, |bits, id| bits | id)
        < DYE_COUNT
}

/// `dye_ids_valid` for the stored byte form: a byte is
/// a dye id iff its high nibble is clear, so bytes
/// validate as masked `u128` words (the mask is the
/// same in every byte lane, so byte order cannot
/// matter). Sixty-four bytes at a time: the four words
/// OR together before the one mask test -- a high
/// nibble set in any quarter survives the OR in its
/// lane, so the merged test refuses exactly when any
/// quarter's own test would -- halving the mask tests,
/// branches and loop turns of the former thirty-two-
/// byte chunk on a cap-length list (the lists this
/// gates are rescanned by every carrier accessor),
/// with the same early refusal per chunk. The
/// remainder keeps one thirty-two-byte sub-chunk, then
/// a 16..=31 remainder keeps one masked word for its
/// first sixteen bytes and the sub-sixteen tail the
/// plain fold, so lists under sixty-four bytes take
/// the same path as before.
fn dye_bytes_valid(bytes: &[u8]) -> bool {
    const HIGH_NIBBLES: u128 =
        0xF0F0_F0F0_F0F0_F0F0_F0F0_F0F0_F0F0_F0F0;
    let word = |chunk: &[u8]| {
        u128::from_ne_bytes(
            chunk.try_into().expect("sixteen-byte chunk"),
        )
    };
    let mut chunks = bytes.chunks_exact(64);
    for chunk in &mut chunks {
        if (word(&chunk[..16])
            | word(&chunk[16..32])
            | word(&chunk[32..48])
            | word(&chunk[48..]))
            & HIGH_NIBBLES
            != 0
        {
            return false;
        }
    }
    let mut sub = chunks.remainder().chunks_exact(32);
    for chunk in &mut sub {
        if (word(&chunk[..16]) | word(&chunk[16..]))
            & HIGH_NIBBLES
            != 0
        {
            return false;
        }
    }
    let remainder = sub.remainder();
    let (head, tail) = if remainder.len() >= 16 {
        remainder.split_at(16)
    } else {
        (&[][..], remainder)
    };
    (head.is_empty() || word(head) & HIGH_NIBBLES == 0)
        && tail.iter().fold(0u8, |bits, id| bits | id) < 16
}

/// Horizon dye id (white 0 .. black 15) -> Bedrock legacy dye id
/// used in the item-NBT carrier (`FireworkColor`/`FireworkFade`
/// bytes, catalog star meta: 0 black, 1 red, 2 green, 3 brown,
/// 4 blue, 5 purple, 6 cyan, 7 light_gray, 8 gray, 9 pink,
/// 10 lime, 11 yellow, 12 light_blue, 13 magenta, 14 orange,
/// 15 white). The Bedrock order is the exact reverse of
/// Horizon's, so this is an involution and also converts back.
/// Ids past 15 refuse instead of falling back to a colour.
fn bedrock_dye_id(horizon_id: u32) -> Option<u32> {
    is_dye_id(horizon_id).then(|| DYE_COUNT - 1 - horizon_id)
}

/// Longest dye list converted through a stack buffer
/// instead of the chunked validate-then-convert path:
/// every production list fits it -- the star/fade
/// compositions cap dyes at 8 beside the fuel/star, and
/// a catalog/crafted carrier's colour/fade lists are
/// those same dyes -- so only a command/NBT-given
/// carrier past 8 ids takes the chunked path below.
const SMALL_DYE_IDS: usize = 8;

/// At most `SMALL_DYE_IDS` dye ids -> stored bytes in a
/// stack buffer (the caller copies the returned prefix
/// into its exact-size `Vec` only once every list it
/// owns has validated, so a late invalid id still
/// allocates nothing), reversing Horizon order to
/// Bedrock legacy order iff `REVERSE`. One pass: each
/// id is bound-checked before its cast, so no cast can
/// truncate a colour (256 included), and an invalid id
/// refuses at once instead of after a separate
/// validation scan of the same list. A longer slice
/// refuses here too, so a caller that forgets the bound
/// cannot silently convert only the first 8 ids.
fn small_dye_bytes<const REVERSE: bool>(
    ids: &[u32],
) -> Option<([u8; SMALL_DYE_IDS], usize)> {
    if ids.len() > SMALL_DYE_IDS {
        return None;
    }
    let mut bytes = [0u8; SMALL_DYE_IDS];
    for (slot, &id) in bytes.iter_mut().zip(ids) {
        if !is_dye_id(id) {
            return None;
        }
        *slot = if REVERSE {
            (DYE_COUNT - 1 - id) as u8
        } else {
            id as u8
        };
    }
    Some((bytes, ids.len()))
}

/// Horizon dye ids -> Bedrock legacy dye id bytes (the
/// carrier's stored form), order kept; any id past 15
/// refuses the whole list. The one
/// conversion the carrier constructors share. A list past
/// `MAX_CARRIER_DYE_IDS` refuses before converting: both
/// callers build a carrier list that cap bounds, so
/// checking only in `is_valid` afterwards would allocate a
/// `Vec` proportional to an arbitrary caller slice (the
/// public fade transform takes one) before refusing it.
fn bedrock_dye_ids(horizon_ids: &[u32]) -> Option<Vec<u8>> {
    if horizon_ids.len() > MAX_CARRIER_DYE_IDS {
        return None;
    }
    // Production lists (star/fade dyes) fit the stack
    // buffer: validate and convert in the one pass
    // `small_dye_bytes` makes, then copy the prefix into
    // an exact-size `Vec`, instead of scanning the list
    // once to validate (`dye_ids_valid`) and again to
    // convert through an iterator extend.
    if horizon_ids.len() <= SMALL_DYE_IDS {
        let (bytes, len) =
            small_dye_bytes::<true>(horizon_ids)?;
        return Some(bytes[..len].to_vec());
    }
    // Longer (command/NBT-given) lists keep the chunked
    // validation before allocating: the former `Option`
    // collect grew its destination `Vec` through
    // reallocations, and on a late invalid id it had
    // already allocated and copied the valid prefix only
    // to drop it. The validation also proves every
    // `DYE_COUNT - 1 - id` below fits a `u8`, so the cast
    // cannot truncate a colour. Conversion is a plain
    // `collect` from the slice iterator, whose exact
    // size hint sizes the `Vec` once: the former
    // `with_capacity` + `extend` pre-sized it too, but
    // paid the generic extend bookkeeping per id on a
    // cap-length list for the same exact capacity.
    if !dye_ids_valid(horizon_ids) {
        return None;
    }
    Some(
        horizon_ids
            .iter()
            .map(|id| (DYE_COUNT - 1 - id) as u8)
            .collect(),
    )
}

/// Bedrock dye RGB by legacy dye id, read off the
/// creative-catalog star entries' `customColor` values — not
/// the Java firework RGBs in `DYE_FIREWORK_COLORS`, which
/// differ. Indexed by Bedrock legacy id (black 0 .. white 15).
const BEDROCK_DYE_RGB: [u32; 16] = [
    0x1D1D21, 0xB02E26, 0x5E7C16, 0x835432,
    0x3C44AA, 0x8932B8, 0x169C9C, 0x9D9D97,
    0x474F52, 0xF38BAA, 0x80C71F, 0xFED83D,
    0x3AB3DA, 0xC74EBD, 0xF9801D, 0xF0F0F0,
];

/// Bedrock `firework_star` stack meta/aux for a Horizon dye
/// id. The creative catalog pins meta == legacy dye id ==
/// the carrier's first `FireworkColor` byte (meta 0 / colour
/// [0] / `customColor` 0xFF1D1D21 black, meta 15 / [15] /
/// 0xFFF0F0F0 white, meta 4 blue), i.e. the reverse of the
/// Horizon order — not the Horizon id itself. Crafting used
/// to stamp the Horizon id as meta (blue star meta 11, the
/// catalog's yellow), so a crafted star disagreed with its
/// own carrier NBT and with every catalog star.
pub fn bedrock_star_meta(horizon_id: u32) -> Option<u32> {
    bedrock_dye_id(horizon_id)
}

/// Bedrock star-root `customColor` ARGB for a legacy dye id
/// (`0xFF000000 | dye RGB`, byte-exact against catalog stars);
/// ids past 15 refuse.
fn bedrock_custom_color(legacy_dye_id: u32) -> Option<u32> {
    BEDROCK_DYE_RGB
        .get(usize::try_from(legacy_dye_id).ok()?)
        .map(|rgb| 0xFF00_0000 | rgb)
}

/// One firework explosion in Bedrock carrier form: dye colour
/// and fade as Bedrock legacy dye ids (see `bedrock_dye_id`),
/// stored in their wire byte form -- a legacy id is a byte
/// (0..=15), so `Vec<u32>` storage quadrupled every carrier
/// list (up to `MAX_CARRIER_DYE_IDS` ids each) and let the
/// type itself hold ids past 255 that no carrier byte can
/// name; the constructors refuse those before storage
/// instead. Shape as the Horizon enum (serialise via
/// `bedrock_type`), trail (diamond) and twinkle/flicker
/// (glowstone dust). This is the type `src/crafting.rs`
/// carries in item NBT (the duplicate
/// `FireworkExplosionData` there is deleted); the NBT
/// compound encoding itself stays with the carrier writer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BedrockFireworkExplosion {
    colors: Vec<u8>,
    fade: Vec<u8>,
    pub shape: FireworkShape,
    pub trail: bool,
    pub twinkle: bool,
}

/// Longest carrier colour/fade list: the strict carrier
/// reader in crafting caps every NBT byte array at 4096
/// entries, so a longer `FireworkColor`/`FireworkFade`
/// array is a carrier that reader refuses. Bounding
/// validity here keeps every constructor below from
/// minting such a carrier (a fade slice or colour list
/// past the cap refused, not written and then rejected
/// on read-back), and bounds the `Vec` a caller slice
/// can make this type allocate, as `GRID_CELLS` does for
/// the compositions.
const MAX_CARRIER_DYE_IDS: usize = 4096;

impl BedrockFireworkExplosion {
    /// Carrier validity: at least one colour, every colour/fade
    /// a legacy dye id (0..=15), and neither list past
    /// `MAX_CARRIER_DYE_IDS`, matching the strict carrier
    /// reader in crafting.
    fn is_valid(&self) -> bool {
        // Chunked validation (`dye_bytes_valid`,
        // sixty-four stored bytes per mask test): that
        // matters because a valid carrier -- the
        // production case -- scans both whole lists on
        // every accessor
        // (`color_bytes` + `fade_bytes` + `custom_color`
        // per star NBT), up to `MAX_CARRIER_DYE_IDS` ids
        // each, where the former per-byte OR fold paid a
        // serially dependent OR per id and scanned an
        // invalid carrier to the end before refusing.
        // The empty-colours check stays explicit: an
        // empty list validates, which alone would pass.
        !self.colors.is_empty()
            && self.colors.len() <= MAX_CARRIER_DYE_IDS
            && self.fade.len() <= MAX_CARRIER_DYE_IDS
            && dye_bytes_valid(&self.colors)
            && dye_bytes_valid(&self.fade)
    }

    /// Carrier byte array (`FireworkColor`/`FireworkFade`)
    /// -> legacy dye ids: every byte must be a dye id
    /// (0..=15) and the array no longer than
    /// `MAX_CARRIER_DYE_IDS`, the same bounds `is_valid`
    /// enforces, so the NBT reader in crafting keeps no
    /// second `<= 15` check beside the carrier type. An
    /// empty array is `Some` here (a present empty fade
    /// is legal); empty colours are refused by the
    /// constructors below.
    pub fn carrier_dye_ids(bytes: &[u8]) -> Option<Vec<u32>> {
        if bytes.len() > MAX_CARRIER_DYE_IDS {
            return None;
        }
        // A crafted/catalog carrier's lists fit the stack
        // buffer (see `SMALL_DYE_IDS`): bound-check and
        // widen each byte in one pass, then copy the
        // prefix into an exact-size `Vec`, instead of
        // scanning once to validate (`dye_bytes_valid`)
        // and again to convert. A late invalid byte still
        // allocates nothing.
        if bytes.len() <= SMALL_DYE_IDS {
            let mut ids = [0u32; SMALL_DYE_IDS];
            for (slot, &id) in ids.iter_mut().zip(bytes) {
                if !is_dye_id(u32::from(id)) {
                    return None;
                }
                *slot = u32::from(id);
            }
            return Some(ids[..bytes.len()].to_vec());
        }
        // Longer (command/NBT-given) arrays keep the
        // chunked pre-validation, then convert by plain
        // `collect` from the slice iterator (exact size
        // hint, one exact-size allocation; see
        // `bedrock_dye_ids`): the former `Option` collect
        // grew the destination `Vec` through
        // reallocations per carrier read and allocated
        // for the valid prefix of a list a late invalid
        // byte then refused, and `with_capacity` +
        // `extend` paid generic extend bookkeeping per
        // byte for the same exact capacity.
        if !dye_bytes_valid(bytes) {
            return None;
        }
        Some(bytes.iter().map(|id| u32::from(*id)).collect())
    }

    /// Raw carrier fields -> validated explosion, exactly the
    /// strict reader's rules in crafting (`explosion_from_fields`):
    /// shape is the `FireworkType` byte (past burst refuses),
    /// colours non-empty, every colour/fade a legacy dye id,
    /// neither list past `MAX_CARRIER_DYE_IDS`.
    /// This is the one constructor that reader (and the former
    /// `FireworkExplosionData` literals) use, so no call site
    /// can mint an invalid carrier by hand.
    fn from_carrier_fields(
        colors: Vec<u32>,
        fade: Vec<u32>,
        shape_type: u8,
        trail: bool,
        twinkle: bool,
    ) -> Option<Self> {
        // Validate before converting into the stored byte
        // form, cap included, so an over-cap or past-15
        // list (256 included) refuses before any converted
        // `Vec` is allocated.
        let shape =
            FireworkShape::from_bedrock_type(shape_type)?;
        if colors.is_empty()
            || colors.len() > MAX_CARRIER_DYE_IDS
            || fade.len() > MAX_CARRIER_DYE_IDS
        {
            return None;
        }
        // Each list at or below `SMALL_DYE_IDS` (a
        // crafted/catalog carrier's, see there)
        // validate-and-converts in its stack buffer in
        // one pass, whichever side of a mixed pair it is
        // on: the former both-small gate sent a small
        // list beside a large one down the large path
        // for both, so the small list paid a separate
        // validation scan plus the collect conversion,
        // and an invalid small fade beside large colours
        // was refused only after the chunked scan of up
        // to `MAX_CARRIER_DYE_IDS` colours. Converting
        // the small side(s) first refuses that fade
        // after at most `SMALL_DYE_IDS` checks, and
        // neither `Vec` is allocated until every list
        // has validated, so an invalid list still
        // allocates nothing.
        let small_colors = if colors.len() <= SMALL_DYE_IDS {
            Some(small_dye_bytes::<false>(&colors)?)
        } else {
            None
        };
        let small_fade = if fade.len() <= SMALL_DYE_IDS {
            Some(small_dye_bytes::<false>(&fade)?)
        } else {
            None
        };
        // Longer (command/NBT-given) lists keep the
        // chunked validation (`dye_ids_valid`) before
        // converting; proving every id below `DYE_COUNT`
        // is what makes the conversion cast below exact,
        // never a truncating cast that could mint a
        // different colour byte than the input names.
        // Each such stored `Vec` is a plain `collect`
        // from the slice iterator (exact size hint,
        // sized once; see `bedrock_dye_ids`), not
        // `with_capacity` + `extend` bookkeeping per id;
        // a small side copies its stack-buffer prefix,
        // likewise exact-size.
        if (small_colors.is_none() && !dye_ids_valid(&colors))
            || (small_fade.is_none() && !dye_ids_valid(&fade))
        {
            return None;
        }
        let stored = |ids: &[u32],
                      small: Option<(
            [u8; SMALL_DYE_IDS],
            usize,
        )>|
         -> Vec<u8> {
            match small {
                Some((bytes, len)) => bytes[..len].to_vec(),
                None => {
                    ids.iter().map(|id| *id as u8).collect()
                }
            }
        };
        Some(Self {
            colors: stored(&colors, small_colors),
            fade: stored(&fade, small_fade),
            shape,
            trail,
            twinkle,
        })
    }

    /// Carrier fields as the strict reader actually finds them
    /// in crafting (`explosion_from_fields`): `FireworkColor`
    /// is required (hence not `Option` here), but a missing
    /// `FireworkFade` defaults to no fade, a missing
    /// `FireworkType` to small ball, and missing
    /// `FireworkTrail`/`FireworkFlicker` to `false`. Present
    /// fields are validated exactly as in
    /// `from_carrier_fields` — a present shape byte past burst
    /// or a present fade id past 15 refuses, it does not fall
    /// back to the missing-field default, so that reader keeps
    /// no defaulting match arms beside the carrier type.
    pub fn from_carrier_fields_optional(
        colors: Vec<u32>,
        fade: Option<Vec<u32>>,
        shape_type: Option<u8>,
        trail: Option<bool>,
        twinkle: Option<bool>,
    ) -> Option<Self> {
        Self::from_carrier_fields(
            colors,
            fade.unwrap_or_default(),
            shape_type.unwrap_or_else(|| {
                FireworkShape::SmallBall.bedrock_type()
            }),
            trail.unwrap_or(false),
            twinkle.unwrap_or(false),
        )
    }

    /// Plain/creative-meta star -> carrier: meta is the
    /// legacy dye id (see `bedrock_star_meta`), so it is the
    /// single colour byte verbatim; meta past 15 refuses.
    /// This is the one constructor for that fallback, so no
    /// caller restates the meta order beside the carrier.
    /// Shape/trail/twinkle are the crafted-plain defaults
    /// (small ball, no trail, no twinkle): the creative
    /// catalog stars/rockets in `src/inventory.rs` carry
    /// `FireworkFlicker: 1` in their item NBT, so a catalog
    /// stack reaches the carrier reader with its flicker
    /// intact and never through this meta-only fallback;
    /// minting flicker here would instead make the
    /// representative crafted star (gunpowder + dye, no
    /// glowstone dust) twinkle. (The `src/crafting.rs`
    /// comment claiming the catalog flicker/trail bytes
    /// are both 0 is wrong for flicker; integrator-owned.)
    pub fn from_star_meta(meta: u32) -> Option<Self> {
        // Direct construction, not via `from_carrier_fields`:
        // that route heap-allocated an intermediate
        // `Vec<u32>` for the one meta, then re-validated it
        // (shape-byte lookup + OR fold) and allocated again
        // converting it to the stored byte. The bound check
        // here is the whole validation a single colour
        // needs, and it is what makes the cast exact: a
        // meta past 15 (256 included, which would truncate
        // to black 0) refuses before any cast.
        is_dye_id(meta).then(|| Self {
            colors: vec![meta as u8],
            fade: Vec::new(),
            shape: FireworkShape::SmallBall,
            trail: false,
            twinkle: false,
        })
    }

    /// Stack meta/aux naming this explosion's first colour
    /// (legacy dye id, catalog form); `None` for an invalid
    /// carrier instead of a meta naming another colour.
    pub fn star_meta(&self) -> Option<u32> {
        self.is_valid().then(|| u32::from(self.colors[0]))
    }

    /// Carrier colour bytes for the `FireworkColor` byte
    /// array, in stored order (the stored form already is
    /// those bytes). `None` for an invalid carrier (empty
    /// colours, or any colour/fade past 15) instead of
    /// writing a byte array the strict reader would reject;
    /// ids past 255 cannot be stored at all, so no
    /// truncating cast at the NBT writer can mint a
    /// different colour byte (256 -> 0 black) either.
    pub fn color_bytes(&self) -> Option<Vec<u8>> {
        self.carrier_bytes(&self.colors)
    }

    /// One carrier id list as its byte array, under the
    /// shared validity gate (see `color_bytes`).
    fn carrier_bytes(&self, ids: &[u8]) -> Option<Vec<u8>> {
        // The validity gate is the only check left: the
        // stored ids already are carrier bytes, so copying
        // them cannot truncate or rename a colour.
        self.is_valid().then(|| ids.to_vec())
    }

    /// Carrier fade bytes for the `FireworkFade` byte
    /// array; same validity gate as `color_bytes`, so a
    /// carrier the strict reader would reject writes
    /// neither array.
    pub fn fade_bytes(&self) -> Option<Vec<u8>> {
        self.carrier_bytes(&self.fade)
    }

    /// Star-root `customColor` ARGB: the first colour's Bedrock
    /// dye RGB with alpha, as in the catalog stars / crafting
    /// `star_nbt`. `None` when there is no (valid) first colour;
    /// crafting propagates that refusal instead of writing a
    /// silent black fallback.
    pub fn custom_color(&self) -> Option<u32> {
        // Same validity gate as `star_meta`: a carrier the
        // strict reader would reject (e.g. a later colour or
        // fade past 15) names no colour, even when its first
        // colour alone is a valid legacy dye id.
        self.is_valid()
            .then(|| {
                bedrock_custom_color(u32::from(self.colors[0]))
            })
            .flatten()
    }

    /// Horizon dye ids (white 0 .. black 15, the ids crafting
    /// resolves dye items to) -> Bedrock carrier form. This is
    /// the star-craft boundary: no per-id conversion loop (the
    /// duplicate local `bedrock_dye_id` map in
    /// `src/crafting.rs` is deleted) beside the carrier type.
    /// Empty colours or any id past 15 refuse, matching
    /// `is_valid`; no white fallback like the local duplicate.
    fn from_horizon_dye_ids(
        colors: &[u32],
        fade: &[u32],
        shape: FireworkShape,
        trail: bool,
        twinkle: bool,
    ) -> Option<Self> {
        // Empty colours refuse before converting the fade
        // (the former order allocated the fade list only
        // for `is_valid` to then reject the carrier), and
        // no `is_valid` rescan after converting:
        // `bedrock_dye_ids` already bounds both lists at
        // `MAX_CARRIER_DYE_IDS` and validates every id, so
        // non-empty colours are the only validity condition
        // left to check -- the same reasoning
        // `with_fade_horizon_dye_ids` already relies on.
        if colors.is_empty() {
            return None;
        }
        Some(Self {
            colors: bedrock_dye_ids(colors)?,
            fade: bedrock_dye_ids(fade)?,
            shape,
            trail,
            twinkle,
        })
    }

    /// Fade transform (`FireworkStarFadeRecipe`): same carrier
    /// with the fade replaced by Horizon dye ids, preserving
    /// colours/shape/trail/twinkle exactly. The recipe needs
    /// at least one dye, so an empty fade refuses instead of
    /// clearing an existing fade (no vanilla transform does
    /// that); an invalid input carrier, a fade id past 15,
    /// or a fade list past `MAX_CARRIER_DYE_IDS` likewise
    /// refuses instead of minting a carrier the strict
    /// reader would reject.
    pub fn with_fade_horizon_dye_ids(
        &self,
        fade: &[u32],
    ) -> Option<Self> {
        if fade.is_empty() || !self.is_valid() {
            return None;
        }
        // Convert before cloning anything, and clone only
        // the colours: `..self.clone()` also cloned the
        // old fade list (up to `MAX_CARRIER_DYE_IDS` ids)
        // only to drop it for the replacement, and cloned
        // even when the new fade then refused. No second
        // `is_valid` scan either: `self` is valid above
        // and `bedrock_dye_ids` already bounds/validates
        // every new fade id, so the result cannot be a
        // carrier the strict reader would reject.
        let fade = bedrock_dye_ids(fade)?;
        Some(Self {
            colors: self.colors.clone(),
            fade,
            shape: self.shape,
            trail: self.trail,
            twinkle: self.twinkle,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Name-only cells (meta 0) for the composition tests;
    /// meta-carrying dye cells are spelled out where the
    /// aux is the point.
    fn cells<'a>(names: &[&'a str]) -> Vec<(&'a str, u32)> {
        names.iter().map(|name| (*name, 0)).collect()
    }

    #[test]
    fn shape_bedrock_type_round_trips_and_refuses_past_burst() {
        // Exact (byte, codec name) per shape, pinned
        // independently: the round-trips below alone would
        // pass with two names swapped in `name()`, while
        // the component codec wrote the wrong shape name.
        for (shape, byte, name) in [
            (FireworkShape::SmallBall, 0, "small_ball"),
            (FireworkShape::LargeBall, 1, "large_ball"),
            (FireworkShape::Star, 2, "star"),
            (FireworkShape::Creeper, 3, "creeper"),
            (FireworkShape::Burst, 4, "burst"),
        ] {
            assert_eq!(shape.bedrock_type(), byte, "{name}");
            assert_eq!(shape.name(), name);
            assert_eq!(
                FireworkShape::from_bedrock_type(byte),
                Some(shape)
            );
            assert_eq!(FireworkShape::try_from_name(name), Some(shape));
        }
        assert_eq!(FireworkShape::from_bedrock_type(5), None);
        assert_eq!(FireworkShape::try_from_name("nope"), None);
        // Legacy Horizon default is unchanged for existing callers.
        assert_eq!(FireworkShape::from_name("nope"), FireworkShape::SmallBall);
        // Shape items map strictly; modifiers/ingredients and
        // namespaced forms refuse (no catch-all burst).
        assert_eq!(
            FireworkShape::from_shape_item("fire_charge"),
            Some(FireworkShape::LargeBall)
        );
        assert_eq!(
            FireworkShape::from_shape_item("gold_nugget"),
            Some(FireworkShape::Star)
        );
        // Any head/skull is the creeper shape (Horizon
        // `AbstractSkullBlock`), not the creeper head
        // alone; Bedrock's legacy generic `skull` included.
        for head in ["skeleton_skull", "wither_skeleton_skull",
                     "zombie_head", "player_head", "creeper_head",
                     "dragon_head", "piglin_head", "skull"] {
            assert_eq!(
                FireworkShape::from_shape_item(head),
                Some(FireworkShape::Creeper),
                "{head}"
            );
        }
        // ...and through the star composition the crafting
        // caller builds its carrier from (shape byte 3).
        let headed = star_composition(&cells(&[
            "gunpowder", "red_dye", "zombie_head",
        ]))
        .unwrap();
        assert_eq!(headed.shape, FireworkShape::Creeper);
        assert_eq!(headed.shape.bedrock_type(), 3);
        assert_eq!(
            FireworkShape::from_shape_item("feather"),
            Some(FireworkShape::Burst)
        );
        for item in ["gunpowder", "diamond", "glowstone_dust",
                     "paper", "minecraft:feather", "",
                     "creeper_wall_head", "skeleton_wall_skull",
                     "carved_pumpkin"] {
            assert_eq!(FireworkShape::from_shape_item(item), None, "{item}");
        }
    }

    #[test]
    fn recipe_plans_match_horizon_composition() {
        // Rocket: one shell, 1..=3 fuel = flight duration.
        assert_eq!(flight_duration(1, 1), Some(1));
        assert_eq!(flight_duration(1, 3), Some(3));
        assert_eq!(flight_duration(1, 4), None);
        assert_eq!(flight_duration(1, 0), None);
        // A second shell refuses (Horizon `has_shell` arm),
        // as does no shell.
        assert_eq!(flight_duration(2, 1), None);
        assert_eq!(flight_duration(0, 1), None);
        // Star: one fuel, dyes + modifiers fit beside it.
        assert_eq!(star_plan(1, 1, 0), Some((1, false)));
        assert_eq!(star_plan(1, 5, 3), Some((5, true)));
        assert_eq!(star_plan(1, 8, 0), Some((8, false)));
        assert_eq!(star_plan(1, 8, 3), None);
        assert_eq!(star_plan(1, 0, 0), None);
        assert_eq!(star_plan(1, 1, -1), None);
        assert_eq!(star_plan(1, 1, 4), None);
        // A second fuel refuses (Horizon `has_fuel` arm).
        assert_eq!(star_plan(2, 1, 0), None);
        assert_eq!(star_plan(0, 1, 0), None);
    }

    #[test]
    fn dye_item_names_resolve_through_the_alias_owner() {
        // Every `{colour}_dye` item is its DyeColor id.
        for (id, (name, _)) in DYE_FIREWORK_COLORS.iter().enumerate() {
            assert_eq!(
                horizon_dye_id_for_item(&format!("{name}_dye")),
                Some(id as u32),
                "{name}_dye"
            );
        }
        // The four dye-source items crafting accepts.
        assert_eq!(horizon_dye_id_for_item("bone_meal"), Some(0));
        assert_eq!(horizon_dye_id_for_item("lapis_lazuli"), Some(11));
        assert_eq!(horizon_dye_id_for_item("cocoa_beans"), Some(12));
        assert_eq!(horizon_dye_id_for_item("ink_sac"), Some(15));
        // Legacy Bedrock dye item names the loom/banner
        // owner colours with resolve at the crafting
        // boundary too (green 13, red 14, yellow 4,
        // light_gray 8), so they craft stars/fades.
        assert_eq!(horizon_dye_id_for_item("cactus_green"), Some(13));
        assert_eq!(horizon_dye_id_for_item("rose_red"), Some(14));
        assert_eq!(
            horizon_dye_id_for_item("dandelion_yellow"), Some(4));
        assert_eq!(horizon_dye_id_for_item("silver_dye"), Some(8));
        // ...and through the compositions the crafting
        // caller builds its carrier from (rose red ->
        // legacy red byte 1; cactus green fade id 13).
        let legacy_star = star_composition(&cells(&[
            "gunpowder", "rose_red", "silver_dye",
        ]))
        .unwrap();
        assert_eq!(legacy_star.colors, vec![1, 7]);
        assert_eq!(
            fade_composition(&cells(&["firework_star", "cactus_green"])),
            Some(vec![13])
        );
        // Non-dyes, the meta-coloured generic dye, bare colour
        // names (legacy `silver` included), and namespaced
        // forms refuse.
        for item in ["stone", "dye", "red", "silver",
                     "minecraft:red_dye", "minecraft:rose_red",
                     "_dye", ""] {
            assert_eq!(horizon_dye_id_for_item(item), None, "{item}");
        }
        // Colour-index boundary (items.rs `dye_color_index`):
        // `{colour}_dye` and the dye sources resolve to the
        // Horizon id, but a bare colour name refuses -- no
        // Bedrock item bears one, and the loom/crafting dye
        // boundaries refuse it too, so a non-item `red`
        // stack must not dye sheep/signs here alone.
        for (id, (name, _)) in DYE_FIREWORK_COLORS.iter().enumerate() {
            assert_eq!(
                horizon_dye_id_for_name_or_item(name),
                None,
                "{name}"
            );
            assert_eq!(
                horizon_dye_id_for_name_or_item(
                    &format!("{name}_dye")),
                Some(id as u32),
                "{name}_dye"
            );
        }
        assert_eq!(horizon_dye_id_for_name_or_item("bone_meal"), Some(0));
        assert_eq!(horizon_dye_id_for_name_or_item("lapis_lazuli"), Some(11));
        assert_eq!(horizon_dye_id_for_name_or_item("cocoa_beans"), Some(12));
        assert_eq!(horizon_dye_id_for_name_or_item("ink_sac"), Some(15));
        // Suffixed source names are not Bedrock items.
        assert_eq!(horizon_dye_id_for_name_or_item("ink_sac_dye"), None);
        // Legacy Bedrock dye items resolve to the same ids
        // as crafting; the bare legacy colour name `silver`
        // is not an item and refuses (its item spellings
        // are `silver_dye` / `light_gray_dye` above).
        assert_eq!(
            horizon_dye_id_for_name_or_item("cactus_green"), Some(13));
        assert_eq!(
            horizon_dye_id_for_name_or_item("rose_red"), Some(14));
        assert_eq!(
            horizon_dye_id_for_name_or_item("dandelion_yellow"),
            Some(4));
        assert_eq!(
            horizon_dye_id_for_name_or_item("silver_dye"), Some(8));
        assert_eq!(
            horizon_dye_id_for_name_or_item("silver"), None);
        for item in ["stone", "dye", "red_dye_dye",
                     "bone_meal_dye", "lapis_lazuli_dye",
                     "cocoa_beans_dye", "cactus_green_dye",
                     "rose_red_dye", "dandelion_yellow_dye",
                     "minecraft:red_dye", "_dye", ""] {
            assert_eq!(
                horizon_dye_id_for_name_or_item(item), None, "{item}");
        }
        // Carried Flight is not the recipe's 1..=3: a
        // command/NBT-given stack may carry 0 or past 3,
        // up to the signed Bedrock byte's positive end;
        // refusing those made the launch callers default
        // the rocket to flight 1. A negative byte (the
        // shortest flight) clamps to 0 for the same
        // reason: refusing it made that fallback fly it
        // as a duration-1 rocket. Values no signed byte
        // holds still refuse. (Crafting stays 1..=3 via
        // `flight_duration` above.)
        assert_eq!(valid_flight_duration(0), Some(0));
        assert_eq!(valid_flight_duration(1), Some(1));
        assert_eq!(valid_flight_duration(3), Some(3));
        assert_eq!(valid_flight_duration(4), Some(4));
        assert_eq!(valid_flight_duration(127), Some(127));
        assert_eq!(valid_flight_duration(-1), Some(0));
        assert_eq!(valid_flight_duration(-128), Some(0));
        assert_eq!(valid_flight_duration(128), None);
        assert_eq!(valid_flight_duration(256), None);
        assert_eq!(valid_flight_duration(-129), None);
    }

    #[test]
    fn dye_ids_reverse_between_horizon_and_bedrock() {
        assert_eq!(horizon_dye_id("white"), Some(0));
        assert_eq!(horizon_dye_id("black"), Some(15));
        // Legacy Bedrock `silver` folds to light gray (8)
        // at this owner; every colour-name boundary that
        // delegates here inherits it.
        assert_eq!(horizon_dye_id("silver"), Some(8));
        assert_eq!(horizon_dye_id("nope"), None);
        assert_eq!(bedrock_dye_id(0), Some(15)); // white
        assert_eq!(bedrock_dye_id(15), Some(0)); // black
        for id in 0..16 {
            assert_eq!(bedrock_dye_id(bedrock_dye_id(id).unwrap()), Some(id));
        }
        assert_eq!(bedrock_dye_id(16), None);
        assert_eq!(bedrock_custom_color(0), Some(0xFF1D_1D21));
        assert_eq!(bedrock_custom_color(15), Some(0xFFF0_F0F0));
        assert_eq!(bedrock_custom_color(16), None);
    }

    #[test]
    fn horizon_dye_id_match_agrees_with_color_table() {
        // Regression for the direct-match lookup: every
        // table name resolves to its own index (a swapped
        // or renumbered arm would dye the wrong colour
        // while white/black/silver above still passed),
        // `silver` folds to light_gray's id, and
        // near-miss spellings refuse instead of matching
        // an arm by prefix/case.
        for (id, (name, _)) in DYE_FIREWORK_COLORS.iter().enumerate() {
            assert_eq!(horizon_dye_id(name), Some(id as u32), "{name}");
        }
        assert_eq!(
            horizon_dye_id("silver"),
            horizon_dye_id("light_gray")
        );
        for name in ["", "White", "WHITE", " white", "white ",
                     "light-gray", "light_grey", "grey",
                     "silver_dye", "red_dye", "minecraft:red"] {
            assert_eq!(horizon_dye_id(name), None, "{name:?}");
        }
    }

    #[test]
    fn bedrock_explosion_carries_legacy_ids_and_shape_byte() {
        // Horizon ids red 14, white 0, black fade 15 -> legacy
        // 1, 15, 0; star shape byte 2 (the carrier crafting
        // writes into star/rocket NBT).
        let bedrock = BedrockFireworkExplosion::from_horizon_dye_ids(
            &[14, 0],
            &[15],
            FireworkShape::Star,
            true,
            false,
        )
        .unwrap();
        assert_eq!(bedrock.colors, vec![1, 15]);
        assert_eq!(bedrock.fade, vec![0]);
        assert_eq!(bedrock.shape.bedrock_type(), 2);
        assert!(bedrock.trail && !bedrock.twinkle);
        assert_eq!(bedrock.star_meta(), Some(1));
    }

    #[test]
    fn carrier_fields_constructor_validates_and_custom_color_uses_first() {
        // Red (legacy 1) + white (15), black fade (0), star (2).
        let explosion = BedrockFireworkExplosion::from_carrier_fields(
            vec![1, 15],
            vec![0],
            2,
            true,
            false,
        )
        .unwrap();
        assert_eq!(explosion.shape, FireworkShape::Star);
        assert!(explosion.trail && !explosion.twinkle);
        // First colour wins: red's catalog RGB, not white's.
        assert_eq!(explosion.custom_color(), Some(0xFFB0_2E26));
        // Shape past burst, empty colours, and bad dye ids refuse.
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields(vec![1], vec![], 5, false, false),
            None
        );
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields(vec![], vec![], 0, false, false),
            None
        );
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields(vec![1], vec![16], 0, false, false),
            None
        );
        let empty = BedrockFireworkExplosion {
            colors: Vec::new(),
            fade: Vec::new(),
            shape: FireworkShape::SmallBall,
            trail: false,
            twinkle: false,
        };
        assert_eq!(empty.custom_color(), None);
        // First colour valid but carrier invalid (later colour
        // / fade past 15): no colour, same gate as `star_meta`.
        let invalid = BedrockFireworkExplosion {
            colors: vec![1, 16],
            ..explosion.clone()
        };
        assert_eq!(invalid.custom_color(), None);
        let invalid_fade = BedrockFireworkExplosion {
            fade: vec![16],
            ..explosion
        };
        assert_eq!(invalid_fade.custom_color(), None);
    }

    #[test]
    fn carrier_fields_optional_defaults_only_missing_fields() {
        // All optional fields missing: no fade, small ball,
        // no trail/twinkle (the strict reader's defaults).
        let plain = BedrockFireworkExplosion::from_carrier_fields_optional(
            vec![1],
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(plain.fade, Vec::<u8>::new());
        assert_eq!(plain.shape, FireworkShape::SmallBall);
        assert!(!plain.trail && !plain.twinkle);
        // Present fields pass through unchanged and match the
        // all-required constructor for the same carrier.
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields_optional(
                vec![1, 15],
                Some(vec![0]),
                Some(2),
                Some(true),
                Some(false),
            ),
            BedrockFireworkExplosion::from_carrier_fields(
                vec![1, 15],
                vec![0],
                2,
                true,
                false,
            )
        );
        // Present-but-invalid refuses; it never defaults.
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields_optional(
                vec![1],
                None,
                Some(5),
                None,
                None,
            ),
            None
        );
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields_optional(
                vec![1],
                Some(vec![16]),
                None,
                None,
                None,
            ),
            None
        );
        // Colours stay required and validated.
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields_optional(
                vec![],
                None,
                None,
                None,
                None,
            ),
            None
        );
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields_optional(
                vec![16],
                None,
                None,
                None,
                None,
            ),
            None
        );
    }

    #[test]
    fn horizon_dye_id_constructor_and_fade() {
        // Horizon ids: red 14, white 0, black 15.
        let bedrock = BedrockFireworkExplosion::from_horizon_dye_ids(
            &[14, 0],
            &[15],
            FireworkShape::Star,
            true,
            false,
        )
        .unwrap();
        assert_eq!(bedrock.colors, vec![1, 15]); // legacy red, white
        assert_eq!(bedrock.fade, vec![0]); // legacy black
        assert_eq!(bedrock.custom_color(), Some(0xFFB0_2E26));
        // Empty colours and ids past 15 refuse (no white fallback).
        assert_eq!(
            BedrockFireworkExplosion::from_horizon_dye_ids(
                &[],
                &[],
                FireworkShape::SmallBall,
                false,
                false,
            ),
            None
        );
        assert_eq!(
            BedrockFireworkExplosion::from_horizon_dye_ids(
                &[16],
                &[],
                FireworkShape::SmallBall,
                false,
                false,
            ),
            None
        );
        // Fade replaces only the fade (Horizon blue 11 -> legacy 4).
        let faded = bedrock.with_fade_horizon_dye_ids(&[11]).unwrap();
        assert_eq!(faded.fade, vec![4]);
        assert_eq!(faded.colors, bedrock.colors);
        assert_eq!(faded.shape, bedrock.shape);
        assert!(faded.trail && !faded.twinkle);
        // A second fade overwrites the first (vanilla fade
        // recipe overwrites any existing fades); it neither
        // appends to nor keeps the old fade colours.
        // Horizon red 14 / white 0 -> legacy 1 / 15.
        let refaded =
            faded.with_fade_horizon_dye_ids(&[14, 0]).unwrap();
        assert_eq!(refaded.fade, vec![1, 15]);
        assert_eq!(refaded.colors, bedrock.colors);
        assert_eq!(bedrock.with_fade_horizon_dye_ids(&[16]), None);
        // No dye, no fade recipe: empty refuses instead of
        // clearing the existing fade.
        assert_eq!(bedrock.with_fade_horizon_dye_ids(&[]), None);
        assert_eq!(faded.with_fade_horizon_dye_ids(&[]), None);
        let invalid = BedrockFireworkExplosion {
            colors: vec![16],
            ..bedrock.clone()
        };
        assert_eq!(invalid.with_fade_horizon_dye_ids(&[0]), None);
    }

    #[test]
    fn fade_replacement_drops_old_fade_at_cap_and_keeps_input() {
        // Old fade at the carrier cap: replacing it must
        // yield exactly the new fade (not append/keep any
        // of the 4096 old ids), preserve colours/shape/
        // trail/twinkle, and leave the input carrier --
        // the stack the recipe consumed a copy of --
        // untouched. Horizon blue 11 -> legacy 4.
        let capped = BedrockFireworkExplosion::from_carrier_fields(
            vec![1, 15],
            vec![0; MAX_CARRIER_DYE_IDS],
            2,
            true,
            true,
        )
        .unwrap();
        let faded = capped.with_fade_horizon_dye_ids(&[11]).unwrap();
        assert_eq!(faded.fade, vec![4]);
        assert_eq!(faded.colors, vec![1, 15]);
        assert_eq!(faded.shape, FireworkShape::Star);
        assert!(faded.trail && faded.twinkle);
        assert_eq!(capped.fade.len(), MAX_CARRIER_DYE_IDS);
        assert!(capped.fade.iter().all(|id| *id == 0));
        // A refusing new fade likewise leaves the input
        // carrier exactly as it was.
        assert_eq!(capped.with_fade_horizon_dye_ids(&[16]), None);
        assert_eq!(capped.fade.len(), MAX_CARRIER_DYE_IDS);
    }

    #[test]
    fn star_meta_is_legacy_id_not_horizon_id() {
        // Catalog form: meta == legacy dye id (black 0,
        // blue 4, red 1, white 15), reverse of Horizon ids
        // (white 0, blue 11, red 14, black 15).
        assert_eq!(bedrock_star_meta(0), Some(15)); // white
        assert_eq!(bedrock_star_meta(11), Some(4)); // blue
        assert_eq!(bedrock_star_meta(14), Some(1)); // red
        assert_eq!(bedrock_star_meta(15), Some(0)); // black
        assert_eq!(bedrock_star_meta(16), None);
        // Every dye, explicit catalog metas in Horizon
        // order (white, orange, magenta, light_blue,
        // yellow, lime, pink, gray, light_gray, cyan,
        // purple, blue, brown, green, red, black ->
        // legacy 15 down to 0), not derived from the
        // table under test.
        for (horizon_id, meta) in [
            15, 14, 13, 12, 11, 10, 9, 8,
            7, 6, 5, 4, 3, 2, 1, 0,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                bedrock_star_meta(horizon_id as u32),
                Some(meta),
                "horizon dye {horizon_id}"
            );
        }
        // Meta fallback mints exactly that colour, and the
        // carrier reports the same meta back.
        let blue = BedrockFireworkExplosion::from_star_meta(4).unwrap();
        assert_eq!(blue.colors, vec![4]);
        assert_eq!(blue.custom_color(), Some(0xFF3C_44AA));
        assert_eq!(blue.star_meta(), Some(4));
        assert_eq!(BedrockFireworkExplosion::from_star_meta(16), None);
        // A crafted carrier's meta is its first legacy colour,
        // matching the catalog star of that colour.
        let crafted = BedrockFireworkExplosion::from_horizon_dye_ids(
            &[11],
            &[],
            FireworkShape::SmallBall,
            false,
            false,
        )
        .unwrap();
        assert_eq!(crafted.star_meta(), bedrock_star_meta(11));
        let invalid = BedrockFireworkExplosion {
            colors: vec![16],
            ..crafted
        };
        assert_eq!(invalid.star_meta(), None);
    }

    #[test]
    fn special_compositions_match_horizon_recipes() {
        // Star: fuel + dyes in grid order (blue 11 -> legacy
        // 4 first, so meta names blue), shape/trail/twinkle.
        let star = star_composition(&cells(&[
            "blue_dye", "gunpowder", "gold_nugget",
            "diamond", "glowstone_dust", "black_dye",
        ]))
        .unwrap();
        assert_eq!(star.colors, vec![4, 0]);
        assert_eq!(star.shape, FireworkShape::Star);
        assert!(star.trail && star.twinkle);
        assert_eq!(star.star_meta(), Some(4));
        // Plain star: small ball, no modifiers; dye-source
        // items resolve (bone meal white -> legacy 15).
        let plain =
            star_composition(&cells(&["gunpowder", "bone_meal"])).unwrap();
        assert_eq!(plain.colors, vec![15]);
        assert_eq!(plain.shape, FireworkShape::SmallBall);
        assert!(!plain.trail && !plain.twinkle);
        // Bedrock dye-source items colour a star only alone
        // beside the fuel (legacy white/blue/brown/black):
        // mixed with another colour, a shape, trail or
        // twinkle -- or a second source -- they refuse,
        // where the proper dyes above mix freely.
        for (source, legacy) in [("bone_meal", 15),
                                 ("lapis_lazuli", 4),
                                 ("cocoa_beans", 3),
                                 ("ink_sac", 0)] {
            let sourced = star_composition(
                &cells(&["gunpowder", source])).unwrap();
            assert_eq!(sourced.colors, vec![legacy], "{source}");
            for extra in ["red_dye", "feather", "diamond",
                          "glowstone_dust", source] {
                assert_eq!(
                    star_composition(
                        &cells(&["gunpowder", source, extra])),
                    None,
                    "{source} + {extra}"
                );
            }
        }
        // Full grid: fuel + 8 dyes fits, fuel + 8 dyes + a
        // modifier does not (`star_plan` beside the fuel).
        let full: Vec<&str> = std::iter::once("gunpowder")
            .chain(std::iter::repeat_n("red_dye", 8))
            .collect();
        assert!(star_composition(&cells(&full)).is_some());
        let mut over = full.clone();
        over.push("diamond");
        assert_eq!(star_composition(&cells(&over)), None);
        // Refusals: no/second fuel, no dye, second shape,
        // second trail/twinkle, foreign cells.
        for grid in [
            vec!["red_dye"],
            vec!["gunpowder", "gunpowder", "red_dye"],
            vec!["gunpowder", "diamond"],
            vec!["gunpowder", "red_dye", "feather", "gold_nugget"],
            vec!["gunpowder", "red_dye", "diamond", "diamond"],
            vec!["gunpowder", "red_dye", "glowstone_dust",
                 "glowstone_dust"],
            vec!["gunpowder", "red_dye", "paper"],
            vec!["gunpowder", "red_dye", "firework_star"],
            vec!["gunpowder", "minecraft:red_dye"],
            vec![],
        ] {
            assert_eq!(star_composition(&cells(&grid)), None, "{grid:?}");
        }
        // Fade: one star + dyes (grid order, Horizon ids);
        // second star / fuel / non-dye / no dye refuse.
        assert_eq!(
            fade_composition(&cells(&["red_dye", "firework_star", "black_dye"])),
            Some(vec![14, 15])
        );
        // Dye-source items cannot add a fade at all, alone
        // or beside a proper dye.
        for source in ["bone_meal", "lapis_lazuli",
                       "cocoa_beans", "ink_sac"] {
            assert_eq!(
                fade_composition(
                    &cells(&["firework_star", source])),
                None,
                "{source}"
            );
            assert_eq!(
                fade_composition(&cells(
                    &["firework_star", "red_dye", source])),
                None,
                "red_dye + {source}"
            );
        }
        // Full grid: star + 8 dyes fits, a ninth dye does
        // not (no 10-cell grid in Horizon `matches`).
        let fade_full: Vec<&str> = std::iter::once("firework_star")
            .chain(std::iter::repeat_n("red_dye", 8))
            .collect();
        assert_eq!(fade_composition(&cells(&fade_full)), Some(vec![14; 8]));
        let mut fade_over = fade_full.clone();
        fade_over.push("red_dye");
        assert_eq!(fade_composition(&cells(&fade_over)), None);
        for grid in [
            vec!["firework_star"],
            vec!["firework_star", "firework_star", "red_dye"],
            vec!["firework_star", "gunpowder", "red_dye"],
            vec!["firework_star", "paper"],
            vec!["red_dye", "blue_dye"],
        ] {
            assert_eq!(fade_composition(&cells(&grid)), None, "{grid:?}");
        }
        // Rocket with stars: flight is the fuel count.
        assert_eq!(
            rocket_composition(&cells(&[
                "paper", "gunpowder", "gunpowder",
                "firework_star", "firework_star",
            ])),
            Some((2, 2))
        );
        assert_eq!(
            rocket_composition(&cells(&[
                "firework_star", "gunpowder", "paper",
            ])),
            Some((1, 1))
        );
        // Full grid: shell + 1 fuel + 7 stars fits, an
        // eighth star (10 cells) refuses; 3 fuel leaves
        // room for only 5 stars.
        let rocket_full: Vec<&str> = ["paper", "gunpowder"]
            .into_iter()
            .chain(std::iter::repeat_n("firework_star", 7))
            .collect();
        assert_eq!(rocket_composition(&cells(&rocket_full)), Some((1, 7)));
        let mut rocket_over = rocket_full.clone();
        rocket_over.push("firework_star");
        assert_eq!(rocket_composition(&cells(&rocket_over)), None);
        let rocket_fuelled: Vec<&str> =
            ["paper", "gunpowder", "gunpowder", "gunpowder"]
                .into_iter()
                .chain(std::iter::repeat_n("firework_star", 6))
                .collect();
        assert_eq!(rocket_composition(&cells(&rocket_fuelled)), None);
        // The other full-grid corner: 3 fuel leaves room
        // for exactly five stars (vanilla rocket cap at
        // flight 3), and that grid still crafts.
        let rocket_max_stars: Vec<&str> =
            ["paper", "gunpowder", "gunpowder", "gunpowder"]
                .into_iter()
                .chain(std::iter::repeat_n("firework_star", 5))
                .collect();
        assert_eq!(
            rocket_composition(&cells(&rocket_max_stars)),
            Some((3, 5))
        );
        // Refusals: starless (plain table craft), second
        // shell, no/4 fuel, foreign cells.
        for grid in [
            vec!["paper", "gunpowder"],
            vec!["paper", "paper", "gunpowder", "firework_star"],
            vec!["paper", "firework_star"],
            vec!["paper", "gunpowder", "gunpowder", "gunpowder",
                 "gunpowder", "firework_star"],
            vec!["paper", "gunpowder", "red_dye"],
            vec!["gunpowder", "firework_star"],
        ] {
            assert_eq!(rocket_composition(&cells(&grid)), None, "{grid:?}");
        }
    }

    #[test]
    fn compositions_refuse_slices_larger_than_a_grid() {
        // 10 cells is not a crafting grid (3x3 max): all
        // three compositions refuse up front, however
        // dye/fuel/star-shaped the cells are, instead of
        // scanning/allocating over an arbitrary slice.
        let dyes = vec!["red_dye"; GRID_CELLS + 1];
        assert_eq!(star_composition(&cells(&dyes)), None);
        assert_eq!(fade_composition(&cells(&dyes)), None);
        assert_eq!(rocket_composition(&cells(&dyes)), None);
        let mut star_over = vec!["gunpowder"];
        star_over.extend(vec!["red_dye"; GRID_CELLS]);
        assert_eq!(star_composition(&cells(&star_over)), None);
        // A full 9-cell grid still classifies (bound is
        // inclusive, matching the full-grid cases above).
        assert!(is_grid(&cells(&vec!["paper"; GRID_CELLS])));
        assert!(!is_grid(&cells(&vec!["paper"; GRID_CELLS + 1])));
    }

    #[test]
    fn bedrock_explosion_refuses_unrepresentable_data() {
        // A colour/fade id past 15 is not a carrier the strict
        // reader accepts, and names no meta or custom colour.
        let bad_id = BedrockFireworkExplosion {
            colors: vec![16],
            fade: Vec::new(),
            shape: FireworkShape::SmallBall,
            trail: false,
            twinkle: false,
        };
        assert!(!bad_id.is_valid());
        assert_eq!(bad_id.star_meta(), None);
        assert_eq!(bad_id.custom_color(), None);
        assert_eq!(bad_id.with_fade_horizon_dye_ids(&[0]), None);
        // Carrier byte views refuse an invalid carrier
        // instead of writing bytes the strict reader
        // rejects: 16 and 255 are storable bytes but no
        // dye id, and neither writes bytes. An id past
        // 255 (256 would cast to 0 black) cannot be stored
        // at all: the constructor refuses it in either
        // list instead of truncating it into a colour.
        assert_eq!(bad_id.color_bytes(), None);
        assert_eq!(bad_id.fade_bytes(), None);
        let truncating = BedrockFireworkExplosion {
            colors: vec![255],
            ..bad_id.clone()
        };
        assert_eq!(truncating.color_bytes(), None);
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields(
                vec![256], Vec::new(), 0, false, false),
            None
        );
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields(
                vec![1], vec![256], 0, false, false),
            None
        );
        // An invalid fade blocks both arrays, matching the
        // `custom_color`/`star_meta` validity gate.
        let bad_fade = BedrockFireworkExplosion {
            colors: vec![1],
            fade: vec![16],
            ..bad_id
        };
        assert_eq!(bad_fade.color_bytes(), None);
        assert_eq!(bad_fade.fade_bytes(), None);
        // Valid carrier: bytes are the legacy ids verbatim,
        // in stored order, fade included.
        let valid = BedrockFireworkExplosion::from_carrier_fields(
            vec![1, 15],
            vec![0, 4],
            2,
            true,
            false,
        )
        .unwrap();
        assert_eq!(valid.color_bytes(), Some(vec![1, 15]));
        assert_eq!(valid.fade_bytes(), Some(vec![0, 4]));
        // Byte-array reader (crafting `nbt_dye_ids`
        // delegates here): ids verbatim, empty fade legal,
        // any byte past 15 refuses the whole array.
        assert_eq!(
            BedrockFireworkExplosion::carrier_dye_ids(&[1, 15]),
            Some(vec![1, 15])
        );
        assert_eq!(
            BedrockFireworkExplosion::carrier_dye_ids(&[]),
            Some(Vec::new())
        );
        assert_eq!(
            BedrockFireworkExplosion::carrier_dye_ids(&[1, 16]),
            None
        );
        assert_eq!(
            BedrockFireworkExplosion::carrier_dye_ids(&[255]),
            None
        );
        // List length: the strict carrier reader caps byte
        // arrays at 4096, so a longer colour/fade list is
        // a carrier it refuses; no constructor mints one.
        // The cap itself still round-trips.
        let at_cap = vec![1; MAX_CARRIER_DYE_IDS];
        let capped = BedrockFireworkExplosion::from_carrier_fields(
            at_cap.clone(),
            at_cap.clone(),
            0,
            false,
            false,
        )
        .unwrap();
        assert_eq!(
            capped.color_bytes().map(|b| b.len()),
            Some(MAX_CARRIER_DYE_IDS)
        );
        assert_eq!(
            BedrockFireworkExplosion::carrier_dye_ids(
                &vec![1; MAX_CARRIER_DYE_IDS]
            )
            .map(|ids| ids.len()),
            Some(MAX_CARRIER_DYE_IDS)
        );
        let over_cap = vec![1; MAX_CARRIER_DYE_IDS + 1];
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields(
                over_cap.clone(),
                Vec::new(),
                0,
                false,
                false,
            ),
            None
        );
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields(
                vec![1],
                over_cap,
                0,
                false,
                false,
            ),
            None
        );
        assert_eq!(
            BedrockFireworkExplosion::carrier_dye_ids(
                &vec![1; MAX_CARRIER_DYE_IDS + 1]
            ),
            None
        );
        // The shared Horizon->legacy conversion refuses an
        // over-cap list itself, before allocating the
        // converted Vec the carrier cap would then reject;
        // the cap itself still converts.
        assert_eq!(
            bedrock_dye_ids(&vec![0; MAX_CARRIER_DYE_IDS + 1]),
            None
        );
        assert_eq!(
            bedrock_dye_ids(&vec![0; MAX_CARRIER_DYE_IDS])
                .map(|ids| ids.len()),
            Some(MAX_CARRIER_DYE_IDS)
        );
        // Fade transform: an over-cap fade slice refuses
        // instead of minting an unreadable carrier; the
        // cap itself is accepted.
        assert_eq!(
            valid.with_fade_horizon_dye_ids(
                &vec![0; MAX_CARRIER_DYE_IDS + 1]
            ),
            None
        );
        assert_eq!(
            valid
                .with_fade_horizon_dye_ids(
                    &vec![0; MAX_CARRIER_DYE_IDS]
                )
                .map(|e| e.fade.len()),
            Some(MAX_CARRIER_DYE_IDS)
        );
    }

    #[test]
    fn generic_dye_meta_colours_star_and_fade() {
        // Legacy generic `dye` aux is the reversed legacy
        // order (black 0 .. white 15) plus 16..=19 extra
        // black/brown/blue/white -- the loom owner's table,
        // now the firework owner's too, so the stack that
        // dyes a banner crafts a star of the same colour.
        assert_eq!(horizon_dye_id_for_item_meta("dye", 0), Some(15));
        assert_eq!(horizon_dye_id_for_item_meta("dye", 1), Some(14));
        assert_eq!(horizon_dye_id_for_item_meta("dye", 15), Some(0));
        assert_eq!(horizon_dye_id_for_item_meta("dye", 16), Some(15));
        assert_eq!(horizon_dye_id_for_item_meta("dye", 17), Some(12));
        assert_eq!(horizon_dye_id_for_item_meta("dye", 18), Some(11));
        assert_eq!(horizon_dye_id_for_item_meta("dye", 19), Some(0));
        assert_eq!(horizon_dye_id_for_item_meta("dye", 20), None);
        // Named dyes are aux-0 items (loom rule): nonzero
        // meta refuses instead of painting as the name.
        assert_eq!(
            horizon_dye_id_for_item_meta("red_dye", 0), Some(14));
        assert_eq!(horizon_dye_id_for_item_meta("red_dye", 1), None);
        assert_eq!(horizon_dye_id_for_item_meta("ink_sac", 1), None);
        // Through the compositions the crafting caller
        // builds from: dye aux 1 (red) -> legacy red byte
        // 1, meta names red; aux 19 (white) fade id 0.
        let star = star_composition(&[
            ("gunpowder", 0), ("dye", 1),
        ])
        .unwrap();
        assert_eq!(star.colors, vec![1]);
        assert_eq!(star.star_meta(), Some(1));
        assert_eq!(
            fade_composition(&[("firework_star", 4), ("dye", 19)]),
            Some(vec![0])
        );
        // Aux past 19 / named dye with meta refuse the
        // whole composition, never a guessed colour.
        assert_eq!(
            star_composition(&[("gunpowder", 0), ("dye", 20)]),
            None
        );
        assert_eq!(
            fade_composition(&[
                ("firework_star", 0), ("red_dye", 1),
            ]),
            None
        );
        // Generic aux 0/3/4/15 are the dye-source items
        // themselves (ink sac/cocoa/lapis/bone meal), so
        // Bedrock's alone-only / no-fade rule applies to
        // that spelling too: alone beside the fuel each
        // crafts its colour, mixed with another colour or
        // an effect -- or as a fade -- it refuses, exactly
        // as the named item does above. Aux 16..=19 are
        // the proper dyes and mix/fade freely.
        for (aux, legacy) in [(0, 0), (3, 3), (4, 4), (15, 15)] {
            let alone = star_composition(&[
                ("gunpowder", 0), ("dye", aux),
            ])
            .unwrap();
            assert_eq!(alone.colors, vec![legacy], "dye aux {aux}");
            for extra in [("red_dye", 0), ("diamond", 0),
                          ("glowstone_dust", 0), ("feather", 0)] {
                assert_eq!(
                    star_composition(&[
                        ("gunpowder", 0), ("dye", aux), extra,
                    ]),
                    None,
                    "dye aux {aux} + {extra:?}"
                );
            }
            assert_eq!(
                fade_composition(&[
                    ("firework_star", 0), ("dye", aux),
                ]),
                None,
                "fade dye aux {aux}"
            );
        }
        let proper = star_composition(&[
            ("gunpowder", 0), ("dye", 16), ("red_dye", 0),
            ("diamond", 0),
        ])
        .unwrap();
        assert_eq!(proper.colors, vec![0, 1]);
        assert!(proper.trail);
        assert_eq!(
            fade_composition(&[("firework_star", 0), ("dye", 16)]),
            Some(vec![15])
        );
    }

    #[test]
    fn compositions_refuse_non_vanilla_aux_variants() {
        // Aux-0 ingredients with a nonzero meta are no
        // vanilla variant: they refuse instead of crafting
        // by name alone (the named-dye rule, extended to
        // fuel/trail/twinkle/shape/shell cells).
        for grid in [
            vec![("gunpowder", 1), ("red_dye", 0)],
            vec![("gunpowder", 0), ("red_dye", 0),
                 ("diamond", 7)],
            vec![("gunpowder", 0), ("red_dye", 0),
                 ("glowstone_dust", 2)],
            vec![("gunpowder", 0), ("red_dye", 0),
                 ("feather", 1)],
            vec![("gunpowder", 0), ("red_dye", 0),
                 ("creeper_head", 1)],
        ] {
            assert_eq!(star_composition(&grid), None, "{grid:?}");
        }
        // The legacy generic `skull` aux selects the head
        // type, so a nonzero aux still crafts creeper --
        // but only aux 0..=6 are heads (skeleton..piglin);
        // past 6 is no vanilla variant and refuses instead
        // of crafting creeper by name alone.
        let headed = star_composition(&[
            ("gunpowder", 0), ("red_dye", 0), ("skull", 4),
        ])
        .unwrap();
        assert_eq!(headed.shape, FireworkShape::Creeper);
        assert_eq!(
            star_composition(&[
                ("gunpowder", 0), ("red_dye", 0), ("skull", 6),
            ])
            .map(|star| star.shape),
            Some(FireworkShape::Creeper)
        );
        for aux in [7, u32::MAX] {
            assert_eq!(
                star_composition(&[
                    ("gunpowder", 0), ("red_dye", 0),
                    ("skull", aux),
                ]),
                None,
                "skull aux {aux}"
            );
        }
        // A star cell's meta is its catalog colour: 15
        // (white) crafts, past 15 refuses in fade and
        // rocket instead of preserving/embedding a meta
        // no catalog star carries.
        assert_eq!(
            fade_composition(&[
                ("firework_star", 15), ("red_dye", 0),
            ]),
            Some(vec![14])
        );
        assert_eq!(
            fade_composition(&[
                ("firework_star", 16), ("red_dye", 0),
            ]),
            None
        );
        assert_eq!(
            rocket_composition(&[
                ("paper", 0), ("gunpowder", 0),
                ("firework_star", 15),
            ]),
            Some((1, 1))
        );
        for grid in [
            vec![("paper", 1), ("gunpowder", 0),
                 ("firework_star", 0)],
            vec![("paper", 0), ("gunpowder", 3),
                 ("firework_star", 0)],
            vec![("paper", 0), ("gunpowder", 0),
                 ("firework_star", 99)],
        ] {
            assert_eq!(
                rocket_composition(&grid), None, "{grid:?}");
        }
    }

    #[test]
    fn catalog_star_meta_custom_colors_and_plain_defaults() {
        // Every creative-catalog star (`src/inventory.rs`):
        // meta == FireworkColor[0] == legacy dye id, and
        // customColor == 0xFF000000 | that dye's Bedrock
        // RGB (byte-decoded from all 16 catalog entries,
        // not the Horizon firework RGBs).
        let catalog_custom = [
            0xFF1D_1D21, 0xFFB0_2E26, 0xFF5E_7C16, 0xFF83_5432,
            0xFF3C_44AA, 0xFF89_32B8, 0xFF16_9C9C, 0xFF9D_9D97,
            0xFF47_4F52, 0xFFF3_8BAA, 0xFF80_C71F, 0xFFFE_D83D,
            0xFF3A_B3DA, 0xFFC7_4EBD, 0xFFF9_801D, 0xFFF0_F0F0,
        ];
        for (meta, custom) in catalog_custom.iter().enumerate() {
            let star = BedrockFireworkExplosion::from_star_meta(
                meta as u32,
            )
            .unwrap();
            assert_eq!(star.colors, vec![meta as u8], "meta {meta}");
            assert_eq!(star.custom_color(), Some(*custom), "meta {meta}");
            assert_eq!(star.star_meta(), Some(meta as u32));
            // Meta-only fallback is the crafted-plain form:
            // small ball, no fade/trail/twinkle. Catalog
            // stacks carry FireworkFlicker: 1 in NBT and do
            // not pass through here (see `from_star_meta`).
            assert_eq!(star.shape, FireworkShape::SmallBall);
            assert!(star.fade.is_empty());
            assert!(!star.trail && !star.twinkle);
        }
    }

    #[test]
    fn carrier_validity_chunk_boundary() {
        // `is_valid` validates every stored id chunked
        // (`dye_bytes_valid`): ids whose bits combine to
        // exactly 15 (8 | 7, fade 15) are all valid dye
        // ids and the carrier writes its bytes...
        let carrier = |colors: Vec<u8>, fade: Vec<u8>| {
            BedrockFireworkExplosion {
                colors,
                fade,
                shape: FireworkShape::SmallBall,
                trail: false,
                twinkle: false,
            }
        };
        let boundary = carrier(vec![8, 7], vec![15]);
        assert!(boundary.is_valid());
        assert_eq!(boundary.color_bytes(), Some(vec![8, 7]));
        assert_eq!(boundary.fade_bytes(), Some(vec![15]));
        // ...while any single id carrying a bit at or
        // above 16 -- in colours or fade, first or later
        // -- refuses the whole carrier, however valid the
        // rest are.
        for invalid in [
            carrier(vec![16], vec![]),
            carrier(vec![1, 16], vec![]),
            carrier(vec![255], vec![]),
            carrier(vec![1], vec![32]),
            carrier(vec![8, 7], vec![15, 16]),
        ] {
            assert!(!invalid.is_valid(), "{invalid:?}");
            assert_eq!(invalid.color_bytes(), None);
            assert_eq!(invalid.fade_bytes(), None);
            assert_eq!(invalid.star_meta(), None);
            assert_eq!(invalid.custom_color(), None);
        }
        // Empty colours refuse even though an empty list
        // validates: the non-empty check is not subsumed
        // by the chunked validation.
        assert!(!carrier(vec![], vec![]).is_valid());
        assert!(!carrier(vec![], vec![1]).is_valid());
    }

    #[test]
    fn star_dye_stack_buffer_keeps_eight_in_order_and_refuses_ninth() {
        // Regression for the stack dye buffer in
        // `star_composition`: a full grid's 8 distinct
        // dyes survive in grid order (Horizon white 0,
        // red 14, blue 11, black 15, yellow 4, lime 5,
        // pink 6, cyan 9 -> legacy 15, 1, 4, 0, 11, 10,
        // 9, 6), not truncated to the buffer's first
        // slots or reordered, and the first dye still
        // names the star meta.
        let star = star_composition(&cells(&[
            "gunpowder", "white_dye", "red_dye", "blue_dye",
            "black_dye", "yellow_dye", "lime_dye", "pink_dye",
            "cyan_dye",
        ]))
        .unwrap();
        assert_eq!(star.colors, vec![15, 1, 4, 0, 11, 10, 9, 6]);
        assert_eq!(star.star_meta(), Some(15));
        // Nine dye cells fill the whole grid with no room
        // for fuel: refuse, never overflow/panic on the
        // 8-slot buffer.
        assert_eq!(
            star_composition(&cells(&vec!["red_dye"; GRID_CELLS])),
            None
        );
        // Fade's pre-sized list likewise keeps all 8
        // distinct dye ids in grid order.
        assert_eq!(
            fade_composition(&cells(&[
                "firework_star", "white_dye", "red_dye",
                "blue_dye", "black_dye", "yellow_dye",
                "lime_dye", "pink_dye", "cyan_dye",
            ])),
            Some(vec![0, 14, 11, 15, 4, 5, 6, 9])
        );
    }

    #[test]
    fn dye_id_conversions_keep_order_and_refuse_late_invalid() {
        // Regression for the chunked-validation + exact-capacity
        // conversions (`bedrock_dye_ids`, `carrier_dye_ids`,
        // `from_carrier_fields` storage): all 16 ids survive
        // in order (Horizon 0..=15 -> legacy 15..=0, carrier
        // bytes verbatim), sized once with no spare capacity
        // from a grown collect, and empty stays empty.
        let horizon: Vec<u32> = (0..16).collect();
        let legacy = bedrock_dye_ids(&horizon).unwrap();
        assert_eq!(
            legacy,
            (0..16).rev().map(|id| id as u8).collect::<Vec<_>>()
        );
        assert_eq!(legacy.capacity(), legacy.len());
        let read_back =
            BedrockFireworkExplosion::carrier_dye_ids(&legacy)
                .unwrap();
        assert_eq!(
            read_back,
            (0..16).rev().collect::<Vec<u32>>()
        );
        assert_eq!(read_back.capacity(), read_back.len());
        assert_eq!(bedrock_dye_ids(&[]), Some(Vec::new()));
        let carrier = BedrockFireworkExplosion::from_carrier_fields(
            horizon.clone(),
            horizon.iter().rev().copied().collect(),
            0,
            false,
            false,
        )
        .unwrap();
        assert_eq!(
            carrier.colors,
            (0..16).map(|id| id as u8).collect::<Vec<_>>()
        );
        assert_eq!(carrier.fade, legacy);
        // An invalid id only at the last position -- plain
        // past-15, carrying a valid low bit, or past a byte
        // (256 would truncate to black 0) -- refuses every
        // conversion whole; the fold must not stop at the
        // valid prefix the former collect had converted.
        for bad in [16, 17, 256, u32::MAX] {
            let mut ids = vec![1; 64];
            ids[63] = bad;
            assert_eq!(bedrock_dye_ids(&ids), None, "bad {bad}");
            assert_eq!(
                BedrockFireworkExplosion::from_carrier_fields(
                    ids.clone(),
                    Vec::new(),
                    0,
                    false,
                    false,
                ),
                None,
                "colours bad {bad}"
            );
            assert_eq!(
                BedrockFireworkExplosion::from_carrier_fields(
                    vec![1],
                    ids,
                    0,
                    false,
                    false,
                ),
                None,
                "fade bad {bad}"
            );
        }
        for bad in [16u8, 17, 255] {
            let mut bytes = vec![1u8; 64];
            bytes[63] = bad;
            assert_eq!(
                BedrockFireworkExplosion::carrier_dye_ids(&bytes),
                None,
                "byte bad {bad}"
            );
        }
    }

    #[test]
    fn dye_stack_source_flag_distinguishes_same_id_spellings() {
        // Regression for the single-match `dye_item` /
        // `dye_stack` resolver: each dye-source item shares
        // its id with the proper dye of that colour, so an
        // arm merge (or a flag derived from the id) would
        // pass every id assertion above while making the
        // proper dye alone-only / no-fade, or the source
        // mix freely. The flag must follow the spelling.
        for (proper, source, id) in [
            ("white_dye", "bone_meal", 0),
            ("blue_dye", "lapis_lazuli", 11),
            ("brown_dye", "cocoa_beans", 12),
            ("black_dye", "ink_sac", 15),
        ] {
            assert_eq!(dye_stack(proper, 0), Some((id, false)), "{proper}");
            assert_eq!(dye_stack(source, 0), Some((id, true)), "{source}");
            // A nonzero meta on either spelling refuses.
            assert_eq!(dye_stack(proper, 1), None, "{proper}");
            assert_eq!(dye_stack(source, 1), None, "{source}");
        }
        // Legacy names are proper dyes, never sources.
        for (legacy, id) in [("cactus_green", 13), ("rose_red", 14),
                             ("dandelion_yellow", 4), ("silver_dye", 8)] {
            assert_eq!(dye_stack(legacy, 0), Some((id, false)), "{legacy}");
        }
        // Generic `dye`: aux 0/3/4/15 are the source items
        // themselves (flag set, legacy id reversed), every
        // other aux 0..=19 is a proper dye, past 19 refuses.
        for aux in 0..=19u32 {
            let (id, is_source) = dye_stack("dye", aux).unwrap();
            assert_eq!(is_source, matches!(aux, 0 | 3 | 4 | 15), "aux {aux}");
            assert_eq!(Some(id), horizon_dye_id_for_item_meta("dye", aux));
        }
        assert_eq!(dye_stack("dye", 20), None);
        // Through the compositions: the proper white dye
        // mixes with another colour and trail and fades,
        // where bone meal -- same id 0 -- refuses both.
        let mixed = star_composition(&cells(&[
            "gunpowder", "white_dye", "red_dye", "diamond",
        ]))
        .unwrap();
        assert_eq!(mixed.colors, vec![15, 1]);
        assert!(mixed.trail);
        assert_eq!(
            star_composition(&cells(&[
                "gunpowder", "bone_meal", "red_dye", "diamond",
            ])),
            None
        );
        assert_eq!(
            fade_composition(&cells(&["firework_star", "white_dye"])),
            Some(vec![0])
        );
        assert_eq!(
            fade_composition(&cells(&["firework_star", "bone_meal"])),
            None
        );
    }

    #[test]
    fn direct_constructors_refuse_without_revalidation() {
        // Regression for the direct `from_star_meta` /
        // `from_horizon_dye_ids` construction (no
        // intermediate `Vec<u32>`, no `is_valid` rescan):
        // the bound checks that replaced the revalidation
        // must refuse exactly what it refused. A meta past
        // a byte -- 256 would truncate to black 0 if cast
        // before checking -- refuses, as do 16 and 255;
        // the boundary metas mint exactly their colour.
        for meta in [16, 255, 256, u32::MAX] {
            assert_eq!(
                BedrockFireworkExplosion::from_star_meta(meta),
                None,
                "meta {meta}"
            );
        }
        assert_eq!(
            BedrockFireworkExplosion::from_star_meta(0)
                .unwrap()
                .colors,
            vec![0]
        );
        assert_eq!(
            BedrockFireworkExplosion::from_star_meta(15)
                .unwrap()
                .colors,
            vec![15]
        );
        // Empty colours refuse even beside a valid fade
        // (the check now runs before the fade converts),
        // and an invalid id in either list still refuses
        // the whole carrier.
        assert_eq!(
            BedrockFireworkExplosion::from_horizon_dye_ids(
                &[],
                &[0],
                FireworkShape::SmallBall,
                false,
                false,
            ),
            None
        );
        assert_eq!(
            BedrockFireworkExplosion::from_horizon_dye_ids(
                &[0],
                &[16],
                FireworkShape::SmallBall,
                false,
                false,
            ),
            None
        );
        // The carrier cap still bounds both lists without
        // the rescan: at-cap colours+fade convert (Horizon
        // white 0 -> legacy 15) and stay valid, over-cap
        // colours refuse.
        let at_cap = vec![0; MAX_CARRIER_DYE_IDS];
        let capped =
            BedrockFireworkExplosion::from_horizon_dye_ids(
                &at_cap,
                &at_cap,
                FireworkShape::Burst,
                true,
                true,
            )
            .unwrap();
        assert_eq!(capped.colors.len(), MAX_CARRIER_DYE_IDS);
        assert_eq!(capped.fade.len(), MAX_CARRIER_DYE_IDS);
        assert!(capped.colors.iter().all(|id| *id == 15));
        assert!(capped.is_valid());
        assert_eq!(
            BedrockFireworkExplosion::from_horizon_dye_ids(
                &vec![0; MAX_CARRIER_DYE_IDS + 1],
                &[],
                FireworkShape::SmallBall,
                false,
                false,
            ),
            None
        );
    }

    #[test]
    fn shape_name_direct_match_refuses_near_misses() {
        // Regression for the direct-match `try_from_name`
        // (replacing the `ALL` scan through `name()`):
        // every exact codec name still resolves to its own
        // shape -- `small_ball`/`large_ball` share a length,
        // so a length-only dispatch would conflate them --
        // and near misses refuse instead of matching a
        // prefix, a different case, or padded whitespace,
        // while the legacy `from_name` keeps defaulting
        // those same near misses to small ball.
        for (name, shape) in [
            ("small_ball", FireworkShape::SmallBall),
            ("large_ball", FireworkShape::LargeBall),
            ("star", FireworkShape::Star),
            ("creeper", FireworkShape::Creeper),
            ("burst", FireworkShape::Burst),
        ] {
            assert_eq!(FireworkShape::try_from_name(name), Some(shape));
            assert_eq!(shape.name(), name);
        }
        for near in [
            "", "small", "small_ball ", " small_ball",
            "SMALL_BALL", "large", "stars", "star ", "creep",
            "creeper_head", "bursts", "burst\n",
        ] {
            assert_eq!(
                FireworkShape::try_from_name(near),
                None,
                "{near:?}"
            );
            assert_eq!(
                FireworkShape::from_name(near),
                FireworkShape::SmallBall,
                "{near:?}"
            );
        }
    }

    #[test]
    fn fade_stack_buffer_keeps_eight_in_order_and_refuses_ninth() {
        // Regression for the stack-buffer fade composition
        // (allocation only on success): exactly eight dyes
        // beside the star still fit, in grid order with the
        // star in the middle, while a ninth dye cell (no
        // room for the star) and a second star refuse
        // instead of overflowing the buffer or the count.
        let eight = [
            ("red_dye", 0),
            ("orange_dye", 0),
            ("yellow_dye", 0),
            ("lime_dye", 0),
            ("firework_star", 4),
            ("green_dye", 0),
            ("cyan_dye", 0),
            ("blue_dye", 0),
            ("purple_dye", 0),
        ];
        assert_eq!(
            fade_composition(&eight),
            Some(vec![14, 1, 4, 5, 13, 9, 11, 10])
        );
        let nine_dyes = [
            ("red_dye", 0),
            ("orange_dye", 0),
            ("yellow_dye", 0),
            ("lime_dye", 0),
            ("green_dye", 0),
            ("cyan_dye", 0),
            ("blue_dye", 0),
            ("purple_dye", 0),
            ("magenta_dye", 0),
        ];
        assert_eq!(fade_composition(&nine_dyes), None);
        assert_eq!(
            fade_composition(&cells(&[
                "firework_star",
                "firework_star",
                "red_dye",
            ])),
            None
        );
        assert_eq!(
            fade_composition(&cells(&["firework_star"])),
            None
        );
        assert_eq!(fade_composition(&cells(&["red_dye"])), None);
        assert_eq!(fade_composition(&[]), None);
    }

    #[test]
    fn chunked_dye_validation_covers_chunk_and_remainder() {
        // Regression for the chunked validators
        // (`dye_ids_valid` in sixteens, `dye_bytes_valid`
        // in sixty-fours, sub-chunk remainder folded): an
        // invalid id
        // must refuse at every position relative to a
        // chunk
        // boundary -- first/last lane of a chunk, first
        // remainder slot, last slot overall -- in both
        // list forms and through the carrier gate, while
        // all-15 lists of the same lengths (every low
        // nibble set, no high bit) still validate. A mask
        // or chunk-size slip would pass the short lists
        // above and only misjudge these lengths.
        for len in [1usize, 3, 4, 5, 7, 8, 9, 15, 16, 17, 32, 33] {
            let ids = vec![15u32; len];
            assert!(dye_ids_valid(&ids), "ids len {len}");
            assert_eq!(
                bedrock_dye_ids(&ids).map(|v| v.len()),
                Some(len),
                "ids len {len}"
            );
            let bytes = vec![15u8; len];
            assert!(dye_bytes_valid(&bytes), "bytes len {len}");
            assert_eq!(
                BedrockFireworkExplosion::carrier_dye_ids(&bytes)
                    .map(|v| v.len()),
                Some(len),
                "bytes len {len}"
            );
            for pos in [0, len / 2, len - 1] {
                // 16 sets only the first high bit; 255 /
                // u32::MAX set every bit -- both refuse.
                let mut bad_ids = ids.clone();
                bad_ids[pos] = 16;
                assert!(
                    !dye_ids_valid(&bad_ids),
                    "ids len {len} pos {pos}"
                );
                assert_eq!(bedrock_dye_ids(&bad_ids), None);
                assert_eq!(
                    BedrockFireworkExplosion::from_carrier_fields(
                        bad_ids.clone(),
                        Vec::new(),
                        0,
                        false,
                        false,
                    ),
                    None,
                    "colours len {len} pos {pos}"
                );
                assert_eq!(
                    BedrockFireworkExplosion::from_carrier_fields(
                        vec![1],
                        bad_ids,
                        0,
                        false,
                        false,
                    ),
                    None,
                    "fade len {len} pos {pos}"
                );
                let mut bad_bytes = bytes.clone();
                bad_bytes[pos] = 255;
                assert!(
                    !dye_bytes_valid(&bad_bytes),
                    "bytes len {len} pos {pos}"
                );
                assert_eq!(
                    BedrockFireworkExplosion::carrier_dye_ids(
                        &bad_bytes
                    ),
                    None
                );
                let carrier = BedrockFireworkExplosion {
                    colors: bad_bytes,
                    fade: Vec::new(),
                    shape: FireworkShape::SmallBall,
                    trail: false,
                    twinkle: false,
                };
                assert!(!carrier.is_valid(), "len {len} pos {pos}");
                assert_eq!(carrier.color_bytes(), None);
            }
        }
        // Chunk-internal and remainder boundaries at
        // these lengths: an invalid id inside a
        // sixteen-id chunk (7 / 8), in its last lane
        // (15), in the folded remainder past it (16 /
        // 17), in either half of a thirty-two-byte
        // sub-chunk (15 / 16 / 31), and in the folded
        // tail past it (32 / 33) must refuse, while the
        // same lengths all-15 validate -- a lane dropped
        // from the chunk OR or a short `u128` mask would
        // pass the lengths above yet wave exactly these
        // positions through.
        for pos in [7usize, 8, 15, 16, 17] {
            let mut ids = vec![15u32; 18];
            ids[pos] = 16;
            assert!(!dye_ids_valid(&ids), "ids pos {pos}");
            assert_eq!(bedrock_dye_ids(&ids), None, "ids pos {pos}");
        }
        assert!(dye_ids_valid(&[15u32; 18]));
        for pos in [15usize, 16, 31, 32, 33] {
            let mut bytes = vec![15u8; 34];
            bytes[pos] = 16;
            assert!(!dye_bytes_valid(&bytes), "bytes pos {pos}");
            assert_eq!(
                BedrockFireworkExplosion::carrier_dye_ids(&bytes),
                None,
                "bytes pos {pos}"
            );
            let carrier = BedrockFireworkExplosion {
                colors: bytes,
                fade: Vec::new(),
                shape: FireworkShape::SmallBall,
                trail: false,
                twinkle: false,
            };
            assert!(!carrier.is_valid(), "carrier pos {pos}");
        }
        assert!(dye_bytes_valid(&[15u8; 34]));
        assert!(dye_ids_valid(&[]));
        assert!(dye_bytes_valid(&[]));
        assert!(!dye_ids_valid(&[u32::MAX]));
        assert!(!dye_bytes_valid(&[16]));
    }

    #[test]
    fn byte_validation_merged_word_chunk_boundaries() {
        // Regression for the merged-word chunks in
        // `dye_bytes_valid` at sub-chunk lengths (the
        // thirty-two-byte sub-chunk, whose two `u128`
        // halves OR together before one mask test): an
        // invalid byte must refuse in the last lane of
        // either half (15 / 31), the first lane of the
        // second half (16), the 16..=31 remainder's
        // masked word (32 and 47 of a 50-byte list), and
        // its folded tail (48 / 49), while all-15 lists
        // of the same lengths validate -- a half dropped
        // from the OR, or a remainder word skipped, would
        // wave exactly those positions through the
        // carrier gate and the byte-array reader.
        for len in [32usize, 47, 48, 50, 64] {
            let bytes = vec![15u8; len];
            assert!(dye_bytes_valid(&bytes), "len {len}");
            assert_eq!(
                BedrockFireworkExplosion::carrier_dye_ids(
                    &bytes
                )
                .map(|ids| ids.len()),
                Some(len),
                "len {len}"
            );
            for pos in [0, 15, 16, 31, len - 1] {
                if pos >= len {
                    continue;
                }
                let mut bad = bytes.clone();
                bad[pos] = 16;
                assert!(
                    !dye_bytes_valid(&bad),
                    "len {len} pos {pos}"
                );
                assert_eq!(
                    BedrockFireworkExplosion::carrier_dye_ids(
                        &bad
                    ),
                    None,
                    "len {len} pos {pos}"
                );
                let carrier = BedrockFireworkExplosion {
                    colors: bad,
                    fade: Vec::new(),
                    shape: FireworkShape::SmallBall,
                    trail: false,
                    twinkle: false,
                };
                assert!(
                    !carrier.is_valid(),
                    "len {len} pos {pos}"
                );
                assert_eq!(carrier.color_bytes(), None);
            }
        }
        // The remainder word and folded tail of a
        // 50-byte list (32 sub-chunk + 16 word + 2 tail),
        // named explicitly so the split is pinned even
        // if the loop above changes lengths.
        for pos in [32usize, 47, 48, 49] {
            let mut bad = vec![15u8; 50];
            bad[pos] = 255;
            assert!(!dye_bytes_valid(&bad), "pos {pos}");
            assert_eq!(
                BedrockFireworkExplosion::carrier_dye_ids(
                    &bad
                ),
                None,
                "pos {pos}"
            );
        }
        assert!(dye_bytes_valid(&[15u8; 50]));
    }

    #[test]
    fn widened_chunk_validation_boundaries() {
        // Regression for the widened chunks
        // (`dye_ids_valid` sixteen-wide, `dye_bytes_valid`
        // sixty-four-wide with four words merged before
        // one mask test): an invalid id must refuse in
        // the last lane of a widened chunk, the first
        // lane of the next chunk, every quarter of the
        // byte chunk, and each remainder stage past a
        // full chunk (eight-id sub-chunk, thirty-two-
        // byte sub-chunk, masked word, folded tail),
        // while all-15 lists of the same lengths
        // validate -- a lane or quarter dropped from the
        // widened OR would pass the shorter lengths
        // above yet wave exactly these positions
        // through the carrier gate and the byte-array
        // reader.
        for pos in [15usize, 16, 23, 24, 31, 32, 33] {
            let mut ids = vec![15u32; 34];
            ids[pos] = 16;
            assert!(!dye_ids_valid(&ids), "ids pos {pos}");
            assert_eq!(bedrock_dye_ids(&ids), None, "ids pos {pos}");
        }
        assert!(dye_ids_valid(&[15u32; 34]));
        // 130 bytes: two sixty-four chunks, then a
        // 2-byte folded tail; 114 bytes: one chunk, a
        // thirty-two sub-chunk (64..=95), a masked word
        // (96..=111) and a 2-byte tail.
        for (len, positions) in [
            (130usize, [15usize, 16, 31, 32, 47, 48, 63, 64, 127, 128, 129].as_slice()),
            (114, [63, 64, 79, 80, 95, 96, 111, 112, 113].as_slice()),
        ] {
            assert!(dye_bytes_valid(&vec![15u8; len]), "len {len}");
            for &pos in positions {
                let mut bytes = vec![15u8; len];
                bytes[pos] = 16;
                assert!(
                    !dye_bytes_valid(&bytes),
                    "bytes len {len} pos {pos}"
                );
                assert_eq!(
                    BedrockFireworkExplosion::carrier_dye_ids(
                        &bytes
                    ),
                    None,
                    "bytes len {len} pos {pos}"
                );
                let carrier = BedrockFireworkExplosion {
                    colors: bytes,
                    fade: Vec::new(),
                    shape: FireworkShape::SmallBall,
                    trail: false,
                    twinkle: false,
                };
                assert!(
                    !carrier.is_valid(),
                    "carrier len {len} pos {pos}"
                );
                assert_eq!(carrier.color_bytes(), None);
            }
        }
    }

    #[test]
    fn compositions_refuse_excess_counts_before_trailing_cells() {
        // Regression for the early excess-count refusals
        // in `star_composition`/`rocket_composition`: a
        // second fuel/shape/shell or a fourth fuel
        // refuses the whole grid whatever follows it --
        // valid ingredients that would otherwise craft,
        // or foreign cells -- exactly as the former
        // end-of-scan checks did, and the exact maxima
        // (one fuel + one shape; one shell + three fuel)
        // still craft. A second trail/twinkle refuses
        // the same way, at its own cell, instead of
        // falling through to the dye/shape matches.
        for grid in [
            vec!["gunpowder", "gunpowder", "red_dye", "diamond"],
            vec!["gunpowder", "gunpowder", "stone"],
            vec!["gunpowder", "red_dye", "feather",
                 "gold_nugget", "diamond"],
            vec!["feather", "gold_nugget", "stone"],
            vec!["gunpowder", "red_dye", "diamond",
                 "diamond", "stone"],
            vec!["gunpowder", "red_dye", "glowstone_dust",
                 "glowstone_dust", "diamond"],
        ] {
            assert_eq!(star_composition(&cells(&grid)), None, "{grid:?}");
        }
        // Non-vanilla aux on an aux-0 star ingredient
        // (fuel/trail/twinkle) and a fade star meta past
        // the catalog colours likewise refuse at their
        // own cell, whatever valid or foreign cells
        // follow, instead of falling through to the
        // dye/shape matches first.
        for grid in [
            vec![("gunpowder", 1), ("red_dye", 0),
                 ("stone", 0)],
            vec![("gunpowder", 0), ("red_dye", 0),
                 ("diamond", 7), ("stone", 0)],
            vec![("gunpowder", 0), ("red_dye", 0),
                 ("glowstone_dust", 2), ("diamond", 0)],
        ] {
            assert_eq!(star_composition(&grid), None, "{grid:?}");
        }
        assert_eq!(
            fade_composition(&[
                ("firework_star", 16), ("red_dye", 0),
                ("stone", 0),
            ]),
            None
        );
        // The exact maxima beside the new refusals
        // still craft: one trail + one twinkle, and a
        // fade star at the last catalog colour.
        let star = star_composition(&cells(&[
            "gunpowder", "red_dye", "diamond",
            "glowstone_dust",
        ]))
        .unwrap();
        assert!(star.trail && star.twinkle);
        assert_eq!(
            fade_composition(&[
                ("firework_star", 15), ("red_dye", 0),
            ]),
            Some(vec![14])
        );
        let star = star_composition(&cells(&[
            "gunpowder", "red_dye", "feather",
        ]))
        .unwrap();
        assert_eq!(star.colors, vec![1]);
        assert_eq!(star.shape, FireworkShape::Burst);
        for grid in [
            vec!["paper", "paper", "gunpowder", "firework_star"],
            vec!["paper", "paper", "stone"],
            vec!["paper", "gunpowder", "gunpowder", "gunpowder",
                 "gunpowder", "firework_star"],
            vec!["gunpowder", "gunpowder", "gunpowder",
                 "gunpowder", "stone"],
        ] {
            assert_eq!(
                rocket_composition(&cells(&grid)), None, "{grid:?}");
        }
        assert_eq!(
            rocket_composition(&cells(&[
                "paper", "gunpowder", "gunpowder",
                "gunpowder", "firework_star",
            ])),
            Some((3, 1))
        );
    }

    #[test]
    fn small_dye_conversions_match_large_path_at_boundary() {
        // Regression for the stack-buffer conversions
        // (`small_dye_bytes` in `bedrock_dye_ids` /
        // `from_carrier_fields`, the widening loop in
        // `carrier_dye_ids`): lists at and below
        // `SMALL_DYE_IDS` convert in one pass, longer
        // lists keep the chunked path, and the two must
        // agree exactly -- order, values, exact capacity,
        // and refusal of an invalid id in the last slot
        // on either side of the boundary (a buffer-prefix
        // slip would truncate an 8-dye star to fewer
        // colours or pad it with the buffer's zeroes,
        // which are a real colour: legacy black).
        // Distinct ids, so any truncation, padding, or
        // reorder shows.
        let ids = [15u32, 0, 14, 1, 13, 2, 12, 3, 11];
        for len in 0..=SMALL_DYE_IDS + 1 {
            let prefix = &ids[..len];
            let legacy = bedrock_dye_ids(prefix).unwrap();
            assert_eq!(
                legacy,
                prefix
                    .iter()
                    .map(|id| (15 - id) as u8)
                    .collect::<Vec<_>>(),
                "bedrock len {len}"
            );
            assert_eq!(legacy.capacity(), len, "len {len}");
            let bytes: Vec<u8> =
                prefix.iter().map(|id| *id as u8).collect();
            let read_back =
                BedrockFireworkExplosion::carrier_dye_ids(&bytes)
                    .unwrap();
            assert_eq!(read_back, prefix, "carrier len {len}");
            assert_eq!(read_back.capacity(), len, "len {len}");
            if len >= 1 {
                // Colours and fade both at this length, so
                // the 8/9 boundary is crossed for the pair
                // together, not one list at a time.
                let carrier =
                    BedrockFireworkExplosion::from_carrier_fields(
                        prefix.to_vec(),
                        prefix.to_vec(),
                        0,
                        false,
                        false,
                    )
                    .unwrap();
                assert_eq!(carrier.colors, bytes, "len {len}");
                assert_eq!(carrier.fade, bytes, "len {len}");
                assert_eq!(
                    carrier.colors.capacity(),
                    len,
                    "len {len}"
                );
            }
        }
        // An invalid id in the last slot refuses whole on
        // both paths -- 16 (first past the dyes), 256
        // (would truncate to black 0 if cast before the
        // bound check), and a bad fade beside valid
        // colours at the stack boundary.
        for len in [SMALL_DYE_IDS, SMALL_DYE_IDS + 1] {
            for bad in [16u32, 256, u32::MAX] {
                let mut list = ids[..len].to_vec();
                list[len - 1] = bad;
                assert_eq!(
                    bedrock_dye_ids(&list),
                    None,
                    "bedrock len {len} bad {bad}"
                );
                assert_eq!(
                    BedrockFireworkExplosion::from_carrier_fields(
                        list.clone(),
                        Vec::new(),
                        0,
                        false,
                        false,
                    ),
                    None,
                    "colours len {len} bad {bad}"
                );
                assert_eq!(
                    BedrockFireworkExplosion::from_carrier_fields(
                        ids[..len].to_vec(),
                        list,
                        0,
                        false,
                        false,
                    ),
                    None,
                    "fade len {len} bad {bad}"
                );
            }
            let mut bytes: Vec<u8> = ids[..len]
                .iter()
                .map(|id| *id as u8)
                .collect();
            bytes[len - 1] = 16;
            assert_eq!(
                BedrockFireworkExplosion::carrier_dye_ids(&bytes),
                None,
                "carrier len {len}"
            );
        }
        // The stack helper itself refuses a longer slice
        // instead of converting only its first 8 ids.
        assert_eq!(small_dye_bytes::<true>(&ids), None);
        assert_eq!(small_dye_bytes::<false>(&ids), None);
    }

    #[test]
    fn large_dye_conversions_collect_exact_capacity() {
        // Regression for the plain-`collect` conversion
        // on the large-list paths (`bedrock_dye_ids`,
        // `carrier_dye_ids`, and `from_carrier_fields`'
        // stored form, replacing `with_capacity` +
        // `extend`): the slice iterator's exact size
        // hint must still size every destination `Vec`
        // exactly once -- no growth slack a later clone
        // or NBT write would carry -- with order and
        // values intact at lengths past the stack
        // buffer up to the carrier cap, including a
        // mixed large-colours / small-fade carrier
        // (which takes the large path for both lists).
        // A collect that lost the exact hint would
        // still return equal values, so capacity is
        // asserted beside them; the cycling ids make
        // any truncation or reorder show.
        for len in [64usize, 512, MAX_CARRIER_DYE_IDS] {
            let ids: Vec<u32> =
                (0..len).map(|i| (i % 16) as u32).collect();
            let legacy = bedrock_dye_ids(&ids).unwrap();
            assert_eq!(
                legacy,
                ids.iter()
                    .map(|id| (15 - id) as u8)
                    .collect::<Vec<_>>(),
                "bedrock len {len}"
            );
            assert_eq!(legacy.capacity(), len, "len {len}");
            let bytes: Vec<u8> =
                ids.iter().map(|id| *id as u8).collect();
            let read_back =
                BedrockFireworkExplosion::carrier_dye_ids(
                    &bytes,
                )
                .unwrap();
            assert_eq!(read_back, ids, "carrier len {len}");
            assert_eq!(
                read_back.capacity(),
                len,
                "carrier len {len}"
            );
            // Fade in reverse cycle, so colours and fade
            // cannot be swapped unnoticed.
            let fade: Vec<u32> = (0..len)
                .map(|i| (15 - i % 16) as u32)
                .collect();
            let carrier =
                BedrockFireworkExplosion::from_carrier_fields(
                    ids.clone(),
                    fade.clone(),
                    0,
                    false,
                    false,
                )
                .unwrap();
            assert_eq!(carrier.colors, bytes, "len {len}");
            assert_eq!(
                carrier.fade,
                fade.iter()
                    .map(|id| *id as u8)
                    .collect::<Vec<_>>(),
                "fade len {len}"
            );
            assert_eq!(
                carrier.colors.capacity(),
                len,
                "colours len {len}"
            );
            assert_eq!(
                carrier.fade.capacity(),
                len,
                "fade len {len}"
            );
        }
        let carrier =
            BedrockFireworkExplosion::from_carrier_fields(
                (0..512).map(|i| (i % 16) as u32).collect(),
                vec![3, 2, 1],
                0,
                false,
                false,
            )
            .unwrap();
        assert_eq!(carrier.colors.capacity(), 512);
        assert_eq!(carrier.fade, vec![3, 2, 1]);
        assert_eq!(carrier.fade.capacity(), 3);
        // Pre-validation still gates the collect: an
        // invalid id in the last slot of a cap-length
        // list refuses whole on every large path, never
        // a converted prefix.
        let mut bad =
            vec![15u32; MAX_CARRIER_DYE_IDS];
        bad[MAX_CARRIER_DYE_IDS - 1] = 16;
        assert_eq!(bedrock_dye_ids(&bad), None);
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields(
                vec![1],
                bad,
                0,
                false,
                false,
            ),
            None
        );
        let mut bad_bytes =
            vec![15u8; MAX_CARRIER_DYE_IDS];
        bad_bytes[MAX_CARRIER_DYE_IDS - 1] = 16;
        assert_eq!(
            BedrockFireworkExplosion::carrier_dye_ids(
                &bad_bytes
            ),
            None
        );
    }

    #[test]
    fn carrier_fields_mixed_small_large_lists_convert_per_list() {
        // Regression for the per-list stack-buffer
        // dispatch in `from_carrier_fields`: a list at
        // or below `SMALL_DYE_IDS` converts through the
        // buffer whichever side of a mixed pair it is
        // on, instead of the former both-small gate
        // sending both lists down the large path (where
        // an invalid small fade beside cap-length
        // colours was refused only after scanning them
        // all). The two paths must agree exactly --
        // values, order, exact capacity -- in both
        // directions and across the 8/9 boundary on
        // either side, and an invalid id on either side
        // still refuses the whole carrier, never a
        // converted prefix of the other list. Distinct
        // small ids and opposite large cycles, so any
        // truncation, buffer-zero padding (legacy
        // black, a real colour), or colours/fade swap
        // shows.
        let small = [15u32, 0, 14, 1, 13, 2, 12, 3];
        let small_bytes: Vec<u8> =
            small.iter().map(|id| *id as u8).collect();
        let large: Vec<u32> = (0..MAX_CARRIER_DYE_IDS)
            .map(|i| (i % 16) as u32)
            .collect();
        let large_bytes: Vec<u8> =
            large.iter().map(|id| *id as u8).collect();
        let large_fade: Vec<u32> = (0..MAX_CARRIER_DYE_IDS)
            .map(|i| (15 - i % 16) as u32)
            .collect();
        let large_fade_bytes: Vec<u8> =
            large_fade.iter().map(|id| *id as u8).collect();
        // Large colours + small fade.
        let carrier =
            BedrockFireworkExplosion::from_carrier_fields(
                large.clone(),
                small.to_vec(),
                4,
                true,
                true,
            )
            .unwrap();
        assert_eq!(carrier.colors, large_bytes);
        assert_eq!(
            carrier.colors.capacity(),
            MAX_CARRIER_DYE_IDS
        );
        assert_eq!(carrier.fade, small_bytes);
        assert_eq!(carrier.fade.capacity(), SMALL_DYE_IDS);
        assert_eq!(carrier.shape, FireworkShape::Burst);
        assert!(carrier.trail && carrier.twinkle);
        // Small colours + large fade.
        let carrier =
            BedrockFireworkExplosion::from_carrier_fields(
                small.to_vec(),
                large_fade.clone(),
                0,
                false,
                false,
            )
            .unwrap();
        assert_eq!(carrier.colors, small_bytes);
        assert_eq!(carrier.colors.capacity(), SMALL_DYE_IDS);
        assert_eq!(carrier.fade, large_fade_bytes);
        assert_eq!(
            carrier.fade.capacity(),
            MAX_CARRIER_DYE_IDS
        );
        // The 8/9 boundary on either side of a mixed
        // pair: nine ids take the large path for that
        // list alone and still convert exactly.
        let nine = [15u32, 0, 14, 1, 13, 2, 12, 3, 11];
        let nine_bytes: Vec<u8> =
            nine.iter().map(|id| *id as u8).collect();
        let carrier =
            BedrockFireworkExplosion::from_carrier_fields(
                nine.to_vec(),
                small.to_vec(),
                0,
                false,
                false,
            )
            .unwrap();
        assert_eq!(carrier.colors, nine_bytes);
        assert_eq!(carrier.colors.capacity(), 9);
        assert_eq!(carrier.fade, small_bytes);
        let carrier =
            BedrockFireworkExplosion::from_carrier_fields(
                small.to_vec(),
                nine.to_vec(),
                0,
                false,
                false,
            )
            .unwrap();
        assert_eq!(carrier.colors, small_bytes);
        assert_eq!(carrier.fade, nine_bytes);
        assert_eq!(carrier.fade.capacity(), 9);
        // An invalid id in the last slot of the small
        // side refuses whole beside a cap-length list
        // -- 16 (first past the dyes), 256 (would
        // truncate to black 0 if cast before the bound
        // check), and u32::MAX -- in both directions.
        for bad in [16u32, 256, u32::MAX] {
            let mut bad_small = small;
            bad_small[SMALL_DYE_IDS - 1] = bad;
            assert_eq!(
                BedrockFireworkExplosion::from_carrier_fields(
                    large.clone(),
                    bad_small.to_vec(),
                    0,
                    false,
                    false,
                ),
                None,
                "small fade bad {bad}"
            );
            assert_eq!(
                BedrockFireworkExplosion::from_carrier_fields(
                    bad_small.to_vec(),
                    large_fade.clone(),
                    0,
                    false,
                    false,
                ),
                None,
                "small colours bad {bad}"
            );
        }
        // And an invalid last slot of the large side
        // still refuses beside a valid small side, in
        // both directions.
        let mut bad_large = large.clone();
        bad_large[MAX_CARRIER_DYE_IDS - 1] = 16;
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields(
                bad_large.clone(),
                small.to_vec(),
                0,
                false,
                false,
            ),
            None
        );
        assert_eq!(
            BedrockFireworkExplosion::from_carrier_fields(
                small.to_vec(),
                bad_large,
                0,
                false,
                false,
            ),
            None
        );
    }
}
