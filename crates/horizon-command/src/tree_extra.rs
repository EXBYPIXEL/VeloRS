//! Commands of the hosted game rather than the world: `/dialog`, `/kick`,
//! `/posteffect`, `/fetchprofile`, `/spectate`, `/publish`, `/unpublish`,
//! `/waypoint`, `/debug`, `/jfr` and `/test`; on a dedicated server only,
//! `/op`, `/deop`, `/ban`, `/ban-ip`, `/banlist`, `/pardon`, `/pardon-ip`,
//! `/setidletimeout`, `/transfer` and `/whitelist`.
//!
//! Bedrock status (honest, not a PASS claim): the Bedrock production
//! dispatcher in `src/commands.rs` gates these commands of this
//! tree that have a Bedrock handler through [`bedrock_command_id`]
//! — kick,
//! spectate, publish, debug, jfr (and its Bedrock alias perf), ban,
//! ban-ip, banlist, op, deop, pardon, pardon-ip, save-all, save-off,
//! save-on, stop, setidletimeout, transfer, whitelist (and its
//! Bedrock alias allowlist), tps, mspt and Horizon's supervised
//! dedicated `/restart` (its session-tree registration stays
//! supervised-only in `vanilla.rs`; only its Bedrock syntax is
//! owned here, replacing the dispatcher's local arity check).
//! A line this tree
//! does not parse to the matching executable id is rejected with a
//! usage error before the local semantic handlers run, and the
//! handlers' duplicate shape validation (arity/action/range checks)
//! was deleted in the same change, so this tree is the single owner
//! of those commands' syntax (target-selector internals and the raw
//! kick/ban reason text stay owned by the Bedrock resolver/handlers,
//! gated here by placeholder — see [`bedrock_command_id`]; the
//! tree is built once and cached, not rebuilt per dispatch); the
//! local handlers keep only semantics
//! (target resolution and the resulting effects), and
//! AvailableCommands still comes from the local Bedrock table.
//! `/unpublish` has since gained a Bedrock handler (the same
//! dedicated-role refusal as `/publish`, advertised in
//! AvailableCommands), so [`bedrock_command_id`] now gates it too;
//! the production dispatcher's name list in `src/commands.rs` does
//! not include it yet and its handler still carries a local arity
//! check, so the integrator must add the name there and delete
//! that duplicate before this tree is its single syntax owner in
//! production. The remaining nodes (dialog, posteffect,
//! fetchprofile, waypoint, test, and `debug function`) have no
//! Bedrock handler and are not dispatched in production.
//! Build/tests on a snapshot,
//! supervisor confirmation and phone verification are still owed
//! before any PASS claim.
//!
//! Visibility audit (grep over `src/` and `crates/`): this module
//! has no vendored-only `pub` surface left to demote. Its sole
//! `pub` item, [`bedrock_command_id`], has the production caller
//! above in `src/commands.rs`, so demoting it would break that
//! dispatch. The three tree builders (`register`,
//! `register_dedicated`, `register_horizon_dedicated`) are
//! already `pub(crate)` and have non-test crate-internal callers
//! in `vanilla.rs` (plus the internal `command_id` gate), so
//! they cannot go private either; everything else in this file
//! is private. The un-dispatched Java nodes named above are
//! therefore reachable only through those crate-internal trees
//! and the gated production entry point, not through any wider
//! public surface of this module.
use std::borrow::Cow;

use super::{
    Dispatcher, Suggests,
    args::ArgType,
    vanilla::{ENTITY, GAMEMASTERS, PLAYER, PLAYERS},
};

const ADMINS: u8 = 3;
const OWNERS: u8 = 4;

/// The gate tree and its parse registries, built once: this gate
/// runs on every production dispatch of these commands, so
/// rebuilding the whole tree per call was pure overhead — and so
/// was building a fresh `Registries::default()` (dozens of empty
/// collections) beside the cached tree on every call. Both are
/// immutable after registration and `parse` only reads them
/// (`&Dispatcher`, `&Registries`), so one shared pair serves
/// every dispatch; pairing them in a single `OnceLock` also
/// keeps it to one initialisation check per call.
fn gate_tree() -> &'static (Dispatcher, super::args::Registries) {
    static GATE: std::sync::OnceLock<(Dispatcher, super::args::Registries)> =
        std::sync::OnceLock::new();
    GATE.get_or_init(|| {
        let mut d = Dispatcher::new();
        register(&mut d, 0);
        register_dedicated(&mut d, 0);
        register_horizon_dedicated(&mut d, 0);
        // Horizon's supervised dedicated `/restart`: no arguments,
        // the same permission level as `/stop`. Registered only in
        // this gate tree, not in `register_horizon_dedicated`, so
        // the Java session tree keeps it supervised-only
        // (`vanilla::supervised_commands`) and never duplicates the
        // literal when both apply.
        let restart = d.literal(0, "restart");
        d.requires(restart, OWNERS);
        d.executes(restart, "restart");
        let reg = super::args::Registries {
            permission: 4,
            ..super::args::Registries::default()
        };
        (d, reg)
    })
}

/// Parse a command line (with or without a leading `/`, and with an
/// optional `minecraft:`-style namespace on the command name) against
/// this tree alone (hosted + dedicated + Horizon dedicated nodes) and
/// return its executable command id, or `None` when the line is not a
/// syntactically valid invocation of one of these commands.
/// Permission is already enforced by the Bedrock dispatcher, so the
/// parse runs at owner level.
fn command_id(line: &str) -> Option<&'static str> {
    let line = line.trim().trim_start_matches('/').trim_start();
    // Strip a namespace prefix on the command name only. Only the
    // namespaces the production dispatcher accepts (it lower-cases
    // the name before checking, so the match is case-insensitive)
    // strip, as in the tree_misc/tree_world/tree_data gates: any
    // other `ns:name` (`foo:stop`, `!!!:stop`) is an unknown
    // command there, so this gate must not widen it into the tree.
    // One namespace only: `a:b:kick` and `:kick` are not
    // namespaced command names either.
    // Case-insensitive compare, not a lower-cased copy: the known
    // names are ASCII, so this judges exactly the same namespaces
    // without allocating one `String` per namespaced line.
    let known_namespace = |namespace: &str| {
        ["bukkit", "minecraft", "paper", "spigot"]
            .iter()
            .any(|known| namespace.eq_ignore_ascii_case(known))
    };
    let line = match line.split_once(char::is_whitespace) {
        Some((name, rest)) => match name.split_once(':') {
            Some((namespace, bare))
                if known_namespace(namespace) && !bare.is_empty() && !bare.contains(':') =>
            {
                return command_id(&format!("{bare} {rest}"))
            }
            Some(_) => return None,
            None => line,
        },
        None => match line.split_once(':') {
            Some((namespace, bare))
                if known_namespace(namespace) && !bare.is_empty() && !bare.contains(':') =>
            {
                return command_id(bare)
            }
            Some(_) => return None,
            None => line,
        },
    };
    let (d, reg) = gate_tree();
    d.parse(line, reg).executable().ok().map(|(_, id)| id)
}

/// The commands [`bedrock_command_id`] gates in production: every
/// node of this tree that has a Bedrock handler, plus the Bedrock
/// aliases `/perf` (for `/jfr`) and `/allowlist` (for `/whitelist`).
/// The remaining nodes (dialog, posteffect, fetchprofile,
/// waypoint, test) have no Bedrock handler, so the gate
/// returns `None` for them instead of letting a parse of the Java
/// tree be mistaken for a dispatched Bedrock command; they stay
/// reachable only through the internal `command_id` tree parse.
const BEDROCK_GATED: &[&str] = &[
    "kick",
    "spectate",
    "publish",
    "unpublish",
    "debug",
    "jfr",
    "perf",
    "ban",
    "ban-ip",
    "banlist",
    "op",
    "deop",
    "pardon",
    "pardon-ip",
    "save-all",
    "save-off",
    "save-on",
    "stop",
    "setidletimeout",
    "transfer",
    "whitelist",
    "allowlist",
    "tps",
    "mspt",
    "restart",
];

