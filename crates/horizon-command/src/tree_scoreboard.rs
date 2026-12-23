//! The `/scoreboard`, `/team` and `/trigger` command trees
//! (ScoreboardCommand, TeamCommand, TriggerCommand).
//!
//! Bedrock status (honest, not a PASS claim): the Bedrock production
//! dispatcher in `src/commands.rs` gates `/scoreboard`, `/team` and
//! `/trigger` through [`command_id`] — a line this tree (plus the
//! Bedrock grafts in `bedrock_dispatcher`: `players random`/`test`,
//! `setdisplay` sort + `belowname`, plain multi-word display text,
//! negative `players add`/`remove`, value-less `/trigger add|set`,
//! member-less `/team leave`, team-modify aliases in any case,
//! multi-holder `players get`, repeated selector options,
//! `limit=`/`sort=`/`c=` on `@s` and any-case `sort=` values) does not
//! parse to an executable id is rejected with a usage error before
//! the local semantic handlers run (the gate first harmonizes the
//! Bedrock surface the handlers already accept: case-insensitive
//! literals, `+`-signed and BMP-decimal-digit integer tokens and
//! selector numbers (the handlers' Java number parsers accept
//! them, e.g. a score of `٥`; Brigadier's number reader reads
//! only `[0-9.-]`), uppercase selector kinds
//! (`@A`/`@E[...]`/`@Initiator`;
//! production lower-cases the kind, the tree's kind table is
//! lowercase-only),
//! quoted name tokens and unquoted name tokens holding characters
//! Brigadier's word reader stops at (`a:b`, `a]b`, an
//! emoji-suffixed team name; placeholdered like the quoted
//! form, so only name slots admit them), statistic criteria
//! in any case
//! (`MINECRAFT.CUSTOM:MINECRAFT.JUMP`; the handler lower-cases
//! the criteria token before resolving it, so an unsupported
//! statistic fails there honestly, not as syntax),
//! fully quoted selector option values
//! (`gamemode="creative"`, `distance="5"`; production strips
//! the quotes before folding, the tree judges the inner text),
//! and the Bedrock-only selector
//! options `family=`/`hasitem=`/`haspermission=`/`has_property=`
//! (quoted keys included: production reads `"family"=` as that
//! option and fails it closed beside the record, so the gate
//! drops it like the bare spelling),
//! case-variant/malformed-quoted spellings of known selector
//! option keys (`TYPE=`/`Family=`/`''type''=`; production's
//! selector fold fails those closed, match-none, beside the
//! record, so the gate carries the lowercase spelling for the
//! tree — or the Bedrock-only drop — to judge, value validated
//! first),
//! whose internals stay owned by the selector resolver — the
//! last two fail closed there, as the caller has no permission/
//! property snapshot to enforce them beside the record), and the
//! handlers' duplicate shape
//! validation was deleted in the same change, so this tree is the
//! single owner of those commands' syntax. The local handlers still
//! own semantics (objective/team/score state and the resulting
//! scoreboard/team effects on the wire), Java-only forms this tree
//! admits but Bedrock does not implement (e.g. `objectives modify
//! rendertype`, `players display`, team visibility options) reach
//! those handlers and fail there honestly, and AvailableCommands
//! still comes from the local Bedrock table. `setdisplay
//! belowname` and the Java `below_name` spelling both pass this
//! gate and canonicalise to the Bedrock `belowname` slot in
//! `args::bedrock_scoreboard_slot`, so the handler emits the
//! `belowname` SetDisplay effect for either.
//! Build/tests on a snapshot, supervisor confirmation and phone
//! verification are
//! still owed before any PASS claim.
use super::{Dispatcher, args::ArgType, vanilla::GAMEMASTERS};

const HOLDERS: ArgType = ArgType::ScoreHolder { multiple: true };
const HOLDER: ArgType = ArgType::ScoreHolder { multiple: false };

/// `addNumberFormats`: blank | fixed <contents> | styled <style>, and the
/// node itself clears the format.
fn number_formats(d: &mut Dispatcher, top: usize, id: &'static str) {
    d.executes(top, id);
    let blank = d.literal(top, "blank");
    d.executes(blank, id);
    let fixed = d.literal(top, "fixed");
    let contents = d.argument(fixed, "contents", ArgType::Component);
    d.executes(contents, id);
    let styled = d.literal(top, "styled");
    let style = d.argument(styled, "style", ArgType::Style);
    d.executes(style, id);
}

/// Child of `parent` named `name`, if the registered tree has one.
fn child(d: &Dispatcher, parent: usize, name: &str) -> Option<usize> {
    d.nodes[parent]
        .children
        .iter()
        .copied()
        .find(|&c| d.nodes[c].name() == name)
}

/// Node reached by following literal/argument `path` from the root.
fn at(d: &Dispatcher, path: &[&str]) -> Option<usize> {
    path.iter().try_fold(0, |node, name| child(d, node, name))
}

const INT: ArgType = ArgType::Integer {
    min: i32::MIN,
    max: i32::MAX,
};

/// The registered Java tree plus the Bedrock-only shapes the Bedrock
/// handlers implement, grafted onto it (the vanilla `register` tree
/// itself is unchanged). Every graft executes under the same id as
/// the Java form it extends, except `players random`/`test`, which
/// have no Java counterpart.
fn bedrock_dispatcher() -> Dispatcher {
    let mut d = Dispatcher::new();
    register(&mut d, 0);
    let graft = |d: &mut Dispatcher, path: &[&str], f: &dyn Fn(&mut Dispatcher, usize)| {
        if let Some(node) = at(d, path) {
            f(d, node);
        }
    };
    // Plain multi-word display text (Bedrock) beside the Java
    // component argument: objectives add / modify displayname,
    // team add, team modify displayName/prefix/suffix.
    for (path, id) in [
        (
            &["scoreboard", "objectives", "add", "objective", "criteria"][..],
            "scoreboard.objectives.add",
        ),
        (
            &["scoreboard", "objectives", "modify", "objective", "displayname"][..],
            "scoreboard.objectives.modify.displayname",
        ),
        (&["team", "add", "team"][..], "team.add"),
        (
            &["team", "modify", "team", "displayName"][..],
            "team.modify.displayname",
        ),
        (
            &["team", "modify", "team", "prefix"][..],
            "team.modify.prefix",
        ),
        (
            &["team", "modify", "team", "suffix"][..],
            "team.modify.suffix",
        ),
    ] {
        graft(&mut d, path, &|d, node| {
            let text = d.argument(node, "bedrockText", ArgType::Greedy);
            d.executes(text, id);
        });
    }
    // setdisplay: Bedrock `belowname` slot and the trailing
    // ascending|descending sort token.
    graft(
        &mut d,
        &["scoreboard", "objectives", "setdisplay"],
        &|d, node| {
            let below = d.literal(node, "belowname");
            d.executes(below, "scoreboard.objectives.setdisplay");
            let objective = d.argument(below, "objective", ArgType::Objective);
            d.executes(objective, "scoreboard.objectives.setdisplay");
            for sort in ["ascending", "descending"] {
                let s = d.literal(objective, sort);
                d.executes(s, "scoreboard.objectives.setdisplay");
            }
        },
    );
    graft(
        &mut d,
        &["scoreboard", "objectives", "setdisplay", "slot", "objective"],
        &|d, node| {
            for sort in ["ascending", "descending"] {
                let s = d.literal(node, sort);
                d.executes(s, "scoreboard.objectives.setdisplay");
            }
        },
    );
    // Bedrock players add/remove take any i32, not just non-negative.
    for (word, id) in [
        ("add", "scoreboard.players.add"),
        ("remove", "scoreboard.players.remove"),
    ] {
        graft(
            &mut d,
            &["scoreboard", "players", word, "targets", "objective"],
            &|d, node| {
                let score = d.argument(node, "bedrockScore", INT);
                d.executes(score, id);
            },
        );
    }
    // Bedrock-only players random/test.
    graft(&mut d, &["scoreboard", "players"], &|d, players| {
        let random = d.literal(players, "random");
        let targets = d.argument(random, "targets", HOLDERS);
        let objective = d.argument(targets, "objective", ArgType::Objective);
        let min = d.argument(objective, "min", INT);
        let max = d.argument(min, "max", INT);
        d.executes(max, "scoreboard.players.random");
        // test <targets> <objective> <min|*> [max|*]
        let test = d.literal(players, "test");
        let targets = d.argument(test, "targets", HOLDERS);
        let objective = d.argument(targets, "objective", ArgType::Objective);
        let min = d.argument(objective, "min", INT);
        d.executes(min, "scoreboard.players.test");
        let max = d.argument(min, "max", INT);
        d.executes(max, "scoreboard.players.test");
        let star = d.literal(min, "*");
        d.executes(star, "scoreboard.players.test");
        let star_min = d.literal(objective, "*");
        d.executes(star_min, "scoreboard.players.test");
        let max = d.argument(star_min, "max", INT);
        d.executes(max, "scoreboard.players.test");
        let star = d.literal(star_min, "*");
        d.executes(star, "scoreboard.players.test");
    });
    // Bedrock players get takes a target selector matching many
    // holders (`@a`, `@e[...]`, `@initiator`); the handler resolves
    // every holder and reports each score, beside Java's single
    // holder. (`players list` stays single: its handler reads the
    // token as a literal holder name, not a selector.)
    graft(&mut d, &["scoreboard", "players", "get"], &|d, get| {
        let targets = d.argument(get, "bedrockTargets", HOLDERS);
        let objective = d.argument(targets, "objective", ArgType::Objective);
        d.executes(objective, "scoreboard.players.get");
    });
    // /trigger <objective> add|set with the value defaulted (Bedrock
    // handler defaults it to 1).
    for (word, id) in [("add", "trigger.add"), ("set", "trigger.set")] {
        graft(&mut d, &["trigger", "objective", word], &|d, node| {
            d.executes(node, id);
        });
    }
    // /team leave with no members leaves the sender (Bedrock).
    graft(&mut d, &["team", "leave"], &|d, node| {
        d.executes(node, "team.leave");
    });
    // Lowercase/underscore team-modify aliases the Bedrock handler
    // accepts beside Java's camelCase literals.
    graft(&mut d, &["team", "modify", "team"], &|d, team| {
        for word in ["displayname", "display_name"] {
            let w = d.literal(team, word);
            let text = d.argument(w, "bedrockText", ArgType::Greedy);
            d.executes(text, "team.modify.displayname");
        }
        for word in ["friendlyfire", "friendly_fire"] {
            let w = d.literal(team, word);
            let allowed = d.argument(w, "allowed", ArgType::Bool);
            d.executes(allowed, "team.modify.friendlyfire");
        }
    });
    d
}

/// Canonical spelling of a tree literal / enum token typed in another
/// case (the Bedrock handlers lowercase section/action/option/slot/
/// criteria/color words, so the gate must not reject them for case).
fn canonical_word(token: &str) -> Option<&'static str> {
    // Every canonical word below is ASCII letters/underscores
    // only and at most 22 bytes (`deathmessagevisibility`), so
    // a longer token (a display-text word, a long player name)
    // or a punctuated/digit-bearing one (a quoted name,
    // `Steve-Jobs`, `Abc123`) can never match; reject it before
    // paying for the lowered copy below. One scan both
    // validates the alphabet and spots uppercase.
    if token.len() > 22 {
        return None;
    }
    let mut has_uppercase = false;
    for b in token.bytes() {
        if b.is_ascii_uppercase() {
            has_uppercase = true;
        } else if !b.is_ascii_lowercase() && b != b'_' {
            return None;
        }
    }
    // Allocation-free fast path: a token with no ASCII uppercase
    // is already its own lowercase form, so match it in place;
    // only a mixed/upper-case token pays for the lowered copy.
    let lowered;
    let token = if has_uppercase {
        lowered = token.to_ascii_lowercase();
        lowered.as_str()
    } else {
        token
    };
    Some(match token {
        "scoreboard" => "scoreboard",
        "objectives" => "objectives",
        "players" => "players",
        "list" => "list",
        "add" => "add",
        "remove" => "remove",
        "modify" => "modify",
        "displayname" => "displayname",
        "rendertype" => "rendertype",
        "integer" => "integer",
        "hearts" => "hearts",
        "displayautoupdate" => "displayautoupdate",
        "numberformat" => "numberformat",
        "blank" => "blank",
        "fixed" => "fixed",
        "styled" => "styled",
        "setdisplay" => "setdisplay",
        "set" => "set",
        "get" => "get",
        "reset" => "reset",
        "enable" => "enable",
        "display" => "display",
        "name" => "name",
        "operation" => "operation",
        "random" => "random",
        "test" => "test",
        "ascending" => "ascending",
        "descending" => "descending",
        "belowname" => "belowname",
        "below_name" => "below_name",
        "sidebar" => "sidebar",
        "dummy" => "dummy",
        "trigger" => "trigger",
        // Remaining custom criteria (camelCase in the tree) and
        // the team colour reset literal: the handlers lowercase
        // these words, so any case must reach them (unsupported
        // criteria then fail honestly there, not as syntax).
        "deathcount" => "deathCount",
        "playerkillcount" => "playerKillCount",
        "totalkillcount" => "totalKillCount",
        "health" => "health",
        "food" => "food",
        "air" => "air",
        "armor" => "armor",
        "xp" => "xp",
        "level" => "level",
        "team" => "team",
        "empty" => "empty",
        "join" => "join",
        "leave" => "leave",
        "color" => "color",
        "prefix" => "prefix",
        "suffix" => "suffix",
        "friendlyfire" => "friendlyfire",
        // Underscore team-modify aliases (grafted lowercase
        // literals; the handler lowercases the option word, so
        // `DISPLAY_NAME`/`Friendly_Fire` must canonicalise too).
        "display_name" => "display_name",
        "friendly_fire" => "friendly_fire",
        // Team-modify camelCase literals and their values, typed in
        // any case (the handler lowercases the option word, so the
        // gate must admit these spellings to reach it).
        "seefriendlyinvisibles" => "seeFriendlyInvisibles",
        "nametagvisibility" => "nametagVisibility",
        "deathmessagevisibility" => "deathMessageVisibility",
        "collisionrule" => "collisionRule",
        "never" => "never",
        "always" => "always",
        "hideforotherteams" => "hideForOtherTeams",
        "hideforownteam" => "hideForOwnTeam",
        "pushownteam" => "pushOwnTeam",
        "pushotherteams" => "pushOtherTeams",
        "true" => "true",
        "false" => "false",
        "black" => "black",
        "dark_blue" => "dark_blue",
        "dark_green" => "dark_green",
        "dark_aqua" => "dark_aqua",
        "dark_red" => "dark_red",
        "dark_purple" => "dark_purple",
        "gold" => "gold",
        "gray" => "gray",
        "dark_gray" => "dark_gray",
        "blue" => "blue",
        "green" => "green",
        "aqua" => "aqua",
        "red" => "red",
        "light_purple" => "light_purple",
        "yellow" => "yellow",
        "white" => "white",
        _ => return None,
    })
}

/// Inner text of a fully quoted selector option value
/// (`gamemode="creative"`, `distance="5"`,
/// `scores="{coins=1..}"`): production's selector tokeniser
/// strips the surrounding quotes from every option value before
/// folding it, while Brigadier's enum/number/compound readers
/// stop at the quote, so the gate copy carries the inner text
/// for the tree to judge exactly as the handler folds it.
/// `None` when unquoting would change the option's shape in the
/// gate copy: an empty value, an inner quote, or whitespace/a
/// comma at the value's top level (`name="Steve Jobs"`,
/// `name="a,b"` stay quoted for the placeholder rewrite in
/// [`bedrock_gate_line`]; whitespace/commas inside a nested
/// `{...}`/`[...]` group are the compound's own).
fn unquote_selector_value(value: &str) -> Option<&str> {
    let inner = value.trim().strip_prefix('"')?.strip_suffix('"')?;
    let mut depth = 0i32;
    for ch in inner.chars() {
        match ch {
            '"' => return None,
            '{' | '[' => depth += 1,
            '}' | ']' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            ',' if depth == 0 => return None,
            c if c.is_whitespace() && depth == 0 => return None,
            _ => {}
        }
    }
    (!inner.is_empty() && depth == 0).then_some(inner)
}

/// Canonical spelling of a `sort=` value: the Bedrock selector
/// fold trims and lower-cases the value (surrounding quotes
/// already stripped by the caller, as production strips them)
/// before resolving it, so `Nearest`/`" Nearest "` sort nearest
/// there, while the tree's sort table is lowercase-only and
/// reads no spaces. `None` for junk in any case, so a malformed
/// value stays byte for byte for the tree to reject.
fn canonical_sort_value(value: &str) -> Option<&'static str> {
    let value = value.trim();
    let value = match value
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
    {
        Some(inner) => inner.trim(),
        None => value,
    };
    // Case-insensitive compare in place: the old form built a
    // lowered copy of every mixed/upper-case value just to
    // match it against these four words.
    for word in ["nearest", "furthest", "random", "arbitrary"] {
        if value.eq_ignore_ascii_case(word) {
            return Some(word);
        }
    }
    None
}

