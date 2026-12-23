//! Argument types (Brigadier's and Minecraft's `ArgumentType`s): parsing with
//! the vanilla error messages and completion suggestions.
//!
//! Bedrock status (completely fully live in code; not phone- or
//! vanilla-proven): production callers in
//! the Bedrock server (`src/commands.rs`) drive this module three
//! ways. (1) The `tree_*`/`vanilla` `command_id` dispatch gates
//! parse most `ArgType` variants live (entity/block/item/coords/
//! resource/component/NBT/time/UUID/hex-colour/particle/score-holder
//! and friends), so `Resource`, `ScoreHolderArg`, `is_id_char`,
//! `read_id`, `parse_identifier` and the range readers execute on
//! real command lines; registry-backed types check against the
//! `Registries` the gates build, never fabricated data. (2) The
//! Bedrock whole-token adapters below (`bedrock_bool`/
//! `bedrock_anchor`/`bedrock_swizzle`/`bedrock_operation`/
//! `bedrock_angle`/`bedrock_slot`/`bedrock_slots`/
//! `bedrock_gamemode`/`bedrock_id`/`bedrock_int`/`bedrock_float`/
//! `bedrock_double`/`bedrock_coord`/`bedrock_int_range`/
//! `bedrock_enum`/`bedrock_criteria`/`bedrock_scoreboard_slot`/
//! `bedrock_u32` (item data in `/give`+`/replaceitem`, whose local
//! `parse::<u32>` copies are deleted; `/give` no longer silently
//! maps a malformed data token to 0),
//! `bedrock_coord_f64_checked` (plugin typed
//! `position`/`blockpos` params in `src/plugins.rs`, whose
//! local `~`-coord, float, enum, `int` (`parse::<i64>`) and
//! `bool` alias token parses are deleted in favour of
//! `bedrock_coord_f64_checked`/`bedrock_double`/
//! `bedrock_enum`/`bedrock_long`/`bedrock_bool_aliases`),
//! `bedrock_team_color`/`bedrock_u8` (bossbar snapshot
//! colour/style bytes)/`bedrock_u16` (`/transfer` port)/
//! `bedrock_usize` (`/help` + console help page, whose local
//! `parse::<u8/u16/usize>` copies are deleted)) drive their
//! `ArgType` parsers (and
//! `slot_ranges`/`integer`/`read_identifier`) from production
//! command paths, and the local copies that duplicated them in
//! `src/commands.rs` are deleted (`parse_coord`, `parse_gamemode`,
//! `horizon_id`, `horizon_int_bounds`/`horizon_double_bounds`/
//! `horizon_float_bounds`, the `parse::<f32/f64>` and
//! `parse_java_integer` token parses, the bossbar colour/style
//! lower-case-and-find, the scoreboard criteria/slot and team
//! colour token matches). (3) `bedrock_suggest_resources` drives
//! `suggest_resources`/`resource_matches`/`matches_sub_str` in the
//! unknown-command did-you-mean reply, and console tab-completion
//! (`complete_candidates` in `src/lib.rs`) drives
//! `bedrock_suggest_enum` (upstream `ArgType::Enum` + its
//! `suggest`, over the static `COMMAND_ENUMS` tables) and
//! `bedrock_suggest_words` (`SuggestionsBuilder::suggest_matching`
//! over command names/`help`/`plugins`/plugin ids); the local
//! pool-and-`starts_with` completion filters there are deleted.
//! `java_parse_int`/
//! `java_parse_double`, `normalize`/`normalized`, `Sort::named` and
//! the `Selector`/`Coord`/`Coordinates`/`Sort`/`AdvCondition`/
//! `BlockInput`/`ItemInput`/`IntRange`/`DoubleRange` records are
//! likewise live. The vendored custom-argument surface
//! (`CustomArgument`/`CustomArgumentKind`/`CustomSuggestion` and
//! the `ArgType::Custom` variant; plugin typed params in
//! `src/plugins.rs` are not wired to them) and the
//! `ArgType::Res`/`ServerLootTable` variants (only the
//! `#[cfg(test)]` network argument-type mapping names them) have
//! zero Bedrock production caller, so they are compile-enforced
//! out of the production build: the types are `pub(crate)` in
//! production and public only under `test`/`test-support`, the
//! three variants and their parse/suggest arms exist only under
//! `test`/`test-support`, and the crate-root re-exports are gated
//! the same way. Wiring plugin custom arguments must re-promote
//! them deliberately. `ArgType::Enum`'s parser is likewise
//! vendored (its `suggest` is live via console completion above;
//! the runtime list parse form is `bedrock_enum`), as is
//! `select_resources` (only the ungated `/test` tree's
//! `ResourceSelector` reaches it).
//! AvailableCommands stays in the local Bedrock table (a parked
//! structural limit outside this module); plugin custom-argument
//! and suggestion wiring stays parked behind the gates above, so
//! neither is production surface here. Phone proof is still owed.
//! Surfaces with
//! no caller outside this crate are compile-enforced `pub(crate)`
//! (`select_resources`/`slot_ranges`/`integer`/`bedrock_coord_f64`/
//! the `GameMode` re-export (no `args::GameMode` caller outside
//! this crate; `bedrock_gamemode`/`Arg::GameMode` carry the type)/
//! `is_id_char`/`read_id`/`read_identifier`/`parse_identifier`/
//! `normalized`/`matches_sub_str`/`resource_matches`/
//! `suggest_resources`/`java_parse_int`/`RegistryIds`/
//! `Resource::registry`/`Sort::named`/`ArgType::parse`/`suggest`/
//! `read_int_bounds` (external mentions are comments only;
//! `selector.rs` is its caller)/`CustomArgument::new` and
//! `CustomSuggestion`'s fields (only this crate's tests construct
//! them)/`Coord`'s fields and `Coord::get` (no external reader;
//! values flow out through `Coordinates::position`/`rotation`));
//! zero-caller `CustomArgument::id`/`kind` and
//! `Coordinates::block` is deleted (`rotation` is live via gameplay `/rotate`).
//! `read_double_bounds`/`read_float_bounds` are live inside this
//! crate (`selector.rs` distance/rotation bounds, incl. the
//! Bedrock `from_bedrock` fold) and `Selector::is_self` in the
//! `ArgType::Entity` arm above; `Selector::single`/
//! `world_limited`, the `Selector` identity fields
//! (`player_name`/`uuid`/`kind`/`token`/`include_entities`) and
//! the `Arg::Custom` variant (constructed only by the gated
//! custom-argument parse arm) have no Bedrock production caller.
//! All of them stay `pub` only because `src/commands.rs` tests
//! call/read them (or, for `Arg::Custom`, exhaustive matches in
//! other crates would need the same gate); they cannot demote
//! from this file alone without breaking those, so the `pub`
//! is test-only surface, not live wiring.
//! The former crate-root re-exports with no Bedrock production
//! caller (`CustomArgument`/`CustomArgumentKind`/
//! `CustomSuggestion` gated as above;
//! `CustomCompletionAction`/`modify_custom_completions` removed
//! from both re-export lists) no longer force any `pub` here.
//! `ScoreHolderArg`/`Resource`/`Coord` stay `pub` as live `Arg`/
//! `ArgType`/`Coordinates` payloads.
use super::{CmdResult, CommandError, Context, Reader, SuggestionsBuilder};
use horizon_client_core::text::Text;
use horizon_core::nbt::Tag;
use std::{fmt, sync::Arc};

pub use horizon_client_core::registries::Registries;
pub(crate) use horizon_client_core::registries::RegistryIds;
pub(crate) use horizon_core::game_mode::GameMode;

/// How much of the command line a registered custom argument takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(any(test, feature = "test-support"))]
pub enum CustomArgumentKind {
    /// One word, as Brigadier's `word` string: ASCII letters and digits, and `_ - . +`. It ends
    /// at the first other character, a space included.
    Word,
    /// The rest of the line, spaces included.
    Greedy,
    /// One token: every character up to the next space or the end of the line, at least one.
    Token,
    /// One word or one quoted phrase (`"..."` / `'...'`), as Brigadier's `string()`
    /// (`QUOTABLE_PHRASE`).
    Quotable,
    /// One vanilla identifier (`minecraft:resource_location`): lowercase ASCII letters and digits,
    /// and `_ - . : /`, stopping at the first other character. The parser receives the original
    /// spelling as written.
    Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(not(any(test, feature = "test-support")))]
#[allow(dead_code)] // vendored only; re-promote with plugin custom-argument wiring
pub(crate) enum CustomArgumentKind {
    /// One word, as Brigadier's `word` string: ASCII letters and digits, and `_ - . +`. It ends
    /// at the first other character, a space included.
    Word,
    /// The rest of the line, spaces included.
    Greedy,
    /// One token: every character up to the next space or the end of the line, at least one.
    Token,
    /// One word or one quoted phrase (`"..."` / `'...'`), as Brigadier's `string()`
    /// (`QUOTABLE_PHRASE`).
    Quotable,
    /// One vanilla identifier (`minecraft:resource_location`): lowercase ASCII letters and digits,
    /// and `_ - . : /`, stopping at the first other character. The parser receives the original
    /// spelling as written.
    Id,
}

/// One completion a registered custom argument offers.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(any(test, feature = "test-support"))]
pub struct CustomSuggestion {
    /// The text that replaces the typed prefix, or the part of it `replace_start` sends the
    /// replacement from.
    pub(crate) text: String,
    /// An optional explanation shown beside the completion.
    pub(crate) tooltip: Option<String>,
    /// The byte offset into the prefix where the replacement starts; `None` replaces the whole
    /// prefix. A mod uses it to complete one token inside a greedy text argument.
    pub(crate) replace_start: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(not(any(test, feature = "test-support")))]
#[allow(dead_code)] // vendored only; re-promote with plugin custom-argument wiring
pub(crate) struct CustomSuggestion {
    /// The text that replaces the typed prefix, or the part of it `replace_start` sends the
    /// replacement from.
    pub(crate) text: String,
    /// An optional explanation shown beside the completion.
    pub(crate) tooltip: Option<String>,
    /// The byte offset into the prefix where the replacement starts; `None` replaces the whole
    /// prefix. A mod uses it to complete one token inside a greedy text argument.
    pub(crate) replace_start: Option<usize>,
}

/// A mod's registered argument type, as the dispatcher parses and completes it.
///
/// The mod API object lives above this crate; the game adapts it into these closures so command
/// parsing stays independent of the mod API.
#[derive(Clone)]
#[cfg(any(test, feature = "test-support"))]
pub struct CustomArgument {
    id: Arc<str>,
    kind: CustomArgumentKind,
    parse: Arc<dyn Fn(&str) -> Result<String, Text> + Send + Sync>,
    suggest: Arc<dyn Fn(&Registries, &str) -> Vec<CustomSuggestion> + Send + Sync>,
}

#[derive(Clone)]
#[cfg(not(any(test, feature = "test-support")))]
#[allow(dead_code)] // vendored only; re-promote with plugin custom-argument wiring
pub(crate) struct CustomArgument {
    id: Arc<str>,
    kind: CustomArgumentKind,
    parse: Arc<dyn Fn(&str) -> Result<String, Text> + Send + Sync>,
    suggest: Arc<dyn Fn(&Registries, &str) -> Vec<CustomSuggestion> + Send + Sync>,
}

impl fmt::Debug for CustomArgument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CustomArgument")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .finish()
    }
}

impl CustomArgument {
    /// A custom argument type `id` (such as `mymod:machine`) that reads a `CustomArgumentKind`,
    /// validates it with `parse` and completes it with `suggest`, which also sees the registries
    /// the request is for (the sender and their permission).
    pub(crate) fn new(
        id: impl Into<Arc<str>>,
        kind: CustomArgumentKind,
        parse: impl Fn(&str) -> Result<String, Text> + Send + Sync + 'static,
        suggest: impl Fn(&Registries, &str) -> Vec<CustomSuggestion> + Send + Sync + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            parse: Arc::new(parse),
            suggest: Arc::new(suggest),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    EntityType,
    Effect,
    Enchantment,
    Structure,
    Biome,
    Clock,
    Timeline,
}
impl Resource {
    pub(crate) fn registry(self) -> &'static str {
        match self {
            Resource::EntityType => "minecraft:entity_type",
            Resource::Effect => "minecraft:mob_effect",
            Resource::Enchantment => "minecraft:enchantment",
            Resource::Structure => "minecraft:worldgen/structure",
            Resource::Biome => "minecraft:worldgen/biome",
            Resource::Clock => "minecraft:world_clock",
            Resource::Timeline => "minecraft:timeline",
        }
    }
}

#[derive(Clone, Debug)]
pub enum ArgType {
    Bool,
    Integer {
        min: i32,
        max: i32,
    },
    Float {
        min: f32,
        max: f32,
    },
    Double {
        min: f64,
        max: f64,
    },
    Word,
    Str,
    Greedy,
    Entity {
        single: bool,
        players: bool,
    },
    BlockPos,
    Vec3 {
        center: bool,
    },
    Rotation,
    Angle,
    Item,
    ItemPredicate,
    BlockState,
    BlockPredicate,
    Resource(Resource),
    /// A plain identifier; suggestions come from the named list.
    Id(&'static str),
    /// Vanilla's free identifier (`minecraft:resource_location`): a `namespace:path` of
    /// identifier characters, canonical with the `minecraft` namespace when it is left out, with
    /// no registry to check and no list of its own to suggest: the node asks the server, which
    /// answers from the mods' own suggestions.
    Identifier,
    /// ResourceArgument over a registry (the element must exist).
    /// Vendored only: no Bedrock production caller (see module doc).
    #[cfg(any(test, feature = "test-support"))]
    Res(&'static str),
    /// ResourceKeyArgument (checked when the command runs).
    ResKey(&'static str),
    /// ResourceOrTagArgument (elements and tags must exist).
    ResOrTag(&'static str),
    /// ResourceOrTagKeyArgument.
    ResOrTagKey(&'static str),
    /// StringRepresentableArgument-like: one of the names, with the error key.
    StrEnum(&'static [&'static str], &'static str),
    /// HexColorArgument.
    HexColor,
    /// UuidArgument.
    Uuid,
    /// GameProfileArgument.
    GameProfile,
    Time {
        min: i32,
    },
    GameMode,
    Message,
    Dimension,
    Anchor,
    /// SwizzleArgument: a set of `x`, `y` and `z` (kept as text).
    Swizzle,
    /// ComponentArgument: an SNBT/JSON text component (kept as JSON text).
    Component,
    /// StyleArgument: an SNBT style map.
    Style,
    /// CompoundTagArgument (kept as SNBT text).
    Nbt,
    /// ScoreHolderArgument.
    ScoreHolder {
        multiple: bool,
    },
    /// ObjectiveArgument (checked when the command runs).
    Objective,
    /// TeamArgument (checked when the command runs).
    Team,
    /// ObjectiveCriteriaArgument.
    Criteria,
    /// ScoreboardSlotArgument.
    ScoreboardSlot,
    /// OperationArgument.
    Operation,
    /// TeamColorArgument.
    TeamColor,
    /// RangeArgument.Ints (`1`, `1..`, `..5`, `1..5`).
    IntRange,
    FloatRange,
    /// NbtPathArgument (kept as text).
    NbtPath,
    /// NbtTagArgument: any SNBT value (kept as text).
    NbtTag,
    /// Vec2Argument: `x z` with `~` relative parts.
    Vec2,
    /// ColumnPosArgument: block `x z`.
    ColumnPos,
    /// ParticleArgument: a particle id and its options (kept as text).
    Particle,
    /// One of a fixed set of words.
    Enum(&'static [&'static str]),
    /// A (possibly quoted) name suggested from a registry list.
    Name(&'static str),
    /// FunctionArgument: `ns:path`, or `#ns:path` for a function tag.
    Function,
    /// SlotsArgument: a slot name or a wildcard group (`container.*`).
    Slots,
    /// SlotArgument: one slot (`container.5`, `weapon.mainhand`).
    Slot,
    /// SlotSourceArgument: a slot range name, or a slot source id or inline value.
    SlotSource,
    /// ResourceOrIdArgument over a registry: an id or an inline SNBT value.
    ResourceOrId(&'static str),
    /// A received loot table argument: the server owns the registry and codec lookup.
    /// Vendored only: no Bedrock production caller (see module doc).
    #[cfg(any(test, feature = "test-support"))]
    ServerLootTable,
    /// ResourceSelectorArgument: a `*`/`?` pattern over a registry's ids.
    ResourceSelector(&'static str),
    /// A registered argument type: the mod's parser and suggestions.
    /// Vendored only: no Bedrock production caller (see module doc).
    #[cfg(any(test, feature = "test-support"))]
    Custom(CustomArgument),
}

/// Apache Commons IO's case-sensitive wildcard match of `*` and `?` patterns.
pub(crate) fn wildcard_match(text: &str, pattern: &str) -> bool {
    // Registry ids and selector patterns are ASCII in practice, and
    // this runs once per id in a selector scan: match those bytewise
    // instead of UTF-8-decoding (and bounds-checking a slice for)
    // every character on every step, backtracking included. The
    // algorithm and its `*`-over-literal-`*` rule are identical;
    // a non-ASCII side keeps the scalar form below, so `?` still
    // consumes one Unicode scalar there, never one byte.
    if text.is_ascii() && pattern.is_ascii() {
        let (text, pattern) = (text.as_bytes(), pattern.as_bytes());
        let (mut ti, mut pi) = (0, 0);
        let mut star: Option<(usize, usize)> = None;
        while ti < text.len() {
            if pi < pattern.len() {
                let pc = pattern[pi];
                if pc == b'*' {
                    star = Some((pi, ti));
                    pi += 1;
                    continue;
                }
                if pc == b'?' || pc == text[ti] {
                    ti += 1;
                    pi += 1;
                    continue;
                }
            }
            if let Some((s, mark)) = &mut star {
                pi = *s + 1;
                *mark += 1;
                ti = *mark;
                continue;
            }
            return false;
        }
        while pi < pattern.len() && pattern[pi] == b'*' {
            pi += 1;
        }
        return pi == pattern.len();
    }
    // Keep the backtracking cursors as UTF-8 byte offsets.  The old port
    // materialised both strings as `Vec<char>` for indexing, which made every
    // resource id allocate during a selector scan.  `chars().next()` keeps
    // the same Unicode scalar semantics for `?` while avoiding those copies.
    let (mut ti, mut pi) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < text.len() {
        let tc = text[ti..]
            .chars()
            .next()
            .expect("cursor always stays on a char boundary");
        if pi < pattern.len() {
            let pc = pattern[pi..]
                .chars()
                .next()
                .expect("cursor always stays on a char boundary");
            // `*` is a wildcard even when the text character under
            // it is a literal `*`: checking equality first consumed
            // the star as a literal, so `*` did not match `**` (and
            // `a*` did not match `a*b`) as Commons IO's match does.
            if pc == '*' {
                star = Some((pi, ti));
                pi += 1;
                continue;
            }
            if pc == '?' || pc == tc {
                ti += tc.len_utf8();
                pi += pc.len_utf8();
                continue;
            }
        }
        if let Some((s, mark)) = &mut star {
            pi = *s + 1;
            let c = text[*mark..]
                .chars()
                .next()
                .expect("backtracking cursor stays before text end");
            *mark += c.len_utf8();
            ti = *mark;
            continue;
        }
        return false;
    }
    while pi < pattern.len() && pattern.as_bytes()[pi] == b'*' {
        pi += 1;
    }
    pi == pattern.len()
}
/// ResourceSelectorArgument: the registry ids a pattern selects.
pub(crate) fn select_resources<'a>(ids: &'a [String], pattern: &str) -> Vec<&'a String> {
    // An already-namespaced pattern is borrowed, not cloned for
    // the scan; only a bare path allocates its `minecraft:` form.
    let pattern: std::borrow::Cow<'_, str> = if pattern.contains(':') {
        pattern.into()
    } else {
        format!("minecraft:{pattern}").into()
    };
    ids.iter()
        .filter(|id| wildcard_match(id, &pattern))
        .collect()
}

/// SlotRanges.SLOTS: every slot range name and its size, in vanilla order.
///
/// The table is immutable, so it is built once and shared: rebuilding it
/// formatted ~165 fresh `String`s on every `Slot`/`Slots`/`SlotSource`
/// parse and suggestion (and every `bedrock_slot` resolution through
/// them). Internal callers borrow this slice; only the owned
/// [`slot_ranges`]/[`slot_names`] forms clone, for callers outside this
/// module that need a `Vec`.
fn slot_ranges_ref() -> &'static [(String, usize)] {
    static SLOT_RANGES: std::sync::OnceLock<Vec<(String, usize)>> = std::sync::OnceLock::new();
    SLOT_RANGES.get_or_init(build_slot_ranges)
}

fn build_slot_ranges() -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = Vec::with_capacity(165);
    let range = |v: &mut Vec<(String, usize)>, prefix: &str, n: usize| {
        for i in 0..n {
            v.push((format!("{prefix}{i}"), 1));
        }
        v.push((format!("{prefix}*"), n));
    };
    v.push(("contents".into(), 1));
    range(&mut v, "container.", 54);
    range(&mut v, "hotbar.", 9);
    range(&mut v, "inventory.", 27);
    range(&mut v, "enderchest.", 27);
    range(&mut v, "mob.inventory.", 8);
    range(&mut v, "horse.", 15);
    for (name, n) in [
        ("weapon", 1),
        ("weapon.mainhand", 1),
        ("weapon.offhand", 1),
        ("weapon.*", 2),
        ("armor.head", 1),
        ("armor.chest", 1),
        ("armor.legs", 1),
        ("armor.feet", 1),
        ("armor.body", 1),
        ("armor.*", 5),
        ("saddle", 1),
        ("horse.chest", 1),
        ("player.cursor", 1),
    ] {
        v.push((name.to_owned(), n));
    }
    range(&mut v, "player.crafting.", 4);
    v
}
/// Owned copy of [`slot_ranges_ref`] for callers outside this module.
pub(crate) fn slot_ranges() -> Vec<(String, usize)> {
    slot_ranges_ref().to_vec()
}
/// Single-slot names (SlotRanges.singleSlotNames).
pub(crate) fn slot_names() -> Vec<String> {
    slot_ranges_ref()
        .iter()
        .filter(|(_, n)| *n == 1)
        .map(|(s, _)| s.clone())
        .collect()
}
/// Size of the slot range `word` names, if any: a binary search
/// over a sorted index into [`slot_ranges_ref`], built once and
/// shared like the table itself. The table stays in vanilla
/// order for suggestions, so it cannot be searched directly;
/// the parse paths (`Slot`/`Slots`/`SlotSource`, and every
/// `bedrock_slot` resolution through them) used to scan all
/// ~165 names linearly on every token, worst for the names at
/// the end of the table (`player.crafting.*`).
fn slot_range_size(word: &str) -> Option<usize> {
    static SORTED: std::sync::OnceLock<Vec<usize>> = std::sync::OnceLock::new();
    let ranges = slot_ranges_ref();
    let sorted = SORTED.get_or_init(|| {
        let mut index: Vec<usize> = (0..ranges.len()).collect();
        index.sort_by(|&a, &b| ranges[a].0.cmp(&ranges[b].0));
        index
    });
    sorted
        .binary_search_by(|&i| ranges[i].0.as_str().cmp(word))
        .ok()
        .map(|i| ranges[sorted[i]].1)
}
/// Every `DisplaySlot` name, built once and shared:
/// `scoreboard::display_slots` formats a fresh `Vec<String>`
/// (the three base slots plus one `sidebar.team.<colour>` per
/// team colour) on every call, and both the `ScoreboardSlot`
/// parse check (through `display_slot_valid`, which builds the
/// same list just to scan it) and its suggestions paid that
/// allocation per command/completion. The list is a pure
/// function of the static colour table, so one shared copy
/// serves every caller; membership and order are unchanged.
fn display_slots_ref() -> &'static [String] {
    static DISPLAY_SLOTS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    DISPLAY_SLOTS.get_or_init(horizon_client_core::scoreboard::display_slots)
}

/// Fallback particle ids (`minecraft:<name>` for every
/// `ParticleType`), built once and shared: the `Particle`
/// suggestion arm formatted the whole list into a fresh
/// `Vec<String>` on every completion request whenever the
/// registry carried no particle ids, just to scan it once.
fn particle_names_ref() -> &'static [String] {
    static PARTICLE_NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    PARTICLE_NAMES.get_or_init(|| {
        horizon_client_core::particle_type::ParticleType::ALL
            .iter()
            .map(|t| format!("minecraft:{}", t.name()))
            .collect()
    })
}

pub(crate) fn integer(min: i32) -> ArgType {
    ArgType::Integer { min, max: i32::MAX }
}

/// The shared empty `Registries` for the registry-free Bedrock
/// adapters below: it is immutable and never consulted by the
/// types they parse, so building a fresh default (dozens of empty
/// collections) on every token was pure overhead on the command
/// hot path. One shared allocation serves every caller.
fn empty_registries() -> &'static Registries {
    static EMPTY: std::sync::OnceLock<Registries> = std::sync::OnceLock::new();
    EMPTY.get_or_init(Registries::default)
}

/// ASCII-lower-cased `token`, borrowing it unchanged when it
/// carries no upper-case byte (the common already-lowercase
/// command token) instead of allocating a fresh `String` for
/// every adapter call.
fn bedrock_lower(token: &str) -> std::borrow::Cow<'_, str> {
    if token.bytes().any(|b| b.is_ascii_uppercase()) {
        token.to_ascii_lowercase().into()
    } else {
        token.into()
    }
}

/// One already-tokenised Bedrock argument through an upstream
/// `ArgType` parser: Bedrock keywords are case-insensitive where
/// Brigadier's are not, so the token is lower-cased first, and the
/// whole token must be consumed (trailing junk is an error, never
/// silently dropped). Only registry-free types go through here;
/// the shared empty `Registries` is never consulted by them.
fn bedrock_arg(ty: &ArgType, token: &str) -> Option<Arg> {
    let lower = bedrock_lower(token);
    let mut reader = Reader::new(&lower);
    let arg = ty.parse(&mut reader, empty_registries()).ok()?;
    (reader.cursor == lower.len()).then_some(arg)
}

/// Bedrock boolean token (`true`/`false`, any case) through
/// upstream `ArgType::Bool`.
pub fn bedrock_bool(token: &str) -> Option<bool> {
    // Brigadier's boolean reader also accepts a quoted string;
    // a Bedrock boolean token is the bare word only.
    if !token.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    match bedrock_arg(&ArgType::Bool, token) {
        Some(Arg::Bool(v)) => Some(v),
        _ => None,
    }
}

/// Bedrock execute anchor token through upstream `ArgType::Anchor`:
/// `Some(true)` for `eyes`, `Some(false)` for `feet`.
pub fn bedrock_anchor(token: &str) -> Option<bool> {
    match bedrock_arg(&ArgType::Anchor, token) {
        Some(Arg::Anchor(eyes)) => Some(eyes),
        _ => None,
    }
}

/// Bedrock execute align axes through upstream `ArgType::Swizzle`
/// (each of `x`/`y`/`z` at most once; Brigadier accepts the empty
/// swizzle, Bedrock align does not).
pub fn bedrock_swizzle(token: &str) -> Option<String> {
    match bedrock_arg(&ArgType::Swizzle, token) {
        Some(Arg::Str(axes)) if !axes.is_empty() => Some(axes),
        _ => None,
    }
}