/// The production gate `src/commands.rs` dispatches through: like
/// the internal `command_id` parse, harmonised to the Bedrock
/// forms of these commands.
/// Only [`BEDROCK_GATED`] names gate; anything else is `None`.
/// Bedrock literals are case-insensitive, so the gate lower-cases
/// the command name and the one literal/boolean token the tree
/// reads in exact lower-case (semantics still see the original
/// arguments); name, address, host and target tokens are parsed
/// as typed, since their placeholders and `GameProfile`/`Word`/
/// `Str` arguments accept any case.
/// Bedrock-only shapes the Java tree does not have: bare `/debug`,
/// `/jfr` and its Bedrock alias `/perf`, and their `report` action
/// (tick-stat queries; there is no profiling session),
/// `/transfer <host> <player>` with the port
/// omitted (default 19132), and IPv6 literals for ban-ip/pardon-ip/
/// transfer (the Java `Word`/`Str` arguments cannot read `:`), which
/// are validated as IP addresses here and parsed via a placeholder.
/// A ban-ip player name holding an internal apostrophe (`O'Brien`)
/// is placeholdered the same way: the handler resolves an online
/// name to its IP, but the Java `Word` argument cannot read the
/// apostrophe, so it was a usage error here while op/ban/whitelist
/// (whose `GameProfile` reads to the next space) gated the same
/// name. Pardon-ip takes an address only, so it gets no such
/// placeholder, and an edge apostrophe stays rejected above.
/// Bedrock-narrower shapes: `/spectate` takes at most one target and
/// `/debug function` is not dispatched, so both are rejected here
/// even though the Java tree parses them. The Bedrock name-only
/// commands (op, deop, ban, pardon, ban-ip, pardon-ip and whitelist
/// add/remove) take a player name or address, not a selector: the
/// Java `GameProfile`/`Word` arguments would parse `@a`, but the
/// Bedrock handlers store the token verbatim, so a selector is
/// rejected here instead of being recorded as a literal name.
/// (kick, spectate and transfer do resolve selectors.) A quoted
/// token (the Bedrock tokeniser keeps the quotes, and a quoted
/// player name may contain spaces) is parsed through a placeholder
/// word, like an IPv6 literal, but only for the commands whose
/// handlers resolve the token or fail honestly on it (kick,
/// spectate, and transfer's player): the name-only commands
/// (op, deop, ban, pardon, ban-ip, pardon-ip, whitelist
/// add/remove) and transfer's hostname store or send the token
/// verbatim without unquoting, so a quoted name/address there is
/// rejected outright — a single-word quoted name (`op "John"`)
/// would otherwise parse as a `GameProfile` and record the quotes
/// as part of the name until the integrator unquotes in those
/// handlers. The same verbatim leak in its other spellings is
/// rejected too: a single-quoted name/address (`op 'John'`,
/// `transfer 'example.com'` — Java's `Str` hostname argument
/// reads that as a quoted string), a name with an unbalanced
/// edge apostrophe (`op 'John`, `op John'`), and a name holding
/// a stray double quote (`op "John`), which `GameProfile`'s
/// read-to-space also passes through; an internal apostrophe
/// (`op O'Brien`) is name content, not quoting, and still gates.
/// The placeholder is only substituted in a name
/// position (kick/spectate's target, transfer's player), so
/// quoted literals, numbers and booleans are still rejected —
/// including publish's boolean, whose Java `Bool` reader accepts
/// a quoted string (`publish "true"`, `publish 'true'`) where a
/// Bedrock boolean token is the bare word only —
/// including a quoted port in transfer's port-or-player slot
/// (`transfer host "70000"` is not a player on the default
/// port), a quoted numeric token in its explicit player slot
/// (the unquoted numeric player is rejected there too), and a
/// quoted selector (`kick "@a"` is a name, not a
/// selector, and no handler resolves it).
/// A target token (kick/spectate's target, transfer's player) is
/// parsed through the `@s` placeholder, the same split
/// `vanilla::bedrock_command_id` and the tree_world/tree_data gates
/// use: selector internals are owned by the Bedrock resolver, so
/// Bedrock-only options (`family=`, `hasitem=`, `c=`, `r=`, `m=`,
/// `l=`/`lm=`, ...), `@initiator`, a multi-match selector in
/// spectate's single-target slot (the handler enforces singleness
/// on the matches), and plain names Java's entity argument rejects
/// (over its 16-unit cap, or holding characters its unquoted
/// string refuses) must not be rejected by the Java tree. Only the
/// shape around the token is gated here: an unknown selector kind
/// (`@foo`, `@sfoo`) or unbalanced/mismatched selector brackets
/// are rejected, never widened to `@s`. The kick/ban/ban-ip reason
/// is likewise raw Bedrock text (the handlers join it verbatim),
/// so it is gated as one placeholder token: Java's `Message`
/// 256-unit cap and selector interpolation do not apply to it.
pub fn bedrock_command_id(name: &str, args: &[String]) -> Option<&'static str> {
    // Borrowed when the name is already lower-case (the common
    // dispatch), copied only when it actually holds an upper-case
    // letter: `to_ascii_lowercase` allocated on every call.
    let name_lower = ascii_lower_cow(name);
    if !BEDROCK_GATED.contains(&name_lower.as_ref()) {
        return None;
    }
    // Bedrock aliases: /perf is the same command as /jfr here and
    // /allowlist the same store/handler as /whitelist, so this
    // tree owns their shapes too (no local arity check, and the
    // dispatcher need not rewrite the name before calling).
    let name = match name_lower.as_ref() {
        "perf" => "jfr",
        "allowlist" => "whitelist",
        other => other,
    };
    // Every gated shape is bounded except the raw kick/ban/ban-ip
    // reason, so an excess argument is a usage error whatever it
    // holds. Reject it before the scans and copies below: a line
    // with thousands of extra tokens otherwise paid a whitespace
    // scan, a lower-cased copy and a joined gate line for every
    // one of them before the tree rejected the first extra token.
    let max_args = match name {
        "kick" | "ban" | "ban-ip" => None,
        "publish" | "whitelist" => Some(2),
        "transfer" => Some(3),
        "spectate" | "debug" | "jfr" | "banlist" | "save-all" | "op" | "deop" | "pardon"
        | "pardon-ip" | "setidletimeout" => Some(1),
        _ => Some(0),
    };
    if max_args.is_some_and(|max| args.len() > max) {
        return None;
    }
    // The zero-argument commands are fully decided by the arity
    // cap above: an argument has already been rejected, and there
    // is no token left to judge, so the tree parse below could
    // only return the literal's own id — after allocating the
    // parse results, a copy of the input line and the parse
    // contexts on every `/tps`, `/stop` and the like. Return that
    // id directly, as the bare `/debug`/`/jfr` forms already do
    // below; the test suite pins each id against the tree parse
    // (`command_id`) so this table cannot drift from the tree.
    match name {
        "mspt" => return Some("mspt"),
        "restart" => return Some("restart"),
        "save-off" => return Some("save-off"),
        "save-on" => return Some("save-on"),
        "stop" => return Some("stop"),
        "tps" => return Some("tps"),
        "unpublish" => return Some("unpublish"),
        _ => {}
    }
    // The gate re-joins tokenised args into a line, so one arg
    // holding whitespace would otherwise smuggle extra tokens past
    // the tree (e.g. a single `add Carol` arg parsing as
    // whitelist add + name while the handler takes the whole arg
    // as the action and hits its unreachable arm, or a single
    // `example.com 19132` host arg parsing as host + port while
    // the handler sends the whole string as the address), and an
    // empty arg would parse as a present-but-empty token or be
    // masked by a placeholder. Reject both, except whitespace
    // where it is the content: a target token (quoted name or
    // selector, gated by placeholder below) and the raw
    // kick/ban/ban-ip reason text. A plain unquoted target arg
    // holding whitespace (`John Doe` as one arg) is not content:
    // the Bedrock tokeniser only ever produces that shape quoted,
    // and re-joining it would parse as target + reason (kick) or
    // target + extra token while the handler resolves the whole
    // arg as one name, so it is rejected like any other smuggled
    // token.
    let quoted = |t: &str| t.len() >= 2 && t.starts_with('"') && t.ends_with('"');
    let target_content = |t: &str| quoted(t) || t.starts_with('@');
    for (index, arg) in args.iter().enumerate() {
        if arg.is_empty() {
            return None;
        }
        let content = match name {
            // Target, then raw reason text.
            "kick" => index >= 1 || target_content(arg),
            "spectate" => index == 0 && target_content(arg),
            "transfer" => (index == 1 || index == 2) && target_content(arg),
            // Raw reason text.
            "ban" | "ban-ip" => index >= 1,
            _ => false,
        };
        if !content && arg.chars().any(char::is_whitespace) {
            return None;
        }
    }
    // The raw reason is gated as one placeholder token below, so
    // only the target/address token of kick/ban/ban-ip is kept at
    // all: copying every reason token first made an
    // arbitrarily long reason pay one allocation per token (plus
    // the copy itself) for text the gate then threw away. The
    // loop above has already judged every reason token (an empty
    // one is still rejected there); all that remains for the
    // tree shape is whether a reason is present at all.
    // Only the first token of publish/debug/jfr/banlist/save-all/
    // whitelist is a literal or boolean the tree reads in exact
    // lower-case, so only that token is lower-cased (borrowed
    // when already lower-case). Every other token is borrowed as
    // typed: the placeholders below replace a target, quoted
    // name, IPv6 literal and reason wholesale, `GameProfile`/
    // `Word`/`Str` accept upper-case letters, and a numeric token
    // has no case to lower. Lower-casing them all made a
    // capitalised player name, host or selector (`Alice`,
    // `EXAMPLE.COM`, `@A[...]`) pay a heap copy on every dispatch
    // for text the gate then discarded or parsed
    // case-insensitively anyway; the selector kind is therefore
    // judged case-insensitively in `target_placeholder`, so
    // `@A`/`@INITIATOR` keep gating exactly as the lower-cased
    // copy did.
    // The tokens themselves live in an inline array, not a `Vec`:
    // the arity cap above bounds every gated shape to at most
    // three tokens (the raw-reason commands collapse to target +
    // placeholder, and transfer's inserted default port is the
    // third token), so a heap allocation for the token list on
    // every dispatch with arguments was pure overhead. Only the
    // first `gate_len` slots are live; the rest stay empty.
    let mut gate_args: [Cow<'_, str>; 3] =
        [Cow::Borrowed(""), Cow::Borrowed(""), Cow::Borrowed("")];
    let mut gate_len = 0usize;
    let lower_first = matches!(
        name,
        "publish" | "debug" | "jfr" | "banlist" | "save-all" | "whitelist"
    );
    if matches!(name, "kick" | "ban" | "ban-ip") {
        if let Some(first) = args.first() {
            gate_args[0] = Cow::Borrowed(first);
            gate_len = 1;
            if args.len() > 1 {
                gate_args[1] = "reason".into();
                gate_len = 2;
            }
        }
    } else {
        for (index, arg) in args.iter().enumerate() {
            gate_args[gate_len] = if index == 0 && lower_first {
                ascii_lower_cow(arg)
            } else {
                Cow::Borrowed(arg)
            };
            gate_len += 1;
        }
    }
    let gate = &gate_args[..gate_len];
    // Name-only Bedrock commands: no selector targets (see above).
    let name_token = match name {
        "op" | "deop" | "ban" | "pardon" | "ban-ip" | "pardon-ip" => gate.first(),
        "whitelist" if matches!(gate.first().map(|t| t.as_ref()), Some("add" | "remove")) => {
            gate.get(1)
        }
        _ => None,
    };
    // A single-quoted token is the other quoted-string spelling
    // Java's `Str`/`Bool` readers accept; `GameProfile` passes it
    // through raw. An internal apostrophe is not quoting.
    let single_quoted = |t: &str| t.len() >= 2 && t.starts_with('\'') && t.ends_with('\'');
    // Verbatim name/address token: no selector, no quotes (the
    // handlers do not unquote; see above), and never empty. A
    // double quote anywhere in the token is tokeniser syntax,
    // never name content, so even an unbalanced one (`"John`)
    // is rejected instead of recorded. An apostrophe at either
    // edge is quoting syntax too, balanced (`'John'`) or not
    // (`'John`, `John'`); only an internal one (`O'Brien`) is
    // name content. `GameProfile`'s read-to-space passed the
    // unbalanced edge forms through to be stored verbatim.
    if name_token.is_some_and(|t| {
        t.is_empty()
            || t.starts_with('@')
            || t.contains('"')
            || t.starts_with('\'')
            || t.ends_with('\'')
    }) {
        return None;
    }
    // Transfer's hostname is sent verbatim in the Transfer packet.
    if name == "transfer"
        && gate
            .first()
            .is_some_and(|t| t.is_empty() || quoted(t) || single_quoted(t))
    {
        return None;
    }
    // Publish's allowCommands boolean: Brigadier's reader accepts
    // a quoted string, a Bedrock boolean token is the bare word.
    if name == "publish"
        && gate
            .first()
            .is_some_and(|t| quoted(t) || single_quoted(t))
    {
        return None;
    }
    // Literal-only shapes are fully decided by the checks above
    // (arity cap, empty/whitespace rejection, the first token
    // lower-cased where the tree reads a literal), exactly as
    // the zero-argument commands and bare `/debug`/`/jfr` already
    // are: the tree parse below could only return the literal's
    // own id, after allocating the parse results, a copy of the
    // input line and the parse contexts, and building the gate
    // line first. Return that id directly; the test suite pins
    // each id against the tree parse (`command_id`) so this
    // table cannot drift from the tree. Shapes with a real
    // argument to judge (whitelist add/remove's name, publish's
    // boolean/port, spectate's target) still fall through.
    match name {
        "debug" | "jfr" => match gate {
            [] => return Some(if name == "debug" { "debug" } else { "jfr" }),
            [action] if matches!(action.as_ref(), "report" | "start" | "stop") => {
                return Some(if name == "debug" { "debug" } else { "jfr" })
            }
            _ => return None,
        },
        "spectate" => {
            if gate.is_empty() {
                return Some("spectate");
            }
            if gate.len() > 1 {
                return None;
            }
        }
        "publish" if gate.is_empty() => return Some("publish"),
        "banlist" => {
            return match gate {
                [] => Some("banlist"),
                [action] if action.as_ref() == "ips" => Some("banlist.ips"),
                [action] if action.as_ref() == "players" => Some("banlist.players"),
                _ => None,
            }
        }
        "save-all" => {
            return match gate {
                [] => Some("save-all"),
                [action] if action.as_ref() == "flush" => Some("save-all"),
                _ => None,
            }
        }
        "whitelist" => match gate {
            [action] => match action.as_ref() {
                "on" => return Some("whitelist.on"),
                "off" => return Some("whitelist.off"),
                "list" => return Some("whitelist.list"),
                "reload" => return Some("whitelist.reload"),
                _ => {}
            },
            _ => {}
        },
        _ => {}
    }
    // Setidletimeout's one numeric token is fully decided the
    // same way once the handler's own parser reads it: the
    // canonicalisation below would rewrite the token to the
    // value's decimal spelling and the tree node
    // (`Integer { min: 0, max: i32::MAX }`) would accept exactly
    // the values in that range, after building the gate line and
    // running the tree parse (line, parse results, an input-line
    // copy and parse contexts allocated per dispatch) only to
    // return that verdict. Return it directly; the arity cap,
    // and the empty/whitespace rejection above, have already
    // decided every other shape. A token the handler parser
    // does not read (non-numeric, or past `i64`) falls through
    // to the canonicalisation and tree parse below unchanged,
    // so its judgement is exactly the old one; the test suite
    // pins the range verdict against the tree parse
    // (`command_id`) so this cannot drift from the tree.
    if name == "setidletimeout" {
        match gate {
            [] => return None,
            [minutes] => {
                if let Some(value) = horizon_core::text::parse_java_long(minutes.as_ref()) {
                    return (0..=i64::from(i32::MAX))
                        .contains(&value)
                        .then_some("setidletimeout");
                }
            }
            _ => {}
        }
    }
    // A fully quoted name may contain spaces the join below would
    // split into extra arguments; parse it through a placeholder,
    // but only in a name position (only where the handler does
    // not store it verbatim, above). Substituting everywhere let
    // a quoted port/selector through as a player name: transfer's
    // second slot is port-or-player, so a quoted numeric token
    // there is a quoted port (and in the explicit player slot it
    // is the numeric player the unquoted check below rejects),
    // and a quoted `@…` token anywhere is
    // a literal name no handler resolves, not a selector.
    let name_positions: &[usize] = match name {
        "kick" | "spectate" => &[0],
        "transfer" => &[1, 2],
        _ => &[],
    };
    for (i, arg) in gate_args[..gate_len].iter_mut().enumerate() {
        if !name_positions.contains(&i) || !quoted(arg) {
            continue;
        }
        let inner = &arg[1..arg.len() - 1];
        if inner.trim().is_empty()
            || inner.starts_with('@')
            || inner.contains('"')
            || (name == "transfer" && numeric_token(inner))
        {
            return None;
        }
        *arg = "quoted".into();
    }
    // A Java-spelled integer in a numeric slot is canonicalised
    // for the gate copy only (the same split the tree_misc gate
    // uses): the handlers parse these slots through Java parsers
    // that accept a leading `+` and BMP decimal digits
    // (`parse_java_long` for setidletimeout, `bedrock_u16`'s
    // Java-int fallback for the publish/transfer ports), while
    // Brigadier's number reader reads only `[0-9.-]` — so
    // `setidletimeout ٥` and `transfer example.com ١٩١٣٢ Alice`
    // were usage errors here though the handlers accept them,
    // and a BMP out-of-range transfer port (`٧٠٠٠٠`) was
    // misread as a player name instead of a usage error. Range
    // is still judged by the tree / port logic on the canonical
    // token, so `+70000`, transfer `+0` and a setidletimeout past
    // the tree's `i32` bound stay usage errors; a non-numeric
    // player/name token does not parse and is untouched.
    let numeric_at: &[usize] = match name {
        "setidletimeout" => &[0],
        "publish" | "transfer" => &[1],
        _ => &[],
    };
    for &i in numeric_at {
        if let Some(arg) = gate_args[..gate_len].get_mut(i)
            && let Some(value) = horizon_core::text::parse_java_long(arg)
        {
            *arg = value.to_string().into();
        }
    }
    match name {
        // An IPv6 literal is a valid Bedrock address but unreadable
        // by the Java word argument; validate it, then parse the
        // rest of the line through a placeholder address.
        "ban-ip" | "pardon-ip" | "transfer" => {
            if let Some(first) = gate_args[..gate_len].first_mut() {
                if first.contains(':') {
                    first.parse::<std::net::IpAddr>().ok()?;
                    *first = "127.0.0.1".into();
                } else if name == "ban-ip" && first.contains('\'') {
                    // An online player name the handler resolves
                    // to an IP (see above). The verbatim-token
                    // check has already rejected an edge
                    // apostrophe, so any apostrophe left is
                    // internal name content the Java `Word`
                    // argument cannot read; parse the shape
                    // through a placeholder word instead.
                    *first = "name".into();
                }
            }
        }
        _ => {}
    }
    if name == "transfer" {
        // `/transfer <host> <player>`: insert the default port so the
        // tree shape applies. A purely numeric player token is a
        // second port, not a player.
        // A numeric token in port position is a port, not a
        // player: an out-of-range one is a usage error, not a
        // player named e.g. "70000" on the default port. The
        // numeric test must not be `parse::<u16>` alone: that
        // let a signed token ("-5", canonicalised above but
        // not all-digit) through as a player, and in the
        // explicit player slot it rejected "25565" while
        // accepting "70000", "-5" and BMP-digit spellings
        // (that slot is not canonicalised above).
        // The verdict is decided before the array is mutated, so
        // the player token can be shifted into the third slot
        // without holding a borrow of it.
        enum TransferShape {
            Keep,
            InsertDefaultPort,
            Reject,
        }
        let shape = match &gate_args[..gate_len] {
            [_, port] if numeric_token(port) && port.parse::<u16>().is_err() => {
                TransferShape::Reject
            }
            [_, player] if player.parse::<u16>().is_err() => {
                TransferShape::InsertDefaultPort
            }
            [_, _, player] if numeric_token(player) => TransferShape::Reject,
            _ => TransferShape::Keep,
        };
        match shape {
            TransferShape::Keep => {}
            TransferShape::Reject => return None,
            TransferShape::InsertDefaultPort => {
                gate_args[2] = std::mem::replace(&mut gate_args[1], "19132".into());
                gate_len = 3;
            }
        }
    }
    // Target placeholder (see above): kick/spectate's target, and
    // transfer's player once the port logic has settled which slot
    // it is (a two-token transfer line is host+port, no player).
    let target_at = match name {
        "kick" | "spectate" if gate_len > 0 => Some(0),
        "transfer" if gate_len == 3 => Some(2),
        _ => None,
    };
    if let Some(index) = target_at {
        gate_args[index] = target_placeholder(&gate_args[index])?.into();
    }
    // Kick/spectate with a target are fully decided once the
    // placeholder above has accepted it: the gate line could
    // only be `kick @s`, `kick @s reason` or `spectate @s`
    // (the reason already collapsed to its placeholder when the
    // tokens were gathered), and each of those nodes executes
    // its own id in the tree. Building that line and running
    // the tree parse on it allocated the line, the parse
    // results, a copy of the input and the parse contexts on
    // every such dispatch only to return that id, exactly as
    // the zero-argument and literal-only shapes above already
    // avoided. Return it directly; the test suite pins each id
    // against the tree parse (`command_id`) so this cannot
    // drift from the tree. Transfer keeps the parse: its host
    // and port tokens still need the tree's judgement.
    if target_at.is_some() {
        match name {
            "kick" => return Some("kick"),
            "spectate" => return Some("spectate"),
            _ => {}
        }
    }
    // Raw reason text (see above): one placeholder token, however
    // many tokens the reason itself arrived as.
    if matches!(name, "kick" | "ban" | "ban-ip") && gate_len > 1 {
        gate_args[1] = "reason".into();
        gate_len = 2;
    }
    // Publish's valid shapes are fully decided by the checks
    // above: the boolean token was lower-cased and a quoted
    // spelling rejected, and a Java-spelled port was
    // canonicalised to its decimal spelling, so `true`/`false`
    // alone or with a port in the tree node's `0..=65535` range
    // could only parse to the `publish` id — after building the
    // gate line and running the tree parse (line, parse results,
    // an input-line copy and parse contexts allocated per
    // dispatch) only to return that id, exactly as the bare
    // `/publish` form already avoided. Return it directly; every
    // other shape falls through to the tree parse below
    // unchanged, so its judgement is exactly the old one. The
    // test suite pins each id against the tree parse
    // (`command_id`) so this cannot drift from the tree.
    if name == "publish" {
        match &gate_args[..gate_len] {
            [allow] if matches!(allow.as_ref(), "true" | "false") => {
                return Some("publish")
            }
            [allow, port]
                if matches!(allow.as_ref(), "true" | "false")
                    && port
                        .parse::<i64>()
                        .is_ok_and(|port| (0..=65535).contains(&port)) =>
            {
                return Some("publish")
            }
            _ => {}
        }
    }
    // One allocation for the gate line, sized exactly: the old
    // `format!("{name} {}", gate_args.join(" "))` allocated the
    // joined arguments and then a second string copying them,
    // on every dispatch with arguments. With no arguments the
    // name itself is the line, borrowed instead of copied.
    let line: Cow<'_, str> = if gate_len == 0 {
        Cow::Borrowed(name)
    } else {
        let capacity =
            name.len() + gate_args[..gate_len].iter().map(|arg| arg.len() + 1).sum::<usize>();
        let mut line = String::with_capacity(capacity);
        line.push_str(name);
        for arg in &gate_args[..gate_len] {
            line.push(' ');
            line.push_str(arg);
        }
        Cow::Owned(line)
    };
    command_id(&line)
}