/// A repeated selector option value the gate may drop from its copy
/// (the handler still enforces every occurrence: production's
/// selector filter requires each repeated `name=`/`type=`/
/// `gamemode=`/`team=` to hold and folds the rest stricter-wins).
/// Only a value shaped like the option's own syntax may drop; a
/// malformed repeat stays in the copy so the tree rejects the line
/// instead of the placeholder silently widening it.
fn droppable_option_value(key: &str, value: &str) -> bool {
    // A quoted repeat (`gamemode="survival"`, `@s[limit="1"]`)
    // is judged on its inner text, like the kept form.
    let value = unquote_selector_value(value).unwrap_or_else(|| value.trim());
    let word = |v: &str| {
        !v.is_empty()
            && v.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+' | ':')
            })
    };
    let number = |v: &str| {
        v.parse::<f64>().is_ok_and(|n| n.is_finite())
            || v.split_once("..").is_some_and(|(lo, hi)| {
                [lo, hi].iter().all(|bound| {
                    bound.is_empty()
                        || bound.parse::<f64>().is_ok_and(|n| n.is_finite())
                }) && !(lo.is_empty() && hi.is_empty())
            })
    };
    match key {
        // `gamemode=`/`m=` is a closed set, like `sort=` below:
        // only a value the production fold resolves (full name,
        // short form or numeric id, any case, optionally
        // inverted/quoted) may drop. A junk repeat
        // (`gamemode=junk`, `m=3`, `m=default`) stays in the
        // copy so the tree rejects it, instead of the drop
        // admitting a line whose repeat the fold fails closed.
        // Quotes strip only around the whole value, as
        // production strips them (`gamemode=!"survival"` is
        // junk there and stays rejected here too).
        "gamemode" => {
            let v = value.trim();
            let v = match v
                .strip_prefix('"')
                .and_then(|inner| inner.strip_suffix('"'))
            {
                Some(inner) => inner.trim(),
                None => v,
            };
            let v = v.strip_prefix('!').unwrap_or(v).trim();
            super::args::GameMode::from_bedrock_command_name(v).is_some()
        }
        // Invertable options, `type=` also as a `#tag` id; a quoted
        // name/team value may hold spaces.
        "name" | "team" | "type" => {
            let v = value.strip_prefix('!').unwrap_or(value).trim_start();
            let v = v.strip_prefix('#').unwrap_or(v).trim_start();
            word(v)
                || (v.len() > 2
                    && v.starts_with('"')
                    && v.ends_with('"')
                    && !v[1..v.len() - 1].trim().is_empty())
                // `team=` alone is Java's no-team form.
                || (key == "team" && v.is_empty())
        }
        "distance" | "x" | "y" | "z" | "dx" | "dy" | "dz"
        | "x_rotation" | "y_rotation" | "r" | "rm" | "rx" | "rxm"
        | "ry" | "rym" => number(value),
        // Integer options fold through the Java long parser in
        // production (`limit=`/`c=`/`l=`/`lm=` directly,
        // `level=` through its int bounds), so a BMP-digit
        // repeat (`limit=٢`, `level=١..٥`) is as droppable as
        // its ASCII spelling; the `number` fallback keeps the
        // spellings this check already admitted.
        "level" | "l" | "lm" => {
            number(value) || java_int_range_valid(value)
        }
        "limit" => {
            horizon_core::text::parse_java_long(value.trim())
                .is_some_and(|n| n >= 1)
        }
        "c" => {
            horizon_core::text::parse_java_long(value.trim())
                .is_some_and(|n| n != 0)
        }
        // Any case, like the fold (see `canonical_sort_value`):
        // a `sort=Random` repeat / `@s` option drops like its
        // lowercase spelling; junk in any case stays.
        "sort" => canonical_sort_value(value).is_some(),
        // Compound options drop only when every entry is
        // shaped like the kept form the tree judges: a bare
        // `{...=...}` check dropped a malformed repeat
        // (`scores={other=junk}`, `advancements={id=junk}`)
        // and admitted a line whose kept spelling rejects.
        "scores" => scores_value_valid(value),
        "advancements" => advancements_value_valid(value),
        _ => false,
    }
}

/// A `scores=` compound shaped like the kept form: every
/// entry is `objective=range` with a written objective (any
/// spelling the Bedrock tokeniser hands over whole, as in
/// [`placeholder_unquoted_names`], but no whitespace or
/// bracket/quote that would change the compound's shape) and
/// an integer range [`java_int_range_valid`] admits (`+` and
/// BMP-digit bounds included, as the kept form canonicalises
/// them). An empty entry, a missing objective or a junk
/// bound (`{other=junk}`, `{other=}`, `{=1}`,
/// `{other=1,,gems=2}`) is not droppable, so a malformed
/// repeat stays for the tree to reject like its kept form.
fn scores_value_valid(value: &str) -> bool {
    let Some(inner) = value
        .trim()
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
    else {
        return false;
    };
    !inner.trim().is_empty()
        && inner.split(',').all(|entry| {
            entry.split_once('=').is_some_and(|(objective, range)| {
                let objective = objective.trim();
                !objective.is_empty()
                    && !objective.chars().any(|c| {
                        c.is_whitespace()
                            || matches!(c, '{' | '}' | '[' | ']' | '"' | '\'')
                    })
                    && java_int_range_valid(range)
            })
        })
}

/// An `advancements=` compound shaped like the kept form:
/// every top-level entry is `id=true|false` or
/// `id={criteria=true|false, ...}` with identifier-shaped
/// ids/criteria. A junk state (`{id=junk}`,
/// `{id={criteria=junk}}`), a missing side or an unbalanced
/// criteria group is not droppable, so a malformed repeat
/// stays for the tree to reject like its kept form.
fn advancements_value_valid(value: &str) -> bool {
    fn identifier(text: &str) -> bool {
        !text.is_empty()
            && text.chars().all(|c| {
                c.is_ascii_alphanumeric()
                    || matches!(c, '_' | '-' | '.' | ':' | '/')
            })
    }
    fn entry_valid(entry: &str) -> bool {
        entry.split_once('=').is_some_and(|(id, state)| {
            let state = state.trim();
            identifier(id.trim())
                && (matches!(state, "true" | "false")
                    || state
                        .strip_prefix('{')
                        .and_then(|rest| rest.strip_suffix('}'))
                        .is_some_and(|criteria| {
                            !criteria.trim().is_empty()
                                && criteria.split(',').all(|criterion| {
                                    criterion.split_once('=').is_some_and(
                                        |(name, state)| {
                                            identifier(name.trim())
                                                && matches!(
                                                    state.trim(),
                                                    "true" | "false"
                                                )
                                        },
                                    )
                                })
                        }))
        })
    }
    let Some(inner) = value
        .trim()
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
    else {
        return false;
    };
    // Entries split on top-level commas only: a criteria
    // group's own commas sit one brace deep.
    let mut depth = 0i32;
    let mut start = 0;
    for (j, b) in inner.bytes().enumerate() {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            b',' if depth == 0 => {
                if !entry_valid(&inner[start..j]) {
                    return false;
                }
                start = j + 1;
            }
            _ => {}
        }
    }
    depth == 0 && entry_valid(&inner[start..])
}

/// An integer range in the ASCII spelling the tree reads
/// (`١..٥`/`+1..` -> `1..5`/`1..`), when every written bound is
/// a Java long: production folds `level=`/`scores=` bounds
/// through the Java long parser (BMP decimal digits and a
/// leading `+` included), while Brigadier's number reader
/// reads only `[0-9.-]`. `None` for a bare `..`, a junk bound
/// or a second `..`, so a malformed range stays byte for byte
/// for the tree to reject.
fn java_int_range(value: &str) -> Option<String> {
    // One output allocation: bounds stay `i64`s and are written
    // straight into it, instead of a `String` per bound plus the
    // `format!` copy.
    use std::fmt::Write as _;
    let bound = |text: &str| -> Option<Option<i64>> {
        let text = text.trim();
        if text.is_empty() {
            Some(None)
        } else {
            horizon_core::text::parse_java_long(text).map(Some)
        }
    };
    match value.split_once("..") {
        Some((lo, hi)) if !hi.contains("..") => {
            let (lo, hi) = (bound(lo)?, bound(hi)?);
            if lo.is_none() && hi.is_none() {
                return None;
            }
            let mut out = String::new();
            if let Some(lo) = lo {
                let _ = write!(out, "{lo}");
            }
            out.push_str("..");
            if let Some(hi) = hi {
                let _ = write!(out, "{hi}");
            }
            Some(out)
        }
        Some(_) => None,
        None => bound(value)?.map(|n| n.to_string()),
    }
}

/// Whether [`java_int_range`] would rewrite `value`, judged
/// without building the rewritten string: the droppable-repeat
/// check only needs the verdict, and previously allocated the
/// bound strings and the joined range just to drop them.
fn java_int_range_valid(value: &str) -> bool {
    let bound = |text: &str| -> Option<bool> {
        let text = text.trim();
        if text.is_empty() {
            Some(false)
        } else {
            horizon_core::text::parse_java_long(text).map(|_| true)
        }
    };
    match value.split_once("..") {
        Some((lo, hi)) if !hi.contains("..") => {
            matches!((bound(lo), bound(hi)), (Some(lo), Some(hi)) if lo || hi)
        }
        Some(_) => false,
        None => bound(value) == Some(true),
    }
}

/// Whether `value` is already exactly the spelling
/// [`java_int_range`] would return for it (`5`, `-5`, `1..5`,
/// `..5`, `5..`): no `+`, no spaces, no leading zeros, no
/// `-0`, no BMP digits, and every written bound inside `i64`
/// (an out-of-range bound is malformed, not canonical, so a
/// `scores=` entry holding one still fails the whole rewrite
/// in [`normalize_numeric_value`] instead of riding along
/// beside a rewritten sibling entry). Judged without
/// allocating, so the common already-canonical kept option
/// (`limit=1`, `level=1..5`, `scores={coins=1..}`) does not
/// build the rewritten string just to compare it byte for
/// byte against the input and drop it.
fn is_canonical_java_int_range(value: &str) -> bool {
    fn bound(text: &str) -> bool {
        let digits = text.strip_prefix('-').unwrap_or(text);
        // `-0` canonicalises to `0`, so it is not canonical.
        text != "-0"
            && !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
            && (digits.len() == 1 || !digits.starts_with('0'))
            && text.parse::<i64>().is_ok()
    }
    match value.split_once("..") {
        Some((lo, hi)) if !hi.contains("..") => {
            (lo.is_empty() || bound(lo))
                && (hi.is_empty() || bound(hi))
                && !(lo.is_empty() && hi.is_empty())
        }
        Some(_) => false,
        None => bound(value),
    }
}

/// Numeric selector value in the spelling the tree reads for
/// the gate copy: a `+`-signed value with the sign stripped
/// (`distance=+5`, `limit=+2`, `r=+5`,
/// `scores={coins=+1..+5}`) and, for the integer options
/// production folds through the Java long parser, BMP decimal
/// digits canonicalised (`limit=٢`, `level=١..٥`,
/// `scores={coins=١..٥}`; the double options stay ASCII-only,
/// as production's Java double parser is). Brigadier's number
/// reader stops at both spellings (the same split as the score
/// integers in [`command_id`]). Only a value that is a valid
/// finite number/range once rewritten is rewritten; anything
/// else stays byte for byte so the tree still rejects it
/// instead of the rewrite widening the selector.
fn normalize_numeric_value(key: &str, value: &str) -> Option<String> {
    // The text with a `+` at byte `at` dropped, when a digit (or
    // `.digit`) follows it.
    fn strip_at(text: &str, at: usize) -> Option<String> {
        let rest = text[at..].strip_prefix('+')?;
        let digit = rest
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_digit())
            || rest.strip_prefix('.').is_some_and(|r| {
                r.bytes().next().is_some_and(|b| b.is_ascii_digit())
            });
        digit.then(|| format!("{}{rest}", &text[..at]))
    }
    // Whether [`strip_at`] would rewrite at byte `at`, judged
    // without building the stripped string.
    fn strippable_at(text: &str, at: usize) -> bool {
        let Some(rest) = text[at..].strip_prefix('+') else {
            return false;
        };
        rest.bytes().next().is_some_and(|b| b.is_ascii_digit())
            || rest.strip_prefix('.').is_some_and(|r| {
                r.bytes().next().is_some_and(|b| b.is_ascii_digit())
            })
    }
    // Byte index just past any spaces/tabs at `at` (the Bedrock
    // selector resolver trims around option values and bounds).
    fn skip_spaces(text: &str, at: usize) -> usize {
        at + text[at..].len()
            - text[at..].trim_start_matches([' ', '\t']).len()
    }
    if key == "scores" {
        // Each entry's bound side (after its first `=`) is an
        // integer range; objective names keep their spelling.
        // The tree still judges the rewritten bounds, so a
        // malformed one (`+junk`, `++1`) stays rejected.
        let inner = value
            .trim()
            .strip_prefix('{')?
            .strip_suffix('}')?;
        // Built in one buffer: a `Vec` of per-entry `format!`
        // strings plus the `join` copy allocated once per entry
        // on top of the result.
        let mut out = String::with_capacity(value.len());
        out.push('{');
        for (n, entry) in inner.split(',').enumerate() {
            let (objective, range) = entry.split_once('=')?;
            if n > 0 {
                out.push(',');
            }
            out.push_str(objective.trim());
            out.push('=');
            // An already-canonical bound rides in place; only
            // a bound that actually rewrites (`+1`, `١..٥`,
            // spaced) builds its replacement string.
            if is_canonical_java_int_range(range) {
                out.push_str(range);
            } else {
                out.push_str(&java_int_range(range)?);
            }
        }
        out.push('}');
        return (out != value).then_some(out);
    }
    // Integer options: the whole value is a Java-long integer
    // or range, canonicalised in one step (this also strips a
    // leading `+`, as the double path below does).
    if matches!(key, "limit" | "c" | "level" | "l" | "lm") {
        // Already canonical: `java_int_range` would return the
        // input byte for byte and the comparison below would
        // drop it, so return the same `None` without building
        // it (the kept `limit=1`/`level=1..5` common case).
        if is_canonical_java_int_range(value) {
            return None;
        }
        let out = java_int_range(value)?;
        return (out != value && droppable_option_value(key, &out))
            .then_some(out);
    }
    if !matches!(
        key,
        "distance"
            | "level"
            | "x"
            | "y"
            | "z"
            | "dx"
            | "dy"
            | "dz"
            | "x_rotation"
            | "y_rotation"
            | "limit"
            | "c"
            | "r"
            | "rm"
            | "l"
            | "lm"
            | "rx"
            | "rxm"
            | "ry"
            | "rym"
    ) {
        return None;
    }
    // No strippable `+` at the value or after its `..`: the
    // old form still copied the value (`distance=5`, the
    // common kept option) only to compare it against itself
    // and return `None`. Probe both spots in place first;
    // when the leading strip fires, the range strip below
    // re-probes the rewritten text exactly as before.
    if !strippable_at(value, skip_spaces(value, 0))
        && !value.find("..").is_some_and(|off| {
            strippable_at(value, skip_spaces(value, off + 2))
        })
    {
        return None;
    }
    let mut out = strip_at(value, skip_spaces(value, 0))
        .unwrap_or_else(|| value.to_owned());
    if let Some(off) = out.find("..") {
        let at = skip_spaces(&out, off + 2);
        if let Some(stripped) = strip_at(&out, at) {
            out = stripped;
        }
    }
    (out != value && droppable_option_value(key, &out)).then_some(out)
}

/// The known selector option a case-variant/malformed-quoted key
/// names (`TYPE`, `Family`, `''type''`), mirroring
/// production's `dropped_known_key` in `selector.rs`: trim matched
/// or stray quotes off both ends and lower-case, and the result
/// must be a known option the exact-lowercase parser (or the
/// verbatim parked-key lookup) does not read under the written
/// spelling. Such a key fails closed in production (match-none),
/// so the handler still runs the line; the gate must admit it
/// like `haspermission=` instead of rejecting it as syntax.
/// `None` for the exact spelling (already read as that option),
/// an unknown key, or whitespace inside the quotes (`" TYPE "`
/// stays part of the name upstream and matches nothing).
fn case_variant_option_key(key: &str, bare_key: &str) -> Option<&'static str> {
    let normalized = key.trim_matches(['"', '\'']);
    // Fast path: the exact lowercase spelling needs no rewrite
    // and allocates nothing.
    if normalized == bare_key
        && !normalized.bytes().any(|b| b.is_ascii_uppercase())
    {
        return None;
    }
    // Every known key below is ASCII letters/underscores only
    // and at most 13 bytes (`haspermission`), so a longer or
    // punctuated key can never match; reject it before the
    // table scan below.
    if normalized.len() > 13
        || !normalized
            .bytes()
            .all(|b| b.is_ascii_alphabetic() || b == b'_')
    {
        return None;
    }
    // Matched case-insensitively in place: the old form built
    // a lowered copy of every variant/malformed-quoted key
    // (`TYPE`, `''type''`) just to match it against this
    // table. The length check inside `eq_ignore_ascii_case`
    // rejects most entries without touching their bytes.
    let known = [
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
        "c",
        "r",
        "rm",
        "l",
        "lm",
        "m",
        "rx",
        "rxm",
        "ry",
        "rym",
        "family",
        "hasitem",
        "haspermission",
        "has_property",
    ]
    .into_iter()
    .find(|known| normalized.eq_ignore_ascii_case(known))?;
    (bare_key != known).then_some(known)
}

/// A case-variant option value shaped like that option's own
/// syntax, so carrying the lowercase key into the gate copy
/// never widens a malformed line into validity: the repeatable
/// options reuse [`droppable_option_value`], the Bedrock-only
/// options reuse the shape checks their drop applies, and
/// `tag=`/`nbt=`/`predicate=` take their word/compound/
/// identifier shapes. Anything else stays byte for byte for
/// the tree to reject.
fn case_variant_option_value_valid(key: &str, value: &str) -> bool {
    let value = unquote_selector_value(value).unwrap_or_else(|| value.trim());
    let word = |v: &str| {
        !v.is_empty()
            && v.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+' | ':')
            })
    };
    match key {
        "tag" => {
            let v = value.strip_prefix('!').unwrap_or(value).trim();
            v.is_empty() || word(v)
        }
        "nbt" => {
            let v = value.strip_prefix('!').unwrap_or(value).trim();
            v.len() >= 2 && v.starts_with('{') && v.ends_with('}')
        }
        "predicate" => {
            let v = value.strip_prefix('!').unwrap_or(value).trim();
            word(v)
        }
        "family" => {
            let v = value.strip_prefix('!').unwrap_or(value).trim();
            word(v)
        }
        "hasitem" => {
            (value.starts_with('{') && value.ends_with('}')
                || value.starts_with("[{") && value.ends_with("}]"))
                && value.contains('=')
        }
        "haspermission" | "has_property" => {
            value.len() > 2
                && value.starts_with('{')
                && value.ends_with('}')
                && bedrock_compound_entries_valid(&value[1..value.len() - 1])
        }
        // `m=` validates as the gamemode it aliases.
        "m" => droppable_option_value("gamemode", value),
        _ => droppable_option_value(key, value),
    }
}

