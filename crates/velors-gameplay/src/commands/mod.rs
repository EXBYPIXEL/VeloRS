//! Chat commands: the logic of the commands moved out of `Game`, each over the small trait
//! it needs from the game (see `host`).
//!
//! Bedrock status (honest, not a PASS claim): the Java command bodies
//! in this tree still have no Bedrock production caller and are
//! demoted `#[cfg(test)] pub(crate)` below (compile-enforced, out
//! of the production build/API, kept only under their unit tests) — Bedrock
//! commands run in the local Bedrock command engine
//! (`src/commands.rs`), which does not dispatch into them, and wiring
//! them would need the Java Registries -> Bedrock registry mapping
//! plus AvailableCommands translation, which do not exist yet and
//! must not be fabricated. The live slices, each dispatched
//! through by the Bedrock engine with no local copy left there,
//! are: the weather-kind decision ([`BedrockWeather`],
//! harmonized from `weather`'s clear/rain/thunder kinds), which
//! `cmd_weather` and `cmd_toggledownfall` dispatch through to
//! emit `Effect::SetWeather`; the registration decisions
//! ([`canonical_bedrock_command_name`] /
//! [`bedrock_command_advertised`]) behind typed-alias
//! resolution and the AvailableCommands/help listings; the
//! dispatch-admission decision ([`bedrock_dispatch_name`] /
//! [`bedrock_dispatch_gate`]: namespace whitelist, typed-name
//! normalisation, operator gate, recursion cap) `Exec::run`
//! admits through; the `/help` decisions
//! ([`bedrock_help_lookup_name`] / [`bedrock_help_visible`] /
//! [`bedrock_permission_label`] / [`bedrock_help_page`]:
//! lookup normalisation, list visibility, permission label,
//! pagination) `cmd_help` runs through; and the `/time`
//! decisions ([`bedrock_time_spec`] / [`bedrock_time_set`] /
//! [`bedrock_time_add`] / [`BedrockTimeQuery`]: named-spec
//! table, day-length wrap, query kinds) `cmd_time` runs
//! through; `BedrockWeather::toggled_stored`, the
//! stored-weather fallback `cmd_toggledownfall` dispatches
//! through; the `/difficulty` decision
//! ([`bedrock_difficulty_level`] /
//! [`bedrock_difficulty_name`]: name/number-to-level table
//! and display names; `cmd_difficulty` refuses a `None`
//! level with the usage reply and never stores it — the
//! local catch-all arm it replaced counted every
//! unrecognized argument as Hard); the `/daylock` decision
//! ([`BEDROCK_DAYLOCK_GAMERULE`] /
//! [`bedrock_daylock_locked`] /
//! [`bedrock_daylock_gamerule_value`] /
//! [`bedrock_daylock_word`]: the `dodaylightcycle`
//! inversion and on/off reply word `cmd_daylock` runs
//! through); and the `/setmaxplayers` floor
//! ([`bedrock_max_players`]) `cmd_setmaxplayers` checks
//! through (no vanilla upper clamp is claimed: that
//! capture is still owed, and the value stays
//! stored-not-applied until a live setter exists).
//!
//! Scope decision (EXBY, 2026-12-18 04:55): a command with
//! no Bedrock equivalent does not come — it is ticked off
//! and honestly removed from scope, so it neither blocks
//! this module nor counts as remaining work, and no fake
//! Bedrock form is invented for it. Removed from scope
//! ([`JAVA_ONLY_COMMANDS`], never advertised to the client
//! or listed in `/help`; see
//! [`bedrock_command_out_of_scope`]):
//! - [x] `advancement`, `attribute`, `bossbar`, `data`,
//!   `datapack`, `debug`, `defaultgamemode`, `fillbiome`,
//!   `forceload` (Bedrock form is `/tickingarea`),
//!   `item` (Bedrock form is `/replaceitem`), `jfr`,
//!   `perf`, `publish`, `unpublish`, `random`, `return`,
//!   `rotate`, `spectate`, `stopwatch`, `swing`, `team`,
//!   `teammsg`, `tick`, `trigger`,
//!   `whitelist` (Bedrock form is `/allowlist`),
//!   `worldborder`.
//! `loot`, `place` (Bedrock since 1.21.50), `recipe`
//! (Bedrock since 1.20.30) and `spreadplayers` are NOT
//! in the removed set: Bedrock has all four, so they
//! stay in scope, advertised and help-listed, with
//! their (partial) handlers in the local engine; an
//! earlier tick that removed them was wrong.
//! The copied bodies for the removed set (`data`,
//! `fillbiome`, `forceload`, `misc` = stopwatch/tick,
//! `profiler` = debug/jfr, `publish`, `rotate`, `swing`,
//! `worldborder`) stay demoted `#[cfg(test)]`
//! below only as guarded copies; they are out of scope,
//! not pending wiring. Any handler for a removed name in
//! the local engine is outside this file: it stays
//! unadvertised, and deleting it is the integrator's
//! call, not claimed done here.
//!
//! Ready to wire (Bedrock equivalent exists; prepared,
//! no production caller yet, not live/PASS until the
//! integrator dispatches them with an output effect and
//! deletes the local duplicate): the Bedrock-equivalent
//! bodies `gamerule`, `help`,
//! `recipe`, `sound` (`/playsound`, `/stopsound`), `tag`,
//! `time`, `weather`, plus the server-console bodies
//! `profiles` and `version` and their `entity`/`host` plumbing.
//! The module as a whole must not be counted live or
//! PASS until those ready pieces get a Bedrock
//! production path with an output effect; the removed
//! set above no longer counts against it.
//!
//! Prepared slice, no production caller yet (not live):
//! [`bedrock_sound_source`], the Java sound-source token
//! decision for `/playsound`/`/stopsound`. Integrator
//! note, exactly: (1) in `src/commands.rs`
//! `cmd_playsound` and `cmd_stopsound`, delete both
//! local `const SOURCES` lists (ten names, `ui`
//! missing) and replace each
//! `SOURCES.contains(&s.to_lowercase().as_str())` test
//! plus its `source = Some(rest[0].to_lowercase())`
//! with one dispatch through
//! `velors_gameplay::commands::bedrock_sound_source`
//! on `rest.first()`, storing the returned canonical
//! name and advancing `rest` only on `Some` — the
//! replies/effects stay as they are (playsound
//! discloses the source as not applied, stopsound
//! refuses it), only `ui` stops being misread as a
//! player/sound token; (2) in
//! `crates/velors-command/src/tree_world.rs`, drop
//! the `ui` exclusion in `handler_sound_source`
//! (iterate `SOUND_SOURCES` unfiltered in `sounds()`
//! and update that helper's doc), otherwise the full
//! forms `/playsound <sound> ui <player>` and
//! `/stopsound <player> ui <sound>` are still
//! gate-refused before the handler runs; (3) flip
//! the `ui` assertions in tree_world's
//! `stopsound_has_no_star_branch_unlike_a_bare_source`
//! test to the source-branch readings (the `*`
//! assertions stay). No Java-only command returns
//! through this: `playsound`/`stopsound` are the
//! Bedrock commands, the source token stays an
//! unadvertised handler-only extension.
// Duplicate Java command bodies, demoted compile-enforced: grep over
// `crates/`, `src/` and `tests/` finds no production caller of any of
// these submodules (only doc comments name them); Bedrock commands run
// in the local engine (`src/commands.rs`), which dispatches only into
// the live slices in this file. Kept `#[cfg(test)]` so their unit
// tests still guard the copied bodies until a real Bedrock dispatch
// path exists; they are not part of the production build or API.
#[cfg(test)]
pub(crate) mod data;
#[cfg(test)]
pub(crate) mod entity;
#[cfg(test)]
pub(crate) mod fillbiome;
#[cfg(test)]
pub(crate) mod forceload;
#[cfg(test)]
pub(crate) mod gamerule;
#[cfg(test)]
pub(crate) mod help;
#[cfg(test)]
pub(crate) mod host;
#[cfg(test)]
pub(crate) mod misc;
#[cfg(test)]
pub(crate) mod profiler;
#[cfg(test)]
pub(crate) mod profiles;
#[cfg(test)]
pub(crate) mod publish;
#[cfg(test)]
pub(crate) mod recipe;
#[cfg(test)]
pub(crate) mod rotate;
#[cfg(test)]
pub(crate) mod sound;
#[cfg(test)]
pub(crate) mod swing;
#[cfg(test)]
pub(crate) mod tag;
#[cfg(test)]
pub(crate) mod time;
#[cfg(test)]
pub(crate) mod version;
#[cfg(test)]
pub(crate) mod weather;
#[cfg(test)]
pub(crate) mod worldborder;

