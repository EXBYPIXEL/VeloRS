//! EntitySelectorParser and EntitySelectorOptions: `@e[...]` selectors,
//! player names and UUIDs, with the suggestion state vanilla keeps while
//! parsing (`fillSuggestions`).
//!
//! Bedrock production path: `src/commands.rs` routes every Bedrock
//! selector through [`from_bedrock`] here (its `Selector::to_horizon`),
//! and `selector_filter` there enforces the returned record, so this
//! parser's kind defaults and option folding decide which entities a
//! Bedrock command matches. Canonical tokens parse through
//! `SelectorParser` itself; the Bedrock-tolerant forms the strict
//! Java parser rejects (repeated options, junk ranges, `limit=0`,
//! exponent/NaN bounds, `@s[limit=...]`, unknown `@token`s, long
//! player names) fold in [`from_bedrock_tolerant`] in this same file —
//! the single owner, with no copy left in `src/commands.rs`.
//! Harmonized for Bedrock: `@initiator`, case-insensitive `@`-kinds
//! (`@E`, `@P`, `@INITIATOR`; option keys stay exact, identifier option
//! values — `type=`/`predicate=`/`advancements=` — canonicalise case,
//! so `type=Zombie` is `minecraft:zombie`), the option aliases
//! `c=`/`r=`/`rm=`/`l=`/`lm=`/`m=`/`rx=`/`rxm=`/`ry=`/`rym=` folding
//! into the same `Selector` fields (intersecting with
//! `distance=`/`level=`/`x_rotation=`/`y_rotation=` in either order),
//! `gamemode=` taking the same Bedrock values as `m=` (numeric ids,
//! `s`/`c`/`a` short forms, any-case names), and
//! `gamemode=`/`level=`/`advancements=` keeping the `@e` pool
//! (`include_entities`) — Bedrock enforces them per candidate, so
//! `@e[gamemode=!creative]` still matches mobs; Java's players-only
//! narrowing is not applied. A bare `distance=v` keeps the legacy
//! Bedrock ±0.5 window, clamped at zero (rewritten as a range
//! before parsing; a written negative bound still matches none).
//! Parked beside the record, never parse-and-dropped:
//! `family=`/`hasitem=` have no `Selector` field (args.rs), so
//! [`from_bedrock`] leaves them out of the record and
//! `src/commands.rs` enforces them from the Bedrock form next to it
//! (exact unquoted key only — a quoted/padded spelling the caller
//! cannot see beside the record fails closed in [`from_bedrock`],
//! as does a `family=` value the caller cannot compare verbatim
//! against its bare lowercase family names: `family=!Mob`,
//! `family=! mob`, `family='mob'`, `family=!` and
//! `family=minecraft:mob` all passed everyone in the negated form
//! instead of excluding the family). A junk exact
//! `r=`/`rm=` beside a written origin and a real `distance=`
//! likewise fails closed: the caller keys the radius origin on
//! the exact key's presence, so the junk bound shifted
//! `distance=` from the executor to the origin instead of
//! supplying no range. A padded exact `c=` value (`c=" 2"`,
//! whose quotes the caller strips) beside a written origin
//! likewise fails closed: the caller reads the count with an
//! untrimmed long parse, so it never takes its origin-ordering
//! branch and the folded nearest/furthest limit was measured
//! from the executor instead of the origin. A written
//! `limit=` folding to zero (junk/negative/`0`, a quoted or
//! padded key, a padded value, or a repeat behind a valid
//! first limit) beside an exact `c=` likewise encodes
//! match-none in the distance range too: the caller's count
//! branch truncates by the count and only re-applies a limit
//! it can read under the exact key, so the bare record
//! `limit = 0` those spellings left was revivable to the
//! count. Padded
//! `x=`/`dx=`-family and `r=`/`rm=`/`rx=`/`ry=`-family values
//! fold trimmed in the tolerant reading, as the canonical
//! parser reads them and as every other tolerant arm already
//! did: untrimmed, the origin/bound read as junk and dropped,
//! widening the match or measuring it from the executor
//! whenever another arg forced that fold. A value carrying
//! a top-level comma
//! (`sort="nearest,limit=100"`, whose quotes the caller strips)
//! likewise never enters the reconstructed canonical token:
//! verbatim, the comma ended the written option and the rest
//! parsed as a second, unwritten option that widened `@p` to
//! a hundred targets; such values keep the tolerant reading
//! of the one written option instead. Commas nested in a
//! `{...}`/`[...]` value (`scores=`/`advancements=`/`nbt=`) or
//! inside a quoted name are part of the value and still fold.
//! Bedrock `haspermission=`/`has_property=` likewise have no field,
//! but the caller carries no per-player permission or per-entity
//! property snapshot to enforce them beside the record, so
//! [`from_bedrock`] fails them closed (match-none, like positive
//! `nbt=`/`predicate=` in the caller) instead of silently dropping
//! a written constraint and matching everyone. The empty
//! `nbt={}` compound is the identity (a subset of every entity's
//! NBT), so [`from_bedrock`] drops it and fails `nbt=!{}` closed
//! instead of the caller's no-data approximation inverting both;
//! unknown options likewise stay out of the record (the tolerant
//! reading ignores them, as production always has), but a
//! case-variant/malformed-quoted spelling of a known key
//! (`Name=`/`Family=`/`HasPermission=`/`'name"=`) fails closed:
//! neither the exact-lowercase parser nor the caller's verbatim
//! parked-key lookup reads it, so ignoring it widened to everyone.
//! An empty/blank/quoted-empty key (`@e[=Alice]`, `@e[""=Alice]`)
//! fails closed for the same reason: the parser rejects it as an
//! unknown option, so it is malformed syntax, not a named unknown
//! option the tolerant reading may ignore into a match-everyone.
//! An unquoted key that is not one unquoted word (`na me=`,
//! `name#=`, `haspermission#=`) is the same malformed syntax: the
//! parser's key read stops inside it and rejects the selector, so
//! ignoring it here widened a negated constraint to everyone (and
//! let `haspermission#=` escape the fail-closed rule entirely).
//! Suggestions
//! offer exactly what this parser accepts: the Java kinds/options
//! plus `@initiator` and the Bedrock aliases (gated by the same
//! `option_usable` state, so `@s[` never offers `c=`/`limit=`/
//! `sort=`); the parked `family=`/`hasitem=` are not offered, as
//! this parser cannot fold them. No AvailableCommands data is
//! fabricated here.
//!
//! Visibility (grep of `src/` + `crates/`): [`from_bedrock`] is the
//! sole `pub` surface in this file, kept public for its one Bedrock
//! production caller, `Selector::to_horizon` in `src/commands.rs`;
//! the `pub mod selector` in `lib.rs` exists only to expose it.
//! [`parse`] and [`suggest`] are already demoted to `pub(crate)`:
//! their only callers are crate-internal (`args.rs` argument and
//! suggestion handling, `component.rs` selector-string validation,
//! plus `tests.rs`), with no caller in Bedrock `src/` or any other
//! crate, so they are not an external surface and are not by
//! themselves a Bedrock-live path. Everything else here —
//! `SelectorParser`, the option tables, the tolerant folding — is
//! private to this module; no further demotion is possible without
//! breaking those crate-internal callers.
use super::args::{
    AdvCondition, DoubleRange, GameMode, IntRange, Registries, Selector, Sort, java_parse_double,
    parse_identifier, read_double_bounds, read_float_bounds, read_int_bounds,
    suggest_resources,
};
use super::{CmdResult, CommandError, Reader, SuggestionsBuilder};
use std::borrow::Cow;

/// The option names in vanilla's registration order.
const OPTIONS: [&str; 21] = [
    "name",
    "distance",
    "level",
    "x",
    "y",
    "z",
    "dx",
    "dy",
    "dz",
    "x_rotation",
    "y_rotation",
    "limit",
    "sort",
    "gamemode",
    "team",
    "type",
    "tag",
    "nbt",
    "scores",
    "advancements",
    "predicate",
];
/// The Bedrock alias options this parser folds (see the module
/// header), with the Java option whose description they share:
/// `c=` is a signed limit, `r=`/`rm=` are the distance bounds,
/// `l=`/`lm=` the level bounds, `m=` the gamemode, and
/// `rx=`/`rxm=`/`ry=`/`rym=` the rotation bounds. Suggested beside
/// [`OPTIONS`] so completion offers every key `handle` accepts.
const BEDROCK_ALIAS_OPTIONS: [(&str, &str); 10] = [
    ("c", "limit"),
    ("r", "distance"),
    ("rm", "distance"),
    ("l", "level"),
    ("lm", "level"),
    ("m", "gamemode"),
    ("rx", "x_rotation"),
    ("rxm", "x_rotation"),
    ("ry", "y_rotation"),
    ("rym", "y_rotation"),
];
const SELECTOR_KINDS: [(&str, &str); 6] = [
    ("@p", "argument.entity.selector.nearestPlayer"),
    ("@a", "argument.entity.selector.allPlayers"),
    ("@r", "argument.entity.selector.randomPlayer"),
    ("@s", "argument.entity.selector.self"),
    ("@e", "argument.entity.selector.allEntities"),
    ("@n", "argument.entity.selector.nearestEntity"),
];

/// InvertableSetOptionState.
#[derive(Clone, Debug, Default)]
struct InvertableSet {
    /// 0 none, 1 single, 2 multiple.
    state: u8,
    tags: Vec<String>,
}
impl InvertableSet {
    fn can_parse_positive(&self) -> bool {
        self.state == 0
    }
    fn can_parse_negative(&self) -> bool {
        self.state != 1
    }
    fn can_parse_any_tag(&self) -> bool {
        self.can_parse_negative()
    }
    fn can_parse_tag(&self, tag: &str) -> bool {
        self.can_parse_any_tag() && !self.tags.iter().any(|t| t == tag)
    }
    fn can_parse_any(&self) -> bool {
        self.state != 1
    }
    fn can_parse_element(&self, inverted: bool) -> bool {
        if inverted {
            self.can_parse_negative()
        } else {
            self.can_parse_positive()
        }
    }
    fn mark_element(&mut self, inverted: bool) {
        self.state = if inverted { 2 } else { 1 };
    }
    fn mark_tag(&mut self, tag: String) {
        self.state = 2;
        self.tags.push(tag);
    }
}

/// The suggestion function the parser last set.
#[derive(Clone, Debug)]
enum Sugg {
    Nothing,
    NameOrSelector,
    Name,
    Selector,
    OpenOptions,
    OptionsKeyOrClose,
    OptionsKey,
    OptionsNextOrClose,
    Sort,
    GameMode,
    Type,
}

/// EntitySelectorParser over a reader.
struct SelectorParser<'r, 'a> {
    reader: &'r mut Reader<'a>,
    reg: &'r Registries,
    allow_selectors: bool,
    s: Selector,
    sugg: Sugg,
    start_position: usize,
    current_entity: bool,
    has_distance: bool,
    has_level: bool,
    has_rot_x: bool,
    has_rot_y: bool,
    name_option: InvertableSet,
    limited: bool,
    counted: bool,
    sorted: bool,
    gamemode_option: InvertableSet,
    team_option: InvertableSet,
    type_option: InvertableSet,
    scores_option: bool,
    advancements_option: bool,
}

/// The per-kind defaults vanilla's EntitySelectorParser installs
/// before options (`@a`/`@e` unbounded, `@p`/`@n` nearest one, `@r`
/// random one, `@s` the current entity). Single owner: this parser
/// and the Bedrock entry [`from_bedrock`] both apply them here;
/// `src/commands.rs` keeps no copy of the table.
/// Returns `false` for an unknown kind letter, leaving `s` untouched.
fn apply_kind_defaults(s: &mut Selector, kind: char) -> bool {
    // Bedrock kinds are case-insensitive (production lower-cases the
    // whole `@`-token); the record always carries the canonical letter.
    let kind = kind.to_ascii_lowercase();
    // Deterministic on a reused record too: `@a`/`@e`/`@s` carry the
    // arbitrary default sort (as the Bedrock entry writes),
    // never a stale sort from a previous kind.
    if matches!(kind, 'a' | 'e' | 'n' | 'p' | 'r' | 's') {
        s.sort = Sort::Arbitrary;
        // A reused record must not keep the previous kind's player
        // default (duplicated for `@a` after `@p`, or narrowing
        // `@e` after `@a`); the arms below re-add it where the new
        // kind carries it. An explicit negated/tag type is kept.
        s.types
            .retain(|(t, neg)| *neg || t != "minecraft:player");
        s.token = None;
        // A kind selector is not the previous record's bare
        // name/UUID either: keeping them would let a reused
        // record still resolve by that identity beside the kind.
        s.player_name = None;
        s.uuid = None;
    }
    match kind {
        'a' => {
            s.limit = usize::MAX;
            s.include_entities = false;
            s.types.push(("minecraft:player".into(), false));
        }
        'e' => {
            s.limit = usize::MAX;
            s.include_entities = true;
        }
        'n' => {
            s.limit = 1;
            s.include_entities = true;
            s.sort = Sort::Nearest;
        }
        'p' => {
            s.limit = 1;
            s.include_entities = false;
            s.sort = Sort::Nearest;
            s.types.push(("minecraft:player".into(), false));
        }
        'r' => {
            s.limit = 1;
            s.include_entities = false;
            s.sort = Sort::Random;
            s.types.push(("minecraft:player".into(), false));
        }
        's' => {
            s.limit = 1;
            s.include_entities = true;
        }
        _ => return false,
    }
    s.kind = kind;
    true
}

/// Intersect a Java range option with bounds a Bedrock alias already
/// folded in (either order narrows, never overwrites/widens).
fn intersect_double(a: Option<DoubleRange>, b: DoubleRange) -> Option<DoubleRange> {
    match a {
        Some(x) => Some((
            match (x.0, b.0) {
                (Some(p), Some(q)) => Some(p.max(q)),
                (p, q) => p.or(q),
            },
            match (x.1, b.1) {
                (Some(p), Some(q)) => Some(p.min(q)),
                (p, q) => p.or(q),
            },
        )),
        None => Some(b),
    }
}
fn intersect_int(a: Option<IntRange>, b: IntRange) -> Option<IntRange> {
    match a {
        Some(x) => Some((
            match (x.0, b.0) {
                (Some(p), Some(q)) => Some(p.max(q)),
                (p, q) => p.or(q),
            },
            match (x.1, b.1) {
                (Some(p), Some(q)) => Some(p.min(q)),
                (p, q) => p.or(q),
            },
        )),
        None => Some(b),
    }
}

/// Fold one Bedrock single bound (`r=`/`rm=`/`rx=`/...) into a range,
/// stricter bound winning on repeats. A non-finite bound fails closed
/// as an impossible range instead of widening to everyone.
fn merge_bound(slot: &mut Option<DoubleRange>, value: f64, is_min: bool) {
    if !value.is_finite() {
        *slot = Some((Some(1.0), Some(0.0)));
        return;
    }
    let range = slot.get_or_insert((None, None));
    if is_min {
        range.0 = Some(range.0.map_or(value, |lo| lo.max(value)));
    } else {
        range.1 = Some(range.1.map_or(value, |hi| hi.min(value)));
    }
}

/// `str::to_lowercase` without the allocation in the common case:
/// an already-lowercase ASCII id (the spelling selectors are
/// normally written in) borrows as-is. Non-ASCII input keeps the
/// exact Unicode fold, so canonicalisation is unchanged.
fn lowercase_cow(s: &str) -> Cow<'_, str> {
    if s.is_ascii() && !s.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Borrowed(s)
    } else {
        Cow::Owned(s.to_lowercase())
    }
}

/// `read_identifier` with the Bedrock entry's case
/// rule: [`from_bedrock`] lower-cases `type=` ids/tags and runs
/// `predicate=`/`advancements=` ids through `parse_identifier`
/// (which canonicalises case), so an upper-case identifier value resolves
/// to the same record instead of failing Java's lowercase-only
/// identifier read. Validation is unchanged — the lower-cased text
/// still goes through `parse_identifier`, and an invalid id errors
/// with the cursor rolled back, exactly as `read_identifier` does.
fn read_identifier_any_case(reader: &mut Reader) -> CmdResult<String> {
    let start = reader.cursor;
    let bytes = reader.string.as_bytes();
    let mut end = start;
    while bytes.get(end).is_some_and(|&b| {
        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':' | b'/')
    }) {
        end += 1;
    }
    // The scanned slice is ASCII by construction, so the
    // borrowed lowercase form is the same text `to_ascii_lowercase`
    // allocated for every identifier read.
    let lowered = lowercase_cow(&reader.string[start..end]);
    match parse_identifier(&lowered) {
        Some(id) => {
            reader.cursor = end;
            Ok(id)
        }
        None => {
            reader.cursor = start;
            Err(CommandError::tr_at("argument.id.invalid", &[], reader))
        }
    }
}

fn rollback(
    reader: &mut Reader,
    start: usize,
    key: &str,
    args: &[&dyn std::fmt::Display],
) -> CommandError {
    reader.cursor = start;
    CommandError::tr_at(key, args, reader)
}

impl<'r, 'a> SelectorParser<'r, 'a> {
    fn new(reader: &'r mut Reader<'a>, reg: &'r Registries, allow_selectors: bool) -> Self {
        Self {
            reader,
            reg,
            allow_selectors,
            s: Selector::default(),
            sugg: Sugg::Nothing,
            start_position: 0,
            current_entity: false,
            has_distance: false,
            has_level: false,
            has_rot_x: false,
            has_rot_y: false,
            name_option: InvertableSet::default(),
            limited: false,
            counted: false,
            sorted: false,
            gamemode_option: InvertableSet::default(),
            team_option: InvertableSet::default(),
            type_option: InvertableSet::default(),
            scores_option: false,
            advancements_option: false,
        }
    }

    fn parse_internal(&mut self) -> CmdResult<()> {
        self.start_position = self.reader.cursor;
        self.sugg = Sugg::NameOrSelector;
        if self.reader.can_read() && self.reader.peek() == '@' {
            if !self.allow_selectors {
                return Err(CommandError::tr_at(
                    "argument.entity.selector.not_allowed",
                    &[],
                    self.reader,
                ));
            }
            self.reader.skip();
            self.parse_selector()?;
        } else {
            self.parse_name_or_uuid()?;
        }
        Ok(())
    }

    fn into_parsed(mut self) -> CmdResult<Selector> {
        self.parse_internal()?;
        Ok(self.s)
    }