/// The ASCII-lower-cased form of `s`, borrowed when `s` holds no
/// upper-case ASCII letter: `str::to_ascii_lowercase` copies and
/// allocates even when there is nothing to lower, and the gate
/// above runs it on the command name and the one literal/boolean
/// token of every dispatch. The byte scan is the whole cost in
/// the common already-lower-case case; a token that does hold an
/// upper-case letter pays the scan plus the same copy as before.
/// Non-ASCII letters are untouched either way, exactly as
/// `to_ascii_lowercase` leaves them.
fn ascii_lower_cow(s: &str) -> Cow<'_, str> {
    if s.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(s.to_ascii_lowercase())
    } else {
        Cow::Borrowed(s)
    }
}

/// Whether a token is purely a Java-spelled integer: an optional
/// sign and one or more decimal digits, BMP digits included, at
/// any magnitude. `parse_java_long` alone would miss a digit run
/// past `i64` (overflow is `None`, not "not a number"), so each
/// character is judged singly through `char_digit`, the same
/// `Character.digit` table `parse_java_long` reads, instead of a
/// second digit definition. Judging through `parse_java_long`
/// itself allocated a fresh `String` per character
/// (`c.to_string()`), so a long untrusted numeric token paid one
/// heap allocation per digit on this gate path; `char_digit`
/// takes the `char` directly and allocates nothing.
fn numeric_token(token: &str) -> bool {
    let digits = token
        .strip_prefix('+')
        .or_else(|| token.strip_prefix('-'))
        .unwrap_or(token);
    !digits.is_empty()
        && digits
            .chars()
            .all(|c| horizon_core::java_character::char_digit(c, 10).is_some())
}

/// The gate copy of a Bedrock target token: `@s` for a plain name
/// or a selector of a kind the production resolver knows
/// (`@a`/`@e`/`@n`/`@p`/`@r`/`@s`/`@initiator` in any case — the
/// gate no longer lower-cases the target token before this
/// placeholder, and Bedrock literals are case-insensitive —
/// options balanced
/// and consuming the whole token, quotes inside may hold brackets
/// and spaces); `None` for an empty token, an unknown selector
/// kind, or unbalanced/mismatched selector brackets, so a
/// malformed selector is rejected instead of widened to `@s`.
fn target_placeholder(token: &str) -> Option<&'static str> {
    if token.is_empty() {
        return None;
    }
    let Some(rest) = token.strip_prefix('@') else {
        return Some("@s");
    };
    let kind_len = rest
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(rest.len());
    let kind = &rest[..kind_len];
    if !["a", "e", "n", "p", "r", "s", "initiator"]
        .iter()
        .any(|known| kind.eq_ignore_ascii_case(known))
    {
        return None;
    }
    let options = &rest[kind_len..];
    if options.is_empty() {
        return Some("@s");
    }
    if !options.starts_with('[') {
        return None;
    }
    // Bracket kinds must nest properly (`hasitem={...}` inside
    // `[...]`): a bare depth count would let `@e[family=mob}`
    // close the options with `}` and widen it to `@s`. A quote
    // opens only where a string can start — including after the
    // `!` of a negated value (`name=!"a]b"`, whose `]` is name
    // content, not the options close) — so an apostrophe in an
    // unquoted value (`name=don't`) stays a word character.
    // Inline bracket stack: real selectors nest a handful deep
    // (`hasitem={...}` inside `[...]`), so the common case must
    // not heap-allocate a `Vec` on every dispatch carrying a
    // selector; only a token nested past the inline depth spills
    // to one. Depth is tracked separately, so the spill holds
    // exactly the openers past the inline array, in order, and
    // the verdicts are the old `Vec` stack's at any depth.
    const INLINE_DEPTH: usize = 16;
    let mut inline_stack = [0u8; INLINE_DEPTH];
    let mut spill: Vec<u8> = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut prev = '\0';
    for (i, c) in options.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
                prev = c;
            }
            continue;
        }
        if (c == '"' || c == '\'') && matches!(prev, '=' | ',' | '[' | '{' | ':' | '!') {
            quote = Some(c);
        } else if c == '[' || c == '{' {
            if depth < INLINE_DEPTH {
                inline_stack[depth] = c as u8;
            } else {
                spill.push(c as u8);
            }
            depth += 1;
        } else if c == ']' || c == '}' {
            let opener = if c == ']' { b'[' } else { b'{' };
            if depth == 0 {
                return None;
            }
            depth -= 1;
            // A depth still at or past the inline array after the
            // decrement means the opener being closed spilled, so
            // the spill is non-empty; the `0` fallback (never an
            // opener) keeps that a rejection, not a panic, if the
            // invariant is ever broken.
            let popped = if depth < INLINE_DEPTH {
                inline_stack[depth]
            } else {
                spill.pop().unwrap_or(0)
            };
            if popped != opener {
                return None;
            }
            if depth == 0 {
                // The options must consume the whole token.
                return (i + c.len_utf8() == options.len()).then_some("@s");
            }
        }
        if !c.is_whitespace() {
            prev = c;
        }
    }
    None
}