/// Scoreboard operation token through upstream
/// `ArgType::Operation` (`=`, `+=`, ..., `><`).
pub fn bedrock_operation(token: &str) -> Option<String> {
    match bedrock_arg(&ArgType::Operation, token) {
        Some(Arg::Str(op)) => Some(op),
        _ => None,
    }
}

/// Bedrock rotation token (`90`, `~`, `~-45`) resolved against
/// `base` through upstream `ArgType::Angle` + `Coord::get`: the
/// single owner for `/tp` yaw/pitch and `execute rotated`, whose
/// local copies are deleted. Brigadier's number reader admits no
/// exponent, leading `+`, `f`/`d` suffix or hexadecimal literal,
/// which a Bedrock float token may carry (and [`bedrock_float`]/
/// [`bedrock_coord`] already accept), so those spellings fall back
/// to `java_parse_double` here (still one owner); either way a
/// non-finite angle (`NaN`, `Infinity`, `1e999`, f32 overflow) is
/// rejected instead of resolving to a NaN/inf rotation the caller
/// would apply while claiming success. The fallback value is the
/// single-rounded f32 [`bedrock_float`] takes, as the Brigadier
/// path's `read_float` already is: routing an exponent, suffix
/// or hexadecimal spelling through the f64 first double-rounded
/// it, so the same angle resolved differently by spelling alone
/// (`16777218.9999999999` vs `...e0`/`...f`/its hexadecimal
/// spelling just below the same midpoint).
pub fn bedrock_angle(token: &str, base: f32) -> Option<f32> {
    let coord = match bedrock_arg(&ArgType::Angle, token) {
        Some(Arg::Angle(coord)) => coord,
        _ => {
            let (relative, rest) = match token.strip_prefix('~') {
                Some(rest) => (true, rest),
                None => (false, token),
            };
            if rest.is_empty() || bedrock_number_has_whitespace(rest) {
                return None;
            }
            // Syntax gate is Java's; the value is the
            // single-rounded f32 of the spelling (see
            // `java_float_value`), so no form — exponent, suffix
            // or hexadecimal — double-rounds through f64.
            let value = java_float_value(rest)?;
            Coord {
                relative,
                value: f64::from(value),
            }
        }
    };
    let resolved = coord.get(f64::from(base)) as f32;
    resolved.is_finite().then_some(resolved)
}

/// Bedrock gamemode token through upstream `ArgType::GameMode`
/// for the full names (any case, whole token), falling back to
/// the Bedrock-only aliases (`s`/`c`/`a`, numeric ids; no `sp`)
/// owned by `GameMode::from_bedrock_command_name`.
pub fn bedrock_gamemode(token: &str) -> Option<GameMode> {
    match bedrock_arg(&ArgType::GameMode, token) {
        Some(Arg::GameMode(mode)) => Some(mode),
        _ => GameMode::from_bedrock_command_name(token),
    }
}

/// Whole-token Bedrock namespaced id through upstream
/// `read_identifier` (which normalises a bare path to the
/// `minecraft` namespace): surrounding whitespace and double
/// quotes are stripped as the Bedrock tokeniser leaves them,
/// and the token is lower-cased first because Bedrock ids may
/// be typed in any case while upstream identifiers are
/// lowercase-only — the local copy in `src/commands.rs` fed
/// the raw token to `read_identifier`, so `Minecraft:Stone`
/// was rejected there while every other Bedrock id path
/// (block/item/`normalize`) accepted it. Trailing junk and
/// an empty path (`minecraft:`) are errors, never silently
/// dropped or guessed.
pub fn bedrock_id(token: &str) -> Option<String> {
    // Exactly one surrounding quote pair is tokeniser dressing; an
    // unbalanced or doubled quote is junk, not dressing to strip
    // until the remainder happens to parse (`""stone""`, `"stone`).
    let token = token.trim();
    let token = match token.strip_prefix('"') {
        Some(rest) => rest.strip_suffix('"')?,
        None if token.ends_with('"') => return None,
        None => token,
    };
    if token.is_empty() {
        return None;
    }
    let lower = bedrock_lower(token);
    let mut reader = Reader::new(&lower);
    let id = read_identifier(&mut reader).ok()?;
    (reader.cursor == lower.len() && !id.ends_with(':')).then_some(id)
}

/// Outcome of resolving a Bedrock replaceitem slot
/// (`slot.<type>` + slot id) to the inventory slot name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BedrockSlot {
    /// Inventory slot name (`weapon.mainhand`, `hotbar.2`, ...).
    Name(String),
    /// A slot type this server does not support.
    Unsupported,
    /// A slot id outside the type's range (a non-zero id for a
    /// single-slot type, or an index past `slot_ranges`).
    InvalidId,
}

/// Bedrock `slot.*` type + id over the `slot_ranges` table
/// upstream `ArgType::Slot` checks: weapon/armor types name
/// exactly one slot (id 0 only; bare `slot.armor` is Bedrock's horse-armour
/// spelling of the body slot, the alias
/// `EquipmentSlot::from_bedrock_location_name` owns, so it
/// resolves to `armor.body` like the spelled-out form instead
/// of falling through to `Unsupported` while that form already
/// resolved through the caller's inventory lookup),
/// `slot.hotbar`/`slot.inventory` index into their
/// ranges. Every branch checks that same table directly
/// ([`slot_range_size`], the lookup `ArgType::Slot` itself
/// makes), so an out-of-range index (`hotbar.9`, `inventory.27`,
/// a negative id) is `InvalidId` here instead of a fabricated
/// `Name` only the caller's inventory lookup would reject —
/// and without formatting a candidate name (`hotbar.2`, or
/// `inventory.9223372036854775807` for a bogus id) just to
/// re-parse and clone it back out. Every other Bedrock slot
/// type stays unsupported.
pub fn bedrock_slot(slot_type: &str, slot_id: i64) -> BedrockSlot {
    let lower = bedrock_lower(slot_type);
    let Some(name) = lower.strip_prefix("slot.") else {
        return BedrockSlot::Unsupported;
    };
    // Bare `slot.armor` aliases the body slot (see above); every
    // other name is already its `slot_ranges` spelling.
    let name = if name == "armor" { "armor.body" } else { name };
    match name {
        // `armor.body` is a Bedrock slot type too (wolf/horse body
        // armour); `slot_ranges` carries it as a single slot and the
        // caller's inventory lookup resolves it, so it must not fall
        // through to Unsupported here.
        "weapon.mainhand" | "weapon.offhand" | "armor.head" | "armor.chest" | "armor.legs"
        | "armor.feet" | "armor.body" => {
            if slot_id != 0 {
                return BedrockSlot::InvalidId;
            }
            if slot_range_size(name) == Some(1) {
                BedrockSlot::Name(name.to_owned())
            } else {
                BedrockSlot::Unsupported
            }
        }
        "hotbar" | "inventory" => {
            // The wildcard row carries the range size, so the id
            // is checked before any name is built: a valid id
            // allocates its `Name` once (sized for `.26`), a
            // bogus one allocates nothing.
            let size = slot_range_size(match name {
                "hotbar" => "hotbar.*",
                _ => "inventory.*",
            });
            match size.and_then(|size| usize::try_from(slot_id).ok().filter(|id| *id < size)) {
                Some(id) => {
                    use std::fmt::Write as _;
                    let mut slot = String::with_capacity(name.len() + 3);
                    slot.push_str(name);
                    slot.push('.');
                    let _ = write!(slot, "{id}");
                    BedrockSlot::Name(slot)
                }
                None => BedrockSlot::InvalidId,
            }
        }
        _ => BedrockSlot::Unsupported,
    }
}

/// Whole-token Bedrock integer in `min..=max` through upstream
/// `ArgType::Integer` (via [`integer`] when the top is open).
/// Brigadier's number reader admits only `[0-9.-]`, so a Bedrock
/// spelling it cannot read (`+5`, non-ASCII decimal digits) falls
/// back to [`java_parse_int`] here — still one owner, and the
/// bounds apply either way. Trailing junk never resolves.
pub fn bedrock_int(token: &str, min: i32, max: i32) -> Option<i32> {
    let ty = if max == i32::MAX {
        integer(min)
    } else {
        ArgType::Integer { min, max }
    };
    match bedrock_arg(&ty, token) {
        Some(Arg::Int(v)) => Some(v),
        _ => java_parse_int(token).filter(|v| (min..=max).contains(v)),
    }
}

/// Whole-token Bedrock unsigned 32-bit value (item `data` in
/// `/give` and `/replaceitem`): values in `i32` range go through
/// upstream `ArgType::Integer`, larger ones (which the local
/// `parse::<u32>` copies in `src/commands.rs` accepted, now
/// deleted) and Bedrock spellings Brigadier cannot read (`+5`)
/// fall back to Java long parsing, still one owner. Junk,
/// negatives and values past `u32::MAX` never resolve, so a
/// malformed data token errors instead of silently becoming 0.
pub fn bedrock_u32(token: &str) -> Option<u32> {
    match bedrock_arg(&ArgType::Integer { min: 0, max: i32::MAX }, token) {
        Some(Arg::Int(v)) => u32::try_from(v).ok(),
        _ => horizon_core::text::parse_java_long(token)
            .and_then(|v| u32::try_from(v).ok()),
    }
}

/// Whole-token Bedrock unsigned byte (bossbar snapshot
/// colour/style bytes in `src/commands.rs`, whose local
/// `parse::<u8>` copies are deleted) through upstream
/// `ArgType::Integer` bounded to `0..=255` (via
/// [`bedrock_int`], so Java spellings like `+5` resolve and
/// junk/negatives/overflow never do).
pub fn bedrock_u8(token: &str) -> Option<u8> {
    bedrock_int(token, 0, i32::from(u8::MAX)).and_then(|v| u8::try_from(v).ok())
}

/// Whole-token Bedrock unsigned 16-bit value (`/transfer`
/// port in `src/commands.rs`, whose local `parse::<u16>`
/// copy is deleted) through upstream `ArgType::Integer`
/// bounded to `0..=65535` (via [`bedrock_int`]).
pub fn bedrock_u16(token: &str) -> Option<u16> {
    bedrock_int(token, 0, i32::from(u16::MAX)).and_then(|v| u16::try_from(v).ok())
}

/// Whole-token Bedrock non-negative index/page (`/help` page
/// in `src/commands.rs` and console help page in
/// `src/lib.rs`, whose local `parse::<usize>` copies are
/// deleted): `i32`-range values go through upstream
/// `ArgType::Integer`, larger ones and Java spellings
/// Brigadier cannot read fall back to Java long parsing
/// (via [`bedrock_long`]) — still one owner. Honest limit:
/// values past `i64::MAX` (which the local `usize` parse on
/// 64-bit accepted) do not resolve; every caller range-checks
/// the result against a real page count, so they errored
/// there anyway.
pub fn bedrock_usize(token: &str) -> Option<usize> {
    bedrock_long(token).and_then(|v| usize::try_from(v).ok())
}

/// Whole-token Bedrock 64-bit integer (plugin typed `int`
/// params in `src/plugins.rs`, whose local `parse::<i64>` copy
/// is deleted): values in `i32` range go through upstream
/// `ArgType::Integer`, larger ones and Bedrock spellings
/// Brigadier's reader cannot read (`+5`, non-ASCII decimal
/// digits) fall back to Java long parsing
/// (`horizon_core::text::parse_java_long`, the same owner
/// [`bedrock_u32`] uses) — still one owner. Trailing junk and
/// values past `i64` range never resolve.
pub fn bedrock_long(token: &str) -> Option<i64> {
    match bedrock_arg(
        &ArgType::Integer {
            min: i32::MIN,
            max: i32::MAX,
        },
        token,
    ) {
        Some(Arg::Int(v)) => Some(i64::from(v)),
        _ => horizon_core::text::parse_java_long(token),
    }
}

/// Plugin typed `bool` token: `true`/`false` through upstream
/// `ArgType::Bool` (via [`bedrock_bool`]), plus the Bedrock
/// plugin-surface aliases (`1`/`yes`/`on`, `0`/`no`/`off`, any
/// case) the local match in `src/plugins.rs` used to own, now
/// deleted. Vanilla command paths keep the strict
/// [`bedrock_bool`]; only the plugin surface is lenient.
pub fn bedrock_bool_aliases(token: &str) -> Option<bool> {
    if let Some(v) = bedrock_bool(token) {
        return Some(v);
    }
    match bedrock_lower(token).as_ref() {
        "1" | "yes" | "on" => Some(true),
        "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// A Bedrock number token never carries whitespace: the tokeniser
/// already split on it, so a token that still contains some is
/// junk, not a number with padding. `java_parse_double` trims
/// (Java `Double.parseDouble` semantics, kept for its direct
/// callers), so the whole-token adapters below must refuse
/// whitespace themselves instead of silently dropping it the way
/// `bedrock_int`/`bedrock_u32` already refuse `" 5"`.
fn bedrock_number_has_whitespace(token: &str) -> bool {
    token.bytes().any(|b| b <= b' ')
}

/// The single-rounded f32 value of a Java float spelling
/// (`Float.parseFloat` semantics): [`java_parse_double`] is the
/// syntax gate, then a decimal spelling takes Rust's correctly
/// rounded f32 parse (type suffix stripped, as
/// `java_parse_double` strips it) and a hexadecimal literal
/// rounds its exact value straight to f32
/// ([`parse_java_hex_float`]). Routing either through the f64
/// first double-rounded it: a value just below an f32 midpoint
/// rounded up to that midpoint in f64 and then tied-to-even
/// away from its true neighbour, so the same float resolved
/// differently by spelling alone. Callers refuse whitespace
/// first ([`bedrock_number_has_whitespace`]); the gate's Java
/// trim is never the token's padding here.
fn java_float_value(token: &str) -> Option<f32> {
    let parsed = java_parse_double(token)?;
    let body = token.strip_prefix(['-', '+']).unwrap_or(token);
    if body.len() >= 2 && body.as_bytes()[0] == b'0' && matches!(body.as_bytes()[1], b'x' | b'X') {
        return parse_java_hex_float(body, token.starts_with('-'));
    }
    let bare = token.strip_suffix(['d', 'D', 'f', 'F']).unwrap_or(token);
    Some(bare.parse::<f32>().unwrap_or(parsed as f32))
}

/// Whole-token Bedrock float in `min..=max` through upstream
/// `ArgType::Float`, with the same [`java_parse_double`] fallback
/// as [`bedrock_angle`] for spellings Brigadier's reader cannot
/// read (`+1`, `1e2`, `1f`). A non-finite value (`NaN`,
/// `Infinity`, `1e999`, f32 overflow) never resolves: every
/// Bedrock caller that parsed floats locally required finite,
/// and an inf/NaN applied downstream is a success lie. The
/// primary path re-checks `min..=max` like the fallback: with a
/// `NaN` bound Brigadier's `v < min`/`v > max` comparisons are
/// both false, so the plain spelling (`1`) resolved while the
/// fallback spellings (`+1`, `1e0`) refused the same value.
pub fn bedrock_float(token: &str, min: f32, max: f32) -> Option<f32> {
    if bedrock_number_has_whitespace(token) {
        return None;
    }
    match bedrock_arg(&ArgType::Float { min, max }, token) {
        Some(Arg::Float(v)) if v.is_finite() && (min..=max).contains(&v) => Some(v),
        _ => {
            // Syntax gate is Java's; the value is the
            // single-rounded f32 of the spelling (see
            // `java_float_value`), so no form — exponent, suffix
            // or hexadecimal — double-rounds through f64
            // (`16777218.9999999999f` and the hexadecimal spelling
            // of a value just below the same midpoint both
            // resolved to 16777220.0 while the plain spelling
            // resolves to 16777218.0).
            let v = java_float_value(token)?;
            (v.is_finite() && (min..=max).contains(&v)).then_some(v)
        }
    }
}

/// Whole-token Bedrock double in `min..=max` through upstream
/// `ArgType::Double`, with the [`java_parse_double`] fallback
/// and finite rule of [`bedrock_float`].
pub fn bedrock_double(token: &str, min: f64, max: f64) -> Option<f64> {
    if bedrock_number_has_whitespace(token) {
        return None;
    }
    match bedrock_arg(&ArgType::Double { min, max }, token) {
        Some(Arg::Double(v)) if v.is_finite() && (min..=max).contains(&v) => Some(v),
        _ => java_parse_double(token)
            .filter(|v| v.is_finite() && (min..=max).contains(v)),
    }
}

/// One Bedrock coordinate token (`10`, `~`, `~-2.5`) resolved
/// against `base`: the single owner for the coordinate parses
/// `src/commands.rs` used to wrap locally (`parse_coord`, now
/// deleted). `^` is treated as relative because this helper has
/// no rotation, so upstream `Coordinates::Local` cannot apply;
/// callers with a rotation use [`Coordinates`] instead. A
/// non-finite coordinate (`NaN`, `Infinity`, `1e999`, a finite
/// f64 past f32 range) never resolves to a position an effect
/// would carry while claiming success.
pub fn bedrock_coord(token: &str, base: f32) -> Option<f32> {
    // One owner: the f64 checked core below. `^` is the only
    // spelling its public form does not take, so it is split
    // here into the same (relative, rest) parts `~` yields and
    // handed to that core directly; rewriting it to a fresh
    // `~…` `String` allocated on every `^` coordinate token.
    // A non-finite base or result collapses to `None` here.
    let (relative, rest) = match token.strip_prefix(['~', '^']) {
        Some(rest) => (true, rest),
        None => (false, token),
    };
    match bedrock_coord_f64_checked_parts(relative, rest, Some(f64::from(base))) {
        BedrockCoordF64::Value(value) => {
            let resolved = value as f32;
            resolved.is_finite().then_some(resolved)
        }
        _ => None,
    }
}

/// Outcome of [`bedrock_coord_f64_checked`]: the plugin
/// typed-param caller reports a missing sender position, a
/// malformed token and a non-finite value with different
/// usage errors, so the single owner keeps them distinct
/// instead of collapsing all three to `None`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BedrockCoordF64 {
    /// Finite resolved coordinate (possibly past the caller's
    /// axis range, which stays the caller's check).
    Value(f64),
    /// Relative token with no finite sender `base`.
    MissingBase,
    /// Token is not a Java/Bedrock number at all.
    Invalid,
    /// Token (or the relative sum) is `NaN`/infinite/overflow.
    NonFinite,
}

/// One Bedrock coordinate token at f64 precision, resolved
/// against an optional sender `base`: the plugin typed-param
/// (`position`/`blockpos` in `src/plugins.rs`) counterpart of
/// [`bedrock_coord`], whose f32 result would lose precision at
/// world-border magnitudes before the caller's range check.
/// A relative token (`~`, `~-2.5`) with no finite base is
/// [`BedrockCoordF64::MissingBase`] (checked before the rest
/// of the token is read, as the caller always did), never
/// silently the origin; `^` is not relative here (local
/// coordinates need a rotation this helper does not have, and
/// the plugin surface never accepted it). A non-finite result
/// (`NaN`, `Infinity`, `1e999`, a relative sum overflowing)
/// is [`BedrockCoordF64::NonFinite`]; a finite value past the
/// caller's axis range still resolves so the caller reports
/// its own range error.
pub fn bedrock_coord_f64_checked(token: &str, base: Option<f64>) -> BedrockCoordF64 {
    let (relative, rest) = match token.strip_prefix('~') {
        Some(rest) => (true, rest),
        None => (false, token),
    };
    bedrock_coord_f64_checked_parts(relative, rest, base)
}

/// [`bedrock_coord_f64_checked`] over an already-split token:
/// the single core both it and [`bedrock_coord`] (which also
/// splits a leading `^` as relative) resolve through, so the
/// missing-base/whitespace/non-finite order lives in one place.
fn bedrock_coord_f64_checked_parts(
    relative: bool,
    rest: &str,
    base: Option<f64>,
) -> BedrockCoordF64 {
    let base = if relative {
        match base.filter(|b| b.is_finite()) {
            Some(base) => Some(base),
            None => return BedrockCoordF64::MissingBase,
        }
    } else {
        None
    };
    if bedrock_number_has_whitespace(rest) {
        return BedrockCoordF64::Invalid;
    }
    let value = if rest.is_empty() {
        if relative {
            0.0
        } else {
            return BedrockCoordF64::Invalid;
        }
    } else {
        match java_parse_double(rest) {
            Some(value) => value,
            None => return BedrockCoordF64::Invalid,
        }
    };
    if !value.is_finite() {
        return BedrockCoordF64::NonFinite;
    }
    let resolved = match base {
        Some(base) => Coord { relative, value }.get(base),
        None => value,
    };
    if resolved.is_finite() {
        BedrockCoordF64::Value(resolved)
    } else {
        BedrockCoordF64::NonFinite
    }
}

/// [`bedrock_coord_f64_checked`] collapsed to an `Option`.
pub(crate) fn bedrock_coord_f64(token: &str, base: Option<f64>) -> Option<f64> {
    match bedrock_coord_f64_checked(token, base) {
        BedrockCoordF64::Value(value) => Some(value),
        _ => None,
    }
}

/// One already-tokenised Bedrock int-range spec (`5`, `1..`,
/// `..5`, `1..5`) through upstream `ArgType::IntRange`
/// ([`read_int_bounds`]): the whole token must be consumed, so
/// trailing junk (`1..5x`) is an error, never a valid prefix.
/// The single owner for the range wrapper `src/commands.rs`
/// used to keep locally (`horizon_int_bounds`, now deleted).
/// Brigadier's number scan admits only `[0-9.-]`, so a bound
/// spelled the way [`bedrock_int`] already accepts (`+5`,
/// non-ASCII decimal digits) fell out of the range here while
/// the same bound resolved on its own; those spellings fall
/// back to [`java_parse_int`] per bound — still one owner,
/// and the empty/swapped/junk rules apply either way.
pub fn bedrock_int_range(spec: &str) -> Option<IntRange> {
    let spec = spec.trim();
    let mut reader = Reader::new(spec);
    if let Ok(range) = read_int_bounds(&mut reader)
        && reader.cursor == spec.len()
    {
        return Some(range);
    }
    // `split_once`, not a collected `Vec` of parts: a second
    // `..` in the tail is the same malformed spec the
    // three-parts arm refused.
    let (min, max) = match spec.split_once("..") {
        None => {
            let value = java_parse_int(spec)?;
            (Some(value), Some(value))
        }
        Some((_, max)) if max.contains("..") => return None,
        Some((min, max)) => (
            if min.is_empty() {
                None
            } else {
                Some(java_parse_int(min)?)
            },
            if max.is_empty() {
                None
            } else {
                Some(java_parse_int(max)?)
            },
        ),
    };
    if min.is_none() && max.is_none() {
        return None;
    }
    if let (Some(min), Some(max)) = (min, max)
        && min > max
    {
        return None;
    }
    Some((min, max))
}

/// Whole-token Bedrock enum value from a runtime list, returning
/// the canonical spelling from `values`: the runtime-list
/// counterpart of upstream `ArgType::Enum`/`StrEnum`, whose
/// lists are `&'static`. Bedrock enum tokens are
/// case-insensitive where Brigadier's are not. Drives the
/// bossbar colour/style tables in `src/commands.rs`, whose
/// local lower-case-and-find copies are deleted.
pub fn bedrock_enum(values: &[&str], token: &str) -> Option<String> {
    values
        .iter()
        .find(|value| value.eq_ignore_ascii_case(token))
        .map(|value| (*value).to_owned())
}

/// Scoreboard objective criteria token through upstream
/// `ArgType::Criteria`, canonicalised (`dummy`, `trigger`,
/// `minecraft.custom:minecraft.jump`, ...). Whether this
/// server tracks the criteria stays the caller's semantic
/// check; syntax and canonical form are owned here. The
/// camelCase criteria (`deathCount`, `killedByTeam.<colour>`)
/// need their canonical spelling restored first: the
/// lower-casing in [`bedrock_arg`] destroyed it, so every
/// spelling of them was rejected as unknown.
pub fn bedrock_criteria(token: &str) -> Option<String> {
    if let Some(Arg::Str(criteria)) = bedrock_arg(&ArgType::Criteria, token) {
        return Some(criteria);
    }
    let lower = bedrock_lower(token);
    let canonical = match lower.as_ref() {
        "deathcount" => "deathCount".to_owned(),
        "playerkillcount" => "playerKillCount".to_owned(),
        "totalkillcount" => "totalKillCount".to_owned(),
        _ => format!("killedByTeam.{}", lower.strip_prefix("killedbyteam.")?),
    };
    let mut reader = Reader::new(&canonical);
    match ArgType::Criteria.parse(&mut reader, empty_registries()) {
        Ok(Arg::Str(criteria)) if reader.cursor == canonical.len() => Some(criteria),
        _ => None,
    }
}

/// Scoreboard display-slot token through upstream
/// `ArgType::ScoreboardSlot` (`list`, `sidebar`, `belowname`,
/// `sidebar.team.<colour>`). Which slots Bedrock can display
/// stays the caller's semantic check. Bedrock spells the
/// below-name slot `belowname` where the Java slot table
/// spells it `below_name`, and the caller's display state
/// (and persistence) keys it `belowname`: both spellings
/// canonicalise to the Bedrock form here, instead of the
/// Bedrock spelling failing the Java table and the Java
/// spelling failing the caller's Bedrock check.
pub fn bedrock_scoreboard_slot(token: &str) -> Option<String> {
    if token.eq_ignore_ascii_case("belowname") || token.eq_ignore_ascii_case("below_name") {
        return Some("belowname".to_owned());
    }
    match bedrock_arg(&ArgType::ScoreboardSlot, token) {
        Some(Arg::Str(slot)) => Some(slot),
        _ => None,
    }
}

/// Team colour token through upstream `ArgType::TeamColor`,
/// canonicalised to the lowercase colour name.
pub fn bedrock_team_color(token: &str) -> Option<String> {
    match bedrock_arg(&ArgType::TeamColor, token) {
        Some(Arg::Str(color)) => Some(color),
        _ => None,
    }
}

/// Slot-range name (`hotbar.0`, `container.*`, `armor.head`)
/// through upstream `ArgType::Slots` over [`slot_ranges`]:
/// syntax owner for `/item replace|modify`, whose inventory
/// lookup still decides which of these slots it can apply.
pub fn bedrock_slots(token: &str) -> Option<String> {
    match bedrock_arg(&ArgType::Slots, token) {
        Some(Arg::Str(slot)) => Some(slot),
        _ => None,
    }
}

/// Resource-id suggestions for a typed prefix through upstream
/// [`suggest_resources`] (`SharedSuggestionProvider` matching:
/// prefix of the id, its namespace, its path, or a part after
/// `.`/`_`/`/`). Production caller: the unknown-command
/// did-you-mean reply in `src/commands.rs`, over
/// `minecraft:<command>` ids.
pub fn bedrock_suggest_resources(ids: &[String], prefix: &str) -> Vec<String> {
    let mut builder = SuggestionsBuilder::new(prefix, 0);
    suggest_resources(&mut builder, ids.iter(), "");
    builder.out.into_iter().map(|s| s.text).collect()
}

/// Fixed-word suggestions for a typed prefix through upstream
/// `ArgType::Enum`'s own `suggest` (`SharedSuggestionProvider`
/// matching: prefix of the word or of a part after `.`/`_`/`/`,
/// any case; a word already typed in full is not re-suggested).
/// Production caller: console tab-completion in `src/lib.rs`
/// over the static `COMMAND_ENUMS` tables, whose local
/// pool-and-`starts_with` filter is deleted.
pub fn bedrock_suggest_enum(values: &'static [&'static str], prefix: &str) -> Vec<String> {
    let mut builder = SuggestionsBuilder::new(prefix, 0);
    let context = Context {
        root: 0,
        nodes: Vec::new(),
        args: Vec::new(),
        command: None,
        range: (0, 0),
        child: None,
        literals: Vec::new(),
    };
    ArgType::Enum(values).suggest(&mut builder, empty_registries(), &context, "");
    builder.out.into_iter().map(|s| s.text).collect()
}