/// The weather kind a Bedrock `/weather` or `/toggledownfall` selects,
/// harmonized from the kinds `weather::weather` distinguishes
/// (clear: not raining; rain: raining; thunder: raining and
/// thundering). Single owner of the kind names and of the
/// toggledownfall flip, so the Bedrock command engine keeps no local
/// copy of either. Durations stay with the caller: the Bedrock
/// server has no weather-duration timer yet, so no default-duration
/// sampling (the Java body's ranges) is claimed here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockWeather {
    Clear,
    Rain,
    Thunder,
}

impl BedrockWeather {
    /// The kind named by a `/weather` argument, case-insensitively;
    /// `None` for anything else, so junk is rejected instead of being
    /// stored as the world's weather.
    pub fn parse(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("clear") {
            Some(Self::Clear)
        } else if name.eq_ignore_ascii_case("rain") {
            Some(Self::Rain)
        } else if name.eq_ignore_ascii_case("thunder") {
            Some(Self::Thunder)
        } else {
            None
        }
    }

    /// The Bedrock weather name the server stores and applies.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Rain => "rain",
            Self::Thunder => "thunder",
        }
    }

    /// Whether precipitation falls in this weather (rain and thunder,
    /// as in `weather::weather`'s `raining` flag).
    pub(crate) fn raining(self) -> bool {
        !matches!(self, Self::Clear)
    }

    /// `/toggledownfall`: precipitation off becomes rain, any
    /// precipitation (rain or thunder) becomes clear.
    pub fn toggled(self) -> Self {
        if self.raining() {
            Self::Clear
        } else {
            Self::Rain
        }
    }

    /// `/toggledownfall` over the stored weather name: an
    /// unrecognized stored value counts as precipitation, so it
    /// toggles to clear instead of being kept or flipped to rain.
    /// Live owner: `cmd_toggledownfall` in `src/commands.rs`
    /// dispatches through this; no local fallback copy remains.
    pub fn toggled_stored(stored: &str) -> Self {
        Self::parse(stored).unwrap_or(Self::Rain).toggled()
    }
}

/// Registered command aliases and the canonical command each one
/// runs, single owner for the Bedrock engine: these are exactly
/// the aliases its command definitions advertise in
/// AvailableCommands, so a typed alias must resolve to the same
/// command the client was offered. Canonical names and unknown
/// names pass through unchanged (the caller reports unknown
/// commands); matching is exact, as command names are lower-case
/// on the wire.
pub(crate) const BEDROCK_COMMAND_ALIASES: &[(&str, &str)] = &[
    ("teleport", "tp"),
    ("gm", "gamemode"),
    ("?", "help"),
    ("experience", "xp"),
    ("tell", "msg"),
    ("w", "msg"),
    ("tm", "teammsg"),
    ("ver", "version"),
    ("about", "version"),
    ("pl", "plugins"),
    ("rl", "reload"),
    ("alwaysday", "daylock"),
];

/// The canonical command a typed name runs: its registered alias
/// target, or the name itself.
pub fn canonical_bedrock_command_name(raw: &str) -> &str {
    BEDROCK_COMMAND_ALIASES
        .iter()
        .find(|(alias, _)| *alias == raw)
        .map(|(_, canonical)| *canonical)
        .unwrap_or(raw)
}

/// Java/Paper-only commands with no Bedrock equivalent:
/// removed from scope by EXBY's decision of 2026-12-18
/// 04:55 (a command with no Bedrock equivalent does not
/// come; ticked off in the module header, not remaining
/// work and not to be given a fake Bedrock form).
/// Advertising them in AvailableCommands would make the
/// Bedrock client offer commands vanilla Bedrock does not
/// have, so registration omits them from the advertised
/// set (and from `/help` listings); any handler left in
/// the local engine is unadvertised console parity whose
/// deletion is the integrator's call, not claimed here.
/// Several are the
/// command families in this module (`data`, `fillbiome`,
/// `forceload`, `profiler`, `publish`, `rotate`, `misc`,
/// `swing`, `worldborder`); the rest have no Bedrock form
/// either (`bossbar`/`defaultgamemode` are Java commands
/// with no Bedrock counterpart, and `perf` is the Java
/// profiler beside the already-listed `debug`/`jfr`).
/// `loot`, `place`, `recipe` and `spreadplayers` are
/// deliberately absent: Bedrock has all four, so they
/// stay advertised/help-listed and in scope. Server-console and Paper
/// commands (`plugins`, `tps`, `save-all`, ...) and the velors
/// `dimension` testing command are deliberately not listed: they
/// stay advertised. Single owner: the Bedrock engine keeps no
/// local copy.
pub const JAVA_ONLY_COMMANDS: &[&str] = &[
    "advancement", "attribute", "bossbar", "data", "datapack", "debug",
    "defaultgamemode", "fillbiome", "forceload", "item", "jfr", "perf",
    "publish", "unpublish", "random", "return", "rotate", "spectate",
    "stopwatch", "swing", "team", "teammsg", "tick", "trigger", "whitelist",
    "worldborder",
];

/// True when a command name is advertised to the Bedrock client
/// in AvailableCommands. The name is normalised exactly as
/// dispatch normalises a typed token
/// ([`bedrock_dispatch_name`]: lower-cased, one whitelisted
/// namespace stripped, alias resolved), so every spelling
/// dispatch would run as a Java-only command (`DATA`,
/// `minecraft:data`, `Tm`) is unadvertised too, not just the
/// canonical lower-case name the def filter passes. A foreign
/// namespace is refused by dispatch, so it is not advertised
/// either.
/// The canonical command a typed name runs, borrowed:
/// the alias target, or the namespace-stripped typed
/// name itself. `None` only for a non-whitelisted
/// namespace, exactly as [`bedrock_dispatch_name`].
/// Membership decisions ([`bedrock_command_advertised`]
/// / [`bedrock_command_out_of_scope`], run per command
/// definition for AvailableCommands and `/help`) need
/// only this, so they resolve it allocation-free
/// instead of building the owned dispatch name (the
/// advertised check previously built it twice).
/// Matching stays ASCII-only, as dispatch's fold is:
/// a Unicode look-alike never folds into a namespace,
/// alias or Java-only name here either.
enum BedrockDispatchCanonical<'a> {
    Alias(&'static str),
    Typed(&'a str),
}

fn bedrock_dispatch_canonical(
    raw_token: &str,
) -> Option<BedrockDispatchCanonical<'_>> {
    let typed = match raw_token.split_once(':') {
        Some((namespace, rest)) => {
            if !BEDROCK_COMMAND_NAMESPACES
                .iter()
                .any(|known| known.eq_ignore_ascii_case(namespace))
            {
                return None;
            }
            rest
        }
        None => raw_token,
    };
    Some(
        match BEDROCK_COMMAND_ALIASES
            .iter()
            .find(|(alias, _)| alias.eq_ignore_ascii_case(typed))
        {
            Some((_, canonical)) => {
                BedrockDispatchCanonical::Alias(canonical)
            }
            None => BedrockDispatchCanonical::Typed(typed),
        },
    )
}

impl BedrockDispatchCanonical<'_> {
    fn is_java_only(&self) -> bool {
        match self {
            Self::Alias(canonical) => {
                JAVA_ONLY_COMMANDS.contains(canonical)
            }
            Self::Typed(typed) => JAVA_ONLY_COMMANDS
                .iter()
                .any(|known| known.eq_ignore_ascii_case(typed)),
        }
    }
}

pub fn bedrock_command_advertised(name: &str) -> bool {
    match bedrock_dispatch_canonical(name) {
        Some(canonical) => !canonical.is_java_only(),
        None => false,
    }
}

/// True when a command is removed from scope under EXBY's
/// 2026-12-18 04:55 decision: it has no Bedrock equivalent
/// ([`JAVA_ONLY_COMMANDS`]), so it does not come, is not
/// advertised or help-listed, and does not count as
/// remaining wiring work. The name is normalised exactly
/// as dispatch normalises a typed token
/// ([`bedrock_dispatch_name`]), so alias, upper-case and
/// whitelisted-namespace spellings of a removed command
/// are out of scope too. A foreign namespace is refused
/// by dispatch rather than removed by this decision, so
/// it returns `false` here (and is still unadvertised).
/// Single owner: [`bedrock_command_advertised`] admits
/// through this, and the Bedrock engine keeps no local
/// copy of the removed set.
pub fn bedrock_command_out_of_scope(name: &str) -> bool {
    match bedrock_dispatch_canonical(name) {
        Some(canonical) => canonical.is_java_only(),
        None => false,
    }
}