    fn parse_selector(&mut self) -> CmdResult<()> {
        self.sugg = Sugg::Selector;
        if !self.reader.can_read() {
            return Err(CommandError::tr_at(
                "argument.entity.selector.missing",
                &[],
                self.reader,
            ));
        }
        let start = self.reader.cursor;
        // A mod's token is a whole word (`@allies`), so it is looked up before vanilla's letter:
        // `@allies` is not `@a`, and an unregistered word falls back to the letter.
        // Bedrock's `@initiator` is the same whole-word shape: the token
        // record the Bedrock entry writes (kind 'e', token kept,
        // unbounded; the caller supplies the initiator as the pool).
        let string: &'a str = self.reader.string;
        let word_len = string[start..]
            .bytes()
            .take_while(|b| b.is_ascii_alphabetic() || b.is_ascii_digit() || *b == b'_')
            .count();
        let word = &string[start..start + word_len];
        // The Bedrock caller lower-cases the whole `@`-token, so `@INITIATOR`
        // and a mod token typed in any case resolve to the canonical
        // name (cursor still advances over the typed word). Compare
        // case-insensitively in place: lower-casing the word first
        // allocated a `String` on every selector parse, and a token
        // registered with upper-case letters (the spelling
        // `fill_selectors` suggests) never equalled its own
        // lower-cased form, so the suggested `@Allies` fell back to
        // the `@a` letter and failed on the leftover word.
        let mod_token = self
            .reg
            .selector_tokens
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(word));
        if let Some(token) = mod_token {
            self.reader.cursor = start + word_len;
            let s = &mut self.s;
            s.kind = 'e';
            s.token = Some(token.name.clone());
            s.limit = token.limit;
            s.sort = Sort::named(token.sort).unwrap_or_default();
            s.include_entities = !token.players_only;
            if token.players_only {
                s.types.push(("minecraft:player".into(), false));
            }
        } else if word.eq_ignore_ascii_case("initiator") {
            self.reader.cursor = start + word_len;
            let s = &mut self.s;
            s.kind = 'e';
            s.token = Some("initiator".to_owned());
            s.limit = usize::MAX;
            s.include_entities = true;
        } else {
            let kind = self.reader.read();
            if !apply_kind_defaults(&mut self.s, kind) {
                self.reader.cursor = start;
                return Err(CommandError::tr_at(
                    "argument.entity.selector.unknown",
                    &[&format!("@{kind}")],
                    self.reader,
                ));
            }
            self.current_entity = kind.eq_ignore_ascii_case(&'s');
        }
        self.sugg = Sugg::OpenOptions;
        if self.reader.can_read() && self.reader.peek() == '[' {
            self.reader.skip();
            self.sugg = Sugg::OptionsKeyOrClose;
            self.parse_options()?;
        }
        Ok(())
    }

    fn parse_name_or_uuid(&mut self) -> CmdResult<()> {
        if self.reader.can_read() {
            self.sugg = Sugg::Name;
        }
        let start = self.reader.cursor;
        let name = self.reader.read_string()?;
        // A UUID selects by entityUUID alone: findEntities looks a
        // playerName up first, among the players only.
        if let Some(uuid) = horizon_core::text::parse_java_uuid(&name) {
            self.s.uuid = Some(uuid);
            self.s.include_entities = true;
        } else {
            if name.is_empty() || name.encode_utf16().count() > 16 {
                self.reader.cursor = start;
                return Err(CommandError::tr_at(
                    "argument.entity.invalid",
                    &[],
                    self.reader,
                ));
            }
            self.s.include_entities = false;
            self.s.player_name = Some(name);
        }
        self.s.kind = '\0';
        self.s.limit = 1;
        Ok(())
    }

    fn option_usable(&self, option: &str) -> Option<bool> {
        Some(match option {
            "name" => self.name_option.can_parse_any(),
            "distance" => !self.has_distance,
            "level" => !self.has_level,
            "x" => self.s.pos[0].is_none(),
            "y" => self.s.pos[1].is_none(),
            "z" => self.s.pos[2].is_none(),
            "dx" => self.s.delta[0].is_none(),
            "dy" => self.s.delta[1].is_none(),
            "dz" => self.s.delta[2].is_none(),
            "x_rotation" => !self.has_rot_x,
            "y_rotation" => !self.has_rot_y,
            "limit" => !self.current_entity && !self.limited,
            "sort" => !self.current_entity && !self.sorted,
            "gamemode" => self.gamemode_option.can_parse_any(),
            "team" => self.team_option.can_parse_any(),
            "type" => self.type_option.can_parse_any(),
            "tag" | "nbt" | "predicate" => true,
            // Bedrock aliases (see the module header): `c=` once, like
            // `limit=`/`sort=`; the bound aliases merge on repeats.
            "c" => !self.current_entity && !self.counted,
            "m" => self.gamemode_option.can_parse_any(),
            "r" | "rm" | "l" | "lm" | "rx" | "rxm" | "ry" | "rym" => true,
            "scores" => !self.scores_option,
            "advancements" => !self.advancements_option,
            _ => return None,
        })
    }

    fn can_use(&self, option: &str) -> bool {
        self.option_usable(option).unwrap_or(true)
    }

    fn parse_options(&mut self) -> CmdResult<()> {
        self.sugg = Sugg::OptionsKey;
        self.reader.skip_whitespace();
        while self.reader.can_read() && self.reader.peek() != ']' {
            self.reader.skip_whitespace();
            let start = self.reader.cursor;
            let key: Cow<'a, str> =
                if self.reader.can_read() && matches!(self.reader.peek(), '"' | '\'') {
                    Cow::Owned(self.reader.read_string()?)
                } else {
                    Cow::Borrowed(self.reader.read_unquoted_string())
                };
            match self.option_usable(&key) {
                None => {
                    return Err(rollback(
                        self.reader,
                        start,
                        "argument.entity.options.unknown",
                        &[&key],
                    ));
                }
                Some(false) => {
                    return Err(rollback(
                        self.reader,
                        start,
                        "argument.entity.options.inapplicable",
                        &[&key],
                    ));
                }
                Some(true) => {}
            }
            self.reader.skip_whitespace();
            if !self.reader.can_read() || self.reader.peek() != '=' {
                return Err(rollback(
                    self.reader,
                    start,
                    "argument.entity.options.valueless",
                    &[&key],
                ));
            }
            self.reader.skip();
            self.reader.skip_whitespace();
            self.sugg = Sugg::Nothing;
            self.handle(&key)?;
            self.reader.skip_whitespace();
            self.sugg = Sugg::OptionsNextOrClose;
            if self.reader.can_read() {
                if self.reader.peek() != ',' {
                    if self.reader.peek() != ']' {
                        return Err(CommandError::tr_at(
                            "argument.entity.options.unterminated",
                            &[],
                            self.reader,
                        ));
                    }
                    break;
                }
                self.reader.skip();
                self.sugg = Sugg::OptionsKey;
            }
        }
        if self.reader.can_read() {
            self.reader.skip();
            self.sugg = Sugg::Nothing;
            Ok(())
        } else {
            Err(CommandError::tr_at(
                "argument.entity.options.unterminated",
                &[],
                self.reader,
            ))
        }
    }

    fn should_invert(&mut self) -> bool {
        self.reader.skip_whitespace();
        if self.reader.can_read() && self.reader.peek() == '!' {
            self.reader.skip();
            self.reader.skip_whitespace();
            true
        } else {
            false
        }
    }
    fn is_tag(&mut self) -> bool {
        self.reader.skip_whitespace();
        if self.reader.can_read() && self.reader.peek() == '#' {
            self.reader.skip();
            self.reader.skip_whitespace();
            true
        } else {
            false
        }
    }

    fn handle(&mut self, key: &str) -> CmdResult<()> {
        match key {
            "name" => {
                let start = self.reader.cursor;
                let inverted = self.should_invert();
                let name = self.reader.read_string()?;
                if name.is_empty() {
                    // An empty name is junk, as empty `type=`/
                    // `predicate=` already are: nobody is named
                    // "", so `name=!` passed everyone instead of
                    // excluding anyone. (Unlike `tag=!`/`team=!`,
                    // there is no any-name form.)
                    return Err(rollback(
                        self.reader,
                        start,
                        "argument.entity.options.name.invalid",
                        &[],
                    ));
                }
                if !self.name_option.can_parse_element(inverted) {
                    return Err(rollback(
                        self.reader,
                        start,
                        "argument.entity.options.inapplicable",
                        &[&"name"],
                    ));
                }
                self.name_option.mark_element(inverted);
                self.s.names.push((name, inverted));
            }
            "distance" => {
                let start = self.reader.cursor;
                let value = read_double_bounds(self.reader)?;
                if value.0.is_some_and(|v| v < 0.0) || value.1.is_some_and(|v| v < 0.0) {
                    return Err(rollback(
                        self.reader,
                        start,
                        "argument.entity.options.distance.negative",
                        &[],
                    ));
                }
                self.s.distance = intersect_double(self.s.distance, value);
                self.has_distance = true;
            }
            "level" => {
                let start = self.reader.cursor;
                let value = read_int_bounds(self.reader)?;
                if value.0.is_some_and(|v| v < 0) || value.1.is_some_and(|v| v < 0) {
                    return Err(rollback(
                        self.reader,
                        start,
                        "argument.entity.options.level.negative",
                        &[],
                    ));
                }
                self.s.level = intersect_int(self.s.level, value);
                self.has_level = true;
                // No include_entities clear (see module header).
            }
            "x" | "y" | "z" => {
                let i = usize::from(key.as_bytes()[0] - b'x');
                self.s.pos[i] = Some(self.reader.read_double()?);
            }
            "dx" | "dy" | "dz" => {
                let i = usize::from(key.as_bytes()[1] - b'x');
                self.s.delta[i] = Some(self.reader.read_double()?);
            }
            "x_rotation" | "y_rotation" => {
                let (lo, hi) = read_float_bounds(self.reader)?;
                let range = (lo.map(f64::from), hi.map(f64::from));
                if key == "x_rotation" {
                    self.s.x_rotation = intersect_double(self.s.x_rotation, range);
                    self.has_rot_x = true;
                } else {
                    self.s.y_rotation = intersect_double(self.s.y_rotation, range);
                    self.has_rot_y = true;
                }
            }
            "limit" => {
                let start = self.reader.cursor;
                let count = self.reader.read_int()?;
                if count < 1 {
                    return Err(rollback(
                        self.reader,
                        start,
                        "argument.entity.options.limit.toosmall",
                        &[],
                    ));
                }
                // An explicit limit truncates a Bedrock `c=` count
                // afterwards, whichever order they were written in.
                let count = count as usize;
                self.s.limit = if self.counted {
                    self.s.limit.min(count)
                } else {
                    count
                };
                self.limited = true;
            }
            "sort" => {
                let start = self.reader.cursor;
                let name = self.reader.read_unquoted_string();
                self.sugg = Sugg::Sort;
                let sort = match Sort::named(name) {
                    Some(sort) => sort,
                    None => {
                        return Err(rollback(
                            self.reader,
                            start,
                            "argument.entity.options.sort.irreversible",
                            &[&name],
                        ));
                    }
                };
                // A Bedrock `c=` count owns the ordering whichever
                // order the options were written in (production's
                // `selector_filter` returns from its `c=` branch
                // before ever consulting `sort=`); an explicit
                // `sort=` beside it is validated, not applied, and
                // never an inapplicable-option error in one order
                // only. `sorted` tracks explicit `sort=` alone, so a
                // second one still errors.
                if !self.counted {
                    self.s.sort = sort;
                }
                self.sorted = true;
            }
            "gamemode" | "m" => {
                self.sugg = Sugg::GameMode;
                let start = self.reader.cursor;
                let inverted = self.should_invert();
                if !self.gamemode_option.can_parse_element(inverted) {
                    return Err(rollback(
                        self.reader,
                        start,
                        "argument.entity.options.inapplicable",
                        &[&key],
                    ));
                }
                let name = self.reader.read_unquoted_string();
                // The Bedrock entry folds `gamemode=` and `m=` in one arm
                // through the Bedrock name/id/short-form owner, so
                // both keys canonicalise identically; junk still
                // errors, exactly as the `m=` arm does.
                let Some(mode) = GameMode::from_bedrock_command_name(name) else {
                    return Err(rollback(
                        self.reader,
                        start,
                        "argument.entity.options.mode.invalid",
                        &[&name],
                    ));
                };
                // No include_entities clear (see module header);
                // same rule the Bedrock `m=` alias already follows.
                self.s.gamemodes.push((mode.name().to_owned(), inverted));
                self.gamemode_option.mark_element(inverted);
            }
            "team" => {
                let start = self.reader.cursor;
                let inverted = self.should_invert();
                let name = self.reader.read_unquoted_string().to_owned();
                if !self.team_option.can_parse_element(inverted) {
                    return Err(rollback(
                        self.reader,
                        start,
                        "argument.entity.options.inapplicable",
                        &[&"team"],
                    ));
                }
                self.s.teams.push((name, inverted));
                self.team_option.mark_element(inverted);
            }
            "type" => {
                self.sugg = Sugg::Type;
                let start = self.reader.cursor;
                let inverted = self.should_invert();
                if self.is_tag() {
                    if !self.type_option.can_parse_any_tag() {
                        return Err(rollback(
                            self.reader,
                            start,
                            "argument.entity.options.inapplicable",
                            &[&"type"],
                        ));
                    }
                    let id = read_identifier_any_case(self.reader)?;
                    if !self.type_option.can_parse_tag(&id) {
                        return Err(rollback(
                            self.reader,
                            start,
                            "argument.entity.options.inapplicable",
                            &[&"type"],
                        ));
                    }
                    self.s.types.push((format!("#{id}"), inverted));
                    self.type_option.mark_tag(id);
                } else {
                    if !self.type_option.can_parse_element(inverted) {
                        return Err(rollback(
                            self.reader,
                            start,
                            "argument.entity.options.inapplicable",
                            &[&"type"],
                        ));
                    }
                    let id = read_identifier_any_case(self.reader)?;
                    let types = self.reg.ids("minecraft:entity_type");
                    if !types.is_empty() && !types.contains(&id) {
                        return Err(rollback(
                            self.reader,
                            start,
                            "argument.entity.options.type.invalid",
                            &[&id],
                        ));
                    }
                    if id == "minecraft:player" && !inverted {
                        self.s.include_entities = false;
                    }
                    if !inverted {
                        // limitToType replaces the player type of @a/@p/@r.
                        self.s.types.retain(|(t, n)| *n || t.starts_with('#'));
                    }
                    self.s.types.push((id, inverted));
                    self.type_option.mark_element(inverted);
                }
            }
            "tag" => {
                let inverted = self.should_invert();
                let tag = self.reader.read_unquoted_string().to_owned();
                self.s.tags.push((tag, inverted));
            }
            "nbt" => {
                let inverted = self.should_invert();
                let start = self.reader.cursor;
                super::snbt::parse_compound_argument(self.reader)?;
                let text = self.reader.string[start..self.reader.cursor].to_owned();
                self.s.nbt.push((text, inverted));
            }
            "scores" => {
                let r = &mut *self.reader;
                r.expect('{')?;
                let mut expected = Vec::new();
                loop {
                    r.skip_whitespace();
                    if !r.can_read() || r.peek() == '}' {
                        break;
                    }
                    let name = r.read_unquoted_string().to_owned();
                    if name.is_empty() {
                        // An empty objective's default score 0 would
                        // match everyone; vanilla names are required.
                        return Err(CommandError::tr_at(
                            "argument.entity.options.scores.invalid",
                            &[],
                            r,
                        ));
                    }
                    r.skip_whitespace();
                    r.expect('=')?;
                    r.skip_whitespace();
                    let value = read_int_bounds(r)?;
                    expected.push((name, value));
                    r.skip_whitespace();
                    if r.can_read() && r.peek() == ',' {
                        r.skip();
                    } else if !r.can_read() || r.peek() != '}' {
                        // Entries are comma-separated: without the
                        // comma (`{kills=1 deaths=2}`) this loop
                        // used to read the next entry anyway, while
                        // the tolerant fold read the whole piece as
                        // one junk range and matched none -- the
                        // same written selector folded two ways
                        // depending on an unrelated repeat forcing
                        // that fold. A trailing comma (spaced or
                        // not) stays accepted, as there.
                        return Err(CommandError::tr_at(
                            "argument.entity.options.scores.invalid",
                            &[],
                            r,
                        ));
                    }
                }
                r.expect('}')?;
                self.s.scores.extend(expected);
                self.scores_option = true;
            }
            "advancements" => {
                let r = &mut *self.reader;
                r.expect('{')?;
                let mut parsed = Vec::new();
                loop {
                    r.skip_whitespace();
                    if !r.can_read() || r.peek() == '}' {
                        break;
                    }
                    let id = read_identifier_any_case(r)?;
                    r.skip_whitespace();
                    r.expect('=')?;
                    r.skip_whitespace();
                    let cond = if r.can_read() && r.peek() == '{' {
                        r.skip();
                        let mut criteria = Vec::new();
                        loop {
                            r.skip_whitespace();
                            if !r.can_read() || r.peek() == '}' {
                                break;
                            }
                            let name = r.read_unquoted_string().to_owned();
                            if name.is_empty() {
                                return Err(CommandError::tr_at(
                                    "argument.entity.options.advancements.invalid",
                                    &[],
                                    r,
                                ));
                            }
                            r.skip_whitespace();
                            r.expect('=')?;
                            r.skip_whitespace();
                            let done = r.read_unquoted_string();
                            let done = match done {
                                "true" => true,
                                "false" => false,
                                _ => return Err(CommandError::tr_at(
                                    "argument.entity.options.advancements.invalid",
                                    &[],
                                    r,
                                )),
                            };
                            // A criterion repeated with the opposite
                            // state can never hold both ways; keeping
                            // both entries let the caller's
                            // any-true-criterion collapse read
                            // `{a=true,a=false}` as simply "has the
                            // advancement" and pass its holders.
                            if criteria
                                .iter()
                                .any(|(prev, prev_done)| *prev == name && *prev_done != done)
                            {
                                return Err(CommandError::tr_at(
                                    "argument.entity.options.advancements.invalid",
                                    &[],
                                    r,
                                ));
                            }
                            criteria.push((name, done));
                            r.skip_whitespace();
                            if r.can_read() && r.peek() == ',' {
                                r.skip();
                            } else if !r.can_read() || r.peek() != '}' {
                                // Comma-separated, as `scores=`
                                // above: a missing comma used to
                                // fold here and match none in the
                                // tolerant fold.
                                return Err(CommandError::tr_at(
                                    "argument.entity.options.advancements.invalid",
                                    &[],
                                    r,
                                ));
                            }
                        }
                        r.expect('}')?;
                        AdvCondition::Criteria(criteria)
                    } else {
                        match r.read_unquoted_string() {
                            "true" => AdvCondition::Done(true),
                            "false" => AdvCondition::Done(false),
                            _ => return Err(CommandError::tr_at(
                                "argument.entity.options.advancements.invalid",
                                &[],
                                r,
                            )),
                        }
                    };
                    parsed.push((id, cond));
                    r.skip_whitespace();
                    if r.can_read() && r.peek() == ',' {
                        r.skip();
                    } else if !r.can_read() || r.peek() != '}' {
                        // Comma-separated, as `scores=` above.
                        return Err(CommandError::tr_at(
                            "argument.entity.options.advancements.invalid",
                            &[],
                            r,
                        ));
                    }
                }
                r.expect('}')?;
                self.s.advancements.extend(parsed);
                self.advancements_option = true;
                // No include_entities clear (see module header).
            }
            "predicate" => {
                let inverted = self.should_invert();
                let id = read_identifier_any_case(self.reader)?;
                self.s.predicates.push((id, inverted));
            }
            // Bedrock aliases: fold into the same fields as their
            // Java counterparts, intersecting in either order.
            "c" => {
                let count = i64::from(self.reader.read_int()?);
                let n = count.unsigned_abs() as usize;
                self.s.sort = if count < 0 {
                    Sort::Furthest
                } else {
                    Sort::Nearest
                };
                self.s.limit = if self.limited {
                    self.s.limit.min(n)
                } else {
                    n
                };
                self.counted = true;
            }
            "r" | "rm" => {
                let value = self.reader.read_double()?;
                // A negative distance bound is match-none, as
                // `distance=`/`level=` negative bounds already are;
                // `rm=-5` alone must not widen to everyone.
                if value < 0.0 {
                    self.s.distance = Some((Some(1.0), Some(0.0)));
                } else {
                    merge_bound(&mut self.s.distance, value, key == "rm");
                }
            }
            "l" | "lm" => {
                let value = self.reader.read_int()?;
                if value < 0 {
                    self.s.level = Some((Some(1), Some(0)));
                    return Ok(());
                }
                let range = self.s.level.get_or_insert((None, None));
                if key == "lm" {
                    range.0 = Some(range.0.map_or(value, |lo| lo.max(value)));
                } else {
                    range.1 = Some(range.1.map_or(value, |hi| hi.min(value)));
                }
            }
            "rx" | "rxm" => {
                let value = self.reader.read_double()?;
                merge_bound(&mut self.s.x_rotation, value, key == "rxm");
            }
            "ry" | "rym" => {
                let value = self.reader.read_double()?;
                merge_bound(&mut self.s.y_rotation, value, key == "rym");
            }
            _ => {}
        }
        Ok(())
    }

    fn fill_selectors(builder: &mut SuggestionsBuilder, reg: &Registries) {
        for (s, tip) in SELECTOR_KINDS {
            builder.suggest_tooltip(s, horizon_client_core::lang::get(tip));
        }
        // Bedrock's NPC-dialogue initiator, which `parse_selector`
        // accepts as a whole word; no Java lang key exists for it.
        builder.suggest_tooltip(
            "@initiator",
            horizon_client_core::lang::get_or(
                "argument.entity.selector.initiator",
                "NPC dialogue initiator",
            ),
        );
        for token in &reg.selector_tokens {
            builder.suggest_tooltip(
                format!("@{}", token.name),
                horizon_client_core::lang::get(&token.tooltip),
            );
        }
    }

    /// EntitySelectorParser.fillSuggestions: `names` adds the name
    /// candidates (online players for most arguments).
    fn fill_suggestions(
        &self,
        builder: &mut SuggestionsBuilder,
        names: &dyn Fn(&mut SuggestionsBuilder),
    ) {
        let mut b = builder.offset(self.reader.cursor);
        match self.sugg {
            Sugg::Nothing => {}
            Sugg::NameOrSelector => {
                names(&mut b);
                if self.allow_selectors {
                    Self::fill_selectors(&mut b, self.reg);
                }
            }
            Sugg::Name => {
                let mut sub = b.offset(self.start_position);
                names(&mut sub);
                b.add(sub);
            }
            Sugg::Selector => {
                let mut sub = b.offset(b.start - 1);
                Self::fill_selectors(&mut sub, self.reg);
                b.add(sub);
            }
            Sugg::OpenOptions => b.suggest("["),
            Sugg::OptionsKeyOrClose => {
                b.suggest("]");
                self.suggest_names(&mut b);
            }
            Sugg::OptionsKey => self.suggest_names(&mut b),
            Sugg::OptionsNextOrClose => {
                b.suggest(",");
                b.suggest("]");
            }
            Sugg::Sort => b.suggest_matching(["nearest", "furthest", "random", "arbitrary"]),
            Sugg::GameMode => {
                let state = &self.gamemode_option;
                let mut prefix = b.remaining_lower();
                let mut add_normal = state.can_parse_positive();
                let mut add_inverted = state.can_parse_negative();
                if !prefix.is_empty() {
                    if prefix.starts_with('!') {
                        add_normal = false;
                        prefix.remove(0);
                    } else {
                        add_inverted = false;
                    }
                }
                for mode in GameMode::ALL {
                    if mode.name().starts_with(&prefix) {
                        if add_inverted {
                            b.suggest(format!("!{}", mode.name()));
                        }
                        if add_normal {
                            b.suggest(mode.name());
                        }
                    }
                }
            }
            Sugg::Type => {
                let state = &self.type_option;
                let types = self.reg.ids("minecraft:entity_type");
                if state.can_parse_negative() {
                    suggest_resources(&mut b, types, "!");
                }
                if state.can_parse_positive() {
                    suggest_resources(&mut b, types, "");
                }
                if state.can_parse_any_tag() {
                    let tags: Vec<String> = self
                        .reg
                        .tags("minecraft:entity_type")
                        .iter()
                        .filter(|t| state.can_parse_tag(t))
                        .cloned()
                        .collect();
                    if !tags.is_empty() {
                        suggest_resources(&mut b, &tags, "#");
                        suggest_resources(&mut b, &tags, "!#");
                    }
                }
            }
        }
        builder.add(b);
    }

    fn suggest_names(&self, b: &mut SuggestionsBuilder) {
        let lower = b.remaining_lower();
        for o in OPTIONS {
            if self.can_use(o) && o.starts_with(&lower) {
                b.suggest_tooltip(
                    format!("{o}="),
                    horizon_client_core::lang::get(&format!(
                        "argument.entity.options.{o}.description"
                    )),
                );
            }
        }
        for (alias, described_by) in BEDROCK_ALIAS_OPTIONS {
            if self.can_use(alias) && alias.starts_with(&lower) {
                b.suggest_tooltip(
                    format!("{alias}="),
                    horizon_client_core::lang::get(&format!(
                        "argument.entity.options.{described_by}.description"
                    )),
                );
            }
        }
    }
}

/// Parse a selector from `reader` (EntitySelectorParser.parse).
pub(crate) fn parse(reader: &mut Reader, reg: &Registries, allow_selectors: bool) -> CmdResult<Selector> {
    SelectorParser::new(reader, reg, allow_selectors).into_parsed()
}

/// Re-parse the text from `builder.start` and fill the selector suggestions.
pub(crate) fn suggest(
    builder: &mut SuggestionsBuilder,
    reg: &Registries,
    names: &dyn Fn(&mut SuggestionsBuilder),
) {
    let mut reader = Reader {
        string: builder.input,
        cursor: builder.start,
    };
    let mut parser = SelectorParser::new(&mut reader, reg, reg.permission >= 2);
    let _ = parser.parse_internal();
    parser.fill_suggestions(builder, names);
}

