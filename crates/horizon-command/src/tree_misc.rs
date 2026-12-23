//! Smaller command trees: `/item`, `/bossbar`, `/function`, `/stopwatch`,
//! `/return`, `/schedule`, `/random`, `/tick`, `/teammsg` (`/tm`),
//! `/reload` and `/datapack`.
//!
//! Bedrock status (honest, not a PASS claim): the Bedrock production
//! dispatcher in `src/commands.rs` gates `/item`, `/bossbar`,
//! `/function`, `/return`, `/schedule`, `/random`, `/tick`,
//! `/teammsg` (`/tm`), `/reload` (`/rl`) and `/datapack` through
//! [`command_id`] — a line this tree (plus the Bedrock harmonization
//! in `command_id`: plain bossbar names, omitted `entity`/`with`,
//! bare item ids, bare `/tick`/`/datapack`, integer tick counts,
//! multi-player bossbar sets, word-form item modifiers, typed-case
//! sequence/function/modifier/datapack-create ids folded for the
//! parse) does not parse to an executable id is rejected with a
//! usage error before the local semantic handlers run, and the
//! handlers' duplicate
//! shape validation (arity/action/option/bounds checks) was deleted
//! in the same change, so this tree is the single owner of those
//! commands' syntax. Forms the handlers cannot apply are rejected
//! here rather than misread there: `/item fill|override` and the
//! `from` source (dispatch usage is replace/modify), clearing
//! bossbar players (`bossbar set <id> players` with no target),
//! bogus/unknown-option selectors in the early-return gates
//! (multi-player bossbar sets, including selector tokens with
//! whitespace (quoted or not) or a quoted comma the handler
//! would tear apart, and
//! word-form `/item modify`, whose
//! target/slot shapes are likewise owned here),
//! `datapack list available|enabled`, and `/tick step|sprint`
//! `stop`/time-unit counts (only a plain integer count is
//! applied); `/tick rate` is gated to the server's applied
//! 1..=1000 range. Quoted booleans (`visible "true"`, reset
//! flags) parse in the tree's Brigadier bool reader but the
//! handlers compare the raw token, so they are rejected here
//! instead of applying the opposite visibility. Conversely
//! the handlers' Java parsers accept BMP decimal digits and
//! hexadecimal float rates, so the gate reads those forms
//! through the same Java-parser owners instead of Rust's. The local handlers still own semantics (target
//! and item resolution, bossbar state, tick effects, honest
//! unsupported errors for datapack functions), and
//! AvailableCommands still comes from the local Bedrock table. The
//! `/stopwatch` is dispatched in production through
//! [`stopwatch_invocation`] into Horizon's copied `Stopwatches`
//! state (`horizon_client_lib::stopwatches`, the same owner
//! `horizon-gameplay`'s dead Java `misc::stopwatch` body reads);
//! it is Java-only, so it is not advertised to Bedrock clients.
//! `/random` is the one command here whose Bedrock definition is
//! public (bare `value`/`roll`) while the tree's named-sequence
//! and `reset` nodes are game-master level, so dispatch gates it
//! through [`random_command_id`] with the sender's op flag
//! instead of [`command_id`] alone — otherwise any player could
//! reset (and draw from) the server's random sequences.
//! Build/tests on a
//! snapshot, supervisor confirmation and phone verification are
//! still owed before any PASS claim.
//!
//! Visibility audit (grep over `src/` + `crates/`, compile-enforced
//! by the external callers): this module's entire `pub` surface is
//! [`command_id`], [`random_command_id`] and
//! [`stopwatch_invocation`], and each has a real production caller
//! in `src/commands.rs` (outside this crate), so none can be
//! demoted to `pub(crate)`/private without breaking that dispatch.
//! There are no other `pub` items (no types, consts or re-exports);
//! `register` is already `pub(crate)` with its sole caller in
//! `vanilla.rs`, and every helper below is private. No
//! vendored-only/no-production-caller `pub` surface remains here to
//! demote; the tree registration itself is only reached through the
//! three gates above, not dispatched directly in production.
use super::{
    Dispatcher,
    args::ArgType,
    vanilla::{ENTITIES, GAMEMASTERS, PLAYERS},
};

fn int() -> ArgType {
    ArgType::Integer {
        min: i32::MIN,
        max: i32::MAX,
    }
}
fn int_min(min: i32) -> ArgType {
    ArgType::Integer { min, max: i32::MAX }
}
const ADMINS: u8 = 3;

/// Literal words of this tree (plus its Bedrock harmonizations);
/// Bedrock dispatch is case-insensitive, so these tokens are
/// lowercased before the tree parse. Argument tokens (ids, names,
/// messages) are never rewritten except where noted in
/// [`command_id`]. Kept sorted so the fold in [`folded_literal`]
/// binary-searches instead of linearly scanning all 68 words for
/// every uppercase token on a dispatch. Bossbar colour/style
/// words are literals too: Bedrock dispatch is case-insensitive
/// and the handler lowercases these, so `color PINK` must not be
/// rejected here while `BOSSBAR LIST` passes. Booleans are
/// deliberately absent: only `bossbar set ... visible` lowercases
/// its value in the handler (folded at that position below),
/// while `/random reset` flags are exact-case `true`/`false`
/// there, so folding them here would pass lines the handler
/// rejects.
const LITERALS: &[&str] = &[
    "add", "after", "append", "available", "before", "block",
    "blue", "bossbar", "clear", "color", "create", "datapack",
    "disable", "enable", "enabled", "entity", "fail", "fill",
    "first", "freeze", "from", "function", "get", "green", "item",
    "last", "list", "max", "modify", "name", "notched_10",
    "notched_12", "notched_20", "notched_6", "override", "pink",
    "players", "progress", "purple", "query", "random", "rate",
    "red", "reload", "remove", "replace", "reset", "restart",
    "return", "roll", "run", "schedule", "set", "sprint", "step",
    "stop", "stopwatch", "storage", "style", "teammsg", "tick",
    "tm", "unfreeze", "value", "visible", "white", "with",
    "yellow",
];

/// `+5` in the spelling the tree's integer reader parses; the
/// handlers' Java integer parsers accept a leading `+`, so the
/// gate must not reject it (it already accepted `+100` item
/// counts through the clamp below while rejecting `+3`).
/// Non-integer tokens are returned unchanged.
/// The handlers' Java long parser (BMP decimal digits and a
/// leading `+` included), shared owner in horizon-core; the
/// gate must accept exactly the integer spellings the handler
/// applies, not only Rust's ASCII ones. Bossbar `value`/`max`
/// are the exception and stay ASCII via
/// [`strip_plus_int_in_place`]:
/// the server arm re-parses those with Rust, so a BMP-digit
/// value would claim success while keeping the old value.
fn java_long(token: &str) -> Option<i64> {
    horizon_core::text::parse_java_long(token)
}

/// Drop a leading `+` from a `+<digits>` token in place: the
/// old spelling allocated a fresh `String` for the bossbar
/// `value`/`max` token on every dispatch, even one with no
/// `+` to strip. Removing the one ASCII byte reuses the
/// token's buffer; any other spelling is left untouched for
/// the tree to reject.
fn strip_plus_int_in_place(token: &mut String) {
    if token.strip_prefix('+').is_some_and(|rest| {
        !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_digit())
    }) {
        token.remove(0);
    }
}

/// Lowercase a token for the tree parse without allocating when
/// it is ASCII (the common case: ids, slots, the command name):
/// `to_lowercase` allocated a fresh `String` for every such
/// token on every dispatch, even one already lowercase. ASCII
/// folding in place is exactly `to_lowercase` there; a
/// non-ASCII token keeps the Unicode fold, whose result can
/// still land on an ASCII id (a Kelvin-sign `K` folds to `k`).
fn lowercase_in_place(token: &mut String) {
    if token.is_ascii() {
        token.make_ascii_lowercase();
    } else {
        *token = token.to_lowercase();
    }
}

/// Identifier shape of a typed id, folded for the parse like
/// the other ids here: exactly
/// `parse_identifier(&token.to_lowercase()).is_some()`, but
/// the common already-lowercase ASCII spelling allocates
/// nothing — the old spelling built the lowercased copy and
/// then the canonical `namespace:path` string only to drop
/// both, on every bossbar-players, big-count `/random` and
/// bare-modifier dispatch. The borrowed owner parse plus
/// the nonempty-path refusal is `parse_identifier`'s whole
/// verdict; a spelling that still needs folding (typed case,
/// a Kelvin-sign `K`) keeps the old allocating path.
fn identifier_shape_ok(token: &str) -> bool {
    if token.is_ascii()
        && !token.bytes().any(|b| b.is_ascii_uppercase())
    {
        horizon_core::identifier::Identifier::borrowed_parse_parts(
            token,
        )
        .is_some_and(|(_, path)| !path.is_empty())
    } else {
        horizon_client_core::identifier::parse_identifier(
            &token.to_lowercase(),
        )
        .is_some()
    }
}

/// Selector option keys production enforces (Java options plus
/// the Bedrock aliases and the parked `family`/`hasitem` pair,
/// mirroring `selector::BEDROCK_PARSED_KEYS` plus those two).
/// Kept sorted so each pair check binary-searches instead of
/// linearly scanning the whole table per selector pair.
const SELECTOR_KEYS: &[&str] = &[
    "advancements", "c", "distance", "dx", "dy", "dz", "family",
    "gamemode", "hasitem", "l", "level", "limit", "lm", "m",
    "name", "nbt", "predicate", "r", "rm", "rx", "rxm", "ry",
    "rym", "scores", "sort", "tag", "team", "type", "x",
    "x_rotation", "y", "y_rotation", "z",
];

/// Shape-check one Bedrock selector token (`@a`, `@E[team=red]`,
/// `@initiator`, `@e[scores={k=1},name="a,b"]`). The early-return
/// gates below bypass the tree's selector parser, and production
/// selector resolution is tolerant: an unknown `@bogus` or an
/// unknown option key matches/ignores silently, so a line mixing
/// one with a valid target (`bossbar set bar players @bogus
/// Alice`) claimed success while dropping the bogus token. Value
/// semantics stay with the production selector filter; only the
/// kind, bracket balance and option keys are owned here.
fn valid_selector_token(token: &str, players_only: bool) -> bool {
    let Some(rest) = token.strip_prefix('@') else {
        return false;
    };
    let kind_len = rest
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(rest.len());
    let (kind, args) = rest.split_at(kind_len);
    // `players_only` (bossbar viewers): `@e`/`@n` would put mob
    // names in the viewer list, which no client can render.
    // `kind` is ASCII alphabetic by construction, so compare
    // case-insensitively instead of allocating its lowercase.
    let kind_ok = if players_only {
        ["a", "p", "r", "s", "initiator"]
            .iter()
            .any(|k| kind.eq_ignore_ascii_case(k))
    } else {
        ["a", "e", "p", "r", "s", "n", "initiator"]
            .iter()
            .any(|k| kind.eq_ignore_ascii_case(k))
    };
    if !kind_ok {
        return false;
    }
    if args.is_empty() {
        return true;
    }
    let Some(inner) = args
        .strip_prefix('[')
        .and_then(|a| a.strip_suffix(']'))
    else {
        return false;
    };
    if inner.is_empty() {
        return false;
    }
    // Split on top-level commas only: nested `{}`/`[]` (scores,
    // nbt, hasitem) and quoted names may contain commas/`=`.
    // Escapes inside quotes are honoured exactly as production
    // `parse_selector` honours them: `\"` does not close the
    // string, so `@a[name="a\"b",team=red]` keeps `team` a
    // separate pair (this scan used to end still-quoted and
    // reject it), while `@a[name="a\",team=red]` never closes
    // its string there — `team` is part of the name, not a
    // filter — and must not pass here as two valid pairs.
    // Each pair is validated as its top-level comma is found
    // instead of collecting every pair into a `Vec` first:
    // this runs per selector token on bossbar/item dispatch,
    // so the collect was a heap allocation per check for
    // slices that are already in hand.
    let (mut depth, mut quoted, mut start) = (0i32, false, 0usize);
    let mut escaped = false;
    for (i, c) in inner.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' && quoted {
            escaped = true;
            continue;
        }
        match c {
            '"' => quoted = !quoted,
            '{' | '[' if !quoted => depth += 1,
            '}' | ']' if !quoted => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            ',' if !quoted && depth == 0 => {
                if !selector_pair_ok(&inner[start..i]) {
                    return false;
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    if quoted || depth != 0 {
        return false;
    }
    selector_pair_ok(&inner[start..])
}

/// One `key=value` selector pair from [`valid_selector_token`]:
/// a known option key with a non-empty value.
fn selector_pair_ok(pair: &str) -> bool {
    // The key/value `=` is the first one at depth 0, with
    // the same in-quote escape rule as the split above.
    let (mut depth, mut quoted) = (0i32, false);
    let mut escaped = false;
    let mut split = None;
    for (i, c) in pair.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' && quoted {
            escaped = true;
            continue;
        }
        match c {
            '"' => quoted = !quoted,
            '{' | '[' if !quoted => depth += 1,
            '}' | ']' if !quoted => depth -= 1,
            '=' if !quoted && depth == 0 => {
                split = Some(i);
                break;
            }
            _ => {}
        }
    }
    match split {
        Some(i) => {
            // Production reads the key trimmed and with
            // matched quotes stripped (`bedrock_key` in
            // selector.rs: `@a[ team = red ]`,
            // `@a["team"=red]` fold), and trims the value,
            // so mirror that instead of rejecting spellings
            // the handler applies. Whitespace inside the
            // quotes stays part of the key (unknown there),
            // and a case-variant key stays rejected (the
            // production fold fails it closed).
            let key = pair[..i].trim();
            let key = match key.as_bytes() {
                [b'"', .., b'"'] | [b'\'', .., b'\'']
                    if key.len() >= 2 =>
                {
                    &key[1..key.len() - 1]
                }
                _ => key,
            };
            SELECTOR_KEYS.binary_search(&key).is_ok()
                && !pair[i + 1..].trim().is_empty()
        }
        None => false,
    }
}