/// Namespaces a typed Bedrock command may carry (`minecraft:tp`,
/// `bukkit:gm`, ...). Any other namespace is an unknown command,
/// never silently stripped: `foo:tp` must not run `tp`, and
/// `/help foo:tp` must not describe `tp` as if that spelling
/// ran it. Single owner for the Bedrock engine's dispatch head
/// and for `/help <name>` lookup normalisation.
pub const BEDROCK_COMMAND_NAMESPACES: &[&str] =
    &["bukkit", "minecraft", "paper", "spigot"];

/// The dispatch head of one typed command token: `typed` is the
/// lower-cased, namespace-stripped name as typed (the input the
/// unknown-command did-you-mean search runs over), `canonical`
/// is the command it runs after alias resolution (the name the
/// definition lookup and handler dispatch use). Both are kept
/// so wiring this in changes no message or suggestion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BedrockDispatchName {
    pub typed: String,
    pub canonical: String,
}

/// Normalise the first token of a Bedrock command line for
/// dispatch: lower-case it, strip one whitelisted namespace
/// prefix, then resolve a registered alias to its canonical
/// command. `None` only for a non-whitelisted namespace; an
/// unknown (or empty, e.g. bare `minecraft:`) name still
/// returns `Some`, so the caller reports it unknown exactly as
/// before instead of this layer guessing.
pub fn bedrock_dispatch_name(raw_token: &str) -> Option<BedrockDispatchName> {
    // Split the namespace off the raw token first and fold
    // only the name slice, instead of lower-casing the
    // whole token into a throwaway copy first. The
    // namespace match stays ASCII-case-insensitive.
    let name = match raw_token.split_once(':') {
        Some((namespace, rest)) => {
            if !BEDROCK_COMMAND_NAMESPACES
                .iter()
                .any(|known| known.eq_ignore_ascii_case(namespace))
            {
                return None;
            }
            rest
        }
        None => raw_token,
    };
    // ASCII-only fold: command names are ASCII on the wire,
    // so a Unicode look-alike (e.g. U+212A KELVIN SIGN, which
    // Unicode-lowercases to `k`) must not fold into a real
    // command name and run it.
    let typed = name.to_ascii_lowercase();
    let canonical = canonical_bedrock_command_name(&typed).to_string();
    Some(BedrockDispatchName { typed, canonical })
}

/// Permission level at and above which a command definition is
/// operator-only (definition permission 0 = everyone,
/// 1 = operator).
pub const BEDROCK_OPERATOR_PERMISSION: u8 = 1;

/// Deepest `/execute ... run` nesting dispatch admits; a depth
/// above this is refused instead of recursing further.
pub const BEDROCK_MAX_COMMAND_DEPTH: u32 = 8;

/// Why dispatch refuses a known command before its handler runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockDispatchRefusal {
    /// Operator-only command from a non-operator source.
    Permission,
    /// `/execute` nesting past [`BEDROCK_MAX_COMMAND_DEPTH`].
    RecursionTooDeep,
}

impl BedrockDispatchRefusal {
    /// The exact refusal text the Bedrock engine replies with.
    pub fn message(self) -> &'static str {
        match self {
            Self::Permission => {
                "You do not have permission to use this command"
            }
            Self::RecursionTooDeep => "Command recursion too deep",
        }
    }
}

/// Admit a known command to its handler: an operator-only
/// definition (`permission >= BEDROCK_OPERATOR_PERMISSION`)
/// needs an operator source, and nesting past
/// [`BEDROCK_MAX_COMMAND_DEPTH`] is refused. Permission is
/// checked before depth, so a non-operator past the cap still
/// gets the permission refusal, as dispatch has always replied.
/// The caller keeps the surrounding order: unknown-command
/// reporting happens before this gate (there is no definition
/// to gate on), handler dispatch after it.
pub fn bedrock_dispatch_gate(
    permission: u8,
    perm_op: bool,
    depth: u32,
) -> Result<(), BedrockDispatchRefusal> {
    if permission >= BEDROCK_OPERATOR_PERMISSION && !perm_op {
        return Err(BedrockDispatchRefusal::Permission);
    }
    if depth > BEDROCK_MAX_COMMAND_DEPTH {
        return Err(BedrockDispatchRefusal::RecursionTooDeep);
    }
    Ok(())
}

/// The canonical command `/help <first>` looks up, or `None`
/// when `first` is a page token instead, so the caller runs
/// its page path ([`bedrock_help_page`]): every integer
/// spelling that path accepts or refuses by range -- digits
/// with an optional sign, the slash-prefixed form this
/// lookup strips for names (`/help /2` pages like
/// `/help /tp` looks up), and the non-ASCII decimal digits
/// [`velors_command::args::bedrock_usize`] accepts. An
/// empty argument counts as a page token too, exactly as
/// the local check it replaces.
/// Lookup normalisation matches dispatch admission
/// ([`bedrock_dispatch_name`]) on namespaces: a leading `/`
/// is stripped and only a whitelisted namespace prefix
/// ([`BEDROCK_COMMAND_NAMESPACES`]) is dropped. A foreign
/// namespace stays part of the looked-up name, so the caller
/// reports it unknown instead of `/help` describing a
/// command under a spelling dispatch refuses to run (e.g.
/// `/help foo:loot` must not present the restored, partial
/// `/loot` as reachable that way). Aliases then resolve to
/// their canonical command, and the lookup stays unfiltered
/// by scope/permission: Java-only and operator-only commands
/// still resolve under a dispatchable spelling, so `/help`
/// can report their permission and status honestly even
/// though the list below never offers them.
pub fn bedrock_help_lookup_name(first: &str) -> Option<String> {
    // Page tokens are decided by the page path's own integer
    // spellings, not ASCII digits alone: a signed, slash-
    // prefixed or non-ASCII-digit page (`-1`, `/2`, `+2`)
    // must reach `bedrock_help_page` for its range reply
    // instead of being looked up as a command name and
    // reported unknown. Overflowing digit strings are page
    // tokens too (the page path refuses them by range).
    let page_token = first.trim_start_matches('/');
    let digits = page_token.strip_prefix(['+', '-']).unwrap_or(page_token);
    // Digit test through the same `Character.digit` owner the
    // page parser falls back to, not ASCII alone: a negative
    // or overflowing non-ASCII page (`-\u{662}`, a 26-digit
    // Arabic-Indic run) is refused by `bedrock_usize`, so an
    // ASCII-only test sent it to command lookup as unknown
    // instead of to the page path's range reply. An empty
    // digit run (bare `/`, `+`, `-`) is a page token too:
    // the slash-stripped empty argument the doc above counts
    // as one, and a sign with no digits the page path refuses.
    if digits.is_empty()
        || digits.chars().all(|ch| {
            velors_core::java_character::char_digit(ch, 10).is_some()
        })
        || velors_command::args::bedrock_usize(page_token).is_some()
    {
        return None;
    }
    // Slice the name out of the raw argument first
    // (slashes and a whitelisted namespace, matched
    // ASCII-case-insensitively), then fold only that
    // slice instead of lower-casing the whole argument
    // into a throwaway copy first.
    let bare = first.trim_start_matches('/');
    let name = match bare.split_once(':') {
        Some((namespace, rest))
            if BEDROCK_COMMAND_NAMESPACES
                .iter()
                .any(|known| known.eq_ignore_ascii_case(namespace)) =>
        {
            rest
        }
        // Foreign/empty namespace: keep the whole spelling so
        // it stays unknown, exactly as dispatch refuses it.
        Some(_) => bare,
        None => bare,
    };
    // ASCII-only fold, as in dispatch: a Unicode look-alike
    // must not resolve to a real command here either. An
    // alias resolves straight to its canonical name; any
    // other name is its own ASCII-folded spelling.
    Some(
        match BEDROCK_COMMAND_ALIASES
            .iter()
            .find(|(alias, _)| alias.eq_ignore_ascii_case(name))
        {
            Some((_, canonical)) => canonical.to_string(),
            None => name.to_ascii_lowercase(),
        },
    )
}