pub(crate) fn register(d: &mut Dispatcher, root: usize) {
    // DialogCommand
    let dialog = d.literal(root, "dialog");
    d.requires(dialog, GAMEMASTERS);
    let show = d.literal(dialog, "show");
    let t = d.argument(show, "targets", PLAYERS);
    let dl = d.argument(t, "dialog", ArgType::ResourceOrId("minecraft:dialog"));
    d.executes(dl, "dialog.show");
    let clear = d.literal(dialog, "clear");
    let t = d.argument(clear, "targets", PLAYERS);
    d.executes(t, "dialog.clear");

    // KickCommand
    let kick = d.literal(root, "kick");
    d.requires(kick, ADMINS);
    let t = d.argument(kick, "targets", PLAYERS);
    d.executes(t, "kick");
    let reason = d.argument(t, "reason", ArgType::Message);
    d.executes(reason, "kick");

    // PostEffectCommand
    let pe = d.literal(root, "posteffect");
    d.requires(pe, GAMEMASTERS);
    let add = d.literal(pe, "add");
    let t = d.argument(add, "targets", PLAYERS);
    let id = d.argument(t, "posteffect", ArgType::Id("post_effects"));
    d.executes(id, "posteffect.add");
    let clear = d.literal(pe, "clear");
    let t = d.argument(clear, "targets", PLAYERS);
    d.executes(t, "posteffect.clear");
    let list = d.literal(pe, "list");
    let t = d.argument(list, "target", PLAYER);
    d.executes(t, "posteffect.list");
    let remove = d.literal(pe, "remove");
    let t = d.argument(remove, "targets", PLAYERS);
    let id = d.argument(t, "posteffect", ArgType::Id("post_effects"));
    d.executes(id, "posteffect.remove");

    // FetchProfileCommand
    let fp = d.literal(root, "fetchprofile");
    d.requires(fp, GAMEMASTERS);
    let name = d.literal(fp, "name");
    let n = d.argument(name, "name", ArgType::Greedy);
    d.executes(n, "fetchprofile");
    let id = d.literal(fp, "id");
    let u = d.argument(id, "id", ArgType::Uuid);
    d.executes(u, "fetchprofile");
    let entity = d.literal(fp, "entity");
    let e = d.argument(entity, "entity", ENTITY);
    d.executes(e, "fetchprofile");

    // SpectateCommand
    let spectate = d.literal(root, "spectate");
    d.requires(spectate, GAMEMASTERS);
    d.executes(spectate, "spectate");
    let target = d.argument(spectate, "target", ENTITY);
    d.executes(target, "spectate");
    let player = d.argument(target, "player", PLAYER);
    d.executes(player, "spectate");

    // PublishCommand / UnpublishCommand
    let publish = d.literal(root, "publish");
    d.requires(publish, OWNERS);
    d.executes(publish, "publish");
    let allow = d.argument(publish, "allowCommands", ArgType::Bool);
    d.executes(allow, "publish");
    let port = d.argument(allow, "port", ArgType::Integer { min: 0, max: 65535 });
    d.executes(port, "publish");
    let unpublish = d.literal(root, "unpublish");
    d.requires(unpublish, OWNERS);
    d.executes(unpublish, "unpublish");

    // WaypointCommand
    let wp = d.literal(root, "waypoint");
    d.requires(wp, GAMEMASTERS);
    let list = d.literal(wp, "list");
    d.executes(list, "waypoint.list");
    let modify = d.literal(wp, "modify");
    let w = d.argument(modify, "waypoint", ENTITY);
    let color = d.literal(w, "color");
    let c = d.argument(color, "color", ArgType::TeamColor);
    d.executes(c, "waypoint.modify");
    let hex = d.literal(color, "hex");
    let h = d.argument(hex, "color", ArgType::HexColor);
    d.executes(h, "waypoint.modify");
    let reset = d.literal(color, "reset");
    d.executes(reset, "waypoint.modify");
    let style = d.literal(w, "style");
    let reset = d.literal(style, "reset");
    d.executes(reset, "waypoint.modify");
    let set = d.literal(style, "set");
    // A free identifier, not a registry entry: the style names a
    // resource-pack asset and vanilla does not check that it exists
    // (a missing one renders as missing texture), so it parses like
    // `minecraft:resource_location` to `Arg::Str`, canonicalised.
    // `Id("none")` wrongly yielded `Arg::Resource` (see network.rs).
    let st = d.argument(set, "style", ArgType::Identifier);
    d.executes(st, "waypoint.modify");

    // DebugCommand
    let debug = d.literal(root, "debug");
    d.requires(debug, ADMINS);
    for name in ["start", "stop"] {
        let l = d.literal(debug, name);
        d.executes(l, "debug");
    }
    let function = d.literal(debug, "function");
    d.requires(function, ADMINS);
    let n = d.argument(function, "name", ArgType::Function);
    d.suggests(n, super::Suggests::Functions);
    d.executes(n, "debug");

    // JfrCommand (registered when the JVM profiler is available)
    let jfr = d.literal(root, "jfr");
    d.requires(jfr, OWNERS);
    for name in ["start", "stop"] {
        let l = d.literal(jfr, name);
        d.executes(l, "jfr");
    }

    // TestCommand (release build: no export subcommands)
    let test = d.literal(root, "test");
    d.requires(test, GAMEMASTERS);
    let tests = ArgType::ResourceSelector("minecraft:test_instance");
    let int0 = ArgType::Integer {
        min: 0,
        max: i32::MAX,
    };
    let int = ArgType::Integer {
        min: i32::MIN,
        max: i32::MAX,
    };
    // numberOfTimes [untilFailed [rotationSteps [testsPerRow]]], or only
    // the first two.
    let retry = |d: &mut Dispatcher, node: usize, id: &'static str, build_info: bool| {
        let n = d.argument(node, "numberOfTimes", int0.clone());
        d.executes(n, id);
        let u = d.argument(n, "untilFailed", ArgType::Bool);
        d.executes(u, id);
        if build_info {
            let r = d.argument(u, "rotationSteps", int.clone());
            d.executes(r, id);
            let t = d.argument(r, "testsPerRow", int.clone());
            d.executes(t, id);
        }
    };
    let run = d.literal(test, "run");
    let t = d.argument(run, "tests", tests.clone());
    d.executes(t, "test.run");
    retry(d, t, "test.run", true);
    let multiple = d.literal(test, "runmultiple");
    let t = d.argument(multiple, "tests", tests.clone());
    d.executes(t, "test.run");
    let a = d.argument(t, "amount", int.clone());
    d.executes(a, "test.run");
    for name in ["runthese", "runclosest", "runthat"] {
        let l = d.literal(test, name);
        d.executes(l, "test.run.found");
        retry(d, l, "test.run.found", false);
    }
    let failed = d.literal(test, "runfailed");
    d.executes(failed, "test.run.found");
    let only = d.argument(failed, "onlyRequiredTests", ArgType::Bool);
    d.executes(only, "test.run.found");
    retry(d, only, "test.run.found", true);
    retry(d, failed, "test.run.found", true);
    let verify = d.literal(test, "verify");
    let t = d.argument(verify, "tests", tests.clone());
    d.executes(t, "test.verify");
    let locate = d.literal(test, "locate");
    let t = d.argument(locate, "tests", tests);
    d.executes(t, "test.locate");
    for name in [
        "resetclosest",
        "resetthese",
        "resetthat",
        "clearthat",
        "clearthese",
    ] {
        let l = d.literal(test, name);
        d.executes(l, "test.clear");
    }
    let all = d.literal(test, "clearall");
    d.executes(all, "test.clear");
    let r = d.argument(all, "radius", int.clone());
    d.executes(r, "test.clear");
    let stop = d.literal(test, "stop");
    d.executes(stop, "test.stop");
    let pos = d.literal(test, "pos");
    d.executes(pos, "test.pos");
    let var = d.argument(pos, "var", ArgType::Word);
    d.executes(var, "test.pos");
    let create = d.literal(test, "create");
    // Likewise a free identifier: the id of the test instance being
    // created, not an existing registry entry, so `Arg::Str` as above.
    let id = d.argument(create, "id", ArgType::Identifier);
    d.executes(id, "test.create");
    // The size is one optional group (`[<width> <height> <depth>]`):
    // width or height alone must not execute, only all three together.
    let w = d.argument(id, "width", int.clone());
    let h = d.argument(w, "height", int.clone());
    let depth = d.argument(h, "depth", int);
    d.executes(depth, "test.create");
}

/// The commands only a dedicated server registers
/// (`Commands.CommandSelection.includeDedicated`): an integrated server, and
/// so single player and a LAN world, has none of them.
pub(crate) fn register_dedicated(d: &mut Dispatcher, root: usize) {
    // BanIpCommands, BanListCommands
    let ban_ip = d.literal(root, "ban-ip");
    d.requires(ban_ip, ADMINS);
    let t = d.argument(ban_ip, "target", ArgType::Word);
    d.executes(t, "ban-ip");
    let reason = d.argument(t, "reason", ArgType::Message);
    d.executes(reason, "ban-ip");
    let banlist = d.literal(root, "banlist");
    d.requires(banlist, ADMINS);
    d.executes(banlist, "banlist");
    for (word, id) in [("ips", "banlist.ips"), ("players", "banlist.players")] {
        let w = d.literal(banlist, word);
        d.executes(w, id);
    }

    // OpCommand, DeOpCommands, BanPlayerCommands, PardonCommand
    for (name, id, suggests) in [
        ("op", "op", Suggests::NonOperators),
        ("deop", "deop", Suggests::Operators),
        ("pardon", "pardon", Suggests::BannedPlayers),
    ] {
        let n = d.literal(root, name);
        d.requires(n, ADMINS);
        let t = d.argument(n, "targets", ArgType::GameProfile);
        d.suggests(t, suggests);
        d.executes(t, id);
    }
    // PardonIpCommand
    let pardon_ip = d.literal(root, "pardon-ip");
    d.requires(pardon_ip, ADMINS);
    let t = d.argument(pardon_ip, "target", ArgType::Word);
    d.suggests(t, Suggests::BannedIps);
    d.executes(t, "pardon-ip");

    // SaveAllCommand (`flush` too), SaveOffCommand, SaveOnCommand, StopCommand
    let save_all = d.literal(root, "save-all");
    d.requires(save_all, OWNERS);
    d.executes(save_all, "save-all");
    let flush = d.literal(save_all, "flush");
    d.executes(flush, "save-all");
    for name in ["save-off", "save-on", "stop"] {
        let n = d.literal(root, name);
        d.requires(n, OWNERS);
        d.executes(n, name);
    }

    let ban = d.literal(root, "ban");
    d.requires(ban, ADMINS);
    let t = d.argument(ban, "targets", ArgType::GameProfile);
    d.executes(t, "ban");
    let reason = d.argument(t, "reason", ArgType::Message);
    d.executes(reason, "ban");

    // SetPlayerIdleTimeoutCommand: minutes, 0 to never kick for idleness.
    let idle = d.literal(root, "setidletimeout");
    d.requires(idle, ADMINS);
    let minutes = d.argument(
        idle,
        "minutes",
        ArgType::Integer {
            min: 0,
            max: i32::MAX,
        },
    );
    d.executes(minutes, "setidletimeout");

    // TransferCommand: <hostname> [<port> [<players>]], the port 1 to 65535.
    let transfer = d.literal(root, "transfer");
    d.requires(transfer, ADMINS);
    let hostname = d.argument(transfer, "hostname", ArgType::Str);
    d.executes(hostname, "transfer");
    let port = d.argument(hostname, "port", ArgType::Integer { min: 1, max: 65535 });
    d.executes(port, "transfer");
    let players = d.argument(port, "players", PLAYERS);
    d.executes(players, "transfer");

    // WhitelistCommand
    let whitelist = d.literal(root, "whitelist");
    d.requires(whitelist, ADMINS);
    for (word, id) in [
        ("on", "whitelist.on"),
        ("off", "whitelist.off"),
        ("list", "whitelist.list"),
    ] {
        let w = d.literal(whitelist, word);
        d.executes(w, id);
    }
    for (word, id, suggests) in [
        ("add", "whitelist.add", Suggests::NonWhitelisted),
        ("remove", "whitelist.remove", Suggests::Whitelisted),
    ] {
        let w = d.literal(whitelist, word);
        let t = d.argument(w, "targets", ArgType::GameProfile);
        d.suggests(t, suggests);
        d.executes(t, id);
    }
    let reload = d.literal(whitelist, "reload");
    d.executes(reload, "whitelist.reload");
}