/// A selector token the bossbar handler would tear apart: any
/// whitespace in it, quoted or not (`@a[name="John Doe"]`,
/// `@a[name=John Doe]`, `@a[ team=red ]`), or a quoted comma
/// (`@a[name="a,b"]`). The handler re-splits its joined argument
/// tail on whitespace and comma-joins the resolved viewer names
/// for an effect the server splits on commas, so such a selector
/// becomes a bogus partial selector plus a fake viewer name
/// while the set claims success. Reject it here until the
/// handler carries the token list through; other commands take
/// the selector as one argument and production selector
/// resolution is quote-aware, so a quoted comma/space in a
/// single target (`/item` included) resolves whole there and
/// is not rejected here.
fn selector_value_tears(token: &str) -> bool {
    // One scan, not two: any whitespace tears (quoted or
    // not, escaped or not — checked first so an escaped
    // space still counts, as the old pre-scan counted it),
    // and so does an unescaped comma inside quotes.
    let mut quoted = false;
    let mut escaped = false;
    for c in token.chars() {
        if c.is_whitespace() {
            return true;
        } else if escaped {
            escaped = false;
        } else if c == '\\' && quoted {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
        } else if quoted && c == ',' {
            return true;
        }
    }
    false
}

/// ASCII-case-folded ordering, matching `eq_ignore_ascii_case`
/// equivalence: two strings compare equal here exactly when
/// they are ASCII-case-insensitively equal, so a table sorted
/// by this ordering can be binary-searched with it.
fn cmp_ascii_folded(a: &str, b: &str) -> std::cmp::Ordering {
    a.bytes()
        .map(|byte| byte.to_ascii_lowercase())
        .cmp(b.bytes().map(|byte| byte.to_ascii_lowercase()))
}

/// The literal `token` folds to, if it needs rewriting before
/// the tree parse. ASCII fast path: every literal is lowercase
/// ASCII, so an ASCII token with no uppercase letter is already
/// its own lowercase (either a literal spelled as-is or unable
/// to fold into one), and one with uppercase binary-searches
/// the sorted table by folded ordering instead of scanning it
/// linearly with `eq_ignore_ascii_case`. A non-ASCII token
/// keeps the exact Unicode fold, whose lowercase can still land
/// on a literal (e.g. a Kelvin-sign `K` in `tick`); the table
/// entry it lands on is that lowercase, spelled identically.
fn folded_literal(token: &str) -> Option<&'static str> {
    if token.is_ascii() {
        if !token.bytes().any(|b| b.is_ascii_uppercase()) {
            return None;
        }
        LITERALS
            .binary_search_by(|literal| {
                cmp_ascii_folded(literal, token)
            })
            .ok()
            .map(|i| LITERALS[i])
    } else {
        let lower = token.to_lowercase();
        LITERALS
            .binary_search(&lower.as_str())
            .ok()
            .map(|i| LITERALS[i])
    }
}

/// Rewrite `token` to the literal it folds to, if any. An ASCII
/// token that folds to a literal lowercases to exactly that
/// literal, so fold it in its own buffer instead of allocating
/// a fresh copy of the table entry for every uppercase literal
/// on a dispatch (`BOSSBAR LIST` allocated twice); only a
/// non-ASCII token, whose Unicode fold can change its length,
/// takes the allocating assignment.
fn fold_literal_in_place(token: &mut String) {
    if let Some(literal) = folded_literal(token) {
        if token.is_ascii() {
            token.make_ascii_lowercase();
            debug_assert_eq!(token.as_str(), literal);
        } else {
            *token = literal.to_owned();
        }
    }
}

/// Slot names for the word-form `/item modify` shape check,
/// built once: `args::slot_ranges` returns an owned clone of
/// the whole table (about 165 `String`s), so calling it on
/// every dispatch of that form was pure allocation overhead,
/// like rebuilding the gate tree per call was. The names are
/// immutable, so sharing one copy across dispatch threads is
/// safe. Sorted once by [`cmp_ascii_folded`] so the shape
/// check binary-searches instead of scanning all ~165 names
/// (case-insensitively) on every word-form dispatch.
fn slot_names() -> &'static [String] {
    static NAMES: std::sync::OnceLock<Vec<String>> =
        std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names: Vec<String> = super::args::slot_ranges()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        names.sort_by(|a, b| cmp_ascii_folded(a, b));
        names
    })
}

/// A plain player-name target token (Unicode names included).
/// ASCII names (the common case) check byte-wise instead of
/// decoding chars and consulting the Unicode alphanumeric
/// table per character; the verdict is identical there.
fn valid_name_token(token: &str) -> bool {
    if token.is_ascii() {
        !token.is_empty()
            && token.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || matches!(b, b'_' | b'-' | b'.')
            })
    } else {
        token
            .chars()
            .all(|c| c.is_alphanumeric() || "_-.".contains(c))
    }
}

/// Parse a production command line (with or without a leading `/`,
/// and with an optional namespace on the command name) against this
/// tree alone and return its executable command id (`bossbar.add`,
/// `random.roll`, `tick.query`, `stopwatch.create`, ...), or `None` when the line is not
/// a syntactically valid invocation of one of this tree's commands.
/// This is the production gate `src/commands.rs` dispatches through;
/// permission is already enforced by the Bedrock dispatcher, so the
/// parse runs at owner level. The exception is `/random`, whose
/// public Bedrock definition cannot express the tree's
/// game-master nodes: dispatch uses [`random_command_id`] there.
///
/// Bedrock harmonization (the local handlers' accepted forms, now
/// owned here instead of duplicated there): `/rl` for `/reload`;
/// bare `/tick` = `tick query` and bare `/datapack` = `datapack
/// list`; `tick step|sprint [<ticks>]` with a plain positive
/// integer only (the tree's `Time { min: 1 }`; a 0 count claimed
/// "Stepping 0 tick(s)" while applying nothing); `return run
/// <any command>` (the handler refuses it outside a datapack
/// function regardless of the inner command); plain multi-word
/// bossbar names in `bossbar add`/`bossbar set ... name` (the tree
/// wants a text component); `bossbar get <id>` with no option and
/// the Bedrock `name` option; `bossbar set <id> players <name>...`
/// with several plain names/selectors; `/item` with the `entity`
/// and `with` words omitted, a bare item id (`stone`), a count
/// above the tree's 99 cap, and the word-form modifier
/// (`count <n>` / `custom_name <word>`); `/random value|roll <n>`
/// with a bare count meaning `0..n-1`; random-sequence, schedule/
/// function, item-modifier and datapack-create ids typed in any
/// case (the handlers key/look up the typed case consistently, so
/// only the parse copy is folded, exactly like the bossbar id);
/// `+`-signed integers
/// the handlers' Java parsers accept; `/tick rate` in the
/// server's applied 1..=1000 range, including exponent forms.
/// Conversely, tree forms no handler applies are rejected here
/// (see the module docs), and `/random reset` boolean flags stay
/// exact-case because the handler compares them exactly, unlike
/// `bossbar set ... visible`.
/// Tokenize a gate line the way the production dispatcher does
/// (`tokenize_command` in `src/commands.rs`): whitespace splits
/// only outside double quotes and `[]`/`{}` depth, so a selector
/// with a quoted name (`@a[name="John Doe"]`), an inline SNBT
/// modifier or a text component stays one token here exactly as
/// it does in the handler's argument list. A plain
/// `split_whitespace` tore those tokens apart and rejected
/// lines production accepts.
/// Borrowed token spans of a gate line, split exactly as
/// [`tokenize`] splits. Every non-separator character is kept
/// verbatim, so each token is one contiguous slice of the line:
/// yielding the slice avoids rebuilding it character by
/// character into a grow-as-you-go `String`, and callers that
/// only count tokens (`random_command_id`) or read two of them
/// (`stopwatch_invocation`) allocate nothing at all.
struct TokenSpans<'a> {
    line: &'a str,
    chars: std::str::CharIndices<'a>,
    depth: i32,
    in_string: bool,
    escaped: bool,
    start: Option<usize>,
}

fn token_spans(line: &str) -> TokenSpans<'_> {
    TokenSpans {
        line,
        chars: line.char_indices(),
        depth: 0,
        in_string: false,
        escaped: false,
        start: None,
    }
}

impl<'a> Iterator for TokenSpans<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        loop {
            let Some((i, ch)) = self.chars.next() else {
                return self.start.take().map(|s| &self.line[s..]);
            };
            if self.escaped {
                self.escaped = false;
            } else if ch == '\\' && self.in_string {
                self.escaped = true;
            } else if ch == '"' {
                self.in_string = !self.in_string;
            } else if !self.in_string && (ch == '[' || ch == '{') {
                self.depth += 1;
            } else if !self.in_string && (ch == ']' || ch == '}') {
                self.depth = (self.depth - 1).max(0);
            } else if ch.is_whitespace()
                && self.depth == 0
                && !self.in_string
            {
                if let Some(start) = self.start.take() {
                    return Some(&self.line[start..i]);
                }
                continue;
            }
            if self.start.is_none() {
                self.start = Some(i);
            }
        }
    }
}

fn tokenize(line: &str) -> Vec<String> {
    token_spans(line).map(str::to_owned).collect()
}

/// The gate tree, built once: [`command_id`] runs on every
/// production dispatch of these commands, so rebuilding the
/// whole tree (item/bossbar/function/stopwatch nodes included)
/// per call was pure allocation overhead, unlike the cached
/// vanilla/world/extra/scoreboard gate trees. The tree is
/// immutable after registration and `parse` only reads it, so
/// sharing one instance across dispatch threads is safe.
fn gate_tree() -> &'static Dispatcher {
    static TREE: std::sync::OnceLock<Dispatcher> =
        std::sync::OnceLock::new();
    TREE.get_or_init(|| {
        let mut d = Dispatcher::new();
        register(&mut d, 0);
        d
    })
}