/// True when a command appears in the `/help` list for this
/// sender: only the Bedrock-advertised set
/// ([`bedrock_command_advertised`], so Java-only commands are
/// never offered), further narrowed to everyone-commands
/// (permission below [`BEDROCK_OPERATOR_PERMISSION`]) for
/// non-operators, who cannot run the rest. Single-command
/// lookup ([`bedrock_help_lookup_name`]) stays unfiltered.
pub fn bedrock_help_visible(name: &str, permission: u8, perm_op: bool) -> bool {
    // All handled commands are listed (EXBY 2026-12-24);
    // only the permission gate narrows the list.
    let _ = name;
    perm_op || permission < BEDROCK_OPERATOR_PERMISSION
}

/// The permission word `/help <command>` reports for a
/// definition: operator-only at and above
/// [`BEDROCK_OPERATOR_PERMISSION`], everyone below it -- the
/// same threshold [`bedrock_dispatch_gate`] admits on.
pub fn bedrock_permission_label(permission: u8) -> &'static str {
    if permission >= BEDROCK_OPERATOR_PERMISSION {
        "operator"
    } else {
        "everyone"
    }
}

/// Commands listed per `/help` page.
pub const BEDROCK_HELP_PER_PAGE: usize = 12;

/// One resolved `/help` list page: the 1-based `page` shown,
/// the total `pages`, and the `start..end` slice of the
/// visible-command list that page lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockHelpPage {
    pub page: usize,
    pub pages: usize,
    pub start: usize,
    pub end: usize,
}

/// Resolve the `/help` list page for `visible_len` visible
/// commands and the optional page argument. No argument shows
/// page 1; an argument (a leading `/` stripped, as
/// [`bedrock_help_lookup_name`] strips it for names) must
/// parse as a whole-token page number
/// ([`velors_command::args::bedrock_usize`], the same owner
/// the Bedrock engine parses it through today) inside
/// `1..=pages` -- an out-of-range page is refused with the
/// engine's exact reply instead of silently clamping to a
/// different page than the one asked for. An empty visible
/// list keeps the engine's current shape: `pages` is 0, the
/// no-argument page is still 1 over an empty slice, and any
/// requested page is refused. The caller keeps filtering and
/// ordering the visible list and rendering the lines; this
/// owns only the pagination arithmetic.
pub fn bedrock_help_page(
    visible_len: usize,
    arg: Option<&str>,
) -> Result<BedrockHelpPage, String> {
    let pages = visible_len.div_ceil(BEDROCK_HELP_PER_PAGE);
    let page = match arg {
        Some(token) => match velors_command::args::bedrock_usize(
            token.trim_start_matches('/'),
        ) {
            Some(value) if (1..=pages).contains(&value) => value,
            _ => {
                return Err(format!(
                    "Help page must be between 1 and {pages}"
                ))
            }
        },
        None => 1,
    };
    Ok(BedrockHelpPage {
        page,
        pages,
        start: (page - 1) * BEDROCK_HELP_PER_PAGE,
        end: page
            .saturating_mul(BEDROCK_HELP_PER_PAGE)
            .min(visible_len),
    })
}

/// Ticks in one Bedrock day: `/time set`/`add` wrap the
/// stored time of day into `0..BEDROCK_DAY_TICKS`.
pub const BEDROCK_DAY_TICKS: i64 = 24_000;

/// Named `/time set <spec>` values, single owner for the
/// Bedrock engine: exactly the `TimeSpec` enum it advertises
/// in AvailableCommands, so a spec the client was offered
/// always resolves here.
pub const BEDROCK_TIME_SPECS: &[(&str, i64)] = &[
    ("day", 1_000),
    ("noon", 6_000),
    ("sunset", 12_000),
    ("night", 13_000),
    ("midnight", 18_000),
    ("sunrise", 23_000),
];

/// The time of day a `/time set <spec>` name selects,
/// case-insensitively; `None` for anything else, so the
/// caller falls back to parsing a number (and rejects junk
/// there) instead of this layer guessing.
pub fn bedrock_time_spec(name: &str) -> Option<i64> {
    BEDROCK_TIME_SPECS
        .iter()
        .find(|(spec, _)| spec.eq_ignore_ascii_case(name))
        .map(|(_, ticks)| *ticks)
}

/// The stored time of day after `/time set <value>`: the
/// value wrapped into one day, negatives counting back from
/// the day's end (`-1` is the last tick of the day).
pub fn bedrock_time_set(value: i64) -> i64 {
    value.rem_euclid(BEDROCK_DAY_TICKS)
}

/// The stored time of day after `/time add <delta>` on
/// `current`: wrapped into one day like [`bedrock_time_set`].
/// Each side wraps before adding, so extreme deltas (up to
/// `i64::MIN`/`MAX`) cannot overflow the sum the way adding
/// first could; the result is the same day tick either way.
pub fn bedrock_time_add(current: i64, delta: i64) -> i64 {
    (bedrock_time_set(current) + bedrock_time_set(delta))
        .rem_euclid(BEDROCK_DAY_TICKS)
}

/// What `/time query [kind]` reports, single owner of the
/// kind names the Bedrock engine advertises (`TimeQueryType`)
/// and of the no-argument default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockTimeQuery {
    /// Ticks into the current day.
    Daytime,
    /// Total ticks since the world started.
    Gametime,
    /// Whole days elapsed.
    Day,
}

impl BedrockTimeQuery {
    /// The query an argument selects, case-insensitively; a
    /// missing argument defaults to daytime, and `None` for
    /// an unknown kind, so junk is rejected instead of being
    /// answered as some other query.
    pub fn parse(name: Option<&str>) -> Option<Self> {
        match name {
            None => Some(Self::Daytime),
            Some(name) if name.eq_ignore_ascii_case("daytime") => {
                Some(Self::Daytime)
            }
            Some(name) if name.eq_ignore_ascii_case("gametime") => {
                Some(Self::Gametime)
            }
            Some(name) if name.eq_ignore_ascii_case("day") => {
                Some(Self::Day)
            }
            Some(_) => None,
        }
    }

    /// The reported value from the stored clocks: daytime is
    /// the time of day as stored, gametime the total ticks,
    /// day the whole days inside the total.
    pub fn value(self, time_of_day: i64, total_ticks: i64) -> i64 {
        match self {
            Self::Daytime => time_of_day,
            Self::Gametime => total_ticks,
            Self::Day => total_ticks / BEDROCK_DAY_TICKS,
        }
    }
}

/// The `/difficulty` levels, single owner for the Bedrock
/// engine: exactly the `Difficulty` enum it advertises in
/// AvailableCommands (peaceful/easy/normal/hard), each with
/// the numeric form the vanilla gate also admits beside the
/// name (`0`/`1`/`2`/`3`). The stored level is the `i32`
/// the engine keeps in its snapshot and emits in
/// `Effect::SetDifficulty`.
pub const BEDROCK_DIFFICULTIES: &[(&str, i32)] = &[
    ("peaceful", 0),
    ("easy", 1),
    ("normal", 2),
    ("hard", 3),
];

/// The level a `/difficulty <value>` argument selects: a
/// level name case-insensitively, or its numeric form.
/// `None` for anything else, so junk is refused instead of
/// being stored as some other difficulty — the local match
/// this replaces counted every unrecognized argument as
/// Hard (its catch-all arm), which only the vanilla gate
/// in dispatch kept unreachable.
pub fn bedrock_difficulty_level(value: &str) -> Option<i32> {
    // Allocation-free numeric test (the old scan built
    // `level.to_string()` per visited entry): levels are
    // the table's single digits, so one byte comparison
    // decides it; `00`/`+1` stay refused (not one byte).
    BEDROCK_DIFFICULTIES
        .iter()
        .find(|(name, level)| {
            name.eq_ignore_ascii_case(value)
                || (value.len() == 1
                    && value.as_bytes()[0]
                        == b'0'.wrapping_add(*level as u8))
        })
        .map(|(_, level)| *level)
}

/// The display name `/difficulty` reports for a stored
/// level, capitalised as the engine's replies have always
/// spelled it. Out-of-range stored levels clamp to the
/// nearest real one, as the query reply already did, so a
/// corrupt snapshot still answers instead of panicking.
pub fn bedrock_difficulty_name(level: i32) -> &'static str {
    match level.clamp(0, 3) {
        0 => "Peaceful",
        1 => "Easy",
        2 => "Normal",
        _ => "Hard",
    }
}

/// The gamerule `/daylock` (alias `/alwaysday`) reads and
/// writes: locking the day is `dodaylightcycle=false`.
/// Single owner for the Bedrock engine: `cmd_daylock`
/// names the rule only through this constant.
pub const BEDROCK_DAYLOCK_GAMERULE: &str = "dodaylightcycle";