/// Runtime word-list suggestions for a typed prefix through
/// upstream `SuggestionsBuilder::suggest_matching` (the same
/// `SharedSuggestionProvider` matching as
/// [`bedrock_suggest_enum`], for lists that are not `&'static`).
/// Production caller: console tab-completion in `src/lib.rs`
/// (command names, `help` pages/commands, `plugins`
/// subcommands and plugin ids), whose local `starts_with`
/// filters are deleted.
pub fn bedrock_suggest_words(values: &[String], prefix: &str) -> Vec<String> {
    let mut builder = SuggestionsBuilder::new(prefix, 0);
    builder.suggest_matching(values.iter().map(String::as_str));
    builder.out.into_iter().map(|s| s.text).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coord {
    pub(crate) relative: bool,
    pub(crate) value: f64,
}
impl Coord {
    pub(crate) fn get(self, base: f64) -> f64 {
        if self.relative {
            base + self.value
        } else {
            self.value
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Coordinates {
    World([Coord; 3]),
    Local([f64; 3]),
}
impl Coordinates {
    /// `WorldCoordinates.getRotation`: relative yaw/pitch parts are
    /// offsets from the command source's rotation. Live caller:
    /// horizon-gameplay `/rotate` (`commands::rotate`).
    pub fn rotation(&self, source: [f32; 2]) -> [f32; 2] {
        match self {
            Coordinates::World(c) => [
                c[0].get(f64::from(source[0])) as f32,
                c[1].get(f64::from(source[1])) as f32,
            ],
            Coordinates::Local([yaw, pitch, _]) => [*yaw as f32, *pitch as f32],
        }
    }
    /// WorldCoordinates/LocalCoordinates.getPosition from the source position
    /// (feet) and rotation (yaw, pitch in degrees).
    pub fn position(&self, pos: [f64; 3], rot: [f32; 2]) -> [f64; 3] {
        match self {
            Coordinates::World(c) => [c[0].get(pos[0]), c[1].get(pos[1]), c[2].get(pos[2])],
            Coordinates::Local([left, up, forwards]) => {
                use horizon_core::geometry::trig;
                // `LocalCoordinates.apply`: widen the f32 angle for Mth's table,
                // keep basis products f32, then sum the f64 offset before the origin.
                let d = trig::DEG_TO_RAD;
                let (yaw, pitch) = (rot[0], rot[1]);
                let cos_y = trig::cos(f64::from((yaw + 90.0) * d));
                let sin_y = trig::sin(f64::from((yaw + 90.0) * d));
                let cos_p = trig::cos(f64::from(-pitch * d));
                let sin_p = trig::sin(f64::from(-pitch * d));
                let cos_p2 = trig::cos(f64::from((-pitch + 90.0) * d));
                let sin_p2 = trig::sin(f64::from((-pitch + 90.0) * d));
                let f = [
                    f64::from(cos_y * cos_p),
                    f64::from(sin_p),
                    f64::from(sin_y * cos_p),
                ];
                let u = [
                    f64::from(cos_y * cos_p2),
                    f64::from(sin_p2),
                    f64::from(sin_y * cos_p2),
                ];
                // left = -(forward x up)
                let l = [
                    -(f[1] * u[2] - f[2] * u[1]),
                    -(f[2] * u[0] - f[0] * u[2]),
                    -(f[0] * u[1] - f[1] * u[0]),
                ];
                [
                    pos[0] + (f[0] * forwards + u[0] * up + l[0] * left),
                    pos[1] + (f[1] * forwards + u[1] * up + l[1] * left),
                    pos[2] + (f[2] * forwards + u[2] * up + l[2] * left),
                ]
            }
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Arbitrary,
    Nearest,
    Furthest,
    Random,
}
impl Sort {
    /// The `sort=` value a name stands for (single owner: the Java
    /// selector parser in this crate resolves through here directly,
    /// and the Bedrock path reaches it through
    /// `selector::from_bedrock` — `src/commands.rs` keeps no copy and
    /// cannot call this `pub(crate)` fn itself).
    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "nearest" => Sort::Nearest,
            "furthest" => Sort::Furthest,
            "random" => Sort::Random,
            "arbitrary" => Sort::Arbitrary,
            _ => return None,
        })
    }
}
pub type DoubleRange = (Option<f64>, Option<f64>);
pub type IntRange = (Option<i32>, Option<i32>);
/// A parsed entity selector (EntitySelector) or player name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selector {
    pub player_name: Option<String>,
    /// The entity UUID when the argument was one.
    pub uuid: Option<u128>,
    /// 'p', 'a', 'r', 's', 'e', 'n'; 'e' for a mod's token.
    pub kind: char,
    /// The mod's selector token (`allies` for `@allies`), whose type filters the candidates.
    pub token: Option<String>,
    pub limit: usize,
    pub sort: Sort,
    pub include_entities: bool,
    pub types: Vec<(String, bool)>,
    pub names: Vec<(String, bool)>,
    pub tags: Vec<(String, bool)>,
    pub gamemodes: Vec<(String, bool)>,
    pub distance: Option<DoubleRange>,
    pub level: Option<IntRange>,
    pub x_rotation: Option<DoubleRange>,
    pub y_rotation: Option<DoubleRange>,
    pub pos: [Option<f64>; 3],
    pub delta: [Option<f64>; 3],
    /// `scores={objective=range,...}`.
    pub scores: Vec<(String, IntRange)>,
    /// `team=` (an empty name matches entities without a team).
    pub teams: Vec<(String, bool)>,
    /// `nbt=` compounds (SNBT text).
    pub nbt: Vec<(String, bool)>,
    /// `advancements={id=true|{criterion=true}}`.
    pub advancements: Vec<(String, AdvCondition)>,
    /// `predicate=` ids.
    pub predicates: Vec<(String, bool)>,
}
/// An `advancements=` entry: all done or not, or per-criterion states.
#[derive(Clone, Debug, PartialEq)]
pub enum AdvCondition {
    Done(bool),
    Criteria(Vec<(String, bool)>),
}
/// A `ScoreHolderArgument` value.
#[derive(Clone, Debug, PartialEq)]
pub enum ScoreHolderArg {
    Wildcard,
    Name(String),
    Selector(Selector),
}
impl Selector {
    pub fn is_self(&self) -> bool {
        self.kind == 's'
    }
    pub fn single(&self) -> bool {
        self.limit <= 1
    }
    /// `EntitySelectorParser.setWorldLimited`: a selector with a spatial
    /// constraint (`distance` or a position) reaches the level the command
    /// runs in only; an unbounded one reaches every loaded level.
    pub fn world_limited(&self) -> bool {
        self.distance.is_some()
            || self.pos.iter().any(Option::is_some)
            || self.delta.iter().any(Option::is_some)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct BlockInput {
    pub id: String,
    pub properties: Vec<(String, String)>,
    /// `#tag` for block predicates.
    pub tag: bool,
    pub nbt: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ItemInput {
    pub id: String,
    pub tag: bool,
    pub any: bool,
    pub components: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Bool(bool),
    Int(i32),
    Float(f32),
    Double(f64),
    Str(String),
    Entity(Selector),
    Coords(Coordinates),
    Angle(Coord),
    Item(ItemInput),
    Block(BlockInput),
    Resource(String),
    GameMode(GameMode),
    /// `eyes` (true) or `feet`.
    Anchor(bool),
    ScoreHolder(ScoreHolderArg),
    IntRange(IntRange),
    DoubleRange(DoubleRange),
    /// A custom argument: the id of its registered type and its canonical value.
    Custom {
        kind: Arc<str>,
        value: String,
    },
}

/// Vanilla `Identifier.isAllowedInIdentifier`, owned by horizon-core's
/// `identifier` module; this only keeps the command-side name.
pub(crate) fn is_id_char(c: char) -> bool {
    horizon_core::identifier::Identifier::is_allowed_in_identifier(c)
}
/// Identifier.read: the longest run of identifier characters, normalised to
/// the `minecraft` namespace (an empty path is valid).
pub(crate) fn read_id(reader: &mut Reader) -> CmdResult<String> {
    read_identifier(reader)
}
/// Identifier.read.
pub(crate) fn read_identifier(reader: &mut Reader) -> CmdResult<String> {
    let bytes = reader.string.as_bytes();
    let start = reader.cursor;
    let mut end = start;
    while let Some(&b) = bytes.get(end) {
        if !horizon_core::identifier::Identifier::is_allowed_in_identifier_byte(b) {
            break;
        }
        end += 1;
    }
    reader.cursor = end;
    let raw = &reader.string[start..end];
    match parse_identifier(raw) {
        Some(id) => Ok(id),
        None => {
            reader.cursor = start;
            Err(CommandError::tr_at("argument.id.invalid", &[], reader))
        }
    }
}
pub(crate) use horizon_client_core::identifier::parse_identifier;
pub fn normalize(id: &str) -> String {
    normalized(id).into_owned()
}
/// `normalize` that borrows an id which already has its namespace.
///
/// Single owner of identifier canonicalisation for the Bedrock caller:
/// identifiers are lowercase-only (`read_identifier` rejects upper-case),
/// and Bedrock command tokens may be typed in any case, so an upper-case
/// token must canonicalise here instead of yielding an id such as
/// `minecraft:STONE` that no registry lookup can match. Some production
/// callers in `src/commands.rs` lower-cased before calling and others
/// (block/item/predicate/advancement ids) did not; doing it here makes
/// both spellings resolve identically.
pub(crate) fn normalized(id: &str) -> std::borrow::Cow<'_, str> {
    // Lower-case first when needed: prefixing the namespace and
    // only then lower-casing allocated twice for an upper-case
    // bare path (`STONE` -> `minecraft:STONE` -> `minecraft:stone`).
    if id.bytes().any(|b| b.is_ascii_uppercase()) {
        let lower = id.to_ascii_lowercase();
        return match lower.split_once(':') {
            Some(("", path)) => format!("minecraft:{path}").into(),
            Some(_) => lower.into(),
            None => format!("minecraft:{lower}").into(),
        };
    }
    match id.split_once(':') {
        Some(("", path)) => format!("minecraft:{path}").into(),
        Some(_) => id.into(),
        None => format!("minecraft:{id}").into(),
    }
}
/// SharedSuggestionProvider.matchesSubStr: `input` is a prefix of
/// `candidate` or of a part after a `.`, `_` or `/`.
pub(crate) fn matches_sub_str(input: &str, candidate: &str) -> bool {
    // A longer input than the whole candidate matches no
    // segment of it; without this the scan still walked every
    // separator and retried `starts_with` at each one, for
    // every registry id, on every completion keystroke once
    // the typed text outgrew the ids.
    if input.len() > candidate.len() {
        return false;
    }
    let mut index = 0;
    loop {
        if candidate[index..].starts_with(input) {
            return true;
        }
        match candidate[index..].find(['.', '_', '/']) {
            Some(i) => index += i + 1,
            None => return false,
        }
    }
}
/// [`matches_sub_str`] over a candidate that is only ever
/// materialised when it matches: the concatenation of `pieces`
/// (with `:` read as `.` in the last piece when
/// `colon_to_dot_last`, as `stat_criteria` rewrites a key),
/// lower-cased. Criteria completion scans thousands of
/// statistic names per keystroke; building each candidate
/// (plus `suggest_matching`'s lower-cased copy of it) just to
/// discard nearly all of them was the whole cost. ASCII
/// pieces — every registry id and criteria name — are matched
/// in place; a non-ASCII piece keeps the exact Unicode
/// lower-casing by materialising, as before.
fn matches_sub_str_pieces(lower: &str, pieces: &[&str], colon_to_dot_last: bool) -> bool {
    if pieces.iter().any(|piece| !piece.is_ascii()) {
        let mut candidate = String::new();
        for (index, piece) in pieces.iter().enumerate() {
            if colon_to_dot_last && index + 1 == pieces.len() {
                candidate.extend(piece.chars().map(|c| if c == ':' { '.' } else { c }));
            } else {
                candidate.push_str(piece);
            }
        }
        return matches_sub_str(lower, &candidate.to_lowercase());
    }
    let total: usize = pieces.iter().map(|piece| piece.len()).sum();
    if lower.is_empty() {
        // An empty prefix matches every candidate, the empty
        // one included, as `matches_sub_str` does; the old
        // position scan had no start to test on an empty
        // candidate and refused it.
        return true;
    }
    if lower.len() > total {
        return false;
    }
    let lower = lower.as_bytes();
    let byte_of = |piece_index: usize, byte: u8| -> u8 {
        if colon_to_dot_last && piece_index + 1 == pieces.len() && byte == b':' {
            b'.'
        } else {
            byte
        }
    };
    // One scan of the candidate bytes: only a segment start
    // (the first byte, or the byte after a `.`/`_`/`/`) can
    // begin a match, and the scan already knows which piece
    // that start sits in, so testing it walks forward through
    // the pieces once. The old form re-scanned the piece list
    // from the first piece for every candidate position (and
    // again for every compared byte), which dominated this
    // per-keystroke scan over thousands of statistic names
    // whenever the typed prefix was short or matched nothing.
    // Each segment start is still tested independently: a
    // match may begin at a segment inside a longer partial
    // match from an earlier segment (`ab.abx` inside
    // `ab.ab.abx`), so no single running attempt replaces them.
    let matches_from = |piece_index: usize, byte_index: usize| -> bool {
        let mut piece_index = piece_index;
        let mut byte_index = byte_index;
        for &want in lower {
            while byte_index >= pieces[piece_index].len() {
                piece_index += 1;
                byte_index = 0;
                if piece_index >= pieces.len() {
                    return false;
                }
            }
            let byte = byte_of(piece_index, pieces[piece_index].as_bytes()[byte_index]);
            if byte.to_ascii_lowercase() != want {
                return false;
            }
            byte_index += 1;
        }
        true
    };
    let mut at_segment_start = true;
    for (piece_index, piece) in pieces.iter().enumerate() {
        for (byte_index, &byte) in piece.as_bytes().iter().enumerate() {
            if at_segment_start && matches_from(piece_index, byte_index) {
                return true;
            }
            at_segment_start = matches!(byte_of(piece_index, byte), b'.' | b'_' | b'/');
        }
    }
    false
}
/// SharedSuggestionProvider.filterResources (no prefix).
pub(crate) fn resource_matches(contents: &str, id: &str) -> bool {
    resource_matches_colon(contents, id, contents.contains(':'))
}
/// [`resource_matches`] with the `:` test on `contents` already
/// done: `contents` is fixed for a whole suggestion scan, so
/// re-scanning it for a colon on every registry id was pure
/// repetition; the scan in [`suggest_resources`] hoists it.
fn resource_matches_colon(contents: &str, id: &str, has_colon: bool) -> bool {
    if has_colon {
        matches_sub_str(contents, id)
    } else {
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
        matches_sub_str(contents, ns) || matches_sub_str(contents, path)
    }
}
/// SharedSuggestionProvider.suggestResource (with an optional prefix such as `#`).
pub(crate) fn suggest_resources<'a>(
    builder: &mut SuggestionsBuilder,
    ids: impl IntoIterator<Item = &'a String>,
    prefix: &str,
) {
    let contents = builder.remaining_lower();
    // Empty typed text matches every id (`matches_sub_str`'s
    // empty prefix), so offer them all without splitting and
    // matching each one — the state every completion starts in.
    if contents.is_empty() {
        for id in ids {
            if prefix.is_empty() {
                builder.suggest(id.clone());
            } else {
                builder.suggest(format!("{prefix}{id}"));
            }
        }
        return;
    }
    if prefix.is_empty() {
        let has_colon = contents.contains(':');
        for id in ids {
            if resource_matches_colon(&contents, id, has_colon) {
                builder.suggest(id.clone());
            }
        }
        return;
    }
    let common = contents
        .chars()
        .zip(prefix.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum::<usize>();
    if common == 0 {
        return;
    }
    let stripped = &contents[common..];
    // Typed text that is exactly the prefix (`#`) leaves an
    // empty remainder, which likewise matches every id.
    if stripped.is_empty() {
        for id in ids {
            builder.suggest(format!("{prefix}{id}"));
        }
        return;
    }
    let has_colon = stripped.contains(':');
    for id in ids {
        if resource_matches_colon(stripped, id, has_colon) {
            builder.suggest(format!("{prefix}{id}"));
        }
    }
}
/// MinMaxBounds.Bounds.fromReader: `a`, `a..`, `..b` or `a..b`, each part
/// converted by `convert`.
///
/// Vanilla scans the whole run of number characters (`[0-9.-]`, Brigadier's
/// `isAllowedNumber`) first and only then splits it on `..`, so a second
/// `..` (`1..2..3`, `1....2`) is one malformed range reported empty at the
/// end of the run, never a valid `1..2`/`1..` prefix with the rest left
/// for the dispatcher to trip over. A part `convert` refuses (including
/// the empty run when the next character is not a number character) is
/// `argument.range.invalid` naming that part, also at the end of the run;
/// nothing rewinds.
fn read_bounds<T: Copy>(
    reader: &mut Reader,
    convert: impl Fn(&str) -> Option<T>,
) -> CmdResult<(Option<T>, Option<T>)> {
    if !reader.can_read() {
        return Err(CommandError::tr_at("argument.range.empty", &[], reader));
    }
    let start = reader.cursor;
    let bytes = reader.string.as_bytes();
    let mut end = start;
    while let Some(&b) = bytes.get(end) {
        if !(b.is_ascii_digit() || b == b'-' || b == b'.') {
            break;
        }
        end += 1;
    }
    reader.cursor = end;
    let text = &reader.string[start..end];
    let parse = |part: &str| -> CmdResult<T> {
        convert(part).ok_or_else(|| {
            CommandError::tr_at("argument.range.invalid", &[&part], reader)
        })
    };
    // `String.split("\\.\\.", -1)` without collecting its parts:
    // trailing empty parts are kept, so `1..` is an open end,
    // and a second `..` in the tail (`1..2..`) is the same
    // three-parts malformed range, reported empty.
    let Some((min, max)) = text.split_once("..") else {
        let value = parse(text)?;
        return Ok((Some(value), Some(value)));
    };
    if max.contains("..") {
        return Err(CommandError::tr_at("argument.range.empty", &[], reader));
    }
    let min = if min.is_empty() {
        None
    } else {
        Some(parse(min)?)
    };
    let max = if max.is_empty() {
        None
    } else {
        Some(parse(max)?)
    };
    if min.is_none() && max.is_none() {
        return Err(CommandError::tr_at("argument.range.empty", &[], reader));
    }
    Ok((min, max))
}
/// MinMaxBounds.Ints.fromReader.
pub(crate) fn read_int_bounds(reader: &mut Reader) -> CmdResult<IntRange> {
    let b = read_bounds(reader, java_parse_int)?;
    if let (Some(l), Some(h)) = b
        && l > h
    {
        return Err(CommandError::tr_at("argument.range.swapped", &[], reader));
    }
    Ok(b)
}
/// MinMaxBounds.Doubles.fromReader.
pub fn read_double_bounds(reader: &mut Reader) -> CmdResult<DoubleRange> {
    let b = read_bounds(reader, java_parse_double)?;
    if let (Some(l), Some(h)) = b
        && l > h
    {
        return Err(CommandError::tr_at("argument.range.swapped", &[], reader));
    }
    Ok(b)
}
/// MinMaxBounds.FloatDegrees.fromReader (no swap check).
pub fn read_float_bounds(reader: &mut Reader) -> CmdResult<(Option<f32>, Option<f32>)> {
    read_bounds(reader, parse_float_bound)
}
/// Java float parsing (`Float.parseFloat`) in a single IEEE-754 rounding over the
/// characters `read_bounds` admits (`[0-9.-]`).
fn parse_float_bound(s: &str) -> Option<f32> {
    let body = s.strip_prefix('-').unwrap_or(s);
    let mut chars = body.chars().peekable();
    let mut digits = 0;
    while chars.peek().is_some_and(char::is_ascii_digit) {
        chars.next();
        digits += 1;
    }
    if chars.peek() == Some(&'.') {
        chars.next();
        while chars.peek().is_some_and(char::is_ascii_digit) {
            chars.next();
            digits += 1;
        }
    }
    if digits == 0 || chars.next().is_some() {
        return None;
    }
    s.parse::<f32>().ok()
}
/// Java integer parsing (`Integer.parseInt`): single owner in
/// `horizon_core::text`, whose JDK semantics accept BMP decimal digits
/// the former ASCII-only copy here rejected (e.g. block-state property
/// values reaching `block::property_value`).
pub(crate) fn java_parse_int(s: &str) -> Option<i32> {
    horizon_core::text::parse_java_integer(s)
}
/// Java double parsing over the characters Brigadier's reader reads as a number.
pub fn java_parse_double(s: &str) -> Option<f64> {
    let t = horizon_core::java_character::trim(s);
    let body = t.strip_prefix(['-', '+']).unwrap_or(t);
    if body.is_empty() || body == "." {
        return None;
    }
    // `Double.parseDouble` allows a d/f suffix only on a numeric literal,
    // never on NaN/Infinity, so check those before stripping any suffix.
    if body == "NaN" {
        // Java: a sign on NaN stays NaN (`-NaN` is not negative infinity);
        // keep the sign bit, as `Double.parseDouble("-NaN")` does.
        return Some(if t.starts_with('-') {
            -f64::NAN
        } else {
            f64::NAN
        });
    }
    if body == "Infinity" {
        return Some(if t.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        });
    }
    // `Double.parseDouble` also takes a hexadecimal floating-point
    // literal (`0x1.8p1`); the decimal scan below rejected every one,
    // so a Bedrock token carrying it read as junk instead of its value.
    if body.len() >= 2 && body.as_bytes()[0] == b'0' && matches!(body.as_bytes()[1], b'x' | b'X') {
        return parse_java_hex_double(body, t.starts_with('-'));
    }
    let body = body.strip_suffix(['d', 'D', 'f', 'F']).unwrap_or(body);
    let bytes = body.as_bytes();
    let mut i = 0;
    let mut digits = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
        i += 1;
        if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
            i += 1;
        }
        let mut exp = 0usize;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
            exp += 1;
        }
        if exp == 0 {
            return None;
        }
    }
    if i < bytes.len() {
        return None;
    }
    let clean = t
        .trim_end_matches(['d', 'D', 'f', 'F'])
        .trim_start_matches('+');
    clean.parse::<f64>().ok()
}
/// The hexadecimal form of `Double.parseDouble` (see
/// [`parse_java_hex`]): 53-bit precision, subnormal quantum
/// 2^-1074.
fn parse_java_hex_double(body: &str, negative: bool) -> Option<f64> {
    parse_java_hex(body, negative, 53, -1074)
}

/// The hexadecimal form of `Float.parseFloat`: the exact value
/// rounded straight to 24-bit precision (subnormal quantum
/// 2^-149), never through the f64 first. The rounded result is
/// exact in f64, so the cast back to f32 loses nothing;
/// overflow is infinity, as the JDK's is.
fn parse_java_hex_float(body: &str, negative: bool) -> Option<f32> {
    parse_java_hex(body, negative, 24, -149).map(|value| value as f32)
}