pub fn command_id(line: &str) -> Option<&'static str> {
    let line = line.trim().trim_start_matches('/').trim_start();
    let mut tokens: Vec<String> = tokenize(line);
    if tokens.is_empty() {
        return None;
    }
    // Strip a namespace prefix on the command name only
    // (`minecraft:bossbar ...`); a `:` later in the line (ids,
    // NBT) is untouched. Only the namespaces production accepts
    // (and a single `:`) strip: `a:b:bossbar` / `:bossbar` /
    // `foo:bossbar` are unknown commands there, so they are not
    // executable here either.
    if let Some(colon) = tokens[0].find(':') {
        let (namespace, bare) = tokens[0].split_at(colon);
        let bare = &bare[1..];
        // ASCII namespaces (the common case) compare
        // case-insensitively with no allocation, and the
        // prefix is removed from the token's own buffer
        // instead of copying the bare name into a fresh
        // `String`; the old code allocated both a lowercased
        // namespace and the bare name on every namespaced
        // line. A non-ASCII namespace keeps the Unicode fold
        // (a Kelvin-sign `K` in `bukkit` folds to `k`, as
        // production's lowercasing does). An empty bare name
        // (`minecraft:` / `minecraft: bossbar list`) is
        // rejected here like the sibling gates, instead of
        // falling through to a full tree parse of a nameless
        // line.
        let known = if namespace.is_ascii() {
            ["bukkit", "minecraft", "paper", "spigot"]
                .iter()
                .any(|known| namespace.eq_ignore_ascii_case(known))
        } else {
            matches!(
                namespace.to_lowercase().as_str(),
                "bukkit" | "minecraft" | "paper" | "spigot"
            )
        };
        if !known || bare.is_empty() || bare.contains(':') {
            return None;
        }
        tokens[0].replace_range(..=colon, "");
    }
    lowercase_in_place(&mut tokens[0]);
    if tokens[0] == "rl" {
        tokens[0] = "reload".into();
    }
    for token in tokens.iter_mut() {
        fold_literal_in_place(token);
    }
    // Borrowed, not lowercased: the fold above already rewrote
    // every token whose lowercase is a literal to that literal,
    // and every word compared through here is a literal, so a
    // token equal to one is already spelled as it and any other
    // token cannot lowercase into one. The old closure allocated
    // a fresh lowercase `String` on every execution (the match
    // guards below re-evaluate it several times per dispatch).
    fn word<'a>(tokens: &'a [String], i: usize) -> Option<&'a str> {
        tokens.get(i).map(|s| s.as_str())
    }
    match tokens[0].as_str() {
        // Bedrock forms the Java tree cannot spell; validated here.
        "tick" if tokens.len() == 1 => return Some("tick.query"),
        "tick"
            if matches!(word(&tokens, 1), Some("step" | "sprint"))
                && (tokens.len() == 2
                    || (tokens.len() == 3
                        && java_long(&tokens[2])
                            .is_some_and(|v| v >= 1))) =>
        {
            return Some(if tokens[1] == "step" {
                "tick.step"
            } else {
                "tick.sprint"
            });
        }
        // `stop`, time-unit (`1s`) and fractional counts parse in
        // the tree but the handler applies only a plain integer
        // count and rejects the rest with a misleading message;
        // reject them here instead of letting them fall through.
        "tick"
            if matches!(word(&tokens, 1), Some("step" | "sprint")) =>
        {
            return None;
        }
        // The handler applies rates in 1..=1000 (the tree allows
        // up to 10000) and parses them as an f64, so
        // `1e2`/`+20` are valid there while the tree's float
        // reader rejects them; gate the applied range here so
        // this stays the single owner of the bound.
        "tick" if word(&tokens, 1) == Some("rate") => {
            // The handler reads the rate through the Java
            // double parser (`bedrock_double`): `d`/`f` suffix,
            // exponent and hexadecimal float (`0x1.8p1`) forms
            // all apply there, so gate through the same owner
            // instead of Rust's reader, which rejected the hex
            // form the handler would have applied.
            return (tokens.len() == 3
                && tokens.get(2).is_some_and(|t| {
                    super::args::java_parse_double(t).is_some_and(|v| {
                        v.is_finite() && (1.0..=1000.0).contains(&v)
                    })
                }))
            .then_some("tick.rate");
        }
        "datapack" if tokens.len() == 1 => return Some("datapack.list"),
        // `datapack list available|enabled` parses in the tree
        // but the handler only lists the built-in pack and
        // answers any filtered list with its enable/disable
        // refusal; reject the filter here.
        "datapack"
            if word(&tokens, 1) == Some("list")
                && tokens.len() > 2 =>
        {
            return None;
        }
        // Bare-count `/random`: the handler reads it as `0..n-1`
        // over i64, so `n <= 0` is a syntax error here (the tree's
        // IntRange would accept it as the single-value range
        // `n..n`, which the handler then rejects), and `n` above
        // the tree's i32 range bound still parses (the optional
        // sequence keeps the tree's identifier shape).
        "random"
            if matches!(word(&tokens, 1), Some("value" | "roll"))
                && (tokens.len() == 3 || tokens.len() == 4) =>
        {
            // One parse, not the guard's plus a re-parse to
            // unwrap: a non-integer count (a `1..6` range)
            // falls through to the normalization below exactly
            // as a non-matching guard did.
            if let Some(n) = java_long(&tokens[2]) {
                if n <= 0 {
                    return None;
                }
                if n > i64::from(i32::MAX) + 1 {
                    let seq_ok = tokens
                        .get(3)
                        .is_none_or(|s| identifier_shape_ok(s));
                    return seq_ok.then_some(if tokens[1] == "value" {
                        "random.value"
                    } else {
                        "random.roll"
                    });
                }
            }
        }
        "return" if word(&tokens, 1) == Some("run") => {
            return (tokens.len() > 2).then_some("return.run");
        }
        "bossbar"
            if word(&tokens, 1) == Some("set")
                && word(&tokens, 3) == Some("players")
                && tokens.len() > 4 =>
        {
            // Several plain names/selectors; each token must be a
            // well-shaped selector or a plain player-name word,
            // and the bar id an identifier (folded like the tree
            // path below). A bogus selector mixed with a valid
            // name was silently dropped by the handler while the
            // set claimed success.
            let id_ok = identifier_shape_ok(&tokens[2]);
            let ok = id_ok
                && tokens[4..].iter().all(|t| {
                    if t.starts_with('@') {
                        valid_selector_token(t, true)
                            && !selector_value_tears(t)
                    } else {
                        valid_name_token(t)
                    }
                });
            return ok.then_some("bossbar.set.players");
        }
        // The tree's bare `players` form clears the viewer set,
        // but the handler cannot apply an empty set (it errors
        // "No player was found"); reject it here.
        "bossbar"
            if word(&tokens, 1) == Some("set")
                && word(&tokens, 3) == Some("players")
                && tokens.len() == 4 =>
        {
            return None;
        }
        "item" if word(&tokens, 1) == Some("modify") => {
            // Word-form modifier tail: (`count <int>` |
            // `custom_name <word>`)+ after target and slot. Inline
            // SNBT and modifier ids fall through to the tree.
            let mut i = 2;
            let target_tokens =
                match word(&tokens, i) {
                    Some("entity") => {
                        i += 1;
                        1
                    }
                    // A block target is three coordinate tokens.
                    Some("block") => {
                        i += 1;
                        3
                    }
                    _ => 1,
                };
            // target, slot, then the modifier tail.
            if tokens.len() > i + target_tokens + 1 {
                let tail = &tokens[i + target_tokens + 1..];
                // A lone bare modifier id (`apply_bonus`, i.e.
                // `minecraft:apply_bonus`) is a modifier id like
                // the namespaced form and falls through to the
                // tree; only a multi-token tail (or a lone
                // word-form key with its value missing) is the
                // word form owned here. Checking only for `:`
                // rejected every bare id as a bogus word-form
                // key while `minecraft:apply_bonus` passed.
                let bare_modifier_id = tail.len() == 1
                    && !matches!(
                        tail[0].as_str(),
                        "count" | "custom_name" | "CustomName"
                    )
                    && identifier_shape_ok(&tail[0]);
                if !bare_modifier_id
                    && !tail[0].starts_with(['{', '['])
                    && !tail[0].contains(':')
                {
                    // This early return bypasses the tree, so the
                    // target and slot shapes are owned here too:
                    // a bogus selector/name, non-coordinate block
                    // target or unknown slot must not pass as a
                    // valid invocation (the handler then errors
                    // misleadingly or, for a mixed selector,
                    // applies to whoever else matched).
                    let target_ok = if target_tokens == 3 {
                        tokens[i..i + 3].iter().all(|t| {
                            let v = t
                                .strip_prefix(['~', '^'])
                                .unwrap_or(t);
                            v.is_empty()
                                || v.parse::<f64>()
                                    .is_ok_and(|n| n.is_finite())
                        })
                    } else if tokens[i].starts_with('@') {
                        valid_selector_token(&tokens[i], false)
                    } else {
                        valid_name_token(&tokens[i])
                    };
                    // ASCII slots compare case-insensitively
                    // against the cached names instead of
                    // allocating a lowercase copy per dispatch;
                    // a non-ASCII slot keeps the Unicode fold.
                    let slot_token = &tokens[i + target_tokens];
                    let slot_ok = if slot_token.is_ascii() {
                        slot_names()
                            .binary_search_by(|name| {
                                cmp_ascii_folded(name, slot_token)
                            })
                            .is_ok()
                    } else {
                        let slot = slot_token.to_lowercase();
                        slot_names()
                            .iter()
                            .any(|name| name.as_str() == slot.as_str())
                    };
                    let mut j = 0;
                    let mut ok = target_ok && slot_ok;
                    let mut seen_count = false;
                    let mut seen_name = false;
                    while j < tail.len() {
                        // Keys are exact, not case-folded: the
                        // handler recognizes only `count` and
                        // `custom_name`/`CustomName`, so a folded
                        // variant (`COUNT`, `customname`) would
                        // be silently dropped while the rest
                        // claimed success. Each key may appear
                        // once (the handler applies the first
                        // count and ignores later ones), and
                        // `count` must precede `custom_name`
                        // (the handler takes the first integer
                        // token as the count, so a numeric name
                        // first would be applied as the count).
                        match tail[j].as_str() {
                            // The handler applies this count
                            // verbatim (parse_java_integer), so
                            // a negative or >i32 count must be
                            // rejected here, not applied or
                            // silently dropped downstream.
                            "count"
                                if !seen_count
                                    && !seen_name
                                    && tail.get(j + 1).is_some_and(|v| {
                                        java_long(v).is_some_and(|n| {
                                            (0..=i64::from(i32::MAX))
                                                .contains(&n)
                                        })
                                    }) =>
                            {
                                seen_count = true;
                                j += 2;
                            }
                            "custom_name" | "CustomName"
                                if !seen_name
                                    && tail.get(j + 1).is_some() =>
                            {
                                seen_name = true;
                                j += 2;
                            }
                            _ => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    return (ok && j == tail.len()).then_some("item.modify");
                }
            }
        }
        _ => {}
    }
    // Normalizations into the tree's Java spelling.
    match tokens[0].as_str() {
        "bossbar" => {
            // The id is a Java identifier in the tree (lowercase
            // only); the handler stores/looks up the typed case
            // consistently, so fold case here like the literals.
            if matches!(
                word(&tokens, 1),
                Some("add" | "remove" | "get" | "set")
            ) && tokens.len() > 2
            {
                lowercase_in_place(&mut tokens[2]);
            }
            if word(&tokens, 1) == Some("add") && tokens.len() > 3
            {
                plain_name_to_component(&mut tokens, 3);
            } else if word(&tokens, 1) == Some("get") {
                if tokens.len() == 3 {
                    tokens.push("value".into());
                } else if tokens.len() == 4
                    && word(&tokens, 3) == Some("name")
                {
                    // Bedrock-only get option; same execution id.
                    tokens[3] = "value".into();
                }
            } else if word(&tokens, 1) == Some("set")
                && word(&tokens, 3) == Some("name")
                && tokens.len() > 4
            {
                plain_name_to_component(&mut tokens, 4);
            } else if word(&tokens, 1) == Some("set")
                && tokens.len() > 4
            {
                // `visible TRUE` folds (the handler lowercases
                // it); `value +5` / `max +10` lose the `+` the
                // handler's Java integer parser accepts.
                match word(&tokens, 3) {
                    Some("visible") => {
                        // Bare word only: the tree's bool reader
                        // also accepts a quoted `"true"`, but the
                        // handler compares the raw token and
                        // would apply `false` while claiming the
                        // update succeeded.
                        lowercase_in_place(&mut tokens[4]);
                        if !matches!(
                            tokens[4].as_str(),
                            "true" | "false"
                        ) {
                            return None;
                        }
                    }
                    Some("value" | "max") => {
                        strip_plus_int_in_place(&mut tokens[4]);
                    }
                    _ => {}
                }
            }
        }
        "item" => {
            // `item <mode> [entity|block] <target> <slot> ...`:
            // insert the omitted provider word.
            if tokens.len() > 2
                && !matches!(
                    word(&tokens, 2),
                    Some("entity" | "block")
                )
            {
                tokens.insert(2, "entity".into());
            }
            // Slot names are lowercase in the tree; the handler
            // lowercases them too (`HOTBAR.0` is a valid slot).
            if word(&tokens, 1) == Some("modify") {
                let slot = if tokens.get(2).is_some_and(|t| t == "block") {
                    6
                } else {
                    4
                };
                if let Some(slot) = tokens.get_mut(slot) {
                    lowercase_in_place(slot);
                }
                // A modifier id typed in any case folds for the
                // parse (inline SNBT keeps its case).
                let modifier = slot + 1;
                if let Some(m) = tokens.get_mut(modifier)
                    && !m.starts_with(['{', '['])
                {
                    lowercase_in_place(m);
                }
            }
            if matches!(
                word(&tokens, 1),
                Some("replace" | "fill" | "override")
            ) && tokens.len() > 5
            {
                let slot_token = if tokens[2] == "block" { 6 } else { 4 };
                if let Some(slot) = tokens.get_mut(slot_token) {
                    lowercase_in_place(slot);
                }
                // tokens: item mode provider target slot tail...
                // (a block target is three coordinate tokens).
                let slot = if tokens[2] == "block" { 7 } else { 5 };
                if tokens.len() > slot
                    && !matches!(
                        word(&tokens, slot),
                        Some("with" | "from")
                    )
                {
                    tokens.insert(slot, "with".into());
                }
                if word(&tokens, slot) == Some("with")
                    && tokens.len() > slot + 1
                {
                    let item = &mut tokens[slot + 1];
                    // Fold the id part's case (`minecraft:STONE`
                    // is seeded lowercase in the registry below
                    // and the handler resolves case-insensitively);
                    // component/SNBT tail keeps its case.
                    let split = item
                        .find(['[', '{'])
                        .unwrap_or(item.len());
                    if item[..split].is_ascii() {
                        // Fold and prefix in the token's own
                        // buffer: the old spelling allocated a
                        // lowercased head, a prefixed copy and
                        // a rejoined token on every replace.
                        item[..split].make_ascii_lowercase();
                        if !item[..split].contains(':')
                            && !item.starts_with('#')
                        {
                            item.insert_str(0, "minecraft:");
                        }
                    } else {
                        // A non-ASCII head keeps the Unicode
                        // fold (a Kelvin-sign `K` folds to
                        // `k`), which can change its length.
                        let (head, tail) = item.split_at(split);
                        let head = head.to_lowercase();
                        let head = if !head.contains(':')
                            && !head.starts_with('#')
                        {
                            format!("minecraft:{head}")
                        } else {
                            head
                        };
                        *item = format!("{head}{tail}");
                    }
                    // The tree caps count at 99; Bedrock counts
                    // above that keep their handler semantics.
                    // Above i32 the handler's parse rejects the
                    // count, so leave the token unclamped and let
                    // the tree reject it here instead.
                    if let Some(count) = tokens.get_mut(slot + 2)
                        && let Some(v) = java_long(count)
                    {
                        // Canonical spelling for the tree (the
                        // handler's Java parser accepts `+3` and
                        // BMP digits); above i32 the tree's int
                        // reader rejects the canonical form just
                        // as the handler's parser rejects it.
                        *count = if v > 99 && v <= i64::from(i32::MAX) {
                            "99".into()
                        } else {
                            v.to_string()
                        };
                    }
                }
            }
        }
        "random" => {
            if matches!(
                word(&tokens, 1),
                Some("value" | "roll")
            ) {
                if let Some(n) =
                    tokens.get(2).and_then(|t| java_long(t))
                    && n >= 1
                {
                    tokens[2] = format!("0..{}", n - 1);
                } else if let Some(canonical) =
                    tokens.get(2).and_then(|spec| {
                        // Range bounds spelled the way the
                        // handler's `bedrock_int_range` accepts
                        // (`+1..+6`, BMP decimal digits) but the
                        // tree's Brigadier scan (`[0-9.-]`)
                        // cannot read: canonicalize each bound
                        // for the parse, like the bare count
                        // above. A bound that is not a Java i32
                        // (junk, out of range, a second `..`
                        // hiding in it) leaves the token
                        // untouched, so the tree rejects it
                        // exactly as the handler would; swapped
                        // and both-empty bounds stay the tree's
                        // error too. Borrow the token while
                        // canonicalizing: cloning it first was a
                        // heap allocation on every range-form
                        // dispatch, dropped unused whenever a
                        // bound was invalid or no `..` was there.
                        let (lo, hi) = spec.split_once("..")?;
                        let bound = |b: &str| -> Option<String> {
                            if b.is_empty() {
                                return Some(String::new());
                            }
                            java_long(b)
                                .filter(|v| {
                                    (i64::from(i32::MIN)
                                        ..=i64::from(i32::MAX))
                                        .contains(v)
                                })
                                .map(|v| v.to_string())
                        };
                        match (bound(lo), bound(hi)) {
                            (Some(lo), Some(hi)) => {
                                Some(format!("{lo}..{hi}"))
                            }
                            _ => None,
                        }
                    })
                {
                    tokens[2] = canonical;
                }
                if let Some(seq) = tokens.get_mut(3) {
                    lowercase_in_place(seq);
                }
            } else if word(&tokens, 1) == Some("reset") {
                if tokens.get(2).is_some_and(|t| t != "*") {
                    lowercase_in_place(&mut tokens[2]);
                }
                // Seed `+5` / BMP digits: accepted by the
                // handler's Java integer parser, rejected by
                // the tree's reader; canonicalize for the tree.
                if let Some(seed) = tokens.get_mut(3)
                    && let Some(v) = java_long(seed)
                {
                    *seed = v.to_string();
                }
                // Flags are bare exact-case words in the
                // handler; the tree's bool reader would also
                // accept a quoted `"true"`, which the handler
                // then rejects, so own that shape here.
                if tokens.len() > 4
                    && !tokens[4..]
                        .iter()
                        .all(|f| matches!(f.as_str(), "true" | "false"))
                {
                    return None;
                }
            }
        }
        // Function ids typed in any case fold for the parse; the
        // handler compares the typed spelling against its
        // scheduled-function list consistently.
        "schedule" | "function" => {
            let id = if tokens[0] == "function" { 1 } else { 2 };
            if let Some(id) = tokens.get_mut(id) {
                lowercase_in_place(id);
            }
        }
        // The datapack-create id is a resource location in the
        // tree; fold its typed case for the parse like the other
        // ids above (the handler keys no pack by it).
        "datapack" if word(&tokens, 1) == Some("create") => {
            if let Some(id) = tokens.get_mut(2) {
                lowercase_in_place(id);
            }
        }
        // Stopwatch ids fold case for the parse; the handler
        // keys the canonical lowercase id from
        // [`stopwatch_invocation`]. The query scale is read
        // there through the Java double parser (`1e2`, `+2`,
        // `2d`, `0x1p1` all apply), but the tree's Brigadier
        // double reader only reads `[0-9.-]`, so canonicalize
        // a finite scale for the parse like the tick rate;
        // non-finite spellings (`NaN`, `Infinity`, overflow)
        // stay untouched and the tree rejects them.
        "stopwatch" => {
            if let Some(id) = tokens.get_mut(2) {
                lowercase_in_place(id);
            }
            if word(&tokens, 1) == Some("query")
                && let Some(scale) = tokens.get_mut(3)
                && let Some(v) = super::args::java_parse_double(scale)
                && v.is_finite()
            {
                *scale = v.to_string();
            }
        }
        "return" => {
            if let Some(value) = tokens.get_mut(1)
                && let Some(v) = java_long(value)
            {
                *value = v.to_string();
            }
        }
        _ => {}
    }
    // `/item fill|override` and the `from` source parse in the
    // tree but no handler applies them (`fill`/`override` get
    // "Unknown item action", `from` is misread as an item name);
    // dispatch usage is replace/modify, so reject them here.
    // Normalization above has inserted the provider/`with`
    // words, so the source word sits at a fixed position.
    if tokens[0] == "item" {
        match word(&tokens, 1) {
            Some("fill" | "override") => return None,
            Some("replace") => {
                let tail = if tokens.get(2).is_some_and(|t| t == "block") {
                    7
                } else {
                    5
                };
                if word(&tokens, tail) == Some("from") {
                    return None;
                }
            }
            _ => {}
        }
    }
    let d = gate_tree();
    let mut reg = super::args::Registries {
        permission: 4,
        ..super::args::Registries::default()
    };
    // Syntax only: seed the item registry with the typed item id so
    // the tree parses its shape; whether the item exists is the
    // handler's semantic check. Only the `replace` item argument
    // reads that registry, and normalization above has put it at a
    // fixed position, so seed that one token instead of scanning
    // every token and allocating a lowercased copy of each one
    // carrying a `:` (selector values, modifier ids, SNBT) on
    // every `/item` dispatch.
    if tokens[0] == "item" && word(&tokens, 1) == Some("replace") {
        let item_at = if tokens.get(2).is_some_and(|t| t == "block") {
            8
        } else {
            6
        };
        if let Some(token) = tokens.get(item_at) {
            let bare = token.split(['[', '{']).next().unwrap_or(token);
            if bare.contains(':') {
                reg.items.push(bare.to_lowercase());
            }
        }
    }
    let parse = d.parse(&tokens.join(" "), &reg);
    parse
        .is_valid()
        .then(|| parse.executable().ok().map(|(_, id)| id))
        .flatten()
}

/// The production `/random` gate: [`command_id`] plus the tree's
/// permission shape, which the public Bedrock command definition
/// (level 0, so bare `value`/`roll` stay public) cannot express.
/// The named-sequence argument and the whole `reset` branch are
/// game-master nodes in `register`; without this check a
/// non-op player could draw from and reset the server's random
/// sequences, because [`command_id`] parses at owner level and
/// the dispatcher only enforces the definition's level. `op` is
/// the original command source's op flag (the dispatcher's
/// `perm_op`, so `/execute` keeps the operator's permission).
/// `None` for any other or malformed line, like [`command_id`].
pub fn random_command_id(line: &str, op: bool) -> Option<&'static str> {
    let id = command_id(line)?;
    match id {
        // `random <value|roll> <range> [<sequence>]`: a fourth
        // token is the game-master sequence argument (the range
        // and sequence shapes are already validated above).
        "random.value" | "random.roll" => {
            let count =
                token_spans(line.trim().trim_start_matches('/').trim_start())
                    .count();
            (op || count <= 3).then_some(id)
        }
        "random.reset" => op.then_some(id),
        _ => None,
    }
}