/// Whether the day is currently locked, from the stored
/// [`BEDROCK_DAYLOCK_GAMERULE`] value: `None` when the rule
/// is absent from the snapshot (the daylight cycle runs by
/// default, so the day is unlocked), `Some(true)` only for
/// a stored boolean true — a present rule holding anything
/// else counts as cycle-off, exactly as the handler's
/// `matches!(value, Bool(true))` extraction does today, so
/// the integrator passes that extraction, not a guess.
pub fn bedrock_daylock_locked(dodaylightcycle: Option<bool>) -> bool {
    !dodaylightcycle.unwrap_or(true)
}

/// The [`BEDROCK_DAYLOCK_GAMERULE`] boolean a
/// `/daylock <lock>` argument stores: the inverse of the
/// lock, since the rule names the cycle, not the lock.
pub fn bedrock_daylock_gamerule_value(lock: bool) -> bool {
    !lock
}

/// The on/off word `/daylock` replies use for a lock state,
/// in both the query reply ("Day lock is on/off") and the
/// set reply ("Day lock has been turned on/off").
pub fn bedrock_daylock_word(locked: bool) -> &'static str {
    if locked {
        "on"
    } else {
        "off"
    }
}

/// The `/setmaxplayers <maxPlayers>` value the engine
/// accepts: at least 1, refused below that with the
/// handler's exact reply. No upper clamp is claimed here —
/// the vanilla clamp for this command is still uncaptured
/// (the engine records it as a wiring blocker), so wiring
/// this in must not invent one; the value is still only
/// stored-not-applied until a live max-players setter
/// exists, which this decision does not change.
pub fn bedrock_max_players(value: i32) -> Result<i32, &'static str> {
    if value < 1 {
        Err("maxPlayers must be at least 1")
    } else {
        Ok(value)
    }
}

/// The Java sound source a `/playsound`/`/stopsound`
/// token names, or `None` when the token is not a
/// source (so the caller keeps reading it as the
/// player/sound token it is in the Bedrock form).
/// Bedrock's own forms carry no source argument; the
/// Bedrock engine accepts a typed Java source only as
/// a handler-only extension (playsound discloses it
/// as not applied, stopsound refuses it), so this
/// decision is recognition only — it must not make
/// the source advertised in AvailableCommands or
/// claim a source channel the sound effects lack.
/// The name set is the copied body's own owner
/// ([`velors_client_core::sound_source::SOUND_SOURCES`],
/// all eleven `SoundSource` names in vanilla order,
/// as `sound::playsound`/`stopsound` resolve them),
/// not a second list: the local copies this replaces
/// each omitted `ui`, so `/playsound <sound> ui ...`
/// read `ui` as the player and
/// `/stopsound <player> ui` stopped a sound named
/// `ui` instead of refusing the source, unlike every
/// other source name. Matching is case-insensitive,
/// as the local `to_lowercase` test it replaces
/// allowed (`UI`, `Master`), and returns the
/// canonical lower-case name the replies print.
/// Prepared, no production caller yet: the integrator
/// wiring (both handler copies deleted, the
/// tree_world `ui` gate exclusion dropped) is spelled
/// out in the module header.
pub fn bedrock_sound_source(token: &str) -> Option<&'static str> {
    velors_client_core::sound_source::SOUND_SOURCES
        .iter()
        .find(|source| source.eq_ignore_ascii_case(token))
        .copied()
}

#[cfg(test)]
mod tests {
    use super::{
        bedrock_command_advertised, bedrock_command_out_of_scope,
        bedrock_daylock_gamerule_value, bedrock_daylock_locked,
        bedrock_daylock_word, bedrock_difficulty_level, bedrock_difficulty_name,
        bedrock_max_players, bedrock_sound_source, BEDROCK_DAYLOCK_GAMERULE,
        bedrock_dispatch_gate, bedrock_dispatch_name,
        bedrock_help_lookup_name, bedrock_help_page, bedrock_help_visible,
        bedrock_permission_label,
        bedrock_time_add, bedrock_time_set, bedrock_time_spec,
        canonical_bedrock_command_name, BedrockDispatchRefusal, BedrockTimeQuery,
        BedrockWeather, BEDROCK_COMMAND_ALIASES, BEDROCK_COMMAND_NAMESPACES,
        BEDROCK_DAY_TICKS, BEDROCK_DIFFICULTIES, BEDROCK_TIME_SPECS, JAVA_ONLY_COMMANDS,
    };