/// Option keys [`SelectorParser`] itself folds (Java options plus the
/// Bedrock aliases). Anything else — `family=`/`hasitem=` parked
/// beside the record, unknown keys the tolerant reading ignores —
/// stays out of the reconstructed token. Derived from [`OPTIONS`]
/// and [`BEDROCK_ALIAS_OPTIONS`] rather than hand-listed a second
/// time: a key added to the parser/suggestions but forgotten here
/// would be dropped from the reconstructed Bedrock token and widen
/// the match to everyone, with nothing failing to compile.
// The length is written out so growing either table without
// updating it fails const evaluation instead of silently
// truncating the derived key set.
const BEDROCK_PARSED_KEYS: [&str; 31] = {
    let mut keys = [""; 31];
    let mut i = 0;
    while i < OPTIONS.len() {
        keys[i] = OPTIONS[i];
        i += 1;
    }
    let mut j = 0;
    while j < BEDROCK_ALIAS_OPTIONS.len() {
        keys[i] = BEDROCK_ALIAS_OPTIONS[j].0;
        i += 1;
        j += 1;
    }
    keys
};

/// The option key as [`SelectorParser`] reads it: `parse_options`
/// skips whitespace around the key and accepts a quoted key
/// (`@e["name"=Alice]`), so the Bedrock entry must recognise the
/// same spellings. Matching the raw tokenised key instead dropped
/// a quoted/whitespace-padded constraint entirely — `@e["name"=…]`
/// widened to everyone and `@e["haspermission"=…]` escaped the
/// fail-closed rule below. Only the outside is trimmed: whitespace
/// inside the quotes stays part of the key, exactly as the
/// parser's `read_string` leaves it (an unknown option there).
fn bedrock_key(key: &str) -> &str {
    let key = key.trim();
    match key.as_bytes() {
        [b'"', .., b'"'] | [b'\'', .., b'\''] if key.len() >= 2 => &key[1..key.len() - 1],
        _ => key,
    }
}

/// True when a Bedrock arg value carries a comma at the top
/// level — outside any `{...}`/`[...]` nesting and outside
/// quotes. The caller tokenises on top-level commas and strips
/// one pair of surrounding double quotes from the value, so
/// such a comma only arrives here from inside those quotes
/// (`sort="nearest,limit=100"`): spliced verbatim into the
/// reconstructed canonical token it would end the written
/// option and parse the rest as a second, unwritten option,
/// widening `@p` from one target to a hundred. Commas nested
/// in a map/list value (`scores={kills=1,deaths=2}`,
/// `nbt={Health:20f,Air:300s}`) or inside a quoted name
/// (`name="Alice,Bob"`) are part of the one written value.
fn bedrock_value_has_top_level_comma(value: &str) -> bool {
    // Most written values carry no comma at all: the `contains`
    // scan (memchr) settles those without walking the nesting /
    // quote state machine. When a comma is present, scan bytes
    // rather than chars -- every delimiter here is ASCII, and a
    // UTF-8 continuation byte never equals an ASCII byte, so the
    // byte walk decides exactly as the char walk did.
    if !value.as_bytes().contains(&b',') {
        return false;
    }
    let mut depth = 0i32;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for &b in value.as_bytes() {
        if escaped {
            escaped = false;
            continue;
        }
        match quote {
            Some(q) => {
                if b == b'\\' {
                    escaped = true;
                } else if b == q {
                    quote = None;
                }
            }
            None => match b {
                b'"' | b'\'' => quote = Some(b),
                b'{' | b'[' => depth += 1,
                b'}' | b']' => depth -= 1,
                b',' if depth <= 0 => return true,
                _ => {}
            },
        }
    }
    false
}

/// The Bedrock production entry: one already-tokenised Bedrock
/// selector (`kind` like `@e`/`@initiator`/a player name, `args` the
/// `key=value` pairs in written order) as the upstream [`Selector`]
/// record `src/commands.rs` enforces.
///
/// Canonical `@`-tokens are reconstructed and parsed through
/// [`SelectorParser`] itself, so its kind defaults and option folding
/// are what Bedrock commands match on. Forms the strict Java parser
/// rejects keep the legacy Bedrock-tolerant reading in
/// [`from_bedrock_tolerant`] (same file, single owner): repeated
/// options intersect/stricter-wins, junk ranges match all, swapped or
/// non-finite bounds match none, `limit=0`/junk matches none, unknown
/// `@token`s keep their token record, bare names/UUIDs keep their
/// name record however long. `family=`/`hasitem=`/unknown keys are
/// not in the record; the caller enforces the parked pair beside it.
/// Option keys are recognised as the parser reads them (whitespace
/// around the key and a quoted key, [`bedrock_key`]), so a quoted
/// constraint folds — or, for `haspermission=`, fails closed —
/// instead of being dropped into a wider match. A case-variant or
/// malformed-quoted spelling of a known key (`Name=`, `Family=`,
/// `HasPermission=`, `'name"=`) is neither folded by the parser nor
/// seen by the caller under its exact key, so it fails closed
/// rather than dropping the written constraint as an unknown key.
/// `haspermission=`/`has_property=` are not in the record either
/// and the caller has no permission/property data to enforce them,
/// so they fail closed here. `nbt={}` is the identity compound
/// (a subset of every entity's NBT), so it is dropped here and
/// `nbt=!{}` fails closed, instead of the caller's no-data
/// approximation inverting both. The parked `family=`/`hasitem=` pair
/// is enforced by the caller under the exact unquoted key only
/// (`args_all("family")`), so a quoted/padded spelling of either —
/// which the parser reads as that option — would be dropped beside
/// the record and widen to everyone; it fails closed here too, as
/// does a quoted/padded `c=`/`r=`/`rm=` beside an `x=`/`y=`/`z=`
/// origin, and symmetrically a quoted/padded origin beside a
/// `c=`/`r=`/`rm=` (the caller keys its origin ordering/radius on
/// the exact unquoted keys, so the folded record alone would
/// measure from the executor instead of the written origin).
/// A junk exact `r=`/`rm=` beside a written origin and a real
/// `distance=` fails closed for the mirror reason: presence of
/// the exact key moves the caller's radius origin to the
/// written origin, but the junk bound folds no range, so
/// `distance=` -- which the caller measures from the executor
/// unless `r=`/`rm=` supplied the range -- was measured from
/// the origin instead. A padded exact `c=` value beside a
/// written origin fails closed for the mirror reason: the
/// caller parses the count untrimmed, so its origin-ordering
/// branch never runs and the folded count was ordered from
/// the executor instead of the origin. A written `limit=`
/// folding to zero beside an exact `c=` encodes match-none
/// in the distance range too, for the same reason: the
/// caller's count branch truncates by the count and only
/// re-applies a limit it can read under the exact key, so a
/// junk, quoted/padded-key, padded-value, or
/// repeated-behind-a-valid-first limit left a bare record
/// `limit = 0` the count could revive.
/// The same holds
/// for a `family=` value the caller cannot compare verbatim
/// against its bare lowercase family names (it strips a leading
/// `!` and compares the rest exactly): any other spelling —
/// upper-case, whitespace after `!`, quotes, a namespace, empty —
/// never equals a family name, so the negated form passed
/// everyone instead of excluding that family.
pub fn from_bedrock(kind: &str, args: &[(String, String)]) -> Selector {
    let mut sel = from_bedrock_record(kind, args);
    // An empty `nbt={}` compound is the one nbt constraint whose
    // truth needs no snapshot data: it is a subset of every
    // entity's NBT, so the positive form matches everyone and
    // the negated form matches none. Left in the record, the
    // caller's no-data approximation inverted both (`nbt={}`
    // failed closed, `nbt=!{}` passed everyone). Drop the
    // positive identity here; the negated form joins the
    // fail-closed match-none below. The canonical Java parser
    // keeps the entry verbatim -- only this Bedrock entry, whose
    // caller cannot enforce it, folds the identity.
    let empty_nbt = |text: &str| {
        text.trim()
            .strip_prefix('{')
            .and_then(|t| t.strip_suffix('}'))
            .is_some_and(|inner| inner.trim().is_empty())
    };
    let negated_empty_nbt = sel.nbt.iter().any(|(text, neg)| *neg && empty_nbt(text));
    sel.nbt.retain(|(text, neg)| *neg || !empty_nbt(text));
    // A key spelling the caller cannot see beside the record:
    // quotes (matched or not) or padding around a known
    // caller-enforced name. The exact unquoted spelling is
    // the caller's own, so it is not "unseen".
    let unseen = |key: &str, names: &[&str]| {
        let inner = key.trim().trim_matches(['"', '\'']).trim();
        names.contains(&inner) && key != inner
    };
    // A `family=` value in the one spelling the caller enforces:
    // an optional `!` and a bare lowercase family name.
    let canonical_family = |value: &str| {
        let name = value.strip_prefix('!').unwrap_or(value);
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    // A known option under a spelling neither owner reads: the
    // parser's keys are exact lowercase (after the padding/matched
    // quotes `bedrock_key` strips) and the caller looks its parked
    // keys up verbatim, so `Name=`/`Family=`/`HasPermission=` or a
    // malformed-quoted `'name"=` used to fall through as an unknown
    // key and widen to everyone. Quotes/backslashes inside the key
    // (`"na"me"=`, `"name"x=`, `na'me=`, `\"name\"=`) are the same
    // malformed spelling: trimming only the ends left them
    // unknown, so a negated `"na"me"=!Alice` passed everyone.
    // A key still carrying a quote/backslash after `bedrock_key`
    // strips one matched pair is malformed syntax, not a named
    // unknown option, so it fails closed whatever it spells.
    // Whitespace inside matched quotes stays part of the key, so
    // `" name "` remains the unknown option the parser reads,
    // not this case.
    let dropped_known_key = |key: &str| {
        // Fast path for the plain spelling every normally-written
        // key has: no padding, quotes or upper-case, so the
        // normalised form below is the key itself and
        // `bedrock_key(key) != normalized` cannot hold. Skipping
        // it allocated a lower-cased copy of every arg key on
        // every Bedrock selector parse.
        if key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return false;
        }
        if bedrock_key(key).contains(['"', '\'', '\\']) {
            return true;
        }
        // An unquoted key that is not one unquoted word
        // (`na me=`, `name#=`, `name!=`, `haspermission#=`): the
        // parser's key read stops at the whitespace/punctuation
        // and rejects the selector, so it is malformed syntax,
        // not a named unknown option (`bogus=`) the tolerant
        // reading ignores -- ignoring it widened the negated
        // form to everyone. A matched-quoted key is exempt: the
        // parser reads its inner text as the option name, so a
        // quoted unknown (`"bogus key"=`) stays ignored, and the
        // empty key is the separate rule below.
        let trimmed = key.trim();
        let quoted = trimmed.len() >= 2
            && matches!(
                trimmed.as_bytes(),
                [b'"', .., b'"'] | [b'\'', .., b'\'']
            );
        if !quoted
            && !trimmed.is_empty()
            && !trimmed.chars().all(Reader::is_allowed_in_unquoted)
        {
            return true;
        }
        // Drop quote/backslash characters wherever they sit, not
        // only at the ends (see above); the plain-key fast path
        // above keeps this allocation off normally-written keys.
        let normalized: String = key
            .trim()
            .chars()
            .filter(|c| !matches!(c, '"' | '\'' | '\\'))
            .map(|c| c.to_ascii_lowercase())
            .collect();
        (BEDROCK_PARSED_KEYS.contains(&normalized.as_str())
            || matches!(
                normalized.as_str(),
                "family" | "hasitem" | "haspermission" | "has_property"
            ))
            && bedrock_key(key) != normalized
    };
    // An empty/blank/quoted-empty key (`@e[=Alice]`,
    // `@e[""=Alice]`): the canonical parser rejects it as an
    // unknown option, but here it was neither a parsed key nor a
    // dropped known key, so it fell through as an ignored unknown
    // and widened to everyone. It names no option at all, so it
    // is malformed syntax, not a named unknown key (`bogus=`)
    // the tolerant reading keeps ignoring.
    let empty_key =
        |key: &str| key.trim().trim_matches(['"', '\'']).trim().is_empty();
    let has_origin = args
        .iter()
        .any(|(key, _)| matches!(bedrock_key(key), "x" | "y" | "z"));
    let has_count_or_radius = args
        .iter()
        .any(|(key, _)| matches!(bedrock_key(key), "c" | "r" | "rm"));
    // The caller keys its radius origin on the exact `r=`/`rm=`
    // key's presence alone, so a junk exact bound beside a
    // written origin shifted a real `distance=` from the
    // executor to that origin even though it folded no range
    // (`@e[x=100,r=junk,distance=..5]` matched around x=100).
    // Junk alone keeps the legacy reading: no origin in the
    // record, or no distance range to shift, is not this case,
    // and a valid bound beside the junk one did supply the
    // range that moves the origin.
    let junk_radius_shifts_distance = sel.distance.is_some()
        && sel.pos.iter().flatten().any(|v| v.is_finite())
        && {
            let mut exact_radius = args
                .iter()
                .filter(|(key, _)| matches!(key.as_str(), "r" | "rm"))
                .peekable();
            exact_radius.peek().is_some()
                && exact_radius
                    .all(|(_, value)| java_parse_double(value.trim()).is_none())
        };
    // The caller reads an exact `c=` count with an untrimmed
    // long parse (`sel.arg("c")`), so a padded value the quote
    // stripping left behind (`c=" 2"` arrives as ` 2`) never
    // takes its origin-ordering branch: the record folded the
    // count, but ordering fell back to the executor instead of
    // the written origin. Only the first exact `c=` matters --
    // that is the one the caller reads; a padded repeat behind
    // a valid first count still truncates through the record,
    // and without an origin executor ordering is the count's
    // own, so neither is this case.
    let padded_count_beside_origin = has_origin
        && args
            .iter()
            .find(|(key, _)| key == "c")
            .is_some_and(|(_, value)| {
                horizon_core::text::parse_java_long(value).is_none()
                    && java_long_bedrock(value.trim()).is_some()
            });
    // A zero effective limit beside an exact `c=`: the written
    // `limit=`/`c=` that folded to zero (junk/negative/`0`, a
    // quoted/padded key or padded value the caller cannot read
    // back under the exact key, a repeat behind a valid first
    // limit) left only the bare record `limit = 0`, which the
    // caller's count branch could revive to the count (see the
    // doc above). Encode it in the distance range too, as the
    // other match-none cases below already do; a zero limit
    // with no exact `c=` keeps its faithful record, and the
    // `sel.limit` check first keeps the scan off every
    // normally-limited selector.
    let zero_limit_beside_count =
        sel.limit == 0 && args.iter().any(|(key, _)| key == "c");
    if negated_empty_nbt
        || junk_radius_shifts_distance
        || padded_count_beside_origin
        || zero_limit_beside_count
        || args.iter().any(|(key, value)| {
            empty_key(key)
                || dropped_known_key(key)
                || unseen(key, &["haspermission", "has_property", "family", "hasitem"])
                || matches!(bedrock_key(key), "haspermission" | "has_property")
                || (key == "family" && !canonical_family(value))
                || (has_origin && unseen(key, &["c", "r", "rm"]))
                || (has_count_or_radius && unseen(key, &["x", "y", "z"]))
        })
    {
        // Match-none in both encodings, as the tolerant fold's
        // impossible case: `limit = 0` alone could be revived by
        // the caller's `c=` count branch, the impossible distance
        // range is enforced per candidate before any count handling.
        sel.limit = 0;
        sel.distance = Some((Some(1.0), Some(0.0)));
    }
    sel
}

/// The shared empty `Registries` the reconstructed Bedrock token
/// parses against: the Bedrock entry consults no registry contents
/// (no mod tokens, `type=` ids unchecked, as with a fresh default),
/// so building a new default -- dozens of empty collections --
/// on every Bedrock selector parse was pure overhead on the
/// command hot path. One shared immutable instance serves all.
fn empty_registries() -> &'static Registries {
    static EMPTY: std::sync::OnceLock<Registries> = std::sync::OnceLock::new();
    EMPTY.get_or_init(Registries::default)
}

fn from_bedrock_record(kind: &str, args: &[(String, String)]) -> Selector {
    if kind.starts_with('@') {
        // A bare `distance=v` is the legacy ±0.5 window, not the
        // parser's exact range; rewrite it before parsing, clamped
        // at zero (`distance=0.3` is 0..0.8, not a negative bound).
        // A written negative `v` is match-none, which only the
        // tolerant fold expresses.
        // Size the reconstructed token once from the written
        // args (`key=value` plus a separator each, brackets
        // included) instead of growing it through repeated
        // reallocations as options are spliced in.
        let capacity = kind.len()
            + 2
            + args
                .iter()
                .map(|(key, value)| key.len() + value.len() + 2)
                .sum::<usize>();
        let mut token = String::with_capacity(capacity);
        token.push_str(kind);
        let mut first = true;
        let mut parseable = true;
        for (key, value) in args {
            let key = bedrock_key(key);
            if !BEDROCK_PARSED_KEYS.contains(&key) {
                continue;
            }
            if bedrock_value_has_top_level_comma(value) {
                // Never splice this value into the token (see
                // `bedrock_value_has_top_level_comma`): the
                // tolerant fold reads it as the one written
                // option, junk and all, instead of letting its
                // comma inject a second option.
                parseable = false;
            }
            // Borrow the written value into the token; only the
            // bare-`distance=` rewrite owns a new string. Cloning
            // every value here allocated once per arg for a copy
            // `push_str` immediately duplicated and dropped.
            let value: Cow<'_, str> = if key == "distance" && !value.contains("..") {
                match java_parse_double(value.trim()) {
                    Some(v) if v.is_finite() && v >= 0.0 => {
                        Cow::Owned(format!("{}..{}", (v - 0.5).max(0.0), v + 0.5))
                    }
                    Some(v) if v.is_finite() => {
                        parseable = false;
                        Cow::Borrowed(value.as_str())
                    }
                    _ => Cow::Borrowed(value.as_str()),
                }
            } else {
                Cow::Borrowed(value.as_str())
            };
            token.push(if first { '[' } else { ',' });
            first = false;
            token.push_str(key);
            token.push('=');
            token.push_str(&value);
        }
        if !first {
            token.push(']');
        }
        if parseable {
            let mut reader = Reader::new(&token);
            if let Ok(mut sel) = parse(&mut reader, empty_registries(), true)
                && !reader.can_read()
            {
                // `type=player` narrows the Java pool; the Bedrock
                // record keeps the per-kind pool and lets the caller
                // enforce `type=` per candidate (see module header).
                if matches!(sel.kind, 'e' | 'n' | 's') || sel.token.is_some() {
                    sel.include_entities = true;
                }
                return sel;
            }
        }
    }
    from_bedrock_tolerant(kind, args)
}

fn inverted_bedrock(value: &str) -> (&str, bool) {
    // Mirror the canonical parser: `should_invert` skips whitespace
    // after `!` (and `parse_options` after `=`), so `name=! Alice`
    // is the name `Alice` there. Keeping the space here made the
    // tolerant fold compare against `" Alice"`, so the negated
    // form passed everyone whenever another arg (a repeated
    // `distance=`, say) forced this fold; the same space turned
    // `type=! zombie`/`m=! 1` into junk that failed closed.
    // Borrowed slice of the written value, not a fresh String:
    // several arms only inspect/canonicalise it (`type=`/
    // `gamemode=`/`predicate=`, a quoted `name=`), and the arms
    // that store it own the copy at their push -- allocating
    // here charged every one of them an extra copy that was
    // immediately re-copied or dropped.
    match value.trim().strip_prefix('!') {
        Some(rest) => (rest.trim(), true),
        None => (value.trim(), false),
    }
}

/// A `tag=`/`team=` value the canonical unquoted-word read cannot
/// hold: anything but an unquoted word (whitespace, quotes, a `!`
/// negation operator, and equally `#`/`@`/`\`/other punctuation
/// the read stops at, so `tag=!!vip`/`tag=!vip#x` is malformed,
/// not a tag named `!vip`/`vip#x` whose negated form passes
/// everyone). A Bedrock `tag=` may additionally carry one
/// `namespace:` prefix (see [`malformed_unquoted_bedrock`]), with
/// a non-empty word on both sides; a `team=` name may not.
/// Empty is not malformed: it is the no-tags/no-team form.
fn malformed_word_bedrock(value: &str, allow_namespace: bool) -> bool {
    if value.is_empty() {
        return false;
    }
    let mut segments = value.split(':');
    let first = segments.next().unwrap_or_default();
    let second = segments.next();
    if segments.next().is_some() || (second.is_some() && !allow_namespace) {
        return true;
    }
    [Some(first), second]
        .into_iter()
        .flatten()
        .any(|segment| {
            segment.is_empty()
                || !segment.chars().all(Reader::is_allowed_in_unquoted)
        })
}

/// A `scores=` objective / `advancements=` criterion name the
/// canonical unquoted-word read cannot hold. Unlike `tag=` (a
/// Bedrock tag may carry a `namespace:` prefix the Java read
/// rejects, and the tolerant fold keeps it for the caller's exact
/// tag compare), an objective/criterion name is an unquoted word
/// in both syntaxes, so a quoted/punctuated spelling
/// (`scores={'kills'=..0}`, `scores={kills!=..0}`) is malformed:
/// kept verbatim, the caller looked that objective up, found the
/// default score 0, and a range containing 0 passed everyone.
fn malformed_unquoted_bedrock(value: &str) -> bool {
    value.is_empty() || !value.chars().all(Reader::is_allowed_in_unquoted)
}