/// The gate copy with selector options the strict Java selector
/// parser calls inapplicable dropped, where the Bedrock resolver
/// already accepts and enforces them: a repeated option
/// (`type=zombie,type=!skeleton`, `name=Alice,name=!Bob`,
/// `gamemode=creative,m=!spectator`, a second `distance=`/`limit=`/
/// `scores=`...; `tag=`/`nbt=`/`predicate=`/`family=`/`hasitem=`/
/// `haspermission=`/`has_property=` repeats are already admitted
/// or dropped elsewhere and stay),
/// and `limit=`/`sort=`/`c=` on `@s`, which Bedrock takes on any
/// selector kind. Only the first occurrence stays for the tree to
/// judge; each dropped repeat must pass
/// [`droppable_option_value`]. A kept option's fully quoted value
/// is unquoted by [`unquote_selector_value`] (production strips
/// the quotes before folding; the tree judges the inner text),
/// its `+`-signed numeric value is canonicalised by
/// [`normalize_numeric_value`] under the same validation, and a
/// kept `sort=` value is lower-cased by
/// [`canonical_sort_value`] (the fold lower-cases it, the tree's
/// sort table does not), and a case-variant/malformed-quoted
/// known key (`TYPE=`/`Family=`/`''type''=`, fail-closed in
/// production) is carried under its lowercase spelling when its
/// value is shaped like that option's syntax (see
/// [`case_variant_option_key`]), so mixed-case repeats and
/// `@s`-inapplicable spellings drop like the exact forms. A
/// selector with nothing dropped, unquoted or stripped is copied
/// byte for byte.
fn drop_repeated_selector_options(line: &str) -> std::borrow::Cow<'_, str> {
    // No selector token can start without `@`, and every
    // rewrite below happens inside a selector's `[...]`
    // options, so a line with no `@` or no `[` (the common
    // bare `@a`/`@s` holder) borrows instead of allocating a
    // copy and pushing it char by char only to return it
    // byte-identical.
    if !line.contains('@') || !line.contains('[') {
        return std::borrow::Cow::Borrowed(line);
    }
    let bytes = line.as_bytes();
    // Lazy output: a bracketed selector with nothing to drop,
    // unquote or normalise (the common `@a[type=zombie]` gate
    // miss) borrows the line instead of allocating a copy and
    // pushing it char by char only to return it byte-identical.
    // The copy is allocated at the first selector that actually
    // rewrites, seeded with the unchanged prefix before it.
    let mut out: Option<String> = None;
    let mut i = 0;
    while i < bytes.len() {
        // A selector token at a token boundary: `@` + a kind the
        // production resolver knows + balanced `[...]` options.
        let kind_end = (bytes[i] == b'@'
            && (i == 0 || matches!(bytes[i - 1], b' ' | b'\t')))
        .then(|| {
            let mut end = i + 1;
            while bytes.get(end).is_some_and(u8::is_ascii_alphabetic) {
                end += 1;
            }
            end
        })
        .filter(|&end| {
            ["a", "e", "n", "p", "r", "s", "initiator"]
                .iter()
                .any(|kind| line[i + 1..end].eq_ignore_ascii_case(kind))
                && bytes.get(end) == Some(&b'[')
        });
        let Some(kind_end) = kind_end else {
            let ch_len = line[i..].chars().next().map_or(1, char::len_utf8);
            if let Some(out) = &mut out {
                out.push_str(&line[i..i + ch_len]);
            }
            i += ch_len;
            continue;
        };
        // Option segments split on top-level commas (quotes and
        // nested `{...}`/`[...]` groups may hold commas).
        let mut segments: Vec<&str> = Vec::new();
        let mut depth = 0i32;
        let mut in_string = false;
        let mut escaped = false;
        let mut start = kind_end + 1;
        let mut j = start;
        let mut closed = false;
        while j < bytes.len() {
            match bytes[j] {
                b'\\' if in_string => escaped = !escaped,
                b'"' if !escaped => in_string = !in_string,
                b'{' | b'[' if !in_string => depth += 1,
                b'}' if !in_string => depth -= 1,
                b']' if !in_string && depth == 0 => {
                    segments.push(&line[start..j]);
                    closed = true;
                    break;
                }
                b']' if !in_string => depth -= 1,
                b',' if !in_string && depth == 0 => {
                    segments.push(&line[start..j]);
                    start = j + 1;
                }
                _ => escaped = false,
            }
            if bytes[j] != b'\\' {
                escaped = false;
            }
            j += 1;
        }
        if !closed {
            // Unterminated selector: copy through for the tree
            // (or keep borrowing when nothing rewrote yet).
            if let Some(out) = &mut out {
                out.push_str(&line[i..]);
            }
            break;
        }
        let is_self = line[i + 1..kind_end].eq_ignore_ascii_case("s");
        // Repeatable options seen so far, one bit each (see
        // `repeat_bit` below): a `Vec<&str>` here allocated on
        // every bracketed selector and rescanned linearly per
        // segment, for a closed set of 19 names.
        let mut seen: u32 = 0;
        // Unchanged segments borrow in place; only a rewritten
        // segment allocates its replacement string. Sized once
        // for every segment so a many-option selector does not
        // grow it by repeated reallocation.
        let mut kept: Vec<std::borrow::Cow<'_, str>> =
            Vec::with_capacity(segments.len());
        let mut dropped = false;
        for segment in &segments {
            let (key, value) = match segment.split_once('=') {
                Some((key, value)) => (key.trim(), value),
                None => ("", ""),
            };
            // `m=` is the same option as `gamemode=` to both the
            // strict parser and the Bedrock fold. A quoted key
            // (`"type"=`, `'limit'=`) is that option to both too
            // (the strict parser's `read_string` key, production's
            // `bedrock_key`), so repeats/inapplicable drops judge
            // the inner name; whitespace inside the quotes stays
            // part of the name and matches nothing, as upstream.
            let bare_key = match key.as_bytes() {
                [b'"', .., b'"'] | [b'\'', .., b'\''] if key.len() >= 2 => {
                    &key[1..key.len() - 1]
                }
                _ => key,
            };
            // A case-variant/malformed-quoted known key names
            // that option for repeat/inapplicable judging too
            // (`type=zombie,TYPE=!skeleton` is a repeat,
            // `@s[LIMIT=1]` is inapplicable), and a kept one is
            // carried under the lowercase spelling when its
            // value validates; a malformed value keeps the
            // written key so the tree still rejects the line.
            let variant_key = case_variant_option_key(key, bare_key);
            let effective_key = variant_key.unwrap_or(bare_key);
            let canonical = if effective_key == "m" {
                "gamemode"
            } else {
                effective_key
            };
            let out_key = match variant_key {
                Some(known)
                    if case_variant_option_value_valid(known, value) =>
                {
                    known
                }
                _ => key,
            };
            let repeat_bit: u32 = match canonical {
                "name" => 1 << 0,
                "team" => 1 << 1,
                "type" => 1 << 2,
                "gamemode" => 1 << 3,
                "distance" => 1 << 4,
                "level" => 1 << 5,
                "x" => 1 << 6,
                "y" => 1 << 7,
                "z" => 1 << 8,
                "dx" => 1 << 9,
                "dy" => 1 << 10,
                "dz" => 1 << 11,
                "x_rotation" => 1 << 12,
                "y_rotation" => 1 << 13,
                "limit" => 1 << 14,
                "sort" => 1 << 15,
                "c" => 1 << 16,
                "scores" => 1 << 17,
                "advancements" => 1 << 18,
                _ => 0,
            };
            let inapplicable_on_self =
                is_self && matches!(canonical, "limit" | "sort" | "c");
            if repeat_bit != 0
                && (seen & repeat_bit != 0 || inapplicable_on_self)
                && droppable_option_value(canonical, value)
            {
                dropped = true;
                continue;
            }
            // Marked only for a kept segment, exactly as the
            // old `seen.push`: a dropped `@s`-inapplicable
            // option must not make its next occurrence a
            // "repeat" judged any differently.
            seen |= repeat_bit;
            // A fully quoted value is carried unquoted (see
            // `unquote_selector_value`), then a `+`-signed
            // numeric inner value is sign-stripped as usual;
            // anything else stays byte for byte.
            let unquoted = unquote_selector_value(value);
            let effective = unquoted.unwrap_or(value);
            // A kept `sort=` is carried in the lowercase
            // spelling the tree reads (the fold lower-cases it;
            // see `canonical_sort_value`); junk stays as written.
            if canonical == "sort"
                && let Some(sort) = canonical_sort_value(effective)
            {
                let rewritten = format!("{out_key}={sort}");
                if rewritten == *segment {
                    kept.push(std::borrow::Cow::Borrowed(*segment));
                } else {
                    dropped = true;
                    kept.push(std::borrow::Cow::Owned(rewritten));
                }
                continue;
            }
            match normalize_numeric_value(canonical, effective) {
                Some(stripped) => {
                    dropped = true;
                    kept.push(std::borrow::Cow::Owned(format!(
                        "{out_key}={stripped}"
                    )));
                }
                None if unquoted.is_some() => {
                    dropped = true;
                    kept.push(std::borrow::Cow::Owned(format!(
                        "{out_key}={effective}"
                    )));
                }
                None if out_key != key => {
                    dropped = true;
                    kept.push(std::borrow::Cow::Owned(format!(
                        "{out_key}={value}"
                    )));
                }
                None => kept.push(std::borrow::Cow::Borrowed(*segment)),
            }
        }
        if dropped {
            let out = out.get_or_insert_with(|| {
                let mut buf = String::with_capacity(line.len());
                buf.push_str(&line[..i]);
                buf
            });
            out.push_str(&line[i..=kind_end]);
            // Written straight into `out`: `kept.join(",")`
            // allocated an intermediate copy of every kept
            // segment on each selector rewrite.
            for (n, segment) in kept.iter().enumerate() {
                if n > 0 {
                    out.push(',');
                }
                out.push_str(segment);
            }
            out.push(']');
        } else if let Some(out) = &mut out {
            out.push_str(&line[i..=j]);
        }
        i = j + 1;
    }
    match out {
        Some(out) => std::borrow::Cow::Owned(out),
        None => std::borrow::Cow::Borrowed(line),
    }
}

/// Every top-level entry of a Bedrock selector compound
/// (`{camera=enabled,movement=disabled}`,
/// `{wiki:property=!true}`) is a `key=value` pair with both
/// sides written: the shape check the gate applies before
/// dropping a `haspermission=`/`has_property=` option from its
/// copy, so a malformed compound (`{}`, `{=}`, `{camera=}`,
/// a trailing comma) stays in the copy and the tree rejects
/// the line instead of the drop silently widening it. Commas
/// inside nested groups or quoted strings do not split entries;
/// the entries' meaning stays owned by the selector resolver.
fn bedrock_compound_entries_valid(inner: &str) -> bool {
    // Entries are judged as their closing comma is reached
    // instead of collected into a `Vec` first: same verdict
    // (any malformed entry, unterminated string or unbalanced
    // group is `false`), no allocation, and a malformed early
    // entry fails without scanning the rest.
    fn entry_valid(segment: &str) -> bool {
        segment.split_once('=').is_some_and(|(key, value)| {
            let key = key.trim();
            !key.is_empty()
                && key.chars().all(|c| {
                    c.is_ascii_alphanumeric()
                        || matches!(c, '_' | '-' | '.' | ':')
                })
                && !value.trim().is_empty()
        })
    }
    let bytes = inner.as_bytes();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    let mut start = 0;
    for (j, &b) in bytes.iter().enumerate() {
        match b {
            b'\\' if in_string => escaped = !escaped,
            b'"' if !escaped => in_string = !in_string,
            b'{' | b'[' if !in_string => depth += 1,
            b'}' | b']' if !in_string => {
                depth -= 1;
                // An unmatched closer is unbalanced even when a
                // later opener brings the depth back to zero
                // (`camera=enabled},movement={disabled`): the
                // old form only checked the final depth, so
                // that compound judged valid and its option
                // dropped/carried as if well-formed.
                if depth < 0 {
                    return false;
                }
            }
            b',' if !in_string && depth == 0 => {
                if !entry_valid(&inner[start..j]) {
                    return false;
                }
                start = j + 1;
            }
            _ => {}
        }
        if b != b'\\' {
            escaped = false;
        }
    }
    !in_string && depth == 0 && entry_valid(&inner[start..])
}

/// A statistic criteria token (`minecraft.custom:minecraft.jump`,
/// `mined:stone`) in any case: the handler resolves criteria
/// through `bedrock_criteria`, which lower-cases the whole token
/// before `criteria_by_name`, so every case spelling reaches it
/// (and an unsupported statistic then fails there honestly, like
/// the camelCase custom criteria in [`canonical_word`], not as a
/// syntax error at this gate). The type part is a stat type with
/// an optional `minecraft.`/empty namespace, exactly the forms
/// `criteria_by_name`'s `bySeparator` reading resolves; the key
/// part is identifier-shaped (a second `:` or junk punctuation
/// stays the tree's to reject).
fn is_stat_criteria_token(token: &str) -> bool {
    // Judged case-insensitively in place: the old form built a
    // lowered copy of every capitalised `a:b` token (a name
    // token included) just to match the type part below. The
    // key check already admits ASCII uppercase, so no part of
    // the verdict needs the lowered spelling.
    let Some((ty, key)) = token.split_once(':') else {
        return false;
    };
    let ty = if ty
        .get(..10)
        .is_some_and(|head| head.eq_ignore_ascii_case("minecraft."))
    {
        &ty[10..]
    } else {
        ty.strip_prefix('.').unwrap_or(ty)
    };
    [
        "mined",
        "crafted",
        "used",
        "broken",
        "picked_up",
        "dropped",
        "killed",
        "killed_by",
        "custom",
    ]
    .iter()
    .any(|word| ty.eq_ignore_ascii_case(word))
        && !key.is_empty()
        && key.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/')
        })
}

/// Unquoted name tokens holding a character Brigadier's word
/// reader stops at (`a:b`, `a/b`, `O'Brien`, an emoji-suffixed
/// name) replaced by the same placeholder word as a quoted name:
/// the Bedrock tokeniser hands the handler the whole token and
/// it stores/compares it verbatim as the objective/team/holder
/// name, and the quoted spelling of the same name already passes
/// this gate, so the unquoted spelling must not be the one form
/// rejected. The placeholder is only valid where a name is
/// expected, so such a token in a literal/enum/integer/bool/
/// operation slot (`dummy!`, `sidebar!`, `5!`, `+=!`) is still
/// rejected by the tree. A closing bracket alone (`a]b`, `a}b`)
/// placeholders too: the Bedrock tokeniser clamps its depth at
/// zero on an unmatched closer, so the token stays whole and
/// the next token stays separate, exactly like `a:b`. An
/// opening bracket or a quote instead merges the following
/// whitespace into the handler's token, so selector/component/
/// quoted tokens (starting `@`/`{`/`[`/quote, or holding an
/// opening bracket/quote), the `*` wildcard, pure operation
/// tokens (`+=`, `><`) and statistic criteria (judged by the
/// tree after the case fold in [`command_id`]) are left byte
/// for byte, as is every token inside selector brackets, a
/// component/SNBT group or a quoted
/// string (depth/quote tracked across tokens, so a spaced
/// `@a[ type=zombie, name=Bob ]` or `{ text: Coins }` keeps its
/// inner tokens for the tree/selector rewrites to judge).
fn placeholder_unquoted_names(line: &str) -> std::borrow::Cow<'_, str> {
    // A placeholder needs a character Brigadier's word reader
    // stops at; a line of only whitespace and allowed unquoted
    // characters borrows instead of copying token by token.
    if line.chars().all(|c| {
        c.is_whitespace() || super::Reader::is_allowed_in_unquoted(c)
    }) {
        return std::borrow::Cow::Borrowed(line);
    }
    // Lazy output, as in `drop_repeated_selector_options`: a
    // line whose disallowed characters all sit inside a
    // selector/component/quoted token (nothing placeholders)
    // borrows instead of allocating a byte-identical copy.
    // The copy is allocated at the first placeholdered token,
    // seeded with the unchanged prefix before it.
    let mut out: Option<String> = None;
    let mut rest = line;
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    while !rest.is_empty() {
        let ws_len = rest.len() - rest.trim_start().len();
        if let Some(out) = &mut out {
            out.push_str(&rest[..ws_len]);
        }
        rest = &rest[ws_len..];
        if rest.is_empty() {
            break;
        }
        let token_start = line.len() - rest.len();
        let tok_len = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let token = &rest[..tok_len];
        rest = &rest[tok_len..];
        let placeholder = depth == 0
            && !in_string
            && token != "*"
            && !is_stat_criteria_token(token)
            && !token.starts_with(['@', '{', '[', '"', '\''])
            && !token.contains(['[', '{', '"'])
            && token
                .chars()
                .any(|c| c.is_alphanumeric() || !c.is_ascii())
            && !token
                .chars()
                .all(|c| matches!(c, '=' | '<' | '>' | '+' | '-' | '*' | '/' | '%'))
            && token
                .chars()
                .any(|c| !super::Reader::is_allowed_in_unquoted(c));
        if placeholder {
            let out = out.get_or_insert_with(|| {
                let mut buf = String::with_capacity(line.len());
                buf.push_str(&line[..token_start]);
                buf
            });
            out.push_str("quoted");
        } else if let Some(out) = &mut out {
            out.push_str(token);
        }
        for ch in token.chars() {
            if in_string {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    in_string = false;
                }
            } else {
                match ch {
                    '"' => in_string = true,
                    '{' | '[' => depth += 1,
                    // Clamp like the Bedrock tokeniser: an
                    // unmatched closer (`a]b`) must not drive
                    // the depth negative and suppress the
                    // placeholder for every later name token.
                    '}' | ']' => depth = (depth - 1).max(0),
                    _ => {}
                }
            }
        }
    }
    match out {
        Some(out) => std::borrow::Cow::Owned(out),
        None => std::borrow::Cow::Borrowed(line),
    }
}