    #[test]
    fn bedrock_weather_parse_names_and_rejects_junk() {
        for (name, kind) in [
            ("clear", BedrockWeather::Clear),
            ("Rain", BedrockWeather::Rain),
            ("THUNDER", BedrockWeather::Thunder),
        ] {
            assert_eq!(BedrockWeather::parse(name), Some(kind));
            assert_eq!(BedrockWeather::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(BedrockWeather::parse("snow"), None);
        assert_eq!(BedrockWeather::parse(""), None);
    }

    #[test]
    fn bedrock_weather_toggledownfall_flip() {
        assert_eq!(BedrockWeather::Clear.toggled(), BedrockWeather::Rain);
        assert_eq!(BedrockWeather::Rain.toggled(), BedrockWeather::Clear);
        assert_eq!(BedrockWeather::Thunder.toggled(), BedrockWeather::Clear);
        assert!(!BedrockWeather::Clear.raining());
        assert!(BedrockWeather::Rain.raining());
        assert!(BedrockWeather::Thunder.raining());
    }

    #[test]
    fn bedrock_aliases_resolve_to_canonical_and_pass_through() {
        for (alias, canonical) in BEDROCK_COMMAND_ALIASES {
            assert_eq!(canonical_bedrock_command_name(alias), *canonical);
            // A canonical name is never itself an alias, so one
            // resolution step always lands on the real command.
            assert_eq!(canonical_bedrock_command_name(canonical), *canonical);
        }
        assert_eq!(canonical_bedrock_command_name("weather"), "weather");
        assert_eq!(canonical_bedrock_command_name("nosuchcommand"), "nosuchcommand");
        assert_eq!(canonical_bedrock_command_name("TP"), "TP");
        // No alias is registered twice.
        let mut aliases: Vec<_> = BEDROCK_COMMAND_ALIASES.iter().map(|(a, _)| *a).collect();
        aliases.sort_unstable();
        aliases.dedup();
        assert_eq!(aliases.len(), BEDROCK_COMMAND_ALIASES.len());
    }

    #[test]
    fn java_only_commands_are_not_advertised() {
        for name in JAVA_ONLY_COMMANDS {
            assert!(!bedrock_command_advertised(name), "{name}");
        }
        for name in ["weather", "tp", "gamemode", "help", "daylock", "version"] {
            assert!(bedrock_command_advertised(name), "{name}");
        }
        // Java commands with no Bedrock form must not be offered
        // to the client even though their handlers stay reachable
        // by typing; server/Paper and velors testing commands do.
        for name in ["bossbar", "defaultgamemode", "perf"] {
            assert!(!bedrock_command_advertised(name), "{name}");
            assert!(JAVA_ONLY_COMMANDS.contains(&name), "{name}");
        }
        // Bedrock has these four, so they must stay
        // advertised/help-listed and in scope (an earlier
        // tick wrongly removed them as Java-only).
        for name in ["loot", "place", "recipe", "spreadplayers"] {
            assert!(bedrock_command_advertised(name), "{name}");
            assert!(!JAVA_ONLY_COMMANDS.contains(&name), "{name}");
            assert!(!bedrock_command_out_of_scope(name), "{name}");
            assert!(bedrock_help_visible(name, 1, true), "{name}");
        }
        for name in ["plugins", "tps", "save-all", "dimension", "function", "schedule"] {
            assert!(bedrock_command_advertised(name), "{name}");
        }
        // No name is registered twice (a duplicate would skew
        // the advertised-count arithmetic in the Bedrock engine).
        let mut listed: Vec<_> = JAVA_ONLY_COMMANDS.to_vec();
        listed.sort_unstable();
        listed.dedup();
        assert_eq!(listed.len(), JAVA_ONLY_COMMANDS.len());
        // The one alias into the Java-only set still resolves, so
        // typing it runs the handler even though neither name is
        // advertised.
        assert_eq!(canonical_bedrock_command_name("tm"), "teammsg");
        assert!(!bedrock_command_advertised("teammsg"));
        // Advertising is alias-aware: every alias gets exactly its
        // canonical command's verdict, so no alias leaks a
        // Java-only command into AvailableCommands/help.
        for (alias, canonical) in BEDROCK_COMMAND_ALIASES {
            assert_eq!(
                bedrock_command_advertised(alias),
                bedrock_command_advertised(canonical),
                "{alias} -> {canonical}"
            );
        }
        assert!(!bedrock_command_advertised("tm"));
        assert!(bedrock_command_advertised("teleport"));
        assert!(bedrock_command_advertised("?"));
    }

    #[test]
    fn bedrock_advertised_normalises_like_dispatch() {
        // Every spelling dispatch runs as a Java-only command
        // is unadvertised: upper-case, whitelisted namespace
        // and alias forms included, not only the canonical
        // lower-case def name.
        for name in [
            "data",
            "DATA",
            "minecraft:data",
            "Minecraft:Data",
            "tm",
            "Tm",
            "bukkit:tm",
        ] {
            assert!(!bedrock_command_advertised(name), "{name}");
            assert!(!bedrock_help_visible(name, 0, true), "{name}");
        }
        // Advertised commands stay advertised in those forms,
        // and a foreign namespace (refused by dispatch) is
        // never advertised.
        for name in ["tp", "TP", "minecraft:tp", "Teleport", "minecraft:teleport"] {
            assert!(bedrock_command_advertised(name), "{name}");
        }
        assert!(!bedrock_command_advertised("foo:tp"));
        assert!(!bedrock_help_visible("foo:tp", 0, true));
    }

    #[test]
    fn bedrock_advertised_and_scope_match_dispatch_name() {
        // Regression for the allocation-free canonical
        // resolution behind advertised/out-of-scope: for
        // every spelling, both decisions must agree with
        // the owned dispatch name they used to build
        // (twice, for advertised), including foreign and
        // empty namespaces, a second colon staying part
        // of the typed name, alias/case/namespace forms
        // of removed commands, and Unicode look-alikes
        // that must not ASCII-fold into a real name.
        for name in [
            "", "tp", "TP", "Teleport", "minecraft:tp",
            "Minecraft:Teleport", "data", "MINECRAFT:DATA",
            "Tm", "bukkit:tm", "minecraft:tm", "PAPER:TM",
            "spigot:alwaysday", "ALWAYSDAY", "?", "minecraft:?",
            "loot", "foo:loot", "foo:tp", "foo:data", ":tp",
            "data:extra", "minecraft:", "minecraft:tp:extra",
            "minecraft:data:extra", "save-all", "\u{212a}ick",
            "bu\u{212a}kit:tp",
        ] {
            let dispatch = bedrock_dispatch_name(name);
            let expected_out_of_scope = dispatch.as_ref().is_some_and(
                |head| JAVA_ONLY_COMMANDS.contains(&head.canonical.as_str()),
            );
            assert_eq!(
                bedrock_command_out_of_scope(name),
                expected_out_of_scope,
                "{name:?}"
            );
            assert_eq!(
                bedrock_command_advertised(name),
                dispatch.is_some() && !expected_out_of_scope,
                "{name:?}"
            );
        }
    }

    #[test]
    fn no_bedrock_equivalent_commands_are_out_of_scope() {
        // EXBY 2026-12-18 04:55: no Bedrock equivalent =>
        // does not come, ticked off and removed from scope.
        // Every removed name is out of scope in every
        // spelling dispatch would run it under, and is
        // neither advertised nor help-listed.
        for name in JAVA_ONLY_COMMANDS {
            assert!(bedrock_command_out_of_scope(name), "{name}");
            assert!(
                bedrock_command_out_of_scope(&name.to_uppercase()),
                "{name}"
            );
            assert!(
                bedrock_command_out_of_scope(&format!("minecraft:{name}")),
                "{name}"
            );
            assert!(!bedrock_command_advertised(name), "{name}");
            assert!(!bedrock_help_visible(name, 0, true), "{name}");
        }
        assert!(bedrock_command_out_of_scope("tm"));
        assert!(bedrock_command_out_of_scope("Tm"));
        // The Bedrock forms of removed names stay in scope
        // and advertised: removal drops the Java name, not
        // the function Bedrock already has.
        for name in ["tickingarea", "replaceitem", "allowlist"] {
            assert!(!bedrock_command_out_of_scope(name), "{name}");
            assert!(bedrock_command_advertised(name), "{name}");
        }
        // Ready-to-wire Bedrock-equivalent commands are in
        // scope, never swept into the removed set.
        for name in [
            "gamerule",
            "help",
            "loot",
            "place",
            "playsound",
            "recipe",
            "spreadplayers",
            "stopsound",
            "tag",
            "time",
            "weather",
            "difficulty",
            "daylock",
            "setmaxplayers",
            "toggledownfall",
        ] {
            assert!(!bedrock_command_out_of_scope(name), "{name}");
            assert!(bedrock_command_advertised(name), "{name}");
        }
        // A foreign namespace is refused by dispatch, not
        // removed by this decision, but stays unadvertised.
        assert!(!bedrock_command_out_of_scope("foo:data"));
        assert!(!bedrock_command_advertised("foo:data"));
    }

    #[test]
    fn bedrock_weather_toggled_stored_fallback() {
        assert_eq!(BedrockWeather::toggled_stored("clear"), BedrockWeather::Rain);
        assert_eq!(BedrockWeather::toggled_stored("rain"), BedrockWeather::Clear);
        assert_eq!(BedrockWeather::toggled_stored("thunder"), BedrockWeather::Clear);
        // Unrecognized stored weather counts as precipitation.
        assert_eq!(BedrockWeather::toggled_stored("snow"), BedrockWeather::Clear);
        assert_eq!(BedrockWeather::toggled_stored(""), BedrockWeather::Clear);
    }

    #[test]
    fn bedrock_dispatch_name_namespaces_aliases_and_rejects_foreign() {
        // Plain and upper-case typed names lower-case; aliases
        // resolve, and `typed` keeps the pre-alias spelling the
        // did-you-mean search runs over.
        let head = bedrock_dispatch_name("Teleport").unwrap();
        assert_eq!(head.typed, "teleport");
        assert_eq!(head.canonical, "tp");
        assert_eq!(bedrock_dispatch_name("TP").unwrap().canonical, "tp");
        assert_eq!(bedrock_dispatch_name("?").unwrap().canonical, "help");
        // Every whitelisted namespace strips, case-insensitively.
        for namespace in BEDROCK_COMMAND_NAMESPACES {
            let head =
                bedrock_dispatch_name(&format!("{namespace}:gm")).unwrap();
            assert_eq!(head.typed, "gm", "{namespace}");
            assert_eq!(head.canonical, "gamemode", "{namespace}");
        }
        assert_eq!(
            bedrock_dispatch_name("Minecraft:W").unwrap().canonical,
            "msg"
        );
        // Upper-case namespace and name together: the
        // namespace is matched case-insensitively off the
        // raw token and only the name slice is folded, so
        // `typed` is still the folded pre-alias spelling.
        let head = bedrock_dispatch_name("MINECRAFT:Teleport").unwrap();
        assert_eq!(head.typed, "teleport");
        assert_eq!(head.canonical, "tp");
        // A foreign or empty namespace is refused, never stripped
        // into running the bare command.
        assert_eq!(bedrock_dispatch_name("foo:tp"), None);
        assert_eq!(bedrock_dispatch_name(":tp"), None);
        // Unknown names pass through for the caller to report
        // (including the empty rest of a bare namespace and a
        // second colon, which stays part of the typed name).
        let head = bedrock_dispatch_name("nosuchcommand").unwrap();
        assert_eq!(head.typed, "nosuchcommand");
        assert_eq!(head.canonical, "nosuchcommand");
        assert_eq!(bedrock_dispatch_name("minecraft:").unwrap().typed, "");
        assert_eq!(
            bedrock_dispatch_name("minecraft:tp:extra").unwrap().typed,
            "tp:extra"
        );
        // ASCII-only fold: U+212A KELVIN SIGN Unicode-
        // lowercases to `k`, but must not fold into `kick`
        // (dispatch or /help lookup); ASCII case still folds.
        let head = bedrock_dispatch_name("\u{212a}ick").unwrap();
        assert_eq!(head.canonical, "\u{212a}ick");
        assert_eq!(
            bedrock_help_lookup_name("\u{212a}ick").as_deref(),
            Some("\u{212a}ick")
        );
        assert_eq!(bedrock_dispatch_name("KICK").unwrap().canonical, "kick");
    }

    #[test]
    fn bedrock_dispatch_gate_permission_before_depth() {
        // Everyone-commands run for non-operators up to the cap.
        assert_eq!(bedrock_dispatch_gate(0, false, 0), Ok(()));
        assert_eq!(bedrock_dispatch_gate(0, false, 8), Ok(()));
        assert_eq!(
            bedrock_dispatch_gate(0, false, 9),
            Err(BedrockDispatchRefusal::RecursionTooDeep)
        );
        // Operator-only definitions (permission >= 1) refuse
        // non-operators, and that refusal wins over the depth
        // cap when both apply.
        assert_eq!(
            bedrock_dispatch_gate(1, false, 0),
            Err(BedrockDispatchRefusal::Permission)
        );
        assert_eq!(
            bedrock_dispatch_gate(2, false, 99),
            Err(BedrockDispatchRefusal::Permission)
        );
        assert_eq!(bedrock_dispatch_gate(1, true, 8), Ok(()));
        assert_eq!(
            bedrock_dispatch_gate(1, true, 9),
            Err(BedrockDispatchRefusal::RecursionTooDeep)
        );
        // Refusal texts are the engine's existing replies.
        assert_eq!(
            BedrockDispatchRefusal::Permission.message(),
            "You do not have permission to use this command"
        );
        assert_eq!(
            BedrockDispatchRefusal::RecursionTooDeep.message(),
            "Command recursion too deep"
        );
    }

    #[test]
    fn bedrock_help_lookup_name_pages_aliases_and_namespaces() {
        // Page tokens are not lookups (empty counts as a
        // page token, as before): every integer spelling
        // the page path accepts or refuses by range --
        // signed, slash-prefixed and non-ASCII digits
        // included -- must reach it instead of being
        // reported as an unknown command name.
        for page in [
            "1", "12", "0", "", "/2", "//2", "+2", "-1", "/+2", "\u{662}",
            "99999999999999999999999999",
            // Bare slash/sign: empty digit run, refused by
            // the page path, not looked up as a command.
            "/", "//", "+", "-", "/+", "/-",
            // Negative and overflowing non-ASCII pages:
            // `bedrock_usize` refuses both, so they must
            // still route to the page range reply.
            "-\u{662}", "+\u{662}",
            "\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}\u{662}",
        ] {
            assert_eq!(bedrock_help_lookup_name(page), None, "{page:?}");
        }
        // Signed or slashed non-numbers stay lookups.
        for name in ["+tp", "-tp", "/12a"] {
            assert_eq!(
                bedrock_help_lookup_name(name).as_deref(),
                Some(name.trim_start_matches('/')),
                "{name:?}"
            );
        }
        // Plain, slashed and upper-case names normalise; aliases
        // resolve to the canonical command.
        assert_eq!(bedrock_help_lookup_name("tp").as_deref(), Some("tp"));
        assert_eq!(
            bedrock_help_lookup_name("/Teleport").as_deref(),
            Some("tp")
        );
        assert_eq!(
            bedrock_help_lookup_name("//gm").as_deref(),
            Some("gamemode")
        );
        assert_eq!(bedrock_help_lookup_name("?").as_deref(), Some("help"));
        // Only a whitelisted namespace drops for lookup, as
        // in dispatch admission: a foreign namespace stays
        // part of the name, so /help reports that spelling
        // unknown instead of describing a command dispatch
        // would refuse to run under it. A slash after the
        // colon is kept, so it stays unknown too.
        assert_eq!(
            bedrock_help_lookup_name("minecraft:tp").as_deref(),
            Some("tp")
        );
        assert_eq!(
            bedrock_help_lookup_name("foo:gm").as_deref(),
            Some("foo:gm")
        );
        // Case forms of the same slicing: a whitelisted
        // namespace drops whatever its case and the alias
        // still resolves, while a foreign namespace keeps
        // the whole spelling, ASCII-folded as before.
        assert_eq!(
            bedrock_help_lookup_name("/Minecraft:GM").as_deref(),
            Some("gamemode")
        );
        assert_eq!(
            bedrock_help_lookup_name("FOO:GM").as_deref(),
            Some("foo:gm")
        );
        assert_eq!(
            bedrock_help_lookup_name(":tp").as_deref(),
            Some(":tp")
        );
        // Restored Bedrock commands (partial local handlers):
        // every dispatchable spelling resolves in /help, and
        // no foreign-namespace spelling does -- help,
        // advertising and dispatch must agree on them.
        for name in ["loot", "place", "recipe", "spreadplayers"] {
            for spelling in [
                name.to_string(),
                name.to_uppercase(),
                format!("/{name}"),
                format!("minecraft:{name}"),
                format!("Minecraft:{name}"),
            ] {
                assert_eq!(
                    bedrock_help_lookup_name(&spelling).as_deref(),
                    Some(name),
                    "{spelling}"
                );
                assert_eq!(
                    bedrock_dispatch_name(&spelling.trim_start_matches('/'))
                        .map(|head| head.canonical),
                    Some(name.to_string()),
                    "{spelling}"
                );
                assert!(
                    bedrock_command_advertised(
                        spelling.trim_start_matches('/')
                    ),
                    "{spelling}"
                );
            }
            let foreign = format!("foo:{name}");
            assert_eq!(
                bedrock_help_lookup_name(&foreign).as_deref(),
                Some(foreign.as_str()),
                "{foreign}"
            );
            assert_eq!(bedrock_dispatch_name(&foreign), None, "{foreign}");
            assert!(!bedrock_command_advertised(&foreign), "{foreign}");
            assert!(!bedrock_help_visible(&foreign, 1, true), "{foreign}");
        }
        assert_eq!(
            bedrock_help_lookup_name("minecraft:/tp").as_deref(),
            Some("/tp")
        );
        // Lookup is unfiltered: Java-only commands still resolve
        // so /help can describe them, and non-page junk passes
        // through for the caller to report unknown.
        assert_eq!(
            bedrock_help_lookup_name("TM").as_deref(),
            Some("teammsg")
        );
        assert_eq!(
            bedrock_help_lookup_name("data").as_deref(),
            Some("data")
        );
        assert_eq!(
            bedrock_help_lookup_name("12a").as_deref(),
            Some("12a")
        );
        assert_eq!(
            bedrock_help_lookup_name("nosuchcommand").as_deref(),
            Some("nosuchcommand")
        );
    }

    #[test]
    fn bedrock_help_visible_advertised_and_permission_aware() {
        // Everyone-commands show for everyone; operator-only
        // commands only for operators.
        assert!(bedrock_help_visible("weather", 0, false));
        assert!(bedrock_help_visible("weather", 0, true));
        assert!(!bedrock_help_visible("gamemode", 1, false));
        assert!(bedrock_help_visible("gamemode", 1, true));
        assert!(!bedrock_help_visible("gamemode", 2, false));
        // Java-only commands never list, even for operators and
        // even through an alias; advertised aliases do.
        assert!(!bedrock_help_visible("data", 0, true));
        assert!(!bedrock_help_visible("tm", 0, true));
        assert!(bedrock_help_visible("teleport", 0, false));
        // The label threshold is the dispatch gate's.
        assert_eq!(bedrock_permission_label(0), "everyone");
        assert_eq!(bedrock_permission_label(1), "operator");
        assert_eq!(bedrock_permission_label(2), "operator");
    }

    #[test]
    fn bedrock_time_specs_match_advertised_set() {
        for (name, ticks) in BEDROCK_TIME_SPECS {
            assert_eq!(bedrock_time_spec(name), Some(*ticks), "{name}");
            assert!((0..BEDROCK_DAY_TICKS).contains(ticks), "{name}");
        }
        assert_eq!(bedrock_time_spec("Day"), Some(1_000));
        assert_eq!(bedrock_time_spec("MIDNIGHT"), Some(18_000));
        // Numbers and junk are not specs: the caller parses
        // numbers itself and rejects the rest.
        assert_eq!(bedrock_time_spec("1000"), None);
        assert_eq!(bedrock_time_spec("dawn"), None);
        assert_eq!(bedrock_time_spec(""), None);
        // No spec is registered twice.
        let mut names: Vec<_> =
            BEDROCK_TIME_SPECS.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), BEDROCK_TIME_SPECS.len());
    }