/// A validated `/stopwatch` invocation for the production
/// dispatcher: the executable id (`stopwatch.create` etc.), the
/// canonical stopwatch id (a bare name gains the `minecraft:`
/// namespace, as Horizon's resource-location argument does), and
/// the query scale when present. Syntax is owned by
/// [`command_id`]; `None` for any other or malformed line, so the
/// dispatcher never re-validates shape. Semantics (the copied
/// `Stopwatches` state and its messages) stay with the handler.
pub fn stopwatch_invocation(
    line: &str,
) -> Option<(&'static str, String, Option<f64>)> {
    let id = command_id(line)?;
    if !id.starts_with("stopwatch.") {
        return None;
    }
    let mut spans =
        token_spans(line.trim().trim_start_matches('/').trim_start());
    // tokens: stopwatch <action> <id> [<scale>] (the command name
    // may carry a namespace, stripped by command_id's gate; the
    // action/id positions are unaffected).
    let raw = spans.nth(2)?;
    let scale_token = spans.next();
    let mut name = raw.to_owned();
    lowercase_in_place(&mut name);
    if !raw.contains(':') {
        name.insert_str(0, "minecraft:");
    }
    let scale = match scale_token {
        Some(t) => Some(super::args::java_parse_double(t)?),
        None => None,
    };
    Some((id, name, scale))
}

/// Rewrite a plain (Bedrock) bossbar name tail at `at` into the
/// text-component spelling the tree parses; a tail already spelled
/// as one whole component/SNBT/quoted string is left alone. A
/// plain name that merely starts with a bracket/brace/quote
/// (`[Boss] Fight`, `{Boss}`, `"Boss" Fight`) is not a component:
/// the handler takes the whole tail as the plain name, so wrap it
/// instead of letting the tree reject a line production applies.
fn plain_name_to_component(tokens: &mut Vec<String>, at: usize) {
    if tokens.len() == at + 1 && tokens[at].starts_with(['{', '[', '"']) {
        let mut reader = super::Reader::new(&tokens[at]);
        if ArgType::Component
            .parse(&mut reader, &super::args::Registries::default())
            .is_ok()
            && reader.cursor == tokens[at].len()
        {
            return;
        }
    }
    // One pass into one buffer: the old spelling allocated the
    // joined name, two `replace` copies and the formatted
    // component on every plain-name bossbar dispatch.
    let capacity = tokens[at..]
        .iter()
        .map(|token| token.len() + 1)
        .sum::<usize>()
        + 9;
    let mut component = String::with_capacity(capacity);
    component.push_str("{text:\"");
    for (i, token) in tokens[at..].iter().enumerate() {
        if i > 0 {
            component.push(' ');
        }
        for c in token.chars() {
            if matches!(c, '\\' | '"') {
                component.push('\\');
            }
            component.push(c);
        }
    }
    component.push_str("\"}");
    tokens.truncate(at);
    tokens.push(component);
}

pub(crate) fn register(d: &mut Dispatcher, root: usize) {
    item(d, root);
    bossbar(d, root);
    function(d, root);
    stopwatch(d, root);

    // return <value> | fail | run <command>
    let ret = d.literal(root, "return");
    d.requires(ret, GAMEMASTERS);
    let v = d.argument(ret, "value", int());
    d.executes(v, "return.value");
    let fail = d.literal(ret, "fail");
    d.executes(fail, "return.fail");
    let run = d.literal(ret, "run");
    d.redirect(run, root);

    // schedule function <function> <time> [append|replace] | clear <function>
    let schedule = d.literal(root, "schedule");
    d.requires(schedule, GAMEMASTERS);
    let f = d.literal(schedule, "function");
    let name = d.argument(f, "function", ArgType::Function);
    d.suggests(name, super::Suggests::Functions);
    let time = d.argument(name, "time", ArgType::Time { min: 0 });
    d.executes(time, "schedule.function");
    for mode in ["append", "replace"] {
        let m = d.literal(time, mode);
        d.executes(m, "schedule.function");
    }
    let clear = d.literal(schedule, "clear");
    let id = d.argument(clear, "function", ArgType::Id("schedules"));
    d.executes(id, "schedule.clear");

    // random (value|roll) <range> [<sequence>] | reset (*|<sequence>) ...
    let random = d.literal(root, "random");
    for kind in ["value", "roll"] {
        let k = d.literal(random, kind);
        let range = d.argument(k, "range", ArgType::IntRange);
        let id = if kind == "value" {
            "random.value"
        } else {
            "random.roll"
        };
        d.executes(range, id);
        let seq = d.argument(range, "sequence", ArgType::Id("random_sequences"));
        d.requires(seq, GAMEMASTERS);
        d.executes(seq, id);
    }
    let reset = d.literal(random, "reset");
    d.requires(reset, GAMEMASTERS);
    let all = d.literal(reset, "*");
    d.executes(all, "random.reset");
    let seq = d.argument(reset, "sequence", ArgType::Id("random_sequences"));
    d.executes(seq, "random.reset");
    for parent in [all, seq] {
        let seed = d.argument(parent, "seed", int());
        d.executes(seed, "random.reset");
        let world = d.argument(seed, "includeWorldSeed", ArgType::Bool);
        d.executes(world, "random.reset");
        let seq_id = d.argument(world, "includeSequenceId", ArgType::Bool);
        d.executes(seq_id, "random.reset");
    }

    // tick query | rate <rate> | step [stop|<time>] | sprint (stop|<time>) | freeze | unfreeze
    let tick = d.literal(root, "tick");
    d.requires(tick, ADMINS);
    let q = d.literal(tick, "query");
    d.executes(q, "tick.query");
    let rate = d.literal(tick, "rate");
    let r = d.argument(
        rate,
        "rate",
        ArgType::Float {
            min: 1.0,
            max: 10000.0,
        },
    );
    d.suggests(r, super::Suggests::Fixed(&["20"]));
    d.executes(r, "tick.rate");
    let step = d.literal(tick, "step");
    d.executes(step, "tick.step");
    let stop = d.literal(step, "stop");
    d.executes(stop, "tick.step.stop");
    let t = d.argument(step, "time", ArgType::Time { min: 1 });
    d.suggests(t, super::Suggests::Fixed(&["1t", "1s"]));
    d.executes(t, "tick.step");
    let sprint = d.literal(tick, "sprint");
    let stop = d.literal(sprint, "stop");
    d.executes(stop, "tick.sprint.stop");
    let t = d.argument(sprint, "time", ArgType::Time { min: 1 });
    d.suggests(t, super::Suggests::Fixed(&["60s", "1d", "3d"]));
    d.executes(t, "tick.sprint");
    let unfreeze = d.literal(tick, "unfreeze");
    d.executes(unfreeze, "tick.unfreeze");
    let freeze = d.literal(tick, "freeze");
    d.executes(freeze, "tick.freeze");

    // teammsg / tm <message>
    let teammsg = d.literal(root, "teammsg");
    let m = d.argument(teammsg, "message", ArgType::Message);
    d.executes(m, "teammsg");
    let tm = d.literal(root, "tm");
    d.redirect(tm, teammsg);

    // reload
    let reload = d.literal(root, "reload");
    d.requires(reload, GAMEMASTERS);
    d.executes(reload, "reload");

    // datapack list [available|enabled] | enable|disable <name> ...
    let datapack = d.literal(root, "datapack");
    d.requires(datapack, GAMEMASTERS);
    let list = d.literal(datapack, "list");
    d.executes(list, "datapack.list");
    for w in ["available", "enabled"] {
        let l = d.literal(list, w);
        d.executes(l, "datapack.list");
    }
    let enable = d.literal(datapack, "enable");
    let name = d.argument(enable, "name", ArgType::Name("datapacks_disabled"));
    d.executes(name, "datapack.enable");
    for w in ["first", "last"] {
        let l = d.literal(name, w);
        d.executes(l, "datapack.enable");
    }
    for w in ["before", "after"] {
        let l = d.literal(name, w);
        let other = d.argument(l, "existing", ArgType::Name("datapacks_enabled"));
        d.executes(other, "datapack.enable");
    }
    let create = d.literal(datapack, "create");
    d.requires(create, 4);
    // Vanilla's id is a ResourceLocationArgument, not a string:
    // `ArgType::Str` stops at the `:` in `a:b`, so every
    // namespaced pack id failed the separator check and the
    // production gate rejected the valid form as usage.
    let id = d.argument(create, "id", ArgType::Identifier);
    // Vanilla names this argument `name` (`datapack create <id> <name>`);
    // it is the text component written as the pack description.
    let name = d.argument(id, "name", ArgType::Component);
    d.executes(name, "datapack.create");
    let disable = d.literal(datapack, "disable");
    let name = d.argument(disable, "name", ArgType::Name("datapacks_enabled"));
    d.executes(name, "datapack.disable");
}