/// A Java hexadecimal floating-point literal: `0x` significand
/// (hex digits with an optional point, at least one digit), a required
/// binary exponent (`p`/`P`, optional sign, decimal digits) and an
/// optional `d`/`f` suffix after the exponent. `body` carries no sign;
/// `negative` is the stripped one. Rounding is round-to-nearest-even
/// over the exact value at `precision` significand bits, subnormals
/// (quantum 2^`min_ulp_exp`) and overflow to infinity included,
/// as the JDK does.
fn parse_java_hex(body: &str, negative: bool, precision: i64, min_ulp_exp: i64) -> Option<f64> {
    let rest = &body[2..];
    let p = rest.find(['p', 'P'])?;
    let (significand, exponent) = (&rest[..p], &rest[p + 1..]);
    // Exponent: optional sign, decimal digits, optional type suffix.
    let (exp_negative, exponent) = match exponent.strip_prefix('-') {
        Some(e) => (true, e),
        None => (false, exponent.strip_prefix('+').unwrap_or(exponent)),
    };
    let exponent = exponent
        .strip_suffix(['d', 'D', 'f', 'F'])
        .unwrap_or(exponent);
    if exponent.is_empty() || !exponent.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Saturate far past the f64 range; the exact magnitude stops
    // mattering once the result is pinned to zero or infinity.
    let mut exp: i64 = 0;
    for b in exponent.bytes() {
        exp = (exp * 10 + i64::from(b - b'0')).min(1_000_000);
    }
    if exp_negative {
        exp = -exp;
    }
    // One scan of the significand, without materialising its
    // bits: the old port collected a `Vec<bool>` (four entries
    // per hex digit, allocated on every hexadecimal literal,
    // however long). Rounding never needs more than the first
    // `precision + 1` bits from the first set bit — `keep`
    // below is at most `precision`, so the kept mantissa and
    // the round bit both sit in that head — plus whether any
    // later bit is set (the sticky tail). A subnormal `keep`
    // smaller than `precision` reads its round/sticky bits
    // back out of the head, so one head serves every `keep`.
    let mut frac_digits: i64 = 0;
    let mut seen_point = false;
    let mut digits = 0usize;
    let mut head: u64 = 0;
    let mut sticky_tail = false;
    // Bits from the first set bit seen so far; `None` until it
    // appears (a zero significand never sets it).
    let mut bits_len: Option<usize> = None;
    for b in significand.bytes() {
        if b == b'.' {
            if seen_point {
                return None;
            }
            seen_point = true;
            continue;
        }
        let digit = (b as char).to_digit(16)?;
        digits += 1;
        if seen_point {
            frac_digits += 1;
        }
        let Some(seen) = bits_len else {
            if digit == 0 {
                continue;
            }
            // First set bit inside this digit: the head starts
            // there, not at the digit's top.
            let offset = digit.leading_zeros() as usize - 28;
            let mut seen = 0usize;
            for shift in (0..4 - offset).rev() {
                head = (head << 1) | u64::from(digit & (1 << shift) != 0);
                seen += 1;
            }
            bits_len = Some(seen);
            continue;
        };
        if seen > precision as usize {
            // Head full: this digit can only feed the sticky
            // tail, no per-bit work.
            sticky_tail |= digit != 0;
            bits_len = Some(seen + 4);
            continue;
        }
        for shift in (0..4).rev() {
            let rel = seen + (3 - shift);
            let bit = digit & (1 << shift) != 0;
            if rel <= precision as usize {
                head = (head << 1) | u64::from(bit);
            } else if bit {
                sticky_tail = true;
            }
        }
        bits_len = Some(seen + 4);
    }
    if digits == 0 {
        return None;
    }
    let Some(bits_len) = bits_len else {
        // A zero significand is a signed zero whatever the exponent.
        return Some(if negative { -0.0 } else { 0.0 });
    };
    // Value is in [2^e, 2^(e+1)); one ulp of the rounded result is
    // 2^ulp_exp (the subnormal quantum floors it at 2^min_ulp_exp).
    let e = bits_len as i64 - 1 + exp - 4 * frac_digits;
    let ulp_exp = (e - (precision - 1)).max(min_ulp_exp);
    let keep = e - ulp_exp + 1;
    if keep < 0 {
        // Below half the smallest subnormal.
        return Some(if negative { -0.0 } else { 0.0 });
    }
    let keep = keep as usize;
    let head_len = bits_len.min(precision as usize + 1);
    let mut mantissa: u64 = if head_len >= keep {
        head >> (head_len - keep)
    } else {
        // Significand ended before `keep` bits: pad with zeros,
        // as the materialised-bits form read past its end.
        head << (keep - head_len)
    };
    let round = keep < head_len && head >> (head_len - 1 - keep) & 1 == 1;
    let sticky = sticky_tail
        || (head_len > keep + 1 && head & ((1u64 << (head_len - keep - 1)) - 1) != 0);
    if round && (sticky || mantissa % 2 == 1) {
        mantissa += 1;
    }
    // `mantissa` is at most 2^precision and scaling by a power
    // of two is exact, so this product is the rounded value
    // (infinity on overflow). The exponent is split in two:
    // `2f64.powi(-1074)` at runtime is the reciprocal of an
    // overflowed power and underflows to zero, which silently
    // zeroed every subnormal result (`0x1p-1074` included);
    // each half stays in the normal range and both scalings
    // are exact.
    let half = ulp_exp / 2;
    let value = mantissa as f64 * 2f64.powi(half as i32) * 2f64.powi((ulp_exp - half) as i32);
    Some(if negative { -value } else { value })
}
fn parse_coord_int(reader: &mut Reader) -> CmdResult<Coord> {
    if reader.can_read() && reader.peek() == '^' {
        return Err(CommandError::tr_at("argument.pos.mixed", &[], reader));
    }
    if !reader.can_read() {
        return Err(CommandError::tr_at("argument.pos.missing.int", &[], reader));
    }
    let relative = reader.peek() == '~';
    if relative {
        reader.skip();
    }
    let value = if reader.can_read() && reader.peek() != ' ' {
        if relative {
            reader.read_double()?
        } else {
            f64::from(reader.read_int()?)
        }
    } else {
        0.0
    };
    Ok(Coord { relative, value })
}
fn parse_coord_double(reader: &mut Reader, center: bool) -> CmdResult<Coord> {
    if reader.can_read() && reader.peek() == '^' {
        return Err(CommandError::tr_at("argument.pos.mixed", &[], reader));
    }
    if !reader.can_read() {
        return Err(CommandError::tr_at(
            "argument.pos.missing.double",
            &[],
            reader,
        ));
    }
    let relative = reader.peek() == '~';
    if relative {
        reader.skip();
    }
    let start = reader.cursor;
    let mut value = if reader.can_read() && reader.peek() != ' ' {
        reader.read_double()?
    } else {
        0.0
    };
    let number = &reader.string[start..reader.cursor];
    if relative && number.is_empty() {
        return Ok(Coord {
            relative,
            value: 0.0,
        });
    }
    if !number.contains('.') && !relative && center {
        value += 0.5;
    }
    Ok(Coord { relative, value })
}
/// LocalCoordinates.parse / readDouble.
fn parse_local(reader: &mut Reader) -> CmdResult<Coordinates> {
    let start = reader.cursor;
    let mut v = [0.0; 3];
    for (i, slot) in v.iter_mut().enumerate() {
        if i > 0 {
            if !reader.can_read() || reader.peek() != ' ' {
                reader.cursor = start;
                return Err(CommandError::tr_at(
                    "argument.pos3d.incomplete",
                    &[],
                    reader,
                ));
            }
            reader.skip();
        }
        if !reader.can_read() {
            return Err(CommandError::tr_at(
                "argument.pos.missing.double",
                &[],
                reader,
            ));
        }
        if reader.peek() != '^' {
            reader.cursor = start;
            return Err(CommandError::tr_at("argument.pos.mixed", &[], reader));
        }
        reader.skip();
        *slot = if reader.can_read() && reader.peek() != ' ' {
            reader.read_double()?
        } else {
            0.0
        };
    }
    Ok(Coordinates::Local(v))
}
fn parse_world(reader: &mut Reader, block: bool, center: bool) -> CmdResult<Coordinates> {
    let start = reader.cursor;
    let mut c = [Coord {
        relative: false,
        value: 0.0,
    }; 3];
    for (i, slot) in c.iter_mut().enumerate() {
        if i > 0 {
            if !reader.can_read() || reader.peek() != ' ' {
                reader.cursor = start;
                return Err(CommandError::tr_at(
                    "argument.pos3d.incomplete",
                    &[],
                    reader,
                ));
            }
            reader.skip();
        }
        *slot = if block {
            parse_coord_int(reader)?
        } else {
            parse_coord_double(reader, center && i != 1)?
        };
    }
    Ok(Coordinates::World(c))
}
/// SharedSuggestionProvider.suggestCoordinates / suggest2DCoordinates: the
/// candidates `ty` parses completely. `relevant` arguments (block and column
/// positions) offer the targeted block (`getRelevantCoordinates`), the others
/// (`Vec3`, `Vec2`) the exact hit point (`getAbsoluteCoordinates`).
fn suggest_coordinates(
    builder: &mut SuggestionsBuilder,
    reg: &Registries,
    ty: &ArgType,
    relevant: bool,
) {
    // Borrowed, not cloned: `remaining` outlives the builder
    // borrow (`SuggestionsBuilder::remaining` returns the input's
    // own lifetime), the hit-point coordinates are borrowed from
    // `reg` instead of cloning their three `String`s, and the
    // `~`/`^` forms are static. Only a targeted block still
    // formats its three integers, into locals the borrowed
    // coordinates point at. The old form allocated the remaining
    // text plus a fresh `[String; 3]` on every completion
    // request, before knowing whether anything would be offered.
    let remaining = builder.remaining();
    let three = matches!(ty, ArgType::BlockPos | ArgType::Vec3 { .. });
    let block_coords;
    let coords: [&str; 3] = if remaining.starts_with('^') {
        ["^"; 3]
    } else if relevant {
        match reg.target_block {
            Some(t) => {
                block_coords = [t[0].to_string(), t[1].to_string(), t[2].to_string()];
                [&block_coords[0], &block_coords[1], &block_coords[2]]
            }
            None => ["~"; 3],
        }
    } else {
        match &reg.target_point {
            Some(p) => [&p[0], &p[1], &p[2]],
            None => ["~"; 3],
        }
    };
    let valid = |text: &str| {
        let mut r = Reader::new(text);
        ty.parse(&mut r, reg).is_ok()
    };
    // At most three candidates, held on the stack: the old
    // `Vec<String>` allocated (and cloned `x` into it) for a
    // list whose size is known here.
    let mut result: [Option<std::borrow::Cow<'_, str>>; 3] = [None, None, None];
    let mut count = 0;
    let [x, y, z] = coords;
    if remaining.is_empty() {
        let full = if three {
            format!("{x} {y} {z}")
        } else {
            format!("{x} {z}")
        };
        if valid(&full) {
            result[count] = Some(x.into());
            count += 1;
            if three {
                result[count] = Some(format!("{x} {y}").into());
                count += 1;
            }
            result[count] = Some(full.into());
            count += 1;
        }
    } else {
        // Java `String.split(" ")` fields, of which only the
        // first two and whether a third exists can matter here:
        // trailing empty fields are dropped, so trimming the
        // trailing spaces first gives the same fields (`1 2 `
        // is two fields, `1  2` three with an empty middle, an
        // all-spaces remainder none), without collecting them
        // into a `Vec` on every completion request.
        let trimmed = remaining.trim_end_matches(' ');
        let mut split = trimmed.split(' ');
        let fields = if trimmed.is_empty() {
            None
        } else {
            let first = split.next().expect("a non-empty remainder has a field");
            Some((first, split.next(), split.next().is_some()))
        };
        match (fields, three) {
            (Some((first, None, _)), true) => {
                let full = format!("{first} {y} {z}");
                if valid(&full) {
                    result[count] = Some(format!("{first} {y}").into());
                    count += 1;
                    result[count] = Some(full.into());
                    count += 1;
                }
            }
            (Some((first, Some(second), false)), true) => {
                let full = format!("{first} {second} {z}");
                if valid(&full) {
                    result[count] = Some(full.into());
                    count += 1;
                }
            }
            (Some((first, None, _)), false) => {
                let full = format!("{first} {z}");
                if valid(&full) {
                    result[count] = Some(full.into());
                    count += 1;
                }
            }
            _ => {}
        }
    }
    builder.suggest_matching(result[..count].iter().filter_map(|s| s.as_deref()));
}

pub(crate) const OPERATIONS: [&str; 9] = ["=", "+=", "-=", "*=", "/=", "%=", "<", ">", "><"];
/// NbtPathArgument.parse (validation; the path is kept as text).
fn parse_nbt_path(reader: &mut Reader) -> CmdResult<()> {
    let invalid = |r: &Reader| CommandError::tr_at("arguments.nbtpath.node.invalid", &[], r);
    let object_node = |reader: &mut Reader| -> CmdResult<()> {
        // No empty-name refusal here: an unquoted empty name is
        // already refused by the scan below, and a quoted empty
        // name (`""`) is a real compound key — merge can create
        // `{"":1}`, so the path to it must parse instead of
        // reporting the invalid-node error.
        if reader.can_read() && reader.peek() == '{' {
            super::snbt::parse_compound_argument(reader)?;
        }
        Ok(())
    };
    let mut first = true;
    while reader.can_read() && reader.peek() != ' ' {
        match reader.peek() {
            '"' | '\'' => {
                reader.read_string()?;
                object_node(reader)?;
            }
            '[' => {
                reader.skip();
                if !reader.can_read() {
                    // Brigadier's reader peek past the end (StringIndexOutOfBoundsException).
                    let len = reader.string.encode_utf16().count();
                    let message = format!("Index {len} out of bounds for length {len}");
                    return Err(CommandError::tr_at(
                        "command.exception",
                        &[&message],
                        reader,
                    ));
                }
                match reader.peek() {
                    '{' => {
                        super::snbt::parse_compound_argument(reader)?;
                        reader.expect(']')?;
                    }
                    ']' => reader.skip(),
                    _ => {
                        reader.read_int()?;
                        reader.expect(']')?;
                    }
                }
            }
            '{' => {
                if !first {
                    return Err(invalid(reader));
                }
                super::snbt::parse_compound_argument(reader)?;
            }
            _ => {
                let s = reader.cursor;
                while reader.can_read()
                    && !matches!(
                        reader.peek(),
                        ' ' | '"' | '\'' | '[' | ']' | '.' | '{' | '}'
                    )
                {
                    reader.skip();
                }
                if reader.cursor == s {
                    return Err(invalid(reader));
                }
                // The name itself is never read (only an attached
                // `{...}` match compound matters), so it is not
                // copied out of the reader on every path node.
                object_node(reader)?;
            }
        }
        first = false;
        if reader.can_read() {
            let next = reader.peek();
            if next != ' ' && next != '[' && next != '{' {
                reader.expect('.')?;
                // A dot must be followed by another node: `a.` (at the
                // end of the line or before the next argument) is the
                // invalid-node error, not a complete path `a` with the
                // dot silently consumed.
                if !reader.can_read() || reader.peek() == ' ' {
                    return Err(invalid(reader));
                }
            }
        }
    }
    // No node at all (empty input, or the next argument's space) is
    // likewise invalid, never an empty path that claims success.
    if first {
        return Err(invalid(reader));
    }
    Ok(())
}
/// The required fields of each particle type's options codec (declaration order).
fn particle_fields(id: &str) -> &'static [&'static str] {
    match id.strip_prefix("minecraft:").unwrap_or(id) {
        "block" | "block_marker" | "falling_dust" | "dust_pillar" | "block_crumble" => {
            &["block_state"]
        }
        "geyser" | "geyser_plume" => &["water_blocks"],
        "geyser_base" | "geyser_poof" => &["water_blocks", "burst_impulse_base"],
        "dust" => &["color", "scale"],
        "dust_color_transition" => &["from_color", "to_color", "scale"],
        "entity_effect" | "tinted_leaves" | "flash" => &["color"],
        "sculk_charge" => &["roll"],
        "item" => &["item"],
        "vibration" => &["destination", "arrival_in_ticks"],
        "trail" => &["target", "color", "duration"],
        "shriek" => &["delay"],
        _ => &[],
    }
}
/// The particle type's codec over the options (`RecordCodecBuilder` decodes
/// the fields last to first, and every field's error joins with `; `).
fn particle_options(id: &str, t: &horizon_core::nbt::Tag, reg: &Registries) -> Result<(), String> {
    use super::codec::{get, no_key, not_map};
    let horizon_core::nbt::Tag::Compound(map) = t else {
        return Err(not_map(t));
    };
    let checks = particle_value_checks(id);
    let mut errors: Vec<String> = Vec::new();
    for field in particle_fields(id).iter().rev() {
        let Some(value) = get(map, field) else {
            errors.push(no_key(field, t));
            continue;
        };
        // The option class's own codec: a value it refuses fails the argument
        // before the particle is made.
        if let Some((_, check)) = checks.iter().find(|(name, _)| name == field)
            && let Err(message) = check(value, reg)
        {
            errors.push(message);
        }
    }
    // Optional fields (`effect`/`instant_effect`/`dragon_breath`
    // have no required ones): absent is the codec's default and
    // parses, but a present value its codec refuses
    // (`effect{power:"x"}`, `dragon_breath{power:"x"}`) used to
    // pass unchecked because only required fields were walked,
    // so the argument claimed success on options the codec
    // rejects. Checked last to first like the required fields.
    for (field, check) in particle_optional_value_checks(id).iter().rev() {
        if let Some(value) = get(map, field)
            && let Err(message) = check(value, reg)
        {
            errors.push(message);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}
/// How one option field's codec reads its value.
type OptionCheck = fn(&Tag, &Registries) -> Result<(), String>;
/// The option fields whose codec validates the value (declaration order).
fn particle_value_checks(id: &str) -> &'static [(&'static str, OptionCheck)] {
    const SCALE: (&str, OptionCheck) = ("scale", scale_option);
    const ITEM: (&str, OptionCheck) = ("item", item_stack_option);
    const BLOCK_STATE: (&str, OptionCheck) = ("block_state", block_state_option);
    const NUMBER: OptionCheck = number_option;
    match id.strip_prefix("minecraft:").unwrap_or(id) {
        "block" | "block_marker" | "falling_dust" | "dust_pillar" | "block_crumble" => {
            &[BLOCK_STATE]
        }
        "dust" => &[("color", rgb_color_option), SCALE],
        "dust_color_transition" => &[
            ("from_color", rgb_color_option),
            ("to_color", rgb_color_option),
            SCALE,
        ],
        // `ColorParticleOption.CODEC` is the same
        // `ExtraCodecs.RGB_COLOR_CODEC` colour field as dust's:
        // these used to pass any value (`{color:"red"}`) unchecked
        // while dust refused it, so the argument claimed success
        // on options the codec rejects. Trail's colour is the
        // same codec again.
        "entity_effect" | "tinted_leaves" | "flash" => &[("color", rgb_color_option)],
        "item" => &[ITEM],
        // Plain `Codec.INT`/`Codec.FLOAT` scalar fields: present
        // but non-numeric values (`{delay:"x"}`) used to pass
        // unchecked, so the argument claimed success on options
        // the codec refuses. Target/destination fields keep
        // their own (not yet ported) codecs and stay unchecked
        // rather than guessed.
        "geyser" | "geyser_plume" => &[("water_blocks", NUMBER)],
        "geyser_base" | "geyser_poof" => {
            &[("water_blocks", NUMBER), ("burst_impulse_base", NUMBER)]
        }
        "sculk_charge" => &[("roll", NUMBER)],
        "shriek" => &[("delay", NUMBER)],
        "trail" => &[("color", rgb_color_option), ("duration", NUMBER)],
        "vibration" => &[("arrival_in_ticks", NUMBER)],
        _ => &[],
    }
}
/// The optional option fields whose codec validates a present
/// value (declaration order): `SpellParticleOption`
/// (`effect`/`instant_effect`) defaults `power` and `color`,
/// `DragonBreathParticleOption` defaults `power`, so none of
/// them belongs in [`particle_fields`] (which would refuse the
/// bare particle), but a present non-numeric `power` or
/// non-colour `color` is still the codec's error.
fn particle_optional_value_checks(id: &str) -> &'static [(&'static str, OptionCheck)] {
    match id.strip_prefix("minecraft:").unwrap_or(id) {
        "effect" | "instant_effect" => {
            &[("power", number_option), ("color", rgb_color_option)]
        }
        "dragon_breath" => &[("power", number_option)],
        _ => &[],
    }
}
/// `BlockParticleOption.CODEC`: `BlockState.CODEC`, either the record
/// form (`{id, properties?}`) or a bare block id string. The record
/// form used to be refused unconditionally (with a fabricated
/// `No key id` even when `id` was present) and any string at all was
/// accepted as a block id; both branches now validate the id (syntax,
/// plus the block registry when the caller supplied one, as the
/// particle type check above does) and a `properties` map of strings.
/// When the caller supplied the block's state definition
/// (`reg.blocks`), each property must also exist on that block with
/// an allowed value, as `BlockState.CODEC` decoding into the state
/// definition refuses an unknown property or value: a string map
/// alone used to let `{id:"minecraft:stone",properties:{facing:"north"}}`
/// and `{id:"minecraft:oak_log",properties:{axis:"w"}}` claim success
/// on a state the codec rejects. With no definition supplied (the
/// Bedrock gates' default `Registries`) only the string map is
/// checked, never a guessed definition.
fn block_state_option(t: &Tag, reg: &Registries) -> Result<(), String> {
    use super::codec::{either, get, no_key, not_map};
    let block_id = |value: &Tag| -> Result<String, String> {
        let Tag::String(raw) = value else {
            return Err("Not a string".into());
        };
        let raw = raw.to_string_lossy();
        let Some(id) = parse_identifier(&raw) else {
            return Err(format!("Not a valid resource location: {raw}"));
        };
        let known = reg.ids("minecraft:block");
        if (!reg.blocks.is_empty() && !reg.blocks.contains_key(&id))
            || (!known.is_empty() && !known.contains(&id))
        {
            return Err(format!(
                "Unknown registry key in ResourceKey[minecraft:root / minecraft:block]: {id}"
            ));
        }
        Ok(id)
    };
    match t {
        Tag::Compound(map) => {
            // Record branch first, bare-string branch second, as in
            // `item_stack_option`: a valid record is accepted, and a
            // refused one reports its own error, not a nested either.
            let record = match get(map, "id") {
                None => Err(no_key("id", t)),
                Some(id) => block_id(id).and_then(|id| {
                    // A nested closure so the early `return`s below
                    // refuse the record (and keep its either wrap)
                    // instead of leaving `block_state_option` bare.
                    let validate = || -> Result<(), String> {
                        match get(map, "properties") {
                            None => Ok(()),
                            Some(Tag::Compound(properties)) => {
                                // The properties codec is a string map
                                // first; then, when the caller supplied
                                // this block's state definition, every
                                // entry must name a property of the
                                // block with an allowed value.
                                let Some(definition) = reg.blocks.get(&id) else {
                                    return if properties
                                        .values()
                                        .all(|value| matches!(value, Tag::String(_)))
                                    {
                                        Ok(())
                                    } else {
                                        Err("Not a string".into())
                                    };
                                };
                                for (name, value) in properties {
                                    let Tag::String(value) = value else {
                                        return Err("Not a string".into());
                                    };
                                    let name = name.to_string_lossy();
                                    let value = value.to_string_lossy();
                                    match definition
                                        .iter()
                                        .find(|(property, _)| *property == name)
                                    {
                                        None => {
                                            return Err(format!(
                                                "Unknown property: {name} for block: {id}"
                                            ));
                                        }
                                        Some((_, allowed))
                                            if !allowed.contains(&value) =>
                                        {
                                            return Err(format!(
                                                "Invalid value: {value} for property: {name} for block: {id}"
                                            ));
                                        }
                                        Some(_) => {}
                                    }
                                }
                                Ok(())
                            }
                            Some(other) => Err(not_map(other)),
                        }
                    };
                    validate()
                }),
            };
            match record {
                Ok(()) => Ok(()),
                Err(first) => Err(either(first, "Not a string".into())),
            }
        }
        Tag::String(_) => match block_id(t) {
            Ok(_) => Ok(()),
            Err(second) => Err(either(not_map(t), second)),
        },
        _ => Err(either(not_map(t), "Not a string".into())),
    }
}
/// `Codec.FLOAT`'s value for an option (`getNumberValue().floatValue()`).
fn float_option(t: &Tag) -> Option<f32> {
    Some(match t {
        Tag::Byte(v) => f32::from(*v),
        Tag::Short(v) => f32::from(*v),
        Tag::Int(v) => *v as f32,
        Tag::Long(v) => *v as f32,
        Tag::Float(v) => f32::from_bits(*v),
        Tag::Double(v) => f64::from_bits(*v) as f32,
        _ => return None,
    })
}
/// `Codec.INT`'s value for an option (`getNumberValue().intValue()`).
fn int_option(t: &Tag) -> Option<i32> {
    Some(match t {
        Tag::Byte(v) => i32::from(*v),
        Tag::Short(v) => i32::from(*v),
        Tag::Int(v) => *v,
        Tag::Long(v) => *v as i32,
        Tag::Float(v) => f32::from_bits(*v) as i32,
        Tag::Double(v) => f64::from_bits(*v) as i32,
        _ => return None,
    })
}
/// A plain `Codec.INT`/`Codec.FLOAT` option field: any numeric
/// tag reads through `getNumberValue`, anything else is the
/// codec's `Not a number`.
fn number_option(t: &Tag, _reg: &Registries) -> Result<(), String> {
    if float_option(t).is_some() {
        Ok(())
    } else {
        Err("Not a number".into())
    }
}
/// `ScalableParticleOptionsBase.SCALE`.
fn scale_option(t: &Tag, _reg: &Registries) -> Result<(), String> {
    let Some(v) = float_option(t) else {
        return Err("Not a number".into());
    };
    if (0.01..=4.0).contains(&v) {
        Ok(())
    } else {
        Err(format!(
            "Value must be within range [0.01;4.0]: {}",
            horizon_core::java_number::float_to_string(v)
        ))
    }
}
/// `ExtraCodecs.RGB_COLOR_CODEC`: an int, or `VECTOR3F` (three floats).
fn rgb_color_option(t: &Tag, _reg: &Registries) -> Result<(), String> {
    use super::codec::{either, is_number, not_list};
    if is_number(t) {
        return Ok(());
    }
    let Tag::List(items) = t else {
        return Err(either("Not a number".into(), not_list(t)));
    };
    // Codec.FLOAT.listOf(): the elements that parse, and one error for each
    // that does not; then Util.fixedSize(list, 3).
    let bad = items.iter().filter(|i| !is_number(i)).count();
    let parsed = items.len() - bad;
    let mut message: Vec<String> = std::iter::repeat_n("Not a number".to_owned(), bad).collect();
    if parsed != 3 {
        message.push("Input is not a list of 3 elements".into());
        let message = message.join("; ");
        // fixedSize keeps the first three floats when it has them: that error
        // carries a value, so the alternative reports it alone.
        return Err(if parsed > 3 {
            message
        } else {
            either("Not a number".into(), message)
        });
    }
    if message.is_empty() {
        Ok(())
    } else {
        Err(message.join("; "))
    }
}
/// `Item.CODEC` (`BuiltInRegistries.ITEM.holderByNameCodec`, never air).
/// Registry membership is checked only when the caller supplied an
/// item registry, as in `block_state_option` above and the particle
/// type check in `ArgType::Particle`: the Bedrock production gates
/// parse with default `Registries` (no Java registry data), so an
/// unconditional membership check rejected every item particle
/// (`minecraft:item{item:"minecraft:stone"}`) while the block
/// particle beside it parsed. Id syntax and the never-air rule
/// apply either way.
fn item_option(t: &Tag, reg: &Registries) -> Result<(), String> {
    let Tag::String(raw) = t else {
        return Err("Not a string".into());
    };
    let raw = raw.to_string_lossy();
    let Some(id) = parse_identifier(&raw) else {
        return Err(format!("Not a valid resource location: {raw}"));
    };
    let known = reg.ids("minecraft:item");
    if !known.is_empty() && !known.contains(&id) {
        return Err(format!(
            "Unknown registry key in ResourceKey[minecraft:root / minecraft:item]: {id}"
        ));
    }
    if id == "minecraft:air" {
        return Err("Item must not be minecraft:air".into());
    }
    Ok(())
}
/// `ItemStackTemplate.CODEC`: `{id, count, components}` or a bare item id.
fn item_stack_option(t: &Tag, reg: &Registries) -> Result<(), String> {
    use super::codec::{either, get, no_key, not_map};
    let Tag::Compound(map) = t else {
        // Not a map, then Item.CODEC over the value itself.
        let first = not_map(t);
        return match item_option(t, reg) {
            Ok(()) => Ok(()),
            Err(second) => Err(either(first, second)),
        };
    };
    // The fields decode last to first, so `components`
    // (DataComponentPatch.CODEC, a map codec) reports before
    // `count` (ExtraCodecs.intRange(1, 99)), which reports before
    // `id` (Item.CODEC). `components` used to pass any value
    // unchecked, so `{id:"minecraft:stone",components:"x"}`
    // claimed success on a stack the codec refuses; only its
    // map-ness is checked here, the patch entries themselves
    // stay unchecked rather than guessed. The optional fields'
    // (`count`/`components`) errors keep the record's partial
    // value when `id` is sound: then the alternative reports
    // them alone, and an `id` failure joins both branches.
    let components_error = match get(map, "components") {
        None | Some(Tag::Compound(_)) => None,
        Some(other) => Some(not_map(other)),
    };
    let count_error = match get(map, "count") {
        None => None,
        Some(count) => match int_option(count) {
            Some(n) if (1..=99).contains(&n) => None,
            Some(n) => Some(format!("Value must be within range [1;99]: {n}")),
            None => Some("Not a number".to_owned()),
        },
    };
    let id_error = match get(map, "id") {
        None => Some(no_key("id", t)),
        Some(id) => item_option(id, reg).err(),
    };
    match (components_error, count_error, id_error) {
        (None, None, None) => Ok(()),
        (components, count, None) => {
            let errors: Vec<String> = components.into_iter().chain(count).collect();
            Err(errors.join("; "))
        }
        (components, count, id) => {
            let first: Vec<String> = components.into_iter().chain(count).chain(id).collect();
            let second = item_option(t, reg).expect_err("a compound is not an item id");
            Err(either(first.join("; "), second))
        }
    }
}
/// TimeArgument units.
fn time_unit(unit: &str) -> Option<i32> {
    match unit {
        "" | "t" => Some(1),
        "s" => Some(20),
        "d" => Some(24000),
        _ => None,
    }
}