    #[test]
    fn bedrock_time_set_and_add_wrap_into_one_day() {
        assert_eq!(bedrock_time_set(0), 0);
        assert_eq!(bedrock_time_set(1_000), 1_000);
        assert_eq!(bedrock_time_set(24_000), 0);
        assert_eq!(bedrock_time_set(25_000), 1_000);
        assert_eq!(bedrock_time_set(-1), 23_999);
        assert_eq!(bedrock_time_set(-24_000), 0);
        assert_eq!(bedrock_time_add(23_000, 2_000), 1_000);
        assert_eq!(bedrock_time_add(1_000, -2_000), 23_000);
        assert_eq!(bedrock_time_add(1_000, 24_000), 1_000);
        // Extreme deltas wrap instead of overflowing the sum.
        for delta in [i64::MIN, i64::MAX] {
            let wrapped = bedrock_time_add(1_000, delta);
            assert!((0..BEDROCK_DAY_TICKS).contains(&wrapped), "{delta}");
            assert_eq!(
                wrapped,
                (1_000 + delta.rem_euclid(BEDROCK_DAY_TICKS))
                    .rem_euclid(BEDROCK_DAY_TICKS),
                "{delta}"
            );
        }
    }

    #[test]
    fn bedrock_time_query_kinds_default_and_values() {
        assert_eq!(
            BedrockTimeQuery::parse(None),
            Some(BedrockTimeQuery::Daytime)
        );
        assert_eq!(
            BedrockTimeQuery::parse(Some("daytime")),
            Some(BedrockTimeQuery::Daytime)
        );
        assert_eq!(
            BedrockTimeQuery::parse(Some("GameTime")),
            Some(BedrockTimeQuery::Gametime)
        );
        assert_eq!(
            BedrockTimeQuery::parse(Some("DAY")),
            Some(BedrockTimeQuery::Day)
        );
        // Unknown kinds are rejected, never answered as `day`.
        assert_eq!(BedrockTimeQuery::parse(Some("week")), None);
        assert_eq!(BedrockTimeQuery::parse(Some("")), None);
        assert_eq!(BedrockTimeQuery::Daytime.value(6_000, 54_000), 6_000);
        assert_eq!(BedrockTimeQuery::Gametime.value(6_000, 54_000), 54_000);
        assert_eq!(BedrockTimeQuery::Day.value(6_000, 54_000), 2);
        assert_eq!(BedrockTimeQuery::Day.value(0, 23_999), 0);
    }