/// `item (replace|fill|override) (entity|block) <target> <slots> (with <item> [<count>] | from ...)`.
fn item(d: &mut Dispatcher, root: usize) {
    let item = d.literal(root, "item");
    d.requires(item, GAMEMASTERS);
    let modify = d.literal(item, "modify");
    for provider in ["entity", "block"] {
        let p = d.literal(modify, provider);
        let target = if provider == "entity" {
            d.argument(p, "target", ENTITIES)
        } else {
            d.argument(p, "targetPos", ArgType::BlockPos)
        };
        let slot = d.argument(target, "slot", ArgType::SlotSource);
        let modifier = d.argument(
            slot,
            "modifier",
            ArgType::ResourceOrId("minecraft:item_modifier"),
        );
        d.executes(modifier, "item.modify");
    }
    for mode in ["replace", "fill", "override"] {
        let m = d.literal(item, mode);
        for provider in ["entity", "block"] {
            let p = d.literal(m, provider);
            let target = if provider == "entity" {
                d.argument(p, "target", ENTITIES)
            } else {
                d.argument(p, "targetPos", ArgType::BlockPos)
            };
            let slots = d.argument(target, "slots", ArgType::SlotSource);
            let with = d.literal(slots, "with");
            let it = d.argument(with, "item", ArgType::Item);
            d.executes(it, "item");
            let count = d.argument(it, "count", ArgType::Integer { min: 1, max: 99 });
            d.executes(count, "item");
            let from = d.literal(slots, "from");
            for src in ["entity", "block"] {
                let s = d.literal(from, src);
                let source = if src == "entity" {
                    d.argument(s, "source", ENTITIES)
                } else {
                    d.argument(s, "sourcePos", ArgType::BlockPos)
                };
                let source_slots = d.argument(source, "sourceSlots", ArgType::SlotSource);
                d.executes(source_slots, "item");
                let modifier = d.argument(
                    source_slots,
                    "modifier",
                    ArgType::ResourceOrId("minecraft:item_modifier"),
                );
                d.executes(modifier, "item");
            }
        }
    }
}

fn bossbar(d: &mut Dispatcher, root: usize) {
    let b = d.literal(root, "bossbar");
    d.requires(b, GAMEMASTERS);
    let add = d.literal(b, "add");
    let id = d.argument(add, "id", ArgType::Id("bossbars_new"));
    let name = d.argument(id, "name", ArgType::Component);
    d.executes(name, "bossbar.add");
    let remove = d.literal(b, "remove");
    let id = d.argument(remove, "id", ArgType::Id("bossbars"));
    d.executes(id, "bossbar.remove");
    let list = d.literal(b, "list");
    d.executes(list, "bossbar.list");
    let set = d.literal(b, "set");
    let id = d.argument(set, "id", ArgType::Id("bossbars"));
    let name_l = d.literal(id, "name");
    let name = d.argument(name_l, "name", ArgType::Component);
    d.executes(name, "bossbar.set.name");
    let color = d.literal(id, "color");
    for c in horizon_client_core::bossbar::COLORS {
        let l = d.literal(color, c);
        d.executes(l, "bossbar.set.color");
    }
    let style = d.literal(id, "style");
    for s in horizon_client_core::bossbar::STYLES {
        let l = d.literal(style, s);
        d.executes(l, "bossbar.set.style");
    }
    let value = d.literal(id, "value");
    let v = d.argument(value, "value", int_min(0));
    d.executes(v, "bossbar.set.value");
    let max = d.literal(id, "max");
    let v = d.argument(max, "max", int_min(1));
    d.executes(v, "bossbar.set.max");
    let visible = d.literal(id, "visible");
    let v = d.argument(visible, "visible", ArgType::Bool);
    d.executes(v, "bossbar.set.visible");
    let players = d.literal(id, "players");
    d.executes(players, "bossbar.set.players");
    let t = d.argument(players, "targets", PLAYERS);
    d.executes(t, "bossbar.set.players");
    let get = d.literal(b, "get");
    let id = d.argument(get, "id", ArgType::Id("bossbars"));
    for w in ["value", "max", "visible", "players"] {
        let l = d.literal(id, w);
        d.executes(l, "bossbar.get");
    }
}

fn function(d: &mut Dispatcher, root: usize) {
    let f = d.literal(root, "function");
    d.requires(f, GAMEMASTERS);
    let name = d.argument(f, "name", ArgType::Function);
    d.suggests(name, super::Suggests::Functions);
    d.executes(name, "function");
    let args = d.argument(name, "arguments", ArgType::Nbt);
    d.executes(args, "function");
    let with = d.literal(name, "with");
    for provider in ["entity", "block", "storage"] {
        let p = d.literal(with, provider);
        let a = match provider {
            "entity" => d.argument(
                p,
                "source",
                ArgType::Entity {
                    single: true,
                    players: false,
                },
            ),
            "block" => d.argument(p, "sourcePos", ArgType::BlockPos),
            _ => d.argument(p, "source", ArgType::Id("storages")),
        };
        d.executes(a, "function");
        let path = d.argument(a, "path", ArgType::NbtPath);
        d.executes(path, "function");
    }
}