/// Split on commas outside any `{...}`/`[...]` nesting
/// (advancements criteria nest commas).
fn split_top_level_bedrock(inner: &str) -> Vec<&str> {
    // No comma, no split: one piece, settled by the memchr scan
    // instead of the nesting walk. Otherwise walk bytes -- the
    // delimiters are ASCII, so every split index lands on a char
    // boundary and multi-byte text passes through untouched.
    if !inner.as_bytes().contains(&b',') {
        return vec![inner];
    }
    let mut pieces = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, &b) in inner.as_bytes().iter().enumerate() {
        match b {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth -= 1,
            b',' if depth == 0 => {
                pieces.push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    // Always push the final piece, even when empty: dropping it
    // made a double trailing comma (`{x=true,,}`) indistinguishable
    // from the single trailing comma both readings accept, so the
    // tolerant fold folded the rest as valid where the canonical
    // loop (and the `scores=` split, which keeps its final piece)
    // rejects the empty entry. An empty `inner` yields one blank
    // piece; the callers guard their genuinely-empty map.
    pieces.push(&inner[start..]);
    pieces
}

fn intersect_opt_double(a: Option<DoubleRange>, b: Option<DoubleRange>) -> Option<DoubleRange> {
    match b {
        Some(y) => intersect_double(a, y),
        None => a,
    }
}
fn intersect_opt_int(a: Option<IntRange>, b: Option<IntRange>) -> Option<IntRange> {
    match b {
        Some(y) => intersect_int(a, y),
        None => a,
    }
}

/// The strict parser rejects negative `distance=`/`level=` bounds;
/// the tolerant equivalent is a range nothing can satisfy.
fn reject_negative_double(range: Option<DoubleRange>) -> Option<DoubleRange> {
    match range {
        Some((lo, hi)) if lo.is_some_and(|v| v < 0.0) || hi.is_some_and(|v| v < 0.0) => {
            Some((Some(1.0), Some(0.0)))
        }
        other => other,
    }
}
fn reject_negative_int(range: Option<IntRange>) -> Option<IntRange> {
    match range {
        Some((lo, hi)) if lo.is_some_and(|v| v < 0) || hi.is_some_and(|v| v < 0) => {
            Some((Some(1), Some(0)))
        }
        other => other,
    }
}

/// True when either side of a range spec parses to a non-finite
/// bound (`distance=NaN..5`): junk keeps the legacy match-all, but a
/// numeric non-finite bound must fail closed.
fn non_finite_bound(spec: &str) -> bool {
    spec.split("..").any(|side| {
        java_parse_double(side.trim()).is_some_and(|v| !v.is_finite())
    })
}

/// Double bounds with the legacy Bedrock tolerance: a bare number is
/// a ±0.5 window, an unparseable spec matches everything (`None`),
/// and a swapped/non-finite range matches nothing. A range side in a
/// spelling the strict `[0-9.-]` scan cannot hold (exponent, leading
/// `+`, `d`/`f` suffix) still folds through `java_parse_double`,
/// exactly as the bare value and the `r=`/`rm=` aliases already do:
/// `distance=1e1..2e1` used to fall through to match-all.
fn double_bounds_bedrock(spec: &str) -> Option<DoubleRange> {
    let spec = spec.trim();
    if !spec.contains("..") {
        return java_parse_double(spec).map(|v| {
            if v.is_finite() && v >= 0.0 {
                // Clamp at zero: the window reaching below zero is
                // not a written negative bound (`distance=0` still
                // matches entities at the origin); `v < 0` below is.
                (Some((v - 0.5).max(0.0)), Some(v + 0.5))
            } else {
                (Some(1.0), Some(0.0))
            }
        });
    }
    let mut reader = Reader::new(spec);
    match read_double_bounds(&mut reader)
        .ok()
        .filter(|_| reader.cursor == spec.len())
    {
        Some(range)
            if range.0.is_some_and(|v| !v.is_finite())
                || range.1.is_some_and(|v| !v.is_finite()) =>
        {
            Some((Some(1.0), Some(0.0)))
        }
        Some(range) => Some(range),
        None if non_finite_bound(spec) => Some((Some(1.0), Some(0.0))),
        None => double_range_bedrock(spec).map(|range| match range {
            (Some(lo), Some(hi)) if lo > hi => (Some(1.0), Some(0.0)),
            range => range,
        }),
    }
}

/// A `lo..hi` (or bare, both sides the same text) double range whose
/// sides `java_parse_double` reads but the strict bounds scan does
/// not (see [`double_bounds_bedrock`]); an empty side is an open end,
/// a side that is not a Java double at all is junk (`None`, the
/// legacy match-all), extra `..`s included.
fn double_range_bedrock(spec: &str) -> Option<DoubleRange> {
    let (lo, hi) = match spec.split_once("..") {
        Some((lo, hi)) => (lo, hi),
        None => (spec, spec),
    };
    let side = |text: &str| -> Option<Option<f64>> {
        let text = text.trim();
        if text.is_empty() {
            Some(None)
        } else {
            java_parse_double(text).map(Some)
        }
    };
    let (lo, hi) = (side(lo)?, side(hi)?);
    if lo.is_none() && hi.is_none() {
        return None;
    }
    Some((lo, hi))
}

/// Rotation bounds, same non-finite rule; junk matches all, finite
/// swapped ranges keep the float tolerance. Exponent/`+`-signed
/// sides (and a bare such value) fold as in
/// [`double_bounds_bedrock`]: `x_rotation=1e1..2e1`/`y_rotation=+45`
/// used to widen to every rotation.
fn float_bounds_bedrock(spec: &str) -> Option<DoubleRange> {
    let spec = spec.trim();
    let mut reader = Reader::new(spec);
    match read_float_bounds(&mut reader)
        .ok()
        .filter(|_| reader.cursor == spec.len())
        .map(|range| (range.0.map(f64::from), range.1.map(f64::from)))
    {
        Some(range)
            if range.0.is_some_and(|v| !v.is_finite())
                || range.1.is_some_and(|v| !v.is_finite()) =>
        {
            Some((Some(1.0), Some(0.0)))
        }
        Some(range) => Some(range),
        None if non_finite_bound(spec) => Some((Some(1.0), Some(0.0))),
        None => double_range_bedrock(spec),
    }
}

/// A Java long, saturating at the `i64` extremes instead of
/// failing when a syntactically valid integer literal overflows
/// them. Callers already clamp/fail closed past `i32`, so the
/// saturated extreme keeps a written bound/count a constraint:
/// `level=99999999999999999999..`/`lm=99999999999999999999` used
/// to read as junk and widen to everyone, and a huge positive
/// `limit=`/`c=` matched none. Anything that is not a plain
/// signed digit string stays junk (`None`), as before.
fn java_long_bedrock(text: &str) -> Option<i64> {
    if let Some(value) = horizon_core::text::parse_java_long(text) {
        return Some(value);
    }
    let digits = match text.as_bytes() {
        [b'+' | b'-', rest @ ..] => rest,
        bytes => bytes,
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    // A digit string whose value fit would have parsed above
    // (leading zeros included), so this is a genuine overflow
    // and only its sign still matters to the clamping callers.
    Some(if text.starts_with('-') {
        i64::MIN
    } else {
        i64::MAX
    })
}

/// Int bounds, same legacy contract (bare = exact, junk = match-all,
/// swapped = match-none). A bound past `i32` (which the strict
/// reader rejects, so it lands here) still constrains: a lower
/// bound above `i32::MAX` or an upper bound below `i32::MIN`
/// matches nothing, and the other overflow side clamps to the
/// `i32` extreme instead of dropping the whole range to
/// match-all (`level=2147483648..` used to widen to everyone).
/// The clamped lower extreme stays negative, so the caller's
/// negative-bound rejection still fires for `level=`.
fn int_bounds_bedrock(spec: &str) -> Option<IntRange> {
    let spec = spec.trim();
    let mut reader = Reader::new(spec);
    match read_int_bounds(&mut reader)
        .ok()
        .filter(|_| reader.cursor == spec.len())
    {
        Some(range) => Some(range),
        None => {
            // A bare number is an exact range, so both sides read
            // the same text; an empty side is an open end, and a
            // side that is not a Java long at all is junk (the
            // legacy match-all), extra `..`s included.
            let (lo, hi) = match spec.split_once("..") {
                Some((lo, hi)) => (lo, hi),
                None => (spec, spec),
            };
            let side = |text: &str| -> Option<Option<i64>> {
                let text = text.trim();
                if text.is_empty() {
                    Some(None)
                } else {
                    java_long_bedrock(text).map(Some)
                }
            };
            let (lo, hi) = (side(lo)?, side(hi)?);
            if lo.is_none() && hi.is_none() {
                return None;
            }
            if let (Some(lo), Some(hi)) = (lo, hi)
                && lo > hi
            {
                return Some((Some(1), Some(0)));
            }
            let lo = match lo {
                Some(v) if v > i64::from(i32::MAX) => {
                    return Some((Some(1), Some(0)));
                }
                Some(v) => Some(v.max(i64::from(i32::MIN)) as i32),
                None => None,
            };
            let hi = match hi {
                Some(v) if v < i64::from(i32::MIN) => {
                    return Some((Some(1), Some(0)));
                }
                Some(v) => Some(v.min(i64::from(i32::MAX)) as i32),
                None => None,
            };
            Some((lo, hi))
        }
    }
}

/// Merge one Bedrock min/max alias (`rm=`/`r=`, `rxm=`/`rx=`, ...)
/// into a range field; junk is ignored, non-finite fails closed.
/// The value is trimmed like every other tolerant arm (and like
/// the canonical parser, which skips whitespace after `=`): a
/// padded bound the caller's quote stripping left behind
/// (`r=" 5"` arrives as ` 5`) used to read as junk here, so the
/// bound vanished and the match widened whenever another arg
/// forced this fold.
fn merge_min_max_bedrock(slot: &mut Option<DoubleRange>, value: &str, is_min: bool) {
    if let Some(v) = java_parse_double(value.trim()) {
        merge_bound(slot, v, is_min);
    }
}

/// The legacy Bedrock-tolerant fold for the forms [`SelectorParser`]
/// rejects (see [`from_bedrock`]). Kind defaults still come from
/// [`apply_kind_defaults`]; every repeated arg must hold, never a
/// silent overwrite: a second positive `type=` keeps both (only the
/// first replaces the per-kind player default), conflicting
/// `x=`/`dx=`-family repeats fail closed as a non-finite bound the
/// caller rejects, conflicting `sort=` repeats match none, and
/// `c=` folds into limit/sort exactly as the canonical parser
/// folds it (junk `c=` matches none, like junk `limit=`; repeated
/// `c=` intersects, a sign conflict matches none). The caller's
/// filter sorts from the selector origin when `c=` is written but
/// truncates by this record's limit, never re-applying a `c=`.
fn from_bedrock_tolerant(kind: &str, args: &[(String, String)]) -> Selector {
    let mut out = Selector::default();
    let bare = kind.trim_start_matches('@');
    if kind.starts_with('@') && bare.chars().count() == 1 {
        // Unknown single letters keep the token record below.
        if !apply_kind_defaults(&mut out, bare.chars().next().unwrap_or('e')) {
            out.kind = 'e';
            // Canonical token record, as the parser writes it:
            // the `@`-token is case-insensitive, so a tolerant
            // trigger beside `@Q`/`@INITIATOR` must not keep a
            // differently-cased token than the canonical fold.
            // `lowercase_cow` is the same fold (`to_lowercase`
            // verbatim off the borrowed path), but an
            // already-lowercase ASCII token -- the spelling
            // normally written -- skips the Unicode fold walk
            // and only pays the copy the record stores anyway.
            out.token = Some(lowercase_cow(bare).into_owned());
            out.include_entities = true;
            out.limit = usize::MAX;
        }
    } else if kind.starts_with('@') {
        // Bedrock @initiator and mod/unknown tokens: token kept
        // (canonical case, as above), kind 'e', unbounded; the
        // caller supplies the pool.
        out.kind = 'e';
        out.token = Some(lowercase_cow(bare).into_owned());
        out.include_entities = true;
        out.limit = usize::MAX;
    } else {
        // parse_name_or_uuid shape, without the Java length limit:
        // kind '\0', limit 1, a UUID goes to `uuid`.
        out.kind = '\0';
        out.limit = 1;
        match horizon_core::text::parse_java_uuid(kind) {
            Some(uuid) => {
                out.uuid = Some(uuid);
                out.include_entities = true;
            }
            None => out.player_name = Some(kind.to_string()),
        }
    }
    let mut limit_seen = false;
    let mut sort_seen: Option<Sort> = None;
    // Whether the recorded `sort=` arrived under a spelling the
    // caller cannot see beside the record (quoted/padded): see
    // the `sort` arm below.
    let mut sort_seen_unseen_key = false;
    let mut counted: Option<i64> = None;
    let mut explicit_positive_type = false;
    // A contradiction no field can encode (conflicting `sort=`/`c=`
    // signs, a malformed `advancements=` condition) matches none,
    // applied after the loop so a later `limit=` cannot revive it.
    let mut impossible = false;
    // Whether the caller could have appended its own exact
    // `sort=nearest` default after the written args (see the
    // `sort` arm): only its `@p` branch always does when the
    // exact key is absent, and its `@n` branch only beside no
    // exact `c=` either. Every other kind gets no appended
    // default, so an exact `nearest` there is a second written
    // constraint, not the caller's.
    let caller_sort_default_possible = match kind {
        "@p" | "@P" => true,
        "@n" | "@N" => !args.iter().any(|(key, _)| key == "c"),
        _ => false,
    };
    for (index, (raw_key, value)) in args.iter().enumerate() {
        let key = bedrock_key(raw_key);
        match key {
            "name" => {
                let (name, neg) = inverted_bedrock(value);
                // The canonical arm reads a quoted string, so
                // `name=!'Alice'` is the name `Alice` there;
                // keeping the quotes here made the negated form
                // pass everyone in this fold. An unterminated
                // quote is malformed junk, as malformed `nbt=`
                // below. Unquoted names keep their spaces
                // (Bedrock player names have them).
                if name.starts_with(['"', '\'']) {
                    let mut reader = Reader::new(name);
                    match reader.read_string() {
                        // Empty name: junk, as in the canonical
                        // arm (`name=!''` passed everyone).
                        Ok(unquoted) if !reader.can_read() && !unquoted.is_empty() => {
                            out.names.push((unquoted, neg))
                        }
                        _ => impossible = true,
                    }
                } else if name.is_empty() {
                    impossible = true;
                } else if name
                    .chars()
                    .any(|c| c != ' ' && !Reader::is_allowed_in_unquoted(c))
                {
                    // Punctuation in an unquoted name
                    // (`name=!!Alice`, `name=!Al!ice`, and equally
                    // `name=!Alice#Bob`/`!Alice@Bob`/`!Alice\Bob`):
                    // the canonical unquoted-word read stops at
                    // any character it cannot hold, so keeping it
                    // verbatim here made the negated form compare
                    // against a name nobody has and pass everyone.
                    // A quoted name above may still carry these
                    // characters. Spaces stay: Bedrock player
                    // names have them.
                    impossible = true;
                } else {
                    out.names.push((name.to_owned(), neg));
                }
            }
            "type" => {
                let (id, neg) = inverted_bedrock(value);
                // An empty id/tag is junk, not a type nothing is:
                // negated it used to match everyone.
                if id.is_empty() || id == "#" {
                    impossible = true;
                    continue;
                }
                match id.strip_prefix('#') {
                    // Canonical `is_tag` skips whitespace after
                    // `#`, so `type=!# undead` is the undead tag
                    // there; untrimmed here it was junk that
                    // failed closed whenever another arg forced
                    // this fold.
                    Some(tag) => match parse_identifier(&lowercase_cow(tag.trim())) {
                        // Malformed id/tag: junk, as the empty id
                        // above (negated it matched everyone).
                        Some(tag) => out.types.push((format!("#{tag}"), neg)),
                        None => impossible = true,
                    },
                    None => {
                        let Some(id) = parse_identifier(&lowercase_cow(id)) else {
                            impossible = true;
                            continue;
                        };
                        if !neg && !explicit_positive_type {
                            // Only the first explicit positive type
                            // replaces the per-kind player default;
                            // a second one must also hold (the
                            // caller requires every entry), so
                            // `type=zombie,type=skeleton` matches
                            // none instead of silently keeping the
                            // last.
                            out.types.retain(|(t, n)| *n || t.starts_with('#'));
                            explicit_positive_type = true;
                        }
                        out.types.push((id, neg));
                    }
                }
            }
            "tag" => {
                let (tag, neg) = inverted_bedrock(value);
                // The canonical arm reads one unquoted word; a
                // value with whitespace/quotes/brackets in it is
                // malformed there, and kept verbatim here the
                // negated form passed everyone (no entity carries
                // such a tag). Empty stays: `tag=`/`tag=!` are
                // the no-tags/any-tag forms.
                if malformed_word_bedrock(tag, true) {
                    impossible = true;
                } else {
                    out.tags.push((tag.to_owned(), neg));
                }
            }
            "gamemode" | "m" => {
                // Bedrock names/ids/short forms canonicalise; junk
                // fails closed like junk sort=/limit=/c= (keeping
                // the junk name only failed the positive form —
                // `m=!junk` matched everyone). include_entities
                // stays: enforced per candidate.
                let (mode, neg) = inverted_bedrock(value);
                match GameMode::from_bedrock_command_name(mode) {
                    Some(mode) => {
                        out.gamemodes.push((mode.name().to_owned(), neg))
                    }
                    None => impossible = true,
                }
            }
            "team" => {
                let (team, neg) = inverted_bedrock(value);
                // Same malformed-value rule as `tag=` above;
                // empty stays the no-team/any-team form.
                if malformed_word_bedrock(team, false) {
                    impossible = true;
                } else {
                    out.teams.push((team.to_owned(), neg));
                }
            }
            "nbt" => {
                let (text, neg) = inverted_bedrock(value);
                // A malformed compound is junk, as malformed
                // `predicate=` above: the caller fails the
                // positive form closed but cannot disprove the
                // negated one, so `nbt=!junk` used to pass
                // everyone. Validate through the same compound
                // parser the canonical arm uses, trailing junk
                // included; a well-formed compound keeps the
                // caller's positive/negated reading.
                let mut reader = Reader::new(text.trim());
                let parsed = super::snbt::parse_compound_argument(&mut reader).is_ok();
                reader.skip_whitespace();
                let well_formed = parsed && !reader.can_read();
                if well_formed {
                    out.nbt.push((text.to_owned(), neg));
                } else {
                    impossible = true;
                }
            }
            "predicate" => {
                let (id, neg) = inverted_bedrock(value);
                // Empty id: junk, as `type=` above (`predicate=!`
                // used to pass everyone).
                let Some(id) = parse_identifier(&lowercase_cow(id)) else {
                    impossible = true;
                    continue;
                };
                out.predicates.push((id, neg));
            }
            "limit" => {
                // limit < 1 / junk matches nothing; repeated, the
                // stricter limit wins, and an explicit limit only
                // truncates a `c=` count (either order), as in the
                // canonical parser.
                let n = java_long_bedrock(value.trim())
                    .filter(|n| *n >= 1)
                    .map(|n| n as usize)
                    .unwrap_or(0);
                out.limit = if limit_seen || counted.is_some() {
                    out.limit.min(n)
                } else {
                    n
                };
                limit_seen = true;
            }
            "c" => {
                // Folded like the canonical `c=` arm: positive =
                // nearest N, negative = furthest N, zero/junk =
                // match none. Repeated counts intersect; opposite
                // signs cannot both order the result.
                match java_long_bedrock(value.trim()) {
                    Some(count) => {
                        if let Some(prev) = counted
                            && ((prev < 0) != (count < 0) && prev != 0 && count != 0)
                        {
                            impossible = true;
                        }
                        let n = count.unsigned_abs() as usize;
                        out.sort = if count < 0 {
                            Sort::Furthest
                        } else {
                            Sort::Nearest
                        };
                        out.limit = if limit_seen || counted.is_some() {
                            out.limit.min(n)
                        } else {
                            n
                        };
                        counted = Some(count);
                    }
                    None => impossible = true,
                }
            }
            "sort" => {
                // Any-case like the other Bedrock values; junk is a
                // constraint nothing satisfies (as junk limit=/c=),
                // not a dropped option widening to arbitrary order.
                // Borrow the trimmed value when it is already
                // lower-case instead of allocating its fold.
                let trimmed = value.trim();
                let lowered;
                let name = if trimmed.bytes().any(|b| b.is_ascii_uppercase()) {
                    lowered = trimmed.to_ascii_lowercase();
                    &lowered
                } else {
                    trimmed
                };
                if let Some(sort) = Sort::named(name) {
                    match sort_seen {
                        None => {
                            sort_seen = Some(sort);
                            sort_seen_unseen_key = raw_key != "sort";
                            // A `c=` count owns the ordering in
                            // either order (canonical rule); an
                            // explicit sort beside it is validated,
                            // not applied.
                            if counted.is_none() {
                                out.sort = sort;
                            }
                        }
                        // The caller keys its `@p`/`@n` default on
                        // the exact unquoted `sort` key, so a
                        // quoted `sort=furthest` it cannot see made
                        // it append its own `sort=nearest` beside
                        // the written one, and the conflict matched
                        // nobody instead of the furthest player.
                        // That appended exact `nearest` after an
                        // unseen-spelling sort is the caller's
                        // default, not a second written constraint:
                        // ignore it and keep the written sort. Only
                        // the shape the caller actually appends is
                        // excused -- a kind it appends for (see
                        // `caller_sort_default_possible`), as the
                        // final arg, with the exact value it writes
                        // -- so the same pair on `@e`/`@a`, mid-args
                        // on `@p`, beside an exact `c=` on `@n`, or
                        // padded/any-case (`sort=" Nearest "`) is two
                        // written conflicting sorts and matches none,
                        // as both-exact/both-quoted already did.
                        Some(prev) if prev != sort => {
                            if !(sort_seen_unseen_key
                                && caller_sort_default_possible
                                && index + 1 == args.len()
                                && raw_key == "sort"
                                && value == "nearest")
                            {
                                impossible = true;
                            }
                        }
                        Some(_) => {}
                    }
                } else {
                    impossible = true;
                }
            }
            "distance" => {
                out.distance = intersect_opt_double(
                    out.distance,
                    reject_negative_double(double_bounds_bedrock(value)),
                )
            }
            "r" | "rm" => {
                // Negative bound: match-none (see canonical arm).
                // Trimmed, as in `merge_min_max_bedrock`: a padded
                // `r=" -5"` is the same written negative bound,
                // not junk to ignore into a wider match.
                if java_parse_double(value.trim()).is_some_and(|v| v < 0.0) {
                    out.distance = Some((Some(1.0), Some(0.0)));
                } else {
                    merge_min_max_bedrock(&mut out.distance, value, key == "rm");
                }
            }
            "level" => {
                out.level = intersect_opt_int(
                    out.level,
                    reject_negative_int(int_bounds_bedrock(value)),
                )
            }
            "l" | "lm" => {
                // Read as a long, not an int: an overflowing bound
                // is a written constraint, not junk to ignore
                // (`lm=2147483648` used to widen to everyone). A
                // minimum past `i32::MAX` matches nothing; a
                // maximum past it clamps to the extreme.
                if let Some(v) = java_long_bedrock(value.trim()) {
                    if v < 0 || (key == "lm" && v > i64::from(i32::MAX)) {
                        out.level = Some((Some(1), Some(0)));
                        continue;
                    }
                    let v = v.min(i64::from(i32::MAX)) as i32;
                    let range = out.level.get_or_insert((None, None));
                    if key == "lm" {
                        range.0 = Some(range.0.map_or(v, |lo| lo.max(v)));
                    } else {
                        range.1 = Some(range.1.map_or(v, |hi| hi.min(v)));
                    }
                }
            }
            "x_rotation" => {
                out.x_rotation =
                    intersect_opt_double(out.x_rotation, float_bounds_bedrock(value))
            }
            "rx" => merge_min_max_bedrock(&mut out.x_rotation, value, false),
            "rxm" => merge_min_max_bedrock(&mut out.x_rotation, value, true),
            "y_rotation" => {
                out.y_rotation =
                    intersect_opt_double(out.y_rotation, float_bounds_bedrock(value))
            }
            "ry" => merge_min_max_bedrock(&mut out.y_rotation, value, false),
            "rym" => merge_min_max_bedrock(&mut out.y_rotation, value, true),
            "x" | "y" | "z" => {
                let axis = usize::from(key.as_bytes()[0] - b'x');
                // A conflicting repeat must also hold, which no
                // single origin can: fail closed as the
                // non-finite bound the caller already rejects.
                // Junk stays ignored (legacy), an equal repeat is
                // the same constraint. Trimmed like the other
                // tolerant arms: a padded origin (`x=" 100"`)
                // the canonical parser folds used to drop here,
                // measuring the selector from the executor
                // instead of the written origin.
                match (out.pos[axis], java_parse_double(value.trim())) {
                    (None, parsed) => out.pos[axis] = parsed,
                    (Some(prev), Some(next)) if prev != next => {
                        out.pos[axis] = Some(f64::NAN);
                    }
                    _ => {}
                }
            }
            "dx" | "dy" | "dz" => {
                let axis = usize::from(key.as_bytes()[1] - b'x');
                // Trimmed, as the origin arm above: a padded
                // delta is the written volume, not junk.
                match (out.delta[axis], java_parse_double(value.trim())) {
                    (None, parsed) => out.delta[axis] = parsed,
                    (Some(prev), Some(next)) if prev != next => {
                        out.delta[axis] = Some(f64::NAN);
                    }
                    _ => {}
                }
            }
            "scores" => {
                // Canonical scores= is one {...} map; a bare or
                // double-braced value is malformed, not a constraint
                // to fold (scores={=0} used to push an empty
                // objective whose default score 0 matched everyone).
                let Some(inner) = value
                    .trim()
                    .strip_prefix('{')
                    .and_then(|v| v.strip_suffix('}'))
                    .filter(|v| !v.contains(['{', '}']))
                else {
                    impossible = true;
                    continue;
                };
                // A comma-only map (`scores={,}`) is malformed, not
                // the empty map: skipping every empty piece left no
                // objective at all and matched everyone. Only a
                // genuinely empty `{}`/`{ }` is the empty map. An
                // empty entry anywhere but the one trailing piece
                // (`{,kills=..0}`, `{kills=1,,deaths=2}`) is the
                // same malformed syntax the canonical loop rejects
                // as an empty objective: skipping it here folded
                // the rest as a valid constraint instead of
                // failing closed. A single trailing comma (spaced
                // or not) stays accepted, as there.
                // Peekable split instead of collecting the pieces:
                // only the final piece may be blank (the trailing
                // comma), and `peek` settles that without a `Vec`
                // allocation on every tolerant `scores=` fold.
                let mut pieces = inner.split(',').peekable();
                let mut saw_piece = false;
                while let Some(piece) = pieces.next() {
                    if piece.trim().is_empty() {
                        // The genuinely empty map's one blank
                        // piece is not an empty entry.
                        if !(saw_piece && pieces.peek().is_none())
                            && !inner.trim().is_empty()
                        {
                            impossible = true;
                        }
                        continue;
                    }
                    saw_piece = true;
                    match piece.split_once('=') {
                        Some((obj, range))
                            if !malformed_unquoted_bedrock(obj.trim()) =>
                        {
                            // Junk/swapped score range matches nothing.
                            let range = int_bounds_bedrock(range.trim())
                                .unwrap_or((Some(1), Some(0)));
                            out.scores.push((obj.trim().to_string(), range));
                        }
                        Some(_) => impossible = true,
                        // A piece with no range (`scores={kills}`)
                        // is a constraint, not a match-all: encode
                        // the impossible range, as junk ranges do.
                        None => out
                            .scores
                            .push((piece.trim().to_string(), (Some(1), Some(0)))),
                    }
                }
                if !saw_piece && !inner.trim().is_empty() {
                    impossible = true;
                }
            }
            "advancements" => {
                let braced = value
                    .trim()
                    .strip_prefix('{')
                    .and_then(|v| v.strip_suffix('}'));
                let inner = braced.unwrap_or(value.trim());
                // As `scores={,}` above: an empty or comma-only
                // value (`advancements=`, `advancements={,}`) is
                // malformed, not the empty map -- skipping every
                // empty piece matched everyone. Only a genuinely
                // empty braced `{}`/`{ }` is the empty map; the
                // bare unbraced form still folds real entries. An
                // empty entry anywhere but the one trailing piece
                // (`{,x=false}`, `{x=true,,y=false}`) likewise
                // fails closed, as the canonical loop rejects it,
                // instead of folding the rest as valid.
                let pieces = split_top_level_bedrock(inner);
                let last = pieces.len().saturating_sub(1);
                let mut saw_piece = false;
                for (i, piece) in pieces.into_iter().enumerate() {
                    if piece.trim().is_empty() {
                        // The genuinely empty map's one blank
                        // piece is not an empty entry (the bare
                        // empty value still fails below, unbraced).
                        if !(saw_piece && i == last)
                            && !inner.trim().is_empty()
                        {
                            impossible = true;
                        }
                        continue;
                    }
                    saw_piece = true;
                    // A piece with no condition, or a condition
                    // that is neither true/false nor a criteria
                    // map of name=true/false, is a constraint
                    // nothing satisfies -- not a match-all, and
                    // not the all-false criteria an empty parse
                    // used to collapse to.
                    let Some((id, cond)) =
                        piece.split_once('=').filter(|(id, _)| !id.trim().is_empty())
                    else {
                        impossible = true;
                        continue;
                    };
                    let cond = match cond.trim() {
                        "true" => AdvCondition::Done(true),
                        "false" => AdvCondition::Done(false),
                        other => {
                            let criteria = other
                                .trim()
                                .strip_prefix('{')
                                .and_then(|v| v.strip_suffix('}'));
                            let parsed: Option<Vec<(String, bool)>> =
                                criteria.and_then(|criteria| {
                                    // The genuinely empty criteria
                                    // map collapses to no criteria;
                                    // its one blank split piece is
                                    // not an empty entry.
                                    if criteria.trim().is_empty() {
                                        return Some(Vec::new());
                                    }
                                    // An empty criterion anywhere
                                    // but the one trailing piece
                                    // (`{x={,a=true}}`,
                                    // `{x={a=true,,b=false}}`, and
                                    // a comma-only `{x={,}}`, whose
                                    // first piece is empty) is
                                    // malformed, as in the maps
                                    // above: filtering it out
                                    // folded the rest as valid
                                    // where the canonical loop
                                    // rejects the empty name.
                                    let pieces =
                                        split_top_level_bedrock(criteria);
                                    let last =
                                        pieces.len().saturating_sub(1);
                                    let mut saw_piece = false;
                                    let mut parsed = Vec::new();
                                    for (i, criterion) in
                                        pieces.into_iter().enumerate()
                                    {
                                        if criterion.trim().is_empty() {
                                            if !(saw_piece && i == last) {
                                                return None;
                                            }
                                            continue;
                                        }
                                        saw_piece = true;
                                        let (name, done) = criterion
                                            .split_once('=')
                                            .filter(|(name, _)| {
                                                !malformed_unquoted_bedrock(
                                                    name.trim(),
                                                )
                                            })?;
                                        parsed.push((
                                            name.trim().to_string(),
                                            match done.trim() {
                                                "true" => true,
                                                "false" => false,
                                                _ => return None,
                                            },
                                        ));
                                    }
                                    Some(parsed)
                                });
                            match parsed {
                                // As in the canonical arm: a criterion
                                // repeated with the opposite state
                                // must hold both ways, which nothing
                                // can; keeping both entries let the
                                // caller's any-true collapse pass
                                // advancement holders.
                                Some(criteria)
                                    if !criteria.iter().any(|(name, done)| {
                                        criteria.iter().any(|(prev, prev_done)| {
                                            prev == name && prev_done != done
                                        })
                                    }) =>
                                {
                                    AdvCondition::Criteria(criteria)
                                }
                                _ => {
                                    impossible = true;
                                    continue;
                                }
                            }
                        }
                    };
                    let Some(id) = parse_identifier(&lowercase_cow(id.trim()))
                    else {
                        impossible = true;
                        continue;
                    };
                    out.advancements.push((id, cond));
                }
                if !saw_piece
                    && !(braced.is_some() && inner.trim().is_empty())
                {
                    impossible = true;
                }
            }
            _ => {}
        }
    }
    if impossible {
        out.limit = 0;
        // Also encode it in the distance range: the caller's
        // Bedrock `c=` branch truncates by the count (and only
        // re-applies `limit=` when one was written), so a bare
        // `limit = 0` beside `c=` still returned entities. The
        // impossible range is enforced per candidate, before any
        // count/sort/limit handling, like the negative-bound
        // encodings above.
        out.distance = Some((Some(1.0), Some(0.0)));
    }
    out
}

#[cfg(test)]
mod bedrock_alias_tests {
    use super::*;

    fn sel(text: &str) -> Selector {
        parse(&mut Reader::new(text), &Registries::default(), true).unwrap()
    }

    #[test]
    fn bedrock_initiator_and_aliases_fold_into_the_record() {
        let s = sel("@initiator");
        assert_eq!((s.kind, s.token.as_deref()), ('e', Some("initiator")));
        assert!(s.include_entities);
        let s = sel("@e[r=5,rm=2,c=-2,m=!1,l=3,lm=1,rx=45,rym=-90]");
        assert_eq!(s.distance, Some((Some(2.0), Some(5.0))));
        assert_eq!((s.limit, s.sort), (2, Sort::Furthest));
        assert_eq!(s.gamemodes, [("creative".to_owned(), true)]);
        assert!(s.include_entities, "m= must not clear the @e pool");
        assert_eq!(s.level, Some((Some(1), Some(3))));
        assert_eq!(s.x_rotation, Some((None, Some(45.0))));
        assert_eq!(s.y_rotation, Some((Some(-90.0), None)));
    }

    #[test]
    fn bedrock_kind_is_case_insensitive_like_production() {
        // The Bedrock `parse_selector` lower-cases the `@`-token only:
        // kinds/`@initiator` canonicalise, option keys stay exact.
        let s = sel("@E[r=5]");
        assert_eq!((s.kind, s.limit), ('e', usize::MAX));
        assert_eq!(s.distance, Some((None, Some(5.0))));
        let s = sel("@P");
        assert_eq!((s.kind, s.limit, s.sort), ('p', 1, Sort::Nearest));
        assert!(!s.include_entities);
        let s = sel("@INITIATOR");
        assert_eq!((s.kind, s.token.as_deref()), ('e', Some("initiator")));
        // `@S` is still the current entity: limit=/sort= inapplicable.
        assert!(parse(
            &mut Reader::new("@S[limit=2]"),
            &Registries::default(),
            true
        )
        .is_err());
        let mut rec = Selector::default();
        assert!(apply_kind_defaults(&mut rec, 'R'));
        assert_eq!((rec.kind, rec.sort), ('r', Sort::Random));
        // Unknown kinds still fail, whatever their case.
        assert!(parse(
            &mut Reader::new("@Q"),
            &Registries::default(),
            true
        )
        .is_err());
    }

    #[test]
    fn identifier_option_values_canonicalise_case_like_production() {
        // The Bedrock entry lower-cases `type=` ids
        // and tags and normalises `predicate=`/`advancements=` ids;
        // the same spellings must land on the same record here
        // instead of failing the lowercase-only identifier read.
        let s = sel("@e[type=Zombie]");
        assert_eq!(s.types, [("minecraft:zombie".to_owned(), false)]);
        let s = sel("@e[type=#UNDEAD]");
        assert_eq!(s.types, [("#minecraft:undead".to_owned(), false)]);
        // Canonicalisation feeds the player-pool narrowing too.
        let s = sel("@e[type=MINECRAFT:PLAYER]");
        assert_eq!(s.types, [("minecraft:player".to_owned(), false)]);
        assert!(!s.include_entities);
        let s = sel("@e[predicate=FOO:Bar,advancements={MINECRAFT:Story/Root=true}]");
        assert_eq!(s.predicates, [("foo:bar".to_owned(), false)]);
        assert_eq!(
            s.advancements,
            [(
                "minecraft:story/root".to_owned(),
                AdvCondition::Done(true)
            )]
        );
        // Case folding does not widen validation: a malformed id
        // still errors, and option keys stay exact.
        for text in ["@e[type=Foo:Bar:Baz]", "@e[TYPE=zombie]"] {
            assert!(
                parse(&mut Reader::new(text), &Registries::default(), true).is_err(),
                "{text}"
            );
        }
    }

    #[test]
    fn bedrock_count_and_java_ranges_intersect_not_overwrite() {
        assert_eq!(sel("@a[limit=1,c=5]").limit, 1);
        assert_eq!(sel("@a[c=5,limit=1]").limit, 1);
        assert_eq!(sel("@e[c=0]").limit, 0);
        assert_eq!(
            sel("@e[distance=..10,r=5]").distance,
            Some((None, Some(5.0)))
        );
        assert_eq!(
            sel("@e[r=5,distance=..10]").distance,
            Some((None, Some(5.0)))
        );
        // `c=` owns the ordering in either order; a second explicit
        // `sort=` still errors.
        for text in ["@e[sort=random,c=-2]", "@e[c=-2,sort=random]"] {
            let s = sel(text);
            assert_eq!((s.limit, s.sort), (2, Sort::Furthest), "{text}");
        }
        assert!(
            parse(
                &mut Reader::new("@e[c=1,sort=nearest,sort=furthest]"),
                &Registries::default(),
                true
            )
            .is_err()
        );
    }

    #[test]
    fn gamemode_level_advancements_keep_the_entity_pool() {
        // Bedrock parity (the `from_bedrock` record + its lane7 test):
        // these options filter per candidate, they do not narrow
        // `@e` to players — negated gamemode must still match mobs.
        for text in [
            "@e[gamemode=!creative]",
            "@e[gamemode=creative]",
            "@e[level=3..]",
            "@e[advancements={minecraft:story/root=true}]",
            "@e[gamemode=!creative,level=3..,advancements={minecraft:story/root=true}]",
        ] {
            assert!(sel(text).include_entities, "{text}");
        }
        // The per-kind pool itself is untouched: `@a` stays players.
        assert!(!sel("@a[gamemode=creative]").include_entities);
    }

    #[test]
    fn gamemode_takes_the_same_bedrock_values_as_m() {
        // The Bedrock entry folds `gamemode=`/`m=` in
        // one arm: ids, short forms and any-case names canonicalise.
        for (text, mode, inverted) in [
            ("@a[gamemode=1]", "creative", false),
            ("@a[gamemode=!C]", "creative", true),
            ("@a[gamemode=CREATIVE]", "creative", false),
            ("@e[gamemode=!2]", "adventure", true),
            ("@a[gamemode=3]", "spectator", false),
            ("@a[gamemode=s]", "survival", false),
        ] {
            let s = sel(text);
            assert_eq!(s.gamemodes, [(mode.to_owned(), inverted)], "{text}");
        }
        assert!(sel("@e[gamemode=!1]").include_entities);
        // No spectator short form in Bedrock, and junk/unknown ids
        // still error rather than guessing a mode.
        for text in ["@a[gamemode=sp]", "@a[gamemode=4]", "@a[gamemode=junk]"] {
            assert!(
                parse(&mut Reader::new(text), &Registries::default(), true).is_err(),
                "{text}"
            );
        }
    }

    #[test]
    fn parked_bedrock_options_fail_closed_and_kind_defaults_are_shared() {
        for text in [
            "@e[family=mob]",
            "@a[hasitem={item=stone}]",
            "@a[haspermission={camera=enabled}]",
        ] {
            assert!(
                parse(&mut Reader::new(text), &Registries::default(), true).is_err(),
                "{text} has no Selector field and must not parse-and-drop"
            );
        }
        let mut s = Selector::default();
        assert!(apply_kind_defaults(&mut s, 'p'));
        assert_eq!((s.kind, s.limit, s.sort), ('p', 1, Sort::Nearest));
        // Reused record: `@a` resets the stale nearest sort.
        assert!(apply_kind_defaults(&mut s, 'a'));
        assert_eq!((s.kind, s.limit, s.sort), ('a', usize::MAX, Sort::Arbitrary));
        assert!(!apply_kind_defaults(&mut s, 'q'));
    }

    fn bedrock(kind: &str, args: &[(&str, &str)]) -> Selector {
        from_bedrock(
            kind,
            &args
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn from_bedrock_parses_canonical_tokens_through_the_parser() {
        let s = bedrock("@e", &[("type", "Zombie"), ("r", "5"), ("family", "mob")]);
        assert_eq!(s.types, [("minecraft:zombie".to_owned(), false)]);
        assert_eq!(s.distance, Some((None, Some(5.0))));
        assert!(s.include_entities);
        // Bare distance keeps the legacy +-0.5 window, intersected
        // with r= in either order.
        assert_eq!(
            bedrock("@e", &[("distance", "5")]).distance,
            Some((Some(4.5), Some(5.5)))
        );
        assert_eq!(
            bedrock("@e", &[("r", "5.4"), ("distance", "5")]).distance,
            Some((Some(4.5), Some(5.4)))
        );
        // A bare window reaching below zero clamps, it is not a
        // written negative bound: distance=0/0.3 match near
        // entities, distance=-0.3 still matches none, in both
        // the canonical rewrite and the tolerant fold.
        assert_eq!(
            bedrock("@e", &[("distance", "0")]).distance,
            Some((Some(0.0), Some(0.5)))
        );
        assert_eq!(
            bedrock("@e", &[("distance", "0.3")]).distance,
            Some((Some(0.0), Some(0.8)))
        );
        assert_eq!(
            bedrock("@e", &[("distance", "0.3"), ("distance", "..10")]).distance,
            Some((Some(0.0), Some(0.8)))
        );
        assert_eq!(
            bedrock("@e", &[("distance", "-0.3")]).distance,
            Some((Some(1.0), Some(0.0)))
        );
        // type=player keeps the Bedrock @e pool in the record.
        let s = bedrock("@e", &[("type", "player")]);
        assert!(s.include_entities);
        assert_eq!(s.types, [("minecraft:player".to_owned(), false)]);
        // Parked/unknown keys stay out of the record, not dropped
        // into a wider match by the parser: the caller enforces
        // family=/hasitem= beside it.
        let s = bedrock("@a", &[("hasitem", "{item=stone}"), ("bogus", "1")]);
        assert_eq!(s.limit, usize::MAX);
        assert_eq!(s.types, [("minecraft:player".to_owned(), false)]);
    }

    #[test]
    fn from_bedrock_tolerant_forms_keep_the_legacy_reading() {
        // limit=0/junk and swapped/non-finite bounds match none;
        // junk ranges match all; repeats intersect.
        assert_eq!(bedrock("@a", &[("limit", "0")]).limit, 0);
        assert_eq!(bedrock("@a", &[("limit", "junk")]).limit, 0);
        assert_eq!(
            bedrock("@e", &[("distance", "5..2")]).distance,
            Some((Some(1.0), Some(0.0)))
        );
        assert_eq!(
            bedrock("@e", &[("distance", "NaN..5")]).distance,
            Some((Some(1.0), Some(0.0)))
        );
        assert_eq!(bedrock("@e", &[("distance", "junk")]).distance, None);
        // Range sides the strict [0-9.-] scan cannot hold fold
        // through java_parse_double, like the bare value and the
        // r=/rm=/rx= aliases: exponent/+/-signed sides used to
        // widen distance=/x_rotation=/y_rotation= to match-all.
        assert_eq!(
            bedrock("@e", &[("distance", "1e1..2e1")]).distance,
            Some((Some(10.0), Some(20.0)))
        );
        assert_eq!(
            bedrock("@e", &[("distance", "..1e1")]).distance,
            Some((None, Some(10.0)))
        );
        assert_eq!(
            bedrock("@e", &[("distance", "+5..1e1")]).distance,
            Some((Some(5.0), Some(10.0)))
        );
        assert_eq!(
            bedrock("@e", &[("distance", "2e1..1e1")]).distance,
            Some((Some(1.0), Some(0.0)))
        );
        assert_eq!(
            bedrock("@e", &[("x_rotation", "1e1..2e1")]).x_rotation,
            Some((Some(10.0), Some(20.0)))
        );
        assert_eq!(
            bedrock("@e", &[("y_rotation", "+45")]).y_rotation,
            Some((Some(45.0), Some(45.0)))
        );
        // A junk side keeps the legacy match-all reading.
        assert_eq!(
            bedrock("@e", &[("distance", "5..junk")]).distance,
            None
        );
        assert_eq!(
            bedrock("@e", &[("x_rotation", "junk..5")]).x_rotation,
            None
        );
        assert_eq!(
            bedrock("@e", &[("distance", "..10"), ("distance", "3..")]).distance,
            Some((Some(3.0), Some(10.0)))
        );
        assert_eq!(
            bedrock("@e", &[("level", "-5..")]).level,
            Some((Some(1), Some(0)))
        );
        // Negative alias bounds match none too, in both readings:
        // `rm=-5`/`lm=-5` alone used to widen to everyone, and a
        // later positive bound must not revive them.
        for (kind, args) in [
            ("@e", &[("rm", "-5")][..]),
            ("@e", &[("r", "-5"), ("rm", "2")][..]),
            ("@e", &[("rm", "-5"), ("distance", "..10")][..]),
        ] {
            let (lo, hi) = bedrock(kind, args).distance.unwrap();
            assert!(lo > hi, "{args:?}");
        }
        for args in [
            &[("lm", "-5")][..],
            &[("l", "-5"), ("lm", "2")][..],
            &[("lm", "-5"), ("level", "..10")][..],
        ] {
            let (lo, hi) = bedrock("@a", args).level.unwrap();
            assert!(lo > hi, "{args:?}");
        }
        assert_eq!(sel("@e[rm=-5]").distance, Some((Some(1.0), Some(0.0))));
        assert_eq!(sel("@a[lm=-5]").level, Some((Some(1), Some(0))));
        // @s[limit=..] and repeated positive gamemode fold tolerantly.
        assert_eq!(bedrock("@s", &[("limit", "2")]).limit, 2);
        assert_eq!(
            bedrock("@a", &[("gamemode", "creative"), ("m", "survival")]).gamemodes,
            [
                ("creative".to_owned(), false),
                ("survival".to_owned(), false)
            ]
        );
        // Unknown token, long name and UUID records.
        let s = bedrock("@allies", &[]);
        assert_eq!((s.kind, s.token.as_deref()), ('e', Some("allies")));
        let s = bedrock("AveryLongPlayerNameHere", &[]);
        assert_eq!(s.player_name.as_deref(), Some("AveryLongPlayerNameHere"));
        let s = bedrock("123e4567-e89b-12d3-a456-426614174000", &[]);
        assert!(s.uuid.is_some() && s.player_name.is_none() && s.include_entities);
    }

    #[test]
    fn from_bedrock_tolerant_repeats_must_all_hold() {
        // A second positive type= used to overwrite the first, so
        // this matched skeletons; both entries now stand and the
        // caller requires every one.
        let s = bedrock("@a", &[("type", "zombie"), ("type", "skeleton")]);
        assert_eq!(
            s.types,
            [
                ("minecraft:zombie".to_owned(), false),
                ("minecraft:skeleton".to_owned(), false)
            ]
        );
        // The first positive type still replaces the @a default,
        // and negated/tag entries beside it are kept.
        let s = bedrock(
            "@a",
            &[("type", "!zombie"), ("type", "#undead"), ("type", "skeleton")],
        );
        assert_eq!(
            s.types,
            [
                ("minecraft:zombie".to_owned(), true),
                ("#minecraft:undead".to_owned(), false),
                ("minecraft:skeleton".to_owned(), false)
            ]
        );
        // Conflicting origin/delta repeats fail closed; equal
        // repeats and junk keep the legacy reading.
        assert!(
            bedrock("@e", &[("x", "1"), ("x", "2")]).pos[0]
                .is_some_and(|v| !v.is_finite())
        );
        assert_eq!(bedrock("@e", &[("x", "1"), ("x", "1")]).pos[0], Some(1.0));
        assert!(
            bedrock("@e", &[("dx", "1"), ("dx", "-1")]).delta[0]
                .is_some_and(|v| !v.is_finite())
        );
        // Conflicting sort repeats match none, even with a later
        // limit=; the same sort twice is one constraint.
        assert_eq!(
            bedrock(
                "@a",
                &[("sort", "nearest"), ("sort", "furthest"), ("limit", "5")]
            )
            .limit,
            0
        );
        let s = bedrock("@a", &[("sort", "nearest"), ("sort", "nearest")]);
        assert_eq!((s.limit, s.sort), (usize::MAX, Sort::Nearest));
        // Junk sort= fails closed instead of dropping to arbitrary;
        // any-case sort= folds like the other Bedrock values.
        assert_eq!(bedrock("@a", &[("sort", "junk")]).limit, 0);
        assert_eq!(
            bedrock("@e", &[("c", "2"), ("sort", "junk")]).limit,
            0
        );
        assert_eq!(
            bedrock("@a", &[("sort", "Nearest")]).sort,
            Sort::Nearest
        );
    }

    #[test]
    fn from_bedrock_tolerant_count_folds_and_fails_closed() {
        // Junk c= used to be dropped entirely (match-all); it now
        // matches none, like junk limit=.
        assert_eq!(bedrock("@a", &[("c", "junk")]).limit, 0);
        assert_eq!(bedrock("@a", &[("c", "junk"), ("limit", "5")]).limit, 0);
        // A tolerant trigger beside c= keeps the canonical fold:
        // count owns ordering, limit only truncates, either order.
        for args in [
            [("c", "-2"), ("limit", "1"), ("distance", "junk")],
            [("limit", "1"), ("c", "-2"), ("distance", "junk")],
            [("sort", "random"), ("c", "-2"), ("limit", "1")],
        ] {
            let s = bedrock("@e", &args);
            assert_eq!((s.limit, s.sort), (1, Sort::Furthest), "{args:?}");
        }
        // Repeated counts intersect; opposite signs match none.
        let s = bedrock("@e", &[("c", "5"), ("c", "2")]);
        assert_eq!((s.limit, s.sort), (2, Sort::Nearest));
        assert_eq!(bedrock("@e", &[("c", "2"), ("c", "-2")]).limit, 0);
        assert_eq!(bedrock("@e", &[("c", "0"), ("limit", "5")]).limit, 0);
    }

    #[test]
    fn zero_limit_beside_exact_count_encodes_match_none_in_both_fields() {
        // A written `limit=` folding to zero beside an exact
        // `c=` left only the bare record `limit = 0`: the
        // caller's count branch truncates by the count and only
        // re-applies a limit it can read under the exact key,
        // so a junk/negative limit, a quoted/padded key, a
        // padded value, or a zero repeat behind a valid first
        // limit was revivable to the count instead of matching
        // none. It now carries the impossible distance range
        // too, like every other match-none beside a count.
        for args in [
            vec![("limit", "junk"), ("c", "2")],
            vec![("limit", "-5"), ("c", "2")],
            vec![("limit", "0"), ("c", "2")],
            vec![("\"limit\"", "0"), ("c", "2")],
            vec![(" limit ", "0"), ("c", "2")],
            vec![("limit", " 0"), ("c", "2")],
            vec![("limit", "5"), ("limit", "0"), ("c", "2")],
            vec![("c", "0"), ("limit", "2")],
        ] {
            let s = bedrock("@e", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        // Controls keep their faithful record: a zero limit
        // with no exact `c=` for the count branch to read (a
        // quoted `c=` is as unseen there as a quoted limit),
        // and a positive effective limit beside the count.
        let s = bedrock("@e", &[("limit", "0")]);
        assert_eq!((s.limit, s.distance), (0, None));
        let s = bedrock("@e", &[("\"c\"", "2"), ("limit", "0")]);
        assert_eq!((s.limit, s.distance), (0, None));
        let s = bedrock("@e", &[("limit", "1"), ("c", "2")]);
        assert_eq!((s.limit, s.distance), (1, None));
        let s = bedrock("@e", &[("c", "2"), ("limit", "5")]);
        assert_eq!((s.limit, s.distance), (2, None));
    }

    #[test]
    fn from_bedrock_malformed_scores_and_advancements_fail_closed() {
        // No-range score piece: impossible range, not match-all.
        assert_eq!(
            bedrock("@a", &[("scores", "{kills}")]).scores,
            [("kills".to_owned(), (Some(1), Some(0)))]
        );
        // No-condition / junk-condition advancement pieces match
        // none instead of collapsing to all-false criteria.
        assert_eq!(
            bedrock("@a", &[("advancements", "{minecraft:story/root}")]).limit,
            0
        );
        assert_eq!(
            bedrock("@a", &[("advancements", "{minecraft:story/root=junk}")]).limit,
            0
        );
        assert_eq!(
            bedrock(
                "@a",
                &[("advancements", "{minecraft:story/root={enter=junk}}")]
            )
            .limit,
            0
        );
        // Bare/double-braced scores and an empty objective/id are
        // malformed, not match-all constraints.
        for args in [
            [("scores", "kills=0")],
            [("scores", "{{kills=0}}")],
            [("scores", "{=0}")],
            [("advancements", "{=false}")],
            [("advancements", "{minecraft:story/root={=false}}")],
        ] {
            assert_eq!(bedrock("@a", &args).limit, 0, "{args:?}");
        }
        // A quoted/punctuated objective or criterion name is
        // malformed in both syntaxes (canonical unquoted-word
        // read): kept verbatim, `scores={'kills'=..0}` looked up
        // a nonexistent objective, read the default score 0, and
        // passed everyone. Fail closed, count branch included.
        for args in [
            [("scores", "{'kills'=..0}")],
            [("scores", "{kills!=..0}")],
            [("scores", "{kills foo=..0}")],
            [("advancements", "{minecraft:story/root={'enter'=false}}")],
            [("advancements", "{minecraft:story/root={enter#=false}}")],
        ] {
            let s = bedrock("@a", &[args[0], ("c", "2")]);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        // An empty or comma-only map is malformed, not the empty
        // map: skipping every empty piece left no objective /
        // advancement at all and matched everyone (the canonical
        // parser errors on each). Only a genuinely empty braced
        // map stays the match-all empty map, and a comma-only
        // criteria map is not the empty criteria either.
        for args in [
            [("scores", "{,}")],
            [("scores", "{,,}")],
            [("scores", "{ , }")],
            [("advancements", "")],
            [("advancements", ",")],
            [("advancements", "{,}")],
            [("advancements", "{minecraft:story/root={,}}")],
        ] {
            let s = bedrock("@a", &[args[0], ("c", "2")]);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        for args in [
            [("scores", "{}")],
            [("scores", "{ }")],
            [("advancements", "{}")],
            [("advancements", "{ }")],
            [("advancements", "{minecraft:story/root={}}")],
        ] {
            let s = bedrock("@a", &args);
            assert_eq!(s.limit, usize::MAX, "{args:?}");
            assert_eq!(s.distance, None, "{args:?}");
        }
        // Canonical spacing after a type tag's `#` folds the same
        // in this fold as in the parser (`is_tag` skips it), even
        // beside a repeated arg that forces the tolerant reading.
        let s = bedrock(
            "@e",
            &[
                ("type", "!# undead"),
                ("distance", "..10"),
                ("distance", "3.."),
            ],
        );
        assert_eq!(s.types, [("#minecraft:undead".to_owned(), true)]);
        assert_eq!(s.limit, usize::MAX);
        // Well-formed criteria still fold tolerantly beside a
        // repeated advancements=.
        let s = bedrock(
            "@a",
            &[
                ("advancements", "{minecraft:story/root={enter=true}}"),
                ("advancements", "{minecraft:story/mine_stone=false}"),
            ],
        );
        assert_eq!(s.advancements.len(), 2);
        assert_eq!(s.limit, usize::MAX);
    }

    #[test]
    fn from_bedrock_negated_junk_fails_closed_even_beside_a_count() {
        // Junk gamemode / empty type/predicate ids used to keep a
        // name nothing has, so the negated form matched everyone.
        // They now match none — encoded in the distance range too,
        // so the caller's `c=` count branch cannot revive them
        // the way it could a bare `limit = 0`.
        for args in [
            [("m", "!junk")],
            [("gamemode", "!4")],
            [("type", "!")],
            [("type", "!#")],
            [("predicate", "!")],
            [("predicate", "!#foo")],
            [("predicate", "!foo:bar:baz")],
            [("type", "!foo:bar:baz")],
            [("type", "!#foo:bar:baz")],
            [("advancements", "{foo:bar:baz=false}")],
            [("sort", "junk")],
        ] {
            let s = bedrock("@e", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
            let s = bedrock("@e", &[args[0], ("c", "2")]);
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        // Valid negations still fold as constraints.
        let s = bedrock("@e", &[("m", "!1"), ("type", "!zombie")]);
        assert_eq!(s.limit, usize::MAX);
        assert_eq!(s.distance, None);
    }

    #[test]
    fn from_bedrock_haspermission_fails_closed_not_dropped() {
        // Bedrock `has_property=` is the same shape: no Selector
        // field, no per-entity property snapshot in the caller, so
        // dropping it matched everyone (`/kill
        // @e[has_property={wiki:property=true}]` killed all). It
        // fails closed too, negated entries included: without the
        // property data neither form can be proven.
        for args in [
            vec![("has_property", "{wiki:property=true}")],
            vec![("has_property", "{wiki:property=!true}"), ("c", "2")],
            vec![("r", "5"), ("has_property", "{level=3}")],
        ] {
            let s = bedrock("@e", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        // Bedrock `haspermission=` has no Selector field and the
        // caller enforces no permission snapshot beside the record
        // (unlike family=/hasitem=), so dropping it matched
        // everyone. It now matches none, in both encodings, on
        // the canonical and tolerant paths and beside a `c=`
        // count (whose caller branch could revive a bare limit).
        for args in [
            vec![("haspermission", "{camera=enabled}")],
            vec![("haspermission", "{movement=disabled}"), ("c", "2")],
            vec![("haspermission", "{camera=enabled}"), ("limit", "0")],
            vec![("r", "5"), ("haspermission", "{camera=enabled}")],
        ] {
            let s = bedrock("@a", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        // Without it the same selectors keep their normal record.
        assert_eq!(bedrock("@a", &[("c", "2")]).limit, 2);
        assert_eq!(
            bedrock("@a", &[("r", "5")]).distance,
            Some((None, Some(5.0)))
        );
    }

    #[test]
    fn from_bedrock_malformed_nbt_and_overflowing_level_bounds_fail_closed() {
        // Malformed `nbt=` is junk like malformed `predicate=`:
        // the caller cannot disprove the negated form, so
        // `nbt=!junk` used to pass everyone. Both encodings
        // match none, beside a `c=` count included.
        for args in [
            [("nbt", "!junk")],
            [("nbt", "!")],
            [("nbt", "!{x:1}junk")],
            [("nbt", "junk")],
        ] {
            let s = bedrock("@e", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
            let s = bedrock("@e", &[args[0], ("c", "2")]);
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        // A well-formed compound keeps the caller's reading:
        // recorded verbatim, negated included.
        let s = bedrock("@e", &[("nbt", "!{x:1b}")]);
        assert_eq!(s.nbt, [("{x:1b}".to_owned(), true)]);
        assert_eq!(s.limit, usize::MAX);
        // Level bounds past `i32` are written constraints, not
        // junk the tolerant fold may drop to match-all.
        for args in [
            [("level", "2147483648..")],
            [("level", "2147483648")],
            [("level", "-2147483649..")],
            [("lm", "2147483648")],
            [("lm", "-2147483649")],
        ] {
            let (lo, hi) = bedrock("@a", &args).level.unwrap();
            assert!(lo > hi, "{args:?}");
        }
        // The overflowing maximum side clamps instead of
        // dropping the range, and junk stays legacy match-all.
        assert_eq!(
            bedrock("@a", &[("level", "..2147483648")]).level,
            Some((None, Some(i32::MAX)))
        );
        assert_eq!(
            bedrock("@a", &[("l", "2147483648")]).level,
            Some((None, Some(i32::MAX)))
        );
        assert_eq!(bedrock("@a", &[("level", "junk")]).level, None);
        // Scores share the fold: an overflowing lower bound is
        // the impossible range, an overflowing upper bound
        // clamps rather than failing the objective.
        assert_eq!(
            bedrock("@a", &[("scores", "{kills=2147483648..}")]).scores,
            [("kills".to_owned(), (Some(1), Some(0)))]
        );
        assert_eq!(
            bedrock("@a", &[("scores", "{kills=..2147483648}")]).scores,
            [("kills".to_owned(), (None, Some(i32::MAX)))]
        );
        // Past `i64` the same rule holds: a syntactically valid
        // integer literal saturates instead of reading as junk,
        // so a huge lower bound still matches none and a huge
        // upper bound clamps, in `level=`/`l=`/`lm=`/`scores=`
        // alike (each used to widen to everyone).
        let huge = "99999999999999999999";
        for args in [
            [("level", "99999999999999999999..")],
            [("level", "99999999999999999999")],
            [("level", "..-99999999999999999999")],
            [("lm", huge)],
            [("l", "-99999999999999999999")],
        ] {
            let (lo, hi) = bedrock("@a", &args).level.unwrap();
            assert!(lo > hi, "{args:?}");
        }
        assert_eq!(
            bedrock("@a", &[("level", "..99999999999999999999")]).level,
            Some((None, Some(i32::MAX)))
        );
        assert_eq!(
            bedrock("@a", &[("l", huge)]).level,
            Some((None, Some(i32::MAX)))
        );
        assert_eq!(
            bedrock("@a", &[("scores", "{kills=99999999999999999999..}")]).scores,
            [("kills".to_owned(), (Some(1), Some(0)))]
        );
        assert_eq!(
            bedrock("@a", &[("scores", "{kills=..99999999999999999999}")]).scores,
            [("kills".to_owned(), (None, Some(i32::MAX)))]
        );
        // A huge count is effectively unbounded, not junk that
        // matches none; a huge negative count keeps its sign.
        assert_eq!(bedrock("@e", &[("limit", huge)]).limit, i64::MAX as usize);
        let s = bedrock("@e", &[("c", huge)]);
        assert_eq!((s.limit, s.sort), (i64::MAX as usize, Sort::Nearest));
        let s = bedrock("@e", &[("c", "-99999999999999999999")]);
        assert_eq!(
            (s.limit, s.sort),
            (i64::MIN.unsigned_abs() as usize, Sort::Furthest)
        );
        assert_eq!(
            bedrock("@e", &[("limit", "-99999999999999999999")]).limit,
            0
        );
        // Junk with digits in it is still junk, not a saturated
        // bound: the legacy readings are unchanged.
        assert_eq!(
            bedrock("@a", &[("level", "99999999999999999999x..")]).level,
            None
        );
        assert_eq!(
            bedrock("@e", &[("limit", "99999999999999999999x")]).limit,
            0
        );
    }

    #[test]
    fn from_bedrock_tolerant_inverted_values_trim_and_unquote_like_the_parser() {
        // A repeated `distance=` forces the tolerant fold. There,
        // whitespace after `!` used to stay in the value, so
        // `name=! Alice` compared against `" Alice"` and the
        // negated form passed everyone; quoted names kept their
        // quotes the same way, and `type=! zombie`/`m=! 1` failed
        // closed as junk instead of folding.
        let trigger = [("distance", "..10"), ("distance", "3..")];
        let with = |extra: (&str, &str)| {
            let mut args = trigger.to_vec();
            args.push(extra);
            bedrock("@e", &args)
        };
        assert_eq!(
            with(("name", "! Alice")).names,
            [("Alice".to_owned(), true)]
        );
        assert_eq!(
            with(("name", "!'Alice'")).names,
            [("Alice".to_owned(), true)]
        );
        // Unquoted Bedrock names keep their internal spaces.
        assert_eq!(
            with(("name", "! John Doe")).names,
            [("John Doe".to_owned(), true)]
        );
        assert_eq!(
            with(("type", "! zombie")).types,
            [("minecraft:zombie".to_owned(), true)]
        );
        assert_eq!(
            with(("m", "! 1")).gamemodes,
            [("creative".to_owned(), true)]
        );
        assert_eq!(with(("tag", "! vip")).tags, [("vip".to_owned(), true)]);
        assert_eq!(
            with(("team", "! red")).teams,
            [("red".to_owned(), true)]
        );
        // Malformed negated values match none in both encodings,
        // not everyone: an unterminated quoted name, and
        // tag/team values no unquoted word can hold. A second or
        // embedded `!` is the same junk: kept verbatim it named
        // a `!Alice`/`!vip`/`!red` nobody has, so the negated
        // form passed everyone. A quoted name may still carry
        // the `!` as part of the name itself.
        assert_eq!(
            with(("name", "!'Al!ice'")).names,
            [("Al!ice".to_owned(), true)]
        );
        for extra in [
            ("name", "!'Alice"),
            ("name", "!!Alice"),
            ("name", "!Al!ice"),
            ("tag", "!foo bar"),
            ("tag", "!!vip"),
            ("tag", "!vi!p"),
            ("team", "!red team"),
            ("team", "!!red"),
        ] {
            let s = with(extra);
            assert_eq!(s.limit, 0, "{extra:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{extra:?}");
        }
        // The empty tag/team forms keep their meaning.
        assert_eq!(with(("tag", "!")).tags, [(String::new(), true)]);
        assert_eq!(with(("team", "")).teams, [(String::new(), false)]);
    }

    #[test]
    fn kind_defaults_on_a_reused_record_drop_the_stale_player_type() {
        let mut s = Selector::default();
        assert!(apply_kind_defaults(&mut s, 'p'));
        assert!(apply_kind_defaults(&mut s, 'a'));
        assert_eq!(s.types, [("minecraft:player".to_owned(), false)]);
        assert!(apply_kind_defaults(&mut s, 'e'));
        assert!(s.types.is_empty() && s.include_entities);
        // A reused bare-name/UUID record is a kind selector now,
        // not still that identity beside the kind defaults.
        s.player_name = Some("Alice".to_owned());
        s.uuid = Some(7);
        assert!(apply_kind_defaults(&mut s, 'a'));
        assert!(s.player_name.is_none() && s.uuid.is_none());
        // An unknown kind still leaves the record untouched.
        s.player_name = Some("Alice".to_owned());
        assert!(!apply_kind_defaults(&mut s, 'q'));
        assert_eq!(s.player_name.as_deref(), Some("Alice"));
    }

    #[test]
    fn from_bedrock_tolerant_token_keeps_canonical_case() {
        // The canonical parser lower-cases the whole `@`-token;
        // a tolerant trigger (repeated option) beside an
        // upper-case token used to keep `@INITIATOR`/`@Allies`
        // verbatim, a different record than the canonical fold.
        let trigger = [("distance", "..10"), ("distance", "3..")];
        for (kind, token) in [
            ("@INITIATOR", "initiator"),
            ("@Allies", "allies"),
            ("@Q", "q"),
            // The borrowed-fold fast path: an already-lowercase
            // ASCII token is stored verbatim, and a non-ASCII
            // token still takes the full Unicode fold (`İ`
            // lower-cases to `i` + combining dot above), exactly
            // as the plain `to_lowercase` this replaced did.
            ("@initiator", "initiator"),
            ("@Équipe", "équipe"),
            ("@İ", "i\u{307}"),
        ] {
            let s = bedrock(kind, &trigger);
            assert_eq!((s.kind, s.token.as_deref()), ('e', Some(token)), "{kind}");
        }
        // A bare player name is not an `@`-token: case survives.
        let s = bedrock("Alice", &trigger);
        assert_eq!(s.player_name.as_deref(), Some("Alice"));
    }

    #[test]
    fn suggestions_offer_initiator_and_bedrock_aliases_parser_accepts() {
        let reg = Registries {
            permission: 2,
            ..Registries::default()
        };
        let offered = |input: &str| -> Vec<String> {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &reg, &|_| {});
            builder.out.into_iter().map(|s| s.text).collect()
        };
        // Every kind `parse_selector` accepts is offered, the
        // Bedrock whole word included.
        let kinds = offered("@");
        for kind in ["@p", "@a", "@r", "@s", "@e", "@n", "@initiator"] {
            assert!(kinds.iter().any(|t| t == kind), "{kind} in {kinds:?}");
        }
        // Every alias `handle` folds is offered beside the Java
        // options; the parked keys this parser cannot fold are not.
        let options = offered("@e[");
        for key in [
            "distance=", "c=", "r=", "rm=", "l=", "lm=", "m=", "rx=", "rxm=", "ry=", "rym=",
        ] {
            assert!(options.iter().any(|t| t == key), "{key} in {options:?}");
        }
        for key in ["family=", "hasitem=", "haspermission=", "has_property="] {
            assert!(!options.iter().any(|t| t == key), "{key} in {options:?}");
        }
        // The same `option_usable` gate that rejects them in the
        // parser keeps count/limit/sort off `@s[`.
        let self_options = offered("@s[");
        for key in ["c=", "limit=", "sort="] {
            assert!(
                !self_options.iter().any(|t| t == key),
                "{key} in {self_options:?}"
            );
        }
        assert!(self_options.iter().any(|t| t == "r="), "{self_options:?}");
    }

    #[test]
    fn from_bedrock_quoted_option_keys_fold_not_drop() {
        // `parse_options` accepts a quoted key, so the Bedrock
        // entry must too: matching the raw tokenised key dropped
        // `@e["name"=Alice]` into a match-everyone record and let
        // `@e["haspermission"=…]` escape the fail-closed rule.
        // Canonical and tolerant (repeated-option) paths alike.
        let s = bedrock("@e", &[("\"name\"", "Alice")]);
        assert_eq!(s.names, [("Alice".to_owned(), false)]);
        let s = bedrock("@e", &[("'type'", "zombie"), (" distance ", "..10")]);
        assert_eq!(s.types, [("minecraft:zombie".to_owned(), false)]);
        assert_eq!(s.distance, Some((None, Some(10.0))));
        let s = bedrock(
            "@e",
            &[
                ("\"distance\"", "..10"),
                ("distance", "3.."),
                ("\"name\"", "!Alice"),
            ],
        );
        assert_eq!(s.names, [("Alice".to_owned(), true)]);
        assert_eq!(s.distance, Some((Some(3.0), Some(10.0))));
        for key in ["\"haspermission\"", "'has_property'"] {
            let s = bedrock("@a", &[(key, "{camera=enabled}"), ("c", "2")]);
            assert_eq!(s.limit, 0, "{key}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{key}");
        }
        // Whitespace inside the quotes is part of the key (the
        // parser's unknown option), not a spelling of `name`.
        let s = bedrock("@e", &[("\" name \"", "Alice")]);
        assert!(s.names.is_empty());
        // The parked pair is enforced by the caller under the
        // exact unquoted key only, so a quoted spelling would be
        // dropped beside the record and widen to everyone: it
        // fails closed here instead. The exact spelling stays
        // parked (caller-enforced), not folded or failed.
        for (key, value) in [
            ("\"family\"", "mob"),
            ("'hasitem'", "{item=stone}"),
            ("\" family \"", "mob"),
        ] {
            let s = bedrock("@a", &[(key, value), ("c", "2")]);
            assert_eq!(s.limit, 0, "{key}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{key}");
        }
        let s = bedrock("@a", &[("family", "mob")]);
        assert_eq!(s.limit, usize::MAX);
        assert_eq!(s.types, [("minecraft:player".to_owned(), false)]);
        // A quoted `c=`/`r=` beside a written origin: the caller
        // keys origin ordering/radius on the exact key, so the
        // folded record would measure from the executor.
        for key in ["\"c\"", "\"r\"", "'rm'"] {
            let s = bedrock("@e", &[("x", "100"), (key, "2")]);
            assert_eq!(s.limit, 0, "{key}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{key}");
        }
        // Without an origin the quoted count folds exactly as the
        // unquoted one (nearest from the executor either way).
        let s = bedrock("@e", &[("\"c\"", "2")]);
        assert_eq!((s.limit, s.sort), (2, Sort::Nearest));
        // A padded key is just as unseen beside the record as a
        // quoted one: the caller looks the exact key up, so
        // `@e[ family =!mob]` widened to everyone and a padded
        // `c=` beside an origin measured from the executor.
        for args in [
            vec![(" family ", "!mob"), ("c", "2")],
            vec![("x", "100"), (" c ", "2")],
        ] {
            let s = bedrock("@e", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        // Symmetrically, a quoted/padded origin beside an exact
        // `c=`/`r=`/`rm=`: the caller looks the origin up under
        // the exact unquoted key, so it measured the count/radius
        // from the executor instead of the written origin.
        for args in [
            vec![("\"x\"", "100"), ("c", "2")],
            vec![(" y ", "100"), ("r", "2")],
            vec![("'z'", "100"), ("rm", "2")],
        ] {
            let s = bedrock("@e", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        // An exact origin beside an exact count, and a quoted
        // origin with no count/radius branch beside it, still fold.
        assert_eq!(bedrock("@e", &[("x", "100"), ("c", "2")]).limit, 2);
        assert_eq!(bedrock("@e", &[("\"x\"", "100")]).pos[0], Some(100.0));
        // The caller strips `!` and compares the rest of a
        // `family=` value verbatim against its bare lowercase
        // family names, so a non-canonical spelling never equals
        // one: the negated form passed everyone instead of
        // excluding the family. It fails closed here, beside a
        // `c=` count included; the canonical spelling stays
        // parked for the caller to enforce.
        for value in ["!Mob", "MOB", "! mob", "'mob'", "!", "", "minecraft:mob"] {
            let s = bedrock("@e", &[("family", value), ("c", "2")]);
            assert_eq!(s.limit, 0, "{value:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{value:?}");
        }
        for value in ["mob", "!undead", "custom_family2"] {
            let s = bedrock("@e", &[("family", value)]);
            assert_eq!(s.limit, usize::MAX, "{value:?}");
            assert_eq!(s.distance, None, "{value:?}");
        }
        // A case-variant or malformed-quoted known key is read by
        // neither owner: the parser's keys are exact lowercase and
        // the caller looks `family=`/`hasitem=` up verbatim, so
        // `Name=!Alice`/`Family=!mob` widened to everyone and
        // `HasPermission=` escaped the fail-closed rule entirely.
        // They match none in both encodings, beside a `c=` count
        // included; the exact lowercase spellings above still fold
        // or stay parked as before.
        for (key, value) in [
            ("Name", "!Alice"),
            ("TYPE", "!zombie"),
            ("Family", "!mob"),
            ("HasItem", "{item=stone}"),
            ("HasPermission", "{camera=enabled}"),
            ("HAS_PROPERTY", "{wiki:property=true}"),
            ("'name\"", "!Alice"),
            ("''type''", "!zombie"),
        ] {
            let s = bedrock("@e", &[(key, value), ("c", "2")]);
            assert_eq!(s.limit, 0, "{key}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{key}");
        }
    }

    #[test]
    fn empty_name_fails_closed_not_passes_everyone() {
        // Nobody is named "", so `name=!` (and `name=!''`) used
        // to pass everyone, unlike empty `type=!`/`predicate=!`/
        // `family=!`, which already fail closed. Canonical and
        // tolerant (repeated-option) paths alike, beside `c=`.
        for text in ["@e[name=!]", "@e[name=]", "@e[name=!'']"] {
            assert!(
                parse(&mut Reader::new(text), &Registries::default(), true).is_err(),
                "{text}"
            );
        }
        for args in [
            vec![("name", "!"), ("c", "2")],
            vec![("name", ""), ("c", "2")],
            vec![("name", "!''"), ("distance", "..10"), ("distance", "3..")],
        ] {
            let s = bedrock("@e", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
            assert!(s.names.is_empty(), "{args:?}");
        }
        // A real name still folds in both forms.
        assert_eq!(
            bedrock("@e", &[("name", "!Alice")]).names,
            [("Alice".to_owned(), true)]
        );
    }

    #[test]
    fn contradictory_advancement_criterion_fails_closed_not_passes_holders() {
        // Every repeated constraint must hold, but a criterion
        // written both ways (`{a=true,a=false}`) survived as two
        // entries and the caller's any-true-criterion collapse
        // read it as "has the advancement", passing its holders
        // instead of matching none. Canonical and tolerant
        // (repeated-option) paths alike, beside `c=`.
        assert!(parse(
            &mut Reader::new("@e[advancements={minecraft:x={a=true,a=false}}]"),
            &Registries::default(),
            true,
        )
        .is_err());
        for args in [
            vec![
                ("advancements", "{minecraft:x={a=true,a=false}}"),
                ("c", "2"),
            ],
            vec![
                ("advancements", "{minecraft:x={a=false,a=true}}"),
                ("distance", "..10"),
                ("distance", "3.."),
            ],
        ] {
            let s = bedrock("@e", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
            assert!(s.advancements.is_empty(), "{args:?}");
        }
        // A criterion repeated with the same state, and distinct
        // criteria, still fold as before.
        let s = bedrock(
            "@e",
            &[("advancements", "{minecraft:x={a=true,a=true,b=false}}")],
        );
        assert_eq!(
            s.advancements,
            [(
                "minecraft:x".to_owned(),
                AdvCondition::Criteria(vec![
                    ("a".to_owned(), true),
                    ("a".to_owned(), true),
                    ("b".to_owned(), false),
                ]),
            )]
        );
    }

    #[test]
    fn unquoted_name_punctuation_fails_closed_not_passes_everyone() {
        // The canonical unquoted-word read stops at any character
        // it cannot hold, not just selector punctuation: keeping
        // `name=!Alice#Bob` (or `@`/`\`) verbatim in the tolerant
        // fold compared against a name nobody has, so the negated
        // form passed everyone instead of excluding anyone.
        assert!(parse(
            &mut Reader::new("@e[name=!Alice#Bob]"),
            &Registries::default(),
            true,
        )
        .is_err());
        for args in [
            vec![("name", "!Alice#Bob"), ("c", "2")],
            vec![("name", "!Alice@Bob"), ("c", "2")],
            vec![
                ("name", "!Alice\\Bob"),
                ("distance", "..10"),
                ("distance", "3.."),
            ],
        ] {
            let s = bedrock("@e", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
            assert!(s.names.is_empty(), "{args:?}");
        }
        // A quoted name may still carry the punctuation, and an
        // unquoted Bedrock name with a space still folds.
        assert_eq!(
            sel("@e[name=!\"Alice#Bob\"]").names,
            [("Alice#Bob".to_owned(), true)]
        );
        assert_eq!(
            bedrock("@e", &[("name", "!'Alice#Bob'")]).names,
            [("Alice#Bob".to_owned(), true)]
        );
        assert_eq!(
            bedrock("@e", &[("name", "!Alice Bob")]).names,
            [("Alice Bob".to_owned(), true)]
        );
    }

    #[test]
    fn tag_team_punctuation_fails_closed_not_passes_everyone() {
        // The canonical unquoted-word read stops at any character
        // it cannot hold, not just selector punctuation: keeping
        // `tag=!vip#x` (or `@`/`\`, or a `team=` colon) verbatim
        // in the tolerant fold compared against a tag/team nobody
        // has, so the negated form passed everyone.
        assert!(parse(
            &mut Reader::new("@e[tag=!vip#x]"),
            &Registries::default(),
            true,
        )
        .is_err());
        for extra in [
            ("tag", "!vip#x"),
            ("tag", "!vip@x"),
            ("tag", "!vip\\x"),
            ("tag", "!:vip"),
            ("tag", "!vip:"),
            ("tag", "!a:b:c"),
            ("team", "!red#x"),
            ("team", "!red:blue"),
        ] {
            // A repeated `distance=` forces the tolerant fold.
            let s = bedrock(
                "@e",
                &[extra, ("distance", "..10"), ("distance", "3..")],
            );
            assert_eq!(s.limit, 0, "{extra:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{extra:?}");
            assert!(s.tags.is_empty() && s.teams.is_empty(), "{extra:?}");
        }
        // A namespaced Bedrock tag still folds in the tolerant
        // reading, as does a plain team name.
        let s = bedrock(
            "@e",
            &[
                ("tag", "!custom:vip"),
                ("team", "!red"),
                ("distance", "..10"),
                ("distance", "3.."),
            ],
        );
        assert_eq!(s.tags, [("custom:vip".to_owned(), true)]);
        assert_eq!(s.teams, [("red".to_owned(), true)]);
    }

    #[test]
    fn quoted_sort_survives_the_caller_injected_nearest_default() {
        // The caller appends its `@p`/`@n` default `sort=nearest`
        // when the exact unquoted `sort` key is absent, so a
        // quoted `sort=furthest` (which this parser reads) used
        // to arrive here as a conflicting repeated sort and match
        // nobody instead of the furthest player/entity.
        let s = bedrock("@p", &[("\"sort\"", "furthest"), ("sort", "nearest")]);
        assert_eq!((s.limit, s.sort), (1, Sort::Furthest));
        assert_eq!(s.types, [("minecraft:player".to_owned(), false)]);
        let s = bedrock("@n", &[("'sort'", "random"), ("sort", "nearest")]);
        assert_eq!((s.limit, s.sort), (1, Sort::Random));
        // Beside a `c=` count too: the count owns the ordering and
        // the appended default must not fail the selector closed.
        let s = bedrock(
            "@p",
            &[("\"sort\"", "furthest"), ("c", "2"), ("sort", "nearest")],
        );
        assert_eq!((s.limit, s.sort, s.distance), (2, Sort::Nearest, None));
        // A quoted sort alone still folds through the canonical
        // parser, and genuine conflicting repeats still match
        // none in both encodings.
        assert_eq!(
            bedrock("@p", &[("\"sort\"", "furthest")]).sort,
            Sort::Furthest
        );
        for args in [
            vec![("sort", "furthest"), ("sort", "nearest")],
            vec![("\"sort\"", "furthest"), ("\"sort\"", "nearest")],
            vec![("\"sort\"", "furthest"), ("sort", "random")],
        ] {
            let s = bedrock("@p", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        // Only the shape the caller actually appends is excused:
        // it appends no default for `@e`/`@a`, never mid-args,
        // not for `@n` beside an exact `c=`, and always with the
        // exact value `nearest`. Each pair below is therefore two
        // written conflicting sorts and matches none in both
        // encodings, instead of silently keeping the first.
        for (kind, args) in [
            ("@e", vec![("\"sort\"", "furthest"), ("sort", "nearest")]),
            ("@a", vec![("'sort'", "random"), ("sort", "nearest")]),
            (
                "@p",
                vec![
                    ("\"sort\"", "furthest"),
                    ("sort", "nearest"),
                    ("name", "Alice"),
                ],
            ),
            ("@p", vec![("\"sort\"", "furthest"), ("sort", " Nearest ")]),
            (
                "@n",
                vec![
                    ("\"sort\"", "furthest"),
                    ("c", "2"),
                    ("sort", "nearest"),
                ],
            ),
        ] {
            let s = bedrock(kind, &args);
            assert_eq!(s.limit, 0, "{kind} {args:?}");
            assert_eq!(
                s.distance,
                Some((Some(1.0), Some(0.0))),
                "{kind} {args:?}"
            );
        }
        // The excused shape still folds: kind case does not
        // matter, and a quoted `c=` is as unseen to the `@n`
        // branch as the quoted sort, so its appended default
        // still arrives beside the count.
        assert_eq!(
            bedrock("@P", &[("\"sort\"", "furthest"), ("sort", "nearest")]).sort,
            Sort::Furthest
        );
        let s = bedrock(
            "@n",
            &[("\"sort\"", "furthest"), ("\"c\"", "2"), ("sort", "nearest")],
        );
        assert_eq!((s.limit, s.sort, s.distance), (2, Sort::Nearest, None));
    }

    #[test]
    fn empty_nbt_compound_is_identity_not_inverted_by_no_data_caller() {
        // `nbt={}` is a subset of every entity's NBT, so the
        // positive form matches everyone and `nbt=!{}` matches
        // none; left in the record, the caller's no-data
        // approximation inverted both (positive failed closed,
        // negated passed everyone). Canonical and tolerant
        // (repeated-option) paths alike, beside `c=` included.
        for value in ["{}", "{ }"] {
            let s = bedrock("@e", &[("nbt", value)]);
            assert_eq!(s.limit, usize::MAX, "{value}");
            assert_eq!(s.distance, None, "{value}");
            assert!(s.nbt.is_empty(), "{value}");
        }
        for args in [
            vec![("nbt", "!{}"), ("c", "2")],
            vec![("nbt", "!{ }"), ("distance", "..10"), ("distance", "3..")],
        ] {
            let s = bedrock("@e", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        // The identity drops alone: a real constraint beside it
        // still folds, and a non-empty compound keeps the
        // caller's positive/negated reading in the record.
        let s = bedrock("@e", &[("nbt", "{}"), ("name", "Alice")]);
        assert!(s.nbt.is_empty());
        assert_eq!(s.names, [("Alice".to_owned(), false)]);
        assert_eq!(
            bedrock("@e", &[("nbt", "{Health:20f}")]).nbt,
            [("{Health:20f}".to_owned(), false)]
        );
        assert_eq!(
            bedrock("@e", &[("nbt", "!{Health:20f}")]).nbt,
            [("{Health:20f}".to_owned(), true)]
        );
        // The canonical Java parser keeps the entry verbatim;
        // only the Bedrock entry folds the identity.
        assert_eq!(sel("@e[nbt=!{}]").nbt, [("{}".to_owned(), true)]);
    }

    #[test]
    fn junk_radius_beside_origin_does_not_shift_distance() {
        // The caller keys its radius origin on the exact
        // `r=`/`rm=` key's presence alone, so a junk exact bound
        // beside a written origin moved a real `distance=` from
        // the executor to that origin even though it folded no
        // range: `@e[x=100,r=junk,distance=..5]` matched around
        // x=100 instead of around the executor. It fails closed
        // in both encodings, beside a `c=` count included.
        for args in [
            vec![("x", "100"), ("r", "junk"), ("distance", "..5")],
            vec![("y", "64"), ("rm", ""), ("distance", "5")],
            vec![("z", "-100"), ("r", "5junk"), ("\"distance\"", "..5")],
            vec![
                ("x", "100"),
                ("r", "junk"),
                ("distance", "..5"),
                ("c", "2"),
            ],
        ] {
            let s = bedrock("@e", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        // Junk alone keeps the legacy reading: no distance range
        // to shift, a junk distance, no origin in the record, or
        // a valid bound beside the junk one supplying the range
        // that legitimately moves the origin.
        assert_eq!(
            bedrock("@e", &[("x", "100"), ("r", "junk")]).limit,
            usize::MAX
        );
        assert_eq!(
            bedrock("@e", &[("x", "100"), ("r", "junk"), ("distance", "junk")]).distance,
            None
        );
        assert_eq!(
            bedrock("@e", &[("r", "junk"), ("distance", "..5")]).distance,
            Some((None, Some(5.0)))
        );
        assert_eq!(
            bedrock("@e", &[("x", "junk"), ("r", "junk"), ("distance", "..5")]).distance,
            Some((None, Some(5.0)))
        );
        assert_eq!(
            bedrock(
                "@e",
                &[("x", "100"), ("r", "junk"), ("r", "5"), ("distance", "..10")]
            )
            .distance,
            Some((None, Some(5.0)))
        );
    }

    #[test]
    fn top_level_comma_in_a_value_does_not_inject_a_second_option() {
        // The caller tokenises on top-level commas and strips
        // one pair of surrounding double quotes, so
        // `@p[sort="nearest,limit=100"]` arrives as the single
        // arg below. Spliced verbatim into the reconstructed
        // canonical token, its comma ended the written option
        // and `limit=100` parsed as a second, unwritten option,
        // widening `@p` from one target to a hundred. The value
        // now keeps the tolerant reading of the one written
        // option: junk sort/tag/nbt/scores match none in both
        // encodings, and a junk range keeps its legacy match-all
        // without the injected limit.
        for args in [
            vec![("sort", "nearest,limit=100")],
            vec![("tag", "vip,c=100")],
            vec![("nbt", "!{Health:20f},limit=100")],
            vec![("scores", "{kills=1},limit=100")],
            vec![("advancements", "{minecraft:x=true},limit=100")],
        ] {
            let s = bedrock("@p", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        let s = bedrock("@p", &[("distance", "..5,limit=100")]);
        assert_eq!((s.limit, s.distance), (1, None));
        // Commas nested in a map value or inside a quoted name
        // are part of the one written value and still fold
        // through the canonical parser.
        let s = bedrock("@e", &[("scores", "{kills=1,deaths=..2}")]);
        assert_eq!(
            s.scores,
            [
                ("kills".to_owned(), (Some(1), Some(1))),
                ("deaths".to_owned(), (None, Some(2))),
            ]
        );
        let s = bedrock(
            "@e",
            &[("advancements", "{minecraft:x=true,minecraft:y=false}")],
        );
        assert_eq!(s.advancements.len(), 2);
        let s = bedrock("@e", &[("nbt", "{Health:20f,Air:300s}")]);
        assert_eq!(
            s.nbt,
            [("{Health:20f,Air:300s}".to_owned(), false)]
        );
        let s = bedrock("@e", &[("name", "\"Alice,Bob\"")]);
        assert_eq!(s.names, [("Alice,Bob".to_owned(), false)]);
    }

    #[test]
    fn padded_count_value_beside_origin_does_not_order_from_executor() {
        // The caller strips one pair of double quotes from a
        // value but reads an exact `c=` count with an untrimmed
        // long parse, so `@e[x=100,c=" 2"]` arrives here as
        // `c= 2`: the record folded the count, yet the caller's
        // origin-ordering branch never ran and the nearest two
        // were taken from the executor instead of x=100. It
        // fails closed in both encodings, whichever axis carries
        // the origin and whatever sign the count has.
        for args in [
            vec![("x", "100"), ("c", " 2")],
            vec![("y", "64"), ("c", "2 ")],
            vec![("z", "-100"), ("c", "\t-2")],
            vec![("x", "100"), ("c", " 5"), ("c", "2")],
        ] {
            let s = bedrock("@e", &args);
            assert_eq!(s.limit, 0, "{args:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{args:?}");
        }
        // Without an origin the padded count folds as before
        // (executor ordering is the count's own), an exact count
        // beside an origin still folds, and a padded repeat
        // behind a valid first count -- the one the caller
        // reads -- only truncates through the record.
        let s = bedrock("@e", &[("c", " 2")]);
        assert_eq!((s.limit, s.sort), (2, Sort::Nearest));
        assert_eq!(bedrock("@e", &[("x", "100"), ("c", "2")]).limit, 2);
        let s = bedrock("@e", &[("x", "100"), ("c", "5"), ("c", " 2")]);
        assert_eq!((s.limit, s.distance), (2, None));
    }

    #[test]
    fn map_entries_need_commas_and_trailing_comma_may_be_spaced() {
        // The canonical map loops read the next entry with no
        // comma at all (`{kills=1 deaths=2}` folded both ranges),
        // while the tolerant fold read that piece as one junk
        // range and matched none; and a spaced trailing comma
        // (`{kills=1, }`) errored here but folded there. Both
        // spellings must land the same way in either fold.
        for text in [
            "@e[scores={kills=1 deaths=2}]",
            "@e[advancements={minecraft:story/root=true minecraft:story/mine_stone=false}]",
            "@e[advancements={minecraft:story/root={a=true b=false}}]",
        ] {
            assert!(
                parse(&mut Reader::new(text), &Registries::default(), true).is_err(),
                "{text}"
            );
            // Forced into the tolerant fold by a repeated option,
            // the same map matches none, not both entries.
            let (key, value) = text
                .strip_prefix("@e[")
                .and_then(|t| t.strip_suffix(']'))
                .and_then(|t| t.split_once('='))
                .unwrap();
            let s = bedrock("@e", &[(key, value), (key, value)]);
            if key == "scores" {
                // Match-none as the impossible score range.
                assert!(
                    s.scores.iter().any(|(_, range)| *range == (Some(1), Some(0))),
                    "{text}: {:?}",
                    s.scores
                );
            } else {
                assert_eq!(s.limit, 0, "{text}");
                assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{text}");
            }
        }
        // Spaced trailing commas fold in both readings.
        let s = sel("@e[scores={kills=1, }]");
        assert_eq!(s.scores, [("kills".to_owned(), (Some(1), Some(1)))]);
        let s = bedrock(
            "@e",
            &[("scores", "{kills=1, }"), ("scores", "{deaths=2}")],
        );
        assert_eq!(
            s.scores,
            [
                ("kills".to_owned(), (Some(1), Some(1))),
                ("deaths".to_owned(), (Some(2), Some(2))),
            ]
        );
        let s = sel("@e[advancements={minecraft:story/root={a=true, }, }]");
        assert_eq!(
            s.advancements,
            [(
                "minecraft:story/root".to_owned(),
                AdvCondition::Criteria(vec![("a".to_owned(), true)])
            )]
        );
    }

    #[test]
    fn canonical_reconstruction_keeps_written_values_and_distance_rewrite() {
        // The reconstructed token borrows each written value
        // (only the bare-`distance=` rewrite owns a string), so
        // every branch must fold exactly as the cloned form did:
        // plain values and a written range verbatim, a bare
        // distance as its +-0.5 window, a written negative bare
        // distance match-none, and junk distance the legacy
        // match-all.
        let s = bedrock(
            "@e",
            &[("name", "Alice"), ("tag", "vip"), ("distance", "5")],
        );
        assert_eq!(s.names, [("Alice".to_owned(), false)]);
        assert_eq!(s.tags, [("vip".to_owned(), false)]);
        assert_eq!(s.distance, Some((Some(4.5), Some(5.5))));
        let s = bedrock("@e", &[("scores", "{kills=1,deaths=..2}"), ("distance", "2..5")]);
        assert_eq!(
            s.scores,
            [
                ("kills".to_owned(), (Some(1), Some(1))),
                ("deaths".to_owned(), (None, Some(2))),
            ]
        );
        assert_eq!(s.distance, Some((Some(2.0), Some(5.0))));
        let s = bedrock("@e", &[("distance", "-5")]);
        assert_eq!(s.distance, Some((Some(1.0), Some(0.0))));
        let s = bedrock("@e", &[("distance", "junk")]);
        assert_eq!((s.limit, s.distance), (usize::MAX, None));
    }

    #[test]
    fn empty_option_key_fails_closed_not_passes_everyone() {
        // The canonical parser rejects an empty option key as an
        // unknown option, but the Bedrock entry used to fall
        // through as an ignored unknown key: `@e[=Alice]` (and
        // its quoted-empty spellings) widened to everyone instead
        // of matching none. It fails closed in both encodings,
        // beside a `c=` count included.
        for text in ["@e[=Alice]", "@e[\"\"=Alice]", "@e[''=Alice]"] {
            assert!(
                parse(&mut Reader::new(text), &Registries::default(), true).is_err(),
                "{text}"
            );
        }
        for key in ["", "   ", "\"\"", "''", "\" \""] {
            let s = bedrock("@e", &[(key, "Alice"), ("c", "2")]);
            assert_eq!(s.limit, 0, "{key:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{key:?}");
            assert!(s.names.is_empty(), "{key:?}");
        }
        // A named unknown key keeps the legacy tolerant reading,
        // and a real constraint beside it still folds.
        let s = bedrock("@e", &[("bogus", "1"), ("name", "Alice")]);
        assert_eq!(s.limit, usize::MAX);
        assert_eq!(s.names, [("Alice".to_owned(), false)]);
    }

    #[test]
    fn map_empty_entries_fail_closed_not_fold_the_rest() {
        // An empty entry at the start or middle of a map (a
        // leading/double comma) is malformed syntax the
        // canonical loops reject, but the tolerant fold skipped
        // the empty piece and folded the rest as a valid
        // constraint: `scores={,kills=..0}` passed everyone at
        // the default score 0 and `advancements={,x=false}`
        // passed every non-holder, instead of matching none.
        for (key, value) in [
            ("scores", "{,kills=..0}"),
            ("scores", "{kills=1,,deaths=2}"),
            ("scores", "{kills=1,,}"),
            ("advancements", "{,minecraft:story/root=false}"),
            (
                "advancements",
                "{minecraft:story/root=true,,minecraft:story/mine_stone=false}",
            ),
            ("advancements", "{minecraft:story/root={,a=true}}"),
            ("advancements", "{minecraft:story/root={a=true,,b=false}}"),
        ] {
            let text = format!("@e[{key}={value}]");
            assert!(
                parse(&mut Reader::new(&text), &Registries::default(), true)
                    .is_err(),
                "{text}"
            );
            let s = bedrock("@e", &[(key, value), ("c", "2")]);
            assert_eq!(s.limit, 0, "{text}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{text}");
        }
        // A single trailing comma (spaced or not) and the
        // genuinely empty map still fold in both readings.
        let s = bedrock("@e", &[("scores", "{kills=1,}")]);
        assert_eq!(s.scores, [("kills".to_owned(), (Some(1), Some(1)))]);
        let s = bedrock("@e", &[("scores", "{}"), ("advancements", "{ }")]);
        assert_eq!(s.limit, usize::MAX);
        assert!(s.scores.is_empty() && s.advancements.is_empty());
        let s = bedrock(
            "@e",
            &[(
                "advancements",
                "{minecraft:story/root={a=true, }, }",
            )],
        );
        assert_eq!(
            s.advancements,
            [(
                "minecraft:story/root".to_owned(),
                AdvCondition::Criteria(vec![("a".to_owned(), true)])
            )]
        );
    }

    #[test]
    fn registered_token_with_uppercase_letters_parses_in_any_case() {
        // `fill_selectors` suggests a registered token under its
        // registered spelling, but the lookup compared the
        // lower-cased typed word against that spelling, so a token
        // registered as `Allies` never matched: even the suggested
        // `@Allies` fell back to the `@a` letter and failed on the
        // leftover word. Any typed case resolves to the registered
        // name, exactly as `@INITIATOR` resolves to `initiator`.
        let mut reg = Registries::default();
        reg.selector_tokens
            .push(horizon_client_core::registries::SelectorToken {
                name: "Allies".into(),
                tooltip: "test.selector.allies".into(),
                players_only: true,
                limit: usize::MAX,
                sort: "nearest",
            });
        for text in ["@Allies", "@allies", "@ALLIES", "@aLlIeS[limit=1]"] {
            let mut reader = Reader::new(text);
            let s = parse(&mut reader, &reg, true).unwrap();
            assert_eq!(s.token.as_deref(), Some("Allies"), "{text}");
            assert_eq!(s.kind, 'e', "{text}");
            assert!(!s.include_entities, "{text}");
            assert!(!reader.can_read(), "{text}");
        }
        // The vanilla letter and `@initiator` still read as before
        // beside the registered token.
        let s = parse(&mut Reader::new("@a"), &reg, true).unwrap();
        assert_eq!((s.kind, s.token), ('a', None));
        let s = parse(&mut Reader::new("@INITIATOR"), &reg, true).unwrap();
        assert_eq!(s.token.as_deref(), Some("initiator"));
    }

    #[test]
    fn plain_key_and_lowercase_fast_paths_keep_spelling_rules() {
        // The allocation fast paths (plain-key check in
        // `from_bedrock`, borrowed lowercase ids/sort) must not
        // change any spelling rule: plain keys fold or stay
        // ignored as before, quoted keys still fold, and a
        // case-variant/malformed-quoted known key still fails
        // closed instead of slipping through the fast path.
        let s = bedrock("@e", &[("name", "Alice"), ("bogus", "1")]);
        assert_eq!(s.limit, usize::MAX);
        assert_eq!(s.names, [("Alice".to_owned(), false)]);
        let s = bedrock("@e", &[("\"name\"", "Alice")]);
        assert_eq!(s.names, [("Alice".to_owned(), false)]);
        for key in ["Name", "Family", "HasPermission", "name'", "'name"] {
            let s = bedrock("@e", &[(key, "Alice"), ("c", "2")]);
            assert_eq!(s.limit, 0, "{key}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{key}");
        }
        // Already-lowercase and upper-case identifier/sort
        // values canonicalise identically in both readings.
        for (value, expected) in [
            ("minecraft:zombie", "minecraft:zombie"),
            ("Zombie", "minecraft:zombie"),
            ("MINECRAFT:ZOMBIE", "minecraft:zombie"),
        ] {
            let s = bedrock("@e", &[("type", value), ("type", value)]);
            assert_eq!(
                s.types,
                [(expected.to_owned(), false), (expected.to_owned(), false)],
                "{value}"
            );
        }
        let s = bedrock(
            "@e",
            &[
                ("predicate", "foo:bar"),
                ("predicate", "FOO:BAR"),
                ("sort", "nearest"),
            ],
        );
        assert_eq!(
            s.predicates,
            [("foo:bar".to_owned(), false), ("foo:bar".to_owned(), false)]
        );
        assert_eq!(s.sort, Sort::Nearest);
        let s = bedrock("@e", &[("sort", "FURTHEST"), ("sort", "furthest")]);
        assert_eq!(s.sort, Sort::Furthest);
        // The reconstructed-token path still folds a full
        // canonical selector, distance rewrite included.
        let s = bedrock(
            "@e",
            &[("type", "zombie"), ("distance", "5"), ("limit", "2")],
        );
        assert_eq!(s.types, [("minecraft:zombie".to_owned(), false)]);
        assert_eq!(s.distance, Some((Some(4.5), Some(5.5))));
        assert_eq!(s.limit, 2);
    }

    #[test]
    fn padded_origin_and_bound_values_fold_trimmed_in_tolerant_reading() {
        // The caller strips one pair of double quotes from a
        // value, so `x=" 100"`/`r=" 5"` arrive padded. The
        // canonical parser skips the whitespace after `=` and
        // folds them, and every other tolerant arm trims, but
        // the origin/delta and min/max-alias arms read the raw
        // value: whenever another arg (a repeated `distance=`)
        // forced the tolerant fold, the padded origin/bound
        // read as junk and dropped -- the selector measured
        // from the executor, or widened to every distance and
        // rotation. A padded negative `r=` likewise widened
        // instead of matching none, and a padded valid `r=`
        // beside an origin was misread as the junk bound that
        // fails closed.
        let s = bedrock("@e", &[("x", " 100"), ("r", " 5")]);
        assert_eq!(s.pos[0], Some(100.0));
        assert_eq!(s.distance, Some((None, Some(5.0))));
        assert_eq!(s.limit, usize::MAX);
        let s = bedrock(
            "@e",
            &[
                ("distance", "..10"),
                ("distance", "3.."),
                ("x", " 100"),
                ("dx", " 2"),
                ("r", " 5"),
                ("rm", " 1"),
                ("rx", " 45"),
                ("rym", " -90"),
            ],
        );
        assert_eq!(s.pos[0], Some(100.0));
        assert_eq!(s.delta[0], Some(2.0));
        assert_eq!(s.distance, Some((Some(3.0), Some(5.0))));
        assert_eq!(s.x_rotation, Some((None, Some(45.0))));
        assert_eq!(s.y_rotation, Some((Some(-90.0), None)));
        // A padded negative bound is match-none, as unpadded.
        let s = bedrock(
            "@e",
            &[("distance", "..10"), ("distance", "3.."), ("r", " -5")],
        );
        assert_eq!(s.distance, Some((Some(1.0), Some(0.0))));
        // Padded junk stays junk: ignored, not a constraint.
        let s = bedrock(
            "@e",
            &[
                ("distance", "..10"),
                ("distance", "3.."),
                ("x", " junk"),
                ("r", " junk"),
            ],
        );
        assert_eq!(s.pos[0], None);
        assert_eq!(s.distance, Some((Some(3.0), Some(10.0))));
    }

    #[test]
    fn advancements_double_trailing_comma_fails_closed_like_scores() {
        // `split_top_level_bedrock` dropped its final empty
        // piece, so a double trailing comma in an
        // `advancements=` map or criteria map
        // (`{x=false,,}`, `{x={a=true,,}}`) looked like the
        // single trailing comma both readings accept: the
        // tolerant fold folded the entry as a valid constraint
        // (passing every non-holder for `x=false`) where the
        // canonical loop rejects the empty entry and
        // `scores={kills=1,,}` already fails closed.
        for value in [
            "{minecraft:story/root=false,,}",
            "{minecraft:story/root=false,, }",
            "{minecraft:story/root={a=true,,}}",
            "{minecraft:story/root={a=true,, }}",
        ] {
            let text = format!("@e[advancements={value}]");
            assert!(
                parse(&mut Reader::new(&text), &Registries::default(), true)
                    .is_err(),
                "{text}"
            );
            let s = bedrock("@e", &[("advancements", value), ("c", "2")]);
            assert_eq!(s.limit, 0, "{text}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{text}");
        }
        // A single trailing comma, the genuinely empty map and
        // empty criteria still fold as before.
        let s = bedrock(
            "@e",
            &[("advancements", "{minecraft:story/root=true,}")],
        );
        assert_eq!(s.limit, usize::MAX);
        assert_eq!(
            s.advancements,
            [(
                "minecraft:story/root".to_owned(),
                AdvCondition::Done(true)
            )]
        );
        let s = bedrock(
            "@e",
            &[("advancements", "{minecraft:story/root={}}")],
        );
        assert_eq!(
            s.advancements,
            [(
                "minecraft:story/root".to_owned(),
                AdvCondition::Criteria(vec![])
            )]
        );
        let s = bedrock("@e", &[("advancements", "{ }")]);
        assert_eq!(s.limit, usize::MAX);
        assert!(s.advancements.is_empty());
    }

    #[test]
    fn malformed_quoted_known_key_with_inner_quote_fails_closed() {
        // Quotes/backslashes inside a known key are the same
        // malformed spelling as `'name"=`/`Name=`: neither the
        // exact-key parser nor the caller's verbatim parked-key
        // lookup reads them, so trimming only the key's ends
        // dropped the written constraint and widened to everyone
        // (a negated name passed the very player it excluded).
        for key in [
            "\"na\"me\"",
            "\"name\"x",
            "na'me",
            "\\\"name\\\"",
            "\"fam\"ily\"",
            "\"has\"permission\"",
        ] {
            let s = bedrock("@e", &[(key, "!Alice"), ("c", "2")]);
            assert_eq!(s.limit, 0, "{key}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{key}");
        }
        // A matched-quoted known key still folds, and a quoted
        // unknown key stays an ignored unknown, not match-none.
        let s = bedrock("@e", &[("\"name\"", "!Alice")]);
        assert_eq!(s.limit, usize::MAX);
        assert_eq!(s.names, [("Alice".to_owned(), true)]);
        let s = bedrock("@e", &[("\"bogus\"", "1"), ("name", "Alice")]);
        assert_eq!(s.limit, usize::MAX);
        assert_eq!(s.names, [("Alice".to_owned(), false)]);
        // An unmatched quote inside any key is malformed syntax,
        // not a named unknown option the tolerant reading ignores.
        let s = bedrock("@e", &[("bog\"us", "1"), ("name", "Alice")]);
        assert_eq!(s.limit, 0);
        assert_eq!(s.distance, Some((Some(1.0), Some(0.0))));
        // The reconstructed-token parse shares one empty
        // `Registries` instead of building a fresh default (dozens
        // of empty collections) per Bedrock selector.
        assert!(std::ptr::eq(empty_registries(), empty_registries()));
        let s = bedrock("@e", &[("type", "zombie"), ("limit", "2")]);
        assert_eq!(s.types, [("minecraft:zombie".to_owned(), false)]);
        assert_eq!(s.limit, 2);
    }

    #[test]
    fn malformed_unquoted_option_key_fails_closed_not_passes_everyone() {
        // An unquoted key that is not one unquoted word is
        // malformed syntax the canonical key read rejects
        // mid-key, not a named unknown option: ignoring it here
        // widened the negated form to everyone, and a trailing
        // punctuation let `haspermission#=` escape the
        // fail-closed rule entirely.
        for text in [
            "@e[na me=!Alice]",
            "@e[name#=!Alice]",
            "@e[name!=Alice]",
            "@e[haspermission#={camera=enabled}]",
        ] {
            assert!(
                parse(&mut Reader::new(text), &Registries::default(), true)
                    .is_err(),
                "{text}"
            );
        }
        for (key, value) in [
            ("na me", "!Alice"),
            ("na\tme", "!Alice"),
            ("name#", "!Alice"),
            ("name!", "Alice"),
            ("family#", "!mob"),
            ("haspermission#", "{camera=enabled}"),
            ("bogus#", "1"),
        ] {
            let s = bedrock("@e", &[(key, value), ("c", "2")]);
            assert_eq!(s.limit, 0, "{key:?}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{key:?}");
            assert!(s.names.is_empty(), "{key:?}");
        }
        // A plain named unknown key and a matched-quoted unknown
        // key (whose inner text the parser reads as the option
        // name) keep the legacy tolerant reading, and a real
        // constraint beside them still folds.
        for key in ["bogus", "\"bogus key\""] {
            let s = bedrock("@e", &[(key, "1"), ("name", "Alice")]);
            assert_eq!(s.limit, usize::MAX, "{key:?}");
            assert_eq!(s.names, [("Alice".to_owned(), false)], "{key:?}");
        }
        let s = bedrock("@e", &[("\"name\"", "!Alice")]);
        assert_eq!(s.names, [("Alice".to_owned(), true)]);
    }

    #[test]
    fn tolerant_map_folds_without_piece_collection_keep_empty_rules() {
        // The tolerant `scores=` fold peeks at the split instead
        // of collecting its pieces, and the criteria fold lets
        // its empty-entry loop reject a comma-only map instead
        // of splitting it a second time first; both must keep
        // the exact empty/trailing-comma rules. Repeated map
        // options force the tolerant fold (the canonical parser
        // rejects the repeat).
        let s = bedrock(
            "@e",
            &[
                ("scores", "{kills=1,deaths=..2, }"),
                ("scores", "{assists=3}"),
            ],
        );
        assert_eq!(
            s.scores,
            [
                ("kills".to_owned(), (Some(1), Some(1))),
                ("deaths".to_owned(), (None, Some(2))),
                ("assists".to_owned(), (Some(3), Some(3))),
            ]
        );
        let s = bedrock(
            "@e",
            &[
                (
                    "advancements",
                    "{minecraft:story/root={a=true,b=false, }}",
                ),
                ("advancements", "{minecraft:story/mine_stone=true}"),
            ],
        );
        assert_eq!(
            s.advancements,
            [
                (
                    "minecraft:story/root".to_owned(),
                    AdvCondition::Criteria(vec![
                        ("a".to_owned(), true),
                        ("b".to_owned(), false),
                    ])
                ),
                (
                    "minecraft:story/mine_stone".to_owned(),
                    AdvCondition::Done(true)
                ),
            ]
        );
        // Spaced/Unicode-whitespace comma-only maps stay
        // malformed in both folds, not the empty map.
        for (key, value) in [
            ("scores", "{ , }"),
            ("advancements", "{minecraft:story/root={ , }}"),
            (
                "advancements",
                "{minecraft:story/root={\u{a0},\u{a0}}}",
            ),
        ] {
            let s = bedrock("@e", &[(key, value), ("c", "2")]);
            assert_eq!(s.limit, 0, "{key}={value}");
            assert_eq!(s.distance, Some((Some(1.0), Some(0.0))), "{key}={value}");
        }
    }

    #[test]
    fn byte_scans_match_char_scans_on_unicode_and_quotes() {
        // The comma scans walk bytes (ASCII delimiters only);
        // multi-byte text, quoted commas and escaped quotes must
        // decide exactly as the former char walk did.
        assert!(!bedrock_value_has_top_level_comma("علی"));
        assert!(!bedrock_value_has_top_level_comma("\"علی,رضا\""));
        assert!(!bedrock_value_has_top_level_comma("{x=علی,y=رضا}"));
        assert!(!bedrock_value_has_top_level_comma("\"a\\\",b\""));
        assert!(bedrock_value_has_top_level_comma("علی,رضا"));
        assert!(bedrock_value_has_top_level_comma("nearest,limit=100"));
        assert_eq!(split_top_level_bedrock("علی"), ["علی"]);
        assert_eq!(split_top_level_bedrock(""), [""]);
        assert_eq!(
            split_top_level_bedrock("x={a=علی,b=رضا},y=1,"),
            ["x={a=علی,b=رضا}", "y=1", ""]
        );
    }
}