/// The line rewritten for the gate only (the handler still runs the
/// original): Bedrock surface the Java tree cannot read but the
/// Bedrock handlers already accept.
///
/// - A fully quoted token (the Bedrock tokeniser keeps the quotes,
///   and a quoted objective/team/player name may contain spaces) is
///   parsed through a placeholder word, like `tree_extra` does for
///   name commands; the placeholder is only valid where a name is
///   expected, so quoted literals/numbers are still rejected. A
///   quoted boolean in any case (`"TRUE"`) placeholders as the
///   bare lowercase word instead, the value the handler folds it
///   to, so it also parses in a bool slot.
///   Quotes inside a component/SNBT value are left alone. An
///   unquoted name token Brigadier's word reader cannot hold
///   whole (`a:b`, an emoji-suffixed name) placeholders the same
///   way via [`placeholder_unquoted_names`].
/// - The Bedrock-only selector options `family=`/`hasitem=` (no
///   Horizon field; `src/commands.rs` enforces them beside the
///   selector record) and `haspermission=`/`has_property=` (no
///   Horizon field either; the selector fold fails them closed,
///   match-none, as the caller has no permission/property
///   snapshot to enforce them) are dropped from the gate copy,
///   quoted keys included (`"family"=`/`'hasitem'=` read as
///   those options to production and fail closed beside the
///   record, so they drop here like the bare spellings);
///   their internals stay owned by the selector resolver, so
///   dropping them here never widens the selector the handler
///   runs. An empty or malformed value is not dropped, so the
///   gate still rejects it.
/// - Repeated selector options and `limit=`/`sort=`/`c=` on `@s`
///   are dropped from the gate copy by
///   [`drop_repeated_selector_options`] under the same rule: only
///   a validated repeat drops, the handler enforces the original.
///   The same pass sign-strips a kept option's validated
///   numeric value (`distance=+5`, `limit=٢`, `scores={a=١..}`).
///
/// `None` when nothing needed rewriting.
fn bedrock_gate_line(line: &str, bool_word: bool) -> Option<String> {
    // Repeated/inapplicable selector options first, so the
    // Bedrock-only-option and quoted-name rewrites below see the
    // selector the tree will judge.
    let harmonized = drop_repeated_selector_options(line);
    let harmonized = placeholder_unquoted_names(&harmonized);
    let mut changed = harmonized.as_ref() != line;
    // Fast path: with no quoted token and no Bedrock-only option
    // name anywhere, the rewrite loop below can only copy the
    // harmonized line verbatim, so skip building a third copy.
    if !harmonized.contains('"')
        && !["family", "hasitem", "haspermission", "has_property"]
            .iter()
            .any(|opt| harmonized.contains(opt))
    {
        return changed.then(|| harmonized.into_owned());
    }
    let line: &str = &harmonized;
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    // Incremental state of `out` for the option drop below: the
    // unclosed-`{` depth (quoted braces excluded) and the last
    // non-whitespace char. Tracking both as chars are appended
    // keeps this pass linear; rescanning `out` (and `trim_end`)
    // at every position made long selector/display lines
    // quadratic. Dropped options and placeholder words never
    // enter `out`, so they never touch this state, exactly as
    // the rescan saw it.
    let mut brace_depth = 0i32;
    let mut out_in_string = false;
    let mut out_escaped = false;
    let mut prev_non_ws: Option<char> = None;
    fn track(
        ch: char,
        brace_depth: &mut i32,
        in_string: &mut bool,
        escaped: &mut bool,
        prev_non_ws: &mut Option<char>,
    ) {
        if !ch.is_whitespace() {
            *prev_non_ws = Some(ch);
        }
        if *in_string {
            if *escaped {
                *escaped = false;
            } else if ch == '\\' {
                *escaped = true;
            } else if ch == '"' {
                *in_string = false;
            }
        } else {
            match ch {
                '"' => *in_string = true,
                '{' => *brace_depth += 1,
                '}' => *brace_depth -= 1,
                _ => {}
            }
        }
    }
    while i < bytes.len() {
        // Quoted token at a token boundary (start, after whitespace,
        // or a selector `name="..."` value).
        if bytes[i] == b'"'
            && (i == 0 || matches!(bytes[i - 1], b' ' | b'\t' | b'='))
        {
            let mut j = i + 1;
            let mut closed = false;
            while j < bytes.len() {
                match bytes[j] {
                    b'\\' => j += 1,
                    b'"' => {
                        closed = true;
                        break;
                    }
                    _ => {}
                }
                j += 1;
            }
            let after_ok = j + 1 >= bytes.len()
                || matches!(bytes[j + 1], b' ' | b'\t' | b',' | b']');
            // A quoted selector option key (`@a[ "family" = ...]`)
            // is not a name token: leave it for the Bedrock-only
            // option drop below / the tree's own quoted-key read.
            let mut probe = j + 1;
            while matches!(bytes.get(probe), Some(b' ' | b'\t')) {
                probe += 1;
            }
            let option_key = closed
                && bytes.get(probe) == Some(&b'=')
                && matches!(prev_non_ws, Some('[' | ','));
            if closed
                && after_ok
                && !option_key
                && !line[i + 1..j].trim().is_empty()
            {
                // A quoted boolean (`"true"`, `"TRUE"`) is a
                // boolean value to the handler (it strips the
                // quotes and lower-cases, and Brigadier's bool
                // reader admits the quoted form), not a name:
                // placeholdering it as `quoted` rejected it
                // whenever another rewrite (a quoted team name)
                // forced the gate copy, and in any case for the
                // upper-case spelling. Carry the bare lowercase
                // word instead — it is still a valid name
                // placeholder where a name is expected, and
                // still fails literal/enum/integer/operation
                // slots. Any other quoted token keeps the
                // `quoted` placeholder, so `"yes"` in a bool
                // slot stays rejected. The bare word is not a
                // component string, though, so `command_id`
                // retries with `bool_word` off (the old
                // `quoted` placeholder) when this copy does
                // not parse: a quoted boolean in a component
                // slot beside a quoted name still parses.
                let inner = &line[i + 1..j];
                let placeholder = if bool_word
                    && inner.eq_ignore_ascii_case("true")
                {
                    "true"
                } else if bool_word
                    && inner.eq_ignore_ascii_case("false")
                {
                    "false"
                } else {
                    "quoted"
                };
                out.push_str(placeholder);
                for ch in placeholder.chars() {
                    track(
                        ch,
                        &mut brace_depth,
                        &mut out_in_string,
                        &mut out_escaped,
                        &mut prev_non_ws,
                    );
                }
                i = j + 1;
                changed = true;
                continue;
            }
        }
        // Bedrock-only selector option after `[` or `,`, at the
        // selector's top level only: a `family=` inside a nested
        // compound (`scores={family=...}`, `nbt={...}`) is not the
        // Bedrock option and must stay for the tree to judge.
        // The Bedrock selector resolver trims key and value, so
        // spaces around the `=` are part of the accepted surface.
        // The drop only ever fires right after `[`/`,` (modulo
        // spaces), so probe for an option name only there.
        let option = if matches!(prev_non_ws, Some('[' | ',')) {
            ["family", "hasitem", "haspermission", "has_property"]
                .iter()
                .find_map(|opt| {
                    // Quoted key (`"family"=`, `'hasitem'=`) reads as
                    // that option to production (and fails closed
                    // beside the record), so it drops like the bare
                    // spelling; whitespace inside the quotes is part
                    // of the name and matches nothing, as upstream.
                    let (rest, quote) = match line[i..].as_bytes().first() {
                        Some(b'"') => (&line[i + 1..], Some('"')),
                        Some(b'\'') => (&line[i + 1..], Some('\'')),
                        _ => (&line[i..], None),
                    };
                    let rest = rest.strip_prefix(opt)?;
                    let rest = match quote {
                        Some(q) => rest.strip_prefix(q)?,
                        None => rest,
                    };
                    let rest = rest.trim_start_matches([' ', '\t']);
                    let rest = rest.strip_prefix('=')?;
                    let rest = rest.trim_start_matches([' ', '\t']);
                    Some((*opt, line.len() - rest.len()))
                })
        } else {
            None
        };
        // Unclosed `{` in the gate copy so far (quoted braces do
        // not count) means this option sits inside a compound.
        let nested = option.is_some() && brace_depth > 0;
        if let Some((opt, value_start)) = option
            && !nested
        {
            // The Bedrock selector resolver strips surrounding
            // quotes from option values (`family="monster"`,
            // `hasitem="{item=stone}"`), so a quoted value is
            // judged on its inner text and dropped with its quotes.
            let (value_start, quote_close) = if bytes.get(value_start) == Some(&b'"') {
                match line[value_start + 1..].find('"') {
                    Some(off) => (value_start + 1, Some(value_start + 1 + off)),
                    None => (value_start, None),
                }
            } else {
                (value_start, None)
            };
            let value_end = if opt != "family" {
                // Balanced `{...}` — plus the Bedrock array
                // `[{...},{...}]` for `hasitem=` only, the one
                // option Bedrock writes that way (nested groups,
                // quoted strings); mismatched closers are
                // malformed and stay rejected.
                let mut stack: Vec<u8> = Vec::new();
                let mut j = value_start;
                let mut in_string = false;
                let mut valid = matches!(bytes.get(j), Some(b'{'))
                    || (opt == "hasitem"
                        && matches!(bytes.get(j), Some(b'[')));
                while valid && j < bytes.len() {
                    match bytes[j] {
                        b'\\' if in_string => j += 1,
                        b'"' => in_string = !in_string,
                        b'{' if !in_string => stack.push(b'}'),
                        b'[' if !in_string => stack.push(b']'),
                        b'}' | b']' if !in_string => {
                            if stack.pop() != Some(bytes[j]) {
                                valid = false;
                                break;
                            }
                            if stack.is_empty() {
                                j += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
                (valid
                    && stack.is_empty()
                    && j > value_start + 2
                    && line[value_start..j].contains('=')
                    // `haspermission=`/`has_property=` compounds
                    // additionally need every entry written as
                    // `key=value` (see
                    // `bedrock_compound_entries_valid`); the
                    // `hasitem=` shape check above is unchanged.
                    && (opt == "hasitem"
                        || bedrock_compound_entries_valid(
                            &line[value_start + 1..j - 1],
                        )))
                .then_some(j)
            } else {
                let mut j = value_start;
                while j < bytes.len()
                    && (bytes[j].is_ascii_alphanumeric()
                        || matches!(bytes[j], b'!' | b'_' | b'-' | b':' | b'.'))
                {
                    j += 1;
                }
                (j > value_start).then_some(j)
            };
            let value_end = match (value_end, quote_close) {
                (Some(end), Some(close)) if end == close => Some(end + 1),
                (Some(_), Some(_)) | (None, Some(_)) => None,
                (end, None) => end,
            };
            if let Some(end) = value_end {
                // Drop one adjacent comma: the preceding one when
                // the option is last, else the following one
                // (spaces before that comma are resolver-trimmed
                // surface too, and must not strand a bare `,`).
                let mut rest = end;
                while matches!(bytes.get(rest), Some(b' ' | b'\t')) {
                    rest += 1;
                }
                if bytes.get(rest) == Some(&b',') {
                    rest += 1;
                    // Spaces after the comma were inside the
                    // selector brackets (the Bedrock tokeniser
                    // keeps them in the token); Brigadier's
                    // selector reader rejects them.
                    while matches!(bytes.get(rest), Some(b' ' | b'\t')) {
                        rest += 1;
                    }
                } else {
                    let trimmed = out.trim_end().len();
                    if out[..trimmed].ends_with(',') {
                        out.truncate(trimmed - 1);
                        prev_non_ws =
                            out.trim_end().chars().last();
                    }
                    // Same for spaces before the closing bracket.
                    let mut probe = rest;
                    while matches!(bytes.get(probe), Some(b' ' | b'\t')) {
                        probe += 1;
                    }
                    if bytes.get(probe) == Some(&b']') {
                        rest = probe;
                    }
                }
                i = rest;
                changed = true;
                continue;
            }
        }
        let ch = line[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        track(
            ch,
            &mut brace_depth,
            &mut out_in_string,
            &mut out_escaped,
            &mut prev_non_ws,
        );
        i += ch.len_utf8().max(1);
    }
    changed.then_some(out)
}

/// Parse a production command line (with or without a leading `/`,
/// and with an optional `minecraft:`-style namespace on the command
/// name) against this tree plus its Bedrock grafts and return its
/// executable command id (`scoreboard.players.set`, `team.join`,
/// `trigger.add`, ...), or `None` when the line is not a
/// syntactically valid `/scoreboard`, `/team` or `/trigger`
/// invocation. This is the production gate `src/commands.rs`
/// dispatches those commands through; permission is already enforced
/// by the Bedrock dispatcher, so the parse runs at owner level.
pub fn command_id(line: &str) -> Option<&'static str> {
    let line = line.trim().trim_start_matches('/').trim_start();
    // Strip a namespace prefix on the command name only
    // (`minecraft:team ...`); a `:` later in the line is untouched.
    // Only the namespaces the production dispatcher accepts (it
    // lower-cases the name before checking, so the match is
    // case-insensitive) strip, as in the tree_misc/tree_world/
    // tree_data/tree_extra gates: any other `ns:name` (`foo:team`,
    // `!!!:team`) is an unknown command there, so this gate must
    // not widen it into the tree. One namespace only: `a:b:team`
    // and `:team` are not namespaced command names either.
    let known_namespace = |namespace: &str| {
        ["bukkit", "minecraft", "paper", "spigot"]
            .iter()
            .any(|ns| namespace.eq_ignore_ascii_case(ns))
    };
    let line = match line.split_once(char::is_whitespace) {
        Some((name, rest)) => match name.split_once(':') {
            Some((namespace, bare))
                if known_namespace(namespace)
                    && !bare.is_empty()
                    && !bare.contains(':') =>
            {
                return command_id(&format!("{bare} {rest}"));
            }
            Some(_) => return None,
            None => line,
        },
        None => match line.split_once(':') {
            Some((namespace, bare))
                if known_namespace(namespace)
                    && !bare.is_empty()
                    && !bare.contains(':') =>
            {
                return command_id(bare);
            }
            Some(_) => return None,
            None => line,
        },
    };
    static BEDROCK: std::sync::OnceLock<Dispatcher> = std::sync::OnceLock::new();
    let d = BEDROCK.get_or_init(bedrock_dispatcher);
    let reg = super::args::Registries {
        permission: 4,
        ..super::args::Registries::default()
    };
    if let Ok((_, id)) = d.parse(line, &reg).executable() {
        return Some(id);
    }
    // Case-insensitive retry for the literal/enum words only; names
    // and display text keep their case in the line the handler runs.
    // (The join also collapses tab/repeated separators, which the
    // Bedrock tokeniser accepts and Brigadier does not. A pure
    // integer token is canonicalised for the gate copy only: the
    // handlers parse score/trigger integers through the Java
    // integer parser, which accepts a leading `+` and BMP
    // decimal digits (`+5`, `٥`, `-٥`), while Brigadier's
    // number reader reads only `[0-9.-]`; overflow and the
    // add/remove bounds are still judged by the tree on the
    // canonical token, and a numeric display/name token still
    // parses in those slots either way.)
    // Borrowed when nothing canonicalises: the old form built a
    // `Vec<String>` plus a joined copy (and a lowercase copy of
    // every unknown token, names included, for the dotted-enum
    // probe) on every gate miss, only for the caller to compare
    // it against the input and drop it. The output string is
    // now allocated lazily at the first token/separator that
    // actually changes; unchanged tokens borrow in place.
    fn canonical<'a>(text: &'a str) -> std::borrow::Cow<'a, str> {
        use std::borrow::Cow;
        let mut out: Option<String> = None;
        let mut prev_end = 0usize;
        let mut first = true;
        let mut start: Option<usize> = None;
        for (i, ch) in text
            .char_indices()
            .chain(std::iter::once((text.len(), ' ')))
        {
            if !ch.is_whitespace() {
                if start.is_none() {
                    start = Some(i);
                }
                continue;
            }
            let Some(s) = start.take() else {
                continue;
            };
            let token = &text[s..i];
            let replacement: Cow<'_, str> = {
                // Uppercase selector kind (`@A`, `@E[...]`,
                // `@Initiator`): production's `parse_selector`
                // lower-cases the kind before resolving it,
                // while the tree's kind table is
                // lowercase-only, so the gate copy carries the
                // lowercase kind. Only a bare kind or a kind
                // opening options rewrites; `@Alice` and
                // `@Initiatorx` are not kinds and stay for the
                // tree to reject.
                let bytes = token.as_bytes();
                if bytes.first() == Some(&b'@')
                    && token.get(..10).is_some_and(|head| {
                        head.eq_ignore_ascii_case("@initiator")
                    })
                    && (token.len() == 10 || bytes[10] == b'[')
                {
                    if token.starts_with("@initiator") {
                        Cow::Borrowed(token)
                    } else {
                        Cow::Owned(format!("@initiator{}", &token[10..]))
                    }
                } else if bytes.len() >= 2
                    && bytes[0] == b'@'
                    && matches!(bytes[1], b'A' | b'E' | b'N' | b'P' | b'R' | b'S')
                    && (bytes.len() == 2 || bytes[2] == b'[')
                {
                    Cow::Owned(format!(
                        "@{}{}",
                        (bytes[1] as char).to_ascii_lowercase(),
                        &token[2..]
                    ))
                } else if matches!(bytes[0], b'0'..=b'9' | b'+' | b'-')
                    || bytes[0] >= 0x80
                {
                    // Only a digit/sign-led (or BMP-digit) token
                    // can be a Java integer; names and literals
                    // skip the parser entirely.
                    match horizon_core::text::parse_java_long(token) {
                        Some(value) => {
                            let digits =
                                token.strip_prefix('-').unwrap_or(token);
                            let already_canonical = token != "-0"
                                && !digits.is_empty()
                                && digits
                                    .bytes()
                                    .all(|b| b.is_ascii_digit())
                                && (digits.len() == 1
                                    || !digits.starts_with('0'));
                            if already_canonical {
                                Cow::Borrowed(token)
                            } else {
                                Cow::Owned(value.to_string())
                            }
                        }
                        None => Cow::Borrowed(token),
                    }
                } else if is_stat_criteria_token(token) {
                    if token.bytes().any(|b| b.is_ascii_uppercase()) {
                        Cow::Owned(token.to_ascii_lowercase())
                    } else {
                        Cow::Borrowed(token)
                    }
                } else {
                    match canonical_word(token) {
                        Some(word) => Cow::Borrowed(word),
                        None => {
                            // Dotted enum tokens typed in any case:
                            // `sidebar.team.<color>` display slots
                            // and `teamkill.`/`killedByTeam.<color>`
                            // criteria. The prefix is probed
                            // case-insensitively in place instead
                            // of lower-casing the whole token, so
                            // a plain name token allocates nothing.
                            let mut dotted = None;
                            for (written, prefix) in [
                                ("sidebar.team.", "sidebar.team."),
                                ("teamkill.", "teamkill."),
                                ("killedbyteam.", "killedByTeam."),
                            ] {
                                if token
                                    .get(..written.len())
                                    .is_some_and(|head| {
                                        head.eq_ignore_ascii_case(written)
                                    })
                                {
                                    dotted = Some((
                                        prefix,
                                        &token[written.len()..],
                                    ));
                                    break;
                                }
                            }
                            match dotted {
                                Some((prefix, color))
                                    if color
                                        .bytes()
                                        .any(|b| b.is_ascii_uppercase()) =>
                                {
                                    let lower =
                                        color.to_ascii_lowercase();
                                    if canonical_word(&lower).is_some() {
                                        Cow::Owned(format!(
                                            "{prefix}{lower}"
                                        ))
                                    } else {
                                        Cow::Borrowed(token)
                                    }
                                }
                                Some((prefix, color))
                                    if canonical_word(color).is_some() =>
                                {
                                    if token.starts_with(prefix) {
                                        Cow::Borrowed(token)
                                    } else {
                                        Cow::Owned(format!(
                                            "{prefix}{color}"
                                        ))
                                    }
                                }
                                _ => Cow::Borrowed(token),
                            }
                        }
                    }
                }
            };
            // The join collapses tab/repeated/leading/trailing
            // separators to single spaces; anything else is a
            // change that forces the lazy output copy.
            let separator_ok =
                if first { s == 0 } else { &text[prev_end..s] == " " };
            match &mut out {
                Some(buf) => {
                    if !first {
                        buf.push(' ');
                    }
                    buf.push_str(&replacement);
                }
                None if !separator_ok || replacement.as_ref() != token => {
                    let mut buf = String::with_capacity(text.len());
                    buf.push_str(&text[..prev_end]);
                    if !first {
                        buf.push(' ');
                    }
                    buf.push_str(&replacement);
                    out = Some(buf);
                }
                None => {}
            }
            first = false;
            prev_end = i;
        }
        match out {
            Some(buf) => Cow::Owned(buf),
            None if first => {
                if text.is_empty() {
                    Cow::Borrowed(text)
                } else {
                    Cow::Owned(String::new())
                }
            }
            None if prev_end != text.len() => {
                Cow::Owned(text[..prev_end].to_owned())
            }
            None => Cow::Borrowed(text),
        }
    }
    let lowered = canonical(line);
    if lowered.as_ref() != line
        && let Ok((_, id)) = d.parse(&lowered, &reg).executable()
    {
        return Some(id);
    }
    // Bedrock-surface retry: quoted name tokens and the Bedrock-only
    // selector options, rewritten for the gate only.
    let gate = bedrock_gate_line(line, true)?;
    if let Ok((_, id)) = d.parse(&gate, &reg).executable() {
        return Some(id);
    }
    let lowered = canonical(&gate);
    if lowered.as_ref() != gate.as_str()
        && let Ok((_, id)) = d.parse(&lowered, &reg).executable()
    {
        return Some(id);
    }
    // A quoted boolean placeholdered as the bare word does not
    // parse in a component slot (SNBT boolean, not a string);
    // retry the old `quoted` placeholder for that reading. Only
    // a line actually holding a quoted boolean can differ, so
    // other gate misses pay nothing for the fallback.
    let bytes = line.as_bytes();
    let has_quoted_bool = bytes
        .windows(6)
        .any(|w| w.eq_ignore_ascii_case(b"\"true\""))
        || bytes
            .windows(7)
            .any(|w| w.eq_ignore_ascii_case(b"\"false\""));
    if !has_quoted_bool {
        return None;
    }
    let gate_quoted = bedrock_gate_line(line, false)?;
    if gate_quoted == gate {
        return None;
    }
    if let Ok((_, id)) = d.parse(&gate_quoted, &reg).executable() {
        return Some(id);
    }
    let lowered = canonical(&gate_quoted);
    if lowered.as_ref() == gate_quoted.as_str() {
        return None;
    }
    d.parse(&lowered, &reg).executable().ok().map(|(_, id)| id)
}

pub(crate) fn register(d: &mut Dispatcher, root: usize) {
    scoreboard(d, root);
    team(d, root);

    // trigger <objective> [add|set <value>]
    let trigger = d.literal(root, "trigger");
    let objective = d.argument(trigger, "objective", ArgType::Objective);
    d.suggests(objective, super::Suggests::Triggers);
    d.executes(objective, "trigger");
    for mode in ["add", "set"] {
        let m = d.literal(objective, mode);
        let v = d.argument(
            m,
            "value",
            ArgType::Integer {
                min: i32::MIN,
                max: i32::MAX,
            },
        );
        d.executes(
            v,
            if mode == "add" {
                "trigger.add"
            } else {
                "trigger.set"
            },
        );
    }
}

fn scoreboard(d: &mut Dispatcher, root: usize) {
    let sb = d.literal(root, "scoreboard");
    d.requires(sb, GAMEMASTERS);

    let objectives = d.literal(sb, "objectives");
    let list = d.literal(objectives, "list");
    d.executes(list, "scoreboard.objectives.list");
    let add = d.literal(objectives, "add");
    let name = d.argument(add, "objective", ArgType::Word);
    let criteria = d.argument(name, "criteria", ArgType::Criteria);
    d.executes(criteria, "scoreboard.objectives.add");
    let display = d.argument(criteria, "displayName", ArgType::Component);
    d.executes(display, "scoreboard.objectives.add");
    let modify = d.literal(objectives, "modify");
    let objective = d.argument(modify, "objective", ArgType::Objective);
    let dn = d.literal(objective, "displayname");
    let display = d.argument(dn, "displayName", ArgType::Component);
    d.executes(display, "scoreboard.objectives.modify.displayname");
    let rt = d.literal(objective, "rendertype");
    for kind in ["integer", "hearts"] {
        let k = d.literal(rt, kind);
        d.executes(k, "scoreboard.objectives.modify.rendertype");
    }
    let au = d.literal(objective, "displayautoupdate");
    let v = d.argument(au, "value", ArgType::Bool);
    d.executes(v, "scoreboard.objectives.modify.displayautoupdate");
    let nf = d.literal(objective, "numberformat");
    number_formats(d, nf, "scoreboard.objectives.modify.numberformat");
    let remove = d.literal(objectives, "remove");
    let objective = d.argument(remove, "objective", ArgType::Objective);
    d.executes(objective, "scoreboard.objectives.remove");
    let setdisplay = d.literal(objectives, "setdisplay");
    let slot = d.argument(setdisplay, "slot", ArgType::ScoreboardSlot);
    d.executes(slot, "scoreboard.objectives.setdisplay");
    let objective = d.argument(slot, "objective", ArgType::Objective);
    d.executes(objective, "scoreboard.objectives.setdisplay");

    let players = d.literal(sb, "players");
    let list = d.literal(players, "list");
    d.executes(list, "scoreboard.players.list");
    let target = d.argument(list, "target", HOLDER);
    d.executes(target, "scoreboard.players.list");
    // set / add / remove <targets> <objective> <score>
    for (word, min, id) in [
        ("set", i32::MIN, "scoreboard.players.set"),
        ("add", 0, "scoreboard.players.add"),
        ("remove", 0, "scoreboard.players.remove"),
    ] {
        let w = d.literal(players, word);
        let t = d.argument(w, "targets", HOLDERS);
        let o = d.argument(t, "objective", ArgType::Objective);
        let s = d.argument(o, "score", ArgType::Integer { min, max: i32::MAX });
        d.executes(s, id);
    }
    let get = d.literal(players, "get");
    let t = d.argument(get, "target", HOLDER);
    let o = d.argument(t, "objective", ArgType::Objective);
    d.executes(o, "scoreboard.players.get");
    let reset = d.literal(players, "reset");
    let t = d.argument(reset, "targets", HOLDERS);
    d.executes(t, "scoreboard.players.reset");
    let o = d.argument(t, "objective", ArgType::Objective);
    d.executes(o, "scoreboard.players.reset");
    let enable = d.literal(players, "enable");
    let t = d.argument(enable, "targets", HOLDERS);
    let o = d.argument(t, "objective", ArgType::Objective);
    d.suggests(o, super::Suggests::EnableTriggers);
    d.executes(o, "scoreboard.players.enable");
    let display = d.literal(players, "display");
    let name = d.literal(display, "name");
    let t = d.argument(name, "targets", HOLDERS);
    let o = d.argument(t, "objective", ArgType::Objective);
    d.executes(o, "scoreboard.players.display.name");
    let n = d.argument(o, "name", ArgType::Component);
    d.executes(n, "scoreboard.players.display.name");
    let nf = d.literal(display, "numberformat");
    let t = d.argument(nf, "targets", HOLDERS);
    let o = d.argument(t, "objective", ArgType::Objective);
    number_formats(d, o, "scoreboard.players.display.numberformat");
    let operation = d.literal(players, "operation");
    let t = d.argument(operation, "targets", HOLDERS);
    let to = d.argument(t, "targetObjective", ArgType::Objective);
    let op = d.argument(to, "operation", ArgType::Operation);
    let source = d.argument(op, "source", HOLDERS);
    let so = d.argument(source, "sourceObjective", ArgType::Objective);
    d.executes(so, "scoreboard.players.operation");
}

fn team(d: &mut Dispatcher, root: usize) {
    let team = d.literal(root, "team");
    d.requires(team, GAMEMASTERS);
    let list = d.literal(team, "list");
    d.executes(list, "team.list");
    let t = d.argument(list, "team", ArgType::Team);
    d.executes(t, "team.list");
    let add = d.literal(team, "add");
    let t = d.argument(add, "team", ArgType::Word);
    d.executes(t, "team.add");
    let dn = d.argument(t, "displayName", ArgType::Component);
    d.executes(dn, "team.add");
    let remove = d.literal(team, "remove");
    let t = d.argument(remove, "team", ArgType::Team);
    d.executes(t, "team.remove");
    let empty = d.literal(team, "empty");
    let t = d.argument(empty, "team", ArgType::Team);
    d.executes(t, "team.empty");
    let join = d.literal(team, "join");
    let t = d.argument(join, "team", ArgType::Team);
    d.executes(t, "team.join");
    let m = d.argument(t, "members", HOLDERS);
    d.executes(m, "team.join");
    let leave = d.literal(team, "leave");
    let m = d.argument(leave, "members", HOLDERS);
    d.executes(m, "team.leave");

    let modify = d.literal(team, "modify");
    let t = d.argument(modify, "team", ArgType::Team);
    let dn = d.literal(t, "displayName");
    let v = d.argument(dn, "displayName", ArgType::Component);
    d.executes(v, "team.modify.displayname");
    let color = d.literal(t, "color");
    let reset = d.literal(color, "reset");
    d.executes(reset, "team.modify.color.reset");
    let v = d.argument(color, "value", ArgType::TeamColor);
    d.executes(v, "team.modify.color");
    for (word, id) in [
        ("friendlyFire", "team.modify.friendlyfire"),
        ("seeFriendlyInvisibles", "team.modify.seefriendlyinvisibles"),
    ] {
        let w = d.literal(t, word);
        let v = d.argument(w, "allowed", ArgType::Bool);
        d.executes(v, id);
    }
    for (word, id, values) in [
        (
            "nametagVisibility",
            "team.modify.nametagvisibility",
            ["never", "hideForOtherTeams", "hideForOwnTeam", "always"],
        ),
        (
            "deathMessageVisibility",
            "team.modify.deathmessagevisibility",
            ["never", "hideForOtherTeams", "hideForOwnTeam", "always"],
        ),
        (
            "collisionRule",
            "team.modify.collisionrule",
            ["never", "pushOwnTeam", "pushOtherTeams", "always"],
        ),
    ] {
        let w = d.literal(t, word);
        for value in values {
            let v = d.literal(w, value);
            d.executes(v, id);
        }
    }
    for (word, id) in [
        ("prefix", "team.modify.prefix"),
        ("suffix", "team.modify.suffix"),
    ] {
        let w = d.literal(t, word);
        let v = d.argument(w, word, ArgType::Component);
        d.executes(v, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::Registries;
    use std::collections::BTreeSet;

    fn tree() -> Dispatcher {
        let mut d = Dispatcher::new();
        register(&mut d, 0);
        d
    }

    fn reg(permission: u8) -> Registries {
        Registries {
            permission,
            ..Registries::default()
        }
    }

    /// The execute id `line` parses to at game-master level, if it is a
    /// complete, error-free command.
    fn command_id(d: &Dispatcher, line: &str) -> Option<&'static str> {
        let parse = d.parse(line, &reg(GAMEMASTERS));
        parse.is_valid().then(|| parse.context.command).flatten()
    }

    #[test]
    fn scoreboard_objectives_forms_parse_to_their_ids() {
        let d = tree();
        for (line, id) in [
            ("scoreboard objectives list", "scoreboard.objectives.list"),
            (
                "scoreboard objectives add coins dummy",
                "scoreboard.objectives.add",
            ),
            (
                "scoreboard objectives add coins dummy {text:\"Coins\"}",
                "scoreboard.objectives.add",
            ),
            (
                "scoreboard objectives modify coins displayname {text:\"Coins\"}",
                "scoreboard.objectives.modify.displayname",
            ),
            (
                "scoreboard objectives modify coins rendertype integer",
                "scoreboard.objectives.modify.rendertype",
            ),
            (
                "scoreboard objectives modify coins rendertype hearts",
                "scoreboard.objectives.modify.rendertype",
            ),
            (
                "scoreboard objectives modify coins displayautoupdate true",
                "scoreboard.objectives.modify.displayautoupdate",
            ),
            // numberformat alone clears the format; blank/fixed/styled set it.
            (
                "scoreboard objectives modify coins numberformat",
                "scoreboard.objectives.modify.numberformat",
            ),
            (
                "scoreboard objectives modify coins numberformat blank",
                "scoreboard.objectives.modify.numberformat",
            ),
            (
                "scoreboard objectives modify coins numberformat fixed {text:\"0\"}",
                "scoreboard.objectives.modify.numberformat",
            ),
            (
                "scoreboard objectives modify coins numberformat styled {color:\"red\"}",
                "scoreboard.objectives.modify.numberformat",
            ),
            (
                "scoreboard objectives remove coins",
                "scoreboard.objectives.remove",
            ),
            (
                "scoreboard objectives setdisplay sidebar",
                "scoreboard.objectives.setdisplay",
            ),
            (
                "scoreboard objectives setdisplay sidebar coins",
                "scoreboard.objectives.setdisplay",
            ),
            (
                "scoreboard objectives setdisplay sidebar.team.red coins",
                "scoreboard.objectives.setdisplay",
            ),
        ] {
            assert_eq!(command_id(&d, line), Some(id), "{line}");
        }
    }

    #[test]
    fn scoreboard_players_forms_parse_to_their_ids() {
        let d = tree();
        for (line, id) in [
            ("scoreboard players list", "scoreboard.players.list"),
            ("scoreboard players list Steve", "scoreboard.players.list"),
            ("scoreboard players list *", "scoreboard.players.list"),
            // set takes any i32; add/remove only non-negative amounts.
            ("scoreboard players set Steve coins -5", "scoreboard.players.set"),
            ("scoreboard players add Steve coins 5", "scoreboard.players.add"),
            (
                "scoreboard players remove * coins 5",
                "scoreboard.players.remove",
            ),
            ("scoreboard players get Steve coins", "scoreboard.players.get"),
            ("scoreboard players reset Steve", "scoreboard.players.reset"),
            (
                "scoreboard players reset Steve coins",
                "scoreboard.players.reset",
            ),
            (
                "scoreboard players enable Steve coins",
                "scoreboard.players.enable",
            ),
            (
                "scoreboard players display name Steve coins",
                "scoreboard.players.display.name",
            ),
            (
                "scoreboard players display name Steve coins {text:\"Steve\"}",
                "scoreboard.players.display.name",
            ),
            (
                "scoreboard players display numberformat Steve coins",
                "scoreboard.players.display.numberformat",
            ),
            (
                "scoreboard players display numberformat Steve coins blank",
                "scoreboard.players.display.numberformat",
            ),
            (
                "scoreboard players display numberformat Steve coins fixed {text:\"0\"}",
                "scoreboard.players.display.numberformat",
            ),
            (
                "scoreboard players display numberformat Steve coins styled {color:\"red\"}",
                "scoreboard.players.display.numberformat",
            ),
            (
                "scoreboard players operation Steve coins += Alex coins",
                "scoreboard.players.operation",
            ),
            (
                "scoreboard players operation Steve coins >< Alex coins",
                "scoreboard.players.operation",
            ),
        ] {
            assert_eq!(command_id(&d, line), Some(id), "{line}");
        }
    }

    #[test]
    fn team_forms_parse_to_their_ids() {
        let d = tree();
        for (line, id) in [
            ("team list", "team.list"),
            ("team list red", "team.list"),
            ("team add red", "team.add"),
            ("team add red {text:\"Red\"}", "team.add"),
            ("team remove red", "team.remove"),
            ("team empty red", "team.empty"),
            ("team join red", "team.join"),
            ("team join red Steve", "team.join"),
            ("team leave Steve", "team.leave"),
            // Team modify keeps vanilla's camelCase literals.
            (
                "team modify red displayName {text:\"Red\"}",
                "team.modify.displayname",
            ),
            ("team modify red color red", "team.modify.color"),
            ("team modify red color reset", "team.modify.color.reset"),
            (
                "team modify red friendlyFire true",
                "team.modify.friendlyfire",
            ),
            (
                "team modify red seeFriendlyInvisibles false",
                "team.modify.seefriendlyinvisibles",
            ),
            (
                "team modify red nametagVisibility hideForOtherTeams",
                "team.modify.nametagvisibility",
            ),
            (
                "team modify red deathMessageVisibility never",
                "team.modify.deathmessagevisibility",
            ),
            (
                "team modify red collisionRule pushOwnTeam",
                "team.modify.collisionrule",
            ),
            ("team modify red prefix {text:\"[\"}", "team.modify.prefix"),
            ("team modify red suffix {text:\"]\"}", "team.modify.suffix"),
        ] {
            assert_eq!(command_id(&d, line), Some(id), "{line}");
        }
    }

    #[test]
    fn trigger_forms_parse_to_their_ids() {
        let d = tree();
        for (line, id) in [
            ("trigger coins", "trigger"),
            ("trigger coins add 1", "trigger.add"),
            ("trigger coins set -1", "trigger.set"),
        ] {
            assert_eq!(command_id(&d, line), Some(id), "{line}");
        }
    }

    #[test]
    fn incomplete_and_invalid_forms_do_not_parse() {
        let d = tree();
        for line in [
            "scoreboard",
            "scoreboard objectives",
            "scoreboard objectives add coins",
            "scoreboard objectives add coins bogus_criteria",
            "scoreboard objectives modify coins rendertype stars",
            "scoreboard objectives modify coins displayautoupdate yes",
            "scoreboard objectives setdisplay nowhere coins",
            "scoreboard players set Steve coins",
            "scoreboard players add Steve coins -1",
            "scoreboard players remove Steve coins -1",
            "scoreboard players get Steve",
            "scoreboard players operation Steve coins %% Alex coins",
            "team",
            "team bogus",
            "team join",
            "team modify red color resetx",
            "team modify red nametagVisibility sometimes",
            "team modify red collisionRule pushNobody",
            "trigger",
            "trigger coins add",
            "trigger coins multiply 1",
            "trigger coins add x",
        ] {
            assert_eq!(command_id(&d, line), None, "{line}");
        }
    }

    #[test]
    fn scoreboard_and_team_need_gamemasters_but_trigger_does_not() {
        let d = tree();
        for permission in [0, GAMEMASTERS - 1] {
            for line in ["scoreboard objectives list", "team list"] {
                assert!(
                    !d.parse(line, &reg(permission)).is_valid(),
                    "{line} at permission {permission}"
                );
            }
            assert!(
                d.parse("trigger coins", &reg(permission)).is_valid(),
                "trigger at permission {permission}"
            );
        }
        for line in ["scoreboard objectives list", "team list", "trigger coins"] {
            assert!(d.parse(line, &reg(GAMEMASTERS)).is_valid(), "{line}");
        }
    }

    /// Argument names `line` captures, in parse order. The executor
    /// (`scoreboard_cmd::execute`) reads arguments by exactly these
    /// names and branches on optional ones being present or absent, so
    /// a rename here would silently break it while id tests still pass.
    fn arg_names(d: &Dispatcher, line: &str) -> Vec<String> {
        let parse = d.parse(line, &reg(GAMEMASTERS));
        assert!(parse.is_valid(), "{line}");
        parse
            .context
            .args
            .iter()
            .map(|a| a.name.clone())
            .collect()
    }

    #[test]
    fn captured_argument_names_match_the_executor_contract() {
        let d = tree();
        for (line, names) in [
            (
                "scoreboard objectives add coins dummy",
                &["objective", "criteria"][..],
            ),
            (
                "scoreboard objectives add coins dummy {text:\"Coins\"}",
                &["objective", "criteria", "displayName"][..],
            ),
            (
                "scoreboard objectives modify coins displayname {text:\"Coins\"}",
                &["objective", "displayName"][..],
            ),
            (
                "scoreboard objectives modify coins displayautoupdate true",
                &["objective", "value"][..],
            ),
            (
                "scoreboard objectives modify coins numberformat fixed {text:\"0\"}",
                &["objective", "contents"][..],
            ),
            (
                "scoreboard objectives modify coins numberformat styled {color:\"red\"}",
                &["objective", "style"][..],
            ),
            // setdisplay without an objective clears the slot: the
            // executor distinguishes the two forms by its absence.
            ("scoreboard objectives setdisplay sidebar", &["slot"][..]),
            (
                "scoreboard objectives setdisplay sidebar coins",
                &["slot", "objective"][..],
            ),
            ("scoreboard players list", &[][..]),
            ("scoreboard players list Steve", &["target"][..]),
            (
                "scoreboard players set Steve coins 5",
                &["targets", "objective", "score"][..],
            ),
            (
                "scoreboard players get Steve coins",
                &["target", "objective"][..],
            ),
            ("scoreboard players reset Steve", &["targets"][..]),
            (
                "scoreboard players reset Steve coins",
                &["targets", "objective"][..],
            ),
            (
                "scoreboard players display name Steve coins",
                &["targets", "objective"][..],
            ),
            (
                "scoreboard players display name Steve coins {text:\"Steve\"}",
                &["targets", "objective", "name"][..],
            ),
            (
                "scoreboard players operation Steve coins += Alex coins",
                &["targets", "targetObjective", "operation", "source", "sourceObjective"][..],
            ),
            ("team list", &[][..]),
            ("team list red", &["team"][..]),
            ("team add red", &["team"][..]),
            ("team add red {text:\"Red\"}", &["team", "displayName"][..]),
            // join without members joins the sender: absence matters.
            ("team join red", &["team"][..]),
            ("team join red Steve", &["team", "members"][..]),
            ("team leave Steve", &["members"][..]),
            (
                "team modify red displayName {text:\"Red\"}",
                &["team", "displayName"][..],
            ),
            ("team modify red color red", &["team", "value"][..]),
            ("team modify red color reset", &["team"][..]),
            (
                "team modify red friendlyFire true",
                &["team", "allowed"][..],
            ),
            // prefix/suffix share one executor arm keyed by arg name.
            ("team modify red prefix {text:\"[\"}", &["team", "prefix"][..]),
            ("team modify red suffix {text:\"]\"}", &["team", "suffix"][..]),
            ("trigger coins", &["objective"][..]),
            ("trigger coins add 1", &["objective", "value"][..]),
        ] {
            assert_eq!(arg_names(&d, line), names, "{line}");
        }
    }

    #[test]
    fn literal_tail_and_presence_match_the_executor_contract() {
        // The executor reads rendertype/visibility/collisionRule from
        // `literals.last()` and the number-format kind from
        // `has("blank"|"fixed"|"styled")`; pin both.
        let d = tree();
        for (line, tail) in [
            ("scoreboard objectives modify coins rendertype hearts", "hearts"),
            (
                "team modify red nametagVisibility hideForOwnTeam",
                "hideForOwnTeam",
            ),
            (
                "team modify red deathMessageVisibility always",
                "always",
            ),
            ("team modify red collisionRule pushOtherTeams", "pushOtherTeams"),
            ("team modify red color reset", "reset"),
        ] {
            let parse = d.parse(line, &reg(GAMEMASTERS));
            assert!(parse.is_valid(), "{line}");
            assert_eq!(
                parse.context.literals.last().map(String::as_str),
                Some(tail),
                "{line}"
            );
        }
        for (line, kind) in [
            ("scoreboard objectives modify coins numberformat", None),
            (
                "scoreboard objectives modify coins numberformat blank",
                Some("blank"),
            ),
            (
                "scoreboard players display numberformat Steve coins fixed {text:\"0\"}",
                Some("fixed"),
            ),
            (
                "scoreboard players display numberformat Steve coins styled {color:\"red\"}",
                Some("styled"),
            ),
        ] {
            let parse = d.parse(line, &reg(GAMEMASTERS));
            assert!(parse.is_valid(), "{line}");
            for word in ["blank", "fixed", "styled"] {
                assert_eq!(parse.context.has(word), kind == Some(word), "{line}");
            }
        }
    }

    #[test]
    fn score_boundaries_operations_and_selector_holders_parse() {
        let d = tree();
        for line in [
            "scoreboard players set Steve coins -2147483648",
            "scoreboard players set Steve coins 2147483647",
            "scoreboard players add Steve coins 0",
            "scoreboard players remove Steve coins 0",
            "trigger coins add -2147483648",
            "trigger coins set 2147483647",
            "scoreboard players set @a coins 5",
            "scoreboard players get @s coins",
            "team join red @a",
            "team leave @s",
        ] {
            assert!(command_id(&d, line).is_some(), "{line}");
        }
        for op in ["=", "+=", "-=", "*=", "/=", "%=", "<", ">", "><"] {
            let line = format!("scoreboard players operation Steve coins {op} Alex coins");
            assert_eq!(
                command_id(&d, &line),
                Some("scoreboard.players.operation"),
                "{line}"
            );
        }
        for line in [
            "scoreboard players set Steve coins 2147483648",
            "scoreboard players set Steve coins -2147483649",
            "trigger coins add 2147483648",
        ] {
            assert_eq!(command_id(&d, line), None, "{line}");
        }
    }

    #[test]
    fn every_execute_id_is_registered_exactly_as_named() {
        let d = tree();
        let ids: BTreeSet<&str> = d.nodes.iter().filter_map(|n| n.command).collect();
        let expected: BTreeSet<&str> = [
            "scoreboard.objectives.list",
            "scoreboard.objectives.add",
            "scoreboard.objectives.modify.displayname",
            "scoreboard.objectives.modify.rendertype",
            "scoreboard.objectives.modify.displayautoupdate",
            "scoreboard.objectives.modify.numberformat",
            "scoreboard.objectives.remove",
            "scoreboard.objectives.setdisplay",
            "scoreboard.players.list",
            "scoreboard.players.set",
            "scoreboard.players.add",
            "scoreboard.players.remove",
            "scoreboard.players.get",
            "scoreboard.players.reset",
            "scoreboard.players.enable",
            "scoreboard.players.display.name",
            "scoreboard.players.display.numberformat",
            "scoreboard.players.operation",
            "team.list",
            "team.add",
            "team.remove",
            "team.empty",
            "team.join",
            "team.leave",
            "team.modify.displayname",
            "team.modify.color",
            "team.modify.color.reset",
            "team.modify.friendlyfire",
            "team.modify.seefriendlyinvisibles",
            "team.modify.nametagvisibility",
            "team.modify.deathmessagevisibility",
            "team.modify.collisionrule",
            "team.modify.prefix",
            "team.modify.suffix",
            "trigger",
            "trigger.add",
            "trigger.set",
        ]
        .into_iter()
        .collect();
        assert_eq!(ids, expected);
    }

    #[test]
    fn command_id_gates_production_lines() {
        for (line, id) in [
            ("scoreboard objectives list", "scoreboard.objectives.list"),
            ("/scoreboard objectives add coins dummy Coins Earned", "scoreboard.objectives.add"),
            ("minecraft:scoreboard objectives setdisplay belowname coins ascending", "scoreboard.objectives.setdisplay"),
            // Java spelling of the same slot, any case (the slot
            // argument's own table; the handler canonicalises
            // both spellings to Bedrock `belowname`).
            ("scoreboard objectives setdisplay BELOW_NAME coins", "scoreboard.objectives.setdisplay"),
            ("scoreboard objectives setdisplay sidebar coins descending", "scoreboard.objectives.setdisplay"),
            ("scoreboard objectives modify coins displayname Gold Coins", "scoreboard.objectives.modify.displayname"),
            ("scoreboard players add Steve coins -5", "scoreboard.players.add"),
            ("scoreboard players remove Steve coins -5", "scoreboard.players.remove"),
            ("scoreboard players random Alice coins 1 5", "scoreboard.players.random"),
            ("scoreboard players test Alice coins * *", "scoreboard.players.test"),
            ("scoreboard players test Alice coins 7", "scoreboard.players.test"),
            ("scoreboard players test * coins 5 *", "scoreboard.players.test"),
            ("SCOREBOARD OBJECTIVES LIST", "scoreboard.objectives.list"),
            ("scoreboard objectives add coins DUMMY", "scoreboard.objectives.add"),
            ("team add red Red Team", "team.add"),
            ("team leave", "team.leave"),
            ("team modify red displayname Red Team", "team.modify.displayname"),
            ("team modify red friendlyfire false", "team.modify.friendlyfire"),
            // Quoted boolean in any case: the handler strips
            // the quotes and lower-cases, so the gate must not
            // placeholder it into a name word — alone, beside a
            // quoted team name (which forces the gate copy),
            // and in the Java displayautoupdate bool slot. The
            // same spelling in a name slot stays a name.
            ("team modify red friendlyfire \"TRUE\"", "team.modify.friendlyfire"),
            ("team modify \"Red Team\" friendlyfire \"true\"", "team.modify.friendlyfire"),
            ("team modify \"Red Team\" friendlyfire \"False\"", "team.modify.friendlyfire"),
            ("scoreboard objectives modify coins displayautoupdate \"TRUE\"", "scoreboard.objectives.modify.displayautoupdate"),
            ("team add \"TRUE\"", "team.add"),
            // The same quoted boolean in a component slot
            // beside a quoted objective name keeps the string
            // reading (fallback placeholder), not the bool one.
            ("scoreboard objectives modify \"My Coins\" numberformat fixed \"true\"", "scoreboard.objectives.modify.numberformat"),
            // Underscore aliases in any case (handler lowercases).
            ("team modify red DISPLAY_NAME Red Team", "team.modify.displayname"),
            ("team modify red Friendly_Fire false", "team.modify.friendlyfire"),
            ("team modify red prefix [Red] ", "team.modify.prefix"),
            ("trigger coins add", "trigger.add"),
            ("trigger coins set", "trigger.set"),
            ("trigger coins", "trigger"),
            // Bedrock-only selector options the handler enforces
            // beside the selector record.
            ("scoreboard players set @e[family=monster] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[hasitem={item=diamond}] coins 1", "scoreboard.players.set"),
            ("team join red @e[type=zombie,family=undead]", "team.join"),
            ("team leave @a[family=player,hasitem={item=stone,quantity=2..}]", "team.leave"),
            // Quoted names with spaces (Bedrock string/target params).
            ("scoreboard objectives add \"My Coins\" dummy", "scoreboard.objectives.add"),
            ("scoreboard players set \"Steve Jobs\" coins 5", "scoreboard.players.set"),
            ("team add \"Red Team\"", "team.add"),
            ("team join red \"Steve Jobs\"", "team.join"),
            ("trigger \"My Coins\" add 1", "trigger.add"),
            // Team-modify camelCase literals in any case.
            ("team modify red SEEFRIENDLYINVISIBLES true", "team.modify.seefriendlyinvisibles"),
            ("team modify red nametagvisibility HIDEFOROTHERTEAMS", "team.modify.nametagvisibility"),
            ("team modify red CollisionRule pushownteam", "team.modify.collisionrule"),
            ("team modify red PREFIX [Red]", "team.modify.prefix"),
            ("team modify red Suffix ]", "team.modify.suffix"),
            // Criteria / colour-reset / dotted slot words in any
            // case reach the handler (which lowercases them).
            ("scoreboard objectives add deaths DEATHCOUNT", "scoreboard.objectives.add"),
            ("scoreboard objectives add kills PlayerKillCount", "scoreboard.objectives.add"),
            ("scoreboard objectives add hp HEALTH", "scoreboard.objectives.add"),
            ("scoreboard objectives add tk teamkill.RED", "scoreboard.objectives.add"),
            ("scoreboard objectives setdisplay SIDEBAR.TEAM.RED coins", "scoreboard.objectives.setdisplay"),
            ("team modify red color RESET", "team.modify.color.reset"),
            // Bedrock hasitem array form and spaces inside selector
            // brackets (kept in the token by the Bedrock tokeniser).
            ("scoreboard players set @a[hasitem=[{item=diamond},{item=stone,quantity=2..}]] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @e[family=undead, type=zombie] coins 1", "scoreboard.players.set"),
            ("team join red @e[type=zombie, family=undead ]", "team.join"),
            // Spaces around `=` / before the comma: the Bedrock
            // selector resolver trims key and value.
            ("scoreboard players set @e[family = monster, type=zombie] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @e[family=monster , type=zombie] coins 1", "scoreboard.players.set"),
            ("team join red @a[hasitem = {item=stone} , type=player]", "team.join"),
            // An objective literally named `family` inside scores=
            // is the tree's to judge, not the Bedrock option.
            ("scoreboard players set @a[scores={family=1..}] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[scores={coins=1},family=monster] coins 1", "scoreboard.players.set"),
            // Braces inside a quoted name are placeholdered away
            // and must not make the following/preceding Bedrock
            // option look nested in a compound.
            ("scoreboard players set @a[name=\"{\",family=monster] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[family=monster,name=\"}\",type=player] coins 1", "scoreboard.players.set"),
            // Quoted Bedrock option values (resolver strips quotes).
            ("scoreboard players set @e[family=\"monster\"] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[hasitem=\"{item=stone}\",type=player] coins 1", "scoreboard.players.set"),
            // Bedrock haspermission=/has_property= (no Horizon
            // field; the selector fold fails them closed, so the
            // gate drop never widens the handler's selector):
            // sole, multi-entry, negated, quoted, spaced,
            // repeated and beside kept/dropped options.
            ("scoreboard players set @a[haspermission={camera=enabled}] coins 1", "scoreboard.players.set"),
            ("team join red @a[has_property={wiki:property=true}]", "team.join"),
            ("team leave @a[haspermission={camera=enabled,movement=disabled},type=player]", "team.leave"),
            ("scoreboard players set @e[has_property={wiki:property=!true},family=mob] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[haspermission=\"{camera=enabled}\"] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[haspermission = {camera=enabled} , type=player] coins 1", "scoreboard.players.set"),
            ("team join red @a[haspermission={camera=enabled},haspermission={movement=disabled}]", "team.join"),
            ("scoreboard players set @e[type=zombie,type=!skeleton,has_property={level=3}] coins 1", "scoreboard.players.set"),
            // Bedrock players get over many holders (the handler
            // resolves and reports every holder).
            ("scoreboard players get @a coins", "scoreboard.players.get"),
            ("scoreboard players get @e[type=zombie] coins", "scoreboard.players.get"),
            ("scoreboard players get @initiator coins", "scoreboard.players.get"),
            // Repeated selector options: production enforces every
            // occurrence, so the gate drops validated repeats from
            // its copy and judges the first.
            ("scoreboard players set @e[type=zombie,type=!skeleton] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[name=Alice,name=!Bob] coins 1", "scoreboard.players.set"),
            ("team join red @a[gamemode=creative,m=!spectator]", "team.join"),
            ("team join red @a[team=red,team=!blue]", "team.join"),
            ("scoreboard players set @e[distance=..10,distance=5..] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[limit=2,limit=1] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[scores={coins=1..},scores={other=..3}] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[scores={coins=1},scores={other=+1..+5}] coins 1", "scoreboard.players.set"),
            // limit=/sort=/c= on @s (Bedrock takes them on any kind).
            ("scoreboard players set @s[c=1] coins 1", "scoreboard.players.set"),
            ("team leave @s[limit=1,sort=nearest]", "team.leave"),
            // Any-case sort= values: the Bedrock selector fold
            // trims and lower-cases the value before resolving it
            // (`sort=Nearest` sorts nearest there), while the
            // tree's sort table is lowercase-only, so the gate
            // copy carries the lowercase spelling — kept,
            // repeated, @s-inapplicable and quoted/spaced alike.
            ("scoreboard players set @a[sort=Nearest] coins 1", "scoreboard.players.set"),
            ("team join red @a[sort=FURTHEST,sort=Random]", "team.join"),
            ("scoreboard players set @s[sort=NEAREST] coins 1", "scoreboard.players.set"),
            ("team join red @a[sort=\" Nearest \"]", "team.join"),
            ("scoreboard players set @a[sort= Nearest] coins 1", "scoreboard.players.set"),
            // `+`-signed integers (the handlers' Java integer
            // parser accepts them) in every integer slot.
            ("scoreboard players set Steve coins +5", "scoreboard.players.set"),
            ("scoreboard players add Steve coins +5", "scoreboard.players.add"),
            ("scoreboard players random Alice coins +1 +5", "scoreboard.players.random"),
            ("scoreboard players test Alice coins +1 +5", "scoreboard.players.test"),
            ("trigger coins add +1", "trigger.add"),
            ("trigger coins set +2147483647", "trigger.set"),
            // Combined with the quoted-name gate rewrite.
            ("scoreboard players set \"Steve Jobs\" coins +5", "scoreboard.players.set"),
            // `+`-signed selector numbers (production folds them
            // through the Java number parsers): plain, range,
            // bound-alias, scores-bound and count forms.
            ("scoreboard players set @e[distance=+5] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @e[distance=+1..+5] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[level=+1..+5] coins 1", "scoreboard.players.set"),
            ("team join red @a[limit=+2]", "team.join"),
            ("team join red @a[c=+1]", "team.join"),
            ("scoreboard players set @e[r=+5,rm=+1] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[l=+5,lm=+1] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @e[rx=+45,rym=+10] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @e[x=+1.5,y=+2,z=+3,dx=+4] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[scores={coins=+1..+5}] coins 1", "scoreboard.players.set"),
            // Combined with the family= gate drop.
            ("scoreboard players set @e[family=monster,distance=+5] coins 1", "scoreboard.players.set"),
            // BMP decimal digits: the handlers' Java integer
            // parsers accept them in every integer slot (and
            // production folds the integer selector options
            // through the Java long parser), while Brigadier's
            // number reader reads only `[0-9.-]`, so the gate
            // canonicalises them like the `+` sign above.
            ("scoreboard players set Steve coins \u{665}", "scoreboard.players.set"),
            ("scoreboard players set Steve coins -\u{665}", "scoreboard.players.set"),
            ("scoreboard players add Steve coins \u{665}", "scoreboard.players.add"),
            ("scoreboard players remove Steve coins \u{6f5}", "scoreboard.players.remove"),
            ("scoreboard players random Alice coins \u{661} \u{665}", "scoreboard.players.random"),
            ("scoreboard players test Alice coins \u{665} *", "scoreboard.players.test"),
            ("trigger coins add \u{661}", "trigger.add"),
            ("trigger coins set +\u{ff15}", "trigger.set"),
            ("scoreboard players set @a[limit=\u{662}] coins 1", "scoreboard.players.set"),
            ("team join red @a[c=\u{661}]", "team.join"),
            ("scoreboard players set @a[level=\u{661}..\u{665}] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[l=\u{665},lm=\u{661}] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[scores={coins=\u{661}..\u{665}}] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[limit=\"\u{662}\"] coins 1", "scoreboard.players.set"),
            // BMP repeats/inapplicable options drop like ASCII.
            ("scoreboard players set @a[limit=2,limit=\u{661}] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @s[limit=\u{661}] coins 1", "scoreboard.players.set"),
            // Fully quoted selector option values: production
            // strips the quotes before folding every option, so
            // enum/number/compound values the placeholder rewrite
            // would break reach the tree as their inner text.
            ("scoreboard players set @a[gamemode=\"creative\"] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[m=\"!creative\"] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @e[distance=\"5\"] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @e[distance=\"+5\"] coins 1", "scoreboard.players.set"),
            ("team join red @a[limit=\"2\",sort=\"nearest\"]", "team.join"),
            ("scoreboard players set @e[type=\"zombie\"] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[scores=\"{coins=1..}\"] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[scores=\"{coins=1,other=2}\"] coins 1", "scoreboard.players.set"),
            // Quoted repeats/inapplicable options drop on their
            // inner text, like the unquoted forms above.
            ("team join red @a[gamemode=creative,gamemode=\"survival\"]", "team.join"),
            // Valid Bedrock gamemode repeats (short/numeric/
            // inverted/quoted-spaced forms the fold resolves)
            // drop like the full-name form.
            ("team join red @a[m=1,gamemode=!c]", "team.join"),
            ("team join red @a[gamemode=creative,m=\" survival \"]", "team.join"),
            ("scoreboard players set @s[limit=\"1\"] coins 1", "scoreboard.players.set"),
            // Quoted selector option keys: the strict parser and
            // production both read `"type"=` as that option, and
            // a quoted Bedrock-only key (`"family"=`/`'hasitem'=`)
            // fails closed beside the record, so the gate drops
            // it like the bare spelling instead of rejecting a
            // line the handler runs (match-none).
            ("scoreboard players set @e[\"type\"=zombie] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @e[\"family\"=monster] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a['hasitem'={item=stone}] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[\"haspermission\"={camera=enabled}] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @e[ \"family\" = monster , type=zombie] coins 1", "scoreboard.players.set"),
            // Quoted repeats/inapplicable options drop on their
            // inner name, like the bare forms above.
            ("scoreboard players set @e[type=zombie,\"type\"=!skeleton] coins 1", "scoreboard.players.set"),
            ("team join red @a[\"gamemode\"=creative,\"m\"=!spectator]", "team.join"),
            ("scoreboard players set @s[\"limit\"=1] coins 1", "scoreboard.players.set"),
            // Statistic criteria in any case: the handler
            // lower-cases the criteria token before resolving
            // it, so these reach it (and fail there as
            // unsupported, not as syntax), combined with a
            // quoted objective name or not.
            ("scoreboard objectives add coins MINECRAFT.CUSTOM:MINECRAFT.JUMP", "scoreboard.objectives.add"),
            ("scoreboard objectives add coins Mined:Stone", "scoreboard.objectives.add"),
            ("scoreboard objectives add \"My Coins\" MINECRAFT.CUSTOM:MINECRAFT.JUMP", "scoreboard.objectives.add"),
            // Unquoted name tokens Brigadier's word reader
            // cannot hold whole: the handler stores/compares
            // the token verbatim and the quoted spelling of
            // the same name already passes, so the unquoted
            // spelling placeholders like it.
            ("scoreboard objectives add a:b dummy", "scoreboard.objectives.add"),
            ("scoreboard objectives remove a:b", "scoreboard.objectives.remove"),
            ("scoreboard players set Steve a:b 5", "scoreboard.players.set"),
            ("scoreboard players operation Steve a:b += Alex coins", "scoreboard.players.operation"),
            ("trigger a:b add 1", "trigger.add"),
            // A closing bracket alone placeholders the same way:
            // the Bedrock tokeniser clamps its depth at zero on
            // an unmatched closer, so `a]b`/`a}b` stay whole
            // name tokens (and must not suppress the placeholder
            // for a later name in the same line).
            ("scoreboard objectives add a]b dummy", "scoreboard.objectives.add"),
            ("scoreboard objectives remove a}b", "scoreboard.objectives.remove"),
            ("scoreboard players operation Steve a]b += Alex c:d", "scoreboard.players.operation"),
            ("trigger a]b add 1", "trigger.add"),
            ("team add red\u{1F534}", "team.add"),
            ("team join red\u{1F534} Steve", "team.join"),
            ("team modify a/b prefix [x]", "team.modify.prefix"),
            // Spaced selector/component internals are not
            // placeholdered: only the quoted objective name is.
            ("scoreboard players set @a[ type=zombie, name=Bob ] \"My Coins\" 5", "scoreboard.players.set"),
            // Uppercase selector kinds: production lower-cases
            // the kind before resolving, the tree's kind table
            // is lowercase-only, so the gate copy lower-cases
            // it (bare, with options, and combined with the
            // @s-inapplicable/family=/quoted-name rewrites).
            ("scoreboard players set @A coins 1", "scoreboard.players.set"),
            ("scoreboard players get @S coins", "scoreboard.players.get"),
            ("team join red @E[type=zombie]", "team.join"),
            ("scoreboard players set @P coins 1", "scoreboard.players.set"),
            ("scoreboard players operation Steve coins += @R coins", "scoreboard.players.operation"),
            ("scoreboard players set @S[limit=1] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @E[family=monster] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @A \"My Coins\" 5", "scoreboard.players.set"),
            ("scoreboard objectives modify \"My Coins\" numberformat fixed { text: \"Coins\" }", "scoreboard.objectives.modify.numberformat"),
            // Case-variant/malformed-quoted known selector keys:
            // production's selector fold fails them closed
            // (match-none) and the handler still runs the line,
            // so the gate carries the lowercase spelling for
            // the tree / Bedrock-only drop to judge, like
            // haspermission= above — parsed, Bedrock-only,
            // repeated, @s-inapplicable and quoted alike.
            ("scoreboard players set @e[TYPE=zombie] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[Name=!Alice] coins 1", "scoreboard.players.set"),
            ("team join red @a[GAMEMODE=creative]", "team.join"),
            ("team join red @a[M=creative]", "team.join"),
            ("team join red @a[Family=monster]", "team.join"),
            ("scoreboard players set @a[HasItem={item=stone}] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[HasPermission={camera=enabled}] coins 1", "scoreboard.players.set"),
            ("team join red @a[HAS_PROPERTY={wiki:property=true}]", "team.join"),
            ("scoreboard players set @e[type=zombie,TYPE=!skeleton] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[Type=zombie,type=!skeleton] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @s[LIMIT=1] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[Sort=Nearest] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @a[TAG=foo] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @e[''type''=zombie] coins 1", "scoreboard.players.set"),
            ("scoreboard players set @e[\"TYPE\"=zombie] coins 1", "scoreboard.players.set"),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            "scoreboard",
            "scoreboard objectives add coins",
            "scoreboard objectives list extra",
            "scoreboard players set Steve coins",
            "scoreboard players random Alice coins 1",
            "scoreboard players random Alice coins 1 5 extra",
            "scoreboard players test Alice coins x",
            "scoreboard players test Alice coins 1 2 3",
            "scoreboard objectives setdisplay sidebar coins sideways",
            "team",
            "team bogus",
            "team leave Alice extra",
            "team modify red color boguscolor",
            "team modify red friendlyfire maybe",
            // A quoted non-boolean / padded boolean is not
            // folded into a bool by the placeholder rewrite.
            "team modify red friendlyfire \"yes\"",
            "team modify red friendlyfire \" true \"",
            "team modify red color \"red\"",
            "trigger",
            "trigger coins multiply 1",
            "trigger coins add 1 extra",
            "say hi",
            // Malformed Bedrock selector options stay rejected.
            "scoreboard players set @e[family=] coins 1",
            "scoreboard players set @a[hasitem=stone] coins 1",
            "scoreboard players set @a[hasitem={}] coins 1",
            "scoreboard players set @a[hasitem=[{}]] coins 1",
            "scoreboard players set @a[hasitem={item=stone]] coins 1",
            "scoreboard players set @e[family=\"\"] coins 1",
            "scoreboard players set @e[family=\"monster] coins 1",
            // Malformed haspermission=/has_property= compounds
            // are not dropped from the gate copy either: empty,
            // bare, entry-less, half-written, trailing-comma,
            // array-form (not a Bedrock shape for these two)
            // and mismatched values stay rejected.
            "scoreboard players set @a[haspermission=] coins 1",
            "scoreboard players set @a[haspermission=camera] coins 1",
            "scoreboard players set @a[haspermission={}] coins 1",
            "scoreboard players set @a[haspermission={camera}] coins 1",
            "scoreboard players set @a[haspermission={camera=}] coins 1",
            "scoreboard players set @a[haspermission={=enabled}] coins 1",
            "scoreboard players set @a[haspermission={camera=enabled,}] coins 1",
            "scoreboard players set @a[haspermission=[{camera=enabled}]] coins 1",
            "scoreboard players set @a[has_property={level=3]] coins 1",
            "scoreboard players set @a[haspermission=\"\"] coins 1",
            // `haspermission=` nested in scores= is a score
            // range, not the Bedrock selector option.
            "scoreboard players set @a[scores={haspermission=enabled}] coins 1",
            // `family=` nested in scores= is a score range, and a
            // non-range value there stays rejected (the gate must
            // not drop it as the Bedrock selector option).
            "scoreboard players set @a[scores={family=monster}] coins 1",
            "scoreboard players set @a[scores={coins=1,family=monster}] coins 1",
            // Quoted literals/numbers and unterminated quotes.
            "scoreboard objectives \"list\"",
            "trigger coins add \"1\"",
            "scoreboard players set \"Steve Jobs coins 5",
            // Malformed repeated/inapplicable selector options are
            // not dropped from the gate copy, so they stay rejected
            // instead of silently widening the selector.
            "scoreboard players set @e[type=zombie,type=] coins 1",
            "scoreboard players set @a[name=Alice,name=] coins 1",
            "scoreboard players set @a[limit=2,limit=junk] coins 1",
            "scoreboard players set @a[limit=2,limit=0] coins 1",
            "scoreboard players set @e[distance=..10,distance=junk] coins 1",
            "scoreboard players set @s[sort=junk] coins 1",
            // Lower-casing sort= does not widen it: junk stays
            // junk in any case, kept, repeated or on @s.
            "scoreboard players set @a[sort=Junk] coins 1",
            "scoreboard players set @a[sort=nearest,sort=Junk] coins 1",
            "scoreboard players set @s[sort=JUNK] coins 1",
            "scoreboard players set @s[c=0] coins 1",
            // A malformed compound repeat is not dropped
            // either: every scores=/advancements= entry must
            // be shaped like the kept form, not merely hold
            // an `=` inside braces.
            "scoreboard players set @a[scores={coins=1..},scores={other=junk}] coins 1",
            "scoreboard players set @a[scores={coins=1..},scores={other=}] coins 1",
            "scoreboard players set @a[scores={coins=1..},scores={=1}] coins 1",
            "scoreboard players set @a[scores={coins=1..},scores={other=1,,gems=2}] coins 1",
            "scoreboard players set @a[advancements={minecraft:story/root=true},advancements={minecraft:story/root=junk}] coins 1",
            "scoreboard players set @a[advancements={minecraft:story/root=true},advancements={minecraft:story/root={has_stone=junk}}] coins 1",
            // players get still needs its objective, multi or not.
            "scoreboard players get @a",
            "scoreboard players get @a coins extra",
            // A stripped `+` does not widen the integer slots:
            // overflow, bare/malformed signs stay rejected.
            "scoreboard players set Steve coins +2147483648",
            "scoreboard players set Steve coins +",
            "scoreboard players set Steve coins ++5",
            "scoreboard players set Steve coins +5x",
            "trigger coins add +-1",
            // A stripped `+` does not widen selector numbers:
            // bare/malformed signs, a zero count and a non-finite
            // bound stay rejected.
            "scoreboard players set @e[distance=+] coins 1",
            "scoreboard players set @e[distance=++5] coins 1",
            "scoreboard players set @e[distance=+junk] coins 1",
            "scoreboard players set @a[limit=+0] coins 1",
            "scoreboard players set @a[c=+0] coins 1",
            "scoreboard players set @e[distance=+1e999] coins 1",
            "scoreboard players set @a[scores={coins=++1}] coins 1",
            // Canonicalising BMP digits does not widen the
            // integer slots: overflow and junk stay rejected,
            // and the double options stay ASCII-only, as
            // production's Java double parser is.
            "scoreboard players set Steve coins \u{662}\u{661}\u{664}\u{667}\u{664}\u{668}\u{663}\u{666}\u{664}\u{668}",
            "trigger coins add \u{665}x",
            "scoreboard players set @e[distance=\u{665}] coins 1",
            "scoreboard players set @a[limit=\u{660}] coins 1",
            "scoreboard players set @a[scores={coins=\u{665}x}] coins 1",
            // Unquoting does not widen selector values: junk or
            // empty inner text is judged by the tree and stays
            // rejected, quoted repeat or not.
            "scoreboard players set @a[gamemode=\"junk\"] coins 1",
            "scoreboard players set @a[gamemode=\"\"] coins 1",
            "scoreboard players set @e[distance=\"junk\"] coins 1",
            "team join red @a[limit=\"0\"]",
            "team join red @a[gamemode=creative,gamemode=\"junk\"]",
            // A junk gamemode repeat is not droppable in any
            // spelling: bare junk, the spectator/default
            // numeric tokens the fold does not resolve, a
            // `#`-prefixed name, and quotes production does
            // not strip (only whole-value quotes strip).
            "team join red @a[gamemode=creative,gamemode=junk]",
            "team join red @a[m=creative,m=3]",
            "team join red @a[m=creative,m=default]",
            "team join red @a[gamemode=creative,gamemode=#survival]",
            "team join red @a[gamemode=creative,gamemode=!\"survival\"]",
            "scoreboard players set @s[limit=\"junk\"] coins 1",
            // Quoted keys do not widen anything: a malformed
            // Bedrock-only value, a malformed quoted repeat, an
            // unknown quoted key and whitespace inside the
            // quotes (part of the name upstream) stay rejected.
            "scoreboard players set @e[\"family\"=] coins 1",
            "scoreboard players set @a['hasitem'=stone] coins 1",
            "scoreboard players set @e[type=zombie,\"type\"=] coins 1",
            "scoreboard players set @e[\"familyx\"=monster] coins 1",
            "scoreboard players set @e[\" family \"=monster] coins 1",
            // The unquoted-name placeholder does not widen
            // literal/enum/integer/bool/operation slots, and a
            // statistic criteria with junk in its key is not
            // case-folded into validity.
            "scoreboard objectives add coins dummy!",
            "scoreboard objectives add coins custom:jump!",
            "scoreboard objectives setdisplay sidebar! coins",
            "team modify red color red!",
            // The closing-bracket placeholder does not widen
            // enum/slot slots either, and an opening bracket
            // (which merges the next handler token) is still
            // not placeholdered.
            "scoreboard objectives add coins dummy]",
            "scoreboard objectives setdisplay sidebar] coins",
            "team modify red color red]",
            "scoreboard objectives add a[b dummy",
            "scoreboard objectives add a{b dummy",
            "team modify red friendlyfire true!",
            "trigger coins add 5!",
            // Lower-casing the selector kind does not widen
            // unknown kinds or kind-prefixed names.
            "scoreboard players set @X coins 1",
            "scoreboard players set @Alice coins 1",
            "scoreboard players operation Steve coins +=! Alex coins",
            // Lower-casing a case-variant key does not widen
            // it: a malformed/empty value, an unknown key and
            // whitespace inside the quotes (part of the name
            // upstream) stay rejected.
            "scoreboard players set @e[TYPE=] coins 1",
            "team join red @a[GAMEMODE=junk]",
            "team join red @a[Family=]",
            "scoreboard players set @a[HasPermission={camera=}] coins 1",
            "scoreboard players set @a[HasItem=stone] coins 1",
            "scoreboard players set @a[LIMIT=junk] coins 1",
            "scoreboard players set @a[Sort=Junk] coins 1",
            "scoreboard players set @e[BOGUS=1] coins 1",
            "scoreboard players set @e[\" TYPE \"=zombie] coins 1",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
    }

    #[test]
    fn command_id_strips_only_known_namespaces() {
        // The production dispatcher lower-cases the command name
        // and strips only bukkit/minecraft/paper/spigot; a
        // foreign, repeated or empty namespace is an unknown
        // command there, so the gate must not widen it (the old
        // `rsplit_once(':')` strip admitted all of these).
        for (line, id) in [
            (
                "minecraft:scoreboard objectives list",
                "scoreboard.objectives.list",
            ),
            ("MINECRAFT:team list", "team.list"),
            ("Paper:team list", "team.list"),
            ("bukkit:trigger coins", "trigger"),
            ("spigot:trigger coins add 1", "trigger.add"),
            ("/minecraft:team leave", "team.leave"),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            "foo:scoreboard objectives list",
            "foo:team list",
            "!!!:team list",
            ":team list",
            "a:b:team list",
            "minecraft:minecraft:team list",
            "minecraft: list",
            "foo:trigger coins",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
    }

    #[test]
    fn command_id_gate_fast_paths_keep_mixed_case_surface() {
        // Regression for the allocation-free gate fast paths:
        // already-lowercase tokens match in place, mixed-case
        // tokens still lower-case, a harmonized line with no
        // quoted token / Bedrock-only option name returns
        // without the verbatim-copy loop, and a quoted name
        // merely containing an option name still placeholders.
        for (line, id) in [
            ("scoreboard objectives list", "scoreboard.objectives.list"),
            (
                "MINECRAFT:scoreboard objectives add coins Mined:Stone",
                "scoreboard.objectives.add",
            ),
            (
                "scoreboard players set @a[sort=NeArEsT] coins 1",
                "scoreboard.players.set",
            ),
            ("TeAm MoDiFy red CoLoR GoLd", "team.modify.color"),
            (
                "scoreboard players set @E[type=zombie,type=!skeleton] coins 1",
                "scoreboard.players.set",
            ),
            (
                "scoreboard objectives add a:b dummy",
                "scoreboard.objectives.add",
            ),
            (
                "scoreboard objectives add \"family coins\" dummy",
                "scoreboard.objectives.add",
            ),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            "scoreboard objectives list extra",
            "team modify red color boguscolor",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
    }

    #[test]
    fn command_id_lazy_canonical_keeps_every_rewrite() {
        // Regression for the lazy/borrowed canonical copy: the
        // first changed token or separator allocates, unchanged
        // name tokens borrow, and every rewrite the allocating
        // form made (case, dotted enums, `+`/BMP integers,
        // statistic criteria, uppercase selector kinds, tab /
        // repeated separators) still reaches the tree, while a
        // line with nothing to canonicalise still rejects.
        for (line, id) in [
            // Unchanged tokens only (borrowed path).
            (
                "scoreboard players set Alice coins 5",
                "scoreboard.players.set",
            ),
            (
                "scoreboard objectives setdisplay sidebar.team.red coins",
                "scoreboard.objectives.setdisplay",
            ),
            // Change in a late token, after borrowed prefix.
            (
                "scoreboard players set Alice coins +5",
                "scoreboard.players.set",
            ),
            (
                "scoreboard players set Alice coins \u{665}",
                "scoreboard.players.set",
            ),
            (
                "scoreboard players set Alice coins -0",
                "scoreboard.players.set",
            ),
            (
                "scoreboard players set Alice coins 007",
                "scoreboard.players.set",
            ),
            // Dotted enums in any case, incl. the camelCase
            // `killedByTeam.` canonical prefix.
            (
                "scoreboard objectives setdisplay SIDEBAR.TEAM.GOLD coins",
                "scoreboard.objectives.setdisplay",
            ),
            (
                "scoreboard objectives add tk KILLEDBYTEAM.RED",
                "scoreboard.objectives.add",
            ),
            (
                "scoreboard objectives add tk killedbyteam.red",
                "scoreboard.objectives.add",
            ),
            // Statistic criteria / selector kind / literal case.
            (
                "scoreboard objectives add jumps MINECRAFT.CUSTOM:MINECRAFT.JUMP",
                "scoreboard.objectives.add",
            ),
            (
                "scoreboard players set @E[type=zombie] coins 1",
                "scoreboard.players.set",
            ),
            // Separator collapse still forces the copy.
            (
                "scoreboard\tplayers  set Alice coins 5",
                "scoreboard.players.set",
            ),
            (
                "SCOREBOARD\tPLAYERS SET Alice coins +5",
                "scoreboard.players.set",
            ),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            "scoreboard players set Alice coins bogus",
            "scoreboard objectives setdisplay sidebar.team.boguscolor coins",
            "scoreboard objectives add tk killedbyteam.boguscolor",
            "scoreboard players set @Alice coins 5",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
    }

    #[test]
    fn drop_repeated_options_borrows_without_selector_brackets() {
        // Regression for the no-`[` fast path: a bare selector
        // holder has no options to drop/unquote/normalise, so
        // the pass must borrow the line instead of allocating
        // a byte-identical copy, while a bracketed selector
        // still goes through the rewrite and the gate verdicts
        // for both shapes are unchanged.
        for line in [
            "scoreboard players set @a coins 1",
            "scoreboard players set @s coins 1",
            "team join red @initiator",
            "scoreboard players set Alice coins 1",
        ] {
            assert!(
                matches!(
                    super::drop_repeated_selector_options(line),
                    std::borrow::Cow::Borrowed(_)
                ),
                "{line}"
            );
        }
        assert_eq!(
            super::command_id("scoreboard players set @a coins 1"),
            Some("scoreboard.players.set")
        );
        assert_eq!(
            super::command_id("scoreboard players set @s coins 1"),
            Some("scoreboard.players.set")
        );
        assert_eq!(
            super::command_id(
                "scoreboard players set @a[sort=Nearest,sort=Random] coins 1"
            ),
            Some("scoreboard.players.set")
        );
        assert_eq!(
            super::command_id("scoreboard players set @a coins bogus"),
            None
        );
    }

    #[test]
    fn gate_rewrites_borrow_when_nothing_rewrites() {
        // Regression for the lazy gate copies: a bracketed
        // selector with nothing to drop/unquote/normalise and
        // a line whose disallowed characters all sit inside a
        // selector/component token must borrow instead of
        // allocating a byte-identical copy (unchanged kept
        // segments borrow too), while a real rewrite still
        // allocates exactly the rewritten line, unchanged
        // prefix/suffix included.
        for line in [
            "scoreboard players set @a[type=zombie,sort=nearest] coins 1",
            "scoreboard players set @e[distance=..10,scores={coins=1..}] coins 1",
            "scoreboard players set @a[type=zombie coins 1",
        ] {
            assert!(
                matches!(
                    super::drop_repeated_selector_options(line),
                    std::borrow::Cow::Borrowed(_)
                ),
                "{line}"
            );
        }
        for line in [
            "scoreboard players set @a[type=zombie] coins 1",
            "scoreboard objectives modify coins numberformat fixed {text:\"Coins\"}",
        ] {
            assert!(
                matches!(
                    super::placeholder_unquoted_names(line),
                    std::borrow::Cow::Borrowed(_)
                ),
                "{line}"
            );
        }
        assert_eq!(
            super::drop_repeated_selector_options(
                "scoreboard players set @a[type=zombie,type=!skeleton] coins 1"
            ),
            "scoreboard players set @a[type=zombie] coins 1"
        );
        // A rewrite in the second selector keeps the first
        // selector's unchanged prefix byte for byte.
        assert_eq!(
            super::drop_repeated_selector_options(
                "scoreboard players operation @a[type=zombie] coins += @e[sort=Nearest] coins"
            ),
            "scoreboard players operation @a[type=zombie] coins += @e[sort=nearest] coins"
        );
        assert_eq!(
            super::placeholder_unquoted_names(
                "scoreboard objectives add a:b dummy"
            ),
            "scoreboard objectives add quoted dummy"
        );
        assert_eq!(
            super::placeholder_unquoted_names(
                "scoreboard players set @a[type=zombie] a:b 5 "
            ),
            "scoreboard players set @a[type=zombie] quoted 5 "
        );
        assert_eq!(
            super::command_id(
                "scoreboard players set @a[type=zombie,sort=nearest] coins 1"
            ),
            Some("scoreboard.players.set")
        );
        assert_eq!(
            super::command_id(
                "scoreboard players operation @a[type=zombie] coins += @e[sort=Nearest] coins"
            ),
            Some("scoreboard.players.operation")
        );
        assert_eq!(
            super::command_id("scoreboard players set @a[type=zombie] a:b 5"),
            Some("scoreboard.players.set")
        );
    }

    #[test]
    fn command_id_mixed_case_initiator_kind_reaches_the_tree() {
        // Production lower-cases the whole selector kind before
        // resolving it, so a mixed-case `@Initiator` (bare, with
        // options, and combined with the family= gate drop) must
        // pass this gate like `@A`/`@E[...]` already do; a
        // kind-prefixed name is still not a kind.
        for (line, id) in [
            (
                "scoreboard players get @Initiator coins",
                "scoreboard.players.get",
            ),
            ("team join red @INITIATOR", "team.join"),
            (
                "scoreboard players set @iNiTiAtOr[type=zombie] coins 1",
                "scoreboard.players.set",
            ),
            (
                "scoreboard players set @Initiator[family=monster] coins 1",
                "scoreboard.players.set",
            ),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            "scoreboard players set @Initiatorx coins 1",
            "scoreboard players set @Initiators[type=zombie] coins 1",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
    }

    #[test]
    fn allocation_free_gate_checks_keep_their_verdicts() {
        // Regression for the allocation-free rewrites: the
        // droppable `level=` repeat is judged by
        // `java_int_range_valid` (no rewritten string built),
        // `scores=` is normalised into one buffer, kept
        // selector segments are written without a `join` copy,
        // and compound entries are judged in place instead of
        // collected. Every verdict below is the pre-rewrite one.
        for (line, id) in [
            // BMP-digit level repeat drops like its ASCII form.
            (
                "scoreboard players set @a[level=1,level=١..٥] coins 1",
                "scoreboard.players.set",
            ),
            (
                "scoreboard players set @a[level=١..٥] coins 1",
                "scoreboard.players.set",
            ),
            // Multi-entry scores normalisation, order kept.
            (
                "scoreboard players set @a[scores={coins=١..٥,gems=+1..}] coins 1",
                "scoreboard.players.set",
            ),
            // Well-formed haspermission compound still drops,
            // quoted comma included.
            (
                "scoreboard players set @a[haspermission={camera=enabled,movement=disabled}] coins 1",
                "scoreboard.players.set",
            ),
            (
                "scoreboard players set @a[haspermission={camera=\"a,b\"}] coins 1",
                "scoreboard.players.set",
            ),
        ] {
            assert_eq!(super::command_id(line), Some(id), "{line}");
        }
        for line in [
            // Malformed level repeats stay for the tree.
            "scoreboard players set @a[level=1,level=..] coins 1",
            "scoreboard players set @a[level=1,level=١..junk] coins 1",
            "scoreboard players set @a[level=1,level=1..2..3] coins 1",
            // Malformed scores bounds / trailing entry stay.
            "scoreboard players set @a[scores={coins=+junk}] coins 1",
            "scoreboard players set @a[scores={coins=1..5,}] coins 1",
            // Malformed compounds are not dropped.
            "scoreboard players set @a[haspermission={camera=}] coins 1",
            "scoreboard players set @a[haspermission={=enabled}] coins 1",
            "scoreboard players set @a[haspermission={camera=enabled,}] coins 1",
        ] {
            assert_eq!(super::command_id(line), None, "{line}");
        }
        // Kept segments keep their order and commas around a
        // rewritten middle segment.
        assert_eq!(
            super::drop_repeated_selector_options(
                "scoreboard players set @a[type=zombie,sort=Nearest,name=Alice] coins 1"
            ),
            "scoreboard players set @a[type=zombie,sort=nearest,name=Alice] coins 1"
        );
        // The validity probe and the rewriting form agree.
        for value in [
            "", "..", "1", "+1", "-٥", "١..٥", "1..", "..5", " 1 .. 5 ",
            "junk", "1..junk", "1..2..3", "99999999999999999999",
        ] {
            assert_eq!(
                super::java_int_range_valid(value),
                super::java_int_range(value).is_some(),
                "{value:?}"
            );
        }
        assert_eq!(
            super::java_int_range("١..٥").as_deref(),
            Some("1..5")
        );
        assert_eq!(super::java_int_range("+1..").as_deref(), Some("1.."));
    }

    #[test]
    fn gate_fast_paths_and_compound_depth_keep_their_verdicts() {
        // Regression for the allocation-free gate checks (no
        // lowered copy in `canonical_sort_value` /
        // `is_stat_criteria_token` / `case_variant_option_key`,
        // length/alphabet guards before the lowered copy in
        // `canonical_word`, bitmask `seen` in
        // `drop_repeated_selector_options`) and for the
        // compound-depth fix: an unmatched closer inside a
        // `haspermission=` compound is malformed even when a
        // later opener rebalances the final depth.
        assert_eq!(
            super::canonical_word("DEATHMESSAGEVISIBILITY"),
            Some("deathMessageVisibility")
        );
        assert_eq!(super::canonical_word("deathmessagevisibilityx"), None);
        assert_eq!(super::canonical_word("AVeryLongPlayerNameHere"), None);
        assert_eq!(super::canonical_word("Steve-Jobs"), None);
        assert_eq!(super::canonical_sort_value(" Nearest "), Some("nearest"));
        assert_eq!(
            super::canonical_sort_value("\"FURTHEST\""),
            Some("furthest")
        );
        assert_eq!(super::canonical_sort_value("Junk"), None);
        assert_eq!(
            super::case_variant_option_key("HASPERMISSION", "HASPERMISSION"),
            Some("haspermission")
        );
        assert_eq!(
            super::case_variant_option_key("HASPERMISSIONX", "HASPERMISSIONX"),
            None
        );
        assert_eq!(super::case_variant_option_key("TYPE!", "TYPE!"), None);
        // The in-place case-insensitive table match keeps the
        // lowered-copy verdicts: malformed-quoted lowercase,
        // quoted mixed-case and underscore keys still name
        // their option, the exact quoted spelling and an
        // unknown variant still do not.
        assert_eq!(
            super::case_variant_option_key("''type''", "'type'"),
            Some("type")
        );
        assert_eq!(
            super::case_variant_option_key("\"Family\"", "Family"),
            Some("family")
        );
        assert_eq!(
            super::case_variant_option_key("HaS_PrOpErTy", "HaS_PrOpErTy"),
            Some("has_property")
        );
        assert_eq!(
            super::case_variant_option_key("x_Rotation", "x_Rotation"),
            Some("x_rotation")
        );
        assert_eq!(super::case_variant_option_key("\"type\"", "type"), None);
        assert_eq!(super::case_variant_option_key("''junk''", "'junk'"), None);
        assert!(super::is_stat_criteria_token(
            "MINECRAFT.CUSTOM:MINECRAFT.JUMP"
        ));
        assert!(super::is_stat_criteria_token("Mined:Stone"));
        assert!(super::is_stat_criteria_token(".custom:jump"));
        assert!(!super::is_stat_criteria_token("Alice:Bob"));
        assert!(!super::is_stat_criteria_token("custom:"));
        assert!(!super::is_stat_criteria_token("custom:a:b"));
        assert!(super::bedrock_compound_entries_valid(
            "camera=enabled,movement={disabled}"
        ));
        assert!(!super::bedrock_compound_entries_valid(
            "camera=enabled},movement={disabled"
        ));
        assert!(!super::bedrock_compound_entries_valid("camera=enabled]"));
        // Bitmask `seen`: every repeatable option still drops
        // only its validated repeats, a kept malformed first
        // occurrence still marks the option seen, and repeated
        // `@s`-inapplicable options each drop on their own.
        assert_eq!(
            super::drop_repeated_selector_options(
                "scoreboard players set @a[type=zombie,name=Alice,type=!skeleton,name=!Bob,limit=1,limit=2] coins 1"
            ),
            "scoreboard players set @a[type=zombie,name=Alice,limit=1] coins 1"
        );
        assert_eq!(
            super::drop_repeated_selector_options(
                "scoreboard players set @s[limit=1,sort=nearest,limit=2,c=1] coins 1"
            ),
            "scoreboard players set @s[] coins 1"
        );
        assert_eq!(
            super::command_id(
                "scoreboard objectives add jumps MINECRAFT.CUSTOM:MINECRAFT.JUMP"
            ),
            Some("scoreboard.objectives.add")
        );
        assert_eq!(
            super::command_id(
                "scoreboard players set @a[haspermission={camera=enabled},movement={disabled}] coins 1"
            ),
            None
        );
    }

    #[test]
    fn normalize_numeric_fast_paths_keep_their_verdicts() {
        // Regression for the allocation-free fast paths in
        // `normalize_numeric_value`: an already-canonical
        // integer/range value and a double value with no
        // strippable `+` return `None` without building the
        // copy that used to be compared against the input
        // and dropped, and a canonical `scores=` bound rides
        // in place. Every verdict below is the pre-fast-path
        // one, rewrites included.
        for (key, value) in [
            ("limit", "1"),
            ("c", "-2"),
            ("level", "1..5"),
            ("level", "..5"),
            ("level", "5.."),
            ("l", "0"),
            ("distance", "5"),
            ("distance", "..10"),
            ("distance", "5..10"),
            ("distance", "junk"),
            ("distance", "+junk"),
            ("x", "-1.5"),
            ("scores", "{coins=1..5,gems=..3}"),
        ] {
            assert_eq!(
                super::normalize_numeric_value(key, value),
                None,
                "{key}={value}"
            );
        }
        for (key, value, expected) in [
            ("limit", "+1", "1"),
            ("level", "005..010", "5..10"),
            ("level", "١..٥", "1..5"),
            ("distance", "+5", "5"),
            ("distance", "5..+10", "5..10"),
            ("distance", "+.5", ".5"),
            ("scores", "{coins=+1..5}", "{coins=1..5}"),
            ("scores", "{ coins = 1..5 }", "{coins=1..5}"),
        ] {
            assert_eq!(
                super::normalize_numeric_value(key, value).as_deref(),
                Some(expected),
                "{key}={value}"
            );
        }
        // `-0` rewrites to `0`, which `limit=` then rejects,
        // and an out-of-`i64` scores bound is malformed, not
        // canonical: it fails the whole rewrite even beside
        // a sibling entry that would rewrite.
        assert_eq!(super::normalize_numeric_value("limit", "-0"), None);
        assert_eq!(
            super::normalize_numeric_value(
                "scores",
                "{coins=99999999999999999999,gems=+1}"
            ),
            None
        );
        assert!(super::is_canonical_java_int_range("-5..5"));
        assert!(!super::is_canonical_java_int_range("-0"));
        assert!(!super::is_canonical_java_int_range(".."));
        assert!(!super::is_canonical_java_int_range(
            "99999999999999999999"
        ));
        for line in [
            "scoreboard players set @a[distance=..10,limit=1,level=1..5] coins 1",
            "scoreboard players set @a[distance=+5,scores={coins=+1..}] coins 1",
        ] {
            assert_eq!(
                super::command_id(line),
                Some("scoreboard.players.set"),
                "{line}"
            );
        }
    }
}