/// stopwatch create <id> | query <id> [<scale>] | restart <id> | remove <id>
fn stopwatch(d: &mut Dispatcher, root: usize) {
    let sw = d.literal(root, "stopwatch");
    d.requires(sw, GAMEMASTERS);
    let create = d.literal(sw, "create");
    let id = d.argument(create, "id", ArgType::Id("none"));
    d.executes(id, "stopwatch.create");
    let query = d.literal(sw, "query");
    let id = d.argument(query, "id", ArgType::Id("stopwatches"));
    d.executes(id, "stopwatch.query");
    let scale = d.argument(
        id,
        "scale",
        ArgType::Double {
            min: f64::MIN,
            max: f64::MAX,
        },
    );
    d.executes(scale, "stopwatch.query");
    for (name, command) in [
        ("restart", "stopwatch.restart"),
        ("remove", "stopwatch.remove"),
    ] {
        let l = d.literal(sw, name);
        let id = d.argument(l, "id", ArgType::Id("stopwatches"));
        d.executes(id, command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::Registries;

    fn tree() -> Dispatcher {
        let mut d = Dispatcher::new();
        register(&mut d, 0);
        d
    }

    fn reg(permission: u8) -> Registries {
        let mut r = Registries {
            permission,
            ..Registries::default()
        };
        r.items = vec!["minecraft:stone".into()];
        r
    }

    /// The execute id `line` parses to at `permission`, if it is a
    /// complete, error-free command (redirects resolved to the leaf).
    fn command_id(d: &Dispatcher, line: &str, permission: u8) -> Option<&'static str> {
        let parse = d.parse(line, &reg(permission));
        parse
            .is_valid()
            .then(|| parse.executable().ok().map(|(_, id)| id))
            .flatten()
    }

    #[test]
    fn misc_forms_parse_to_their_ids() {
        let d = tree();
        for (line, id) in [
            ("return 5", "return.value"),
            ("return -3", "return.value"),
            ("return fail", "return.fail"),
            // `return run` redirects to the root of this same tree.
            ("return run reload", "reload"),
            ("schedule function a:b 20t", "schedule.function"),
            ("schedule function a:b 5s append", "schedule.function"),
            ("schedule function a:b 5s replace", "schedule.function"),
            ("schedule clear a:b", "schedule.clear"),
            ("random value 1..6", "random.value"),
            ("random roll 1..20", "random.roll"),
            ("random roll 1..20 a:b", "random.roll"),
            ("random reset *", "random.reset"),
            ("random reset a:b", "random.reset"),
            ("random reset * 5", "random.reset"),
            ("random reset a:b 5 true false", "random.reset"),
            ("tick query", "tick.query"),
            ("tick rate 40", "tick.rate"),
            ("tick step", "tick.step"),
            ("tick step stop", "tick.step.stop"),
            ("tick step 1s", "tick.step"),
            ("tick sprint stop", "tick.sprint.stop"),
            ("tick sprint 60s", "tick.sprint"),
            ("tick freeze", "tick.freeze"),
            ("tick unfreeze", "tick.unfreeze"),
            ("teammsg hi there", "teammsg"),
            ("tm hi", "teammsg"),
            ("reload", "reload"),
            ("datapack list", "datapack.list"),
            ("datapack list available", "datapack.list"),
            ("datapack list enabled", "datapack.list"),
            ("datapack enable \"file/x\"", "datapack.enable"),
            ("datapack enable \"file/x\" first", "datapack.enable"),
            ("datapack enable \"file/x\" last", "datapack.enable"),
            (
                "datapack enable \"file/x\" after \"file/y\"",
                "datapack.enable",
            ),
            (
                "datapack enable \"file/x\" before \"file/y\"",
                "datapack.enable",
            ),
            ("datapack create a:b {text:\"x\"}", "datapack.create"),
            ("datapack disable \"file/x\"", "datapack.disable"),
            ("stopwatch create a:b", "stopwatch.create"),
            ("stopwatch query a:b", "stopwatch.query"),
            ("stopwatch query a:b 2.5", "stopwatch.query"),
            ("stopwatch restart a:b", "stopwatch.restart"),
            ("stopwatch remove a:b", "stopwatch.remove"),
        ] {
            assert_eq!(command_id(&d, line, 4), Some(id), "{line}");
        }
    }

    #[test]
    fn item_bossbar_function_forms_parse_to_their_ids() {
        let d = tree();
        for (line, id) in [
            ("item modify entity @s hotbar.0 a:b", "item.modify"),
            ("item modify block 0 0 0 container.0 a:b", "item.modify"),
            (
                "item replace entity @s hotbar.0 with minecraft:stone",
                "item",
            ),
            (
                "item replace entity @s hotbar.0 with minecraft:stone 3",
                "item",
            ),
            (
                "item fill block 0 0 0 container.0 with minecraft:stone",
                "item",
            ),
            (
                "item override entity @s hotbar.0 from entity @s hotbar.1",
                "item",
            ),
            (
                "item replace entity @s armor.head from block 0 0 0 container.3",
                "item",
            ),
            (
                "item replace entity @s armor.head from block 0 0 0 container.3 a:b",
                "item",
            ),
            ("bossbar add a:b {text:\"B\"}", "bossbar.add"),
            ("bossbar remove a:b", "bossbar.remove"),
            ("bossbar list", "bossbar.list"),
            ("bossbar set a:b name {text:\"B\"}", "bossbar.set.name"),
            ("bossbar set a:b color pink", "bossbar.set.color"),
            ("bossbar set a:b style notched_10", "bossbar.set.style"),
            ("bossbar set a:b value 5", "bossbar.set.value"),
            ("bossbar set a:b max 10", "bossbar.set.max"),
            ("bossbar set a:b visible true", "bossbar.set.visible"),
            ("bossbar set a:b players", "bossbar.set.players"),
            ("bossbar set a:b players @a", "bossbar.set.players"),
            ("bossbar get a:b value", "bossbar.get"),
            ("bossbar get a:b max", "bossbar.get"),
            ("bossbar get a:b visible", "bossbar.get"),
            ("bossbar get a:b players", "bossbar.get"),
            ("function a:b", "function"),
            ("function #a:tag {x:1}", "function"),
            ("function a:b with entity @s", "function"),
            ("function a:b with block 0 0 0", "function"),
            ("function a:b with storage c:d", "function"),
            ("function a:b with storage c:d path.x", "function"),
        ] {
            assert_eq!(command_id(&d, line, 4), Some(id), "{line}");
        }
    }

    #[test]
    fn misc_bounds_and_incomplete_forms_are_rejected() {
        let d = tree();
        for line in [
            "return",
            "random value",
            "tick sprint",
            "datapack enable",
            "bossbar set a:b value -1",
            "bossbar set a:b max 0",
            "bossbar set a:b color orange",
            "tick rate 0",
            "item replace entity @s hotbar.0 with minecraft:stone 0",
            "item replace entity @s hotbar.0 with minecraft:stone 100",
            "schedule function a:b 20t sideways",
        ] {
            assert_eq!(command_id(&d, line, 4), None, "{line}");
        }
    }

    #[test]
    fn misc_permission_levels_gate_their_nodes() {
        let d = tree();
        // Public: teammsg/tm and bare random value/roll.
        assert_eq!(command_id(&d, "teammsg hi", 0), Some("teammsg"));
        assert_eq!(command_id(&d, "random value 1..6", 0), Some("random.value"));
        // The named sequence and reset need game-master level.
        assert_eq!(command_id(&d, "random roll 1..20 a:b", 0), None);
        assert_eq!(command_id(&d, "random reset *", 0), None);
        assert_eq!(
            command_id(&d, "random reset *", GAMEMASTERS),
            Some("random.reset")
        );
        // Game-master commands are absent below level 2.
        for line in ["reload", "bossbar list", "function a:b", "return 5"] {
            assert_eq!(command_id(&d, line, 0), None, "{line}");
            assert!(command_id(&d, line, GAMEMASTERS).is_some(), "{line}");
        }
        // /tick needs admin level 3, datapack create level 4.
        assert_eq!(command_id(&d, "tick query", GAMEMASTERS), None);
        assert_eq!(command_id(&d, "tick query", ADMINS), Some("tick.query"));
        assert_eq!(
            command_id(&d, "datapack create a:b {text:\"x\"}", ADMINS),
            None
        );
        assert_eq!(
            command_id(&d, "datapack create a:b {text:\"x\"}", 4),
            Some("datapack.create")
        );
    }

    #[test]
    fn command_id_gates_production_lines() {
        // The production gate (super::command_id; the local helper
        // above shadows the name in this module), including the
        // Bedrock harmonizations the handlers used to own.
        for (line, id) in [
            ("/bossbar list", "bossbar.list"),
            ("minecraft:bossbar add bar My Bar", "bossbar.add"),
            ("bossbar set bar name New Name", "bossbar.set.name"),
            // Plain names that merely start with a bracket,
            // brace or quote are not components; the handler
            // takes the whole tail as the name.
            ("bossbar add bar [Boss] Fight", "bossbar.add"),
            ("bossbar set bar name {Boss}", "bossbar.set.name"),
            ("bossbar add bar \"Boss\" Fight", "bossbar.add"),
            ("bossbar get bar", "bossbar.get"),
            ("bossbar get bar name", "bossbar.get"),
            ("bossbar set bar players Alice Bob", "bossbar.set.players"),
            ("item replace entity Alice hotbar.0 with diamond 1", "item"),
            ("item replace Alice hotbar.0 stone 3", "item"),
            ("item replace entity Alice hotbar.0 with stone 100", "item"),
            (
                "item modify entity Alice hotbar.0 count 3 custom_name x",
                "item.modify",
            ),
            (
                "item modify entity Alice hotbar.0 count 3 CustomName x",
                "item.modify",
            ),
            (
                "item modify entity Alice hotbar.0 {type:\"set_count\",count:7}",
                "item.modify",
            ),
            ("random value 6", "random.value"),
            // Bare count is i64 in the handler (`0..n-1`), past
            // the tree's i32 range bound.
            ("random value 9999999999", "random.value"),
            ("random roll 9999999999 a:b", "random.roll"),
            ("random reset seq", "random.reset"),
            ("tick", "tick.query"),
            ("tick step 5", "tick.step"),
            ("tick sprint", "tick.sprint"),
            ("datapack", "datapack.list"),
            ("datapack enable x", "datapack.enable"),
            // The create id is a resource location: a namespaced
            // id must parse whole (a string argument stopped at
            // the `:`), and its typed case folds like other ids.
            (
                "datapack create a:b {text:\"x\"}",
                "datapack.create",
            ),
            (
                "datapack create Foo {text:\"x\"}",
                "datapack.create",
            ),
            ("schedule clear foo", "schedule.clear"),
            ("function foo", "function"),
            ("return run say hi", "return.run"),
            ("teammsg hi there", "teammsg"),
            ("tm hi", "teammsg"),
            ("rl", "reload"),
            ("BOSSBAR LIST", "bossbar.list"),
            // Case-insensitive Bedrock dispatch: colour/style/
            // bool literals, bossbar id, slot and item id fold
            // case like the command name (handlers lowercase
            // these too, so the gate must not reject them).
            ("bossbar set bar color PINK", "bossbar.set.color"),
            ("bossbar set bar style NOTCHED_10", "bossbar.set.style"),
            ("bossbar set bar visible TRUE", "bossbar.set.visible"),
            ("bossbar add MyBar Name", "bossbar.add"),
            // `+`-signed integers and exponent tick rates are
            // accepted by the handlers' Java parsers.
            ("bossbar set bar value +5", "bossbar.set.value"),
            ("bossbar set bar max +10", "bossbar.set.max"),
            ("random reset * +5 true false", "random.reset"),
            (
                "item replace Alice hotbar.0 stone +3",
                "item",
            ),
            ("return +5", "return.value"),
            ("tick rate 1000", "tick.rate"),
            ("tick rate 1e2", "tick.rate"),
            ("tick rate +20", "tick.rate"),
            ("tick rate 20d", "tick.rate"),
            // Java-parser spellings the handlers apply: hex
            // float rate, BMP decimal digits in the integer
            // positions read through parse_java_long/bedrock_int.
            ("tick rate 0x1.8p1", "tick.rate"),
            ("tick step \u{665}", "tick.step"),
            ("random value \u{666}", "random.value"),
            // Range bounds in the same Java spellings: the
            // handler's `bedrock_int_range` accepts `+`/BMP
            // bounds (open ends included), so the gate must
            // canonicalize them instead of rejecting the line.
            ("random value +1..+6", "random.value"),
            ("random roll \u{661}..\u{666}", "random.roll"),
            ("random value ..+6", "random.value"),
            ("random value +1..", "random.value"),
            ("random reset * \u{665} true false", "random.reset"),
            ("return \u{665}", "return.value"),
            (
                "item replace Alice hotbar.0 stone \u{663}",
                "item",
            ),
            (
                "item modify entity Alice hotbar.0 count \u{663}",
                "item.modify",
            ),
            (
                "item replace Alice HOTBAR.0 minecraft:STONE 3",
                "item",
            ),
            ("item modify entity Alice HOTBAR.0 a:b", "item.modify"),
            // Typed-case ids fold for the parse only (handlers
            // key/look up the typed case consistently).
            ("random reset MySeq", "random.reset"),
            ("random value 1..6 MySeq", "random.value"),
            ("random roll 9999999999 MySeq", "random.roll"),
            // An underscore is a valid identifier path character
            // (the tree's Id argument and the big-count gate
            // share `parse_identifier`), so a sequence name
            // carrying one is accepted in both spellings, case
            // folded for the parse like MySeq above.
            ("random value 1..6 bad_seq", "random.value"),
            ("random roll 9999999999 BAD_SEQ", "random.roll"),
            ("schedule clear Foo", "schedule.clear"),
            ("schedule function Foo 20t", "schedule.function"),
            ("function Foo", "function"),
            ("item modify entity Alice hotbar.0 A:B", "item.modify"),
            // Unicode player names in a multi-player bossbar set.
            ("bossbar set bar players José Bob", "bossbar.set.players"),
            // Well-shaped selectors in the early-return gates:
            // Bedrock kinds/aliases and nested option values.
            (
                "bossbar set bar players @a[team=red] Alice",
                "bossbar.set.players",
            ),
            ("bossbar set bar players @initiator", "bossbar.set.players"),
            (
                "item modify entity @a[team=red] hotbar.0 count 3",
                "item.modify",
            ),
            // Production trims selector keys/values and strips
            // matched key quotes, so these spellings fold there
            // and must not be rejected here.
            (
                "item modify entity @a[ team = red ] hotbar.0 count 3",
                "item.modify",
            ),
            (
                "item modify entity @a[\"team\"=red] hotbar.0 count 3",
                "item.modify",
            ),
            // Production tokenization keeps quoted/bracketed
            // spaces inside one token; the gate must too, or a
            // selector naming a spaced player name is torn apart
            // and rejected while the handler would accept it.
            // (Bossbar players is the exception, rejected below:
            // its handler re-splits the joined tail.)
            (
                "item modify entity @a[name=\"John Doe\"] hotbar.0 count 3",
                "item.modify",
            ),
            (
                "item replace @a[name=\"John Doe\"] hotbar.0 stone 3",
                "item",
            ),
            (
                "item modify entity Alice hotbar.0 {type:\"set_count\", count:7}",
                "item.modify",
            ),
            ("paper:bossbar list", "bossbar.list"),
            ("minecraft:tm hi", "teammsg"),
            // Stopwatch query scale: stopwatch_invocation reads
            // it through the Java double parser, so exponent /
            // signed / suffixed / hex forms the tree's reader
            // cannot spell must still pass the gate.
            ("stopwatch query a:b 1e2", "stopwatch.query"),
            ("stopwatch query a:b +2", "stopwatch.query"),
            ("stopwatch query a:b 2d", "stopwatch.query"),
            ("stopwatch query a:b 0x1p1", "stopwatch.query"),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            "bossbar list extra",
            "bossbar set bar value -1",
            "bossbar set bar max 0",
            "bossbar set bar visible maybe",
            "bossbar bogus bar",
            "item replace entity Alice hotbar.0 with stone bogus",
            "item replace entity Alice hotbar.0 with stone 0",
            "item modify entity Alice hotbar.0 bogus words here",
            // Word-form count is applied verbatim downstream:
            // negative / out-of-i32 counts are syntax errors.
            "item modify entity Alice hotbar.0 count -1",
            "item modify entity Alice hotbar.0 count 9999999999",
            // Word-form keys the handler does not recognize, a
            // repeated key (later one silently ignored), and
            // name-before-count (a numeric name would be taken
            // as the count) are syntax errors, not partial
            // successes.
            "item modify entity Alice hotbar.0 COUNT 3",
            "item modify entity Alice hotbar.0 customname x count 3",
            "item modify entity Alice hotbar.0 count 3 count 5",
            "item modify entity Alice hotbar.0 custom_name 5 count 3",
            // Bare count <= 0 is not the tree's single-value
            // range; the handler reads bare counts as `0..n-1`.
            "random value 0",
            "random roll -5",
            // Canonicalized bounds keep the handler's other
            // range rules: swapped, both-empty, a bound past
            // i32 and a second `..` are still syntax errors.
            "random value +6..+1",
            "random value ..",
            "random value +1..9999999999",
            "random value +1..+6..+9",
            "item replace entity Alice hotbar.0 with stone 9999999999",
            "random bogus 1..5",
            "random value 1..10 seq extra",
            // Reset flags are exact-case in the handler (unlike
            // bossbar visible, folded above).
            "random reset * 5 TRUE FALSE",
            // Quoted booleans parse in the tree but the
            // handlers compare the raw token: bossbar visible
            // would apply false while claiming success, and
            // the reset flags would error downstream.
            "bossbar set bar visible \"true\"",
            "bossbar set bar visible 'true'",
            "random reset * 5 \"true\" false",
            // Bossbar value stays ASCII: the server arm
            // re-parses it with Rust, so a BMP-digit value
            // must not pass the gate.
            "bossbar set bar value \u{665}",
            // Hex rate past the applied range, and non-finite.
            "tick rate 0x1p10",
            "tick rate Infinity",
            "tick query extra",
            "tick step -1",
            // Zero is below the tree's Time min 1 (bare form
            // means 1); it claimed a step/sprint of nothing.
            "tick step 0",
            "tick sprint 0",
            "tick step \u{660}",
            // Tree forms the tick handler cannot apply, and
            // rates outside its applied 1..=1000 range.
            "tick step stop",
            "tick step 1s",
            "tick step 1.5",
            "tick sprint stop",
            "tick sprint 60s",
            "tick rate 1001",
            "tick rate 10000",
            "tick rate NaN",
            "tick freeze extra",
            "datapack list vanilla",
            "datapack list available",
            "datapack list enabled",
            "datapack list a b",
            // A quoted or malformed create id is not a resource
            // location, however the description is spelled.
            "datapack create \"a:b\" {text:\"x\"}",
            "datapack create a:b:c {text:\"x\"}",
            "datapack create BAD!! {text:\"x\"}",
            // Item forms no handler applies, and clearing
            // bossbar players.
            "item fill entity Alice hotbar.0 with stone",
            "item override entity Alice hotbar.0 with stone",
            "item replace entity Alice hotbar.0 from entity Bob hotbar.1",
            "bossbar set bar players",
            // Bogus selectors/options mixed with a valid name
            // were silently dropped while the set claimed
            // success; a non-identifier bar id likewise.
            "bossbar set bar players @bogus Alice",
            "bossbar set bar players @a[bogus=1] Alice",
            "bossbar set bar players @a[team=] Alice",
            "bossbar set bar players @a[team=red Alice",
            "bossbar set BAD!! players Alice",
            "bossbar set bar players @e Alice",
            // Selector tokens with whitespace (quoted or not)
            // or a quoted comma are torn apart by the handler's
            // re-split/comma-join; a value that is only
            // whitespace is empty once production trims it.
            "bossbar set bar players @a[name=\"John Doe\"] Alice",
            "bossbar set bar players @a[name=John Doe] Alice",
            "bossbar set bar players @a[ team=red ] Alice",
            "item modify entity @a[team= ] hotbar.0 count 3",
            "bossbar set bar players @a[scores={k=1},name=\"a,b\"]",
            // Word-form item modify owns target/slot shape too.
            "item modify entity @bogus hotbar.0 count 3",
            "item modify entity @a[bogus=1] hotbar.0 count 3",
            "item modify Alice bogus.slot count 3",
            "item modify block a b c hotbar.0 count 3",
            "schedule clear foo extra",
            "return run",
            "reload now",
            "teammsg",
            "say hi",
            // Only production's namespaces strip, once.
            "a:b:bossbar list",
            ":bossbar list",
            "foo:bossbar list",
            "minecraft:minecraft:bossbar list",
            // Non-finite stopwatch scales never apply.
            "stopwatch query a:b NaN",
            "stopwatch query a:b Infinity",
            "stopwatch query a:b 1e999",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
    }

    #[test]
    fn random_command_id_enforces_gamemaster_nodes() {
        // Bare value/roll are public (the Bedrock definition is
        // level 0); the named sequence and reset are the tree's
        // game-master nodes and must not reach the handler for a
        // non-op sender, however they are spelled.
        for (line, id) in [
            ("random value 6", "random.value"),
            ("random roll 1..20", "random.roll"),
            ("/minecraft:random value 1..6", "random.value"),
        ] {
            assert_eq!(super::random_command_id(line, false), Some(id), "{line}");
            assert_eq!(super::random_command_id(line, true), Some(id), "{line}");
        }
        for (line, id) in [
            ("random value 1..6 seq", "random.value"),
            ("random roll 6 a:b", "random.roll"),
            ("random reset *", "random.reset"),
            ("random reset seq 5 true false", "random.reset"),
        ] {
            assert_eq!(super::random_command_id(line, false), None, "{line}");
            assert_eq!(super::random_command_id(line, true), Some(id), "{line}");
        }
        // Malformed lines and other commands never pass, op or not.
        for line in ["random value", "random bogus 1..5", "bossbar list"] {
            assert_eq!(super::random_command_id(line, false), None, "{line}");
            assert_eq!(super::random_command_id(line, true), None, "{line}");
        }
    }

    #[test]
    fn stopwatch_invocation_canonicalizes_and_gates() {
        assert_eq!(
            super::stopwatch_invocation("stopwatch create foo"),
            Some(("stopwatch.create", "minecraft:foo".into(), None))
        );
        assert_eq!(
            super::stopwatch_invocation("/minecraft:stopwatch query a:b 2.5"),
            Some(("stopwatch.query", "a:b".into(), Some(2.5)))
        );
        assert_eq!(
            super::stopwatch_invocation("STOPWATCH RESTART Foo"),
            Some(("stopwatch.restart", "minecraft:foo".into(), None))
        );
        assert_eq!(
            super::stopwatch_invocation("stopwatch query a:b 1e2"),
            Some(("stopwatch.query", "a:b".into(), Some(100.0)))
        );
        for line in [
            "stopwatch create",
            "stopwatch bogus a:b",
            "stopwatch query a:b nope",
            "stopwatch remove a:b extra",
            "bossbar list",
        ] {
            assert_eq!(super::stopwatch_invocation(line), None, "{line}");
        }
    }

    #[test]
    fn token_spans_borrow_the_production_tokens() {
        // Tokens are contiguous slices of the line (separators
        // are the only characters dropped), so the borrowed
        // spans must reproduce the owned tokenize split exactly
        // on every shape production tokenization keeps whole:
        // quoted selector names (escaped quote included), SNBT
        // with spaces, an unbalanced bracket tail, and a stray
        // closing bracket (depth clamps at zero, so the next
        // space still separates).
        for (line, expected) in [
            ("  bossbar   list\t", vec!["bossbar", "list"]),
            ("", vec![]),
            (" \t ", vec![]),
            (
                "item modify @a[name=\"John Doe\"] hotbar.0 count 3",
                vec![
                    "item",
                    "modify",
                    "@a[name=\"John Doe\"]",
                    "hotbar.0",
                    "count",
                    "3",
                ],
            ),
            (
                "item modify @a[name=\"a\\\"b c\"] hotbar.0 {a: 1, b: \"x y\"}",
                vec![
                    "item",
                    "modify",
                    "@a[name=\"a\\\"b c\"]",
                    "hotbar.0",
                    "{a: 1, b: \"x y\"}",
                ],
            ),
            (
                "bossbar add bar [Boss Fight",
                vec!["bossbar", "add", "bar", "[Boss Fight"],
            ),
            ("] bossbar list", vec!["]", "bossbar", "list"]),
        ] {
            let spans: Vec<&str> = super::token_spans(line).collect();
            assert_eq!(spans, expected, "{line}");
            assert_eq!(super::tokenize(line), expected, "{line}");
            // Borrowed, not rebuilt: each span points into the
            // original line at its own offset.
            for span in spans {
                let offset = span.as_ptr() as usize - line.as_ptr() as usize;
                assert_eq!(&line[offset..offset + span.len()], span);
            }
        }
        // The two span-only callers keep their verdicts: the
        // random gate counts tokens without owning them, and
        // stopwatch reads its id/scale spans directly.
        assert_eq!(
            super::random_command_id("random\tvalue   6", false),
            Some("random.value")
        );
        assert_eq!(
            super::random_command_id("random value 6 seq", false),
            None
        );
        assert_eq!(
            super::stopwatch_invocation("stopwatch  query  Foo  2"),
            Some(("stopwatch.query", "minecraft:foo".into(), Some(2.0)))
        );
    }

    #[test]
    fn item_target_selector_quoted_comma_is_accepted() {
        // Production selector resolution (`parse_selector` in
        // `src/commands.rs`) is quote-aware: commas/brackets
        // inside a quoted value are literal and only one quote
        // pair is removed, so `@a[name="a,b"]` resolves as the
        // name `a,b` whole. The gate used to reject it on the
        // stale assumption that production tore the value at
        // the comma; every applied /item form (provider word
        // present or omitted, tree-parsed replace and word-form
        // modify) must accept it like a quoted space. Bossbar
        // players stays rejected: its handler comma-joins the
        // resolved viewer names for an effect the server splits
        // on commas, so a comma in a viewer name still tears
        // there even though the selector itself resolves.
        for (line, id) in [
            ("item replace @a[name=\"a,b\"] hotbar.0 stone 3", "item"),
            (
                "item replace entity @a[name=\"a,b\"] hotbar.0 with stone 3",
                "item",
            ),
            (
                "item modify @a[name=\"a,b\"] hotbar.0 count 3",
                "item.modify",
            ),
            (
                "item modify entity @a[name=\"a,b\"] hotbar.0 count 3",
                "item.modify",
            ),
            (
                "item modify entity @a[team=red,name=\"a,b\"] hotbar.0 a:b",
                "item.modify",
            ),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        assert_eq!(
            super::command_id(
                "bossbar set bar players @a[name=\"a,b\"] Alice"
            ),
            None
        );
        // A quoted space (no comma) survives production
        // tokenization and value trimming, so it stays valid;
        // a comma nested in scores braces is not split either.
        assert_eq!(
            super::command_id(
                "item modify entity @a[name=\"John Doe\"] hotbar.0 count 3"
            ),
            Some("item.modify")
        );
        assert_eq!(
            super::command_id(
                "item modify entity @a[scores={k=1},name=\"John Doe\"] hotbar.0 count 3"
            ),
            Some("item.modify")
        );
    }

    #[test]
    fn item_modify_bare_modifier_id_falls_through_to_tree() {
        // A lone bare modifier id is `minecraft:<id>`, exactly
        // like the namespaced spelling the gate already passed;
        // it used to be read as a bogus word-form key and
        // rejected, so `apply_bonus` failed while
        // `minecraft:apply_bonus` parsed. Every applied target
        // shape (provider word present or omitted, block
        // coordinates, typed case/path folded for the parse
        // like other ids) must accept it.
        for line in [
            "item modify entity Alice hotbar.0 apply_bonus",
            "item modify Alice hotbar.0 apply_bonus",
            "item modify Alice hotbar.0 minecraft:apply_bonus",
            "item modify block 0 0 0 container.0 apply_bonus",
            "item modify entity Alice hotbar.0 Foo/Bar",
        ] {
            assert_eq!(
                super::command_id(line),
                Some("item.modify"),
                "{line}"
            );
        }
        // The word form keeps its shape: a lone key with its
        // value missing, an invalid id, and a bare id with a
        // trailing word are still syntax errors, and the
        // complete word form still parses.
        for line in [
            "item modify entity Alice hotbar.0 count",
            "item modify entity Alice hotbar.0 custom_name",
            "item modify entity Alice hotbar.0 bogus!!",
            "item modify entity Alice hotbar.0 apply_bonus extra",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
        assert_eq!(
            super::command_id(
                "item modify entity Alice hotbar.0 count 3"
            ),
            Some("item.modify")
        );
    }

    #[test]
    fn selector_escaped_quote_matches_production_split() {
        // Production `parse_selector` is escape-aware inside
        // quotes: `\"` does not close the string. The gate's
        // selector shape check was not, so it rejected the
        // valid escaped-quote name below (its scan ended
        // still-quoted), and conversely read the `bogus=1`
        // pair in the rejected lines as inside a quoted value
        // (quote parity flipped by the escaped quotes) and
        // accepted it — while production splits it out as a
        // separate pair and silently ignores the unknown key.
        for (line, id) in [
            (
                "item modify entity @a[name=\"a\\\"b\",team=red] hotbar.0 count 3",
                "item.modify",
            ),
            (
                "bossbar set bar players @a[name=\"a\\\"b\"] Alice",
                "bossbar.set.players",
            ),
            // An escaped backslash does not escape the closing
            // quote, so the pair after it still splits.
            (
                "item modify entity @a[name=\"a\\\\\",team=red] hotbar.0 count 3",
                "item.modify",
            ),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            "item modify entity @a[name=\"a\\\"b\",bogus=1,team=\"r\\\"ed\"] hotbar.0 count 3",
            "bossbar set bar players @a[name=\"a\\\"b\",bogus=1,team=\"r\\\"ed\"] Alice",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
    }

    #[test]
    fn literal_words_match_without_relowercasing() {
        // The gate's `word` helper borrows the token instead of
        // allocating a lowercase copy per check; that is only
        // sound because the literal fold runs first. Every
        // branch that compares a literal through it (early
        // returns, normalizations, rejections) must keep
        // accepting any case, including a non-ASCII fold
        // (Kelvin-sign `K` in `block`), and near-miss words
        // must stay rejected.
        for (line, id) in [
            ("TICK STEP 5", "tick.step"),
            ("TICK SPRINT", "tick.sprint"),
            ("TICK RATE 20", "tick.rate"),
            ("DATAPACK LIST", "datapack.list"),
            ("RANDOM VALUE 6", "random.value"),
            ("RANDOM ROLL 6", "random.roll"),
            ("RANDOM RESET seq", "random.reset"),
            ("RETURN RUN say hi", "return.run"),
            (
                "BOSSBAR SET bar PLAYERS Alice Bob",
                "bossbar.set.players",
            ),
            ("BOSSBAR ADD bar Name", "bossbar.add"),
            ("BOSSBAR REMOVE bar", "bossbar.remove"),
            ("BOSSBAR GET bar NAME", "bossbar.get"),
            ("BOSSBAR SET bar NAME New", "bossbar.set.name"),
            ("BOSSBAR SET bar VISIBLE TRUE", "bossbar.set.visible"),
            ("BOSSBAR SET bar VALUE +5", "bossbar.set.value"),
            ("BOSSBAR SET bar MAX +10", "bossbar.set.max"),
            (
                "ITEM MODIFY ENTITY Alice hotbar.0 count 3",
                "item.modify",
            ),
            (
                "ITEM MODIFY BLOCK 0 0 0 container.0 count 3",
                "item.modify",
            ),
            (
                "item modify bloc\u{212A} 0 0 0 container.0 count 3",
                "item.modify",
            ),
            ("ITEM REPLACE Alice hotbar.0 stone 3", "item"),
            (
                "ITEM REPLACE ENTITY Alice hotbar.0 WITH stone 3",
                "item",
            ),
            (
                "DATAPACK CREATE Foo {text:\"x\"}",
                "datapack.create",
            ),
            ("STOPWATCH QUERY a:b 2", "stopwatch.query"),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            "DATAPACK LIST AVAILABLE",
            "BOSSBAR SET bar PLAYERS",
            "ITEM FILL ENTITY Alice hotbar.0 WITH stone",
            "ITEM OVERRIDE ENTITY Alice hotbar.0 WITH stone",
            "ITEM REPLACE ENTITY Alice hotbar.0 FROM ENTITY Bob hotbar.1",
            "tick stepx 5",
            "tick rates 20",
            "bossbar set bar playersx Alice",
            "random valuex 6",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
    }

    #[test]
    fn word_form_item_modify_slot_table_is_cached() {
        // The word-form shape check used to clone the whole
        // slot-range table (about 165 `String`s) on every
        // dispatch; it must hand out the one cached copy, and
        // the slot shapes it accepts/rejects must be exactly
        // the table's, concurrently as well as singly.
        assert!(std::ptr::eq(slot_names(), slot_names()));
        for name in ["hotbar.0", "armor.head", "container.*"] {
            assert!(
                slot_names().iter().any(|n| n.as_str() == name),
                "{name}"
            );
        }
        assert!(
            !slot_names()
                .iter()
                .any(|n| n.as_str() == "bogus.slot")
        );
        for line in [
            "item modify entity Alice hotbar.0 count 3",
            "item modify entity Alice ARMOR.HEAD count 3",
            "item modify entity Alice container.* count 3",
        ] {
            assert_eq!(
                super::command_id(line),
                Some("item.modify"),
                "{line}"
            );
        }
        assert_eq!(
            super::command_id(
                "item modify entity Alice bogus.slot count 3"
            ),
            None
        );
        let handles: Vec<_> = (0..8)
            .map(|_| {
                std::thread::spawn(|| {
                    super::command_id(
                        "item modify entity Alice hotbar.0 count 3",
                    )
                })
            })
            .collect();
        for handle in handles {
            assert_eq!(handle.join().unwrap(), Some("item.modify"));
        }
    }

    #[test]
    fn gate_tree_is_built_once_and_shared_across_threads() {
        // The production gate used to rebuild the whole tree on
        // every dispatch; it must hand out the one cached
        // instance, and concurrent parses through it (the
        // dispatcher is shared, never mutated after register)
        // must keep returning the same ids.
        assert!(std::ptr::eq(gate_tree(), gate_tree()));
        assert!(!gate_tree().nodes.is_empty());
        let handles: Vec<_> = (0..8)
            .map(|_| {
                std::thread::spawn(|| {
                    (
                        super::command_id("bossbar list"),
                        super::command_id("tick rate 20"),
                        super::command_id("bossbar bogus bar"),
                    )
                })
            })
            .collect();
        for handle in handles {
            assert_eq!(
                handle.join().unwrap(),
                (Some("bossbar.list"), Some("tick.rate"), None)
            );
        }
    }

    #[test]
    fn case_folding_reuses_ascii_buffer_and_preserves_unicode_fold() {
        // The gate used to allocate a fresh lowercase `String`
        // for the command name, ids, slots and the bossbar
        // visible flag (twice there) on every dispatch, scan
        // the whole literal table for already-lowercase ASCII
        // tokens, and allocate the selector kind's lowercase.
        // ASCII folding must now reuse the token's buffer, and
        // every spelling those folds accepted must still parse
        // (or stay rejected) exactly as before, including the
        // non-ASCII Unicode fold into an ASCII id.
        for (raw, folded) in [
            ("BOSSBAR", "bossbar"),
            ("already-lower_1", "already-lower_1"),
            ("Hotbar.0", "hotbar.0"),
        ] {
            let mut token = String::from(raw);
            let (ptr, capacity) = (token.as_ptr(), token.capacity());
            lowercase_in_place(&mut token);
            assert_eq!(token, folded, "{raw}");
            assert_eq!(token.as_ptr(), ptr, "{raw}");
            assert_eq!(token.capacity(), capacity, "{raw}");
        }
        let mut kelvin = String::from("bloc\u{212A}");
        lowercase_in_place(&mut kelvin);
        assert_eq!(kelvin, "block");
        // Literal folding likewise reuses an ASCII token's
        // buffer instead of allocating a copy of the table
        // entry per uppercase literal, leaves non-literals
        // and already-lowercase literals untouched, and
        // still folds a non-ASCII spelling onto its literal.
        for (raw, folded) in [
            ("BOSSBAR", "bossbar"),
            ("NOTCHED_20", "notched_20"),
            ("bossbar", "bossbar"),
            ("Alice", "Alice"),
        ] {
            let mut token = String::from(raw);
            let (ptr, capacity) = (token.as_ptr(), token.capacity());
            super::fold_literal_in_place(&mut token);
            assert_eq!(token, folded, "{raw}");
            assert_eq!(token.as_ptr(), ptr, "{raw}");
            assert_eq!(token.capacity(), capacity, "{raw}");
        }
        let mut kelvin = String::from("tic\u{212A}");
        super::fold_literal_in_place(&mut kelvin);
        assert_eq!(kelvin, "tick");
        for (line, id) in [
            ("bossbar list", "bossbar.list"),
            ("BOSSBAR LIST", "bossbar.list"),
            ("BOSSBAR SET bar VISIBLE FALSE", "bossbar.set.visible"),
            (
                "bossbar set bar players @A[team=red] Alice",
                "bossbar.set.players",
            ),
            (
                "bossbar set bar players @INITIATOR Alice",
                "bossbar.set.players",
            ),
            ("schedule clear \u{212A}oo", "schedule.clear"),
            ("bossbar add \u{212A}bar Name", "bossbar.add"),
            (
                "item modify entity Alice HOTBAR.0 count 3",
                "item.modify",
            ),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            "bossbar set bar players @B Alice",
            "bossbar set bar visible MAYBE",
            "bossbar set bar visible \"true\"",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
    }

    #[test]
    fn selector_pairs_validate_inline_without_collecting() {
        // Pair validation used to collect every top-level
        // pair into a `Vec` before checking any of them, and
        // the bossbar tear check scanned the token twice.
        // Validating each pair as its comma is found (and
        // folding the tear check into one scan) must keep
        // every verdict: a bad pair in any position, empty
        // pairs from leading/trailing/doubled commas, and
        // commas/`=` nested in braces or quotes.
        for token in [
            "@a",
            "@a[team=red]",
            "@a[team=red,limit=1]",
            "@e[scores={k=1},name=\"a,b=c\"]",
            "@a[name=\"a\\\"b\",team=red]",
            "@a[ team = red ]",
            "@a[\"team\"=red]",
        ] {
            assert!(
                super::valid_selector_token(token, false),
                "{token}"
            );
        }
        for token in [
            "@a[bogus=1,team=red]",
            "@a[team=red,bogus=1]",
            "@a[team=red,limit=1,bogus=2]",
            "@a[,team=red]",
            "@a[team=red,]",
            "@a[team=red,,limit=1]",
            "@a[team=]",
            "@a[team]",
            "@a[scores={k=1},bogus=2]",
            "@a[name=\"a,b\",bogus=2]",
            "@a[TEAM=red]",
        ] {
            assert!(
                !super::valid_selector_token(token, false),
                "{token}"
            );
        }
        // The one-scan tear check: whitespace tears even
        // escaped inside quotes, an unescaped quoted comma
        // tears, an escaped quoted comma does not.
        assert!(super::selector_value_tears("@a[name=\"a b\"]"));
        assert!(super::selector_value_tears("@a[name=\"a\\ b\"]"));
        assert!(super::selector_value_tears("@a[ team=red ]"));
        assert!(super::selector_value_tears("@a[name=\"a,b\"]"));
        assert!(!super::selector_value_tears("@a[name=\"a\\,b\"]"));
        assert!(!super::selector_value_tears("@a[team=red,limit=1]"));
        // Same verdicts through the production gate.
        assert_eq!(
            super::command_id(
                "bossbar set bar players @a[team=red,limit=1] Alice"
            ),
            Some("bossbar.set.players")
        );
        assert_eq!(
            super::command_id(
                "bossbar set bar players @a[team=red,bogus=1] Alice"
            ),
            None
        );
        assert_eq!(
            super::command_id(
                "item modify entity @e[scores={k=1},team=red] hotbar.0 count 3"
            ),
            Some("item.modify")
        );
    }

    #[test]
    fn gate_allocations_reuse_buffers_and_seed_only_the_item() {
        // Three per-dispatch allocations are gone: the
        // namespaced command name no longer lowercases the
        // namespace and copies the bare name, bossbar
        // `value`/`max` no longer copies its token to strip
        // a `+`, and the item-registry seed no longer copies
        // every `:`-carrying token. Every verdict must stay:
        // known namespaces in any case (Kelvin-sign fold
        // included), unknown/double/empty namespaces
        // rejected, `+` counts accepted only as `+<digits>`,
        // and the item argument seeded at its entity/block
        // position whether or not other tokens carry a `:`.
        for (line, id) in [
            ("minecraft:bossbar list", "bossbar.list"),
            ("MINECRAFT:BOSSBAR LIST", "bossbar.list"),
            ("bukkit:tick query", "tick.query"),
            ("paper:reload", "reload"),
            ("spigot:datapack", "datapack.list"),
            ("bu\u{212A}kit:bossbar list", "bossbar.list"),
            ("bossbar set bar value +5", "bossbar.set.value"),
            ("bossbar set bar max +10", "bossbar.set.max"),
            ("bossbar set bar value 5", "bossbar.set.value"),
            (
                "item replace entity Alice hotbar.0 with minecraft:stone",
                "item",
            ),
            ("item replace Alice hotbar.0 stone 3", "item"),
            (
                "item replace block 0 64 0 hotbar.0 with minecraft:stone 3",
                "item",
            ),
            (
                "item replace entity @a[name=\"a:b\"] hotbar.0 with minecraft:stone",
                "item",
            ),
            (
                "item modify entity Alice hotbar.0 minecraft:apply_bonus",
                "item.modify",
            ),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            "foo:bossbar list",
            "a:b:bossbar list",
            ":bossbar list",
            "minecraft:",
            "minecraft: bossbar list",
            "bossbar set bar value +",
            "bossbar set bar value ++5",
            "bossbar set bar value +5a",
            "bossbar set bar max +-5",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
        // The `+` strip reuses the token's buffer, and only
        // the exact `+<digits>` spelling is rewritten.
        for (raw, stripped) in [
            ("+5", "5"),
            ("5", "5"),
            ("+", "+"),
            ("++5", "++5"),
            ("+5a", "+5a"),
            ("+-5", "+-5"),
        ] {
            let mut token = String::from(raw);
            let (ptr, capacity) = (token.as_ptr(), token.capacity());
            strip_plus_int_in_place(&mut token);
            assert_eq!(token, stripped, "{raw}");
            assert_eq!(token.as_ptr(), ptr, "{raw}");
            assert_eq!(token.capacity(), capacity, "{raw}");
        }
    }

    #[test]
    fn gate_lookups_binary_search_and_wrap_names_in_one_pass() {
        // Selector keys and slot names were linearly scanned
        // per pair/dispatch, ASCII player names went through
        // the Unicode alphanumeric table, the bare `/random`
        // count was parsed twice, the replace item head was
        // copied three times to fold/prefix it, and a plain
        // bossbar name was joined and `replace`d twice before
        // formatting. The binary searches, byte check, single
        // parse, in-place fold and one-pass wrap must keep
        // every verdict, table edges included.
        assert!(SELECTOR_KEYS.is_sorted());
        for token in [
            "@a[advancements={a=true}]",
            "@a[z=1,x_rotation=0]",
            "@a[hasitem={item=stone},family=player]",
            "@a[c=1,rym=2]",
        ] {
            assert!(
                super::valid_selector_token(token, false),
                "{token}"
            );
        }
        for token in ["@a[advancement=1]", "@a[zz=1]", "@a[hasitems=1]"] {
            assert!(
                !super::valid_selector_token(token, false),
                "{token}"
            );
        }
        assert!(slot_names().is_sorted_by(|a, b| {
            cmp_ascii_folded(a, b) != std::cmp::Ordering::Greater
        }));
        for name in ["Alice_1-x.y", "Zuri", "Jos\u{e9}"] {
            assert!(super::valid_name_token(name), "{name}");
        }
        for name in ["", "a b", "a@b", "a/b", "a:b"] {
            assert!(!super::valid_name_token(name), "{name}");
        }
        let mut tokens: Vec<String> = [
            "bossbar", "add", "bar", "My", "\"Boss\"", "\\",
            "Fight",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        plain_name_to_component(&mut tokens, 3);
        assert_eq!(
            tokens,
            [
                "bossbar",
                "add",
                "bar",
                "{text:\"My \\\"Boss\\\" \\\\ Fight\"}",
            ]
        );
        for (line, id) in [
            ("random value 6", "random.value"),
            ("random roll +6", "random.roll"),
            ("random value 1..6", "random.value"),
            ("random value 3000000000", "random.value"),
            ("item replace Alice hotbar.0 STONE 3", "item"),
            (
                "item replace entity Alice hotbar.0 with Minecraft:Stone 3",
                "item",
            ),
            (
                "item replace Alice hotbar.0 sto\u{212A}e 3",
                "item",
            ),
            (
                "item modify entity Alice CONTAINER.* count 3",
                "item.modify",
            ),
            ("bossbar add bar My \"Boss\" Fight", "bossbar.add"),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            "random value 0",
            "random value -3",
            "random roll 6..1x",
            "item modify entity Alice container.99x count 3",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
    }

    #[test]
    fn identifier_shape_check_borrows_the_common_spelling() {
        // The three early-return gates used to lowercase the
        // typed id and build its canonical `namespace:path`
        // string only to ask `is_some()`. The borrowed check
        // must keep that verdict on every spelling: bare and
        // namespaced, typed case, the Unicode fold into an
        // ASCII id, and every refusal (empty path included —
        // the borrowed owner parse alone accepts `""`).
        for token in [
            "bar",
            "a:b",
            ":bar",
            "foo/bar",
            "BAD_SEQ",
            "Foo/Bar",
            "\u{212A}oo",
            "a:b:c",
            "..:x",
            "a/b:c",
            "a:",
            ":",
            "",
            "BAD!!",
            "\u{e9}",
            "a b",
        ] {
            assert_eq!(
                identifier_shape_ok(token),
                horizon_client_core::identifier::parse_identifier(
                    &token.to_lowercase()
                )
                .is_some(),
                "{token:?}"
            );
        }
        // Same verdicts through the three gates that use it.
        for (line, id) in [
            (
                "bossbar set bar players Alice",
                "bossbar.set.players",
            ),
            (
                "bossbar set MyBar players Alice",
                "bossbar.set.players",
            ),
            ("random roll 9999999999 seq", "random.roll"),
            ("random roll 9999999999 BAD_SEQ", "random.roll"),
            (
                "random roll 9999999999 \u{212A}oo",
                "random.roll",
            ),
            (
                "item modify entity Alice hotbar.0 apply_bonus",
                "item.modify",
            ),
            (
                "item modify entity Alice hotbar.0 apply_\u{212A}",
                "item.modify",
            ),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            "bossbar set BAD!! players Alice",
            "bossbar set a: players Alice",
            "random roll 9999999999 BAD!!",
            "random roll 9999999999 a:",
            "item modify entity Alice hotbar.0 bogus!!",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
    }

    #[test]
    fn literal_fold_binary_searches_the_sorted_table() {
        // The fold used to linearly scan all 68 literals with
        // `eq_ignore_ascii_case` for every uppercase token (and
        // `contains` for a non-ASCII token's lowercase). The
        // table is sorted now and binary-searched, so every
        // literal must still fold from any ASCII case, an
        // already-lowercase spelling must need no rewrite, and
        // near misses must stay unfolded — table edges and the
        // lexicographic `notched_10` < `notched_6` ordering
        // included. Booleans stay absent on purpose (see the
        // table doc), so `TRUE` must not fold here.
        assert!(LITERALS.is_sorted());
        for literal in LITERALS {
            assert_eq!(
                folded_literal(&literal.to_uppercase()),
                Some(*literal),
                "{literal}"
            );
            assert_eq!(folded_literal(literal), None, "{literal}");
        }
        assert_eq!(folded_literal("BossBar"), Some("bossbar"));
        assert_eq!(folded_literal("NOTCHED_6"), Some("notched_6"));
        assert_eq!(folded_literal("bloc\u{212A}"), Some("block"));
        for token in [
            "", "tickx", "tic", "bossbars", "notched_7", "blu",
            "true", "TRUE", "false", "FALSE", "Alice", "a:b",
        ] {
            assert_eq!(folded_literal(token), None, "{token}");
        }
        // Same verdicts through the production gate, colour and
        // style literals at the table's edges included.
        for (line, id) in [
            ("BOSSBAR SET bar COLOR YELLOW", "bossbar.set.color"),
            ("BOSSBAR SET bar STYLE NOTCHED_6", "bossbar.set.style"),
            (
                "BOSSBAR SET bar STYLE NOTCHED_20",
                "bossbar.set.style",
            ),
            ("ITEM REPLACE Alice hotbar.0 stone 3", "item"),
            ("DATAPACK LIST", "datapack.list"),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            "bossbar set bar color ORANGE",
            "bossbar set bar style NOTCHED_7",
            "random reset * 5 TRUE FALSE",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
    }
}