/// Horizon's own commands of every dedicated server, whatever `horizon-pregen` says: the server's health,
/// `/tps` (TPS, tick times and each region's last tick) and `/mspt`. Vanilla has neither, so they are no part
/// of [`register_dedicated`].
pub(crate) fn register_horizon_dedicated(d: &mut Dispatcher, root: usize) {
    for name in ["tps", "mspt"] {
        let n = d.literal(root, name);
        d.requires(n, GAMEMASTERS);
        d.executes(n, name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::Registries;

    #[test]
    fn test_create_size_is_all_or_none() {
        let mut d = Dispatcher::new();
        register(&mut d, 0);
        let reg = Registries {
            permission: 4,
            ..Registries::default()
        };
        for line in ["test create minecraft:foo", "test create minecraft:foo 5 6 7"] {
            assert!(d.parse(line, &reg).is_valid(), "{line}");
        }
        for line in ["test create minecraft:foo 5", "test create minecraft:foo 5 6"] {
            assert!(!d.parse(line, &reg).is_valid(), "{line}");
        }
    }

    #[test]
    fn free_identifiers_parse_to_canonical_strings() {
        // Waypoint style and test-create id are free identifiers
        // (`minecraft:resource_location`), not registry entries: they
        // parse to `Arg::Str` with the default namespace filled in,
        // never `Arg::Resource`, and an unchecked style/id is fine.
        let mut d = Dispatcher::new();
        register(&mut d, 0);
        let reg = Registries {
            permission: 4,
            ..Registries::default()
        };
        let (context, id) = d
            .parse("waypoint modify @s style set bowtie", &reg)
            .executable()
            .unwrap();
        assert_eq!(id, "waypoint.modify");
        assert_eq!(
            context.get("style"),
            Some(&crate::Arg::Str("minecraft:bowtie".into()))
        );
        let (context, id) = d
            .parse("test create custom:new_test", &reg)
            .executable()
            .unwrap();
        assert_eq!(id, "test.create");
        assert_eq!(
            context.get("id"),
            Some(&crate::Arg::Str("custom:new_test".into()))
        );
        // Two colons is not an identifier at all.
        for line in ["waypoint modify @s style set a:b:c", "test create a:b:c"] {
            assert!(!d.parse(line, &reg).is_valid(), "{line}");
        }
    }
    #[test]
    fn bedrock_gate_accepts_bedrock_forms() {
        let cases: &[(&str, &[&str], &str)] = &[
            ("kick", &["Bob", "bye", "now"], "kick"),
            ("spectate", &[], "spectate"),
            ("spectate", &["Alice"], "spectate"),
            ("publish", &[], "publish"),
            ("publish", &["true", "19132"], "publish"),
            ("unpublish", &[], "unpublish"),
            ("debug", &[], "debug"),
            ("debug", &["report"], "debug"),
            ("jfr", &["stop"], "jfr"),
            ("perf", &[], "jfr"),
            ("perf", &["report"], "jfr"),
            ("PERF", &["start"], "jfr"),
            ("ban", &["Bob", "griefing"], "ban"),
            ("ban-ip", &["203.0.113.9", "spam"], "ban-ip"),
            ("ban-ip", &["2001:db8::1"], "ban-ip"),
            ("banlist", &[], "banlist"),
            ("banlist", &["IPS"], "banlist.ips"),
            ("op", &["Carol"], "op"),
            // An internal apostrophe is name content, not quoting.
            ("op", &["O'Brien"], "op"),
            ("deop", &["Carol"], "deop"),
            ("pardon", &["Carol"], "pardon"),
            ("pardon-ip", &["2001:db8::1"], "pardon-ip"),
            ("save-all", &[], "save-all"),
            ("save-all", &["flush"], "save-all"),
            ("save-off", &[], "save-off"),
            ("save-on", &[], "save-on"),
            ("stop", &[], "stop"),
            ("setidletimeout", &["5"], "setidletimeout"),
            // `+<digits>` in a numeric slot: the handlers' parsers
            // accept the sign, Brigadier's reader does not.
            ("setidletimeout", &["+5"], "setidletimeout"),
            ("publish", &["true", "+19132"], "publish"),
            ("transfer", &["example.com", "+19132"], "transfer"),
            ("transfer", &["example.com", "+19132", "Alice"], "transfer"),
            // BMP decimal digits: the handlers' Java parsers
            // accept them, Brigadier's reader does not, so the
            // gate canonicalises the numeric slot (a BMP port
            // with a player after it must not be a usage error).
            ("setidletimeout", &["٥"], "setidletimeout"),
            ("publish", &["true", "١٩١٣٢"], "publish"),
            ("transfer", &["example.com", "٢٥٥٦٥"], "transfer"),
            ("transfer", &["example.com", "١٩١٣٢", "Alice"], "transfer"),
            ("transfer", &["example.com"], "transfer"),
            ("transfer", &["example.com", "Alice"], "transfer"),
            ("transfer", &["example.com", "19132", "Alice"], "transfer"),
            ("whitelist", &["ON"], "whitelist.on"),
            ("whitelist", &["add", "Carol"], "whitelist.add"),
            // Bedrock alias of /whitelist, gated here directly.
            ("allowlist", &["on"], "whitelist.on"),
            ("ALLOWLIST", &["add", "Carol"], "whitelist.add"),
            ("tps", &[], "tps"),
            ("mspt", &[], "mspt"),
            ("restart", &[], "restart"),
            // Quoted names with spaces (tokeniser keeps quotes) and
            // selectors where the handler resolves them.
            ("kick", &["\"John Doe\"", "bye"], "kick"),
            // A quoted reason is message text, stored as-is.
            ("ban-ip", &["203.0.113.9", "\"spam bot\""], "ban-ip"),
            ("kick", &["@a"], "kick"),
            ("spectate", &["\"John Doe\""], "spectate"),
            ("transfer", &["example.com", "\"John Doe\""], "transfer"),
            ("transfer", &["example.com", "19132", "\"John Doe\""], "transfer"),
            ("KICK", &["Bob"], "kick"),
            // Bedrock selector internals are resolver-owned:
            // Bedrock-only options, @initiator, spaces inside the
            // brackets, and a multi-match selector in spectate's
            // single slot (handler enforces singleness) all gate.
            ("kick", &["@a[family=player]", "bye"], "kick"),
            ("kick", &["@initiator"], "kick"),
            ("kick", &["@a[hasitem={item=stone,quantity=2..}]"], "kick"),
            // A negated quoted value: the bracket inside the
            // quotes is name content, not the options close.
            ("kick", &["@a[name=!\"a]b\"]"], "kick"),
            ("spectate", &["@a[name=!'a}b']"], "spectate"),
            ("spectate", &["@e[family=mob,c=1]"], "spectate"),
            ("spectate", &["@a"], "spectate"),
            ("spectate", &["@e[ type = zombie ]"], "spectate"),
            ("transfer", &["example.com", "@a[m=1]"], "transfer"),
            ("transfer", &["example.com", "@e[ type = zombie ]"], "transfer"),
            ("transfer", &["example.com", "19132", "@initiator"], "transfer"),
            // Plain names past Java's 16-unit entity-name cap.
            ("kick", &["AveryLongPlayerNameHere"], "kick"),
            ("transfer", &["example.com", "AveryLongPlayerNameHere"], "transfer"),
            // The reason is raw text: no Java 256-unit Message cap,
            // no selector interpolation inside it.
            ("kick", &["Bob", "see", "@a[family=player]"], "kick"),
            ("ban", &["Bob", "@a[family=player]"], "ban"),
        ];
        for (name, args, id) in cases {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), Some(*id), "{name} {args:?}");
        }
        let long_reason = "x".repeat(300);
        assert_eq!(
            bedrock_command_id("kick", &["Bob".into(), long_reason]),
            Some("kick")
        );
    }

    #[test]
    fn bedrock_gate_rejects_bad_shapes() {
        let cases: &[(&str, &[&str])] = &[
            ("kick", &[]),
            ("spectate", &["Alice", "Bob"]),
            ("publish", &["maybe"]),
            ("unpublish", &["now"]),
            ("debug", &["function", "foo"]),
            ("debug", &["report", "extra"]),
            ("jfr", &["bogus"]),
            ("perf", &["bogus"]),
            ("perf", &["report", "extra"]),
            ("ban", &[]),
            ("ban-ip", &[]),
            ("banlist", &["bogus"]),
            ("banlist", &["players", "extra"]),
            ("op", &["Carol", "extra"]),
            ("pardon", &["Carol", "extra"]),
            ("save-all", &["bogus"]),
            ("stop", &["now"]),
            ("setidletimeout", &["-1"]),
            ("setidletimeout", &["++5"]),
            ("setidletimeout", &["+"]),
            ("transfer", &["example.com", "+70000"]),
            ("transfer", &["example.com", "+0"]),
            // Canonicalising BMP digits keeps range judgement: an
            // out-of-range BMP port is a usage error, not a
            // player name, and minutes past the tree's i32 bound
            // stay rejected in BMP spelling too.
            ("transfer", &["example.com", "٧٠٠٠٠"]),
            ("transfer", &["example.com", "٠", "Alice"]),
            ("publish", &["true", "٧٠٠٠٠"]),
            ("setidletimeout", &["٢١٤٧٤٨٣٦٤٨"]),
            ("setidletimeout", &["5", "extra"]),
            ("transfer", &[]),
            ("transfer", &["example.com", "0", "Alice"]),
            ("transfer", &["example.com", "19132", "25565"]),
            ("whitelist", &[]),
            ("whitelist", &["on", "Alice"]),
            ("whitelist", &["add"]),
            ("whitelist", &["bogus"]),
            ("tps", &["extra"]),
            ("mspt", &["extra"]),
            // /restart takes no arguments; trailing junk must not
            // silently restart (formerly a local arity check in
            // the dispatcher, now owned by this gate).
            ("restart", &["now"]),
            // Name-only Bedrock commands take no selector, and the
            // verbatim-storing handlers take no quoted name yet.
            ("op", &["@a"]),
            ("deop", &["@s"]),
            ("ban", &["@a", "griefing"]),
            ("pardon", &["@a"]),
            ("ban-ip", &["@a"]),
            ("whitelist", &["add", "@a"]),
            ("whitelist", &["remove", "@a"]),
            ("op", &["\"John Doe\""]),
            ("ban", &["\"John Doe\""]),
            ("whitelist", &["add", "\"John Doe\""]),
            // Single-word quoted verbatim tokens parse as a plain
            // word/GameProfile, so the gate must reject them
            // itself or the quotes get recorded as part of the
            // name/address (transfer's hostname is sent verbatim).
            ("op", &["\"John\""]),
            ("deop", &["\"John\""]),
            ("ban", &["\"John\""]),
            ("pardon", &["\"John\""]),
            ("ban-ip", &["\"203.0.113.9\""]),
            ("pardon-ip", &["\"203.0.113.9\""]),
            ("whitelist", &["add", "\"John\""]),
            ("whitelist", &["remove", "\"John\""]),
            ("transfer", &["\"example.com\""]),
            // The same verbatim leak single-quoted (Java `Str`
            // reads it as a quoted string, `GameProfile` passes
            // it raw) or with a stray double quote `GameProfile`'s
            // read-to-space passes through.
            ("op", &["'John'"]),
            ("deop", &["'@a'"]),
            ("ban", &["'John'"]),
            ("whitelist", &["add", "'John'"]),
            ("op", &["\"John"]),
            ("op", &["John\""]),
            ("transfer", &["'example.com'"]),
            // Publish's boolean is the bare word only, though
            // Brigadier's reader accepts a quoted string.
            ("publish", &["\"true\""]),
            ("publish", &["'true'"]),
            ("publish", &["'true'", "19132"]),
            ("op", &["\"\""]),
            ("kick", &["\"\""]),
            // Out-of-range port is not a player on the default port.
            ("transfer", &["example.com", "70000"]),
            // A quoted port is still a port, not a player name on
            // the default port; a quoted selector is a literal
            // name no handler resolves, not a selector.
            ("transfer", &["example.com", "\"19132\""]),
            ("transfer", &["example.com", "\"70000\""]),
            ("kick", &["\"@a\""]),
            ("spectate", &["\"@a\""]),
            ("transfer", &["example.com", "\"@a\""]),
            ("transfer", &["example.com", "19132", "\"@a\""]),
            ("kick", &["\"   \""]),
            // Unknown selector kinds and malformed selector
            // brackets are never widened to the @s placeholder.
            ("kick", &["@foo"]),
            ("kick", &["@sfoo"]),
            ("kick", &["@a[family=mob"]),
            ("kick", &["@a[family=mob}"]),
            ("kick", &["@a[family=mob]junk"]),
            // An unclosed negated quote does not widen either:
            // the brackets after it are quoted content, so the
            // options never close.
            ("kick", &["@a[name=!\"a]b]"]),
            ("spectate", &["@initiatorx"]),
            ("transfer", &["example.com", "@foo"]),
            ("transfer", &["example.com", "19132", "@a[hasitem={item=stone]"]),
            // Nodes with no Bedrock handler are not gated, even
            // though the Java tree parses them.
            ("dialog", &["clear", "@a"]),
            ("posteffect", &["list", "@s"]),
            ("fetchprofile", &["name", "Carol"]),
            ("waypoint", &["list"]),
            ("test", &["stop"]),
            // One arg holding whitespace must not smuggle extra
            // tokens past the re-joined gate line, and an empty
            // arg is not a present token.
            ("whitelist", &["add Carol"]),
            ("allowlist", &["add Carol"]),
            ("transfer", &["example.com 19132"]),
            ("publish", &["true 19132"]),
            ("banlist", &["ips extra"]),
            ("setidletimeout", &["5 extra"]),
            ("tps", &[""]),
            ("stop", &[""]),
            ("kick", &["Bob", ""]),
            // A plain unquoted target arg holding whitespace is
            // not a quoted name or selector: re-joining it would
            // smuggle target + reason/extra token past the tree
            // while the handler resolves the whole arg as one
            // name. Quoted/selector targets with spaces above
            // still gate.
            ("kick", &["John Doe"]),
            ("kick", &["\"John Doe\"x"]),
            ("spectate", &["John Doe"]),
            ("transfer", &["example.com", "John Doe"]),
            ("transfer", &["example.com", "19132", "John Doe"]),
        ];
        for (name, args) in cases {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), None, "{name} {args:?}");
        }
        // Namespaced name with no arguments at all.
        assert_eq!(command_id("minecraft:stop"), Some("stop"));
        assert_eq!(command_id("/minecraft:whitelist on"), Some("whitelist.on"));
        // The other namespaces production strips, case-insensitively
        // (it lower-cases the name before checking).
        assert_eq!(command_id("bukkit:stop"), Some("stop"));
        assert_eq!(command_id("MINECRAFT:stop"), Some("stop"));
        assert_eq!(command_id("/Paper:whitelist on"), Some("whitelist.on"));
        // Exactly one namespace, and it must be non-empty.
        assert_eq!(command_id("a:b:stop"), None);
        assert_eq!(command_id("a:b:whitelist on"), None);
        assert_eq!(command_id(":stop"), None);
        // A foreign namespace is an unknown command in production,
        // not a widening into this tree, however it is spelled.
        assert_eq!(command_id("foo:stop"), None);
        assert_eq!(command_id("foo:whitelist on"), None);
        assert_eq!(command_id("!!!:stop"), None);
        assert_eq!(command_id("minecraft:"), None);
    }

    #[test]
    fn transfer_numeric_token_is_never_a_player() {
        // The numeric-player rejection must cover every spelling
        // of a number, not only the ones `parse::<u16>` accepts:
        // signed, past the port range, past `i64`, BMP digits
        // (the explicit player slot is not canonicalised), and
        // quoted (the placeholder must not mask it). Before the
        // fix each of these gated as a player name while the
        // in-range "25565" was a usage error.
        let rejects: &[&[&str]] = &[
            &["example.com", "-5"],
            &["example.com", "-70000"],
            &["example.com", "19132", "70000"],
            &["example.com", "19132", "-5"],
            &["example.com", "19132", "+5"],
            &["example.com", "19132", "٧٠٠٠٠"],
            &["example.com", "19132", "99999999999999999999999"],
            &["example.com", "19132", "\"70000\""],
            &["example.com", "\"+70000\""],
            &["example.com", "\"٧٠٠٠٠\""],
        ];
        for args in rejects {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id("transfer", &args), None, "{args:?}");
        }
        // Controls: an alphanumeric name still gates in both
        // player slots, and a quoted numeric name is still a
        // name for kick, whose target slot has no port reading.
        for args in [
            &["example.com", "2Alice"][..],
            &["example.com", "19132", "2Alice"][..],
        ] {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(
                bedrock_command_id("transfer", &args),
                Some("transfer"),
                "{args:?}"
            );
        }
        assert_eq!(
            bedrock_command_id("kick", &["\"70000\"".into()]),
            Some("kick")
        );
    }

    #[test]
    fn verbatim_name_edge_apostrophe_is_quoting_not_content() {
        // The balanced single-quoted form (`op 'John'`) was
        // already rejected, but the unbalanced edge forms
        // gated: `GameProfile` reads to the next space, so
        // `'John` / `John'` reached the verbatim-storing
        // handlers and were recorded with the stray apostrophe
        // as part of the name. An internal apostrophe is name
        // content and must keep gating.
        let rejects: &[(&str, &[&str])] = &[
            ("op", &["'John"]),
            ("op", &["John'"]),
            ("deop", &["'Carol"]),
            ("ban", &["'Bob", "griefing"]),
            ("pardon", &["Carol'"]),
            ("whitelist", &["add", "'Carol"]),
            ("whitelist", &["remove", "Carol'"]),
            ("allowlist", &["add", "'Carol"]),
        ];
        for (name, args) in rejects {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), None, "{name} {args:?}");
        }
        let accepts: &[(&str, &[&str], &str)] = &[
            ("op", &["O'Brien"], "op"),
            ("ban", &["O'Brien", "griefing"], "ban"),
            ("whitelist", &["add", "O'Brien"], "whitelist.add"),
        ];
        for (name, args, id) in accepts {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), Some(*id), "{name} {args:?}");
        }
    }

    #[test]
    fn numeric_token_judges_each_digit_without_a_parse() {
        // Regression for the allocation fix: `numeric_token` used
        // to judge each character through
        // `parse_java_long(&c.to_string())`, one heap allocation
        // per digit of an untrusted token. It now reads the same
        // `Character.digit` table through `char_digit`, so the
        // verdicts must be exactly the old ones: ASCII and BMP
        // decimal digits at any magnitude (past `i64` included),
        // an optional sign, and nothing else — a letter is a
        // digit only at a higher radix, a supplementary scalar
        // has no Java `char` digit, and a bare sign is no number.
        for token in [
            "0",
            "19132",
            "+19132",
            "-5",
            "٧٠٠٠٠",
            "+٥",
            "１２３",
            "99999999999999999999999",
            "٠١٢٣٤٥٦٧٨٩",
        ] {
            assert!(numeric_token(token), "{token}");
        }
        for token in [
            "",
            "+",
            "-",
            "++5",
            "+-5",
            "5a",
            "a5",
            "5.0",
            "1_000",
            " 5",
            "5 ",
            "𝟙𝟚",
            "²",
        ] {
            assert!(!numeric_token(token), "{token}");
        }
        // The gate verdicts built on it are unchanged: a long
        // BMP/ASCII digit run is still a port, never a player.
        let long_digits = "9".repeat(64);
        assert_eq!(
            bedrock_command_id("transfer", &["example.com".into(), long_digits]),
            None
        );
    }

    #[test]
    fn raw_reason_and_excess_args_keep_gate_verdicts() {
        // Regression for the copy-avoidance fix: the gate used to
        // lower-case and copy every raw reason token, and to scan
        // and copy every excess argument, before discarding the
        // reason for a placeholder / letting the tree reject the
        // first extra token. It now keeps only the target token
        // plus a reason placeholder, and rejects excess arguments
        // up front, so the verdicts must be exactly the old ones.
        // A long multi-token reason is still raw content, however
        // it is spelled (case, quotes, selector-like text, a
        // whitespace-only token).
        for (name, first, id) in [
            ("kick", "Bob", "kick"),
            ("ban", "Bob", "ban"),
            ("ban-ip", "203.0.113.9", "ban-ip"),
        ] {
            let mut args: Vec<String> = vec![first.into()];
            args.extend((0..4096).map(|_| "ReAsOn".to_string()));
            args.push("\"quoted reason\"".into());
            args.push("@a[family=player]".into());
            args.push("   ".into());
            assert_eq!(bedrock_command_id(name, &args), Some(id), "{name}");
            // No reason at all still gates, and an empty token
            // anywhere in the reason is still rejected: skipping
            // the copy must not skip that judgement.
            assert_eq!(
                bedrock_command_id(name, &[first.into()]),
                Some(id),
                "{name}"
            );
            args.push(String::new());
            assert_eq!(bedrock_command_id(name, &args), None, "{name}");
        }
        // Excess arguments are a usage error in every bounded
        // shape, whatever they hold (empty and whitespace-only
        // included), while the fullest valid shape still gates.
        let rejects: &[(&str, &[&str])] = &[
            ("stop", &["now", "extra"]),
            ("tps", &["", ""]),
            ("op", &["Carol", "extra", "extra"]),
            ("spectate", &["Alice", "Bob"]),
            ("debug", &["start", "extra"]),
            ("publish", &["true", "19132", "extra"]),
            ("whitelist", &["add", "Carol", "extra"]),
            ("allowlist", &["add", "Carol", "   "]),
            ("transfer", &["example.com", "19132", "Alice", "extra"]),
        ];
        for (name, args) in rejects {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), None, "{name} {args:?}");
        }
        let accepts: &[(&str, &[&str], &str)] = &[
            ("publish", &["true", "19132"], "publish"),
            ("whitelist", &["add", "Carol"], "whitelist.add"),
            ("transfer", &["example.com", "19132", "Alice"], "transfer"),
        ];
        for (name, args, id) in accepts {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), Some(*id), "{name} {args:?}");
        }
    }

    #[test]
    fn ban_ip_apostrophe_name_gates_like_other_name_commands() {
        // The ban-ip handler resolves an online player name to
        // its IP, and an internal apostrophe is name content
        // (`op O'Brien` gates), but ban-ip's Java `Word`
        // argument cannot read the apostrophe, so
        // `ban-ip O'Brien` was a usage error at this gate and
        // never reached that resolution. It now parses through
        // a placeholder word, with and without a reason.
        for args in [&["O'Brien"][..], &["O'Brien", "griefing"][..]] {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id("ban-ip", &args), Some("ban-ip"), "{args:?}");
        }
        // Controls: pardon-ip takes an address only and a
        // transfer hostname is no name, so the same token stays
        // a usage error there; an edge apostrophe or a quoted
        // name is still quoting syntax, not name content, and
        // stays rejected for ban-ip itself.
        let rejects: &[(&str, &[&str])] = &[
            ("pardon-ip", &["O'Brien"]),
            ("transfer", &["O'Brien"]),
            ("ban-ip", &["'O'Brien"]),
            ("ban-ip", &["O'Brien'"]),
            ("ban-ip", &["\"O'Brien\""]),
            ("ban-ip", &["'O'Brien'"]),
        ];
        for (name, args) in rejects {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), None, "{name} {args:?}");
        }
    }

    #[test]
    fn lowercase_gate_inputs_are_borrowed_not_copied() {
        use std::borrow::Cow;

        // Regression for the allocation fix: the gate used to run
        // `to_ascii_lowercase` on the command name and every
        // bounded token, allocating a fresh `String` per token
        // even when nothing needed lowering. Already-lower-case
        // tokens (the common dispatch) must now be borrowed,
        // a token holding an upper-case ASCII letter copied and
        // lowered, and a non-ASCII letter left exactly as
        // `to_ascii_lowercase` leaves it.
        for token in ["stop", "example.com", "19132", "@a[family=player]", ""] {
            assert!(
                matches!(ascii_lower_cow(token), Cow::Borrowed(borrowed) if borrowed == token),
                "{token}"
            );
        }
        for (token, lowered) in [
            ("STOP", "stop"),
            ("Alice", "alice"),
            ("@A[Family=Player]", "@a[family=player]"),
            ("ÄBC", "Äbc"),
        ] {
            assert!(
                matches!(ascii_lower_cow(token), Cow::Owned(ref owned) if owned == lowered),
                "{token}"
            );
        }
        // The gate verdicts are unchanged on both paths: the
        // borrowed lower-case forms and the copied upper-case
        // forms (aliases included) gate alike, and an unknown
        // name stays unknown in either case.
        let accepts: &[(&str, &[&str], &str)] = &[
            ("stop", &[], "stop"),
            ("STOP", &[], "stop"),
            ("whitelist", &["on"], "whitelist.on"),
            ("WHITELIST", &["ON"], "whitelist.on"),
            ("allowlist", &["list"], "whitelist.list"),
            ("ALLOWLIST", &["LIST"], "whitelist.list"),
            ("transfer", &["example.com", "19132"], "transfer"),
            ("TRANSFER", &["EXAMPLE.COM", "19132", "Alice"], "transfer"),
            ("kick", &["@a[family=player]"], "kick"),
            ("KICK", &["@A[FAMILY=PLAYER]"], "kick"),
            ("banlist", &["ips"], "banlist.ips"),
            ("BANLIST", &["IPS"], "banlist.ips"),
        ];
        for (name, args, id) in accepts {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), Some(*id), "{name} {args:?}");
        }
        for name in ["bogus", "BOGUS", "Dialog"] {
            assert_eq!(bedrock_command_id(name, &[]), None, "{name}");
        }
        // The namespace compare is allocation-free the same way
        // and still case-insensitive for exactly the known set.
        assert_eq!(command_id("MiNeCrAfT:stop"), Some("stop"));
        assert_eq!(command_id("FOO:stop"), None);
    }

    #[test]
    fn selector_bracket_stack_keeps_verdicts_past_inline_depth() {
        // Regression for the allocation fix: the bracket stack in
        // `target_placeholder` was a heap `Vec<char>` allocated on
        // every dispatch carrying a selector with options. It is
        // now an inline array (real selectors nest a handful
        // deep) spilling to a `Vec` only past that depth, so the
        // verdicts must be exactly the old stack's, shallow and
        // deep alike.
        for token in [
            "Alice",
            "@a",
            "@initiator",
            "@a[family=player]",
            "@a[hasitem={item=stone,quantity=2..}]",
            "@a[name=!\"a]b\"]",
        ] {
            assert_eq!(target_placeholder(token), Some("@s"), "{token}");
        }
        for token in ["", "@foo", "@a[family=mob", "@a[family=mob}", "@a[family=mob]junk"] {
            assert_eq!(target_placeholder(token), None, "{token}");
        }
        // Past the inline depth of 16: balanced nesting (plain
        // and mixed bracket kinds) still gates, while a mismatch,
        // a missing close, or trailing junk past the close is
        // still rejected — the spill must not change a verdict.
        let deep = format!("@a{}{}", "[".repeat(20), "]".repeat(20));
        assert_eq!(target_placeholder(&deep), Some("@s"));
        let deep_mixed = format!("@a{}{}", "[{".repeat(12), "}]".repeat(12));
        assert_eq!(target_placeholder(&deep_mixed), Some("@s"));
        let mut deep_mismatch = String::from("@a");
        deep_mismatch.push_str(&"[".repeat(20));
        deep_mismatch.push('}');
        deep_mismatch.push_str(&"]".repeat(19));
        assert_eq!(target_placeholder(&deep_mismatch), None);
        let deep_unclosed = format!("@a{}{}", "[".repeat(20), "]".repeat(19));
        assert_eq!(target_placeholder(&deep_unclosed), None);
        assert_eq!(target_placeholder(&format!("{deep}junk")), None);
        // The gate verdicts built on it are unchanged.
        assert_eq!(
            bedrock_command_id("kick", &["@a[family=player]".into()]),
            Some("kick")
        );
        assert_eq!(bedrock_command_id("kick", &["@a[family=mob}".into()]), None);
    }

    #[test]
    fn gate_line_construction_keeps_verdicts() {
        // Regression for the allocation fix: the gate line was
        // built as `format!("{name} {}", gate_args.join(" "))`
        // (two allocations and a copy per dispatch with
        // arguments) and `name.to_string()` with none. It is
        // now one exactly-sized string, or the borrowed name
        // itself when there are no arguments, so the verdicts
        // must be exactly the old ones in every shape: no
        // arguments, one, several, and the placeholder /
        // inserted-port forms whose gate line differs from the
        // dispatched tokens.
        let accepts: &[(&str, &[&str], &str)] = &[
            // No arguments: the borrowed-name line.
            ("stop", &[], "stop"),
            ("STOP", &[], "stop"),
            ("spectate", &[], "spectate"),
            ("publish", &[], "publish"),
            ("unpublish", &[], "unpublish"),
            ("banlist", &[], "banlist"),
            ("save-off", &[], "save-off"),
            ("tps", &[], "tps"),
            ("restart", &[], "restart"),
            // One argument.
            ("op", &["Carol"], "op"),
            ("whitelist", &["on"], "whitelist.on"),
            ("setidletimeout", &["+5"], "setidletimeout"),
            ("ban-ip", &["2001:db8::1"], "ban-ip"),
            ("kick", &["@a[family=player]"], "kick"),
            // Several arguments, placeholders included.
            ("whitelist", &["add", "Carol"], "whitelist.add"),
            ("publish", &["true", "19132"], "publish"),
            ("transfer", &["example.com", "19132", "Alice"], "transfer"),
            // The default port is inserted into the gate line.
            ("transfer", &["example.com", "Alice"], "transfer"),
            ("kick", &["\"John Doe\"", "bye", "now"], "kick"),
            ("ban", &["Bob", "griefing", "again"], "ban"),
        ];
        for (name, args, id) in accepts {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), Some(*id), "{name} {args:?}");
        }
        // A long token still sizes the line exactly, not by
        // growth: a long hostname and a long player name gate.
        let long_host = format!("{}.com", "a".repeat(200));
        assert_eq!(
            bedrock_command_id("transfer", &[long_host, "19132".into(), "Alice".into()]),
            Some("transfer")
        );
        assert_eq!(
            bedrock_command_id("op", &["A".repeat(200)]),
            Some("op")
        );
        // Rejections keep their shape too: the line built from
        // these tokens must not parse where the old one did not.
        let rejects: &[(&str, &[&str])] = &[
            ("stop", &["now"]),
            ("tps", &["extra"]),
            ("op", &["Carol", "extra"]),
            ("whitelist", &["add", "@a"]),
            ("transfer", &["example.com", "70000"]),
            ("publish", &["maybe"]),
        ];
        for (name, args) in rejects {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), None, "{name} {args:?}");
        }
    }

    #[test]
    fn gate_tree_and_registries_are_built_once() {
        // Regression for the allocation fix: the tree was cached
        // in a `OnceLock`, but every `command_id` call still
        // built a fresh `Registries::default()` (dozens of empty
        // collections) beside it. The pair is now built once and
        // shared, so repeated calls must hand back the very same
        // tree and registries — pointer identity, not just equal
        // verdicts — at the owner permission the gate parses at.
        let first = gate_tree();
        let second = gate_tree();
        assert!(std::ptr::eq(first, second));
        assert!(std::ptr::eq(&first.0, &second.0));
        assert!(std::ptr::eq(&first.1, &second.1));
        assert_eq!(first.1.permission, 4);
        // The verdicts built on the shared pair are exactly the
        // old ones, interleaved so a shared-state leak between
        // parses would show: owner-only nodes still gate, the
        // supervised `/restart` literal is still registered
        // exactly once, and bad shapes still reject.
        for _ in 0..3 {
            assert_eq!(command_id("stop"), Some("stop"));
            assert_eq!(command_id("restart"), Some("restart"));
            assert_eq!(command_id("restart now"), None);
            assert_eq!(command_id("whitelist on"), Some("whitelist.on"));
            assert_eq!(command_id("bogus"), None);
            assert_eq!(
                bedrock_command_id("transfer", &["example.com".into(), "Alice".into()]),
                Some("transfer")
            );
            assert_eq!(bedrock_command_id("stop", &["now".into()]), None);
        }
        assert!(std::ptr::eq(first, gate_tree()));
    }

    #[test]
    fn zero_argument_commands_gate_without_tree_parse() {
        // Regression for the allocation fix: the zero-argument
        // gated commands used to run the full tree parse (parse
        // results, an input-line copy and parse contexts
        // allocated per dispatch) only for it to return the
        // literal's own id, although the arity cap had already
        // decided the shape. They now return that id directly,
        // so each one must still agree with the tree parse
        // itself, in either case spelling, and an argument must
        // still be a usage error.
        for name in [
            "unpublish",
            "save-off",
            "save-on",
            "stop",
            "tps",
            "mspt",
            "restart",
        ] {
            assert_eq!(bedrock_command_id(name, &[]), Some(name), "{name}");
            assert_eq!(command_id(name), Some(name), "{name} tree");
            assert_eq!(
                bedrock_command_id(&name.to_ascii_uppercase(), &[]),
                Some(name),
                "{name} upper"
            );
            assert_eq!(
                bedrock_command_id(name, &["now".into()]),
                None,
                "{name} extra"
            );
        }
        // Controls: bare forms that do take an optional argument
        // still gate through their own paths, and commands that
        // require an argument still reject the bare form — the
        // fast path must not widen to them.
        assert_eq!(bedrock_command_id("spectate", &[]), Some("spectate"));
        assert_eq!(bedrock_command_id("publish", &[]), Some("publish"));
        assert_eq!(bedrock_command_id("debug", &[]), Some("debug"));
        assert_eq!(bedrock_command_id("kick", &[]), None);
        assert_eq!(bedrock_command_id("op", &[]), None);
        assert_eq!(bedrock_command_id("whitelist", &[]), None);
    }

    #[test]
    fn gate_tokens_live_inline_without_changing_verdicts() {
        // Regression for the allocation fix: the gate tokens were
        // a heap `Vec<Cow>` allocated on every dispatch with
        // arguments, although the arity cap bounds every gated
        // shape to three tokens. They now live in an inline
        // three-slot array with an explicit live length, so the
        // verdicts must be exactly the old ones at every live
        // length: no tokens (the empty slots must not leak into
        // the gate line), one, two, and the full three.
        let accepts: &[(&str, &[&str], &str)] = &[
            ("stop", &[], "stop"),
            ("spectate", &[], "spectate"),
            ("op", &["Carol"], "op"),
            ("whitelist", &["on"], "whitelist.on"),
            ("publish", &["true"], "publish"),
            ("whitelist", &["add", "Carol"], "whitelist.add"),
            ("publish", &["true", "19132"], "publish"),
            ("kick", &["Bob", "bye", "now"], "kick"),
            ("ban-ip", &["2001:db8::1", "spam"], "ban-ip"),
            ("transfer", &["example.com"], "transfer"),
            ("transfer", &["example.com", "19132"], "transfer"),
            ("transfer", &["example.com", "19132", "Alice"], "transfer"),
            // The default-port insert shifts the player into the
            // third slot: a selector and a quoted name there must
            // still be judged as the player token they are.
            ("transfer", &["example.com", "Alice"], "transfer"),
            ("transfer", &["example.com", "@a[family=player]"], "transfer"),
            ("transfer", &["example.com", "\"John Doe\""], "transfer"),
        ];
        for (name, args, id) in accepts {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), Some(*id), "{name} {args:?}");
        }
        // If the insert lost the player token and duplicated the
        // port instead, these malformed selectors would gate as
        // a plain player name; they must stay usage errors, in
        // the shifted slot and the explicit one alike.
        let rejects: &[(&str, &[&str])] = &[
            ("transfer", &["example.com", "@foo"]),
            ("transfer", &["example.com", "@a[family=mob}"]),
            ("transfer", &["example.com", "19132", "@foo"]),
            ("transfer", &["example.com", "\"70000\""]),
            ("stop", &["now"]),
            ("op", &["Carol", "extra"]),
            ("whitelist", &["add"]),
            ("kick", &[]),
        ];
        for (name, args) in rejects {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), None, "{name} {args:?}");
        }
    }

    #[test]
    fn only_literal_and_bool_tokens_are_lower_cased() {
        // Regression for the allocation fix: the gate used to
        // lower-case every bounded token, so a capitalised player
        // name, host or selector paid a heap copy on every
        // dispatch for text the placeholder then discarded or
        // `GameProfile`/`Word`/`Str` parsed case-insensitively
        // anyway. Only the first token the tree reads as an exact
        // lower-case literal/boolean is lowered now, and the
        // selector kind is judged case-insensitively, so the
        // verdicts must be exactly the old ones in every case
        // spelling: upper-case literals/booleans still gate,
        // upper-case names/hosts/selectors still gate, and an
        // unknown selector kind or literal stays rejected in
        // upper case too.
        let accepts: &[(&str, &[&str], &str)] = &[
            // The lowered literal/boolean first tokens.
            ("publish", &["TRUE", "19132"], "publish"),
            ("debug", &["REPORT"], "debug"),
            ("debug", &["START"], "debug"),
            ("jfr", &["STOP"], "jfr"),
            ("banlist", &["IPS"], "banlist.ips"),
            ("save-all", &["FLUSH"], "save-all"),
            ("whitelist", &["ADD", "Carol"], "whitelist.add"),
            ("allowlist", &["REMOVE", "Carol"], "whitelist.remove"),
            // Tokens now borrowed as typed.
            ("op", &["Carol"], "op"),
            ("ban", &["Bob", "griefing"], "ban"),
            ("ban-ip", &["O'Brien"], "ban-ip"),
            ("ban-ip", &["2001:DB8::1"], "ban-ip"),
            ("pardon-ip", &["2001:DB8::1"], "pardon-ip"),
            ("kick", &["Alice"], "kick"),
            ("kick", &["@A[FAMILY=PLAYER]"], "kick"),
            ("kick", &["@INITIATOR"], "kick"),
            ("spectate", &["@E[TYPE=ZOMBIE]"], "spectate"),
            ("transfer", &["EXAMPLE.COM", "19132", "Alice"], "transfer"),
            ("transfer", &["EXAMPLE.COM", "Alice"], "transfer"),
            ("transfer", &["example.com", "@A"], "transfer"),
        ];
        for (name, args, id) in accepts {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), Some(*id), "{name} {args:?}");
        }
        let rejects: &[(&str, &[&str])] = &[
            ("kick", &["@FOO"]),
            ("kick", &["@Sfoo"]),
            ("spectate", &["@Initiatorx"]),
            ("kick", &["\"@A\""]),
            ("whitelist", &["ADD", "@A"]),
            ("publish", &["TRUEE"]),
            ("debug", &["REPORTX"]),
            ("banlist", &["IPSS"]),
            ("save-all", &["FLUSHX"]),
            ("whitelist", &["ADDX", "Carol"]),
            ("transfer", &["EXAMPLE.COM", "70000"]),
        ];
        for (name, args) in rejects {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), None, "{name} {args:?}");
        }
        for token in ["@a", "@A", "@Initiator", "@INITIATOR[family=player]"] {
            assert_eq!(target_placeholder(token), Some("@s"), "{token}");
        }
        for token in ["@FOO", "@SFOO"] {
            assert_eq!(target_placeholder(token), None, "{token}");
        }
    }

    #[test]
    fn literal_only_shapes_gate_without_tree_parse() {
        // Regression for the allocation fix: the literal-only
        // shapes (debug/jfr start/stop, banlist, save-all,
        // whitelist on/off/list/reload, bare spectate/publish)
        // used to run the full tree parse only for it to return
        // the literal's own id, although the arity, whitespace
        // and lower-casing checks had already decided the shape.
        // They now return that id directly, so each one must
        // still agree with the tree parse itself, in either case
        // spelling, and a bogus/quoted/extra token must still be
        // a usage error.
        let accepts: &[(&str, &[&str], &str, &str)] = &[
            ("debug", &["start"], "debug", "debug start"),
            ("debug", &["STOP"], "debug", "debug stop"),
            ("jfr", &["start"], "jfr", "jfr start"),
            ("perf", &["STOP"], "jfr", "jfr stop"),
            ("spectate", &[], "spectate", "spectate"),
            ("publish", &[], "publish", "publish"),
            ("banlist", &[], "banlist", "banlist"),
            ("banlist", &["ips"], "banlist.ips", "banlist ips"),
            ("banlist", &["PLAYERS"], "banlist.players", "banlist players"),
            ("save-all", &[], "save-all", "save-all"),
            ("save-all", &["FLUSH"], "save-all", "save-all flush"),
            ("whitelist", &["on"], "whitelist.on", "whitelist on"),
            ("whitelist", &["OFF"], "whitelist.off", "whitelist off"),
            ("whitelist", &["list"], "whitelist.list", "whitelist list"),
            (
                "allowlist",
                &["RELOAD"],
                "whitelist.reload",
                "whitelist reload",
            ),
        ];
        for (name, args, id, line) in accepts {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), Some(*id), "{name} {args:?}");
            assert_eq!(command_id(line), Some(*id), "{line} tree");
        }
        let rejects: &[(&str, &[&str])] = &[
            ("debug", &["function"]),
            ("debug", &["startx"]),
            ("jfr", &["\"start\""]),
            ("banlist", &["bogus"]),
            ("banlist", &["\"ips\""]),
            ("banlist", &["ips", "extra"]),
            ("save-all", &["bogus"]),
            ("save-all", &["\"flush\""]),
            ("whitelist", &["bogus"]),
            ("whitelist", &["\"on\""]),
            ("whitelist", &["on", "Alice"]),
            ("whitelist", &["reload", "now"]),
            ("spectate", &["Alice", "Bob"]),
            ("publish", &["maybe"]),
        ];
        for (name, args) in rejects {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), None, "{name} {args:?}");
        }
        // Controls: shapes with a real argument still gate
        // through the tree path — the fast path must not widen
        // to them or swallow their argument judgement.
        assert_eq!(
            bedrock_command_id("whitelist", &["add".into(), "Carol".into()]),
            Some("whitelist.add")
        );
        assert_eq!(
            bedrock_command_id("whitelist", &["add".into(), "@a".into()]),
            None
        );
        assert_eq!(
            bedrock_command_id("publish", &["true".into(), "19132".into()]),
            Some("publish")
        );
        assert_eq!(
            bedrock_command_id("spectate", &["Alice".into()]),
            Some("spectate")
        );
    }

    #[test]
    fn kick_spectate_target_shapes_gate_without_tree_parse() {
        // Regression for the allocation fix: kick/spectate with
        // a target used to build the gate line and run the full
        // tree parse (line, parse results, an input-line copy
        // and parse contexts allocated per dispatch) although
        // the placeholder had already decided the shape — the
        // line could only be `kick @s`, `kick @s reason` or
        // `spectate @s`. They now return the id directly, so
        // each one must still agree with the tree parse itself,
        // and every rejection the placeholder/whitespace checks
        // made before the parse must still be a usage error.
        for (line, id) in [
            ("kick @s", "kick"),
            ("kick @s reason", "kick"),
            ("spectate @s", "spectate"),
        ] {
            assert_eq!(command_id(line), Some(id), "{line} tree");
        }
        let accepts: &[(&str, &[&str], &str)] = &[
            ("kick", &["Bob"], "kick"),
            ("kick", &["Bob", "bye", "now"], "kick"),
            ("kick", &["@a[family=player]", "bye"], "kick"),
            ("kick", &["\"John Doe\"", "bye"], "kick"),
            ("KICK", &["@A"], "kick"),
            ("spectate", &["Alice"], "spectate"),
            ("spectate", &["@e[family=mob,c=1]"], "spectate"),
            ("spectate", &["\"John Doe\""], "spectate"),
        ];
        for (name, args, id) in accepts {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), Some(*id), "{name} {args:?}");
        }
        let rejects: &[(&str, &[&str])] = &[
            // No target at all: the fast path needs the
            // placeholder to have accepted one.
            ("kick", &[]),
            ("kick", &[""]),
            ("kick", &["@foo"]),
            ("kick", &["@a[family=mob}"]),
            ("kick", &["\"@a\""]),
            ("kick", &["John Doe"]),
            ("spectate", &["@foo"]),
            ("spectate", &["Alice", "Bob"]),
            ("spectate", &["\"@a\""]),
        ];
        for (name, args) in rejects {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id(name, &args), None, "{name} {args:?}");
        }
        // Controls: bare spectate still gates through its own
        // earlier path, and transfer — whose host/port tokens
        // still need the tree — still gates and rejects through
        // the parse the fast path must not swallow.
        assert_eq!(bedrock_command_id("spectate", &[]), Some("spectate"));
        assert_eq!(
            bedrock_command_id("transfer", &["example.com".into(), "Alice".into()]),
            Some("transfer")
        );
        assert_eq!(
            bedrock_command_id("transfer", &["example.com".into(), "@foo".into()]),
            None
        );
    }

    #[test]
    fn setidletimeout_numeric_shape_gates_without_tree_parse() {
        // Regression for the allocation fix: setidletimeout used
        // to canonicalise its token, build the gate line and run
        // the full tree parse (line, parse results, an
        // input-line copy and parse contexts allocated per
        // dispatch) although the handler parser's value and the
        // tree node's `0..=i32::MAX` range had already decided
        // the verdict. It now returns that verdict directly, so
        // it must still agree with the tree parse itself at the
        // range edges, in every spelling the handler parser
        // accepts, and a token that parser does not read must
        // keep the old tree judgement via the fall-through.
        for (line, id) in [
            ("setidletimeout 0", Some("setidletimeout")),
            ("setidletimeout 5", Some("setidletimeout")),
            ("setidletimeout 2147483647", Some("setidletimeout")),
            ("setidletimeout -1", None),
            ("setidletimeout 2147483648", None),
            ("setidletimeout", None),
        ] {
            assert_eq!(command_id(line), id, "{line} tree");
        }
        for token in [
            "0",
            "5",
            "+5",
            "-0",
            "0005",
            "2147483647",
            "+2147483647",
            "٥",
            "٢١٤٧٤٨٣٦٤٧",
        ] {
            assert_eq!(
                bedrock_command_id("setidletimeout", &[token.into()]),
                Some("setidletimeout"),
                "{token}"
            );
        }
        for token in [
            "-1",
            "2147483648",
            "+2147483648",
            "٢١٤٧٤٨٣٦٤٨",
            "99999999999999999999999",
            "5a",
            "--5",
            "5.0",
        ] {
            assert_eq!(
                bedrock_command_id("setidletimeout", &[token.into()]),
                None,
                "{token}"
            );
        }
        assert_eq!(bedrock_command_id("setidletimeout", &[]), None);
        assert_eq!(
            bedrock_command_id("setidletimeout", &["5".into(), "extra".into()]),
            None
        );
        // Controls: the other numeric slots still gate and
        // reject through the tree path the fast path must not
        // swallow.
        assert_eq!(
            bedrock_command_id("publish", &["true".into(), "19132".into()]),
            Some("publish")
        );
        assert_eq!(
            bedrock_command_id("publish", &["true".into(), "70000".into()]),
            None
        );
        assert_eq!(
            bedrock_command_id("transfer", &["example.com".into(), "19132".into()]),
            Some("transfer")
        );
    }

    #[test]
    fn publish_valid_shapes_gate_without_tree_parse() {
        // Regression for the allocation fix: publish with a
        // boolean (and port) used to build the gate line and run
        // the full tree parse (line, parse results, an
        // input-line copy and parse contexts allocated per
        // dispatch) although the lower-casing, quoted-boolean
        // rejection and port canonicalisation above had already
        // decided the shape. The valid shapes now return the id
        // directly, so each one must still agree with the tree
        // parse itself, at the port range edges and in every
        // spelling the handler parser accepts; every other shape
        // falls through to the tree parse and must keep its old
        // rejection.
        for line in [
            "publish true",
            "publish false",
            "publish true 0",
            "publish false 65535",
            "publish true 19132",
        ] {
            assert_eq!(command_id(line), Some("publish"), "{line} tree");
        }
        let accepts: &[&[&str]] = &[
            &["true"],
            &["FALSE"],
            &["true", "0"],
            &["false", "65535"],
            &["TRUE", "19132"],
            &["true", "+19132"],
            &["true", "-0"],
            &["true", "١٩١٣٢"],
            &["true", "１９１３２"],
        ];
        for args in accepts {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id("publish", &args), Some("publish"), "{args:?}");
        }
        let rejects: &[&[&str]] = &[
            &["maybe"],
            &["19132"],
            &["\"true\""],
            &["'true'", "19132"],
            &["true", "65536"],
            &["true", "-1"],
            &["true", "+70000"],
            &["true", "٧٠٠٠٠"],
            &["true", "\"19132\""],
            &["true", "abc"],
            &["true", "19132", "extra"],
        ];
        for args in rejects {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            assert_eq!(bedrock_command_id("publish", &args), None, "{args:?}");
        }
        // Controls: bare publish still gates through its earlier
        // path, and a neighbouring numeric slot still gates and
        // rejects through the tree path the fast path must not
        // swallow.
        assert_eq!(bedrock_command_id("publish", &[]), Some("publish"));
        assert_eq!(
            bedrock_command_id("transfer", &["example.com".into(), "19132".into()]),
            Some("transfer")
        );
        assert_eq!(
            bedrock_command_id("transfer", &["example.com".into(), "70000".into()]),
            None
        );
    }
}