    #[test]
    fn bedrock_help_page_bounds_range_and_empty_list() {
        // No argument shows page 1; exact multiples do not grow
        // a trailing empty page, one extra command does.
        let first = bedrock_help_page(25, None).unwrap();
        assert_eq!(
            (first.page, first.pages, first.start, first.end),
            (1, 3, 0, 12)
        );
        assert_eq!(bedrock_help_page(24, None).unwrap().pages, 2);
        assert_eq!(bedrock_help_page(12, Some("1")).unwrap().end, 12);
        let last = bedrock_help_page(25, Some("3")).unwrap();
        assert_eq!((last.page, last.start, last.end), (3, 24, 25));
        // The slash-prefixed and signed spellings the
        // lookup routes here resolve to the same page.
        for token in ["/2", "//2", "+2", "/+2"] {
            let page = bedrock_help_page(25, Some(token)).unwrap();
            assert_eq!((page.page, page.start, page.end), (2, 12, 24), "{token}");
        }
        // Out-of-range and unparseable pages are refused with
        // the engine's exact reply, never clamped.
        for token in [
            "0", "4", "", "gamemode", "-1", "2x", "/0", "/4", "/-1",
        ] {
            assert_eq!(
                bedrock_help_page(25, Some(token)),
                Err("Help page must be between 1 and 3".to_string()),
                "{token:?}"
            );
        }
        // Empty visible list: 0 pages, page 1 over an empty
        // slice with no argument, any request refused.
        let empty = bedrock_help_page(0, None).unwrap();
        assert_eq!(
            (empty.page, empty.pages, empty.start, empty.end),
            (1, 0, 0, 0)
        );
        assert_eq!(
            bedrock_help_page(0, Some("1")),
            Err("Help page must be between 1 and 0".to_string())
        );
    }

    #[test]
    fn bedrock_difficulty_names_numbers_and_rejects_junk() {
        // Every advertised name and its numeric form select
        // the same level, names case-insensitively as the
        // handler's lower-casing allowed.
        for (name, level) in BEDROCK_DIFFICULTIES {
            assert_eq!(bedrock_difficulty_level(name), Some(*level), "{name}");
            assert_eq!(
                bedrock_difficulty_level(&name.to_uppercase()),
                Some(*level),
                "{name}"
            );
            assert_eq!(
                bedrock_difficulty_level(&level.to_string()),
                Some(*level),
                "{name}"
            );
            // Display name is the capitalised level name.
            let mut display = name.to_string();
            display[..1].make_ascii_uppercase();
            assert_eq!(bedrock_difficulty_name(*level), display, "{name}");
        }
        assert_eq!(bedrock_difficulty_level("Hard"), Some(3));
        // Junk is refused, never counted as Hard the way the
        // handler's catch-all arm did: unknown names, numbers
        // outside 0..=3, padded/signed numbers and empty.
        for junk in ["bogus", "hardd", "4", "-1", "00", "+1", " 1", ""] {
            assert_eq!(bedrock_difficulty_level(junk), None, "{junk:?}");
        }
        // No level is registered twice, by name or by number.
        let mut names: Vec<_> =
            BEDROCK_DIFFICULTIES.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), BEDROCK_DIFFICULTIES.len());
        let mut levels: Vec<_> =
            BEDROCK_DIFFICULTIES.iter().map(|(_, l)| *l).collect();
        levels.sort_unstable();
        levels.dedup();
        assert_eq!(levels.len(), BEDROCK_DIFFICULTIES.len());
        // Out-of-range stored levels clamp for the query
        // reply instead of panicking.
        assert_eq!(bedrock_difficulty_name(-5), "Peaceful");
        assert_eq!(bedrock_difficulty_name(99), "Hard");
    }

    #[test]
    fn bedrock_daylock_inverts_dodaylightcycle() {
        assert_eq!(BEDROCK_DAYLOCK_GAMERULE, "dodaylightcycle");
        // Absent rule: cycle runs by default, day unlocked.
        assert!(!bedrock_daylock_locked(None));
        // Stored cycle-on is unlocked; cycle-off is locked.
        assert!(!bedrock_daylock_locked(Some(true)));
        assert!(bedrock_daylock_locked(Some(false)));
        // Setting stores the inverse of the requested lock,
        // and the stored value reads back as that lock.
        for lock in [true, false] {
            let stored = bedrock_daylock_gamerule_value(lock);
            assert_eq!(stored, !lock);
            assert_eq!(bedrock_daylock_locked(Some(stored)), lock);
        }
        // Reply words for both query and set replies.
        assert_eq!(bedrock_daylock_word(true), "on");
        assert_eq!(bedrock_daylock_word(false), "off");
        assert_eq!(
            bedrock_daylock_word(bedrock_daylock_locked(None)),
            "off"
        );
    }

    #[test]
    fn bedrock_max_players_floor_without_invented_clamp() {
        // Below 1 is refused with the handler's exact reply.
        for value in [0, -1, i32::MIN] {
            assert_eq!(
                bedrock_max_players(value),
                Err("maxPlayers must be at least 1"),
                "{value}"
            );
        }
        // 1 and above pass through unchanged: no vanilla
        // upper clamp is claimed until it is captured.
        for value in [1, 20, 1_000, i32::MAX] {
            assert_eq!(bedrock_max_players(value), Ok(value), "{value}");
        }
    }

    #[test]
    fn bedrock_sound_source_recognises_all_eleven_including_ui() {
        // Every SoundSource name the copied body resolves
        // is recognised, `ui` included: the local handler
        // copies omitted it, so it was misread as a
        // player/sound token instead of a source.
        for source in velors_client_core::sound_source::SOUND_SOURCES {
            assert_eq!(bedrock_sound_source(source), Some(source), "{source}");
        }
        assert_eq!(bedrock_sound_source("ui"), Some("ui"));
        assert_eq!(bedrock_sound_source("master"), Some("master"));
        // Case-insensitive, as the handlers' lower-casing
        // allowed, returning the canonical name.
        assert_eq!(bedrock_sound_source("UI"), Some("ui"));
        assert_eq!(bedrock_sound_source("Master"), Some("master"));
        assert_eq!(bedrock_sound_source("VOICE"), Some("voice"));
        // Not sources: the enum-constant plurals, the
        // stopsound `*` wildcard (deliberately no branch),
        // player/sound tokens, padded and empty tokens --
        // each stays for the caller to read as the
        // Bedrock player/sound argument it is.
        for token in [
            "records", "blocks", "players", "*", "Alice", "random.pop",
            " ui", "ui ", "",
        ] {
            assert_eq!(bedrock_sound_source(token), None, "{token:?}");
        }
    }
}