impl ArgType {
    pub(crate) fn parse(&self, reader: &mut Reader, reg: &Registries) -> CmdResult<Arg> {
        let start = reader.cursor;
        Ok(match self {
            ArgType::Bool => Arg::Bool(reader.read_boolean()?),
            ArgType::Integer { min, max } => {
                let v = reader.read_int()?;
                if v < *min {
                    reader.cursor = start;
                    return Err(CommandError::tr_at(
                        "argument.integer.low",
                        &[min, &v],
                        reader,
                    ));
                }
                if v > *max {
                    reader.cursor = start;
                    return Err(CommandError::tr_at(
                        "argument.integer.big",
                        &[max, &v],
                        reader,
                    ));
                }
                Arg::Int(v)
            }
            ArgType::Float { min, max } => {
                let v = reader.read_float()?;
                if v < *min {
                    reader.cursor = start;
                    return Err(CommandError::tr_at(
                        "argument.float.low",
                        &[
                            &horizon_core::java_number::float_to_string(*min),
                            &horizon_core::java_number::float_to_string(v),
                        ],
                        reader,
                    ));
                }
                if v > *max {
                    reader.cursor = start;
                    return Err(CommandError::tr_at(
                        "argument.float.big",
                        &[
                            &horizon_core::java_number::float_to_string(*max),
                            &horizon_core::java_number::float_to_string(v),
                        ],
                        reader,
                    ));
                }
                Arg::Float(v)
            }
            ArgType::Double { min, max } => {
                let v = reader.read_double()?;
                if v < *min {
                    reader.cursor = start;
                    return Err(CommandError::tr_at(
                        "argument.double.low",
                        &[
                            &horizon_core::java_number::double_to_string(*min),
                            &horizon_core::java_number::double_to_string(v),
                        ],
                        reader,
                    ));
                }
                if v > *max {
                    reader.cursor = start;
                    return Err(CommandError::tr_at(
                        "argument.double.big",
                        &[
                            &horizon_core::java_number::double_to_string(*max),
                            &horizon_core::java_number::double_to_string(v),
                        ],
                        reader,
                    ));
                }
                Arg::Double(v)
            }
            ArgType::Word => Arg::Str(reader.read_unquoted_string().to_owned()),
            ArgType::Str => Arg::Str(reader.read_string()?),
            // ResourceLocationArgument: the longest run of identifier characters, canonicalised
            // to `namespace:path`; an upper-case or two-colon token is `argument.id.invalid`.
            ArgType::Identifier => Arg::Str(read_id(reader)?),
            ArgType::Greedy => {
                let s = reader.remaining().to_owned();
                reader.cursor = reader.string.len();
                Arg::Str(s)
            }
            ArgType::Message => {
                // MessageArgument.Message.parseText.
                let len = reader.remaining().encode_utf16().count();
                if len > 256 {
                    return Err(CommandError::tr("argument.message.too_long", &[&len, &256]));
                }
                let s = reader.remaining().to_owned();
                if reg.permission >= 2 {
                    while reader.can_read() {
                        if reader.peek() == '@' {
                            let at = reader.cursor;
                            if let Err(e) = super::selector::parse(reader, reg, true) {
                                let key = e.key.as_str();
                                if key != "argument.entity.selector.missing"
                                    && key != "argument.entity.selector.unknown"
                                {
                                    return Err(e);
                                }
                                reader.cursor = at + 1;
                            }
                        } else {
                            reader.skip();
                        }
                    }
                }
                reader.cursor = reader.string.len();
                Arg::Str(s)
            }
            ArgType::Entity { single, players } => {
                let s = super::selector::parse(reader, reg, reg.permission >= 2)?;
                // Vanilla rewinds to the very start of the input for these.
                if s.limit > 1 && *single {
                    reader.cursor = 0;
                    let key = if *players {
                        "argument.player.toomany"
                    } else {
                        "argument.entity.toomany"
                    };
                    return Err(CommandError::tr_at(key, &[], reader));
                }
                if s.include_entities && *players && !s.is_self() {
                    reader.cursor = 0;
                    return Err(CommandError::tr_at("argument.player.entities", &[], reader));
                }
                Arg::Entity(s)
            }
            ArgType::BlockPos => {
                if reader.can_read() && reader.peek() == '^' {
                    Arg::Coords(parse_local(reader)?)
                } else {
                    Arg::Coords(parse_world(reader, true, false)?)
                }
            }
            ArgType::Vec3 { center } => {
                if reader.can_read() && reader.peek() == '^' {
                    Arg::Coords(parse_local(reader)?)
                } else {
                    Arg::Coords(parse_world(reader, false, *center)?)
                }
            }
            ArgType::Rotation => {
                if !reader.can_read() {
                    return Err(CommandError::tr_at(
                        "argument.rotation.incomplete",
                        &[],
                        reader,
                    ));
                }
                let yaw = parse_coord_double(reader, false)?;
                if !reader.can_read() || reader.peek() != ' ' {
                    reader.cursor = start;
                    return Err(CommandError::tr_at(
                        "argument.rotation.incomplete",
                        &[],
                        reader,
                    ));
                }
                reader.skip();
                let pitch = parse_coord_double(reader, false)?;
                Arg::Coords(Coordinates::World([
                    yaw,
                    pitch,
                    Coord {
                        relative: true,
                        value: 0.0,
                    },
                ]))
            }
            ArgType::Angle => {
                if !reader.can_read() {
                    return Err(CommandError::tr_at(
                        "argument.angle.incomplete",
                        &[],
                        reader,
                    ));
                }
                let relative = reader.peek() == '~';
                if relative {
                    reader.skip();
                }
                let value = if reader.can_read() && reader.peek() != ' ' {
                    f64::from(reader.read_float()?)
                } else {
                    0.0
                };
                if value.is_nan() || value.is_infinite() {
                    return Err(CommandError::tr_at("argument.angle.invalid", &[], reader));
                }
                Arg::Angle(Coord { relative, value })
            }
            ArgType::Item => Arg::Item(super::item::parse_stack(reader, reg)?),
            ArgType::ItemPredicate => Arg::Item(super::item::parse_predicate(reader, reg)?),
            ArgType::BlockState => Arg::Block(super::block::parse(reader, reg, false)?),
            ArgType::BlockPredicate => Arg::Block(super::block::parse(reader, reg, true)?),
            ArgType::Resource(kind) => {
                // ResourceArgument: the element must exist.
                let id = read_identifier(reader)?;
                let registry = kind.registry();
                if !reg.ids(registry).contains(&id) {
                    return Err(CommandError::tr_at(
                        "argument.resource.not_found",
                        &[&id, &registry],
                        reader,
                    ));
                }
                Arg::Resource(id)
            }
            #[cfg(any(test, feature = "test-support"))]
            ArgType::Res(registry) => {
                let id = read_identifier(reader)?;
                if !reg.ids(registry).contains(&id) {
                    return Err(CommandError::tr_at(
                        "argument.resource.not_found",
                        &[&id, registry],
                        reader,
                    ));
                }
                Arg::Resource(id)
            }
            ArgType::ResKey(_) => Arg::Resource(read_identifier(reader)?),
            ArgType::ResOrTag(registry) | ArgType::ResOrTagKey(registry) => {
                let key_only = matches!(self, ArgType::ResOrTagKey(_));
                if reader.can_read() && reader.peek() == '#' {
                    let cursor = reader.cursor;
                    reader.skip();
                    let id = match read_identifier(reader) {
                        Ok(id) => id,
                        Err(e) => {
                            reader.cursor = cursor;
                            return Err(e);
                        }
                    };
                    if !key_only && !reg.tags(registry).contains(&id) {
                        let e = CommandError::tr_at(
                            "argument.resource_tag.not_found",
                            &[&id, registry],
                            reader,
                        );
                        reader.cursor = cursor;
                        return Err(e);
                    }
                    Arg::Resource(format!("#{id}"))
                } else {
                    let id = read_identifier(reader)?;
                    if !key_only && !reg.ids(registry).contains(&id) {
                        return Err(CommandError::tr_at(
                            "argument.resource.not_found",
                            &[&id, registry],
                            reader,
                        ));
                    }
                    Arg::Resource(id)
                }
            }
            ArgType::StrEnum(values, key) => {
                // StringRepresentableArgument (the error follows the word).
                let name = reader.read_unquoted_string();
                if !values.contains(&name) {
                    return Err(CommandError::tr_at(key, &[&name], reader));
                }
                Arg::Str(name.to_owned())
            }
            ArgType::ResourceSelector(registry) => {
                let start = reader.cursor;
                while reader.can_read() && {
                    let c = reader.peek();
                    is_id_char(c) || c == '*' || c == '?'
                } {
                    reader.skip();
                }
                // Borrowed when already namespaced, as in
                // `select_resources`: only a bare path allocates
                // its `minecraft:` form, and the owned `Arg`
                // string is made once, on success below.
                let raw = &reader.string[start..reader.cursor];
                let pattern: std::borrow::Cow<'_, str> = if raw.contains(':') {
                    raw.into()
                } else {
                    format!("minecraft:{raw}").into()
                };
                // Existence only: short-circuit on the first match
                // instead of collecting every matching id (a `*`
                // pattern over a whole registry) into a `Vec` just
                // to ask whether it is empty.
                if !reg
                    .ids(registry)
                    .iter()
                    .any(|id| wildcard_match(id, &pattern))
                {
                    return Err(CommandError::tr_at(
                        "argument.resource_selector.not_found",
                        &[&&*pattern, registry],
                        reader,
                    ));
                }
                Arg::Str(pattern.into_owned())
            }
            ArgType::HexColor => {
                let text = reader.read_unquoted_string();
                // Java `String.length` counts UTF-16 units and the
                // unquoted reader admits only BMP letters/digits, so
                // the length and the per-channel split are by char,
                // never by byte: a 3-byte token such as `éx` is two
                // chars (invalid length), and byte-chunking it used
                // to slice inside `é`, treat the pieces as empty and
                // silently resolve the colour to black.
                // Char boundaries on the stack, not a collected
                // `Vec<char>` plus a fresh `String` per channel:
                // the channels are slices of `text` itself.
                let mut bounds = [0usize; 6];
                let mut char_count = 0usize;
                for (byte, _) in text.char_indices() {
                    if char_count < bounds.len() {
                        bounds[char_count] = byte;
                    }
                    char_count += 1;
                }
                if !matches!(char_count, 3 | 6) {
                    return Err(CommandError::tr_at(
                        "argument.hexcolor.invalid",
                        &[&text],
                        reader,
                    ));
                }
                // The Java hexadecimal parse (s, begin, end, 16) per
                // channel, through the single owner in
                // `horizon_core::text` (JDK `parseInt(text, 16)`
                // digit semantics, non-ASCII digits included): a bad
                // digit escapes Brigadier as a dispatcher parse
                // exception. Parsing the whole token instead (with
                // a silent 0 on failure) turned a signed channel
                // such as `ff-100` into black while claiming
                // success.
                let width = char_count / 3;
                let mut rgb: i32 = 0;
                for channel in 0..3 {
                    let from = bounds[channel * width];
                    let to = if channel == 2 {
                        text.len()
                    } else {
                        bounds[(channel + 1) * width]
                    };
                    let c = &text[from..to];
                    let Some(value) =
                        horizon_core::text::parse_java_integer_radix(c, 16)
                    else {
                        let index = c
                            .chars()
                            .enumerate()
                            .position(|(i, ch)| {
                                !(i == 0 && matches!(ch, '+' | '-'))
                                    && horizon_core::java_character::char_digit(ch, 16)
                                        .is_none()
                            })
                            .unwrap_or(0);
                        let message = format!("Error at index {index} in: \"{c}\"");
                        return Err(CommandError::tr_at(
                            "command.exception",
                            &[&message],
                            reader,
                        ));
                    };
                    let value = if width == 1 { value * 17 } else { value };
                    rgb |= value << (16 - 8 * channel);
                }
                Arg::Int(rgb)
            }
            ArgType::Uuid => {
                // UuidArgument: the anchored pattern
                // `^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}`
                // must match at the cursor, and exactly those 36
                // characters are consumed. `UUID.fromString`
                // (`parse_java_uuid`) alone also accepts the short
                // and oversized-group spellings it masks
                // (`1-1-1-1-1`, a nine-digit first group), so
                // feeding it the longest `[-A-Fa-f0-9]` run claimed
                // success on tokens vanilla rejects as
                // `argument.uuid.invalid`, and rejected a canonical
                // UUID followed directly by a hex letter instead
                // of leaving that letter for the dispatcher.
                let rest = reader.remaining();
                let bytes = rest.as_bytes();
                let canonical = bytes.len() >= 36
                    && bytes[..36].iter().enumerate().all(|(i, b)| {
                        if matches!(i, 8 | 13 | 18 | 23) {
                            *b == b'-'
                        } else {
                            b.is_ascii_hexdigit()
                        }
                    });
                if canonical {
                    let text = rest[..36].to_owned();
                    reader.cursor += 36;
                    Arg::Str(text)
                } else {
                    return Err(CommandError::tr_at("argument.uuid.invalid", &[], reader));
                }
            }
            ArgType::GameProfile => {
                if reader.can_read() && reader.peek() == '@' {
                    let s = super::selector::parse(reader, reg, reg.permission >= 2)?;
                    if s.include_entities {
                        return Err(CommandError::tr_at("argument.player.entities", &[], reader));
                    }
                    Arg::Entity(s)
                } else {
                    while reader.can_read() && reader.peek() != ' ' {
                        reader.skip();
                    }
                    Arg::Str(reader.string[start..reader.cursor].to_owned())
                }
            }
            ArgType::Id(_) => Arg::Resource(read_id(reader)?),
            // DimensionArgument: checked when the command runs.
            ArgType::Dimension => Arg::Resource(read_id(reader)?),
            ArgType::Time { min } => {
                let v = reader.read_float()?;
                let unit = reader.read_unquoted_string();
                let Some(m) = time_unit(unit) else {
                    return Err(CommandError::tr_at(
                        "argument.time.invalid_unit",
                        &[],
                        reader,
                    ));
                };
                let ticks = horizon_core::jmath::round_f32(v * m as f32);
                if ticks < *min {
                    return Err(CommandError::tr_at(
                        "argument.time.tick_count_too_low",
                        &[min, &ticks],
                        reader,
                    ));
                }
                Arg::Int(ticks)
            }
            ArgType::GameMode => {
                let name = reader.read_unquoted_string();
                match GameMode::from_name(name) {
                    Some(m) => Arg::GameMode(m),
                    None => {
                        return Err(CommandError::tr_at(
                            "argument.gamemode.invalid",
                            &[&name],
                            reader,
                        ));
                    }
                }
            }
            ArgType::Nbt => {
                super::snbt::parse_compound_argument(reader)?;
                Arg::Str(reader.string[start..reader.cursor].to_owned())
            }
            ArgType::Component | ArgType::Style => {
                // CommandArgumentParser.withCodec: SNBT, then the codec (errors at the start).
                let tag = super::snbt::parse_tag_argument(reader)?;
                let (decoded, key) = if matches!(self, ArgType::Style) {
                    (
                        super::component::decode_style(&tag),
                        "argument.style.invalid",
                    )
                } else {
                    (super::component::decode(&tag), "argument.component.invalid")
                };
                if let Err(m) = decoded {
                    reader.cursor = start;
                    return Err(CommandError::tr_at(key, &[&m], reader));
                }
                let text = &reader.string[start..reader.cursor];
                match horizon_client_core::component::parse_snbt(text) {
                    Ok((v, _)) => Arg::Str(v.to_string()),
                    Err(_) => Arg::Str(text.to_owned()),
                }
            }
            ArgType::Swizzle => {
                let mut axes = String::new();
                while reader.can_read() && reader.peek() != ' ' {
                    let c = reader.read();
                    if !matches!(c, 'x' | 'y' | 'z') || axes.contains(c) {
                        return Err(CommandError::tr_at(
                            "arguments.swizzle.invalid",
                            &[],
                            reader,
                        ));
                    }
                    axes.push(c);
                }
                Arg::Str(axes)
            }
            ArgType::ScoreHolder { multiple } => {
                if reader.can_read() && reader.peek() == '@' {
                    let sel = super::selector::parse(reader, reg, reg.permission >= 2)?;
                    if !*multiple && sel.limit > 1 {
                        return Err(CommandError::tr_at("argument.entity.toomany", &[], reader));
                    }
                    Arg::ScoreHolder(ScoreHolderArg::Selector(sel))
                } else {
                    while reader.can_read() && reader.peek() != ' ' {
                        reader.skip();
                    }
                    let text = &reader.string[start..reader.cursor];
                    if text == "*" {
                        Arg::ScoreHolder(ScoreHolderArg::Wildcard)
                    } else {
                        Arg::ScoreHolder(ScoreHolderArg::Name(text.to_owned()))
                    }
                }
            }
            ArgType::Objective | ArgType::Team => {
                Arg::Str(reader.read_unquoted_string().to_owned())
            }
            ArgType::Criteria => {
                while reader.can_read() && reader.peek() != ' ' {
                    reader.skip();
                }
                let id = &reader.string[start..reader.cursor];
                // ObjectiveCriteria.byName: statistics resolve to their canonical name.
                match horizon_client_core::scoreboard::criteria_by_name(id, reg) {
                    Ok(Some(canonical)) => Arg::Str(canonical),
                    Ok(None) => {
                        reader.cursor = start;
                        return Err(CommandError::tr_at(
                            "argument.criteria.invalid",
                            &[&id],
                            reader,
                        ));
                    }
                    Err(_) => {
                        reader.cursor = start;
                        return Err(CommandError::tr_at(
                            "argument.criteria.invalid",
                            &[&id],
                            reader,
                        ));
                    }
                }
            }
            ArgType::ScoreboardSlot => {
                let name = reader.read_unquoted_string();
                if !display_slots_ref().iter().any(|slot| slot == name) {
                    return Err(CommandError::tr_at(
                        "argument.scoreboardDisplaySlot.invalid",
                        &[&name],
                        reader,
                    ));
                }
                Arg::Str(name.to_owned())
            }
            ArgType::Operation => {
                if !reader.can_read() {
                    return Err(CommandError::tr_at(
                        "arguments.operation.invalid",
                        &[],
                        reader,
                    ));
                }
                while reader.can_read() && reader.peek() != ' ' {
                    reader.skip();
                }
                let op = &reader.string[start..reader.cursor];
                if !OPERATIONS.contains(&op) {
                    return Err(CommandError::tr("arguments.operation.invalid", &[]));
                }
                Arg::Str(op.to_owned())
            }
            ArgType::TeamColor => {
                let name = reader.read_unquoted_string();
                if horizon_client_core::scoreboard::team_color_rgb(name).is_none() {
                    return Err(CommandError::tr_at(
                        "argument.color.invalid",
                        &[&name],
                        reader,
                    ));
                }
                Arg::Str(name.to_owned())
            }
            ArgType::IntRange => Arg::IntRange(read_int_bounds(reader)?),
            ArgType::FloatRange => Arg::DoubleRange(read_double_bounds(reader)?),
            ArgType::Name(_) => Arg::Str(reader.read_string()?),
            ArgType::Vec2 | ArgType::ColumnPos => {
                let block = matches!(self, ArgType::ColumnPos);
                let one = |reader: &mut Reader| {
                    if block {
                        parse_coord_int(reader)
                    } else {
                        // Vec2Argument.vec2(): integers are centred on the block.
                        parse_coord_double(reader, true)
                    }
                };
                let x = one(reader)?;
                if !reader.can_read() || reader.peek() != ' ' {
                    reader.cursor = start;
                    return Err(CommandError::tr_at(
                        "argument.pos2d.incomplete",
                        &[],
                        reader,
                    ));
                }
                reader.skip();
                let z = one(reader)?;
                Arg::Coords(Coordinates::World([
                    x,
                    Coord {
                        relative: true,
                        value: 0.0,
                    },
                    z,
                ]))
            }
            ArgType::Particle => {
                // ParticleArgument.readParticle: the type, then SNBT options
                // decoded by the type's codec (errors without context).
                let id = read_identifier(reader)?;
                let known = reg.ids("minecraft:particle_type");
                let exists = if known.is_empty() {
                    horizon_client_core::particle_type::ParticleType::from_name(&id).is_some()
                } else {
                    known.contains(&id)
                };
                if !exists {
                    return Err(CommandError::tr_at("particle.notFound", &[&id], reader));
                }
                let options = if reader.can_read() && reader.peek() == '{' {
                    super::snbt::parse_tag_argument(reader)?
                } else {
                    horizon_core::nbt::Tag::Compound(Default::default())
                };
                if let Err(m) = particle_options(&id, &options, reg) {
                    return Err(CommandError::tr("particle.invalidOptions", &[&m]));
                }
                Arg::Str(reader.string[start..reader.cursor].to_owned())
            }
            ArgType::Enum(words) => {
                let word = reader.read_unquoted_string();
                if !words.contains(&word) {
                    reader.cursor = start;
                    return Err(CommandError::tr_at("command.unknown.argument", &[], reader));
                }
                Arg::Str(word.to_owned())
            }
            ArgType::Function => {
                let tag = reader.can_read() && reader.peek() == '#';
                if tag {
                    reader.skip();
                }
                let id = read_id(reader)?;
                Arg::Resource(if tag { format!("#{id}") } else { id })
            }
            ArgType::Slots | ArgType::Slot => {
                // SlotRanges.read (the error is reported after the name).
                while reader.can_read() && reader.peek() != ' ' {
                    reader.skip();
                }
                let word = &reader.string[start..reader.cursor];
                let Some(size) = slot_range_size(word) else {
                    return Err(CommandError::tr_at("slot.unknown", &[&word], reader));
                };
                if matches!(self, ArgType::Slot) && size != 1 {
                    return Err(CommandError::tr_at(
                        "slot.only_single_allowed",
                        &[&word],
                        reader,
                    ));
                }
                Arg::Str(word.to_owned())
            }
            ArgType::SlotSource => {
                // SlotSourceArgument: a slot range name, else a slot source id or inline value.
                while reader.can_read() && reader.peek() != ' ' {
                    reader.skip();
                }
                let word = &reader.string[start..reader.cursor];
                if slot_range_size(word).is_some() {
                    Arg::Str(word.to_owned())
                } else {
                    reader.cursor = start;
                    super::codec::resource_or_id(reader, reg, "minecraft:slot_source")?;
                    Arg::Str(reader.string[start..reader.cursor].to_owned())
                }
            }
            ArgType::ResourceOrId(registry) => {
                super::codec::resource_or_id(reader, reg, registry)?;
                Arg::Resource(reader.string[start..reader.cursor].to_owned())
            }
            #[cfg(any(test, feature = "test-support"))]
            ArgType::ServerLootTable => {
                super::codec::resource_or_id_syntax(reader)?;
                Arg::Resource(reader.string[start..reader.cursor].to_owned())
            }
            ArgType::NbtPath => {
                parse_nbt_path(reader)?;
                Arg::Str(reader.string[start..reader.cursor].to_owned())
            }
            ArgType::NbtTag => {
                super::snbt::parse_tag_argument(reader)?;
                Arg::Str(reader.string[start..reader.cursor].to_owned())
            }
            ArgType::Anchor => {
                let name = reader.read_unquoted_string();
                match name {
                    "eyes" => Arg::Anchor(true),
                    "feet" => Arg::Anchor(false),
                    _ => {
                        reader.cursor = start;
                        return Err(CommandError::tr_at(
                            "argument.anchor.invalid",
                            &[&name],
                            reader,
                        ));
                    }
                }
            }
            #[cfg(any(test, feature = "test-support"))]
            ArgType::Custom(custom) => {
                let text = match custom.kind {
                    CustomArgumentKind::Word => reader.read_unquoted_string().to_owned(),
                    CustomArgumentKind::Greedy => {
                        let text = reader.remaining().to_owned();
                        reader.cursor = reader.string.len();
                        text
                    }
                    CustomArgumentKind::Token => {
                        let token = reader.read_token().to_owned();
                        if token.is_empty() {
                            return Err(CommandError::tr_at(
                                "parsing.expected",
                                &[&"a token"],
                                reader,
                            ));
                        }
                        token
                    }
                    CustomArgumentKind::Quotable => reader.read_string()?,
                    CustomArgumentKind::Id => {
                        read_identifier(reader)?;
                        reader.string[start..reader.cursor].to_owned()
                    }
                };
                match (custom.parse)(&text) {
                    Ok(value) => Arg::Custom {
                        kind: custom.id.clone(),
                        value,
                    },
                    Err(message) => {
                        reader.cursor = start;
                        return Err(CommandError::at(message, reader));
                    }
                }
            }
        })
    }
    pub(crate) fn suggest(
        &self,
        builder: &mut SuggestionsBuilder,
        reg: &Registries,
        context: &Context,
        _name: &str,
    ) {
        let _ = context;
        match self {
            ArgType::Bool => builder.suggest_matching(["true", "false"]),
            ArgType::Entity { players, .. } => {
                // EntityArgument.listSuggestions: the online player names,
                // then (unless players only) getSelectedEntities.
                // Borrowed from `reg`, not cloned into a fresh
                // `Vec<String>` on every completion request.
                let players = *players;
                super::selector::suggest(builder, reg, &|b| {
                    if players {
                        b.suggest_matching(reg.players.iter().map(String::as_str));
                    } else {
                        b.suggest_matching(
                            reg.players
                                .iter()
                                .chain(reg.selected_entities.iter())
                                .map(String::as_str),
                        );
                    }
                });
            }
            ArgType::BlockPos => suggest_coordinates(builder, reg, self, true),
            ArgType::Vec3 { .. } => suggest_coordinates(builder, reg, self, false),
            // RotationArgument and AngleArgument have no suggestions.
            ArgType::Rotation | ArgType::Angle => {}
            ArgType::Item => super::item::suggest_stack(builder, reg),
            ArgType::ItemPredicate => super::item::suggest_predicate(builder, reg),
            ArgType::BlockState => super::block::suggest(builder, reg, false),
            ArgType::BlockPredicate => super::block::suggest(builder, reg, true),
            ArgType::Resource(kind) => suggest_resources(builder, reg.ids(kind.registry()), ""),
            #[cfg(any(test, feature = "test-support"))]
            ArgType::Res(registry) | ArgType::ResKey(registry) => {
                // RecipeCommand filters its keys to learnable recipes.
                if *registry == "minecraft:recipe" && !reg.learnable_recipes.is_empty() {
                    suggest_resources(builder, &reg.learnable_recipes, "")
                } else {
                    suggest_resources(builder, reg.ids(registry), "")
                }
            }
            #[cfg(not(any(test, feature = "test-support")))]
            ArgType::ResKey(registry) => {
                if *registry == "minecraft:recipe" && !reg.learnable_recipes.is_empty() {
                    suggest_resources(builder, &reg.learnable_recipes, "")
                } else {
                    suggest_resources(builder, reg.ids(registry), "")
                }
            }
            ArgType::ResOrTag(registry) | ArgType::ResOrTagKey(registry) => {
                suggest_resources(builder, reg.tags(registry), "#");
                suggest_resources(builder, reg.ids(registry), "");
            }
            ArgType::StrEnum(values, _) => builder.suggest_matching(values.iter().copied()),
            ArgType::HexColor => builder.suggest_matching(["F00", "FF0000"]),
            ArgType::ResourceSelector(registry) => {
                suggest_resources(builder, reg.ids(registry), "")
            }
            ArgType::GameProfile => {
                super::selector::suggest(builder, reg, &|b| {
                    b.suggest_matching(reg.players.iter().map(String::as_str))
                });
            }
            ArgType::Id(list) => {
                // The named list is borrowed: cloning it (recipes,
                // sounds, advancements, ...) copied every id on
                // each completion request just to scan it once.
                let values: &[String] = match *list {
                    "storages" => &reg.storages,
                    "bossbars" => &reg.bossbars,
                    "schedules" => &reg.schedules,
                    "stopwatches" => &reg.stopwatches,
                    "recipes" => &reg.recipes,
                    "sounds" => &reg.sounds,
                    "damage_types" => &reg.damage_types,
                    "attributes" => &reg.attributes,
                    "loot_tables" => &reg.loot_tables,
                    "templates" => &reg.templates,
                    "random_sequences" => &reg.random_sequences,
                    "predicates" => &reg.predicates,
                    "item_modifiers" => &reg.item_modifiers,
                    "time_markers" => &reg.time_markers,
                    "advancements" => &reg.advancements,
                    _ => &[],
                };
                suggest_resources(builder, values, "");
            }
            ArgType::Dimension => {
                suggest_resources(builder, &reg.dimensions, "");
            }
            ArgType::Time { .. } => {
                let mut r = Reader::new(builder.remaining());
                if r.read_float().is_ok() {
                    let mut b = builder.offset(builder.start + r.cursor);
                    b.suggest_matching(["d", "s", "t", ""]);
                    builder.out.extend(b.out);
                }
            }
            ArgType::GameMode => builder.suggest_matching(GameMode::ALL.map(GameMode::name)),
            ArgType::ScoreHolder { .. } => {
                // ScoreHolderArgument.SUGGEST_SCORE_HOLDERS.
                super::selector::suggest(builder, reg, &|b| {
                    b.suggest_matching(reg.players.iter().map(String::as_str))
                });
            }
            ArgType::Objective => {
                builder.suggest_matching(reg.objectives.iter().map(String::as_str))
            }
            ArgType::Team => builder.suggest_matching(reg.teams.iter().map(String::as_str)),
            ArgType::Criteria => {
                // Streamed in the old list's exact order, but a
                // candidate is only built when it matches the
                // typed text: the list form formatted every
                // statistic name over every block/item/entity
                // (and `suggest_matching` lower-cased each one)
                // on every completion request, to offer the
                // handful that match.
                let lower = builder.remaining_lower();
                for name in horizon_client_core::scoreboard::CUSTOM_CRITERIA {
                    // The camelCase names (`deathCount`, ...)
                    // allocated a lower-cased copy on every
                    // completion request just to be matched;
                    // the pieces form folds ASCII case in
                    // place, with the same segment semantics.
                    // Already-lowercase (and any non-ASCII)
                    // names keep the borrowed direct match.
                    let matched = if name.is_ascii()
                        && name.bytes().any(|b| b.is_ascii_uppercase())
                    {
                        matches_sub_str_pieces(&lower, &[name], false)
                    } else {
                        matches_sub_str(&lower, &bedrock_lower(name))
                    };
                    if matched {
                        builder.suggest(name);
                    }
                }
                for color in horizon_client_core::scoreboard::team_colors() {
                    for prefix in ["teamkill.", "killedByTeam."] {
                        if matches_sub_str_pieces(&lower, &[prefix, color], false) {
                            builder.suggest(format!("{prefix}{color}"));
                        }
                    }
                }
                let mut offer_stat = |builder: &mut SuggestionsBuilder, ty: &str, key: &str| {
                    if matches_sub_str_pieces(&lower, &["minecraft.", ty, ":", key], true) {
                        builder.suggest(horizon_client_core::scoreboard::stat_criteria(ty, key));
                    }
                };
                for block in reg.blocks.keys() {
                    offer_stat(builder, "mined", block);
                }
                for ty in ["crafted", "used", "broken", "picked_up", "dropped"] {
                    for item in &reg.items {
                        offer_stat(builder, ty, item);
                    }
                }
                for ty in ["killed", "killed_by"] {
                    for entity in &reg.entity_types {
                        offer_stat(builder, ty, entity);
                    }
                }
                for stat in horizon_client_core::scoreboard::CUSTOM_STATS {
                    if matches_sub_str_pieces(
                        &lower,
                        &["minecraft.custom:minecraft.", stat],
                        false,
                    ) {
                        builder.suggest(format!("minecraft.custom:minecraft.{stat}"));
                    }
                }
            }
            ArgType::ScoreboardSlot => {
                builder.suggest_matching(display_slots_ref().iter().map(String::as_str));
            }
            ArgType::Operation => builder.suggest_matching(OPERATIONS),
            // RangeArgument.listSuggestions: while the typed text has
            // no `..` yet, offer it as either end of an open range;
            // once `..` is present there is nothing to complete.
            // (Brigadier's final Suggestions dedupes the two offers
            // when they coincide, e.g. remaining `` or `.`.)
            ArgType::IntRange | ArgType::FloatRange => {
                // The two offers are built while `remaining` is
                // borrowed; cloning it (and then `open_end`
                // again to compare) allocated twice per
                // completion for strings already owned here.
                let offers = {
                    let remaining = builder.remaining();
                    (!remaining.contains("..")).then(|| {
                        (
                            format!("{remaining}.."),
                            format!("..{remaining}"),
                        )
                    })
                };
                if let Some((open_end, open_start)) = offers {
                    let same = open_start == open_end;
                    builder.suggest(open_end);
                    if !same {
                        builder.suggest(open_start);
                    }
                }
            }
            ArgType::Enum(words) => builder.suggest_matching(words.iter().copied()),
            ArgType::Particle => {
                let known = reg.ids("minecraft:particle_type");
                if known.is_empty() {
                    suggest_resources(builder, particle_names_ref(), "");
                } else {
                    suggest_resources(builder, known, "");
                }
            }
            ArgType::Vec2 => suggest_coordinates(builder, reg, self, false),
            ArgType::ColumnPos => suggest_coordinates(builder, reg, self, true),
            ArgType::Name(list) => {
                let names: &[String] = match *list {
                    "datapacks_enabled" => &reg.datapacks_enabled,
                    _ => &reg.datapacks_disabled,
                };
                builder.suggest_matching(names.iter().map(String::as_str));
            }
            // FunctionArgument has no suggestions of its own (nodes add SUGGEST_FUNCTION).
            ArgType::Function => {}
            ArgType::Slots | ArgType::Slot => {
                if matches!(self, ArgType::Slots) {
                    builder.suggest_matching(
                        slot_ranges_ref().iter().map(|(n, _)| n.as_str()),
                    );
                } else {
                    builder.suggest_matching(
                        slot_ranges_ref()
                            .iter()
                            .filter(|(_, size)| *size == 1)
                            .map(|(n, _)| n.as_str()),
                    );
                }
            }
            ArgType::SlotSource => {
                let mut sub = builder.offset(builder.start);
                sub.suggest_matching(slot_ranges_ref().iter().map(|(n, _)| n.as_str()));
                builder.add(sub);
                suggest_resources(builder, reg.ids("minecraft:slot_source"), "");
            }
            ArgType::ResourceOrId(registry) => suggest_resources(builder, reg.ids(registry), ""),
            ArgType::TeamColor => {
                builder.suggest_matching(horizon_client_core::scoreboard::team_colors())
            }
            ArgType::Anchor => builder.suggest_matching(["eyes", "feet"]),
            // `NbtCompoundTagArgument.listSuggestions` is the same SNBT
            // grammar as `NbtTagArgument`'s, not silence: the compound
            // argument (`/data merge … {`, `/summon … {`) completes
            // through `snbt::suggest` like every other SNBT shape.
            ArgType::Component | ArgType::Style | ArgType::NbtTag | ArgType::Nbt => {
                super::snbt::suggest(builder)
            }
            #[cfg(any(test, feature = "test-support"))]
            ArgType::Swizzle | ArgType::Message | ArgType::ServerLootTable => {}
            #[cfg(not(any(test, feature = "test-support")))]
            ArgType::Swizzle | ArgType::Message => {}
            #[cfg(any(test, feature = "test-support"))]
            ArgType::Custom(custom) => {
                let prefix = builder.remaining().to_owned();
                for suggestion in (custom.suggest)(reg, &prefix) {
                    // A suggestion may replace only the tail of the text argument, from its
                    // offset: a completion for the token a greedy text is typing. One that
                    // starts past the typed text or inside a character is left out rather than
                    // panicking where the chat applies it (the game refuses it by name first).
                    let start = match suggestion.replace_start {
                        Some(offset)
                            if offset <= prefix.len() && prefix.is_char_boundary(offset) =>
                        {
                            builder.start + offset
                        }
                        Some(_) => continue,
                        None => builder.start,
                    };
                    match suggestion.tooltip {
                        Some(tooltip) => {
                            builder.suggest_at_tooltip(start, suggestion.text, tooltip)
                        }
                        None => builder.suggest_at(start, suggestion.text),
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_float_bounds_avoids_double_rounding() {
        // Strictly below the f32 midpoint 16777219.0 (between 16777218 and 16777220):
        // f64 rounds up to 16777219.0 and casting to f32 then ties-to-even up to 16777220.0,
        // whereas single-rounding Float.parseFloat lands on 16777218.0.
        let boundary = "16777218.9999999999";
        assert_eq!(
            java_parse_double(boundary).map(|v| v as f32),
            Some(16_777_220.0)
        );
        let mut reader = Reader::new(boundary);
        assert_eq!(
            read_float_bounds(&mut reader).unwrap(),
            (Some(16_777_218.0), Some(16_777_218.0))
        );
        // Reject malformed bound tokens that read_bounds can slice.
        assert_eq!(parse_float_bound("."), None);
        assert_eq!(parse_float_bound("-."), None);
        assert_eq!(parse_float_bound("1.2.3"), None);
    }

    #[test]
    fn read_bounds_scans_the_whole_run_before_splitting() {
        // Open and exact forms keep working, consuming the whole run.
        for (text, want) in [
            ("5", (Some(5), Some(5))),
            ("1..", (Some(1), None)),
            ("..5", (None, Some(5))),
            ("-3..5", (Some(-3), Some(5))),
            // `...5` splits as `` / `.5` for doubles; for ints `.5` is the
            // invalid part, so it is covered by the error cases below.
        ] {
            let mut reader = Reader::new(text);
            assert_eq!(read_int_bounds(&mut reader).unwrap(), want, "{text}");
            assert_eq!(reader.cursor, text.len(), "{text}");
        }
        let mut reader = Reader::new("...5");
        assert_eq!(
            read_double_bounds(&mut reader).unwrap(),
            (None, Some(0.5))
        );
        // A second `..` is one malformed range (empty), not a valid prefix
        // with junk left over; the error sits at the end of the run.
        for text in ["1..2..3", "1....2", "1..2..", "....5", ".."] {
            let mut reader = Reader::new(text);
            let e = read_int_bounds(&mut reader).unwrap_err();
            assert_eq!(e.key, "argument.range.empty", "{text}");
            assert_eq!(e.cursor, text.len(), "{text}");
            assert_eq!(reader.cursor, text.len(), "{text}");
        }
        // A part the converter refuses is range.invalid naming that part,
        // including the empty run before a non-number character.
        for text in ["1.5", "-", "]", ",5", "...5"] {
            let mut reader = Reader::new(text);
            let e = read_int_bounds(&mut reader).unwrap_err();
            assert_eq!(e.key, "argument.range.invalid", "{text}");
        }
        // The run stops at the first non-number character: `1..x` is the
        // open range `1..` with `x` left for the dispatcher.
        let mut reader = Reader::new("1..x");
        assert_eq!(read_int_bounds(&mut reader).unwrap(), (Some(1), None));
        assert_eq!(reader.cursor, 3);
        // Swapped int/double ranges report at the end of the run; float
        // degrees keep their no-swap-check tolerance.
        let mut reader = Reader::new("5..2");
        let e = read_int_bounds(&mut reader).unwrap_err();
        assert_eq!(e.key, "argument.range.swapped");
        assert_eq!(e.cursor, 4);
        let mut reader = Reader::new("10..-10");
        assert_eq!(
            read_float_bounds(&mut reader).unwrap(),
            (Some(10.0), Some(-10.0))
        );
    }

    #[test]
    fn java_parse_double_signed_nan_and_infinity() {
        for s in ["NaN", "+NaN", "-NaN"] {
            assert!(java_parse_double(s).is_some_and(f64::is_nan), "{s}");
        }
        assert!(java_parse_double("-NaN").is_some_and(f64::is_sign_negative));
        assert_eq!(java_parse_double("Infinity"), Some(f64::INFINITY));
        assert_eq!(java_parse_double("+Infinity"), Some(f64::INFINITY));
        assert_eq!(java_parse_double("-Infinity"), Some(f64::NEG_INFINITY));
        // No d/f suffix on the named values.
        assert_eq!(java_parse_double("-NaNd"), None);
        assert_eq!(java_parse_double("Infinityf"), None);
    }

    #[test]
    fn java_parse_double_hexadecimal_literals() {
        assert_eq!(java_parse_double("0x1.8p1"), Some(3.0));
        assert_eq!(java_parse_double("-0X.8p1"), Some(-1.0));
        assert_eq!(java_parse_double("+0x1p-2f"), Some(0.25));
        assert_eq!(java_parse_double("0x1.p1d"), Some(2.0));
        assert_eq!(java_parse_double("0x0p999999"), Some(0.0));
        assert_eq!(
            java_parse_double("-0x0.0p-999999").map(f64::to_bits),
            Some((-0.0f64).to_bits())
        );
        // Overflow to infinity, underflow through the subnormals.
        assert_eq!(java_parse_double("0x1p1024"), Some(f64::INFINITY));
        assert_eq!(
            java_parse_double("0x1p-1074"),
            Some(f64::from_bits(1))
        );
        // Half the smallest subnormal ties to even (zero); just above
        // it rounds up to that subnormal.
        assert_eq!(java_parse_double("0x1p-1075"), Some(0.0));
        assert_eq!(
            java_parse_double("0x1.0000000000001p-1075"),
            Some(f64::from_bits(1))
        );
        // Round-to-nearest-even at 53 bits: the exact midpoint between
        // 1.0 and its successor stays, one sticky bit above it goes up.
        assert_eq!(java_parse_double("0x1.00000000000008p0"), Some(1.0));
        assert_eq!(
            java_parse_double("0x1.00000000000008001p0"),
            Some(f64::from_bits(1.0f64.to_bits() + 1))
        );
        // The binary exponent is required and decimal; no suffix may
        // stand in for it, and a bare point has no digits.
        for s in ["0x1.8", "0x1p", "0x1p+", "0x1p1.5", "0x.p1", "0xp1", "0x1.8e1"] {
            assert_eq!(java_parse_double(s), None, "{s}");
        }
    }

    #[test]
    fn java_parse_hex_long_significand_rounds_from_head_and_sticky() {
        // The significand scan keeps only the first
        // `precision + 1` bits plus a sticky tail instead of
        // materialising every bit, so a significand far longer
        // than the head must round exactly as the short form:
        // an exact midpoint ties to even however many zeros
        // trail it, and one set bit hundreds of digits out
        // still breaks the tie upward.
        let zeros = "0".repeat(200);
        assert_eq!(
            java_parse_double(&format!("0x1.00000000000008{zeros}p0")),
            Some(1.0)
        );
        assert_eq!(
            java_parse_double(&format!("0x1.00000000000008{zeros}1p0")),
            Some(f64::from_bits(1.0f64.to_bits() + 1))
        );
        // Leading zeros before the first set bit (integer and
        // fraction side) and a long zero significand.
        assert_eq!(java_parse_double(&format!("0x{zeros}1p0")), Some(1.0));
        assert_eq!(
            java_parse_double(&format!("0x{zeros}0.8p1")),
            Some(1.0)
        );
        assert_eq!(
            java_parse_double(&format!("-0x0.{zeros}p999999")).map(f64::to_bits),
            Some((-0.0f64).to_bits())
        );
        // Subnormal `keep` far below the head size: half the
        // smallest subnormal ties to zero with only zeros
        // trailing, and a far sticky bit rounds it up.
        assert_eq!(
            java_parse_double(&format!("0x1.{zeros}p-1075")),
            Some(0.0)
        );
        assert_eq!(
            java_parse_double(&format!("0x1.{zeros}1p-1075")),
            Some(f64::from_bits(1))
        );
        // Validation still covers the whole significand: a bad
        // digit or a second point past the head is refused,
        // never skipped as sticky fodder.
        assert_eq!(
            java_parse_double(&format!("0x1.{zeros}gp0")),
            None
        );
        assert_eq!(
            java_parse_double(&format!("0x1.{zeros}0.0p0")),
            None
        );
        // Same head/sticky rounding at f32 precision through
        // the Bedrock float adapter: 1 + 2^-24 is the midpoint
        // above 1.0f32.
        assert_eq!(
            bedrock_float(&format!("0x1.000001{zeros}p0"), 0.0, 10.0),
            Some(1.0)
        );
        assert_eq!(
            bedrock_float(&format!("0x1.000001{zeros}1p0"), 0.0, 10.0),
            Some(1.0 + f32::EPSILON)
        );
    }

    #[test]
    fn bedrock_angle_absolute_relative_and_finite() {
        assert_eq!(bedrock_angle("90", 10.0), Some(90.0));
        assert_eq!(bedrock_angle("-45.5", 10.0), Some(-45.5));
        assert_eq!(bedrock_angle("~", 10.0), Some(10.0));
        assert_eq!(bedrock_angle("~15", 10.0), Some(25.0));
        assert_eq!(bedrock_angle("~-15", 10.0), Some(-5.0));
        // Bedrock float spellings Brigadier's reader cannot read.
        assert_eq!(bedrock_angle("+90", 0.0), Some(90.0));
        assert_eq!(bedrock_angle("1e2", 0.0), Some(100.0));
        assert_eq!(bedrock_angle("~1e1", 5.0), Some(15.0));
        // The other Java float spellings bedrock_float/bedrock_coord
        // accept: type suffix and hexadecimal literal.
        assert_eq!(bedrock_angle("90f", 0.0), Some(90.0));
        assert_eq!(bedrock_angle("~-45d", 10.0), Some(-35.0));
        assert_eq!(bedrock_angle("0x1p6", 0.0), Some(64.0));
        // One angle, one value, whatever the spelling: the plain
        // form single-rounds through `read_float`, so the exponent
        // and suffix forms must too, not double-round through f64
        // (which lands on 16777220.0 for this boundary value).
        for token in [
            "16777218.9999999999",
            "16777218.9999999999e0",
            "16777218.9999999999f",
            "+16777218.9999999999",
        ] {
            assert_eq!(bedrock_angle(token, 0.0), Some(16_777_218.0), "{token}");
        }
        assert_eq!(
            bedrock_angle("~16777218.9999999999e0", 0.0),
            Some(16_777_218.0)
        );
        // The hexadecimal spelling of a value just below that
        // same f32 midpoint (16777219) single-rounds the same
        // way; through the f64 it rounded up to the midpoint
        // and tied-to-even to 16777220.0. The exact midpoint
        // itself still ties to even.
        for token in [
            "0x1.000002fffffffcp24",
            "+0x1.000002fffffffcp24f",
            "~0x1.000002fffffffcp24",
        ] {
            assert_eq!(bedrock_angle(token, 0.0), Some(16_777_218.0), "{token}");
        }
        assert_eq!(bedrock_angle("0x1.000003p24", 0.0), Some(16_777_220.0));
        // Non-finite and junk never resolve to a rotation.
        for token in [
            "NaN", "+NaN", "~NaN", "Infinity", "+Infinity", "-Infinity", "1e999", "3.5e38",
            "", "abc", "~abc", "90x", "1e", "^90",
        ] {
            assert_eq!(bedrock_angle(token, 10.0), None, "{token}");
        }
    }

    #[test]
    fn bedrock_gamemode_full_names_and_bedrock_aliases() {
        for (token, want) in [
            ("survival", GameMode::Survival),
            ("Creative", GameMode::Creative),
            ("ADVENTURE", GameMode::Adventure),
            ("spectator", GameMode::Spectator),
            ("s", GameMode::Survival),
            ("C", GameMode::Creative),
            ("a", GameMode::Adventure),
            ("0", GameMode::Survival),
            ("3", GameMode::Spectator),
        ] {
            assert_eq!(bedrock_gamemode(token), Some(want), "{token}");
        }
        // No spectator short form, no trailing junk, no guessing.
        for token in ["sp", "creative!", "creative x", "4", ""] {
            assert_eq!(bedrock_gamemode(token), None, "{token}");
        }
    }

    #[test]
    fn bedrock_id_whole_token_any_case() {
        // Bare path gains the minecraft namespace; any case
        // canonicalises like the other Bedrock id paths.
        assert_eq!(bedrock_id("stone").as_deref(), Some("minecraft:stone"));
        assert_eq!(
            bedrock_id("Minecraft:Oak_Log").as_deref(),
            Some("minecraft:oak_log")
        );
        assert_eq!(
            bedrock_id("example:Thing").as_deref(),
            Some("example:thing")
        );
        // Tokeniser leftovers: surrounding space and quotes.
        assert_eq!(
            bedrock_id(" \"minecraft:stone\" ").as_deref(),
            Some("minecraft:stone")
        );
        // Trailing junk, empty path and empty token never resolve.
        for token in [
            "minecraft:stone!",
            "minecraft:stone x",
            "minecraft:",
            ":",
            "",
            "  ",
            "\"\"",
            // Unbalanced or doubled quotes are junk, not dressing.
            "\"minecraft:stone",
            "minecraft:stone\"",
            "\"\"minecraft:stone\"\"",
        ] {
            assert_eq!(bedrock_id(token), None, "{token}");
        }
    }

    #[test]
    fn bedrock_slot_single_and_indexed_types() {
        // Every single-slot Bedrock type resolves through the
        // slot_ranges table ArgType::Slot checks, armor.body
        // included; id must be exactly 0.
        for name in [
            "weapon.mainhand",
            "weapon.offhand",
            "armor.head",
            "armor.chest",
            "armor.legs",
            "armor.feet",
            "armor.body",
        ] {
            assert_eq!(
                bedrock_slot(&format!("slot.{name}"), 0),
                BedrockSlot::Name(name.to_owned()),
                "{name}"
            );
            assert_eq!(
                bedrock_slot(&format!("slot.{name}"), 1),
                BedrockSlot::InvalidId,
                "{name}"
            );
            assert_eq!(
                bedrock_slot(&format!("slot.{name}"), -1),
                BedrockSlot::InvalidId,
                "{name}"
            );
        }
        // Case-insensitive type; indexed ranges resolve through
        // the slot_ranges wildcard sizes, so out-of-range and
        // negative ids are InvalidId, never a fabricated Name.
        assert_eq!(
            bedrock_slot("SLOT.Armor.Body", 0),
            BedrockSlot::Name("armor.body".to_owned())
        );
        // Bare `slot.armor` is Bedrock's own horse-armour
        // spelling of that same body slot: it resolves to
        // `armor.body` (id 0 only), never `Unsupported` while
        // the spelled-out form resolves.
        assert_eq!(
            bedrock_slot("slot.armor", 0),
            BedrockSlot::Name("armor.body".to_owned())
        );
        assert_eq!(
            bedrock_slot("SLOT.ARMOR", 0),
            BedrockSlot::Name("armor.body".to_owned())
        );
        assert_eq!(bedrock_slot("slot.armor", 1), BedrockSlot::InvalidId);
        assert_eq!(
            bedrock_slot("slot.hotbar", 0),
            BedrockSlot::Name("hotbar.0".to_owned())
        );
        assert_eq!(
            bedrock_slot("slot.hotbar", 8),
            BedrockSlot::Name("hotbar.8".to_owned())
        );
        assert_eq!(
            bedrock_slot("SLOT.INVENTORY", 0),
            BedrockSlot::Name("inventory.0".to_owned())
        );
        assert_eq!(
            bedrock_slot("slot.inventory", 26),
            BedrockSlot::Name("inventory.26".to_owned())
        );
        for (ty, id) in [
            ("slot.hotbar", 9),
            ("slot.hotbar", -1),
            ("slot.inventory", 27),
            ("slot.inventory", -1),
            ("slot.inventory", i64::MAX),
            ("slot.hotbar", i64::MIN),
        ] {
            assert_eq!(bedrock_slot(ty, id), BedrockSlot::InvalidId, "{ty} {id}");
        }
        // Unsupported types stay unsupported, never guessed.
        for ty in ["slot.enderchest", "slot.saddle", "armor.body", "slot."] {
            assert_eq!(bedrock_slot(ty, 0), BedrockSlot::Unsupported, "{ty}");
        }
    }

    #[test]
    fn slot_ranges_table_is_built_once_and_shared() {
        // The immutable table is one shared allocation, not a fresh
        // ~165-`String` rebuild per parse/suggestion; the owned forms
        // are exact copies of it, in vanilla order.
        assert!(std::ptr::eq(slot_ranges_ref(), slot_ranges_ref()));
        let ranges = slot_ranges();
        assert_eq!(ranges.len(), 165);
        assert_eq!(ranges.as_slice(), slot_ranges_ref());
        assert_eq!(
            ranges.first().map(|(n, s)| (n.as_str(), *s)),
            Some(("contents", 1))
        );
        assert!(ranges.contains(&("container.*".to_owned(), 54)));
        assert!(ranges.contains(&("weapon.*".to_owned(), 2)));
        assert_eq!(
            ranges.last().map(|(n, s)| (n.as_str(), *s)),
            Some(("player.crafting.*", 4))
        );
        // Single-slot names are exactly the size-1 entries: no
        // wildcard/group name leaks in, and none repeats.
        let mut names = slot_names();
        assert_eq!(names.len(), 156);
        assert!(names.iter().all(|n| !n.ends_with('*')));
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 156);
        // The borrowed parse path still resolves groups for `Slots`
        // and rejects names outside the table.
        assert_eq!(bedrock_slots("hotbar.*").as_deref(), Some("hotbar.*"));
        assert_eq!(bedrock_slots("hotbar.9"), None);
    }

    #[test]
    fn slot_range_size_binary_search_matches_the_whole_table() {
        // The sorted-index lookup must agree with the table for
        // every entry (first, last and wildcard groups included),
        // not just the early names a linear scan reached cheaply.
        for (name, size) in slot_ranges_ref() {
            assert_eq!(slot_range_size(name), Some(*size), "{name}");
        }
        for unknown in ["", "hotbar.9", "container.54", "player.crafting.4", "weapon.**"] {
            assert_eq!(slot_range_size(unknown), None, "{unknown}");
            assert_eq!(bedrock_slots(unknown), None, "{unknown}");
        }
        // End-of-table names still resolve through the parse
        // paths: a group for `Slots`, refused for single `Slot`.
        assert_eq!(
            bedrock_slots("player.crafting.*").as_deref(),
            Some("player.crafting.*")
        );
        let mut reader = Reader::new("player.crafting.*");
        assert!(ArgType::Slot.parse(&mut reader, empty_registries()).is_err());
        let mut reader = Reader::new("player.crafting.3");
        assert!(matches!(
            ArgType::Slot.parse(&mut reader, empty_registries()),
            Ok(Arg::Str(slot)) if slot == "player.crafting.3"
        ));
    }

    #[test]
    fn block_state_option_record_and_bare_id_branches() {
        use horizon_core::nbt::Compound;
        let reg = Registries::default();
        let compound = |pairs: &[(&str, Tag)]| {
            Tag::Compound(
                pairs
                    .iter()
                    .map(|(k, v)| ((*k).into(), v.clone()))
                    .collect::<Compound>(),
            )
        };
        let text = |s: &str| Tag::String(s.into());
        // Bare id and the record form (with/without properties) parse.
        assert_eq!(block_state_option(&text("minecraft:stone"), &reg), Ok(()));
        assert_eq!(
            block_state_option(&compound(&[("id", text("minecraft:stone"))]), &reg),
            Ok(())
        );
        assert_eq!(
            block_state_option(
                &compound(&[
                    ("id", text("stone")),
                    ("properties", compound(&[("facing", text("north"))])),
                ]),
                &reg
            ),
            Ok(())
        );
        // A missing id names the record error once, not a nested either.
        let empty = compound(&[]);
        assert_eq!(
            block_state_option(&empty, &reg),
            Err(
                "Failed to parse either. First: No key id in MapLike[{}]; Second: Not a string"
                    .to_owned(),
            )
        );
        // Junk ids and non-string property values are refused.
        assert!(block_state_option(&text("Not A Block!"), &reg).is_err());
        assert!(block_state_option(
            &compound(&[("id", text("minecraft:stone")), ("properties", compound(&[("facing", Tag::Int(1))]))]),
            &reg
        )
        .is_err());
        assert!(block_state_option(&Tag::Int(1), &reg).is_err());
        // With the block's state definition supplied, properties
        // decode into it: a known property with an allowed value
        // parses, an unknown property (any property on a block
        // with none) and a disallowed value are refused instead
        // of passing as a mere string map.
        let mut defined = Registries::default();
        defined.blocks.insert(
            "minecraft:oak_log".into(),
            vec![(
                "axis".into(),
                vec!["x".into(), "y".into(), "z".into()],
            )],
        );
        defined.blocks.insert("minecraft:stone".into(), Vec::new());
        let record = |id: &str, property: &str, value: &str| {
            compound(&[
                ("id", text(id)),
                ("properties", compound(&[(property, text(value))])),
            ])
        };
        assert_eq!(
            block_state_option(&record("minecraft:oak_log", "axis", "y"), &defined),
            Ok(())
        );
        assert_eq!(
            block_state_option(&record("minecraft:oak_log", "axis", "w"), &defined),
            Err(
                "Failed to parse either. First: Invalid value: w for property: axis \
                 for block: minecraft:oak_log; Second: Not a string"
                    .to_owned(),
            )
        );
        assert_eq!(
            block_state_option(
                &record("minecraft:oak_log", "facing", "north"),
                &defined
            ),
            Err(
                "Failed to parse either. First: Unknown property: facing \
                 for block: minecraft:oak_log; Second: Not a string"
                    .to_owned(),
            )
        );
        assert!(
            block_state_option(&record("minecraft:stone", "facing", "north"), &defined)
                .is_err()
        );
    }

    #[test]
    fn normalize_canonicalises_case_and_namespace() {
        assert_eq!(normalize("STONE"), "minecraft:stone");
        assert_eq!(normalize("Minecraft:Oak_Log"), "minecraft:oak_log");
        assert_eq!(normalize(":STONE"), "minecraft:stone");
        assert_eq!(normalize("example:Stone"), "example:stone");
        // Already canonical: borrowed, unchanged.
        assert!(matches!(
            normalized("minecraft:stone"),
            std::borrow::Cow::Borrowed("minecraft:stone")
        ));
    }

    #[test]
    fn bedrock_numeric_adapters_bounds_fallback_and_finite() {
        // Brigadier spellings and Bedrock-only spellings resolve
        // through the one owner; bounds apply to both.
        assert_eq!(bedrock_int("5", 0, i32::MAX), Some(5));
        assert_eq!(bedrock_int("+5", 0, i32::MAX), Some(5));
        assert_eq!(bedrock_int("-5", 0, i32::MAX), None);
        assert_eq!(bedrock_int("5", 0, 4), None);
        assert_eq!(bedrock_int("+5", 0, 4), None);
        for token in ["", "5x", "5.0", "9999999999", " 5"] {
            assert_eq!(bedrock_int(token, i32::MIN, i32::MAX), None, "{token}");
        }
        assert_eq!(bedrock_float("1.5", f32::MIN, f32::MAX), Some(1.5));
        assert_eq!(bedrock_float("+1.5", f32::MIN, f32::MAX), Some(1.5));
        assert_eq!(bedrock_float("1e2", f32::MIN, f32::MAX), Some(100.0));
        assert_eq!(bedrock_float("2", 0.0, 1.0), None);
        assert_eq!(bedrock_double("-2.5", f64::MIN, f64::MAX), Some(-2.5));
        assert_eq!(bedrock_double("+2.5e1", 0.0, 100.0), Some(25.0));
        assert_eq!(bedrock_double("2.5", 0.0, 1.0), None);
        // Non-finite and junk never resolve, in either spelling.
        for token in ["NaN", "Infinity", "-Infinity", "1e999", "", "1.5x", "inf"] {
            assert_eq!(bedrock_float(token, f32::MIN, f32::MAX), None, "{token}");
            assert_eq!(bedrock_double(token, f64::MIN, f64::MAX), None, "{token}");
        }
        assert_eq!(bedrock_float("3.5e38", f32::MIN, f32::MAX), None);
        // One value, one f32, whatever the spelling: the plain
        // form single-rounds, so the exponent and `d`/`f`-suffix
        // forms must too, not double-round through f64 (which
        // lands on 16777220.0 for this boundary value).
        for token in [
            "16777218.9999999999",
            "16777218.9999999999e0",
            "16777218.9999999999f",
            "16777218.9999999999D",
            "+16777218.9999999999f",
        ] {
            assert_eq!(
                bedrock_float(token, f32::MIN, f32::MAX),
                Some(16_777_218.0),
                "{token}"
            );
        }
        // The hexadecimal spelling single-rounds too: a value
        // just below the f32 midpoint 16777219 is 16777218.0,
        // not the f64 midpoint tied-to-even to 16777220.0; the
        // exact midpoint ties to even, and the f32 subnormal
        // quantum (not the f64 one) floors the result.
        for token in ["0x1.000002fffffffcp24", "+0x1.000002fffffffcp24f"] {
            assert_eq!(
                bedrock_float(token, f32::MIN, f32::MAX),
                Some(16_777_218.0),
                "{token}"
            );
        }
        assert_eq!(
            bedrock_float("-0x1.000002fffffffcp24", f32::MIN, f32::MAX),
            Some(-16_777_218.0)
        );
        assert_eq!(
            bedrock_float("0x1.000003p24", f32::MIN, f32::MAX),
            Some(16_777_220.0)
        );
        assert_eq!(
            bedrock_float("0x1p-149", f32::MIN, f32::MAX),
            Some(f32::from_bits(1))
        );
        // Half the smallest f32 subnormal ties to even (zero);
        // just above it rounds up to that subnormal.
        assert_eq!(bedrock_float("0x1p-150", f32::MIN, f32::MAX), Some(0.0));
        assert_eq!(
            bedrock_float("0x1.000002p-150", f32::MIN, f32::MAX),
            Some(f32::from_bits(1))
        );
        assert_eq!(bedrock_float("0x1p128", f32::MIN, f32::MAX), None);
        // Whitespace inside/around the token is junk, never padding
        // the Java fallback trims away (as bedrock_int refuses " 5").
        for token in [" 1.5", "1.5 ", "1 .5", "\t1.5"] {
            assert_eq!(bedrock_float(token, f32::MIN, f32::MAX), None, "{token}");
            assert_eq!(bedrock_double(token, f64::MIN, f64::MAX), None, "{token}");
        }
        assert_eq!(bedrock_angle("~ 1e2", 0.0), None);
        assert_eq!(bedrock_angle("1e2 ", 0.0), None);
        // Item data: full u32 range, Bedrock `+` spelling, no junk.
        assert_eq!(bedrock_u32("0"), Some(0));
        assert_eq!(bedrock_u32("+5"), Some(5));
        assert_eq!(bedrock_u32("3000000000"), Some(3_000_000_000));
        assert_eq!(bedrock_u32("4294967295"), Some(u32::MAX));
        for token in ["-1", "4294967296", "junk", "1.5", "", " 5"] {
            assert_eq!(bedrock_u32(token), None, "{token}");
        }
    }

    #[test]
    fn bedrock_float_double_nan_bounds_refuse_every_spelling() {
        // No value lies in a range with a NaN bound. The plain
        // spelling takes the Brigadier path, whose `v < min` /
        // `v > max` checks are both false against NaN, while
        // `+1`/`1e0` take the Java fallback and its range check
        // refuses: the same value must not resolve by spelling.
        for token in ["1", "+1", "1e0", "1f"] {
            assert_eq!(bedrock_float(token, f32::NAN, f32::MAX), None, "{token}");
            assert_eq!(bedrock_float(token, f32::MIN, f32::NAN), None, "{token}");
            assert_eq!(bedrock_float(token, f32::NAN, f32::NAN), None, "{token}");
        }
        for token in ["1", "+1", "1e0", "1d"] {
            assert_eq!(bedrock_double(token, f64::NAN, f64::MAX), None, "{token}");
            assert_eq!(bedrock_double(token, f64::MIN, f64::NAN), None, "{token}");
            assert_eq!(bedrock_double(token, f64::NAN, f64::NAN), None, "{token}");
        }
        // Ordinary and infinite bounds still resolve both ways.
        assert_eq!(bedrock_float("1", 0.0, 2.0), Some(1.0));
        assert_eq!(bedrock_float("+1", f32::NEG_INFINITY, f32::INFINITY), Some(1.0));
        assert_eq!(bedrock_double("1", 0.0, 2.0), Some(1.0));
        assert_eq!(
            bedrock_double("+1", f64::NEG_INFINITY, f64::INFINITY),
            Some(1.0)
        );
    }

    #[test]
    fn bedrock_coord_and_int_range_whole_token() {
        assert_eq!(bedrock_coord("~2.5", 10.0), Some(12.5));
        assert_eq!(bedrock_coord("^", 10.0), Some(10.0));
        assert_eq!(bedrock_coord("-3", 10.0), Some(-3.0));
        for token in ["junk", "", "Infinity", "NaN", "~1e999", "1e300"] {
            assert_eq!(bedrock_coord(token, 0.0), None, "{token}");
        }
        // f64 plugin-position form: relative needs a finite base,
        // precision survives at world-border magnitude, finite
        // past-range values resolve for the caller's range error.
        assert_eq!(bedrock_coord_f64("~", Some(10.0)), Some(10.0));
        assert_eq!(bedrock_coord_f64("~-2.5", Some(10.0)), Some(7.5));
        assert_eq!(bedrock_coord_f64("~2", None), None);
        assert_eq!(bedrock_coord_f64("~2", Some(f64::NAN)), None);
        assert_eq!(
            bedrock_coord_f64("29999999.5", None),
            Some(29999999.5)
        );
        assert_eq!(bedrock_coord_f64("1e308", None), Some(1e308));
        for token in ["junk", "", "^2", "Infinity", "NaN", "~1e999"] {
            assert_eq!(
                bedrock_coord_f64(token, Some(0.0)),
                None,
                "{token}"
            );
        }
        // Checked form: the plugin caller reports these three
        // failures differently, so they stay distinct. Missing
        // base wins over a malformed rest (the caller's order);
        // a relative sum overflowing is non-finite, not junk.
        assert_eq!(
            bedrock_coord_f64_checked("~junk", None),
            BedrockCoordF64::MissingBase
        );
        assert_eq!(
            bedrock_coord_f64_checked("~junk", Some(0.0)),
            BedrockCoordF64::Invalid
        );
        assert_eq!(
            bedrock_coord_f64_checked("junk", None),
            BedrockCoordF64::Invalid
        );
        // Whitespace in the token is malformed, not trimmed padding.
        for token in [" 2", "2 ", "~ 2", "~2 "] {
            assert_eq!(
                bedrock_coord_f64_checked(token, Some(10.0)),
                BedrockCoordF64::Invalid,
                "{token}"
            );
            assert_eq!(bedrock_coord(token, 10.0), None, "{token}");
        }
        for token in ["Infinity", "-NaN", "1e999", "~Infinity"] {
            assert_eq!(
                bedrock_coord_f64_checked(token, Some(0.0)),
                BedrockCoordF64::NonFinite,
                "{token}"
            );
        }
        assert_eq!(
            bedrock_coord_f64_checked("~1.7e308", Some(1.7e308)),
            BedrockCoordF64::NonFinite
        );
        assert_eq!(
            bedrock_coord_f64_checked("0x1.8p1", None),
            BedrockCoordF64::Value(3.0)
        );
        assert_eq!(bedrock_int_range("5"), Some((Some(5), Some(5))));
        assert_eq!(bedrock_int_range("1.."), Some((Some(1), None)));
        assert_eq!(bedrock_int_range("..5"), Some((None, Some(5))));
        assert_eq!(bedrock_int_range(" 1..5 "), Some((Some(1), Some(5))));
        // Bounds spelled the way bedrock_int accepts (`+5`,
        // non-ASCII decimal digits) resolve in a range too;
        // Brigadier's `[0-9.-]` scan alone rejected every one.
        assert_eq!(bedrock_int_range("+5"), Some((Some(5), Some(5))));
        assert_eq!(bedrock_int_range("+1..+5"), Some((Some(1), Some(5))));
        assert_eq!(bedrock_int_range("..+5"), Some((None, Some(5))));
        assert_eq!(bedrock_int_range("+1.."), Some((Some(1), None)));
        assert_eq!(
            bedrock_int_range("٥..١٠"),
            Some((Some(5), Some(10)))
        );
        for spec in [
            "5..2", "..", "1..5junk", "", "junk", "+5..+2", "++5", "+1..5junk",
            "+1..+5..6", "+2147483648..", "1.5", "-..5",
        ] {
            assert_eq!(bedrock_int_range(spec), None, "{spec}");
        }
    }

    #[test]
    fn bedrock_coord_caret_matches_tilde_without_rewrite() {
        // `^` splits into the checked core's (relative, rest)
        // parts instead of allocating a rewritten `~…` string;
        // every spelling must resolve exactly as its `~` twin.
        for (caret, tilde) in [
            ("^", "~"),
            ("^2.5", "~2.5"),
            ("^-1", "~-1"),
            ("^0x1.8p1", "~0x1.8p1"),
        ] {
            assert_eq!(
                bedrock_coord(caret, 10.0),
                bedrock_coord(tilde, 10.0),
                "{caret}"
            );
        }
        assert_eq!(bedrock_coord("^2.5", 10.0), Some(12.5));
        for token in ["^^", "^~2", "^junk", "^ 2", "^Infinity", "^1e999"] {
            assert_eq!(bedrock_coord(token, 10.0), None, "{token}");
        }
        assert_eq!(bedrock_coord("^1", f32::NAN), None);
        assert_eq!(bedrock_coord("^1", f32::INFINITY), None);
        // The public f64 form still refuses `^`: only the f32
        // helper treats it as relative.
        assert_eq!(
            bedrock_coord_f64_checked("^2", Some(10.0)),
            BedrockCoordF64::Invalid
        );
    }

    #[test]
    fn bedrock_enum_criteria_slot_color_slots_and_suggest() {
        // Runtime enum: canonical spelling, any case, whole token.
        assert_eq!(
            bedrock_enum(&["pink", "blue"], "PINK").as_deref(),
            Some("pink")
        );
        assert_eq!(bedrock_enum(&["pink"], "pinkx"), None);
        assert_eq!(bedrock_enum(&[], "pink"), None);
        // Criteria/slot/colour/slots through their ArgTypes.
        assert_eq!(bedrock_criteria("dummy").as_deref(), Some("dummy"));
        assert_eq!(bedrock_criteria("TRIGGER").as_deref(), Some("trigger"));
        // CamelCase criteria keep their canonical spelling in
        // any case; a bogus team colour still fails validation.
        assert_eq!(
            bedrock_criteria("deathCount").as_deref(),
            Some("deathCount")
        );
        assert_eq!(
            bedrock_criteria("PLAYERKILLCOUNT").as_deref(),
            Some("playerKillCount")
        );
        assert_eq!(
            bedrock_criteria("totalKillCount").as_deref(),
            Some("totalKillCount")
        );
        assert_eq!(
            bedrock_criteria("killedByTeam.RED").as_deref(),
            Some("killedByTeam.red")
        );
        assert_eq!(bedrock_criteria("killedByTeam.bogus"), None);
        assert_eq!(bedrock_criteria("bogus"), None);
        assert_eq!(
            bedrock_scoreboard_slot("Sidebar").as_deref(),
            Some("sidebar")
        );
        // Bedrock `belowname` and Java `below_name` both
        // canonicalise to the Bedrock display-slot key the
        // caller stores; near-miss spellings do not.
        for token in ["belowname", "BelowName", "below_name", "BELOW_NAME"] {
            assert_eq!(
                bedrock_scoreboard_slot(token).as_deref(),
                Some("belowname"),
                "{token}"
            );
        }
        for token in ["belownamex", "below__name", "below-name", "bogus"] {
            assert_eq!(bedrock_scoreboard_slot(token), None, "{token}");
        }
        assert_eq!(bedrock_team_color("RED").as_deref(), Some("red"));
        assert_eq!(bedrock_team_color("boguscolor"), None);
        assert_eq!(bedrock_slots("hotbar.0").as_deref(), Some("hotbar.0"));
        assert_eq!(bedrock_slots("container.*").as_deref(), Some("container.*"));
        assert_eq!(bedrock_slots("hotbar.9"), None);
        assert_eq!(bedrock_slots("bogus"), None);
        // Resource suggestions: prefix of path or after a separator.
        let ids: Vec<String> = [
            "minecraft:gamemode",
            "minecraft:give",
            "minecraft:world_border",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        assert_eq!(
            bedrock_suggest_resources(&ids, "gamemod"),
            vec!["minecraft:gamemode".to_owned()]
        );
        // A part after a separator matches; a bare substring does not.
        assert_eq!(
            bedrock_suggest_resources(&ids, "border"),
            vec!["minecraft:world_border".to_owned()]
        );
        assert!(bedrock_suggest_resources(&ids, "mode").is_empty());
        assert!(bedrock_suggest_resources(&ids, "xyz").is_empty());
        // Enum/word suggestions (console tab-completion): prefix or
        // after-separator match, any case; the full word and a bare
        // substring do not re-suggest.
        assert_eq!(
            bedrock_suggest_enum(&["survival", "creative"], "cr"),
            vec!["creative".to_owned()]
        );
        assert_eq!(
            bedrock_suggest_enum(&["world_border"], "BORDER"),
            vec!["world_border".to_owned()]
        );
        assert!(bedrock_suggest_enum(&["creative"], "creative").is_empty());
        assert!(bedrock_suggest_enum(&["creative"], "eat").is_empty());
        let words: Vec<String> = ["help", "gamemode", "world_border"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        assert_eq!(
            bedrock_suggest_words(&words, "ga"),
            vec!["gamemode".to_owned()]
        );
        assert_eq!(
            bedrock_suggest_words(&words, "border"),
            vec!["world_border".to_owned()]
        );
        assert_eq!(bedrock_suggest_words(&words, "").len(), 3);
        assert!(bedrock_suggest_words(&words, "xyz").is_empty());
        // Plugin typed int/bool: i64 range, Java spellings, aliases.
        assert_eq!(bedrock_long("42"), Some(42));
        assert_eq!(bedrock_long("+42"), Some(42));
        assert_eq!(bedrock_long("-9223372036854775808"), Some(i64::MIN));
        assert_eq!(bedrock_long("9223372036854775807"), Some(i64::MAX));
        assert_eq!(bedrock_long("9223372036854775808"), None);
        assert_eq!(bedrock_long("4x"), None);
        assert_eq!(bedrock_long(""), None);
        assert_eq!(bedrock_bool_aliases("TRUE"), Some(true));
        assert_eq!(bedrock_bool_aliases("Yes"), Some(true));
        assert_eq!(bedrock_bool_aliases("1"), Some(true));
        assert_eq!(bedrock_bool_aliases("off"), Some(false));
        assert_eq!(bedrock_bool_aliases("0"), Some(false));
        assert_eq!(bedrock_bool_aliases("maybe"), None);
        assert_eq!(bedrock_bool("yes"), None);
        // Bossbar byte / transfer port / help page adapters.
        assert_eq!(bedrock_u8("0"), Some(0));
        assert_eq!(bedrock_u8("+255"), Some(255));
        assert_eq!(bedrock_u8("256"), None);
        assert_eq!(bedrock_u8("-1"), None);
        assert_eq!(bedrock_u8("1x"), None);
        assert_eq!(bedrock_u16("19132"), Some(19132));
        assert_eq!(bedrock_u16("+65535"), Some(65535));
        assert_eq!(bedrock_u16("65536"), None);
        assert_eq!(bedrock_u16("player"), None);
        assert_eq!(bedrock_usize("1"), Some(1));
        assert_eq!(bedrock_usize("+2"), Some(2));
        assert_eq!(bedrock_usize("3000000000"), Some(3_000_000_000));
        assert_eq!(bedrock_usize("-1"), None);
        assert_eq!(bedrock_usize("gamemode"), None);
        assert_eq!(bedrock_usize(""), None);
    }

    #[test]
    fn bedrock_arg_shares_empty_registries_and_borrows_lowercase() {
        // One shared empty Registries, not a fresh default per
        // token; an already-lowercase token is borrowed, only an
        // upper-case one allocates its lower-cased form.
        assert!(std::ptr::eq(empty_registries(), empty_registries()));
        assert!(matches!(
            bedrock_lower("hotbar.0"),
            std::borrow::Cow::Borrowed("hotbar.0")
        ));
        assert!(matches!(
            bedrock_lower("HotBar.0"),
            std::borrow::Cow::Owned(ref s) if s == "hotbar.0"
        ));
        // Behaviour through the adapters is unchanged in either
        // spelling, including the two direct empty-registries
        // callers (criteria fallback, enum suggestions).
        assert_eq!(bedrock_bool("true"), Some(true));
        assert_eq!(bedrock_bool("TRUE"), Some(true));
        assert_eq!(bedrock_slots("hotbar.0").as_deref(), Some("hotbar.0"));
        assert_eq!(bedrock_slots("HOTBAR.0").as_deref(), Some("hotbar.0"));
        assert_eq!(
            bedrock_criteria("deathCount").as_deref(),
            Some("deathCount")
        );
        assert_eq!(
            bedrock_suggest_enum(&["creative"], "CR"),
            vec!["creative".to_owned()]
        );
    }

    #[test]
    fn particle_scalar_option_fields_must_be_numbers() {
        use horizon_core::nbt::Compound;
        let reg = Registries::default();
        let compound = |pairs: &[(&str, Tag)]| {
            Tag::Compound(
                pairs
                    .iter()
                    .map(|(k, v)| ((*k).into(), v.clone()))
                    .collect::<Compound>(),
            )
        };
        let text = |s: &str| Tag::String(s.into());
        // Numeric scalars parse; a string where the codec reads a
        // number fails with the codec's own message.
        assert_eq!(
            particle_options("minecraft:shriek", &compound(&[("delay", Tag::Int(5))]), &reg),
            Ok(())
        );
        assert_eq!(
            particle_options(
                "minecraft:shriek",
                &compound(&[("delay", text("soon"))]),
                &reg
            ),
            Err("Not a number".to_owned())
        );
        assert_eq!(
            particle_options(
                "minecraft:geyser_base",
                &compound(&[
                    ("water_blocks", Tag::Int(3)),
                    ("burst_impulse_base", text("x")),
                ]),
                &reg
            ),
            Err("Not a number".to_owned())
        );
        assert_eq!(
            particle_options(
                "minecraft:sculk_charge",
                &compound(&[("roll", Tag::Float(0.5f32.to_bits()))]),
                &reg
            ),
            Ok(())
        );
        // ColorParticleOption/trail colour is dust's RGB codec:
        // an int or three floats parses, a string or a wrong-size
        // list fails instead of passing unchecked.
        for id in [
            "minecraft:entity_effect",
            "minecraft:tinted_leaves",
            "minecraft:flash",
        ] {
            assert_eq!(
                particle_options(id, &compound(&[("color", Tag::Int(0xff0000))]), &reg),
                Ok(()),
                "{id}"
            );
            assert!(
                particle_options(id, &compound(&[("color", text("red"))]), &reg).is_err(),
                "{id}"
            );
        }
        let trail = |color: Tag| {
            particle_options(
                "minecraft:trail",
                &compound(&[
                    ("target", Tag::List(vec![Tag::Int(0), Tag::Int(0), Tag::Int(0)])),
                    ("color", color),
                    ("duration", Tag::Int(20)),
                ]),
                &reg,
            )
        };
        assert_eq!(trail(Tag::Int(0)), Ok(()));
        assert!(trail(text("red")).is_err());
        // Optional fields default when absent (the bare particle
        // parses) and validate when present: a non-numeric
        // `power` or non-colour `color` on
        // `effect`/`instant_effect`/`dragon_breath` used to pass
        // unchecked because only required fields were walked.
        for id in [
            "minecraft:effect",
            "minecraft:instant_effect",
            "minecraft:dragon_breath",
        ] {
            assert_eq!(particle_options(id, &compound(&[]), &reg), Ok(()), "{id}");
            assert_eq!(
                particle_options(id, &compound(&[("power", text("x"))]), &reg),
                Err("Not a number".to_owned()),
                "{id}"
            );
        }
        assert_eq!(
            particle_options(
                "minecraft:dragon_breath",
                &compound(&[("power", Tag::Float(1.0f32.to_bits()))]),
                &reg
            ),
            Ok(())
        );
        for id in ["minecraft:effect", "minecraft:instant_effect"] {
            assert_eq!(
                particle_options(
                    id,
                    &compound(&[
                        ("power", Tag::Float(1.0f32.to_bits())),
                        (
                            "color",
                            Tag::List(vec![Tag::Int(1), Tag::Int(0), Tag::Int(0)]),
                        ),
                    ]),
                    &reg
                ),
                Ok(()),
                "{id}"
            );
            assert!(
                particle_options(id, &compound(&[("color", text("red"))]), &reg).is_err(),
                "{id}"
            );
            assert!(
                particle_options(
                    id,
                    &compound(&[("color", Tag::List(vec![Tag::Int(1), Tag::Int(0)]))]),
                    &reg
                )
                .is_err(),
                "{id}"
            );
        }
        // bedrock_coord still resolves ^ as relative through the
        // single f64 owner, and rejects non-finite results.
        assert_eq!(bedrock_coord("^2.5", 10.0), Some(12.5));
        assert_eq!(bedrock_coord("~", 10.0), Some(10.0));
        assert_eq!(bedrock_coord("1e300", 0.0), None);
        assert_eq!(bedrock_coord("~1", f32::NAN), None);
    }

    #[test]
    fn hex_color_channels_parse_per_channel_not_silent_black() {
        let reg = Registries::default();
        let parse = |text: &str| {
            let mut reader = Reader::new(text);
            ArgType::HexColor.parse(&mut reader, &reg)
        };
        assert_eq!(parse("f00"), Ok(Arg::Int(0xff_0000)));
        assert_eq!(parse("FF8000"), Ok(Arg::Int(0xff_8000)));
        // A signed channel resolves through its own Java parse
        // (`-1 << 8`), never a whole-token failure mapped to 0.
        assert_eq!(parse("ff-100"), Ok(Arg::Int(0xff_0000 | (-1 << 8))));
        // Non-ASCII Java hex digits resolve; a multibyte token is
        // measured in chars, so `éx` (3 bytes, 2 chars) is an
        // invalid length and `ééé` a bad digit, not black.
        assert_eq!(parse("ｆ00"), Ok(Arg::Int(0xff_0000)));
        // Channels are char-boundary slices of the token, so a
        // multibyte digit in a two-char channel (and in each
        // one-char channel) splits exactly as the collected
        // chars did, without copying either.
        assert_eq!(parse("ｆｆ8000"), Ok(Arg::Int(0xff_8000)));
        assert_eq!(parse("ｆｆ0"), Ok(Arg::Int(0xff_ff00)));
        assert_eq!(parse("ff-ｆ00"), Ok(Arg::Int(0xff_0000 | (-15 << 8))));
        assert_eq!(
            parse("éx").unwrap_err().key,
            "argument.hexcolor.invalid"
        );
        assert_eq!(parse("ééé").unwrap_err().key, "command.exception");
        assert_eq!(parse("ff0g00").unwrap_err().key, "command.exception");
    }

    #[test]
    fn nbt_path_requires_a_node_and_no_trailing_dot() {
        let reg = Registries::default();
        let parse = |text: &str| {
            let mut reader = Reader::new(text);
            let arg = ArgType::NbtPath.parse(&mut reader, &reg);
            (arg, reader.cursor)
        };
        // Ordinary paths still parse and stop at the next argument.
        for (text, used) in [
            ("a", 1),
            ("a.b[0]", 6),
            ("a.b rest", 3),
            ("[]", 2),
            ("{source:1b}", 11),
            ("\"a b\".c", 7),
            // A quoted empty name is a real compound key
            // (`{"":1}`), alone, after a dot, single-quoted,
            // and with a match compound; only the unquoted
            // empty name (empty input, below) is invalid.
            ("\"\"", 2),
            ("''", 2),
            ("a.\"\"", 4),
            ("\"\"{a:1}", 7),
        ] {
            let (arg, cursor) = parse(text);
            assert_eq!(arg, Ok(Arg::Str(text[..used].to_owned())), "{text}");
            assert_eq!(cursor, used, "{text}");
        }
        // Empty input and a trailing dot are the invalid-node
        // error, never an empty/`a` path claiming success.
        for text in ["", " rest", "a.", "a. rest", "a.b.", "[0].", "{a:1}."] {
            let (arg, _) = parse(text);
            assert_eq!(
                arg.unwrap_err().key,
                "arguments.nbtpath.node.invalid",
                "{text:?}"
            );
        }
    }

    #[test]
    fn uuid_argument_requires_the_canonical_pattern() {
        let reg = Registries::default();
        let parse = |text: &str| {
            let mut reader = Reader::new(text);
            let arg = ArgType::Uuid.parse(&mut reader, &reg);
            (arg, reader.cursor)
        };
        // The canonical 8-4-4-4-12 spelling parses, either case,
        // consuming exactly 36 characters: a following argument
        // (or junk the dispatcher must reject) is left in place.
        let canonical = "123e4567-e89b-12d3-a456-426614174000";
        for text in [
            canonical.to_owned(),
            canonical.to_ascii_uppercase(),
            format!("{canonical} rest"),
            format!("{canonical}a"),
        ] {
            let (arg, cursor) = parse(&text);
            assert_eq!(arg, Ok(Arg::Str(text[..36].to_owned())), "{text}");
            assert_eq!(cursor, 36, "{text}");
        }
        // `UUID.fromString` spellings the argument pattern does
        // not admit — short groups, an oversized group it would
        // mask, missing dashes — are the invalid-UUID error at
        // the start, never a parsed UUID claiming success.
        for text in [
            "1-1-1-1-1",
            "123456789-e89b-12d3-a456-426614174000",
            "123e4567e89b12d3a456426614174000",
            "123e4567-e89b-12d3-a456-42661417400",
            "123e4567-e89b-12d3-a456-42661417400g",
            "",
            "not-a-uuid",
        ] {
            let (arg, cursor) = parse(text);
            assert_eq!(arg.unwrap_err().key, "argument.uuid.invalid", "{text:?}");
            assert_eq!(cursor, 0, "{text:?}");
        }
    }

    #[test]
    fn particle_item_components_must_be_a_map() {
        use horizon_core::nbt::Compound;
        let mut reg = Registries::default();
        reg.by_registry.insert(
            "minecraft:item".into(),
            RegistryIds {
                ids: vec!["minecraft:stone".into()],
                tags: Vec::new(),
            },
        );
        let compound = |pairs: &[(&str, Tag)]| {
            Tag::Compound(
                pairs
                    .iter()
                    .map(|(k, v)| ((*k).into(), v.clone()))
                    .collect::<Compound>(),
            )
        };
        let text = |s: &str| Tag::String(s.into());
        let item = |pairs: &[(&str, Tag)]| {
            particle_options(
                "minecraft:item",
                &compound(&[("item", compound(pairs))]),
                &reg,
            )
        };
        // A components map (or none) parses; a non-map value is
        // the patch codec's `Not a map`, never unchecked success.
        assert_eq!(item(&[("id", text("minecraft:stone"))]), Ok(()));
        // No item registry supplied (the Bedrock gates' default
        // `Registries`): membership is not checked, as for block
        // particles, but id syntax and never-air still are.
        let no_registry = |id: &str| {
            particle_options(
                "minecraft:item",
                &compound(&[("item", compound(&[("id", text(id))]))]),
                &Registries::default(),
            )
        };
        assert_eq!(no_registry("minecraft:stone"), Ok(()));
        assert!(no_registry("minecraft:air").is_err());
        assert!(no_registry("Not An Id").is_err());
        assert_eq!(
            item(&[
                ("id", text("minecraft:stone")),
                ("components", compound(&[])),
            ]),
            Ok(())
        );
        assert_eq!(
            item(&[("id", text("minecraft:stone")), ("components", text("x"))]),
            Err("Not a map: \"x\"".to_owned())
        );
        assert!(
            item(&[
                ("id", text("minecraft:stone")),
                ("components", Tag::List(Vec::new())),
            ])
            .is_err()
        );
        // Fields decode last to first: the optional fields'
        // errors report alone (partial value kept), components
        // before count; an unsound id joins both either branches.
        assert_eq!(
            item(&[
                ("id", text("minecraft:stone")),
                ("count", Tag::Int(0)),
                ("components", text("x")),
            ]),
            Err("Not a map: \"x\"; Value must be within range [1;99]: 0".to_owned())
        );
        assert_eq!(
            item(&[("id", text("minecraft:not_an_item")), ("components", text("x"))]),
            Err(
                "Failed to parse either. First: Not a map: \"x\"; Unknown registry key in \
                 ResourceKey[minecraft:root / minecraft:item]: minecraft:not_an_item; \
                 Second: Not a string"
                    .to_owned()
            )
        );
    }

    #[test]
    fn range_arguments_suggest_open_ends_until_dot_dot_typed() {
        // RangeArgument.listSuggestions: `1` completes to the open
        // ranges `1..` and `..1`; once `..` is typed, silence.
        let reg = Registries::default();
        let context = Context {
            root: 0,
            nodes: Vec::new(),
            args: Vec::new(),
            command: None,
            range: (0, 0),
            child: None,
            literals: Vec::new(),
        };
        let suggest = |ty: &ArgType, remaining: &str| {
            let mut builder = SuggestionsBuilder::new(remaining, 0);
            ty.suggest(&mut builder, &reg, &context, "");
            builder
                .out
                .into_iter()
                .map(|s| s.text)
                .collect::<Vec<_>>()
        };
        for ty in [ArgType::IntRange, ArgType::FloatRange] {
            assert_eq!(suggest(&ty, "1"), ["1..", "..1"]);
            assert_eq!(suggest(&ty, "-2.5"), ["-2.5..", "..-2.5"]);
            assert_eq!(suggest(&ty, ""), [".."]);
            assert!(suggest(&ty, "1..").is_empty());
            assert!(suggest(&ty, "1..5").is_empty());
            assert!(suggest(&ty, "..5").is_empty());
        }
    }

    #[test]
    fn coordinate_suggestions_keep_java_split_fields_without_cloning() {
        // The borrowed/stack form offers exactly what the
        // cloning form did: Java `split(" ")` drops trailing
        // empty fields (`1 ` is one field, `1 2 ` two), an empty
        // middle field counts (`1  2` is three), and an
        // all-spaces remainder has no fields at all.
        let context = Context {
            root: 0,
            nodes: Vec::new(),
            args: Vec::new(),
            command: None,
            range: (0, 0),
            child: None,
            literals: Vec::new(),
        };
        let suggest = |ty: &ArgType, reg: &Registries, remaining: &str| {
            let mut builder = SuggestionsBuilder::new(remaining, 0);
            ty.suggest(&mut builder, reg, &context, "");
            builder
                .out
                .into_iter()
                .map(|s| s.text)
                .collect::<Vec<_>>()
        };
        let reg = Registries::default();
        assert_eq!(suggest(&ArgType::BlockPos, &reg, ""), ["~", "~ ~", "~ ~ ~"]);
        assert_eq!(suggest(&ArgType::BlockPos, &reg, "1"), ["1 ~", "1 ~ ~"]);
        assert_eq!(suggest(&ArgType::BlockPos, &reg, "1 "), ["1 ~", "1 ~ ~"]);
        assert_eq!(suggest(&ArgType::BlockPos, &reg, "1 2"), ["1 2 ~"]);
        assert_eq!(suggest(&ArgType::BlockPos, &reg, "1 2 "), ["1 2 ~"]);
        assert!(suggest(&ArgType::BlockPos, &reg, "1  2").is_empty());
        assert!(suggest(&ArgType::BlockPos, &reg, " ").is_empty());
        assert!(suggest(&ArgType::BlockPos, &reg, "  ").is_empty());
        assert_eq!(suggest(&ArgType::BlockPos, &reg, "^"), ["^ ^", "^ ^ ^"]);
        assert_eq!(suggest(&ArgType::Vec2, &reg, "1"), ["1 ~"]);
        assert_eq!(suggest(&ArgType::Vec2, &reg, "1 "), ["1 ~"]);
        assert!(suggest(&ArgType::Vec2, &reg, "1 2").is_empty());
        // A targeted block serves the relevant (block/column)
        // forms and the exact hit point the others, as before.
        let mut hit = Registries::default();
        hit.target_block = Some([-29, 73, 8]);
        hit.target_point = Some(["-28.77".into(), "73.28".into(), "8.00".into()]);
        assert_eq!(
            suggest(&ArgType::BlockPos, &hit, ""),
            ["-29", "-29 73", "-29 73 8"]
        );
        assert_eq!(suggest(&ArgType::ColumnPos, &hit, ""), ["-29", "-29 8"]);
        assert_eq!(
            suggest(&ArgType::Vec3 { center: false }, &hit, ""),
            ["-28.77", "-28.77 73.28", "-28.77 73.28 8.00"]
        );
        assert_eq!(suggest(&ArgType::Vec2, &hit, ""), ["-28.77", "-28.77 8.00"]);
    }

    #[test]
    fn criteria_suggestions_stream_in_the_old_order_without_building_every_name() {
        // The streamed form offers exactly what the built-list
        // form did, in the same order: custom criteria, team
        // colours, mined blocks, item statistics, entity
        // statistics, custom statistics — matched at the start
        // or after a `.`/`_`/`/`, any case, and a candidate
        // typed in full is not re-offered.
        let mut reg = Registries::default();
        reg.blocks.insert("minecraft:oak_log".into(), Vec::new());
        reg.blocks.insert("minecraft:stone".into(), Vec::new());
        reg.items = vec!["minecraft:iron_sword".into(), "minecraft:stone".into()];
        reg.entity_types = vec!["minecraft:skeleton".into(), "minecraft:zombie".into()];
        let context = Context {
            root: 0,
            nodes: Vec::new(),
            args: Vec::new(),
            command: None,
            range: (0, 0),
            child: None,
            literals: Vec::new(),
        };
        let suggest = |remaining: &str| {
            let mut builder = SuggestionsBuilder::new(remaining, 0);
            ArgType::Criteria.suggest(&mut builder, &reg, &context, "");
            builder
                .out
                .into_iter()
                .map(|s| s.text)
                .collect::<Vec<_>>()
        };
        assert_eq!(suggest("dum"), ["dummy"]);
        assert_eq!(suggest("death"), ["deathCount"]);
        assert_eq!(suggest("teamkill.r"), ["teamkill.red"]);
        assert_eq!(suggest("killedbyteam.r"), ["killedByTeam.red"]);
        assert_eq!(
            suggest("mined:minecraft.st"),
            ["minecraft.mined:minecraft.stone"]
        );
        // A path part matches every statistic over that item,
        // in statistic order; case does not matter.
        let stone = [
            "minecraft.mined:minecraft.stone",
            "minecraft.crafted:minecraft.stone",
            "minecraft.used:minecraft.stone",
            "minecraft.broken:minecraft.stone",
            "minecraft.picked_up:minecraft.stone",
            "minecraft.dropped:minecraft.stone",
        ];
        assert_eq!(suggest("stone"), stone);
        assert_eq!(suggest("STONE"), stone);
        // The `_` inside a statistic type starts a part too.
        assert_eq!(
            suggest("up:minecraft.ir"),
            ["minecraft.picked_up:minecraft.iron_sword"]
        );
        assert_eq!(
            suggest("killed_by:minecraft.zom"),
            ["minecraft.killed_by:minecraft.zombie"]
        );
        assert_eq!(
            suggest("custom:minecraft.ju"),
            ["minecraft.custom:minecraft.jump"]
        );
        assert_eq!(suggest("jump"), ["minecraft.custom:minecraft.jump"]);
        // A bare substring and an unknown prefix offer nothing,
        // and a fully typed candidate is not re-offered.
        assert!(suggest("tone").is_empty());
        assert!(suggest("zzz").is_empty());
        assert!(suggest("minecraft.mined:minecraft.stone").is_empty());
        // Empty text offers the whole list, custom criteria
        // first and custom statistics last.
        let all = suggest("");
        assert_eq!(
            all.len(),
            horizon_client_core::scoreboard::CUSTOM_CRITERIA.len()
                + 2 * horizon_client_core::scoreboard::team_colors().count()
                + reg.blocks.len()
                + 5 * reg.items.len()
                + 2 * reg.entity_types.len()
                + horizon_client_core::scoreboard::CUSTOM_STATS.len()
        );
        assert_eq!(all.first().map(String::as_str), Some("dummy"));
        assert_eq!(
            all.last().map(String::as_str),
            Some("minecraft.custom:minecraft.smithing_table")
        );
    }

    #[test]
    fn matches_sub_str_pieces_tests_each_segment_start_in_place() {
        // The single-scan form keeps `matches_sub_str` semantics
        // over the concatenated, lower-cased candidate: a match
        // begins only at the start or after a `.`/`_`/`/`, may
        // cross piece boundaries and separators inside the typed
        // text, and each segment start is independent — a match
        // beginning inside a longer partial match from an
        // earlier segment still counts.
        let stat = ["minecraft.", "mined", ":", "minecraft:stone"];
        assert!(matches_sub_str_pieces("stone", &stat, true));
        assert!(matches_sub_str_pieces("mined:minecraft.st", &stat, true));
        assert!(matches_sub_str_pieces("minecraft.mined", &stat, true));
        assert!(!matches_sub_str_pieces("tone", &stat, true));
        // `:` is not a segment separator, converted or not: the
        // namespace after it starts no segment of its own.
        assert!(!matches_sub_str_pieces("minecraft:stone", &stat, true));
        assert!(matches_sub_str_pieces(
            "ab.abx",
            &["ab.", "ab.", "abx"],
            false
        ));
        // A separator at either side of a piece boundary (or
        // carried over an empty piece) starts the next segment.
        assert!(matches_sub_str_pieces("stone", &["minecraft.", "stone"], false));
        assert!(matches_sub_str_pieces("stone", &["minecraft", ".stone"], false));
        assert!(matches_sub_str_pieces(
            "stone",
            &["minecraft.", "", "stone"],
            false
        ));
        assert!(matches_sub_str_pieces("a.b", &["a", ".b"], false));
        assert!(matches_sub_str_pieces("b/c", &["a_b", "/c"], false));
        // Only the last piece's `:` reads as `.` when asked.
        assert!(matches_sub_str_pieces(
            "stone",
            &["minecraft", ":stone"],
            true
        ));
        assert!(matches_sub_str_pieces(
            "minecraft.stone",
            &["minecraft", ":stone"],
            true
        ));
        assert!(!matches_sub_str_pieces(
            "stone",
            &["minecraft", ":stone"],
            false
        ));
        // Case folds on the candidate side only, and a bare
        // substring with no separator before it never matches.
        assert!(matches_sub_str_pieces("death", &["deathCount"], false));
        assert!(!matches_sub_str_pieces("count", &["deathCount"], false));
        // An empty prefix matches any candidate, the empty one
        // included; a longer prefix than the candidate cannot.
        assert!(matches_sub_str_pieces("", &stat, true));
        assert!(matches_sub_str_pieces("", &[], false));
        assert!(!matches_sub_str_pieces("a", &[], false));
        assert!(!matches_sub_str_pieces("stones", &["stone"], false));
        // A non-ASCII piece keeps the materialised Unicode
        // lower-casing, `:` conversion included.
        assert!(matches_sub_str_pieces("éclair", &["Éclair"], false));
        assert!(!matches_sub_str_pieces("clair", &["Éclair"], false));
        assert!(matches_sub_str_pieces(
            "stone",
            &["minecraft", ":stoneé"],
            true
        ));
    }

    #[test]
    fn suggest_resources_empty_and_long_text_keep_the_old_offers() {
        // The empty-text fast path and the hoisted colon test
        // offer exactly what per-id `resource_matches` did:
        // everything for empty text (or a bare `#`), the
        // namespace/path/segment matches otherwise, and
        // nothing once the typed text outgrows every id.
        let ids: Vec<String> = [
            "minecraft:stone",
            "minecraft:oak_stairs",
            "custom:stone_brick",
        ]
        .iter()
        .map(|id| (*id).to_owned())
        .collect();
        let offer = |remaining: &str, prefix: &str| {
            let mut builder = SuggestionsBuilder::new(remaining, 0);
            suggest_resources(&mut builder, ids.iter(), prefix);
            builder
                .out
                .into_iter()
                .map(|s| s.text)
                .collect::<Vec<_>>()
        };
        assert_eq!(offer("", ""), ids);
        assert_eq!(
            offer("", "#"),
            ["#minecraft:stone", "#minecraft:oak_stairs", "#custom:stone_brick"]
        );
        assert_eq!(
            offer("#", "#"),
            ["#minecraft:stone", "#minecraft:oak_stairs", "#custom:stone_brick"]
        );
        assert_eq!(
            offer("stone", ""),
            ["minecraft:stone", "custom:stone_brick"]
        );
        assert_eq!(
            offer("#stone", "#"),
            ["#minecraft:stone", "#custom:stone_brick"]
        );
        assert_eq!(offer("minecraft:st", ""), ["minecraft:stone"]);
        assert_eq!(offer("stairs", ""), ["minecraft:oak_stairs"]);
        assert!(offer("minecraft:stone_brick_wall_extra", "").is_empty());
        assert!(!matches_sub_str("stones", "stone"));
        assert!(matches_sub_str("", "stone"));
        assert!(resource_matches("", "minecraft:stone"));
        assert!(!resource_matches("minecraft:stonex", "minecraft:stone"));
    }

    #[test]
    fn wildcard_star_is_wildcard_over_literal_stars_and_suggest_borrows_lists() {
        // A pattern `*` matches any sequence, literal stars in
        // the text included; it is never consumed as a literal
        // just because the text character under it is also `*`.
        for (text, pattern, expected) in [
            ("**", "*", true),
            ("*a", "*", true),
            ("a*b", "a*", true),
            ("a*b", "a*b", true),
            ("*", "?*", true),
            ("**", "?", false),
            ("ab", "a*c", false),
            // The ASCII bytewise form backtracks the same way,
            // and `?` there is exactly one byte/character.
            ("aaab", "*aab", true),
            ("aaab", "*aac", false),
            ("abc", "a?c", true),
            ("ac", "a?c", false),
            ("", "*", true),
            ("", "?", false),
            // A non-ASCII side keeps the scalar form: `?` is
            // one Unicode scalar (`é` is two bytes), not a byte.
            ("é", "?", true),
            ("éé", "?", false),
            ("éx", "*x", true),
            ("éx", "?x", true),
        ] {
            assert_eq!(
                wildcard_match(text, pattern),
                expected,
                "{text:?} vs {pattern:?}"
            );
        }
        // Namespaced and bare selector patterns select the same
        // ids, and the parse existence check agrees either way.
        let mut reg = Registries::default();
        reg.by_registry.insert(
            "minecraft:item".into(),
            RegistryIds {
                ids: vec!["minecraft:stone".into(), "minecraft:oak_stairs".into()],
                tags: Vec::new(),
            },
        );
        let ids = reg.ids("minecraft:item").to_vec();
        assert_eq!(
            select_resources(&ids, "minecraft:*stairs")
                .into_iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["minecraft:oak_stairs"]
        );
        assert_eq!(
            select_resources(&ids, "*stairs")
                .into_iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["minecraft:oak_stairs"]
        );
        let parse_selector = |text: &str| {
            let mut reader = Reader::new(text);
            ArgType::ResourceSelector("minecraft:item").parse(&mut reader, &reg)
        };
        assert_eq!(
            parse_selector("*stairs"),
            Ok(Arg::Str("minecraft:*stairs".to_owned()))
        );
        // The already-namespaced spelling borrows its pattern
        // for the scan and still owns the same `Arg` string.
        assert_eq!(
            parse_selector("minecraft:*stairs"),
            Ok(Arg::Str("minecraft:*stairs".to_owned()))
        );
        assert_eq!(
            parse_selector("minecraft:zzz*").unwrap_err().key,
            "argument.resource_selector.not_found"
        );
        // Suggestion lists are borrowed from the registries now;
        // what they offer is unchanged.
        reg.players = vec!["Player".into()];
        reg.selected_entities = vec!["0b9c6a7e-3d1f-4a2b-9c8d-7e6f5a4b3c2d".into()];
        reg.storages = vec!["minecraft:storage_a".into(), "minecraft:other".into()];
        reg.dimensions = vec!["minecraft:overworld".into(), "minecraft:the_nether".into()];
        reg.datapacks_enabled = vec!["vanilla".into()];
        reg.datapacks_disabled = vec!["file/pack".into()];
        let context = Context {
            root: 0,
            nodes: Vec::new(),
            args: Vec::new(),
            command: None,
            range: (0, 0),
            child: None,
            literals: Vec::new(),
        };
        let suggest = |ty: &ArgType, remaining: &str| {
            let mut builder = SuggestionsBuilder::new(remaining, 0);
            ty.suggest(&mut builder, &reg, &context, "");
            builder
                .out
                .into_iter()
                .map(|s| s.text)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            suggest(&ArgType::Id("storages"), "minecraft:sto"),
            ["minecraft:storage_a"]
        );
        // Open-range offers keep their order and dedupe, built
        // without cloning the typed text or the first offer.
        for ty in [ArgType::IntRange, ArgType::FloatRange] {
            assert_eq!(suggest(&ty, "5"), ["5..", "..5"]);
            assert_eq!(suggest(&ty, ""), [".."]);
            assert!(suggest(&ty, "1..").is_empty());
        }
        assert_eq!(
            suggest(&ArgType::Dimension, "over"),
            ["minecraft:overworld"]
        );
        assert_eq!(
            suggest(&ArgType::Name("datapacks_enabled"), "va"),
            ["vanilla"]
        );
        assert_eq!(
            suggest(&ArgType::Name("datapacks_disabled"), "fi"),
            ["file/pack"]
        );
        let uuid = "0b9c6a7e-3d1f-4a2b-9c8d-7e6f5a4b3c2d".to_owned();
        assert!(
            suggest(
                &ArgType::Entity {
                    single: false,
                    players: false
                },
                "0b9"
            )
            .contains(&uuid)
        );
        assert!(
            !suggest(
                &ArgType::Entity {
                    single: false,
                    players: true
                },
                "0b9"
            )
            .contains(&uuid)
        );
        for ty in [
            ArgType::GameProfile,
            ArgType::ScoreHolder { multiple: true },
        ] {
            assert!(suggest(&ty, "Pl").contains(&"Player".to_owned()));
            assert!(!suggest(&ty, "0b9").contains(&uuid));
        }
        // The borrowed-lower-case adapters and `normalized`
        // resolve every spelling exactly as before.
        assert_eq!(bedrock_id("stone").as_deref(), Some("minecraft:stone"));
        assert_eq!(
            bedrock_id("Minecraft:Stone").as_deref(),
            Some("minecraft:stone")
        );
        assert_eq!(
            bedrock_slot("SLOT.HOTBAR", 2),
            BedrockSlot::Name("hotbar.2".to_owned())
        );
        assert_eq!(bedrock_bool_aliases("YES"), Some(true));
        assert_eq!(bedrock_bool_aliases("off"), Some(false));
        assert_eq!(bedrock_criteria("deathCount").as_deref(), Some("deathCount"));
        assert_eq!(normalize("STONE"), "minecraft:stone");
        assert_eq!(normalize(":Stone"), "minecraft:stone");
        assert_eq!(normalize("Example:Thing"), "example:thing");
        assert_eq!(normalize("minecraft:stone"), "minecraft:stone");
        // Range splitting without a collected parts `Vec` keeps
        // the malformed-second-`..` refusal.
        assert_eq!(bedrock_int_range("1....5"), None);
        assert_eq!(bedrock_int_range("+1..+5"), Some((Some(1), Some(5))));
    }

    #[test]
    fn static_suggestion_lists_are_built_once_and_shared() {
        // The cached display-slot and particle-name lists are
        // the same allocation on every call (built once, not
        // re-formatted per parse/completion), with exactly the
        // contents and order the fresh builders produced.
        assert!(std::ptr::eq(display_slots_ref(), display_slots_ref()));
        assert!(std::ptr::eq(particle_names_ref(), particle_names_ref()));
        assert_eq!(
            display_slots_ref(),
            horizon_client_core::scoreboard::display_slots().as_slice()
        );
        assert_eq!(
            particle_names_ref().len(),
            horizon_client_core::particle_type::ParticleType::ALL.len()
        );
        assert!(
            particle_names_ref()
                .iter()
                .all(|name| name.starts_with("minecraft:"))
        );
        // Parse membership and suggestions over the cached
        // lists resolve exactly as over the fresh ones.
        let reg = Registries::default();
        let context = Context {
            root: 0,
            nodes: Vec::new(),
            args: Vec::new(),
            command: None,
            range: (0, 0),
            child: None,
            literals: Vec::new(),
        };
        let suggest = |ty: &ArgType, remaining: &str| {
            let mut builder = SuggestionsBuilder::new(remaining, 0);
            ty.suggest(&mut builder, &reg, &context, "");
            builder
                .out
                .into_iter()
                .map(|s| s.text)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            suggest(&ArgType::ScoreboardSlot, "sidebar.team.r"),
            ["sidebar.team.red"]
        );
        assert_eq!(suggest(&ArgType::ScoreboardSlot, "bel"), ["below_name"]);
        // Empty registry: the particle fallback offers the
        // cached ids, first and last included.
        let particles = suggest(&ArgType::Particle, "");
        assert_eq!(particles.len(), particle_names_ref().len());
        assert_eq!(particles.first(), particle_names_ref().first());
        assert_eq!(particles.last(), particle_names_ref().last());
        let mut reader = Reader::new("sidebar.team.red");
        assert_eq!(
            ArgType::ScoreboardSlot.parse(&mut reader, &reg),
            Ok(Arg::Str("sidebar.team.red".to_owned()))
        );
        let mut reader = Reader::new("belowname");
        assert_eq!(
            ArgType::ScoreboardSlot
                .parse(&mut reader, &reg)
                .unwrap_err()
                .key,
            "argument.scoreboardDisplaySlot.invalid"
        );
    }
}
